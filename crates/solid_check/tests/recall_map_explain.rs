//! The recall map's F1 explainer (`scripts/recall-map/`): for each line of the file
//! `RECALL_MAP_EXPLAIN` (`<path>\t<build: client|server>\t<marker>`), asks `executes` (research
//! F1) at the first node whose text is `<marker>` in the module at `<path>`, checked as a DOM
//! compile of the client build with Vite attested and no DOM shim (the recall map's `client`
//! pass) or, for `server`, an SSR compile; and writes `<path>\t<answer>\t<detail>` to
//! `RECALL_MAP_EXPLAIN_OUT`: the `Why` and the source text at the span it names. Measurement
//! only: ignored unless the variable is set.

mod support;

use std::fmt::Write as _;

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_kernel::{Severity, SourceType, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::executes::{Exec, Why};
use solid_semantic::host::{Build, Known, OutputMode, RenderConfig};

struct Explain {
    marker: String,
    build: Build,
}

fn text(source: &str, span: Span) -> String {
    let s = &source[span.start as usize..(span.end as usize).min(source.len())];
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.chars().take(90).collect()
}

impl Check for Explain {
    fn rule(&self) -> &'static str {
        "test/recall-explain"
    }
    fn description(&self) -> &'static str {
        "executes' answer at the seeded node"
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let source = cx.source();
        let Some(start) = source.find(&self.marker) else {
            cx.report(Span::new(0, 0), "no-marker".to_owned(), Vec::new());
            return;
        };
        let span = Span::new(start as u32, (start + self.marker.len()) as u32);
        // The answer at the node, then up the chain: while the holder is not proven invoked,
        // the answer at each of its sites (the tag, the call), at most 4 levels.
        let mut parts = Vec::new();
        let mut spans = vec![span];
        for _ in 0..4 {
            let Some(&at) = spans.first() else { break };
            let answer = cx.executes(at, self.build);
            let Exec::Unknown(why) = answer else {
                parts.push("Proven".to_owned());
                break;
            };
            match why {
                Why::Abrupt(runs) => {
                    parts.push(format!(
                        "Abrupt {:?} at `{}`",
                        runs.kind,
                        text(source, runs.span)
                    ));
                    break;
                }
                Why::Invoked(function) => {
                    let info = cx.calls().get(function);
                    let sites: Vec<Span> = cx
                        .calls()
                        .sites(function)
                        .iter()
                        .map(|site| site.span)
                        .collect();
                    parts.push(format!(
                        "Invoked {:?} rendered={:?} escape={:?} sites={} `{}`",
                        info.kind,
                        info.rendered,
                        info.escape,
                        sites.len(),
                        text(source, info.span).chars().take(40).collect::<String>()
                    ));
                    if sites.is_empty() {
                        break;
                    }
                    parts.push(format!(
                        "site `{}`",
                        text(source, sites[0]).chars().take(40).collect::<String>()
                    ));
                    spans = sites;
                }
                other => {
                    parts.push(format!("{other:?}"));
                    break;
                }
            }
        }
        // Whether the module's own code completes (an exported entry needs it).
        if let Some(end) = source.rfind("void \"@recall-end\"") {
            let end_span = Span::new(end as u32, (end + "void \"@recall-end\"".len()) as u32);
            let module = match cx.executes(end_span, self.build) {
                Exec::Proven => "completes".to_owned(),
                Exec::Unknown(Why::Abrupt(runs)) => {
                    format!("stops: {:?} at `{}`", runs.kind, text(source, runs.span))
                }
                Exec::Unknown(other) => format!("{other:?}"),
            };
            parts.push(format!("|| module {module}"));
        }
        let answer = parts.join(" <- ");
        cx.report(Span::new(0, 0), answer, Vec::new());
    }
}

#[test]
fn recall_map_explain() {
    let (Some(list), Some(out)) = (
        std::env::var_os("RECALL_MAP_EXPLAIN"),
        std::env::var_os("RECALL_MAP_EXPLAIN_OUT"),
    ) else {
        return;
    };
    let mut report = String::new();
    for line in std::fs::read_to_string(list).unwrap().lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(path), Some(build), Some(marker)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let build = if build == "server" {
            Build::Server
        } else {
            Build::Client
        };
        let source = std::fs::read_to_string(path).unwrap();
        let allocator = Allocator::default();
        let Ok(module) = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()) else {
            let _ = writeln!(report, "{path}\tunparsed\t");
            continue;
        };
        let render = support::attesting(
            RenderConfig {
                build: Ok(build),
                generate: Known::Known(if build == Build::Server {
                    OutputMode::Ssr
                } else {
                    OutputMode::Dom
                }),
                vite_env: Known::Known(true),
                server_installs_dom: Known::Known(false),
                ..support::dom_render()
            },
            &AnalysisOptions::default(),
        );
        let options = AnalysisOptions {
            host: solid_semantic::host::Host {
                render: &render,
                ..Default::default()
            },
            ..AnalysisOptions::default()
        };
        let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
        // `RuleSetting` holds a `'static` check.
        let probe: &'static Explain = Box::leak(Box::new(Explain {
            marker: marker.to_owned(),
            build,
        }));
        let messages: Vec<String> = solid_check::run(
            &module,
            &facts,
            None,
            &options,
            &[RuleSetting::new(probe, Severity::Warning)],
        )
        .into_iter()
        .map(|diagnostic| diagnostic.message)
        .collect();
        let _ = writeln!(report, "{path}\t{}", messages.join(" | "));
    }
    std::fs::write(out, report).unwrap();
}

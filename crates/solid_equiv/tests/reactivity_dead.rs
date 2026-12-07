//! `solid/reactivity` in code that never runs (#259, ruling M) against Solid 2.0.4.
//!
//! The rule's dead forms and their twins a token apart, one table with
//! `solid_check/tests/reactivity.rs` (`support/reactivity_dead.rs`), for each of the rule's
//! four kinds (a prop written, a stale use in JSX, a read after `await`, a value where Solid
//! calls a function). Each probe carries the bank's reach markers (`bank::instrument`:
//! `__reach_site = 1` at the site itself, `__reach_host = 1` at the module's end) and runs in
//! the client DOM, SSR, hydratable SSR and hydration, production and development; every run
//! must reach the module's end (but a module that throws at load), so a probe that fails to
//! compile or load cannot pass as code that never runs. Each dead
//! form the rule leaves silent never reaches its site; each twin, which the rule reports,
//! reaches it in every run. Then the forms still reported, which no fact proves dead, with
//! where they run (never in this module, or in one build only).
//!
//! The after-`await` kind's site is the statement creating the effect: a read in its function
//! cannot run where the effect is never created.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, Build, CaseInput, Config, run_in};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

#[path = "../../solid_check/tests/support/reactivity_dead.rs"]
mod dead_forms;

use dead_forms::{ALWAYS, DEAD_FORMS, Form, NEVER, Runs, STILL_REPORTED, probe};

const RULE: &str = "solid/reactivity";

/// The rule on `source`, a TSX module compiled for the DOM, with no type layer; `vite`: the
/// host attests Vite; `fresh`: the host says the client does not hydrate.
fn rule(source: &str, vite: bool, fresh: bool) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    // A compile's own options: the marker and built-ins the analysis reads are attested (M4).
    let defaults = AnalysisOptions::default();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        static_marker: Known::Known(defaults.static_marker.to_owned()),
        built_ins: Known::Known(defaults.built_ins.to_vec()),
        vite_env: if vite {
            Known::Known(true)
        } else {
            Known::Unknown
        },
        hydratable: if fresh {
            Known::Known(false)
        } else {
            Known::Unknown
        },
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

/// `source` as one case, run against itself.
fn case(name: &str, source: &str) -> CaseInput {
    let input = Input {
        path: format!("reactivity-dead/{name}.tsx").into(),
        filename: format!("{name}.tsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    CaseInput::single(input)
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn dead_forms_never_run() {
    // (kind, form, reported, the site's runs per scenario: client, SSR, hydratable SSR,
    // hydration).
    let mut probes: Vec<(char, Form, bool, Runs)> = Vec::new();
    // The forms checked under a host that says the client does not hydrate (fact M2 answers
    // no hydrating client), by their index in `probes`.
    let mut fresh = Vec::new();
    for (dead, twin) in DEAD_FORMS {
        for kind in dead.kinds.chars() {
            probes.push((kind, *dead, false, NEVER));
            probes.push((kind, *twin, true, ALWAYS));
        }
    }
    for (form, runs) in STILL_REPORTED {
        for kind in form.kinds.chars() {
            probes.push((kind, *form, true, *runs));
        }
    }
    for (dead, twin) in dead_forms::UNDELIVERED_FORMS {
        for kind in dead.kinds.chars() {
            fresh.extend([probes.len(), probes.len() + 1]);
            probes.push((kind, *dead, false, NEVER));
            probes.push((kind, *twin, true, dead_forms::CLIENT));
        }
    }

    let mut failures = Vec::new();
    for (at, &(kind, form, reported, _)) in probes.iter().enumerate() {
        let plain = probe(kind, form, false);
        let found: Vec<&str> = rule(&plain, form.vite, fresh.contains(&at))
            .iter()
            .map(|found| &plain[found.span.start as usize..found.span.end as usize])
            .collect();
        let expected: &[&str] = if reported {
            &[dead_forms::reported(kind)]
        } else {
            &[]
        };
        if found != expected {
            failures.push(format!(
                "{kind}: the rule reports {found:?}, the probe says {expected:?}\n{plain}"
            ));
        }
    }
    let marked: Vec<String> = probes
        .iter()
        .map(|&(kind, form, ..)| {
            solid_equiv::bank::instrument(&format!(
                "{}\n__reach_host = 1;\n",
                probe(kind, form, true)
            ))
        })
        .collect();
    let cases: Vec<CaseInput> = marked
        .iter()
        .enumerate()
        .map(|(at, source)| case(&format!("dead-{at}"), source))
        .collect();
    for (build, spec) in [
        (Build::Production, "ours"),
        (Build::Development, "ours+dev=true"),
    ] {
        let backend = Backend::parse(spec).unwrap();
        let config = Config {
            a: &backend,
            b: &backend,
            threads: 3,
            save_a: None,
            normalize_keys: false,
            fix_check: None,
            dump: true,
            progress: false,
        };
        for (((kind, form, _, expected), source), result) in probes
            .iter()
            .zip(&marked)
            .zip(run_in(&cases, &config, build))
        {
            let logs = result.logs.as_ref().and_then(|logs| logs.as_object());
            let Some(logs) = logs.filter(|_| result.crash.is_none()) else {
                failures.push(format!(
                    "{build:?} {kind}: no runs ({:?})\n{source}",
                    result.crash
                ));
                continue;
            };
            let mut runs = 0;
            for (run, entries) in logs.iter().filter(|(run, _)| run.contains(" a:")) {
                let reach = entries
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| entry.as_str()?.strip_prefix("order log reach "))
                    .next()
                    .unwrap_or("none");
                let scenario = ["a:dom ", "a:ssr ", "a:ssrH ", "a:domH "]
                    .iter()
                    .position(|scenario| run.contains(scenario));
                let Some(scenario) = scenario else {
                    failures.push(format!("{build:?} {run}: an unknown run"));
                    continue;
                };
                runs += 1;
                // The module loaded (its end ran), but where it throws at load: a site never
                // reached is not a probe that failed to compile or load.
                let loads = !form.post.contains("null.x");
                if reach.starts_with("host=1") != loads {
                    failures.push(format!(
                        "{build:?} {kind} {run}: {reach}, the module loads: {loads}\n{source}"
                    ));
                }
                if reach.ends_with("site=1") != expected[scenario] {
                    failures.push(format!(
                        "{build:?} {kind} {run}: {reach}, the probe says {}\n{source}",
                        expected[scenario]
                    ));
                }
            }
            if runs != 5 {
                failures.push(format!("{build:?} {kind}: {runs} runs, not 5\n{source}"));
            }
        }
    }
    eprintln!("reactivity dead forms: {} probes", probes.len());
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

//! The server's `document` under the host's premise (`CheckCx::server_dom`,
//! `CheckCx::modes_without_document`, `CheckCx::reach_without_document`; gaps-server-rules D,
//! ruling U) and caught locally (`CheckCx::caught`, F, ruling T), through the slots: the premise
//! holds only with the host's attestation, outside a test runner's module and where F4's
//! DOM-globals answer is intact; the unpremised mode facts never change. `solid_equiv`'s
//! `server_dom` runs the runtime side.

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_kernel::{Severity, SourceType, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, RenderConfig};
use solid_semantic::modes::{Run, ServerDom};

/// Reports `dom Absent|Unknown`, then each `m("name")` as `name <premised> <unpremised>` (the
/// server build's answers: `R`, `N`, `?`), then each `"@key"` literal as `key C|.|T`.
struct Probe;

fn letter(run: Run) -> char {
    match run {
        Run::Runs => 'R',
        Run::Never => 'N',
        Run::Unknown(_) => '?',
    }
}

impl Check for Probe {
    fn rule(&self) -> &'static str {
        "test/server-dom"
    }
    fn description(&self) -> &'static str {
        "the premised server answers and caught locally at each marked node"
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let source = cx.source();
        let mut found = vec![match cx.server_dom() {
            ServerDom::Absent => "dom Absent".to_owned(),
            ServerDom::Unknown => "dom Unknown".to_owned(),
        }];
        let mut at = 0;
        while let Some(offset) = source[at..].find("m(\"") {
            let start = at + offset;
            let end = source[start + 3..].find('"').unwrap() + start + 3;
            let span = Span::new(start as u32, end as u32 + 2);
            found.push(format!(
                "{} {} {}",
                &source[start + 3..end],
                letter(cx.reach_without_document(span).server),
                letter(cx.reach(span).server)
            ));
            at = end;
        }
        let mut at = 0;
        while let Some(offset) = source[at..].find("\"@") {
            let start = at + offset;
            let end = source[start + 1..].find('"').unwrap() + start + 2;
            let answer = match cx.caught(Span::new(start as u32, end as u32)) {
                Some(true) => 'C',
                Some(false) => '.',
                None => 'T',
            };
            found.push(format!("{} {answer}", &source[start + 2..end - 1]));
            at = end;
        }
        for message in found {
            cx.report(Span::new(0, 0), message, Vec::new());
        }
    }
}

fn answers(source: &str, attested: Known<bool>, test_module: bool) -> Vec<String> {
    let source = format!("declare function m(name: string): void;\n{source}\nexport {{}};\n");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let render = RenderConfig {
        server_installs_dom: attested,
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            test_module,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(&Probe, Severity::Warning)],
    )
    .into_iter()
    .map(|diagnostic| diagnostic.message)
    .collect()
}

const GUARDED: &str = r#"if (typeof document === "undefined") m("server"); else m("dom");"#;

#[test]
fn the_premise_needs_the_attestation_the_build_and_f4() {
    assert_eq!(
        answers(GUARDED, Known::Known(false), false),
        ["dom Absent", "server R ?", "dom N ?"]
    );
    for (attested, test_module) in [
        (Known::Unknown, false),
        (Known::Known(true), false),
        (Known::Known(false), true),
    ] {
        assert_eq!(
            answers(GUARDED, attested.clone(), test_module),
            ["dom Unknown", "server ? ?", "dom ? ?"],
            "{attested:?} {test_module}"
        );
    }
    // The module installs `document` itself (F4), and its one-token twin.
    assert_eq!(
        answers(
            &format!("globalThis.document = {{}};\n{GUARDED}"),
            Known::Known(false),
            false
        ),
        ["dom Unknown", "server ? ?", "dom ? ?"]
    );
    assert_eq!(
        answers(
            &format!("globalThis.documen = {{}};\n{GUARDED}"),
            Known::Known(false),
            false
        ),
        ["dom Absent", "server R ?", "dom N ?"]
    );
    // Reaching the global object installs nothing.
    assert_eq!(
        answers(
            &format!("const g = globalThis; g.x = 1;\n{GUARDED}"),
            Known::Known(false),
            false
        ),
        ["dom Absent", "server R ?", "dom N ?"]
    );
    // A function called only under the folded guard is never run there (the call graph on
    // the premised mode facts); without the premise it may run.
    assert_eq!(
        answers(
            r#"function never() { m("uncalled"); }
if (typeof document !== "undefined") never();"#,
            Known::Known(false),
            false
        ),
        ["dom Absent", "uncalled N R"]
    );
}

#[test]
fn caught_through_the_slot() {
    assert_eq!(
        answers(
            r#"try { "@a"; } catch {}
try { "@b"; } catch (e) { throw e; }
try { (() => "@c")(); } catch {}"#,
            Known::Unknown,
            false
        ),
        ["dom Unknown", "a C", "b .", "c ."]
    );
}

#[test]
fn caught_is_unknown_above_the_depth_gate() {
    let deep = format!(
        "try {{ \"@a\" + {}1{}; }} catch {{}}",
        "[".repeat(400),
        "]".repeat(400)
    );
    let found = std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || answers(&deep, Known::Unknown, false))
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(found, ["dom Unknown", "a T"]);
}

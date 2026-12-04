//! Context constancy (`solid_semantic::context_constancy`, facts-gaps F5/L3) against Solid
//! 2.0.4: `solid/components-return-once` drops its report where the condition reads a context's
//! value at a key every provider and the default hold as a constant, and keeps it otherwise.
//!
//! Each probe is a module whose component returns early on a context read (side A), against the
//! same module deciding the branch in JSX (side B, a fragment around the conditional: the
//! compiler memoizes it). Both run with this compiler in the fresh client (DOM, with the
//! harness's update step), the server (SSR, hydratable SSR) and the client hydrating its own
//! server's HTML. A timer the harness fires once the first render settles writes the module's
//! signal (`"OLD"` becomes `"NEW"`); every module shows that signal, so the write is seen.
//!
//! - **Dropped** (the rule silent): the context is the module's own, every provider passes an
//!   object literal holding the key as a constant, and the default does too (or no provider
//!   at all). The sides never differ: the branch could not have been decided otherwise.
//! - **Kept** (reported): a provider's value has a getter at the key that reads the signal, or
//!   the value is a store the timer writes. The sides differ: side A keeps the first branch.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

/// A probe: its rule, side A (an early return), side B (the branch in JSX), and whether the
/// rule reports A (the sides must then differ; silent: they must not).
struct Probe {
    name: &'static str,
    rule: &'static str,
    once: &'static str,
    live: &'static str,
    reported: bool,
}

/// The module's signal, written once by the harness's timer, and shown by `App`.
const SIGNAL: &str = r#"import { createSignal, createContext, useContext } from "solid-js";
import { createStore } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
"#;

const RETURN_ONCE: &str = "solid/components-return-once";

const PROBES: &[Probe] = &[
    // facts-gaps L3: one provider and the default, constant at the key.
    Probe {
        name: "provider-literal",
        rule: RETURN_ONCE,
        once: r#"const Mode = createContext({ server: false });
function Page() { const mode = useContext(Mode); if (mode.server) return <i>server</i>; return <b>page</b>; }
export const App = () => <p><Mode value={{ server: true }}><Page /></Mode><Page />{t()}</p>;
"#,
        live: r#"const Mode = createContext({ server: false });
function Page() { const mode = useContext(Mode); return <>{mode.server ? <i>server</i> : <b>page</b>}</>; }
export const App = () => <p><Mode value={{ server: true }}><Page /></Mode><Page />{t()}</p>;
"#,
        reported: false,
    },
    // The default alone, read through a destructured key.
    Probe {
        name: "default-only",
        rule: RETURN_ONCE,
        once: r#"const Mode = createContext({ server: false });
function Page() { const { server } = useContext(Mode); if (!server) return <b>page</b>; return <i>server</i>; }
export const App = () => <p><Page />{t()}</p>;
"#,
        live: r#"const Mode = createContext({ server: false });
function Page() { const { server } = useContext(Mode); return <>{!server ? <b>page</b> : <i>server</i>}</>; }
export const App = () => <p><Page />{t()}</p>;
"#,
        reported: false,
    },
    // A getter at the key reads the signal: the branch changes when it is written.
    Probe {
        name: "getter-value",
        rule: RETURN_ONCE,
        once: r#"const Mode = createContext({ server: false });
function Page() { const mode = useContext(Mode); if (mode.server) return <i>server</i>; return <b>page</b>; }
export const App = () => <p><Mode value={{ get server() { return t() === "NEW"; } }}><Page /></Mode>{t()}</p>;
"#,
        live: r#"const Mode = createContext({ server: false });
function Page() { const mode = useContext(Mode); return <>{mode.server ? <i>server</i> : <b>page</b>}</>; }
export const App = () => <p><Mode value={{ get server() { return t() === "NEW"; } }}><Page /></Mode>{t()}</p>;
"#,
        reported: true,
    },
    // A store as the value, written by an effect of the signal.
    Probe {
        name: "store-value",
        rule: RETURN_ONCE,
        once: r#"const [store, setStore] = createStore({ server: false });
setTimeout(() => setStore((s) => { s.server = true; }));
const Mode = createContext({ server: false });
function Page() { const mode = useContext(Mode); if (mode.server) return <i>server</i>; return <b>page</b>; }
export const App = () => <p><Mode value={store}><Page /></Mode>{t()}</p>;
"#,
        live: r#"const [store, setStore] = createStore({ server: false });
setTimeout(() => setStore((s) => { s.server = true; }));
const Mode = createContext({ server: false });
function Page() { const mode = useContext(Mode); return <>{mode.server ? <i>server</i> : <b>page</b>}</>; }
export const App = () => <p><Mode value={store}><Page /></Mode>{t()}</p>;
"#,
        reported: true,
    },
];

/// The rule `id` on `source`, a TSX module compiled for the DOM, with no type layer.
fn rule(id: &str, source: &str) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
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
    let check = solid_check::rule(id).unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

/// `source` (side A) against `other` (side B), as one case.
fn pair(name: &str, source: &str, other: &str) -> CaseInput {
    let input = |source: &str| Input {
        path: format!("context-constancy/{name}.tsx").into(),
        filename: format!("{name}.tsx"),
        source: source.to_owned(),
        kind: InputKind::Jsx,
    };
    let mut case = CaseInput::single(input(source));
    case.variants = Some([[None, None], [Some(input(other)), None]]);
    case
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn context_constancy_agrees_with_the_runtime() {
    let mut failures = Vec::new();
    let sources: Vec<(String, String)> = PROBES
        .iter()
        .map(|probe| {
            (
                format!("{SIGNAL}{}", probe.once),
                format!("{SIGNAL}{}", probe.live),
            )
        })
        .collect();
    for (probe, (once, _)) in PROBES.iter().zip(&sources) {
        let found = rule(probe.rule, once);
        if found.is_empty() == probe.reported {
            failures.push(format!(
                "{}: expected {}, got {found:#?}",
                probe.name,
                if probe.reported { "a report" } else { "none" }
            ));
        }
    }
    let ours = Backend::parse("ours").unwrap();
    let config = Config {
        a: &ours,
        b: &ours,
        threads: 4,
        save_a: None,
        normalize_keys: true,
        fix_check: None,
        dump: true,
        progress: false,
    };
    let cases: Vec<CaseInput> = PROBES
        .iter()
        .zip(&sources)
        .map(|(probe, (once, live))| pair(probe.name, once, live))
        .collect();
    for (probe, result) in PROBES.iter().zip(run(&cases, &config)) {
        if result.crash.is_some() {
            failures.push(format!("{}: crashed: {:?}", probe.name, result.crash));
            continue;
        }
        if result.stats["rendered"].as_bool() != Some(true) {
            failures.push(format!(
                "{}: nothing rendered: {}",
                probe.name, result.stats
            ));
        }
        let logs = result
            .logs
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        // The write reached the page.
        if !logs.contains("NEW") {
            failures.push(format!("{}: the write never showed: {logs}", probe.name));
        }
        if logs.contains("\"error ") {
            failures.push(format!("{}: logged an error: {logs}", probe.name));
        }
        eprintln!(
            "{}: {:?}",
            probe.name,
            result
                .differences
                .iter()
                .map(|difference| (&difference.scenario, &difference.category))
                .collect::<Vec<_>>()
        );
        // A dropped report: the sides never differ. A kept one: side A goes stale.
        let stale = result
            .differences
            .iter()
            .any(|difference| difference.category == "dom");
        if probe.reported != stale || (!probe.reported && !result.differences.is_empty()) {
            failures.push(format!(
                "{}: expected {}, got {:#?}",
                probe.name,
                if probe.reported {
                    "a stale DOM"
                } else {
                    "no difference"
                },
                result.differences
            ));
        }
    }
    eprintln!("context-constancy: {} probes", PROBES.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

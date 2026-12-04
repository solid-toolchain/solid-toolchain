//! How a function is used (`solid_semantic::calls::FunctionUse`, the component list's first
//! answer) against Solid 2.0.4: `solid/no-destructure` on a function that is no component by its
//! uses, and on one that is a component whatever its name.
//!
//! Each probe is a module whose function destructures its parameter (side A), against the same
//! module reading the members where they are used (side B), run by this compiler in the fresh
//! client (DOM, with the harness's update step), the server (SSR, hydratable SSR) and the client
//! hydrating its own server's HTML. A timer the harness fires once the first render settles
//! writes the sources (`"OLD"` becomes `"NEW"`).
//!
//! - **Not a component** (silent): a row renderer (`.map`'s callback, a `<For>` child, a
//!   `mapArray` mapping) or a function only called with fresh arguments. The two sides do not
//!   differ anywhere: what the parameter holds is what a later member read would find.
//! - **A component** (reported): a lowercase key rendered as `<rows.item />` or given to
//!   `<Dynamic component>`, with a prop that changes. The sides differ: the destructured value
//!   stays `"OLD"`.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

const RULE: &str = "solid/no-destructure";

/// A probe: its name, side A (destructured), side B (members read at the use), and whether the
/// rule reports A (the sides must then differ; silent: they must not).
struct Probe {
    name: &'static str,
    destructured: &'static str,
    members: &'static str,
    reported: bool,
    /// Categories a silent probe's sides may differ in, with why (none but element reuse).
    allowed: &'static [&'static str],
}

const PROBES: &[Probe] = &[
    Probe {
        name: "map-row-signal",
        destructured: r#"import { createSignal } from "solid-js";
const [items, setItems] = createSignal([{ label: "OLD" }, { label: "two" }]);
setTimeout(() => setItems([{ label: "NEW" }, { label: "two" }]));
function Row({ label }) { return <li>{label}</li>; }
export const App = () => <ul>{items().map(Row)}</ul>;
"#,
        members: r#"import { createSignal } from "solid-js";
const [items, setItems] = createSignal([{ label: "OLD" }, { label: "two" }]);
setTimeout(() => setItems([{ label: "NEW" }, { label: "two" }]));
function Row(item) { return <li>{item.label}</li>; }
export const App = () => <ul>{items().map(Row)}</ul>;
"#,
        reported: false,
        allowed: &[],
    },
    Probe {
        name: "map-row-store",
        destructured: r#"import { createStore } from "solid-js";
const [st, setSt] = createStore({ items: [{ label: "OLD" }, { label: "two" }] });
setTimeout(() => setSt((d) => { d.items[0].label = "NEW"; }));
function Row({ label }) { return <li>{label}</li>; }
export const App = () => <ul>{st.items.map(Row)}</ul>;
"#,
        members: r#"import { createStore } from "solid-js";
const [st, setSt] = createStore({ items: [{ label: "OLD" }, { label: "two" }] });
setTimeout(() => setSt((d) => { d.items[0].label = "NEW"; }));
function Row(item) { return <li>{item.label}</li>; }
export const App = () => <ul>{st.items.map(Row)}</ul>;
"#,
        reported: false,
        // Destructured, the item's member is read in the `.map`'s own computation, which then
        // runs again on the store write and creates the rows anew; read in the row, only the
        // text updates. The DOM, the markup and every log are the same: only which elements
        // hydration reuses differs.
        allowed: &["hydration"],
    },
    Probe {
        name: "for-row-key",
        destructured: r#"import { For, createSignal } from "solid-js";
const [items, setItems] = createSignal([{ label: "OLD" }, { label: "two" }]);
setTimeout(() => setItems([{ label: "NEW" }, { label: "two" }]));
const forms = { Compiled: ({ label }) => <li>{label}</li> };
export const App = () => <ul><For each={items()}>{forms.Compiled}</For></ul>;
"#,
        members: r#"import { For, createSignal } from "solid-js";
const [items, setItems] = createSignal([{ label: "OLD" }, { label: "two" }]);
setTimeout(() => setItems([{ label: "NEW" }, { label: "two" }]));
const forms = { Compiled: (item) => <li>{item.label}</li> };
export const App = () => <ul><For each={items()}>{forms.Compiled}</For></ul>;
"#,
        reported: false,
        allowed: &[],
    },
    Probe {
        name: "called-with-a-literal",
        destructured: r#"import { createSignal } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
function Card({ title, n }) { return <h1>{title} {n}</h1>; }
export const App = () => <div>{Card({ title: "static", n: t() })}<button onClick={() => Card({ title: t(), n: 1 })}>{t()}</button></div>;
"#,
        members: r#"import { createSignal } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
function Card(props) { return <h1>{props.title} {props.n}</h1>; }
export const App = () => <div>{Card({ title: "static", n: t() })}<button onClick={() => Card({ title: t(), n: 1 })}>{t()}</button></div>;
"#,
        reported: false,
        allowed: &[],
    },
    Probe {
        name: "member-tag",
        destructured: r#"import { createSignal } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
const rows = { item: ({ label }) => <li>{label}</li> };
export const App = () => <ul><rows.item label={t()} /></ul>;
"#,
        members: r#"import { createSignal } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
const rows = { item: (props) => <li>{props.label}</li> };
export const App = () => <ul><rows.item label={t()} /></ul>;
"#,
        reported: true,
        allowed: &[],
    },
    Probe {
        name: "dynamic-component",
        destructured: r#"import { createSignal } from "solid-js";
import { Dynamic } from "@solidjs/web";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
const icons = { close: ({ label }) => <b>{label}</b> };
export const App = () => <p><Dynamic component={icons.close} label={t()} /></p>;
"#,
        members: r#"import { createSignal } from "solid-js";
import { Dynamic } from "@solidjs/web";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
const icons = { close: (props) => <b>{props.label}</b> };
export const App = () => <p><Dynamic component={icons.close} label={t()} /></p>;
"#,
        reported: true,
        allowed: &[],
    },
];

/// The rule on `source`, a TSX module compiled for the DOM, with no type layer.
fn rule(source: &str) -> Vec<Diagnostic> {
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
    let check = solid_check::rule(RULE).unwrap();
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
        path: format!("function-use/{name}.tsx").into(),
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
fn the_component_list_agrees_with_the_runtime() {
    let mut failures = Vec::new();
    for probe in PROBES {
        let found = rule(probe.destructured);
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
        .map(|probe| pair(probe.name, probe.destructured, probe.members))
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
        // The update reached the page: side A or B shows `NEW` somewhere.
        if !logs.contains("NEW") {
            failures.push(format!("{}: the write never showed: {logs}", probe.name));
        }
        if logs.contains("\"error ") {
            failures.push(format!("{}: logged an error: {logs}", probe.name));
        }
        let stale = result
            .differences
            .iter()
            .any(|difference| difference.category == "dom");
        let unexpected: Vec<_> = result
            .differences
            .iter()
            .filter(|difference| {
                !probe.reported && !probe.allowed.contains(&difference.category.as_str())
            })
            .collect();
        eprintln!(
            "{}: {:?}",
            probe.name,
            result
                .differences
                .iter()
                .map(|difference| (&difference.scenario, &difference.category))
                .collect::<Vec<_>>()
        );
        if probe.reported != stale || !unexpected.is_empty() {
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
    eprintln!("function-use: {} probes", PROBES.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

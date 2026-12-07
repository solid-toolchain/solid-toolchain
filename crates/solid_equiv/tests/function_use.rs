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
//! - **Called with primitives only** (`no-destructure` silent): a function every use of which is
//!   a direct call whose arguments are primitive literals or object literals of them. The two
//!   sides do not differ anywhere: the parameter holds what a later member read would find.
//! - **Rendered** (reported): a lowercase key rendered as `<rows.item />` or given to `<Dynamic
//!   component>`, with a prop that changes. The sides differ: the destructured value stays
//!   `"OLD"`.
//! - **Keyed rows** (silent, #109): a function under an object key, PascalCase included, is a
//!   component only where a proven render site renders it (a member tag above). Given to
//!   `<For>` it is a row: `dynamic-tag.bench.tsx`'s accessor items are not stale
//!   (`for-row-accessors`); a store's are (`rev-for-store-key`, a known miss).
//! - **Rows and other calls** (reported, as by the name rule): a `<For>`/`mapArray` row and a
//!   `.map` row in setup code over a store, a call with a store or props value, a call in setup
//!   code that returns early on a signal, a local `map` that renders its argument: each is stale
//!   (the probes of opus-pr116, `rev-*`). A `.map` row inside a JSX expression over a signal is
//!   not stale (the whole map re-runs), yet the name rule still reports it: no use proves where
//!   a row runs (L1, kept).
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
    /// The two sides differ in the DOM: the destructured (or early-returning) side is stale.
    /// Every reported probe is stale but the rows over a signal in JSX, which the name rule
    /// still reports (L1: no use proves where a row runs, opus-pr116 B1).
    stale: bool,
    /// The rule asked; `RULE` when `None`.
    rule: Option<&'static str>,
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
        reported: true,
        stale: false,
        rule: None,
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
        reported: true,
        stale: false,
        rule: None,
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
        // #109: a PascalCase key is no evidence of a component; nothing renders this one.
        reported: false,
        stale: false,
        rule: None,
        allowed: &[],
    },
    Probe {
        name: "called-with-a-literal",
        destructured: r#"import { createSignal } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
function Card({ title, n }) { return <h1>{title} {n}</h1>; }
export const App = () => <div>{Card({ title: "static", n: 1 })}<button onClick={() => Card({ title: "x", n: 2 })}>{t()}</button></div>;
"#,
        members: r#"import { createSignal } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
function Card(props) { return <h1>{props.title} {props.n}</h1>; }
export const App = () => <div>{Card({ title: "static", n: 1 })}<button onClick={() => Card({ title: "x", n: 2 })}>{t()}</button></div>;
"#,
        reported: false,
        stale: false,
        rule: None,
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
        stale: true,
        rule: None,
        allowed: &[],
    },
    // #109, `dynamic-tag.bench.tsx:73`: a row renderer under a PascalCase key, its items
    // holding accessors. Destructuring takes the accessor, which the row calls where it is
    // used: the same as reading the member. Silent.
    Probe {
        name: "for-row-accessors",
        destructured: r#"import { For, createSignal } from "solid-js";
const [label, setLabel] = createSignal("OLD");
setTimeout(() => setLabel("NEW"));
const forms = { Dynamic: ({ label }) => <li title={label()}>{label()}</li> };
export const App = () => <ul><For each={[{ label }]}>{forms.Dynamic}</For></ul>;
"#,
        members: r#"import { For, createSignal } from "solid-js";
const [label, setLabel] = createSignal("OLD");
setTimeout(() => setLabel("NEW"));
const forms = { Dynamic: (row) => <li title={row.label()}>{row.label()}</li> };
export const App = () => <ul><For each={[{ label }]}>{forms.Dynamic}</For></ul>;
"#,
        reported: false,
        stale: false,
        rule: None,
        allowed: &[],
    },
    // A PascalCase key a member tag renders (the object a `const` nothing else reaches): a
    // component, reported, stale.
    Probe {
        name: "member-tag-pascal",
        destructured: r#"import { createSignal } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
const ui = { Item: ({ label }) => <li>{label}</li> };
export const App = () => <ul><ui.Item label={t()} /></ul>;
"#,
        members: r#"import { createSignal } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
const ui = { Item: (props) => <li>{props.label}</li> };
export const App = () => <ul><ui.Item label={t()} /></ul>;
"#,
        reported: true,
        stale: true,
        rule: None,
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
        stale: true,
        rule: None,
        allowed: &[],
    },
    Probe {
        name: "rev-for-store",
        destructured: r#"import { For, createStore } from "solid-js";
const [st, setSt] = createStore({ items: [{ label: "OLD" }, { label: "two" }] });
setTimeout(() => setSt((d) => { d.items[0].label = "NEW"; }));
const Row = ({ label }) => <li>{label}</li>;
export const App = () => <ul><For each={st.items}>{Row}</For></ul>;
"#,
        members: r#"import { For, createStore } from "solid-js";
const [st, setSt] = createStore({ items: [{ label: "OLD" }, { label: "two" }] });
setTimeout(() => setSt((d) => { d.items[0].label = "NEW"; }));
const Row = (item) => <li>{item.label}</li>;
export const App = () => <ul><For each={st.items}>{Row}</For></ul>;
"#,
        reported: true,
        stale: true,
        rule: None,
        allowed: &[],
    },
    Probe {
        name: "rev-for-store-key",
        destructured: r#"import { For, createStore } from "solid-js";
const [st, setSt] = createStore({ items: [{ label: "OLD" }, { label: "two" }] });
setTimeout(() => setSt((d) => { d.items[0].label = "NEW"; }));
const forms = { Compiled: ({ label }) => <li>{label}</li> };
export const App = () => <ul><For each={st.items}>{forms.Compiled}</For></ul>;
"#,
        members: r#"import { For, createStore } from "solid-js";
const [st, setSt] = createStore({ items: [{ label: "OLD" }, { label: "two" }] });
setTimeout(() => setSt((d) => { d.items[0].label = "NEW"; }));
const forms = { Compiled: (item) => <li>{item.label}</li> };
export const App = () => <ul><For each={st.items}>{forms.Compiled}</For></ul>;
"#,
        // #109: silent since a PascalCase key is no evidence, though the row over a store is
        // stale: a known miss, the price of the bench's false positive (`for-row-accessors`).
        // Telling them apart needs a fact that the list holds no store proxy.
        reported: false,
        stale: true,
        rule: None,
        allowed: &[],
    },
    Probe {
        name: "rev-map-in-body-store",
        destructured: r#"import { createStore } from "solid-js";
const [st, setSt] = createStore({ items: [{ label: "OLD" }, { label: "two" }] });
setTimeout(() => setSt((d) => { d.items[0].label = "NEW"; }));
function Row({ label }) { return <li>{label}</li>; }
export function App() { const rows = st.items.map(Row); return <ul>{rows}</ul>; }
"#,
        members: r#"import { createStore } from "solid-js";
const [st, setSt] = createStore({ items: [{ label: "OLD" }, { label: "two" }] });
setTimeout(() => setSt((d) => { d.items[0].label = "NEW"; }));
function Row(item) { return <li>{item.label}</li>; }
export function App() { const rows = st.items.map(Row); return <ul>{rows}</ul>; }
"#,
        reported: true,
        stale: true,
        rule: None,
        allowed: &[],
    },
    Probe {
        name: "rev-maparray-store",
        destructured: r#"import { mapArray, createStore } from "solid-js";
const [st, setSt] = createStore({ items: [{ label: "OLD" }, { label: "two" }] });
setTimeout(() => setSt((d) => { d.items[0].label = "NEW"; }));
const Row = ({ label }) => <li>{label}</li>;
export function App() { const rows = mapArray(() => st.items, Row); return <ul>{rows()}</ul>; }
"#,
        members: r#"import { mapArray, createStore } from "solid-js";
const [st, setSt] = createStore({ items: [{ label: "OLD" }, { label: "two" }] });
setTimeout(() => setSt((d) => { d.items[0].label = "NEW"; }));
const Row = (item) => <li>{item.label}</li>;
export function App() { const rows = mapArray(() => st.items, Row); return <ul>{rows()}</ul>; }
"#,
        reported: true,
        stale: true,
        rule: None,
        allowed: &[],
    },
    Probe {
        name: "rev-call-nested-store",
        destructured: r#"import { createStore } from "solid-js";
const [st, setSt] = createStore({ item: { label: "OLD" } });
setTimeout(() => setSt((d) => { d.item.label = "NEW"; }));
function Card({ item: { label } }) { return <h1>{label}</h1>; }
export function App() { const c = Card({ item: st.item }); return <div>{c}</div>; }
"#,
        members: r#"import { createStore } from "solid-js";
const [st, setSt] = createStore({ item: { label: "OLD" } });
setTimeout(() => setSt((d) => { d.item.label = "NEW"; }));
function Card(props) { return <h1>{props.item.label}</h1>; }
export function App() { const c = Card({ item: st.item }); return <div>{c}</div>; }
"#,
        reported: true,
        stale: true,
        rule: None,
        allowed: &[],
    },
    Probe {
        name: "rev-call-early-return",
        destructured: r#"import { createSignal } from "solid-js";
const [user, setUser] = createSignal("OLD");
setTimeout(() => setUser("NEW"));
function Card({ title }) { if (user() === "OLD") return <h1>OLD</h1>; return <h1>{title}</h1>; }
export function App() { const c = Card({ title: "NEW" }); return <div>{c}</div>; }
"#,
        members: r#"import { createSignal } from "solid-js";
const [user, setUser] = createSignal("OLD");
setTimeout(() => setUser("NEW"));
function Card(props) { return <h1>{user() === "OLD" ? "OLD" : props.title}</h1>; }
export function App() { const c = Card({ title: "NEW" }); return <div>{c}</div>; }
"#,
        reported: true,
        stale: true,
        rule: Some("solid/components-return-once"),
        allowed: &[],
    },
    Probe {
        name: "rev-call-props-value",
        destructured: r#"import { createSignal } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
function B({ p: { label } }) { return <li>{label}</li>; }
function Mid(props) { const b = B({ p: props }); return <ul>{b}</ul>; }
export const App = () => <Mid label={t()} />;
"#,
        members: r#"import { createSignal } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
function B(o) { return <li>{o.p.label}</li>; }
function Mid(props) { const b = B({ p: props }); return <ul>{b}</ul>; }
export const App = () => <Mid label={t()} />;
"#,
        reported: true,
        stale: true,
        rule: None,
        allowed: &[],
    },
    Probe {
        name: "rev-custom-map",
        destructured: r#"import { createSignal, createComponent } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
const A = ({ label }) => <li>{label}</li>;
const lib = { map(f) { return createComponent(f, { get label() { return t(); } }); } };
export const App = () => <ul>{lib.map(A)}</ul>;
"#,
        members: r#"import { createSignal, createComponent } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
const A = (props) => <li>{props.label}</li>;
const lib = { map(f) { return createComponent(f, { get label() { return t(); } }); } };
export const App = () => <ul>{lib.map(A)}</ul>;
"#,
        reported: true,
        stale: true,
        rule: None,
        allowed: &[],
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
        let found = rule(probe.rule.unwrap_or(RULE), probe.destructured);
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
                !probe.stale && !probe.allowed.contains(&difference.category.as_str())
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
        if probe.stale != stale || !unexpected.is_empty() {
            failures.push(format!(
                "{}: expected {}, got {:#?}",
                probe.name,
                if probe.stale {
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

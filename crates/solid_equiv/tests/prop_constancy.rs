//! Per-prop constancy (`solid_semantic::prop_constancy`, facts-gaps F12/L7, #145) against Solid
//! 2.0.4: a rule that drops its props-premise report where every render site passes a constant
//! or a value the compiler writes plain, and keeps it where one site does not.
//!
//! Each probe is a module whose component reads its props once (side A: a `const` of a prop, a
//! destructured parameter, an early return on a prop), against the same module reading them
//! where they are used (side B), run by this compiler in the fresh client (DOM, with the
//! harness's update step), the server (SSR, hydratable SSR) and the client hydrating its own
//! server's HTML. A timer the harness fires once the first render settles writes the module's
//! signal (`"OLD"` becomes `"NEW"`); every module shows that signal, so the write is seen.
//!
//! - **Dropped** (the rule silent): the component is rendered only by this module's tags, each
//!   passing a literal, a module constant, text children or nothing at the key; `merge`'s
//!   default is a literal. Or (#145) each passing a value the compiler writes as a plain data
//!   property: a keyed `<For>`'s item, a `<Show keyed>` parameter, a forwarded `ctx={ctx}`, a
//!   `let` the timer reassigns. The sides do not differ anywhere: the prop never changes.
//! - **Kept** (reported): one tag passes the signal at the key, a tag spreads an object whose
//!   getter reads it, a site's value under `merge` reads it, children are an expression of it,
//!   the component writes its own prop (directly, through `Object.assign`, or a helper it hands
//!   the props object to: opus-pr151 B1). The sides differ:
//!   side A keeps `"OLD"` (or the branch taken first).
//!
//! `solid/no-module-scope-reactive-primitive` does not ask the fact: a constant prop written
//! into module-scope state still leaks between requests (`no_module_scope_reactive_primitive.rs`,
//! its constant-prop probes).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

/// A probe: its rule, side A (read once), side B (read where used), and whether the rule
/// reports A (the sides must then differ; silent: they must not).
struct Probe {
    name: &'static str,
    rule: &'static str,
    once: &'static str,
    live: &'static str,
    reported: bool,
}

/// The module's signal, written once by the harness's timer, and shown by `App`.
const SIGNAL: &str = r#"import { createSignal, merge } from "solid-js";
const [t, setT] = createSignal("OLD");
setTimeout(() => setT("NEW"));
const LABEL = "label";
"#;

const PROBES: &[Probe] = &[
    // facts-gaps L7.
    Probe {
        name: "l7-literals",
        rule: "solid/reactivity",
        once: r#"function Label(props) { const text = props.text; return <b>{text}</b>; }
export const App = () => <p><Label text="hello" /><Label text={LABEL} /><Label />{t()}</p>;
"#,
        live: r#"function Label(props) { return <b>{props.text}</b>; }
export const App = () => <p><Label text="hello" /><Label text={LABEL} /><Label />{t()}</p>;
"#,
        reported: false,
    },
    Probe {
        name: "l7-one-expression",
        rule: "solid/reactivity",
        once: r#"function Label(props) { const text = props.text; return <b>{text}</b>; }
export const App = () => <p><Label text="hello" /><Label text={t()} /></p>;
"#,
        live: r#"function Label(props) { return <b>{props.text}</b>; }
export const App = () => <p><Label text="hello" /><Label text={t()} /></p>;
"#,
        reported: true,
    },
    Probe {
        name: "l7-spread",
        rule: "solid/reactivity",
        once: r#"function Label(props) { const text = props.text; return <b>{text}</b>; }
const o = { get text() { return t(); } };
export const App = () => <p><Label text="hello" /><Label {...o} /></p>;
"#,
        live: r#"function Label(props) { return <b>{props.text}</b>; }
const o = { get text() { return t(); } };
export const App = () => <p><Label text="hello" /><Label {...o} /></p>;
"#,
        reported: true,
    },
    // #145: values the compiler passes plain.
    Probe {
        name: "plain-keyed-for-item",
        rule: "solid/reactivity",
        once: r#"import { For } from "solid-js";
function Label(props) { const text = props.text; return <li>{text}</li>; }
export const App = () => <ul><For each={[t(), "x"]}>{(item) => <Label text={item} />}</For></ul>;
"#,
        live: r#"import { For } from "solid-js";
function Label(props) { return <li>{props.text}</li>; }
export const App = () => <ul><For each={[t(), "x"]}>{(item) => <Label text={item} />}</For></ul>;
"#,
        reported: false,
    },
    Probe {
        name: "plain-keyed-show",
        rule: "solid/reactivity",
        once: r#"import { Show } from "solid-js";
function Editor(props) { const id = props.id; return <b>{id}</b>; }
export const App = () => <p><Show when={t()} keyed>{(id) => <Editor id={id} />}</Show></p>;
"#,
        live: r#"import { Show } from "solid-js";
function Editor(props) { return <b>{props.id}</b>; }
export const App = () => <p><Show when={t()} keyed>{(id) => <Editor id={id} />}</Show></p>;
"#,
        reported: false,
    },
    Probe {
        name: "plain-forwarded-ctx",
        rule: "solid/reactivity",
        once: r#"import { For, Show } from "solid-js";
function Tree(props) { const ctx = props.ctx; return <i>{ctx.name(props.node)}<For each={props.node.kids}>{(kid) => <Tree ctx={ctx} node={kid} />}</For></i>; }
const root = () => ({ n: t(), kids: [{ n: "a", kids: [] }, { n: "b", kids: [] }] });
export const App = () => <p><Show when={root()} keyed>{(r) => <Tree ctx={{ name: (n) => n.n + "/" + t() }} node={r} />}</Show></p>;
"#,
        live: r#"import { For, Show } from "solid-js";
function Tree(props) { return <i>{props.ctx.name(props.node)}<For each={props.node.kids}>{(kid) => <Tree ctx={props.ctx} node={kid} />}</For></i>; }
const root = () => ({ n: t(), kids: [{ n: "a", kids: [] }, { n: "b", kids: [] }] });
export const App = () => <p><Show when={root()} keyed>{(r) => <Tree ctx={{ name: (n) => n.n + "/" + t() }} node={r} />}</Show></p>;
"#,
        reported: false,
    },
    Probe {
        name: "plain-let-reassigned",
        rule: "solid/reactivity",
        once: r#"let v = "first";
setTimeout(() => { v = "second"; });
function Label(props) { const text = props.text; return <b>{text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        live: r#"let v = "first";
setTimeout(() => { v = "second"; });
function Label(props) { return <b>{props.text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        reported: false,
    },
    Probe {
        name: "plain-prop-written",
        rule: "solid/reactivity",
        once: r#"let v = "first";
function Label(props) { const text = props.text; props.text = "second"; return <b>{text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        live: r#"let v = "first";
function Label(props) { props.text = "second"; return <b>{props.text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        reported: true,
    },
    // opus-pr151 B1: a write not through `props.k = …`.
    Probe {
        name: "plain-prop-object-assign",
        rule: "solid/reactivity",
        once: r#"let v = "first";
function Label(props) { const text = props.text; Object.assign(props, { text: "second" }); return <b>{text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        live: r#"let v = "first";
function Label(props) { Object.assign(props, { text: "second" }); return <b>{props.text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        reported: true,
    },
    Probe {
        name: "plain-prop-handed-to-helper",
        rule: "solid/reactivity",
        once: r#"let v = "first";
function mut(o) { o.text = "second"; }
function Label(props) { const text = props.text; mut(props); return <b>{text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        live: r#"let v = "first";
function mut(o) { o.text = "second"; }
function Label(props) { mut(props); return <b>{props.text}</b>; }
export const App = () => <p><Label text={v} />{t()}</p>;
"#,
        reported: true,
    },
    Probe {
        name: "plain-destructured-object-assign",
        rule: "solid/no-destructure",
        once: r#"let v = "first";
function Card(props) { const { title } = props; Object.assign(props, { title: "second" }); return <h1>{title}</h1>; }
export const App = () => <div><Card title={v} />{t()}</div>;
"#,
        live: r#"let v = "first";
function Card(props) { Object.assign(props, { title: "second" }); return <h1>{props.title}</h1>; }
export const App = () => <div><Card title={v} />{t()}</div>;
"#,
        reported: true,
    },
    Probe {
        name: "merge-defaults",
        rule: "solid/reactivity",
        once: r#"function Mod(props) { const m = merge({ size: "two" }, props); const size = m.size; return <i>{size}</i>; }
export const App = () => <p><Mod /><Mod size="three" />{t()}</p>;
"#,
        live: r#"function Mod(props) { const m = merge({ size: "two" }, props); return <i>{m.size}</i>; }
export const App = () => <p><Mod /><Mod size="three" />{t()}</p>;
"#,
        reported: false,
    },
    Probe {
        name: "merge-site-expression",
        rule: "solid/reactivity",
        once: r#"function Mod(props) { const m = merge({ size: "two" }, props); const size = m.size; return <i>{size}</i>; }
export const App = () => <p><Mod /><Mod size={t()} /></p>;
"#,
        live: r#"function Mod(props) { const m = merge({ size: "two" }, props); return <i>{m.size}</i>; }
export const App = () => <p><Mod /><Mod size={t()} /></p>;
"#,
        reported: true,
    },
    Probe {
        name: "destructured-literals",
        rule: "solid/no-destructure",
        once: r#"function Card({ title, n = 1 }) { return <h1>{title} {n}</h1>; }
export const App = () => <div><Card title="a" /><Card title="b" n={2} />{t()}</div>;
"#,
        live: r#"function Card(props) { return <h1>{props.title} {props.n ?? 1}</h1>; }
export const App = () => <div><Card title="a" /><Card title="b" n={2} />{t()}</div>;
"#,
        reported: false,
    },
    Probe {
        name: "destructured-expression",
        rule: "solid/no-destructure",
        once: r#"function Card({ title }) { return <h1>{title}</h1>; }
export const App = () => <div><Card title="a" /><Card title={t()} /></div>;
"#,
        live: r#"function Card(props) { return <h1>{props.title}</h1>; }
export const App = () => <div><Card title="a" /><Card title={t()} /></div>;
"#,
        reported: true,
    },
    Probe {
        name: "early-return-text-children",
        rule: "solid/components-return-once",
        once: r#"function Box(props) { if (props.children === "NEW" || props.off) return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box>OLD</Box><Box>x</Box><Box off={false} />{t()}</div>;
"#,
        live: r#"function Box(props) { return <>{props.children === "NEW" || props.off ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box>OLD</Box><Box>x</Box><Box off={false} />{t()}</div>;
"#,
        reported: false,
    },
    Probe {
        name: "early-return-expression-children",
        rule: "solid/components-return-once",
        once: r#"function Box(props) { if (props.children === "NEW") return <s>gone</s>; return <u>shown</u>; }
export const App = () => <div><Box>x</Box><Box>{t()}</Box>{t()}</div>;
"#,
        live: r#"function Box(props) { return <>{props.children === "NEW" ? <s>gone</s> : <u>shown</u>}</>; }
export const App = () => <div><Box>x</Box><Box>{t()}</Box>{t()}</div>;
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
        path: format!("prop-constancy/{name}.tsx").into(),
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
fn prop_constancy_agrees_with_the_runtime() {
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
    eprintln!("prop-constancy: {} probes", PROBES.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

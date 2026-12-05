//! Research C6 (#189): `solid/components-return-once` on a narrowed `if` at the top of a
//! component's body (its test reads a plain signal proven never to change, `Calls::never`)
//! whose taken branch returns a choice made once, not written in the return directly: a
//! `const` holding it (JSX branches included, `Snapshot::rendered`), a derived function's call
//! (`Captures::derived`), a sequence ending in one. Held to Solid 2.0.4.
//!
//! Each probe is a module whose `App` (or `Child`) returns the choice as the rule sees it (side
//! A) against deciding the same choice inside JSX (side B: `<>{…}</>`), run by this compiler in
//! the fresh client (DOM, with the harness's update step), the server (SSR, hydratable SSR) and
//! the client hydrating its own server's HTML. The choice's test reads a signal of the
//! component that a timer it registers writes, which the harness fires once the first render
//! settles.
//!
//! - **Reported, stale** (silent on `main`): the component returns once, and side B's DOM moves
//!   when the timer writes the signal while side A's keeps the branch chosen first. In a
//!   `<Show>` too (each mount its own signal).
//! - **Silent, equal**: every false report the review of the first version found (`sol-c6`):
//!   a decision that never flips (a comparison, a read compared with itself, a call, two
//!   writes netting to the initial value in one batch), branches that render the same (a
//!   nested choice over the same read, one tag spelled two ways, nothing both ways, beside a
//!   visible tail), a return that never runs (after an earlier guard always taken, in a dead
//!   enclosing `if`, in a dead `else if`), and server-only paths (an ancestor, the test, the
//!   only writer); and a write of the same truthiness, a writer never attached, an effect
//!   writing the initial value, the branch never taken, a prop constant at every site (fact
//!   C1). Side B may re-create a node of the same markup (the `hydration` category alone): no
//!   DOM difference.
//! - **Silent, stale** (lost recall, not a false report): branches of one tag apart in a
//!   child's text, a signal of the module, a prop under the props premise, the choice read in a
//!   tracked JSX slot (`reactivity`'s, which does not follow a rendered snapshot yet).
//! - **`main`'s answer, reported, equal** (pre-existing, not widened): a choice returned
//!   directly in the branch the narrowed test never takes.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, run};
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};

const CRO: &str = "solid/components-return-once";

/// A narrowed signal `a` (its setter's only use never runs: `false` on every read), a helper
/// that always returns `true`, and a signal of the module a timer writes.
const HEAD: &str = r#"import { createSignal, createEffect, Show } from "solid-js";
import { isServer } from "@solidjs/web";
const [a, setA] = createSignal(false);
function never() { setA(true); }
function keep(_on: boolean) { return true; }
const [m, setM] = createSignal(false);
setTimeout(() => setM(true));
"#;

/// The component's signal `b`, `false`, which a timer it registers writes `true`.
const SIGNAL: &str = "const [b, setB] = createSignal(false);\n  setTimeout(() => setB(true));\n  ";

/// A choice of different native tags over `b`.
const CHOICE: &str = "b() ? <i>x</i> : <b>y</b>";

/// `(name, side A's App body, side B's, reported, stale)`. `{S}` is [`SIGNAL`], `{C}`
/// [`CHOICE`].
const PROBES: &[(&str, &str, &str, bool, bool)] = &[
    // Reported, stale.
    (
        "held-jsx",
        "{S}const r = {C};\n  if (!a()) return r;\n  return <u>no</u>;",
        "{S}if (!a()) return <>{{C}}</>;\n  return <u>no</u>;",
        true,
        true,
    ),
    (
        "held-jsx-else",
        "{S}const r = {C};\n  if (a()) return <u>no</u>;\n  else return r;",
        "{S}if (a()) return <u>no</u>;\n  else return <>{{C}}</>;",
        true,
        true,
    ),
    (
        "held-jsx-block",
        "{S}const r = {C};\n  if (!a()) { void 0; return r; }\n  return <u>no</u>;",
        "{S}if (!a()) { void 0; return <>{{C}}</>; }\n  return <u>no</u>;",
        true,
        true,
    ),
    (
        "held-text",
        "{S}const r = b() ? \"x\" : \"y\";\n  if (!a()) return r;\n  return <u>no</u>;",
        "{S}if (!a()) return <>{b() ? \"x\" : \"y\"}</>;\n  return <u>no</u>;",
        true,
        true,
    ),
    (
        "held-element-or-nothing",
        "{S}const r = !b() ? <i>x</i> : null;\n  if (!a()) return r;\n  return <u>no</u>;",
        "{S}if (!a()) return <>{!b() ? <i>x</i> : null}</>;\n  return <u>no</u>;",
        true,
        true,
    ),
    (
        "held-and",
        "{S}const r = !b() && <i>x</i>;\n  if (!a()) return r;\n  return <u>no</u>;",
        "{S}if (!a()) return <>{!b() && <i>x</i>}</>;\n  return <u>no</u>;",
        true,
        true,
    ),
    (
        "held-or",
        "{S}const r = b() || <i>x</i>;\n  if (!a()) return r;\n  return <u>no</u>;",
        "{S}if (!a()) return <>{b() || <i>x</i>}</>;\n  return <u>no</u>;",
        true,
        true,
    ),
    (
        "sequence",
        "{S}if (!a()) return (void 0, {C});\n  return <u>no</u>;",
        "{S}if (!a()) return <>{(void 0, {C})}</>;\n  return <u>no</u>;",
        true,
        true,
    ),
    (
        "derived-call",
        "{S}const pick = () => {C};\n  if (!a()) return pick();\n  return <u>no</u>;",
        "{S}const pick = () => {C};\n  if (!a()) return <>{pick()}</>;\n  return <u>no</u>;",
        true,
        true,
    ),
    (
        "timer-function-delay",
        "const [b, setB] = createSignal(false);\n  setTimeout(function () { setB(true); }, 5);\n  const r = {C};\n  if (!a()) return r;\n  return <u>no</u>;",
        "const [b, setB] = createSignal(false);\n  setTimeout(function () { setB(true); }, 5);\n  if (!a()) return <>{{C}}</>;\n  return <u>no</u>;",
        true,
        true,
    ),
    // Silent, equal: the review's false reports.
    (
        "no-flip-numeric-comparison",
        "const [n, setN] = createSignal(1);\n  setTimeout(() => setN(2));\n  const r = n() > 0 ? <i>x</i> : <b>y</b>;\n  if (!a()) return r;\n  return <u>no</u>;",
        "const [n, setN] = createSignal(1);\n  setTimeout(() => setN(2));\n  if (!a()) return <>{n() > 0 ? <i>x</i> : <b>y</b>}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "no-flip-self-comparison",
        "{S}const r = b() === b() ? <i>x</i> : <b>y</b>;\n  if (!a()) return r;\n  return <u>no</u>;",
        "{S}if (!a()) return <>{b() === b() ? <i>x</i> : <b>y</b>}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "no-flip-hardcoded-call-result",
        "{S}if (!a()) return (void 0, keep(b()) ? <i>x</i> : <b>y</b>);\n  return <u>no</u>;",
        "{S}if (!a()) return <>{(void 0, keep(b()) ? <i>x</i> : <b>y</b>)}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "two-writes-one-batch",
        "const [b, setB] = createSignal(false);\n  setTimeout(() => { setB(true); setB(false); });\n  const r = {C};\n  if (!a()) return r;\n  return <u>no</u>;",
        "const [b, setB] = createSignal(false);\n  setTimeout(() => { setB(true); setB(false); });\n  if (!a()) return <>{{C}}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "nested-correlated",
        "{S}const r = b() ? <i>x</i> : b() ? <b>y</b> : <i>x</i>;\n  if (!a()) return r;\n  return <u>no</u>;",
        "{S}if (!a()) return <>{b() ? <i>x</i> : b() ? <b>y</b> : <i>x</i>}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "different-ast-same-markup",
        "{S}const r = b() ? <i title=\"x\" /> : <i title={\"x\"} />;\n  if (!a()) return r;\n  return <u>no</u>;",
        "{S}if (!a()) return <>{b() ? <i title=\"x\" /> : <i title={\"x\"} />}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "conditional-invisible",
        "{S}const r = b() ? false : null;\n  if (!a()) return <>{r}<u>tail</u></>;\n  return <u>no</u>;",
        "{S}if (!a()) return <>{b() ? false : null}<u>tail</u></>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "logical-invisible",
        "{S}const r = b() && true;\n  if (!a()) return <>{r}<u>tail</u></>;\n  return <u>no</u>;",
        "{S}if (!a()) return <>{b() && true}<u>tail</u></>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "earlier-if-in-component",
        "{S}const r = {C};\n  if (!a()) return <u>skip</u>;\n  if (!a()) return r;\n  return <u>no</u>;",
        "{S}if (!a()) return <u>skip</u>;\n  if (!a()) return <>{{C}}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "dead-enclosing-held-if",
        "{S}const r = {C};\n  if (a()) { if (!a()) return r; }\n  return <u>no</u>;",
        "{S}if (a()) { if (!a()) return <>{{C}}</>; }\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "dead-else-if",
        "{S}const r = {C};\n  if (!a()) return <u>skip</u>;\n  else if (!a()) return r;\n  return <u>no</u>;",
        "{S}if (!a()) return <u>skip</u>;\n  else if (!a()) return <>{{C}}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "server-only-ancestor",
        "{S}const r = {C};\n  if (isServer) { if (!a()) return r; }\n  return <u>no</u>;",
        "{S}if (isServer) { if (!a()) return <>{{C}}</>; }\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "server-only-choice-test",
        "{S}const r = b() && isServer ? <i>x</i> : <b>y</b>;\n  if (!a()) return r;\n  return <u>no</u>;",
        "{S}if (!a()) return <>{b() && isServer ? <i>x</i> : <b>y</b>}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "server-only-writer",
        "const [b, setB] = createSignal(false);\n  if (isServer) setTimeout(() => setB(true));\n  const r = {C};\n  if (!a()) return r;\n  return <u>no</u>;",
        "const [b, setB] = createSignal(false);\n  if (isServer) setTimeout(() => setB(true));\n  if (!a()) return <>{{C}}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    // Silent, equal: further attempts.
    (
        "same-truthiness-write",
        "const [b, setB] = createSignal(false);\n  setTimeout(() => setB(0 as any));\n  const r = {C};\n  if (!a()) return r;\n  return <u>no</u>;",
        "const [b, setB] = createSignal(false);\n  setTimeout(() => setB(0 as any));\n  if (!a()) return <>{{C}}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "handler-never-attached",
        "const [b, setB] = createSignal(false);\n  const flip = () => setB(true);\n  const r = {C};\n  if (!a()) return r;\n  return <u>no</u>;",
        "const [b, setB] = createSignal(false);\n  const flip = () => setB(true);\n  if (!a()) return <>{{C}}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "effect-writes-initial",
        "const [b, setB] = createSignal(false);\n  createEffect(() => b(), () => setB(false));\n  const r = {C};\n  if (!a()) return r;\n  return <u>no</u>;",
        "const [b, setB] = createSignal(false);\n  createEffect(() => b(), () => setB(false));\n  if (!a()) return <>{{C}}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    (
        "dead-branch",
        "{S}const r = {C};\n  if (a()) return r;\n  return <u>no</u>;",
        "{S}if (a()) return <>{{C}}</>;\n  return <u>no</u>;",
        false,
        false,
    ),
    // Silent, stale: lost recall.
    (
        "same-tag-child-text",
        "{S}const r = b() ? <i>x</i> : <i>y</i>;\n  if (!a()) return r;\n  return <u>no</u>;",
        "{S}if (!a()) return <>{b() ? <i>x</i> : <i>y</i>}</>;\n  return <u>no</u>;",
        false,
        true,
    ),
    (
        "module-signal",
        "const r = m() ? <i>x</i> : <b>y</b>;\n  if (!a()) return r;\n  return <u>no</u>;",
        "if (!a()) return <>{m() ? <i>x</i> : <b>y</b>}</>;\n  return <u>no</u>;",
        false,
        true,
    ),
    (
        "tracked-slot",
        "{S}const r = {C};\n  if (!a()) return <p>{r}</p>;\n  return <u>no</u>;",
        "{S}if (!a()) return <p>{{C}}</p>;\n  return <u>no</u>;",
        false,
        true,
    ),
    // `main`'s answer, not widened: reported, equal (the branch never runs).
    (
        "main-fp-direct-dead-branch",
        "{S}if (a()) return {C};\n  return <u>no</u>;",
        "{S}if (a()) return <>{{C}}</>;\n  return <u>no</u>;",
        true,
        false,
    ),
];

/// `(name, the module's App and an `export ` for `Child` or not, Child's body before its
/// return, the choice, reported, stale)`: `Child` returns `r`, side A, or the choice in a
/// fragment, side B.
const CHILD_PROBES: &[(&str, &str, &str, &str, bool, bool)] = &[
    // A `<Show>` around the component: each mount reads its own signal, written later.
    (
        "show-wrapped",
        "export function App() {\n  const [show] = createSignal(true);\n  return <div><Show when={show()}><Child /></Show></div>;\n}\n",
        "{S}",
        "{C}",
        true,
        true,
    ),
    // A prop under the props premise: not followed (stale).
    (
        "prop-exported",
        "export function App() {\n  const [on, setOn] = createSignal(false);\n  setTimeout(() => setOn(true));\n  return <Child on={on()} />;\n}\nexport ",
        "",
        "props.on ? <i>x</i> : <b>y</b>",
        false,
        true,
    ),
    // A prop every site passes the same constant (fact C1).
    (
        "prop-constant-sites",
        "export function App() {\n  return <div><Child on={true} /><Child on={true} /></div>;\n}\n",
        "",
        "props.on ? <i>x</i> : <b>y</b>",
        false,
        false,
    ),
];

fn fill(text: &str) -> String {
    text.replace("{S}", SIGNAL).replace("{C}", CHOICE)
}

fn module(body: &str) -> String {
    format!("{HEAD}export function App() {{\n  {}\n}}\n", fill(body))
}

fn child(app: &str, local: &str, returned: &str) -> String {
    format!(
        "{HEAD}{app}function Child(props) {{\n  {}if (!a()) return {returned};\n  return <u>no</u>;\n}}\n",
        fill(local)
    )
}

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
    let check = solid_check::rule(CRO).unwrap();
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

fn pair(name: &str, source: &str, other: &str) -> CaseInput {
    let input = |source: &str| Input {
        path: format!("snapshot-choice/{name}.tsx").into(),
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
fn a_choice_made_once_and_returned_goes_stale() {
    let mut probes: Vec<(String, String, String, bool, bool)> = PROBES
        .iter()
        .map(|&(name, a, b, reported, stale)| {
            (name.to_owned(), module(a), module(b), reported, stale)
        })
        .collect();
    for &(name, app, local, choice, reported, stale) in CHILD_PROBES {
        let choice = fill(choice);
        probes.push((
            name.to_owned(),
            child(app, &format!("{local}const r = {choice};\n  "), "r"),
            child(app, local, &format!("<>{{{choice}}}</>")),
            reported,
            stale,
        ));
    }
    let mut failures = Vec::new();
    for (name, a, _, reported, _) in &probes {
        let found = rule(a);
        if found.is_empty() == *reported {
            failures.push(format!(
                "{name}: expected {}, got {found:#?}",
                if *reported { "a report" } else { "none" }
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
    let cases: Vec<CaseInput> = probes
        .iter()
        .map(|(name, a, b, ..)| pair(name, a, b))
        .collect();
    for ((name, .., stale), result) in probes.iter().zip(run(&cases, &config)) {
        if result.crash.is_some() {
            failures.push(format!("{name}: crashed: {:?}", result.crash));
            continue;
        }
        if result.stats["rendered"].as_bool() != Some(true) {
            failures.push(format!("{name}: nothing rendered: {}", result.stats));
        }
        let logs = result
            .logs
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        if logs.contains("\"error ") {
            failures.push(format!("{name}: logged an error: {logs}"));
        }
        // Stale: side B's DOM differs. A node side B re-creates with the same markup (the
        // `hydration` category alone: `same-branches`) is no stale DOM.
        let found = result
            .differences
            .iter()
            .any(|difference| difference.category == "dom");
        eprintln!(
            "{name}: {:?}",
            result
                .differences
                .iter()
                .map(|difference| (&difference.scenario, &difference.category))
                .collect::<Vec<_>>()
        );
        if *stale != found {
            failures.push(format!(
                "{name}: expected {}, got {:#?}",
                if *stale {
                    "a stale DOM"
                } else {
                    "no difference"
                },
                result.differences
            ));
        }
    }
    eprintln!("snapshot-choice: {} probes", probes.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

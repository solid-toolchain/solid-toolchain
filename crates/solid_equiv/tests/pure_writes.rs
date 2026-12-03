//! `solid/no-write-in-pure-computation` and the Solid component prop table
//! (`solid_semantic::calls::SolidComponent::reads`, FACTS2 S) against Solid 2.0.4's
//! development build, the oracle the merge gates of #10 used (`gate-pr10.md` …
//! `gate6-pr10.md`; production never throws): their probes, checked in.
//!
//! - **Writes.** Each probe module writes a signal as `__w("k"), setN(1), __ok("k")`; the
//!   runner (`runner/dev_writes.cjs`) renders it under `createRoot`, flushes, runs its optional
//!   `after()`, disposes and flushes, with a foreign `lib.js` (`Wrapper`, `register`, `wrap`,
//!   `box`/`drainBox`) that reads what it is given in its own cleanups. Every write the rule
//!   reports throws `REACTIVE_WRITE_IN_OWNED_SCOPE` there (a hit with no ok); a silent one may
//!   throw (a missed report is allowed) or run.
//! - **The table.** For each component and prop, a probe builds the element and never inserts
//!   it: a prop read in the component's own memo ([`ReadIn::OwnMemo`]) or when it is created
//!   ([`ReadIn::Eager`]) is read anyway (an eager memo computes when created), a lazy or
//!   handed-out one ([`ReadIn::Lazy`], [`ReadIn::PassedOn`]) is not.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Document, Severity};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::{ReadIn, SolidComponent};

const HEADER: &str = r#"import { createRoot, createSignal, createMemo, createEffect, createRenderEffect, untrack, runWithOwner, Show, Switch, Match, For, Repeat, Errored, Loading, Reveal } from "solid-js";
import { Dynamic, Portal, NoHydration, Hydration } from "@solidjs/web";
import { Wrapper, register, wrap, box, drainBox } from "./lib.js";
const [n, setN] = createSignal(0);
const [on, setOn] = createSignal(true);
const Bye = () => {
  __w("bye"), setN(1), __ok("bye");
  return null;
};
"#;

/// What every write probe ends with: the module renders its own `App` (a tag of this module,
/// as the gates' modules did), and hands the runner its disposer.
const FOOTER: &str = r#"
let disposeRoot;
createRoot((d) => {
  disposeRoot = d;
  return <App />;
});
export const dispose = () => disposeRoot();
"#;

/// The write probes (id, the module's body after the header).
const WRITES: &[(&str, &str)] = &[
    // Controls: reported, and the development build throws.
    ("c0 div", "const App = () => <div><Bye /></div>;"),
    (
        "c1 memo",
        r#"const App = () => { createMemo(() => { __w("m"), setN(1), __ok("m"); return 1; }); return null; }"#,
    ),
    (
        "c2 effect compute",
        r#"const App = () => { createEffect(() => { __w("e"), setN(1), __ok("e"); }, () => {}); return null; }"#,
    ),
    (
        "c3 render effect compute",
        r#"const App = () => { createRenderEffect(() => { __w("re"), setN(1), __ok("re"); }, () => {}); return null; }"#,
    ),
    (
        "h2 contained Show",
        "const App = () => <div><Show when={on()}><Bye /></Show></div>;",
    ),
    (
        "h4 contained Switch",
        "const App = () => <div><Switch><Match when={on()}><Bye /></Match></Switch></div>;",
    ),
    (
        "h7 Show fallback",
        "const App = () => <div><Show when={false} fallback={<Bye />}>x</Show></div>;",
    ),
    (
        "k6 Switch fallback",
        "const App = () => <div><Switch fallback={<Bye />}><Match when={false}>x</Match></Switch></div>;",
    ),
    (
        "k9 fragment Match",
        "const App = () => <div><Switch><><Match when={on()}><Bye /></Match></></Switch></div>;",
    ),
    (
        "h15 conditional",
        "const App = () => <div>{on() ? <Bye /> : null}</div>;",
    ),
    (
        "b9 nested flow",
        "const App = () => <div><Show when={on()}><Switch><Match when={true}><p><Show when={true}><Bye /></Show></p></Match></Switch></Show></div>;",
    ),
    // B4: a site in a foreign component's props or children (silent; the write runs in its
    // cleanup).
    (
        "n8 Wrapper children",
        "const App = () => <Wrapper><Bye /></Wrapper>;",
    ),
    (
        "a3 stored then passed",
        "const App = () => { const el = <div><Show when={on()}><Bye /></Show></div>; return <Wrapper>{el}</Wrapper>; }",
    ),
    // B5: `For` reads lazily, a stray `Match` hands its props out (silent).
    (
        "b1 For fallback",
        "const App = () => { const list = <For each={[]} fallback={<Bye />}>{(x) => x}</For>; return <Wrapper>{list}</Wrapper>; }",
    ),
    (
        "b2 stray Match",
        "const App = () => { const m = <Match when={true}><Bye /></Match>; return <Wrapper>{m}</Wrapper>; }",
    ),
    (
        "b10 Match as farewell",
        "const App = () => { const m = <Match when={true} children={<Bye />} />; return <Wrapper farewell={m} />; }",
    ),
    // B6: a `Match` inside a `Switch`'s `{…}` (silent).
    (
        "n1 wrapped Match",
        "const App = () => <div><Switch>{wrap(<Match when={false}><Bye /></Match>)}</Switch></div>;",
    ),
    (
        "n3 boxed Match",
        "const App = () => { drainBox(); return <div><Switch>{(box.m = <Match when={false}><Bye /></Match>)}</Switch></div>; }",
    ),
    (
        "n27 mapped Match",
        "const App = () => <div><Switch>{[<Match when={false}><Bye /></Match>].map(wrap)}</Switch></div>;",
    ),
    // B7: a flow whose value is not held by a native element (silent).
    (
        "h11 uncontained Show",
        "const App = () => { const s = <Show when={on()}><Bye /></Show>; return <Wrapper>{s}</Wrapper>; }",
    ),
    (
        "h13 fragment memo",
        "const App = () => { const f = <>{on() ? <Bye /> : null}</>; return <Wrapper>{f}</Wrapper>; }",
    ),
    // Not pure scopes, or no write reached (silent).
    (
        "effect half",
        r#"const App = () => { createEffect(() => on(), () => { __w("eh"), setN(1), __ok("eh"); }); return null; }"#,
    ),
    (
        "runWithOwner null",
        r#"const App = () => { createMemo(() => { runWithOwner(null, () => { __w("rw"), setN(1), __ok("rw"); }); return 1; }); return null; }"#,
    ),
    (
        "handler",
        r#"const App = () => <button onClick={() => { __w("h"), setN(1), __ok("h"); }} />;"#,
    ),
    (
        "IIFE in a memo",
        r#"const App = () => { createMemo(() => { (() => { __w("i"), setN(1), __ok("i"); })(); return 1; }); return null; }"#,
    ),
    (
        "p66 parameter default",
        r#"function Def(props = (__w("d"), setN(1), __ok("d"), {})) { return null; }
const App = () => <div><Def /></div>;"#,
    ),
    (
        "b6 toggled Show",
        "const App = () => <div><Show when={on()}><Bye /></Show></div>;\nexport function after() { setOn(false); setOn(true); }",
    ),
];

/// The table's probes: (component, prop, the element built and never inserted, with the prop
/// read through `__r("Component.prop")`).
const TABLE: &[(&str, &str, &str)] = &[
    (
        "Show",
        "when",
        r#"<Show when={(__r("Show.when"), true)}>x</Show>"#,
    ),
    (
        "Show",
        "children",
        r#"<Show when={true}>{(__r("Show.children"), "x")}</Show>"#,
    ),
    (
        "Show",
        "fallback",
        r#"<Show when={false} fallback={(__r("Show.fallback"), "f")}>x</Show>"#,
    ),
    (
        "Switch",
        "children",
        r#"<Switch><Match when={(__r("Switch.children"), true)}>x</Match></Switch>"#,
    ),
    (
        "Switch",
        "fallback",
        r#"<Switch fallback={(__r("Switch.fallback"), "f")}><Match when={false}>x</Match></Switch>"#,
    ),
    (
        "Match",
        "when",
        r#"<Match when={(__r("Match.when"), true)}>x</Match>"#,
    ),
    (
        "Match",
        "children",
        r#"<Match when={true}>{(__r("Match.children"), "x")}</Match>"#,
    ),
    (
        "For",
        "each",
        r#"<For each={(__r("For.each"), [1])}>{(x) => x}</For>"#,
    ),
    (
        "For",
        "fallback",
        r#"<For each={[]} fallback={(__r("For.fallback"), "f")}>{(x) => x}</For>"#,
    ),
    (
        "Repeat",
        "count",
        r#"<Repeat count={(__r("Repeat.count"), 1)}>{(i) => i}</Repeat>"#,
    ),
    (
        "Repeat",
        "children",
        r#"<Repeat count={1}>{(__r("Repeat.children"), (i) => i)}</Repeat>"#,
    ),
    (
        "Repeat",
        "fallback",
        r#"<Repeat count={0} fallback={(__r("Repeat.fallback"), "f")}>{(i) => i}</Repeat>"#,
    ),
    (
        "Errored",
        "children",
        r#"<Errored fallback={() => "e"}>{(__r("Errored.children"), "x")}</Errored>"#,
    ),
    (
        "Errored",
        "fallback",
        r#"<Errored fallback={(__r("Errored.fallback"), () => "e")}>x</Errored>"#,
    ),
    (
        "Loading",
        "children",
        r#"<Loading fallback="l">{(__r("Loading.children"), "x")}</Loading>"#,
    ),
    (
        "Loading",
        "fallback",
        r#"<Loading fallback={(__r("Loading.fallback"), "l")}>x</Loading>"#,
    ),
    (
        "Reveal",
        "children",
        r#"<Reveal>{(__r("Reveal.children"), "x")}</Reveal>"#,
    ),
    (
        "Dynamic",
        "component",
        r#"<Dynamic component={(__r("Dynamic.component"), "i")} />"#,
    ),
    (
        "Dynamic",
        "children",
        r#"<Dynamic component={() => null}>{(__r("Dynamic.children"), "x")}</Dynamic>"#,
    ),
    (
        "Portal",
        "children",
        r#"<Portal>{(__r("Portal.children"), "x")}</Portal>"#,
    ),
    (
        "NoHydration",
        "children",
        r#"<NoHydration>{(__r("NoHydration.children"), "x")}</NoHydration>"#,
    ),
    (
        "Hydration",
        "children",
        r#"<Hydration>{(__r("Hydration.children"), "x")}</Hydration>"#,
    ),
];

/// The reports of the rule on `source`: the key of each reported write (the `__w("k")` the
/// write follows).
fn reported(source: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule("solid/no-write-in-pure-computation").expect("the rule");
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    diagnostics
        .iter()
        .map(|diagnostic| {
            let before = &source[..diagnostic.span.start as usize];
            let at = before.rfind("__w(\"").expect("a marked write") + 5;
            let end = source[at..].find('"').expect("a key") + at;
            source[at..end].to_owned()
        })
        .collect()
}

#[derive(Debug, Default)]
struct Ran {
    hits: Vec<String>,
    oks: Vec<String>,
    reads: Vec<String>,
    errors: Vec<String>,
}

/// Runs the compiled cases in the development build (`runner/dev_writes.cjs`).
fn run_dev(cases: &[(String, String)]) -> Vec<Ran> {
    let backend = Backend::parse("ours+dev=true").unwrap();
    let input: Vec<serde_json::Value> = cases
        .iter()
        .map(|(key, source)| {
            let probe = backend
                .compile(key, "probe.tsx", source, Mode::Dom)
                .unwrap_or_else(|error| panic!("{key}: {error}"));
            serde_json::json!({ "key": key, "probe": probe })
        })
        .collect();
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("dev_writes.cjs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(serde_json::to_string(&input).unwrap().as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let results: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let strings = |value: &serde_json::Value, field: &str| -> Vec<String> {
        value[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item.as_str().unwrap().to_owned())
            .collect()
    };
    results
        .iter()
        .map(|result| Ran {
            hits: strings(result, "hits"),
            oks: strings(result, "oks"),
            reads: strings(result, "reads"),
            errors: strings(result, "errors"),
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_writes_throw_in_the_development_build() {
    let cases: Vec<(String, String)> = WRITES
        .iter()
        .map(|(id, body)| ((*id).to_owned(), format!("{HEADER}{body}\n{FOOTER}")))
        .collect();
    let ran = run_dev(&cases);
    let (mut reports, mut threw_silent, mut ran_silent) = (0usize, 0usize, 0usize);
    let mut failures = Vec::new();
    for ((id, source), ran) in cases.iter().zip(&ran) {
        if ran.errors.iter().any(|error| error.starts_with("bundle")) {
            failures.push(format!("{id}: {:?}", ran.errors));
            continue;
        }
        let reported = reported(source);
        for key in &reported {
            reports += 1;
            let threw = ran.hits.contains(key) && !ran.oks.contains(key);
            if !threw {
                failures.push(format!(
                    "{id}: reported `{key}`, but the development build ran it (hits {:?}, oks {:?}, errors {:?})",
                    ran.hits, ran.oks, ran.errors
                ));
            }
        }
        for key in ran.hits.iter().filter(|key| !reported.contains(key)) {
            if ran.oks.contains(key) {
                ran_silent += 1;
            } else {
                threw_silent += 1;
            }
        }
    }
    eprintln!(
        "pure writes: {reports} reported writes threw; silent: {ran_silent} ran, {threw_silent} threw (missed reports, allowed)"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(reports >= 10, "{reports} reports");
    assert!(ran_silent >= 8, "{ran_silent} silent writes ran");
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_prop_table_agrees_with_the_development_build() {
    let cases: Vec<(String, String)> = TABLE
        .iter()
        .map(|(component, prop, element)| {
            (
                format!("{component}.{prop}"),
                format!("{HEADER}export function App() {{ const held = {element}; void held; return null; }}\n"),
            )
        })
        .collect();
    let ran = run_dev(&cases);
    let mut failures = Vec::new();
    for ((component, prop, _), ran) in TABLE.iter().zip(&ran) {
        let key = format!("{component}.{prop}");
        if ran.errors.iter().any(|error| error.starts_with("bundle")) {
            failures.push(format!("{key}: {:?}", ran.errors));
            continue;
        }
        let cell = SolidComponent::named(component)
            .unwrap_or_else(|| panic!("{component} is in the table"))
            .reads(prop);
        let read = ran.reads.contains(&key);
        if read != matches!(cell, ReadIn::OwnMemo | ReadIn::Eager) {
            failures.push(format!(
                "{key}: the table says {cell:?}, the development build {} it before anything inserted it (errors {:?})",
                if read { "read" } else { "did not read" },
                ran.errors
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

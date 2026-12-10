//! `solid/no-write-in-pure-computation` and the Solid component prop table
//! (`solid_semantic::calls::SolidComponent::reads`, FACTS2 S) against Solid 2.0.4's
//! development build, the oracle the merge gates of #10 used (`gate-pr10.md` …
//! `gate6-pr10.md`; production never throws): their probes, checked in.
//!
//! - **Writes.** Each probe module writes a signal as `__w("k"), setN(1), __ok("k")`, made
//!   flags of the module before it is checked and run ([`flagged`]: `__w_k = 1, setN(1),
//!   __ok_k = 1`, an assignment the rule proves completes normally, where a call of an outside
//!   function would not be: #105 review) that its exported `__marks` returns; the
//!   runner (`runner/dev_writes.cjs`) renders it under `createRoot` (in a `try` whose `catch`
//!   logs what threw, so the module's evaluation completes and its marks are read), flushes, runs its optional
//!   `after()`, disposes and flushes, with a foreign `lib.js` (`Wrapper`, `register`, `wrap`,
//!   `box`/`drainBox`) that reads what it is given in its own cleanups. Every write the rule
//!   reports throws `REACTIVE_WRITE_IN_OWNED_SCOPE` there (a hit with no ok); a silent one may
//!   throw (a missed report is allowed) or run.
//! - **The table.** For each component and prop, a probe builds the element and never inserts
//!   it; the prop's getter logs the phase it is read in and whether a computation observes the
//!   read. Each cell's claim is held: [`ReadIn::Setup`]: read once, while the element is
//!   built, unobserved; [`ReadIn::OwnMemo`]: every read observed, and while the element is
//!   built when the probe puts the component in the state that reads the prop (not read at
//!   all otherwise); [`ReadIn::Eager`]: read while the element is built in that state (a
//!   boundary's fallback: with children that throw or are pending); [`ReadIn::Lazy`]: not read
//!   until the returned accessor is called; [`ReadIn::PassedOn`]: never read by the component.
//!   Every cell of the table has a probe.
//! - **When functions run.** One module whose functions log when they run and which of their
//!   holders are then running: [`When::Now`] ⇒ every run is while the holder runs;
//!   [`Scheduled::Timer`] ⇒ none is; and what [`Scheduled`]'s roles document (an eager memo and
//!   a render effect's halves run while the holder does, an effect's effect half at the flush,
//!   a cleanup at disposal).
//! - **When callbacks passed by name run** (fact C4, `Calls::when`). A second module: a `const`
//!   function passed by name to a timer, `queueMicrotask` or `onCleanup` ⇒ the literal's role
//!   ([`Scheduled::Timer`] and [`Scheduled::Microtask`] never with the holder,
//!   [`Scheduled::Cleanup`] at disposal), and `Calls::runs` keeps its answer.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Document, Severity};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::{Calls, Host, ReadIn, Scheduled, SolidComponent, Unrun, When};
use solid_semantic::{Imports, build_scoping};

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
try {
  createRoot((d) => {
    disposeRoot = d;
    return <App />;
  });
} catch (error) {
  console.error("render: " + (error && error.message || String(error)));
}
export const dispose = () => disposeRoot();
"#;

/// The write probes (id, the module's body after the header).
const WRITES: &[(&str, &str)] = &[
    // A module-level memo's eager first run writing `n() + 1` (eslint-plugin-solid 0.20.1's
    // invalid #1, #5, #6, #7 and `.imports` #0; twins C2-019..C2-021): the read and the
    // conversion of a plain signal over a primitive literal complete; the write throws.
    (
        "m1 module memo",
        r#"createMemo(() => { __w("ma"), setN(n() + 1), __ok("ma"); return n(); });
const App = () => null;"#,
    ),
    (
        "m2 name option",
        r#"const [c, setC] = createSignal(0, { name: "c" });
createMemo(() => { __w("mb"), setC(c() + 1), __ok("mb"); return c(); });
const App = () => null;"#,
    ),
    (
        "m3 const options",
        r#"const opts = { name: "d" };
const [d, setD] = createSignal(0, opts);
createMemo(() => { __w("mc"), setD(d() + 1), __ok("mc"); return d(); });
const App = () => null;"#,
    ),
    (
        "m4 ownedWrite false",
        r#"const [e, setE] = createSignal("", { ownedWrite: false });
createMemo(() => { __w("md"), setE(e() + "x"), __ok("md"); return e(); });
const App = () => null;"#,
    ),
    // `createDeferred(fn)` (eslint-plugin-solid's invalid #0, twin C2-018): a memo whose
    // compute calls `fn` at once; the write throws "(in computed)".
    (
        "m7 module deferred",
        r#"import { createDeferred } from "solid-js";
const [h, setH] = createSignal(0);
createDeferred(() => { __w("mg"), setH(h() + 1), __ok("mg"); return h(); });
const App = () => null;"#,
    ),
    // Twins, silent: `ownedWrite: true` writes; options a `const` read twice (one read may be a
    // write of `ownedWrite`); a `lazy` deferred never read never computes.
    (
        "m5 ownedWrite twin",
        r#"const [f, setF] = createSignal(0, { ownedWrite: true });
createMemo(() => { __w("me"), setF(f() + 1), __ok("me"); return f(); });
const App = () => null;"#,
    ),
    (
        "m6 const options written",
        r#"const opts = { name: "g" };
opts.ownedWrite = true;
const [g, setG] = createSignal(0, opts);
createMemo(() => { __w("mf"), setG(g() + 1), __ok("mf"); return g(); });
const App = () => null;"#,
    ),
    (
        "m8 lazy deferred twin",
        r#"import { createDeferred } from "solid-js";
const [k, setK] = createSignal(0);
createDeferred(() => { __w("mh"), setK(k() + 1), __ok("mh"); return k(); }, { lazy: true });
const App = () => null;"#,
    ),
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
    // A prop a trusted component reads once in its setup (`Show`'s `keyed`): the write runs
    // where the element is created.
    (
        "s1 Show keyed",
        r#"const App = () => <div><Show when={on()} keyed={(__w("sk"), setN(1), __ok("sk"), false)}>x</Show></div>;"#,
    ),
    (
        "s2 Show keyed component",
        "const App = () => <div><Show when={on()} keyed={(<Bye />, false)}>x</Show></div>;",
    ),
    (
        "s3 For keyed",
        r#"const App = () => <div><For each={[1]} keyed={(__w("fk"), setN(1), __ok("fk"), true)}>{(x) => x}</For></div>;"#,
    ),
    (
        "b6 toggled Show",
        "const App = () => <div><Show when={on()}><Bye /></Show></div>;\nexport function after() { setOn(false); setOn(true); }",
    ),
];

/// The table's probes: (component, prop, whether the probe puts the component in the state
/// that reads the prop, declarations, the element built and never inserted, with the prop read
/// through `__r("Component.prop")`).
const TABLE: &[(&str, &str, bool, &str, &str)] = &[
    (
        "Show",
        "when",
        true,
        "",
        r#"<Show when={(__r("Show.when"), true)}>x</Show>"#,
    ),
    (
        "Show",
        "keyed",
        true,
        "",
        r#"<Show when={true} keyed={(__r("Show.keyed"), false)}>x</Show>"#,
    ),
    (
        "Show",
        "children",
        true,
        "",
        r#"<Show when={true}>{(__r("Show.children"), "x")}</Show>"#,
    ),
    (
        "Show",
        "children",
        false,
        "",
        r#"<Show when={false}>{(__r("Show.children"), "x")}</Show>"#,
    ),
    (
        "Show",
        "fallback",
        true,
        "",
        r#"<Show when={false} fallback={(__r("Show.fallback"), "f")}>x</Show>"#,
    ),
    (
        "Show",
        "fallback",
        false,
        "",
        r#"<Show when={true} fallback={(__r("Show.fallback"), "f")}>x</Show>"#,
    ),
    (
        "Switch",
        "children",
        true,
        "",
        r#"<Switch>{(__r("Switch.children"), <Match when={true}>x</Match>)}</Switch>"#,
    ),
    (
        "Switch",
        "fallback",
        true,
        "",
        r#"<Switch fallback={(__r("Switch.fallback"), "f")}><Match when={false}>x</Match></Switch>"#,
    ),
    (
        "Switch",
        "fallback",
        false,
        "",
        r#"<Switch fallback={(__r("Switch.fallback"), "f")}><Match when={true}>x</Match></Switch>"#,
    ),
    (
        "Match",
        "when",
        true,
        "",
        r#"<Match when={(__r("Match.when"), true)}>x</Match>"#,
    ),
    (
        "Match",
        "keyed",
        true,
        "",
        r#"<Match when={true} keyed={(__r("Match.keyed"), false)}>x</Match>"#,
    ),
    (
        "Match",
        "children",
        true,
        "",
        r#"<Match when={true}>{(__r("Match.children"), "x")}</Match>"#,
    ),
    (
        "For",
        "each",
        true,
        "",
        r#"<For each={(__r("For.each"), [1])}>{(x) => x}</For>"#,
    ),
    (
        "For",
        "keyed",
        true,
        "",
        r#"<For each={[1]} keyed={(__r("For.keyed"), true)}>{(x) => x}</For>"#,
    ),
    (
        "For",
        "children",
        true,
        "",
        r#"<For each={[1]}>{(__r("For.children"), (x) => x)}</For>"#,
    ),
    (
        "For",
        "fallback",
        true,
        "",
        r#"<For each={[]} fallback={(__r("For.fallback"), "f")}>{(x) => x}</For>"#,
    ),
    (
        "Repeat",
        "count",
        true,
        "",
        r#"<Repeat count={(__r("Repeat.count"), 1)}>{(i) => i}</Repeat>"#,
    ),
    (
        "Repeat",
        "from",
        true,
        "",
        r#"<Repeat count={1} from={(__r("Repeat.from"), 0)}>{(i) => i}</Repeat>"#,
    ),
    (
        "Repeat",
        "children",
        true,
        "",
        r#"<Repeat count={1}>{(__r("Repeat.children"), (i) => i)}</Repeat>"#,
    ),
    (
        "Repeat",
        "fallback",
        true,
        "",
        r#"<Repeat count={0} fallback={(__r("Repeat.fallback"), "f")}>{(i) => i}</Repeat>"#,
    ),
    (
        "Errored",
        "children",
        true,
        "",
        r#"<Errored fallback={() => "e"}>{(__r("Errored.children"), "x")}</Errored>"#,
    ),
    (
        "Errored",
        "fallback",
        false,
        "",
        r#"<Errored fallback={(__r("Errored.fallback"), () => "e")}>x</Errored>"#,
    ),
    (
        "Errored",
        "fallback",
        true,
        "const boom = () => { throw new Error(\"boom\"); };",
        r#"<Errored fallback={(__r("Errored.fallback"), () => "e")}>{boom()}</Errored>"#,
    ),
    (
        "Loading",
        "children",
        true,
        "",
        r#"<Loading fallback="l">{(__r("Loading.children"), "x")}</Loading>"#,
    ),
    (
        "Loading",
        "fallback",
        false,
        "",
        r#"<Loading fallback={(__r("Loading.fallback"), "l")}>x</Loading>"#,
    ),
    (
        "Loading",
        "fallback",
        true,
        "const pending = createMemo(() => new Promise(() => {}));",
        r#"<Loading fallback={(__r("Loading.fallback"), "l")}>{pending()}</Loading>"#,
    ),
    (
        "Loading",
        "on",
        true,
        "",
        r#"<Loading fallback="l" on={(__r("Loading.on"), 1)}>x</Loading>"#,
    ),
    (
        "Reveal",
        "children",
        true,
        "",
        r#"<Reveal>{(__r("Reveal.children"), "x")}</Reveal>"#,
    ),
    (
        "Reveal",
        "order",
        true,
        "",
        r#"<Reveal order={(__r("Reveal.order"), "sequential")}>x</Reveal>"#,
    ),
    (
        "Reveal",
        "collapsed",
        true,
        "",
        r#"<Reveal collapsed={(__r("Reveal.collapsed"), false)}>x</Reveal>"#,
    ),
    (
        "Dynamic",
        "component",
        true,
        "",
        r#"<Dynamic component={(__r("Dynamic.component"), "i")} />"#,
    ),
    (
        "Dynamic",
        "children",
        true,
        "",
        r#"<Dynamic component={() => null}>{(__r("Dynamic.children"), "x")}</Dynamic>"#,
    ),
    (
        "Portal",
        "mount",
        true,
        "",
        r#"<Portal mount={(__r("Portal.mount"), document.body)}>x</Portal>"#,
    ),
    (
        "Portal",
        "children",
        true,
        "",
        r#"<Portal>{(__r("Portal.children"), "x")}</Portal>"#,
    ),
    (
        "NoHydration",
        "children",
        true,
        "",
        r#"<NoHydration>{(__r("NoHydration.children"), "x")}</NoHydration>"#,
    ),
    (
        "Hydration",
        "children",
        true,
        "",
        r#"<Hydration>{(__r("Hydration.children"), "x")}</Hydration>"#,
    ),
];

/// `source` with each marker `__w("k")` and `__ok("k")` made an assignment to a flag of the
/// module (`__w_k = 1`), declared first, and an exported `__marks()` that returns the keys
/// whose flags are set (`{ hits, oks }`), which the runner reads last.
fn flagged(source: &str) -> String {
    let mut out = source.to_owned();
    let mut keys: Vec<String> = Vec::new();
    for marker in ["__w", "__ok"] {
        let open = format!("{marker}(\"");
        while let Some(at) = out.find(&open) {
            let start = at + open.len();
            let end = out[start..].find("\")").expect("a marker's key") + start;
            let key = out[start..end].to_owned();
            out.replace_range(at..end + 2, &format!("{marker}_{key} = 1"));
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    let flags: String = keys
        .iter()
        .map(|key| format!("let __w_{key} = 0, __ok_{key} = 0;\n"))
        .collect();
    let marks: String = keys
        .iter()
        .map(|key| {
            format!("if (__w_{key}) hits.push(\"{key}\"); if (__ok_{key}) oks.push(\"{key}\"); ")
        })
        .collect();
    format!(
        "{flags}{out}\nexport function __marks() {{ const hits = [], oks = []; {marks}return {{ hits, oks }}; }}\n"
    )
}

/// The reports of the rule on `source`: the key of each reported write (the `__w_k` flag the
/// write follows).
fn reported(source: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    // A DOM compile's host: the client build's, the one the rule judges (#105).
    let render = solid_semantic::host::RenderConfig {
        build: Ok(solid_semantic::host::Build::Client),
        // The twin's program is the module and Solid 2.0.4: no instrumentation hook beyond what
        // the module itself reaches (which stops the rule), as a project host would attest
        // (`uninstrumented`, second re-review of B).
        uninstrumented: solid_semantic::host::Uninstrumented::PROVEN,
        ..solid_semantic::host::RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: solid_semantic::host::Host {
            render: &render,
            ..solid_semantic::host::Host::default()
        },
        ..AnalysisOptions::default()
    };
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
            let at = before.rfind("__w_").expect("a marked write") + 4;
            let end = source[at..].find(' ').expect("a key") + at;
            source[at..end].to_owned()
        })
        .collect()
}

#[derive(Debug, Default)]
struct Ran {
    hits: Vec<String>,
    oks: Vec<String>,
    reads: Vec<String>,
    trace: Vec<String>,
    errors: Vec<String>,
}

/// [`run_dev_hosted`] under a development server's prelude (`runner/dev_server.cjs`).
fn run_dev_prelude(cases: &[(String, String, Option<String>)], prelude: &str) -> Vec<Ran> {
    run_dev_with(cases, Some(prelude))
}

/// Runs the compiled cases in the development build (`runner/dev_writes.cjs`).
fn run_dev(cases: &[(String, String)]) -> Vec<Ran> {
    let hosted: Vec<(String, String, Option<String>)> = cases
        .iter()
        .map(|(key, source)| (key.clone(), source.clone(), None))
        .collect();
    run_dev_hosted(&hosted)
}

/// [`run_dev`], each case with its importer where it has one: the probe is then served as
/// `./component.js`, and the importer renders it its own way.
fn run_dev_hosted(cases: &[(String, String, Option<String>)]) -> Vec<Ran> {
    run_dev_with(cases, None)
}

fn run_dev_with(cases: &[(String, String, Option<String>)], prelude: Option<&str>) -> Vec<Ran> {
    let backend = Backend::parse("ours+dev=true").unwrap();
    let input: Vec<serde_json::Value> = cases
        .iter()
        .map(|(key, source, host)| {
            let probe = backend
                .compile(key, "probe.tsx", source, Mode::Dom)
                .unwrap_or_else(|error| panic!("{key}: {error}"));
            let host = host.as_ref().map(|host| {
                backend
                    .compile(key, "host.tsx", host, Mode::Dom)
                    .unwrap_or_else(|error| panic!("{key} (host): {error}"))
            });
            serde_json::json!({ "key": key, "probe": probe, "host": host, "prelude": prelude })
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
            trace: strings(result, "trace"),
            errors: strings(result, "errors"),
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_writes_throw_in_the_development_build() {
    // The rule reports only what `executes` proves runs (fact F1), and the footer's
    // `createRoot` callback is no entry of its: the rule reads each probe rendered by a tag of
    // the module's own code instead (`const root = <App />;`, as its tests do), the runner runs
    // it with the footer.
    let cases: Vec<(String, String)> = WRITES
        .iter()
        .map(|(id, body)| {
            (
                (*id).to_owned(),
                flagged(&format!("{HEADER}{body}\n{FOOTER}")),
            )
        })
        .collect();
    let checked: Vec<String> = WRITES
        .iter()
        .map(|(_, body)| flagged(&format!("{HEADER}{body}\nconst root = <App />;\n")))
        .collect();
    let ran = run_dev(&cases);
    let (mut reports, mut threw_silent, mut ran_silent) = (0usize, 0usize, 0usize);
    let mut failures = Vec::new();
    for (((id, _), checked), ran) in cases.iter().zip(&checked).zip(&ran) {
        if ran.errors.iter().any(|error| error.starts_with("bundle")) {
            failures.push(format!("{id}: {:?}", ran.errors));
            continue;
        }
        let reported = reported(checked);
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
    // #105: a write the mode facts do not prove runs in the client build (a `Show`'s or a
    // `Switch`'s children, a conditional's branch: runtime data to them) is silent; the
    // controls are left.
    assert!(reports >= 9, "{reports} reports");
    assert!(ran_silent >= 8, "{ran_silent} silent writes ran");
}

/// A component given children (`<Kid>x</Kid>`): its closing tag is part of its element, so
/// the component is rendered only by this module's tags and its setup is a proven pure scope
/// (the call graph counted the closing tag as an escaping use before). Each case is a module of
/// its own: (id, body, whether the rule reports the write, whether the development build
/// throws there). The twins: the same component self-closing (reported, throws), and the
/// same write to a signal created with `ownedWrite: true` (silent, runs).
const CLOSING_TAGS: &[(&str, &str, bool, bool)] = &[
    (
        "children",
        r#"const Kid = (props) => { __w("kid"), setN(1), __ok("kid"); return <p>{props.children}</p>; };
const App = () => <div><Kid>x</Kid></div>;"#,
        true,
        true,
    ),
    (
        "nested in itself",
        r#"let depth = 0;
const Kid = (props) => { if (depth++ === 1) { __w("kid"), setN(1), __ok("kid"); } return <p>{props.children}</p>; };
const App = () => <div><Kid><Kid>x</Kid></Kid></div>;"#,
        false,
        true,
    ),
    (
        "self-closing twin",
        r#"const Kid = (props) => { __w("kid"), setN(1), __ok("kid"); return <p>{props.children}</p>; };
const App = () => <div><Kid /></div>;"#,
        true,
        true,
    ),
    (
        "ownedWrite twin",
        r#"const [m, setM] = createSignal(0, { ownedWrite: true });
const Kid = (props) => { __w("kid"), setM(1), __ok("kid"); return <p>{props.children}</p>; };
const App = () => <div><Kid>x</Kid></div>;"#,
        false,
        false,
    ),
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn closing_tags_in_the_development_build() {
    let cases: Vec<(String, String)> = CLOSING_TAGS
        .iter()
        .map(|(id, body, ..)| {
            (
                (*id).to_owned(),
                flagged(&format!("{HEADER}{body}\n{FOOTER}")),
            )
        })
        .collect();
    let ran = run_dev(&cases);
    let mut failures = Vec::new();
    for ((id, body, report, throws), ran) in CLOSING_TAGS.iter().zip(&ran) {
        let checked = flagged(&format!("{HEADER}{body}\nconst root = <App />;\n"));
        let reported = reported(&checked);
        let hit = ran.hits.iter().any(|key| key == "kid");
        let ok = ran.oks.iter().any(|key| key == "kid");
        eprintln!(
            "CLOSING | {id} | reports {reported:?} | hit {hit} ok {ok} | {:?}",
            ran.errors
        );
        if reported
            != (if *report {
                vec!["kid".to_owned()]
            } else {
                vec![]
            })
        {
            failures.push(format!("{id}: reports {reported:?}, declared {report}"));
        }
        if !hit || ok != !throws {
            failures.push(format!(
                "{id}: hit {hit}, ok {ok}, declared throws {throws} ({:?})",
                ran.errors
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_prop_table_agrees_with_the_development_build() {
    let cases: Vec<(String, String)> = TABLE
        .iter()
        .map(|(component, prop, _, declarations, element)| {
            (
                format!("{component}.{prop}"),
                format!(
                    "{HEADER}{declarations}\nlet held;\nexport function App() {{ held = {element}; return null; }}\nexport const demand = () => {{ let value = held; while (typeof value === \"function\") value = value(); }};\n"
                ),
            )
        })
        .collect();
    let ran = run_dev(&cases);
    let mut failures = Vec::new();
    for ((component, prop, active, _, _), ran) in TABLE.iter().zip(&ran) {
        let key = format!("{component}.{prop}");
        if ran.errors.iter().any(|error| error.starts_with("bundle")) {
            failures.push(format!("{key}: {:?}", ran.errors));
            continue;
        }
        let cell = SolidComponent::named(component)
            .unwrap_or_else(|| panic!("{component} is in the table"))
            .reads(prop)
            .unwrap_or_else(|| panic!("{key} is in the table"));
        let reads = &ran.reads;
        let tracked = |read: &String| read.ends_with("+tracked");
        let during = |phase: &str| {
            let phase = format!("{key}@{phase}");
            reads
                .iter()
                .any(|read| read.strip_suffix("+tracked").unwrap_or(read) == phase)
        };
        let held = match cell {
            ReadIn::Setup => *reads == [format!("{key}@setup")],
            ReadIn::OwnMemo if *active => during("setup") && reads.iter().all(tracked),
            ReadIn::OwnMemo => reads.is_empty(),
            ReadIn::Eager => !*active || during("setup"),
            ReadIn::Lazy => !during("setup") && !during("flush") && (!*active || during("demand")),
            ReadIn::PassedOn => reads.is_empty(),
        };
        if !held {
            failures.push(format!(
                "{key} (state reads it: {active}): the table says {cell:?}, the development build read it as {reads:?} (errors {:?})",
                ran.errors
            ));
        }
    }
    // Every cell has a probe that puts the component in the state that reads it.
    for name in [
        "Show",
        "Switch",
        "Match",
        "For",
        "Repeat",
        "Errored",
        "Loading",
        "Reveal",
        "Dynamic",
        "Portal",
        "NoHydration",
        "Hydration",
    ] {
        let component = SolidComponent::named(name).expect("a component");
        for (prop, _) in component.props() {
            if !TABLE
                .iter()
                .any(|(probed, of, active, _, _)| probed == &name && of == prop && *active)
            {
                failures.push(format!("{name}.{prop}: no probe"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The module whose functions log when they run (`__t(key)`) and which holders are running
/// (`__enter(name)` … `__leave(name)`).
const TIMING: &str = r#"import { createRoot, createSignal, createMemo, createEffect, createRenderEffect, onCleanup, runWithOwner } from "solid-js";
__enter("module");
const [n, setN] = createSignal(0);
let button;
let boundButton;
let demandLazy;
const App = () => {
  __enter("App");
  const direct = () => __t("direct");
  direct();
  const wrapped = () => __t("wrapped");
  const wrapper = () => wrapped();
  wrapper();
  const rooted = () => __t("rooted");
  createRoot(() => rooted());
  const owned = () => __t("owned");
  runWithOwner(null, () => owned());
  function again(k) { __t("again"); return k ? again(k - 1) : 0; }
  again(1);
  const cleaned = () => __t("cleaned");
  onCleanup(() => cleaned());
  const both = () => __t("both");
  both();
  onCleanup(() => both());
  const memoed = () => __t("memoed");
  createMemo(() => memoed());
  const lazy = () => __t("lazy");
  demandLazy = createMemo(() => lazy(), { lazy: true });
  const effected = () => __t("effected");
  createEffect(() => n(), () => { effected(); });
  const rendered = () => __t("rendered");
  createRenderEffect(() => n(), () => { rendered(); });
  createMemo(() => __t("memo"));
  createEffect(() => (__t("effect compute"), n()), () => { __t("effect half"); });
  createRenderEffect(() => (__t("render compute"), n()), () => { __t("render half"); });
  onCleanup(() => __t("cleanup"));
  setTimeout(() => __t("timer"));
  queueMicrotask(() => __t("microtask"));
  const timed = () => __t("timed");
  setTimeout(() => timed());
  const handled = () => __t("handled");
  button = <button onScroll={() => { __t("handler"); handled(); }} />;
  const bound = () => __t("bound");
  boundButton = <button onScroll={bound} />;
  const inserted = <p>{() => (__t("inserted"), n())}</p>;
  const Row = () => { __t("row"); return null; };
  const out = [button, <Row />, boundButton, inserted];
  __leave("App");
  return out;
};
const late = () => __t("late");
export const after = () => { late(); button.dispatchEvent(new Event("scroll")); boundButton.dispatchEvent(new Event("scroll")); setN(1); demandLazy(); };
let disposeRoot;
try {
  createRoot((d) => {
    disposeRoot = d;
    return <App />;
  });
} catch (error) {
  console.error("render: " + (error && error.message || String(error)));
}
export const dispose = () => disposeRoot();
__leave("module");
"#;

/// Each function of [`TIMING`], by the key it logs: its holder, and what the fact must say
/// (`now`, a scheduled role, `caller`).
const TIMED: &[(&str, &str, &str)] = &[
    ("direct", "App", "now"),
    ("wrapped", "App", "now"),
    ("rooted", "App", "now"),
    ("owned", "App", "now"),
    ("again", "App", "now"),
    ("cleaned", "App", "caller"),
    ("both", "App", "caller"),
    ("memoed", "App", "caller"),
    ("lazy", "App", "caller"),
    ("effected", "App", "caller"),
    ("rendered", "App", "caller"),
    ("timed", "App", "caller"),
    ("handled", "App", "caller"),
    ("late", "module", "caller"),
    ("memo", "App", "Computation"),
    ("effect compute", "App", "Computation"),
    ("render compute", "App", "Computation"),
    ("effect half", "App", "Effect"),
    ("render half", "App", "RenderEffect"),
    ("cleanup", "App", "Cleanup"),
    ("timer", "App", "Timer"),
    ("microtask", "App", "Microtask"),
    ("handler", "App", "Handler"),
    ("bound", "App", "Handler"),
    ("inserted", "App", "Inserted"),
    ("row", "App", "Render"),
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn when_functions_run_agrees_with_the_development_build() {
    let ran = run_dev(&[("timing".to_owned(), TIMING.to_owned())]);
    let ran = &ran[0];
    assert!(
        !ran.errors.iter().any(|error| error.starts_with("bundle")),
        "{:?}",
        ran.errors
    );
    let allocator = Allocator::default();
    let document = Document::new(TIMING, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("the module parses");
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let mut failures = Vec::new();
    // The runs of `key`: (phase, the holders then running).
    let runs = |key: &str| -> Vec<(&str, Vec<&str>)> {
        ran.trace
            .iter()
            .filter_map(|entry| {
                let (logged, rest) = entry.split_once('@')?;
                let (phase, holders) = rest.split_once('|')?;
                (logged == key).then(|| (phase, holders.split(',').collect()))
            })
            .collect()
    };
    for (key, holder, expected) in TIMED {
        let at = TIMING
            .find(&format!("__t(\"{key}\")"))
            .unwrap_or_else(|| panic!("{key} is in the module"));
        let when = calls.runs(calls.enclosing(at as u32)).when;
        let says = match when {
            When::Now => "now".to_owned(),
            When::Scheduled(role) => format!("{role:?}"),
            When::Unknown(Unrun::Caller(_)) => "caller".to_owned(),
            When::Unknown(why) => format!("{why:?}"),
        };
        if says != *expected {
            failures.push(format!(
                "{key}: the fact says {when:?}, expected {expected}"
            ));
        }
        let runs = runs(key);
        let with_holder = |run: &(&str, Vec<&str>)| run.1.contains(holder);
        match when {
            When::Now if runs.is_empty() || !runs.iter().all(with_holder) => {
                failures.push(format!(
                    "{key}: `Now`, but it ran as {runs:?} (holder {holder})"
                ));
            }
            When::Scheduled(Scheduled::Timer | Scheduled::Microtask)
                if runs.is_empty() || runs.iter().any(|run| run.1 != [""]) =>
            {
                failures.push(format!("{key}: a timer, but it ran as {runs:?}"));
            }
            _ => {}
        }
    }
    // What the review found: these run when their caller does, after the holder returned.
    for (key, phase) in [
        ("cleaned", "dispose"),
        ("both", "dispose"),
        ("lazy", "after"),
        ("effected", "flush"),
        ("handled", "after"),
        ("late", "after"),
        ("timed", "timers"),
    ] {
        if !runs(key)
            .iter()
            .any(|(ran_in, holders)| *ran_in == phase && !holders.contains(&"App"))
        {
            failures.push(format!(
                "{key}: expected a run in `{phase}` outside its holder, got {:?}",
                runs(key)
            ));
        }
    }
    // What `Scheduled`'s roles document.
    let during = |key: &str, phase: &str, holder: bool| {
        runs(key)
            .iter()
            .any(|(ran_in, holders)| *ran_in == phase && holders.contains(&"App") == holder)
    };
    for (key, phase, holder) in [
        ("memo", "setup", true),
        ("render compute", "setup", true),
        ("render half", "setup", true),
        ("row", "setup", true),
        ("effect half", "flush", false),
        ("cleanup", "dispose", false),
        ("handler", "after", false),
        ("bound", "after", false),
        ("inserted", "setup", true),
        ("inserted", "after", false),
        ("timer", "timers", false),
    ] {
        if !during(key, phase, holder) {
            failures.push(format!(
                "{key}: documented to run in `{phase}` (holder running: {holder}), got {:?}",
                runs(key)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{}\ntrace: {:?}\nerrors: {:?}",
        failures.join("\n"),
        ran.trace,
        ran.errors
    );
}

/// Fact C4's module: callbacks passed by name, each logging when it runs.
const TIMING_C4: &str = r#"import { createRoot, onCleanup } from "solid-js";
__enter("module");
const App = () => {
  __enter("App");
  const tick = () => __t("by-name timer");
  setTimeout(tick);
  const micro = () => __t("by-name microtask");
  queueMicrotask(micro);
  const tidy = () => __t("by-name cleanup");
  onCleanup(tidy);
  __leave("App");
  return <div />;
};
let disposeRoot;
createRoot((d) => {
  disposeRoot = d;
  return <App />;
});
export const dispose = () => disposeRoot();
__leave("module");
"#;

/// Each function of [`TIMING_C4`], by the key it logs: what `Calls::when` must say.
const TIMED_C4: &[(&str, Scheduled)] = &[
    ("by-name timer", Scheduled::Timer),
    ("by-name microtask", Scheduled::Microtask),
    ("by-name cleanup", Scheduled::Cleanup),
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn when_callbacks_run_agrees_with_the_development_build() {
    let ran = run_dev(&[("timing c4".to_owned(), TIMING_C4.to_owned())]);
    let ran = &ran[0];
    assert!(ran.errors.is_empty(), "{:?}", ran.errors);
    let allocator = Allocator::default();
    let document = Document::new(TIMING_C4, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("the module parses");
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    let mut failures = Vec::new();
    for &(key, role) in TIMED_C4 {
        let at = TIMING_C4
            .find(&format!("__t(\"{key}\")"))
            .unwrap_or_else(|| panic!("{key} is in the module"));
        let id = calls.enclosing(at as u32);
        let when = calls.when(id);
        if when != When::Scheduled(role) {
            failures.push(format!("{key}: the fact says {when:?}, expected {role:?}"));
        }
        // Opt-in: `Calls::runs` keeps its answer.
        if !matches!(calls.runs(id).when, When::Unknown(Unrun::Escapes(_))) {
            failures.push(format!(
                "{key}: `runs` changed to {:?}",
                calls.runs(id).when
            ));
        }
        let runs: Vec<(&str, Vec<&str>)> = ran
            .trace
            .iter()
            .filter_map(|entry| {
                let (logged, rest) = entry.split_once('@')?;
                let (phase, holders) = rest.split_once('|')?;
                (logged == key).then(|| (phase, holders.split(',').collect()))
            })
            .collect();
        if runs.is_empty() {
            failures.push(format!("{key}: never ran"));
        }
        let with_app = |run: &(&str, Vec<&str>)| run.1.contains(&"App");
        let agrees = match role {
            Scheduled::Timer | Scheduled::Microtask => runs.iter().all(|run| run.1 == [""]),
            Scheduled::Cleanup => runs.iter().all(|run| run.0 == "dispose" && !with_app(run)),
            _ => false,
        };
        if !agrees {
            failures.push(format!("{key}: {role:?}, but it ran as {runs:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{}\ntrace: {:?}",
        failures.join("\n"),
        ran.trace
    );
}

/// Ruling RC (rendered context): an exported component is set up by Solid 2.0.4's
/// `createComponent` however an importer renders it, under a fresh root that allows children,
/// so the write the rule reports in its own setup (or in a memo its setup creates) throws in
/// the development build: rendered by `render()`, by a tag among a native element's children,
/// by `<Dynamic>`, through `lazy`. The documented residual runs the write without a throw:
/// the importer calls it as a plain function with no owner, renders it from a cleanup
/// (`disposalDepth > 0`), or calls it from a ref callback (`inRefCallback()`); rendering it
/// from a ref callback, even through `runWithOwner`, never runs it
/// (`PRIMITIVE_IN_EFFECT_CALLBACK`: no root is created there). Each importer is a module of its
/// own (`host.tsx`) that imports the probe as `./component.js`.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn exported_components() {
    const SETUP: &str = r#"import { createSignal, createMemo } from "solid-js";
export function C() {
  const [a, setA] = createSignal(0);
  __w("c"), setA(1), __ok("c");
  return <p>{a()}</p>;
}
"#;
    const MEMO: &str = r#"import { createSignal, createMemo } from "solid-js";
export function C() {
  const [a, setA] = createSignal(0);
  const m = createMemo(() => { __w("c"), setA(1), __ok("c"); return 1; });
  return <p>{m()}</p>;
}
"#;
    // An importer: renders `C` its own way, re-exports the marks and its disposer.
    let host = |body: &str| {
        format!(
            r#"import {{ createRoot, createSignal, onCleanup, getOwner, runWithOwner, lazy, Loading, flush }} from "solid-js";
import {{ render, Dynamic }} from "@solidjs/web";
import {{ C, __marks }} from "./component.js";
export {{ __marks }};
const el = document.createElement("div");
document.body.appendChild(el);
let d;
try {{
{body}
}} catch (error) {{
  console.error("host: " + (error && error.message || String(error)));
}}
export const dispose = () => d && d();
"#
        )
    };
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Write {
        Throws,
        Runs,
        Never,
    }
    use Write::*;
    // (id, component, importer's body, what the development build does with the write)
    let cases: &[(&str, &str, &str, Write)] = &[
        ("render", SETUP, "d = render(() => <C />, el);", Throws),
        (
            "tag in a div",
            SETUP,
            "createRoot((dispose) => { d = dispose; return <div><C /></div>; });",
            Throws,
        ),
        (
            "Dynamic",
            SETUP,
            "d = render(() => <Dynamic component={C} />, el);",
            Throws,
        ),
        (
            "lazy",
            SETUP,
            // Never disposed: the runner disposes before the module resolves.
            "const L = lazy(() => Promise.resolve({ default: C }));\nrender(() => <Loading fallback={null}><L /></Loading>, el);",
            Throws,
        ),
        ("memo in C", MEMO, "d = render(() => <C />, el);", Throws),
        // The residual: no owner, a disposal, a ref callback.
        ("ownerless call", SETUP, "C({});", Runs),
        (
            "rendered in a cleanup",
            SETUP,
            "createRoot((dispose) => { d = dispose; onCleanup(() => { render(() => <C />, el); }); return null; });",
            Runs,
        ),
        (
            "rendered in a ref callback",
            SETUP,
            "d = render(() => { const o = getOwner(); return <div ref={(node) => runWithOwner(o, () => { render(() => <C />, node); })} />; }, el);",
            Never,
        ),
        (
            "called in a ref callback",
            SETUP,
            "d = render(() => { const o = getOwner(); return <div ref={(node) => runWithOwner(o, () => { C({}); })} />; }, el);",
            Runs,
        ),
    ];
    let hosted: Vec<(String, String, Option<String>)> = cases
        .iter()
        .map(|(id, component, body, _)| ((*id).to_owned(), flagged(component), Some(host(body))))
        .collect();
    // The rule's verdict is the component module's alone: every importer sees the same
    // question. Review 3 of lane B, B6: an importer may call the export with no owner
    // (`ownerless call` runs the write), so each write in `C` (its own body's, its memo's) is
    // refuted only where the project host answers `Ask::Owned` no for `C` (review 9 of lane B:
    // the question is three-valued, and unknown, here with no host, is main's report).
    assert_eq!(reported(&flagged(SETUP)), ["c"]);
    assert_eq!(reported(&flagged(MEMO)), ["c"]);
    assert_eq!(owned_questions(&flagged(SETUP)), vec!["c".to_owned()]);
    assert_eq!(owned_questions(&flagged(MEMO)), vec!["c".to_owned()]);
    // The host's answer per importer (`solid_project::builds::owned`): yes only where the
    // development build throws (the runs below); `lazy` of a value (no `import()`) is not read.
    let answers: Vec<bool> = cases
        .iter()
        .map(|(id, component, body, _)| owned_by_host(id, component, body))
        .collect();
    let owned_expected = [true, true, true, false, true, false, false, false, false];
    assert_eq!(answers, owned_expected, "the host's owned answers");
    let ran = run_dev_hosted(&hosted);
    let mut failures = Vec::new();
    for ((id, _, _, expected), ran) in cases.iter().zip(&ran) {
        let hit = ran.hits.iter().any(|key| key == "c");
        let ok = ran.oks.iter().any(|key| key == "c");
        let write = match (hit, ok) {
            (false, _) => Never,
            (true, false) => Throws,
            (true, true) => Runs,
        };
        if write != *expected {
            failures.push(format!(
                "{id}: expected {expected:?}, got {write:?} (hits {:?}, oks {:?}, errors {:?})",
                ran.hits, ran.oks, ran.errors
            ));
        }
    }
    // Every yes of the host's is a write the development build throws on: no false positive.
    for ((id, _, _, expected), owned) in cases.iter().zip(&answers) {
        if *owned && *expected != Throws {
            failures.push(format!(
                "{id}: the host proves C owned, the write {expected:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The marked writes whose report the rule gates on `Ask::Owned` (review 3 of lane B, B6).
fn owned_questions(source: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let render = solid_semantic::host::RenderConfig {
        build: Ok(solid_semantic::host::Build::Client),
        uninstrumented: solid_semantic::host::Uninstrumented::PROVEN,
        ..solid_semantic::host::RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: solid_semantic::host::Host {
            render: &render,
            ..solid_semantic::host::Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule("solid/no-write-in-pure-computation").expect("the rule");
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
        &solid_check::Shared::default(),
    );
    checked
        .pending
        .iter()
        .filter(|case| {
            case.questions
                .iter()
                .any(|question| question.ask == solid_check::types::Ask::Owned)
        })
        .flat_map(|case| &case.yes)
        .map(|diagnostic| {
            let before = &source[..diagnostic.span.start as usize];
            let at = before.rfind("__w_").expect("a marked write") + 4;
            let end = source[at..].find(' ').expect("a key") + at;
            source[at..end].to_owned()
        })
        .collect()
}

/// Whether the project host proves `C` owned (`solid_project::builds::owned`) in the program
/// of `component.jsx` and the importer `index.jsx` running `body`, Solid 2.0.4 installed.
fn owned_by_host(id: &str, component: &str, body: &str) -> bool {
    let dir = std::env::temp_dir().join(format!(
        "solid-equiv-owned-{}-{}",
        std::process::id(),
        id.replace(' ', "-")
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("node_modules/@solidjs")).unwrap();
    let store = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../node_modules/.pnpm");
    for (name, prefix) in [
        ("solid-js", "solid-js@2.0.4"),
        ("@solidjs/web", "@solidjs+web@2.0.4"),
    ] {
        let entry = std::fs::read_dir(&store)
            .expect("pnpm install")
            .flatten()
            .find(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
            .unwrap_or_else(|| panic!("{prefix} in {}", store.display()));
        std::os::unix::fs::symlink(
            entry.path().join("node_modules").join(name),
            dir.join("node_modules").join(name),
        )
        .unwrap();
    }
    let importer = format!(
        "import {{ createRoot, onCleanup, getOwner, runWithOwner, lazy, Loading }} from \"solid-js\";\nimport {{ render, Dynamic }} from \"@solidjs/web\";\nimport {{ C }} from \"./component.jsx\";\nconst el = document.body;\nlet d;\n{body}\n"
    );
    // A Vite app whose page loads the importer (the client build's modules hold the roots).
    std::fs::write(
        dir.join("package.json"),
        r#"{ "type": "module", "scripts": { "dev": "vite" } }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("index.html"),
        r#"<!doctype html><html><body><script type="module" src="/src/index.jsx"></script></body></html>"#,
    )
    .unwrap();
    let files = [
        (dir.join("src/component.jsx"), component.to_owned()),
        (dir.join("src/index.jsx"), importer),
        (
            dir.join("vite.config.js"),
            "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };\n"
                .to_owned(),
        ),
    ];
    for (path, text) in &files {
        std::fs::write(path, text).unwrap();
    }
    let resolver = solid_resolve::NodeResolver::new(solid_resolve::ResolveOptions {
        lazy: true,
        ..solid_resolve::ResolveOptions::default()
    })
    .with_workspace(vec![dir.clone()]);
    let mut project =
        solid_project::Project::with_checks(resolver, solid_project::Checks::default());
    let texts: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| (path.display().to_string(), text.clone()))
        .collect();
    project.update_many(
        texts
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let file = project
        .graph()
        .file(&texts[0].0)
        .expect("the component's module");
    let owned = !project.builds().owned_in(file).is_empty();
    let _ = std::fs::remove_dir_all(&dir);
    owned
}

/// Lane B item 2: a local component rendered only through a root's callback in its own module
/// (`render(() => <C />, el)`, `createRoot(() => <C />)`, a component that one renders), set
/// up by Solid 2.0.4's `createComponent` under the root: the development build throws on the
/// write in its setup (`REACTIVE_WRITE_IN_OWNED_SCOPE`), out of the module's evaluation. The
/// rule reports it where the project host proves the component owned (`Ask::Owned`,
/// `builds/owned.rs`; a `createRoot` callback is a Solid site of the module's, reported at
/// once). Twins: the root called before the setter's declaration (its temporal dead zone
/// throws first), a root rendered from a cleanup (the guard stands down: the write runs).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn local_components_in_roots() {
    const HEADER: &str = "import { createSignal, createRoot, onCleanup } from \"solid-js\";\nimport { render } from \"@solidjs/web\";\n";
    // (id, body, the rule's verdict: "owned" asked of the host, "direct", or silent; the
    // development build's error, a substring; whether the host proves the component owned)
    let cases: &[(&str, &str, &str, &str, bool)] = &[
        (
            "render",
            "function Local() { const [a, setA] = createSignal(0); __w(\"c\"), setA(1), __ok(\"c\"); return <p>{a()}</p>; }\nrender(() => <Local />, document.body);",
            "owned",
            "REACTIVE_WRITE_IN_OWNED_SCOPE",
            true,
        ),
        (
            "nested",
            "function Inner() { const [a, setA] = createSignal(0); __w(\"c\"), setA(1), __ok(\"c\"); return <p>{a()}</p>; }\nfunction Outer() { return <div><Inner /></div>; }\nrender(() => <Outer />, document.body);",
            "owned",
            "REACTIVE_WRITE_IN_OWNED_SCOPE",
            true,
        ),
        (
            "createRoot",
            "function Local() { const [a, setA] = createSignal(0); __w(\"c\"), setA(1), __ok(\"c\"); return <p>{a()}</p>; }\ncreateRoot(() => <Local />);",
            "direct",
            "REACTIVE_WRITE_IN_OWNED_SCOPE",
            true,
        ),
        (
            "temporal dead zone",
            "function Local() { __w(\"c\"), setA(1), __ok(\"c\"); return <p />; }\nrender(() => <Local />, document.body);\nconst [a, setA] = createSignal(0);",
            "",
            // The compiled module's destructuring declares `setA` before its value: the call
            // throws before any write (a TDZ `ReferenceError` uncompiled).
            "setA is not a function",
            true,
        ),
        (
            "rendered in a cleanup",
            "function Local() { const [a, setA] = createSignal(0); __w(\"c\"), setA(1), __ok(\"c\"); return <p>{a()}</p>; }\nconst dispose = createRoot((d) => { onCleanup(() => { render(() => <Local />, document.body); }); return d; });\ndispose();",
            "",
            "",
            false,
        ),
    ];
    let mut failures = Vec::new();
    let sources: Vec<(String, String, Option<String>)> = cases
        .iter()
        .map(|(id, body, ..)| {
            (
                (*id).to_owned(),
                flagged(&format!("{HEADER}{body}\n")),
                None,
            )
        })
        .collect();
    let ran = run_dev_hosted(&sources);
    for ((id, _, verdict, error, owned), ((_, source, _), ran)) in
        cases.iter().zip(sources.iter().zip(&ran))
    {
        let reports = reported(source);
        let asked = owned_questions_text(source);
        let rule = match (reports.is_empty(), asked.is_empty()) {
            (false, _) => "direct",
            (true, false) => "owned",
            (true, true) => "",
        };
        if rule != *verdict {
            failures.push(format!(
                "{id}: the rule {rule:?} (reports {reports:?}, asked {asked:?}), declared {verdict:?}"
            ));
        }
        let threw = ran
            .errors
            .iter()
            .find(|e| !error.is_empty() && e.contains(error));
        if error.is_empty() {
            if !ran.errors.is_empty() {
                failures.push(format!("{id}: errors {:?}", ran.errors));
            }
        } else if threw.is_none() {
            failures.push(format!("{id}: errors {:?}, declared {error}", ran.errors));
        }
        let host = owned_local_by_host(id, source);
        if host != *owned {
            failures.push(format!(
                "{id}: the host's owned answer {host}, declared {owned}"
            ));
        }
        // A report (direct, or asked and answered yes) is the owned-scope throw.
        if (rule == "direct" || (rule == "owned" && host))
            && *error != "REACTIVE_WRITE_IN_OWNED_SCOPE"
        {
            failures.push(format!("{id}: reported, and the write does not throw so"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The writes the rule gates on `Ask::Owned` in `source` (their text).
fn owned_questions_text(source: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let render = solid_semantic::host::RenderConfig {
        build: Ok(solid_semantic::host::Build::Client),
        uninstrumented: solid_semantic::host::Uninstrumented::PROVEN,
        ..solid_semantic::host::RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: solid_semantic::host::Host {
            render: &render,
            ..solid_semantic::host::Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule("solid/no-write-in-pure-computation").expect("the rule");
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
        &solid_check::Shared::default(),
    );
    checked
        .pending
        .iter()
        .filter(|case| {
            case.questions
                .iter()
                .any(|question| question.ask == solid_check::types::Ask::Owned)
        })
        .flat_map(|case| &case.yes)
        .map(|diagnostic| {
            let before = &source[..diagnostic.span.start as usize];
            let at = before.rfind("__w_").expect("a marked write") + 4;
            let end = source[at..].find(' ').expect("a key") + at;
            source[at..end].to_owned()
        })
        .collect()
}

/// Whether the project host proves a component of `source` (the page's only module,
/// `index.jsx`) owned (`solid_project::builds::owned`), Solid 2.0.4 installed.
fn owned_local_by_host(id: &str, source: &str) -> bool {
    let dir = std::env::temp_dir().join(format!(
        "solid-equiv-owned-local-{}-{}",
        std::process::id(),
        id.replace(' ', "-")
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("node_modules/@solidjs")).unwrap();
    let store = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../node_modules/.pnpm");
    for (name, prefix) in [
        ("solid-js", "solid-js@2.0.4"),
        ("@solidjs/web", "@solidjs+web@2.0.4"),
    ] {
        let entry = std::fs::read_dir(&store)
            .expect("pnpm install")
            .flatten()
            .find(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
            .unwrap_or_else(|| panic!("{prefix} in {}", store.display()));
        std::os::unix::fs::symlink(
            entry.path().join("node_modules").join(name),
            dir.join("node_modules").join(name),
        )
        .unwrap();
    }
    std::fs::write(
        dir.join("package.json"),
        r#"{ "type": "module", "scripts": { "dev": "vite" } }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("index.html"),
        r#"<!doctype html><html><body><script type="module" src="/src/index.jsx"></script></body></html>"#,
    )
    .unwrap();
    let files = [
        (dir.join("src/index.jsx"), source.to_owned()),
        (
            dir.join("vite.config.js"),
            "import solid from '@solidjs/vite-plugin';\nexport default { plugins: [solid()] };\n"
                .to_owned(),
        ),
    ];
    for (path, text) in &files {
        std::fs::write(path, text).unwrap();
    }
    let resolver = solid_resolve::NodeResolver::new(solid_resolve::ResolveOptions {
        lazy: true,
        ..solid_resolve::ResolveOptions::default()
    })
    .with_workspace(vec![dir.clone()]);
    let mut project =
        solid_project::Project::with_checks(resolver, solid_project::Checks::default());
    let texts: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| (path.display().to_string(), text.clone()))
        .collect();
    project.update_many(
        texts
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let file = project.graph().file(&texts[0].0).expect("the module");
    let owned = !project.builds().owned_in(file).is_empty();
    let _ = std::fs::remove_dir_all(&dir);
    owned
}

/// Item 3 and review 5 of lane B (R5-B4, R5-B5, R5-F1): Solid 2.0.4's development build runs a
/// component under a control flow's slot only where the flow renders it: a constant proving
/// it never does leaves the write unrun (no error), and the project host proves the component
/// not owned; a rendered slot (an unknown condition that holds, a control flow's `fallback`
/// or `children` attribute) throws the owned-scope error, and the host proves it owned.
/// `hydrate` in a page no server rendered throws before its code (`_$HY`); `render(code,
/// null)` throws before its code in the development build.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn owned_slots() {
    const HEADER: &str = "import { createSignal, Show, For, Repeat, Switch, Match, Errored, Loading } from \"solid-js\";\nimport { render, hydrate } from \"@solidjs/web\";\nglobalThis.on = true;\nfunction C() { const [a, setA] = createSignal(0); __w(\"c\"), setA(1), __ok(\"c\"); return <p>{a()}</p>; }\n";
    // (id, the module's render, whether C runs (its write throws the owned-scope error))
    let cases: &[(&str, &str, bool)] = &[
        ("plain", "render(() => <C />, document.body);", true),
        (
            "unknown when holds",
            "render(() => <Show when={globalThis.on}><C /></Show>, document.body);",
            true,
        ),
        (
            "unknown and holds",
            "render(() => <div>{globalThis.on && <C />}</div>, document.body);",
            true,
        ),
        (
            "Show fallback",
            "render(() => <Show when={false} fallback={<C />}><p /></Show>, document.body);",
            true,
        ),
        (
            "Show children attribute",
            "render(() => <Show when={true} children={<C />} />, document.body);",
            true,
        ),
        (
            "Errored fallback",
            "const Boom = () => { throw new Error(\"boom\"); };\nrender(() => <Errored fallback={<C />}><Boom /></Errored>, document.body);",
            true,
        ),
        (
            "Errored fallback function",
            "const Boom = () => { throw new Error(\"boom\"); };\nrender(() => <Errored fallback={(err, reset) => <C />}><Boom /></Errored>, document.body);",
            true,
        ),
        (
            "For fallback",
            "render(() => <For each={[]} fallback={<C />}>{() => <p />}</For>, document.body);",
            true,
        ),
        (
            "Switch fallback",
            "render(() => <Switch fallback={<C />}><Match when={false}><p /></Match></Switch>, document.body);",
            true,
        ),
        (
            "Match true",
            "render(() => <Switch><Match when={true}><C /></Match></Switch>, document.body);",
            true,
        ),
        (
            "For empty, element children",
            "render(() => <For each={[]}><C /></For>, document.body);",
            true,
        ),
        (
            "if false",
            "if (false) render(() => <C />, document.body);",
            false,
        ),
        (
            "const false",
            "const DEBUG = false;\nif (DEBUG) render(() => <C />, document.body);",
            false,
        ),
        (
            "Show false",
            "render(() => <Show when={false}><C /></Show>, document.body);",
            false,
        ),
        (
            "Show no when",
            "render(() => <Show><C /></Show>, document.body);",
            false,
        ),
        (
            "Show true fallback",
            "render(() => <Show when={true} fallback={<C />}><p /></Show>, document.body);",
            false,
        ),
        (
            "For empty",
            "render(() => <For each={[]}>{() => <C />}</For>, document.body);",
            false,
        ),
        (
            "For nonempty fallback",
            "render(() => <For each={[1]} fallback={<C />}>{() => <p />}</For>, document.body);",
            false,
        ),
        (
            "Repeat zero",
            "render(() => <Repeat count={0}>{() => <C />}</Repeat>, document.body);",
            false,
        ),
        (
            "Match false",
            "render(() => <Switch><Match when={false}><C /></Match></Switch>, document.body);",
            false,
        ),
        (
            "Match after a true one",
            "render(() => <Switch><Match when={true}><p /></Match><Match when={globalThis.on}><C /></Match></Switch>, document.body);",
            false,
        ),
        (
            "Switch taken fallback",
            "render(() => <Switch fallback={<C />}><Match when={1}><p /></Match></Switch>, document.body);",
            false,
        ),
        (
            "false and",
            "render(() => <div>{false && <C />}</div>, document.body);",
            false,
        ),
        (
            "Match outside Switch",
            "render(() => <div><Match when={true}><C /></Match></div>, document.body);",
            false,
        ),
        (
            "children attribute replaced",
            "render(() => <Show when={true} children={<C />}><p /></Show>, document.body);",
            false,
        ),
        ("render null", "render(() => <C />, null);", false),
        (
            "hydrate without a server render",
            "hydrate(() => <C />, document.body);",
            false,
        ),
    ];
    let sources: Vec<(String, String, Option<String>)> = cases
        .iter()
        .map(|(id, body, _)| {
            (
                (*id).to_owned(),
                flagged(&format!("{HEADER}{body}\n")),
                None,
            )
        })
        .collect();
    let ran = run_dev_hosted(&sources);
    let mut failures = Vec::new();
    for ((id, _, runs), ((_, source, _), ran)) in cases.iter().zip(sources.iter().zip(&ran)) {
        let threw = ran
            .errors
            .iter()
            .any(|error| error.contains("REACTIVE_WRITE_IN_OWNED_SCOPE"));
        // The module's evaluation stops at the error: its marks are read only where it ends.
        let hit = ran.hits.iter().any(|hit| hit == "c");
        if threw != *runs || (hit && !*runs) {
            failures.push(format!(
                "{id}: hits {:?}, errors {:?}, declared runs {runs}",
                ran.hits, ran.errors
            ));
        }
        // Review 10 of lane B, B1: an unknown condition, or an empty list's element children,
        // renders here but proves no render to the host (owned only from positive evidence).
        let proven = *runs
            && !matches!(
                *id,
                "unknown when holds" | "unknown and holds" | "For empty, element children"
            );
        let host = owned_local_by_host(&format!("slots-{id}"), source);
        if host != proven {
            failures.push(format!(
                "{id}: the host's owned answer {host}, declared {runs}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Review 5 of lane B, R5-B3: an `OBSERVE.records` listener is handed Solid 2.0.4's live
/// nodes; one that sets `CONFIG_CHILDREN_FORBIDDEN` (bit 16) on a node's owner makes the next
/// `createComponent` under it throw before the component's setup, so its write never meets
/// the guard. Editing Solid's internals is not ordinary JavaScript (the owner's ruling of
/// 2026-12-10): the routes fact accepts every records listener, and a report this listener
/// alone makes wrong is not a false positive. The runtime rows stay as the record.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn records_listeners_mutating_nodes() {
    const BODY: &str = "const [v, set] = createSignal(0);\nfunction C() { __w(\"c\"), set(1), __ok(\"c\"); return <p>{v()}</p>; }\nfunction App() { const m = createMemo(() => 1); return <div>{m()}<C /></div>; }\nrender(() => <App />, document.body);\n";
    const HEADER: &str = "import { OBSERVE, createSignal, createMemo } from \"solid-js\";\nimport { render } from \"@solidjs/web\";\n";
    // (id, the listener, the guard's error at C's write, the fact refuses the module)
    let cases: &[(&str, &str, bool, bool)] = &[
        ("no listener", "", true, false),
        (
            "an inert listener",
            "OBSERVE.records.subscribe(\"create\", () => { globalThis.__records = (globalThis.__records || 0) + 1; });\n",
            true,
            false,
        ),
        (
            "a listener changing the owner",
            "OBSERVE.records.subscribe(\"create\", (e, node) => { if (node && node._parent) node._parent._config |= 16; });\n",
            false,
            false,
        ),
    ];
    let sources: Vec<(String, String, Option<String>)> = cases
        .iter()
        .map(|(id, listener, ..)| {
            (
                (*id).to_owned(),
                flagged(&format!("{HEADER}{listener}{BODY}")),
                None,
            )
        })
        .collect();
    // Under what the development server injects (`vite-dev`: the performance tracks, which
    // emit the records).
    let ran = run_dev_prelude(&sources, "vite-dev");
    let mut failures = Vec::new();
    for ((id, _, guard, refused), ((_, source, _), ran)) in
        cases.iter().zip(sources.iter().zip(&ran))
    {
        let threw = ran
            .errors
            .iter()
            .any(|error| error.contains("REACTIVE_WRITE_IN_OWNED_SCOPE"));
        if threw != *guard {
            failures.push(format!(
                "{id}: errors {:?}, declared the guard {guard}",
                ran.errors
            ));
        }
        if !*guard && !ran.errors.iter().any(|e| e.contains("FORBIDDEN")) {
            failures.push(format!("{id}: errors {:?}, no forbidden scope", ran.errors));
        }
        let allocator = Allocator::default();
        let module = solid_syntax::parse_source(
            &allocator,
            allocator.alloc_str(source),
            oxc_span::SourceType::tsx(),
        )
        .expect("parses");
        let scoping = oxc_semantic::SemanticBuilder::new()
            .build(&module.program)
            .semantic
            .into_scoping();
        let routes = solid_semantic::instrumentation::routes(&module.program, &scoping, source);
        if routes.hook.is_empty() == *refused {
            failures.push(format!(
                "{id}: hook {:?}, declared refused {refused}",
                routes.hook
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Review 7 of lane B, the parent's scoreboard: eslint-plugin-solid 0.20.1's invalid cases of
/// `no-write-in-pure-computation` #0 (aliased imports), #1, #4 (a store updater), #5 (`{ name }`)
/// and #6 (`const opts = { name }`), each a module-level memo whose compute writes. Each case is
/// written as the suite has it, with `__t` marks around the write and inside its argument:
/// the development build evaluates the argument (a signal read: ordinary code) and then throws
/// `REACTIVE_WRITE_IN_OWNED_SCOPE` in the setter, before the write lands (`ok` never logged).
const ESLINT_CASES: &[(&str, &str)] = &[
    (
        "eslint-0",
        r#"import { createSignal as signal, createMemo as memo } from "solid-js";
const [count, setCount] = signal(0);
const bad = memo(() => {
  __t("w"), setCount((__t("arg"), count() + 1)), __t("ok");
  return count();
});"#,
    ),
    (
        "eslint-1",
        r#"import { createSignal, createMemo } from "solid-js";
const [count, setCount] = createSignal(0);
const bad = createMemo(() => {
  __t("w"), setCount((__t("arg"), count() + 1)), __t("ok");
  return count();
});"#,
    ),
    (
        "eslint-4",
        r#"import { createStore, createMemo } from "solid-js";
const [store, setStore] = createStore({ count: 0 });
const bad = createMemo(() => {
  __t("w"), setStore((draft) => (__t("arg"), draft.count++)), __t("ok");
  return store.count;
});"#,
    ),
    (
        "eslint-5",
        r#"import { createSignal, createMemo } from "solid-js";
const [count, setCount] = createSignal(0, { name: "count" });
const bad = createMemo(() => {
  __t("w"), setCount((__t("arg"), count() + 1)), __t("ok");
  return count();
});"#,
    ),
    (
        "eslint-6",
        r#"import { createSignal, createMemo } from "solid-js";
const opts = { name: "count" };
const [count, setCount] = createSignal(0, opts);
const bad = createMemo(() => {
  __t("w"), setCount((__t("arg"), count() + 1)), __t("ok");
  return count();
});"#,
    ),
];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn eslint_headline_cases_throw_review7() {
    // The memo stores what its compute threw; `after()` reads it, and logs the code.
    let after = "\nexport function after() { try { bad(); __t(\"read\"); } catch (error) { __t(\"threw \" + (error.code || error.message)); } }\n";
    let cases: Vec<(String, String)> = ESLINT_CASES
        .iter()
        .map(|(id, body)| ((*id).to_owned(), format!("{body}{after}")))
        .collect();
    let ran = run_dev(&cases);
    const THREW: &str = "threw [REACTIVE_WRITE_IN_OWNED_SCOPE] Writing to reactive state inside an owned scope (component, computation) is not allowed. Move the write outside or set the `ownedWrite` option if this is intentional. (in computed)@after|";
    let mut failures = Vec::new();
    for ((id, source), ran) in cases.iter().zip(&ran) {
        // The rule reports the write (under a host that proves the program fact).
        // The suite's own text, the write marked by flags the rule proves complete.
        let checked = source
            .replace("__t(\"w\"), ", "__w(\"w\"), ")
            .replace("(__t(\"arg\"), count() + 1)", "count() + 1")
            .replace("(__t(\"arg\"), draft.count++)", "draft.count++")
            .replace(", __t(\"ok\")", ", __ok(\"w\")");
        let reported = reported(&flagged(&checked));
        let store = *id == "eslint-4";
        let expected: Vec<String> = if store {
            // The store's guard throws before it calls the updater.
            vec!["w@setup|".to_owned(), THREW.to_owned()]
        } else {
            // The argument (a signal read) is evaluated, then the setter throws.
            vec![
                "w@setup|".to_owned(),
                "arg@setup|".to_owned(),
                THREW.to_owned(),
            ]
        };
        if ran.trace != expected || reported != ["w"] {
            failures.push(format!(
                "{id}: trace {:?}, errors {:?}, reported {reported:?}",
                ran.trace, ran.errors
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

//! `solid/no-store-mutation-outside-setter` on one module: the stores the call graph proves
//! (`Calls::tracked`) over a root Solid wraps, the depth-one writes, where no setter can be
//! open (`Calls::runs`: client timers, `Calls::sites`), the project host's build, and the
//! TypeScript gate (`Ask::Rejected`). The runtime's agreement (Solid 2.0.4, development and
//! production) is `solid_equiv`'s (`tests/store_writes.rs`).

mod support;

use oxc_allocator::Allocator;
use solid_check::types::{Answer, Ask, TypeScope};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::Redirected;
use solid_semantic::host::{Alias, AskRedirects, Build, Host, Known, OutputMode, RenderConfig};
use support::scaling::assert_linear;

const RULE: &str = "solid/no-store-mutation-outside-setter";

const STORE: &str = "import { createStore } from \"solid-js\";\nconst [state, setState] = createStore({ count: 0, list: [1], user: { name: \"a\" }, flag: true });\n";

/// How the module is checked.
#[derive(Clone)]
struct Run {
    dialect: SourceType,
    programs: TypeScope,
    render: RenderConfig,
    /// The type layer's answer to "does TypeScript accept the write" (`None`: no layer).
    accepted: Option<Answer>,
    /// What the host's resolver says of the module's Solid specifiers.
    redirects: Redirected,
}

impl Default for Run {
    /// A `.jsx` file no checking program holds, in a project's client build.
    fn default() -> Self {
        Run {
            dialect: SourceType::jsx(),
            programs: TypeScope::Unchecked,
            render: client(),
            accepted: None,
            redirects: Redirected::NONE,
        }
    }
}

impl Run {
    fn go(&self, source: &str) -> Vec<String> {
        let allocator = Allocator::default();
        let module = solid_syntax::parse_source(&allocator, source, self.dialect)
            .unwrap_or_else(|error| panic!("{}: {source}", error.message));
        let redirects = || self.redirects;
        let options = AnalysisOptions {
            host: Host {
                programs: self.programs,
                render: &self.render,
                ask_redirects: Some(AskRedirects(&redirects)),
                ..Host::default()
            },
            ..AnalysisOptions::default()
        };
        let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
        let check = solid_check::rule(RULE).expect("the rule");
        let checked = solid_check::run_typed(
            &module,
            &facts,
            None,
            &options,
            &[solid_check::RuleSetting::new(check, Severity::Error)],
            &solid_check::Shared::default(),
        );
        let mut diagnostics = checked.diagnostics;
        for case in &checked.pending {
            let resolved = case.resolve(|question| match question.ask {
                Ask::Rejected(codes) => {
                    assert_eq!(codes.as_slice(), [2339, 2540, 2542, 2551, 2704, 2790, 7053]);
                    match self.accepted {
                        Some(Answer::Yes) => Answer::No,
                        Some(Answer::No) => Answer::Yes,
                        _ => Answer::Unknown,
                    }
                }
                other => panic!("asked {other:?}"),
            });
            diagnostics.extend(resolved.iter().cloned());
        }
        diagnostics.sort_by_key(|diagnostic| diagnostic.span.start);
        diagnostics
            .iter()
            .map(|diagnostic| {
                assert_eq!(diagnostic.code, RULE);
                assert!(diagnostic.suggestions.is_empty(), "no fix");
                assert!(diagnostic.message.contains("STORE_WRITE_OUTSIDE_SETTER"));
                assert_eq!(diagnostic.severity, Severity::Error);
                source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
            })
            .collect()
    }
}

fn reported(source: &str) -> Vec<String> {
    Run::default().go(source)
}

#[track_caller]
fn silent(source: &str) {
    assert_eq!(reported(source), Vec::<String>::new(), "{source}");
}

/// The client build where a host read a module of the program that reaches a hook breaking
/// every premise (`Uninstrumented::REFUTED`): what completes past a module-body write's warning
/// is the module's own proof alone. Without a host's reading an ordinary program's premise
/// holds ([`uninstrumented`]'s answers: the owner's ruling of 2026-12-10).
fn client() -> RenderConfig {
    RenderConfig {
        build: Ok(Build::Client),
        uninstrumented: solid_semantic::host::Uninstrumented::REFUTED,
        ..RenderConfig::UNKNOWN
    }
}

/// [`client`] where the host attests that no other module installs one of Solid's runtime
/// hooks (`RenderConfig::uninstrumented`, re-review of lane B): only then does anything past
/// a module-body store write complete (a diagnostics listener another module subscribed may
/// throw inside the first one's warning).
fn uninstrumented() -> RenderConfig {
    RenderConfig {
        uninstrumented: solid_semantic::host::Uninstrumented::PROVEN,
        ..client()
    }
}

fn attested(source: &str) -> Vec<String> {
    Run {
        render: uninstrumented(),
        ..Run::default()
    }
    .go(source)
}

/// [`attested`] in TypeScript the type layer accepts.
fn attested_ts(source: &str) -> Vec<String> {
    Run {
        render: uninstrumented(),
        dialect: SourceType::tsx(),
        accepted: Some(Answer::Yes),
        ..Run::default()
    }
    .go(source)
}

#[track_caller]
fn attested_silent(source: &str) {
    assert_eq!(attested(source), Vec::<String>::new(), "{source}");
}

/// Each write shape in a timer's callback, each in a module of its own: a holder's first
/// registration is the only one executes proves runs (a global timer's read is not in
/// `completes`' list, so a second registration may not be reached).
#[test]
fn writes_in_timers() {
    for (registration, expected) in [
        ("setTimeout(() => state.count++);", &["state.count"][..]),
        // Only the first write: a store write is not in `completes`' list (a proxy's trap), so
        // what follows it may not be reached.
        (
            "setInterval(() => { state.count = 1; state.count += 2; state.flag ||= false; }, 10);",
            &["state.count"],
        ),
        // A compound or logical write reads the key through the `get` trap before its trap
        // runs: in a timer's callback a tracked read may have made the key's node, whose
        // read runs core's `read()` (devtools hooks, hydration snapshots): not proven to
        // complete, so the write is not proven to reach its trap (review B1) under a host
        // that does not prove the read premise; where it does, the first is reported and
        // the second never writes (`timer_compound_and_logical_reach_the_trap_item1`).
        // Review 11 of lane B, B9: base's report stands where nothing proves the write never
        // reaches the trap (an unproven read premise proves nothing); `flag` is seeded `true`
        // and the store is closed, so `||=` provably never writes.
        (
            "setInterval(() => { state.count += 2; }, 10);",
            &["state.count"],
        ),
        ("setInterval(() => { state.flag ||= false; }, 10);", &[]),
        (
            "const key = \"count\";\nsetTimeout(() => { state[key] = 2; });",
            &["state[key]"],
        ),
        (
            "setTimeout(function () { state.count--; });",
            &["state.count"],
        ),
        (
            "setTimeout(() => { (state).count = 0; });",
            &["(state).count"],
        ),
        (
            "setTimeout(() => { delete state.flag; }, 0);",
            &["state.flag"],
        ),
        // A microtask (#4): not reported (#83).
        ("queueMicrotask(() => { delete state.flag; });", &[]),
        // A worker has no `requestAnimationFrame`, Safari no `requestIdleCallback`: reading
        // either may throw, and the callback never runs.
        ("requestAnimationFrame(() => { state.count = 1; });", &[]),
        ("requestIdleCallback(() => { state.count = 1; });", &[]),
        // The write's own operands throw first (`e` is `undefined`): never runs.
        ("setTimeout((e) => { state[e.target.name] = 1; });", &[]),
    ] {
        assert_eq!(
            reported(&format!("{STORE}{registration}\n")),
            expected,
            "{registration}"
        );
    }
}

/// A native handler may be entered by a synchronous dispatch (`form.requestSubmit()`,
/// `el.click()`) inside a setter's callback, where the write lands: never reported.
#[test]
fn handlers_are_silent() {
    silent(&format!(
        "{STORE}export const App = () => <button onClick={{() => {{ state.count++; delete state.flag; }}}} />;\n"
    ));
    // The second review's reproducer: a click dispatches submit inside the setter.
    silent(&format!(
        r#"{STORE}export const App = () => {{
  let form;
  return <>
    <form ref={{el => {{ form = el; }}}} onSubmit={{e => {{ e.preventDefault(); state.count++; }}}} />
    <button type="button" onClick={{() => setState(() => {{ form.requestSubmit(); }})}} />
  </>;
}};
"#
    ));
}

/// Every store kind the rule knows: reported only where executes proves the registration
/// runs, which needs the store's creation in `completes`' list (F1-P: `createStore` over an
/// object or array literal, its tuple destructured with or without the setter; in the client
/// build an optimistic, derived or optioned store, and a projection, over a literal seed); the
/// others are lost recall.
#[test]
fn every_store_kind() {
    let header =
        "import { createStore, createOptimisticStore, createProjection } from \"solid-js\";\n";
    for (create, expected) in [
        ("const [a, setA] = createStore({ n: 0 });", &["a.n"][..]),
        ("const [a, setA] = createStore([1]);", &["a[0]"]),
        ("const [a] = createStore({ n: 0 });", &["a.n"]),
        (
            "const [a, setA] = createOptimisticStore({ n: 0 });",
            &["a.n"],
        ),
        (
            "const [a, setA] = createStore((draft) => { draft.n = 1; }, { n: 0 });",
            &["a.n"],
        ),
        (
            "const a = createProjection((draft) => { draft.n = 2; }, { n: 0 });",
            &["a.n"],
        ),
        (
            "const [a] = createStore({ n: 0 }, { shallow: true, key: \"id\" });",
            &["a.n"],
        ),
        // Lost: a development name option (it may be converted), a generator derive, a projection over no seed (not in `completes`' list).
        ("const [a] = createStore({ n: 0 }, { name: \"a\" });", &[]),
        (
            "const [a] = createStore(function* (draft) {}, { n: 0 });",
            &[],
        ),
        ("const a = createProjection((draft) => {});", &[]),
    ] {
        let write = if create.contains("[1]") {
            "a[0] = 2"
        } else {
            "a.n = 1"
        };
        let source = format!("{header}{create}\nsetTimeout(() => {{ {write}; }});\n");
        assert_eq!(reported(&source), expected, "{create}");
        // The rule's own logic, before the executes filter, reports every one.
        let own = solid_check::unfiltered(|| reported(&source));
        assert_eq!(own.len(), 1, "{create}: {own:?}");
    }
}

/// Solid serves a `markRaw`'d root (or one a shallow store ingested, or of an unwrappable
/// class) as is, where the write works: only a fresh object or array literal is a proxy.
#[test]
fn raw_or_unknown_roots_are_silent() {
    for create in [
        "import { markRaw } from \"solid-js\";\nconst [state] = createStore(markRaw({ n: 0 }));",
        "const init = { n: 0 };\nconst [state] = createStore(init);",
        "const [state] = createStore(new Map());",
        "const [state] = createStore({ __proto__: null, n: 0 });",
        "const [state] = createStore((d) => {}, makeSeed());",
        "const args = [{ n: 0 }];\nconst [state] = createStore(...args);",
        "import { createProjection } from \"solid-js\";\nconst state = createProjection(() => {}, seed);",
        "import { createOptimisticStore } from \"solid-js\";\nconst [state] = createOptimisticStore(seed);",
    ] {
        silent(&format!(
            "import {{ createStore }} from \"solid-js\";\n{create}\nsetTimeout(() => {{ state.n++; }});\n"
        ));
    }
}

/// A namespace import's member is the primitive too; `@solidjs/signals` exports it.
#[test]
fn namespace_and_signals() {
    let source = r#"import * as S from "solid-js";
import { createStore } from "@solidjs/signals";
const [a, setA] = S.createStore({ n: 0 });
const [b, setB] = createStore({ n: 0 });
setTimeout(() => { a.n = 1; });
setTimeout(() => { b.n = 1; });
"#;
    // The second registration follows the first, which returns in the client build (F1-T:
    // the global timer given a function, F4 vouching for the timers).
    assert_eq!(reported(source), ["a.n", "b.n"]);
    let source = r#"import { createStore } from "@solidjs/signals";
const [b, setB] = createStore({ n: 0 });
setTimeout(() => { b.n = 1; });
"#;
    assert_eq!(reported(source), ["b.n"]);
}

/// The draft write stays silent: inside a setter's callback, through the draft or the store's
/// own binding; a projection's or derived store's function; a helper a setter's callback calls.
#[test]
fn draft_writes_are_silent() {
    silent(&format!(
        r#"{STORE}function bump() {{ state.count++; }}
setTimeout(() => setState((s) => {{ s.count++; delete s.flag; s.list.push(2); }}));
setTimeout(() => setState(() => {{ state.count = 5; }}));
setTimeout(() => setState(() => bump()));
setTimeout(() => setState(function () {{ state.count = 1; }}));
"#
    ));
    silent(
        r#"import { createStore, createProjection } from "solid-js";
const [c] = createStore((draft) => { draft.n = 1; c.n = 2; }, { n: 0 });
const d = createProjection((draft) => { draft.n = 2; d.n = 3; }, { n: 0 });
"#,
    );
}

/// Only the callback's own code: a nested function may run anywhere (a callback, a helper).
#[test]
fn nested_functions_and_helpers_are_silent() {
    for callback in [
        "() => [1].forEach(() => { state.count = 3; })",
        "() => helper()",
        "function f(n) { if (n) f(0); state.count = 4; }",
        "async () => { state.count = 5; }",
        "function* () { state.count = 7; }",
        "() => { class A { static { state.count = 6; } } }",
    ] {
        silent(&format!(
            "{STORE}function helper() {{ state.count = 1; }}\nconst named = () => {{ state.count = 2; }};\nsetTimeout({callback});\n"
        ));
    }
}

/// Fact C4 (#83): a timer's callback passed by name, a `const` function used nowhere else,
/// and never a function that may reach itself (a named function expression, in place or by
/// name, or a function expression in a module that reads `arguments`).
#[test]
fn timer_callbacks_by_name() {
    for (code, expected) in [
        (
            "const named = () => { state.count = 2; };\nsetTimeout(named);",
            true,
        ),
        (
            "const named = function () { state.count = 2; };\nsetInterval(named, 10);",
            true,
        ),
        (
            "export const App = () => { const tick = () => { state.count = 2; }; setTimeout(tick); return <p />; };",
            true,
        ),
        // Ruling E: some importer calls `start` (the rule opts in to the entry).
        (
            "export function start() { const tick = () => { state.count = 2; }; setTimeout(tick); }",
            true,
        ),
        // The function also runs elsewhere, or may.
        (
            "const named = () => { state.count = 2; };\nsetTimeout(named);\nnamed();",
            false,
        ),
        (
            "export const named = () => { state.count = 2; };\nsetTimeout(named);",
            false,
        ),
        (
            "let named = () => { state.count = 2; };\nsetTimeout(named);",
            false,
        ),
        (
            "const named = () => { state.count = 2; };\nconst alias = named;\nsetTimeout(alias);",
            false,
        ),
        // Fact C4 reads a `const` registered in the function declaring it only, whatever
        // ruling E says of `start`.
        (
            "const named = () => { state.count = 2; };\nexport function start() { setTimeout(named); }",
            false,
        ),
        (
            "function named() { state.count = 2; }\nsetTimeout(named);",
            false,
        ),
        (
            "const named = async () => { state.count = 2; };\nsetTimeout(named);",
            false,
        ),
        (
            "const named = () => { state.count = 2; };\nsetTimeout(named);\nsetTimeout(named);",
            false,
        ),
        // A microtask: not reported (#83), by name as in place.
        (
            "const named = () => { state.count = 2; };\nqueueMicrotask(named);",
            false,
        ),
        // A function that may reach itself hands itself to a setter.
        (
            "let armed = false;\nconst fn = function tick() { if (armed) state.count = 17; else { armed = true; setState(() => tick()); } };\nsetTimeout(fn);",
            false,
        ),
        (
            "let armed = false;\nsetTimeout(function tick() { if (armed) state.count = 18; else { armed = true; setState(() => tick()); } });",
            false,
        ),
        (
            "const fn = function () { state.count = 2; capture(arguments); };\nsetTimeout(fn);",
            false,
        ),
        (
            "setTimeout(function () { state.count = 2; });\nfunction f() { return arguments.length; }",
            false,
        ),
        // The module may replace the timer.
        (
            "globalThis.setTimeout = (fn) => fn();\nconst named = () => { state.count = 2; };\nsetTimeout(named);",
            false,
        ),
    ] {
        let found = reported(&format!("{STORE}{code}\n"));
        assert_eq!(found.len(), usize::from(expected), "{code}: {found:?}");
    }
}

/// Ruling E (`Entries::exported_functions`): some importer calls each exported function that is
/// not component-shaped, after the module loaded. Only its own code is proven invoked: a timer
/// it registers runs its callback from the event loop, whatever the importer's context. Every
/// twin that is no such entry, or whose registration may not run, is silent.
#[test]
fn exported_functions_ruling_e() {
    for code in [
        "export function start() { setTimeout(() => { state.count = 2; }); }",
        "export const start = () => { setTimeout(() => { state.count = 2; }); };",
        "export const start = function () { setInterval(() => { state.count = 2; }, 10); };",
        "export default function start() { setTimeout(() => { state.count = 2; }); }",
        // Review 5 of lane B, R5-F3: an anonymous default's export is its only name.
        "export default function () { setTimeout(() => { state.count = 2; }); }",
        "export default () => { setTimeout(() => { state.count = 2; }); };",
        "export default (function () { setTimeout(() => { state.count = 2; }); });",
        "function start() { setTimeout(() => { state.count = 2; }); }\nexport { start };",
        "function start() { setTimeout(() => { state.count = 2; }); }\nexport { start as begin };",
        // A Solid primitive after the registration does not stop it.
        "import { createMemo } from \"solid-js\";\nexport function start() { setTimeout(() => { state.count = 2; }); createMemo(() => 1); }",
        // Its parameters are opaque, but read nowhere before the registration.
        "export function start(e) { setTimeout(() => { state.count = 2; }); return e.target.name; }",
    ] {
        let found = reported(&format!("{STORE}{code}\n"));
        assert_eq!(found, ["state.count"], "{code}");
    }
    for code in [
        // Not entries: deferred, written, a member, another module's.
        "export async function start() { setTimeout(() => { state.count = 2; }); }",
        "export function* start() { setTimeout(() => { state.count = 2; }); }",
        "export let start = () => { setTimeout(() => { state.count = 2; }); };\nstart = () => {};",
        "export function start() { setTimeout(() => { state.count = 2; }); }\nstart = () => {};",
        "export const api = { start() { setTimeout(() => { state.count = 2; }); } };",
        "export const api = { start: () => { setTimeout(() => { state.count = 2; }); } };",
        "export class Api { start() { setTimeout(() => { state.count = 2; }); } }",
        "export class Api { static start() { setTimeout(() => { state.count = 2; }); } }",
        "export { start } from \"./other\";\nexport * from \"./other\";",
        "function start() { setTimeout(() => { state.count = 2; }); }",
        // A function the export calls is not followed into by E's premise alone.
        "function inner() { setTimeout(() => { state.count = 2; }); }\nexport function start() { return [inner]; }",
        // The registration may not run: a parameter's member, `this`, a call before it.
        "export function start(e) { e.target.name; setTimeout(() => { state.count = 2; }); }",
        "export function start({ name }) { setTimeout(() => { state.count = 2; }); }",
        "export function start() { this.name; setTimeout(() => { state.count = 2; }); }",
        "import { prep } from \"./prep\";\nexport function start() { prep(); setTimeout(() => { state.count = 2; }); }",
        "export function start(n) { if (n) setTimeout(() => { state.count = 2; }); }",
        "export function start() { return; setTimeout(() => { state.count = 2; }); }",
        // The importer's context is unknown: a Solid primitive created before the registration
        // throws inside an effect's callback (development: `PRIMITIVE_IN_EFFECT_CALLBACK`), in
        // its own code or a local function's, and a compute function is not followed into.
        "import { createMemo } from \"solid-js\";\nexport function start() { createMemo(() => 1); setTimeout(() => { state.count = 2; }); }",
        "import { createMemo } from \"solid-js\";\nexport function start() { createMemo(() => { setTimeout(() => { state.count = 2; }); }); }",
        "import { createEffect } from \"solid-js\";\nexport function start() { createEffect(() => 1, () => {}); setTimeout(() => { state.count = 2; }); }",
        "import { createRenderEffect } from \"solid-js\";\nexport function start() { createRenderEffect(() => 1, () => {}); setTimeout(() => { state.count = 2; }); }",
        "import { createRenderEffect } from \"solid-js\";\nexport function start() { createRenderEffect(() => { setTimeout(() => { state.count = 2; }); }, () => {}); }",
        "import { createEffect } from \"solid-js\";\nexport function start() { createEffect(() => { setTimeout(() => { state.count = 2; }); }, () => {}); }",
        "import { createSignal } from \"solid-js\";\nexport function start() { const [a] = createSignal(0); setTimeout(() => { state.count = 2; }); }",
        "import { createMemo } from \"solid-js\";\nfunction make() { createMemo(() => 1); }\nexport function start() { make(); setTimeout(() => { state.count = 2; }); }",
        "export function start() { const s = createStore({ n: 0 }); setTimeout(() => { state.count = 2; }); }",
        // A local component it renders is not followed into either.
        "function Child() { setTimeout(() => { state.count = 2; }); return null; }\nexport function start() { return <Child />; }",
        // The module may not load: nothing calls its exports.
        "null.x;\nexport function start() { setTimeout(() => { state.count = 2; }); }",
        "throw new Error(\"no\");\nexport function start() { setTimeout(() => { state.count = 2; }); }",
        // The module reads `later` in its temporal dead zone: it never loads.
        "later;\nconst later = 1;\nexport function start() { setTimeout(() => { state.count = 2; }); }",
    ] {
        silent(&format!("{STORE}{code}\n"));
    }
    // F1-D: the module's own direct call runs the registration (a module chain, not ruling
    // E's); a call under a data condition does not.
    assert_eq!(
        reported(&format!(
            "{STORE}export function start() {{ setTimeout(() => {{ state.count = 2; }}); }}\nstart();\n"
        )),
        ["state.count"]
    );
    silent(&format!(
        "{STORE}export function start() {{ setTimeout(() => {{ state.count = 2; }}); }}\nif (globalThis.go) start();\n"
    ));
    // From a component's body, transitively; not after a helper that throws first.
    assert_eq!(
        reported(&format!(
            "{STORE}function start() {{ setTimeout(() => {{ state.count = 3; }}); }}\nfunction init() {{ start(); }}\nexport function App() {{ init(); return <p />; }}\n"
        )),
        ["state.count"]
    );
    silent(&format!(
        "{STORE}function bad() {{ throw new Error(\"x\"); }}\nfunction start() {{ setTimeout(() => {{ state.count = 3; }}); }}\nexport function App() {{ bad(); start(); return <p />; }}\n"
    ));
    silent(&format!(
        "{STORE}function start() {{ setTimeout(() => {{ state.count = 3; }}); }}\nexport function App() {{ start?.(); return <p />; }}\n"
    ));
    // A server-function module: its exports are the server's, never the client's.
    silent(&format!(
        "\"use server\";\n{STORE}export function start() {{ setTimeout(() => {{ state.count = 2; }}); }}\n"
    ));
}

/// Ruling E with fact M6's piece P3a in reach (the host attests the DOM's output): a
/// props-blind local component's tag completes only outside ruling E's context. Before the
/// registration, development's `createComponent` creates a root, which throws inside an
/// effect's callback (`PRIMITIVE_IN_EFFECT_CALLBACK`): silent. After it, the timer is
/// registered first: reported (the twin showing the rule reports under this host).
#[test]
fn exported_functions_ruling_e_component_tags() {
    let dom = Run {
        render: RenderConfig {
            build: Ok(Build::Client),
            generate: Known::Known(OutputMode::Dom),
            ..RenderConfig::UNKNOWN
        },
        ..Run::default()
    };
    let child = "function Child() { return null; }\n";
    assert_eq!(
        dom.go(&format!(
            "{STORE}{child}export function start() {{ setTimeout(() => {{ state.count = 2; }}); return <Child />; }}\n"
        )),
        ["state.count"]
    );
    assert_eq!(
        dom.go(&format!(
            "{STORE}{child}export function start() {{ const view = <Child />; setTimeout(() => {{ state.count = 2; }}); return view; }}\n"
        )),
        Vec::<String>::new()
    );
}

/// Ruling E's reports as whole modules (each a template the delta gate expands into a fixture):
/// a declaration and an arrow, each registering a timer an importer's call starts.
#[test]
fn exported_function_timers_as_modules() {
    assert_eq!(
        reported(&format!(
            r#"{STORE}export function start() {{
  setTimeout(() => {{ state.count = 1; }});
}}
"#
        )),
        ["state.count"]
    );
    assert_eq!(
        reported(&format!(
            r#"{STORE}export const start = () => {{
setTimeout(() => {{ state.count = 1; }});
}};
"#
        )),
        ["state.count"]
    );
}

/// Writes elsewhere: a component's body, an effect, a cleanup, a memo (the module body's own
/// code is `module_body_writes`).
#[test]
fn other_places_are_silent() {
    silent(&format!(
        r#"{STORE}import {{ createEffect, onCleanup, createMemo }} from "solid-js";
export const App = () => {{
  state.count = 2;
  createEffect(() => state.count, () => {{ state.count = 3; }});
  onCleanup(() => {{ state.count = 4; }});
  createMemo(() => {{ state.count = 5; }});
  return <Child onClick={{() => {{ state.count = 6; }}}} />;
}};
"#
    ));
}

/// Deeper than the root: a value below it may be raw (a shallow store's, a `Date`, `markRaw`).
#[test]
fn deeper_paths_and_other_receivers_are_silent() {
    silent(&format!(
        r#"{STORE}const alias = state;
export function start(props) {{
  setTimeout(() => {{ state.user.name = "b"; state.list[0] = 2; state.list.push(3); }});
  setTimeout(() => {{ alias.count = 1; }});
  setTimeout(() => {{ Object.assign(state, {{ count: 1 }}); [state.count] = [1]; }});
  setTimeout((state) => {{ state.count = 1; }});
  setTimeout(() => {{ props.state.count = 1; }});
}}
"#
    ));
}

#[test]
fn not_solid_stores() {
    silent(
        r#"import { createStore } from "solid-js/store";
import { createMutable } from "solid-js";
import { createStore as mine } from "./store";
const [a] = createStore({ n: 0 });
const b = createMutable({ n: 0 });
const [c] = mine({ n: 0 });
setTimeout(() => { a.n = 1; b.n = 1; c.n = 1; });
"#,
    );
    // An opaque module: `eval` may reach any binding.
    silent(&format!(
        "{STORE}eval(\"\");\nsetTimeout(() => {{ state.count = 1; }});\n"
    ));
}

/// A bundler alias or the project's resolver may send Solid's specifiers elsewhere: no store is
/// proven then (`CheckCx::solid_host`).
#[test]
fn not_through_a_redirected_solid() {
    let source = format!("{STORE}setTimeout(() => {{ state.count = 1; }});\n");
    assert_eq!(reported(&source), ["state.count"]);
    for alias in [
        Alias::Text {
            find: "solid-js".to_owned(),
            replacement: "./compat.js".to_owned(),
        },
        Alias::Regex {
            source: "^solid".to_owned(),
            flags: String::new(),
        },
        Alias::Opaque,
    ] {
        let run = Run {
            render: RenderConfig {
                aliases: Known::Known(vec![alias]),
                ..client()
            },
            ..Run::default()
        };
        assert_eq!(run.go(&source), Vec::<String>::new());
    }
    let run = Run {
        redirects: Redirected::ALL,
        ..Run::default()
    };
    assert_eq!(run.go(&source), Vec::<String>::new());
}

/// Only a project's proven client build: `solid-js`'s server entry makes a store a plain
/// object, and an unknown build may be the server's.
#[test]
fn timers_in_the_client_build() {
    let source = format!("{STORE}setTimeout(() => {{ state.count++; }}, 10);\n");
    assert_eq!(reported(&source), ["state.count"]);
    for render in [
        RenderConfig::UNKNOWN,
        RenderConfig {
            build: Ok(Build::Server),
            ..RenderConfig::UNKNOWN
        },
    ] {
        let run = Run {
            render,
            ..Run::default()
        };
        assert_eq!(run.go(&source), Vec::<String>::new());
    }
    // A shadowed timer is anyone's function.
    let shadowed =
        format!("{STORE}const setTimeout = (f) => f();\nsetTimeout(() => {{ state.count++; }});\n");
    assert_eq!(reported(&shadowed), Vec::<String>::new());
}

/// A compile host (no resolver of its own: `Host::ask_redirects` is `None`) infers its build
/// from its output, and its bundler may resolve the server entry or redirect `solid-js`
/// (`resolve.conditions`, a plugin's `resolveId`): silent even for a client build.
#[test]
fn compile_hosts_are_silent() {
    let source = format!("{STORE}setTimeout(() => {{ state.count++; }}, 0);\n");
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::jsx()).unwrap();
    let render = client();
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unchecked,
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).unwrap();
    let diagnostics = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Error)],
    );
    assert!(diagnostics.is_empty());
}

/// A timer global the module writes, or the global object it names, may run the callback
/// synchronously (`globalThis.setTimeout = fn => fn()` inside a setter's callback).
#[test]
fn replaceable_timers_are_silent() {
    for replace in [
        "setState(() => {\n  const original = globalThis.setTimeout;\n  try { globalThis.setTimeout = fn => fn(); setTimeout(() => { state.count++; }, 0); }\n  finally { globalThis.setTimeout = original; }\n});",
        "window.setTimeout = (fn) => fn();\nsetTimeout(() => { state.count++; });",
        "setTimeout = (fn) => fn();\nsetTimeout(() => { state.count++; });",
        "queueMicrotask = (fn) => fn();\nsetTimeout(() => { state.count++; });",
        "Object.assign(self, { setTimeout: (fn) => fn() });\nsetTimeout(() => { state.count++; });",
    ] {
        silent(&format!("{STORE}{replace}\n"));
    }
}

/// TypeScript: reported only where the coverage fact proves the file unchecked, or the type
/// layer answers that TypeScript reports none of the codes at the target.
#[test]
fn typescript() {
    let body = "setTimeout(() => { state.count = 1; });\n";
    let source = format!("{STORE}{body}");
    let tsx = Run {
        dialect: SourceType::tsx(),
        programs: TypeScope::Unknown,
        ..Run::default()
    };
    assert_eq!(tsx.go(&source), Vec::<String>::new(), "no type layer");
    let accepted = Run {
        accepted: Some(Answer::Yes),
        ..tsx.clone()
    };
    assert_eq!(accepted.go(&source), ["state.count"]);
    let rejected = Run {
        accepted: Some(Answer::No),
        ..tsx.clone()
    };
    assert_eq!(rejected.go(&source), Vec::<String>::new());
    let nocheck = format!("// @ts-nocheck\n{STORE}{body}");
    assert_eq!(tsx.go(&nocheck), ["state.count"]);
    // JavaScript under `// @ts-check`: asked, as TypeScript.
    let check = format!("// @ts-check\n{STORE}{body}");
    assert_eq!(reported(&check), Vec::<String>::new());
    let checked_js = Run {
        accepted: Some(Answer::Yes),
        ..Run::default()
    };
    assert_eq!(checked_js.go(&check), ["state.count"]);
    // JavaScript the host does not place, with no type layer: silent.
    let unknown = Run {
        programs: TypeScope::Unknown,
        ..Run::default()
    };
    assert_eq!(unknown.go(&source), Vec::<String>::new());
}

#[test]
fn server_only_code_is_silent() {
    silent(&format!(
        r#"{STORE}export async function act() {{
  "use server";
  setTimeout(() => {{ state.count = 1; }});
}}
"#
    ));
}

/// One walk and constant work per write: linear in the number of timers.
#[test]
fn linear_in_timers() {
    assert_linear(
        "store writes in timers",
        512,
        |n| {
            let mut source = String::from(STORE);
            for _ in 0..n {
                source.push_str("setTimeout(() => { state.count++; delete state.flag; });\n");
            }
            source
        },
        |source| {
            let found = reported(source);
            assert!(!found.is_empty());
        },
    );
}

/// The function graph (#274) is linear too: accessors, methods, member names, computed reads of
/// the store and getters of computations, each `n` times; one search back from the functions
/// that may call answers every accessor.
#[test]
fn linear_in_the_function_graph() {
    assert_linear(
        "store rule's function graph",
        512,
        |n| {
            let mut source = format!(
                "import {{ createMemo }} from \"solid-js\";\n{STORE}setTimeout(() => {{ state.count = 1; }});\n"
            );
            for i in 0..n {
                source.push_str(&format!(
                    "const o{i} = {{ get x{i}() {{ return 1; }}, m{i}() {{ return this.x{i} + f{i}(\"k\"); }} }};\nconst f{i} = (k) => state[k];\nconst g{i} = createMemo(() => o{i}.m{i}());\nexport const A{i} = () => <p>{{g{i}()}}</p>;\n"
                ));
            }
            source
        },
        |source| {
            reported(source);
        },
    );
}

/// #329: the window is linear too: `n` timers in components and in the module, each reaching a
/// shared chain of helpers (each node takes at most two timer labels), user listeners holding
/// loops, and `n` components rendering each other.
#[test]
fn linear_in_the_window() {
    assert_linear(
        "store rule's starvation window",
        256,
        |n| {
            let mut source = STORE.to_string();
            for i in 0..n {
                source.push_str(&format!(
                    "const h{i} = () => h{}();\nsetTimeout(() => {{ state.count = {i}; h0(); }}, 20);\nexport const A{i} = () => {{ setTimeout(() => {{ state.count = {i}; }}, 20); return <button onClick={{() => {{ while (Date.now() < {i}) {{}} }}}}><A{} /></button>; }};\n",
                    i + 1,
                    (i + 1) % n,
                ));
            }
            source.push_str(&format!(
                "const h{n} = () => {{ while (Date.now() < 0) {{}} }};\n"
            ));
            source
        },
        |source| {
            reported(source);
        },
    );
}

/// The first review's reproducers (`reviews/pr9.md`, findings 1 to 5): each write runs inside a
/// setter's callback, or below a root a raw value may hold, or where TypeScript reports it;
/// all silent.
#[test]
fn first_review_reproducers_stay_silent() {
    for body in [
        // 1: functions a setter's callback reaches.
        "class Counter { inc() { state.count++ } }\nconst c = new Counter(); setState(() => c.inc());",
        "function makeInc() { return () => { state.count++ } }\nconst inc = makeInc(); setState(() => inc());",
        "let handler; handler = () => { state.count++ };\nsetState(() => handler());",
        "const actions = { inc() { state.count++ } };\nconst { inc } = actions; setState(() => inc());",
        "const registry = []; registry.push(() => { state.count++ });\nsetState(() => registry.forEach(f => f()));",
        // 2: the setter escapes.
        "const api = { set: setState };\napi.set(() => { state.count++ });",
        "setState.call(null, () => { state.count = 3 });",
        "function Child(props) { return <button onClick={() => props.update(() => { state.count++ })} /> }\nexport function App() { return <Child update={setState} /> }",
        "function bump() { const up = setState; up(() => { state.count++ }) }",
        "function helper(set) { set(() => { state.count = 2 }) }\nhelper(setState);",
        // 4: a Solid call as the setter's argument.
        "import { untrack } from \"solid-js\";\nsetState(untrack(() => () => { state.count = 5 }));",
        // 5: a raw value below the root.
        "import { markRaw } from \"solid-js\";\nconst [raw] = createStore({ buffer: markRaw([]) });\nsetTimeout(() => { raw.buffer.push(1); raw.buffer.length = 0; });",
    ] {
        silent(&format!("{STORE}{body}\n"));
    }
    // 3: a declared `readonly` type: TypeScript reports the write (TS2540), the layer says so.
    let source = format!(
        "{STORE}type S = {{ readonly count: number }};\nconst [s]: [S, unknown] = createStore({{ count: 0 }});\nsetTimeout(() => {{ s.count = 1; }});\n"
    );
    let rejected = Run {
        dialect: SourceType::tsx(),
        programs: TypeScope::Unknown,
        accepted: Some(Answer::No),
        ..Run::default()
    };
    assert_eq!(rejected.go(&source), Vec::<String>::new());
}

/// Review of F1-P: under `shallow`, Solid ingests each of the seed's values, and development
/// throws on one a deep store already wraps (`markRawOne`), so the store's creation (and the
/// registration after it) may not complete: silent. Its twins, whose seed holds fresh literals
/// only or whose `shallow` is `false`, report.
#[test]
fn a_shallow_store_ingesting_a_deep_store_s_value() {
    let header = "import { createStore, createMemo } from \"solid-js\";\nconst inner = { id: 1 };\nconst [deep, setDeep] = createStore({ inner });\ncreateMemo(() => deep.inner.id);\n";
    let timer = "setTimeout(() => { a.n = 1; });\n";
    for (create, expected) in [
        (
            "const [a] = createStore({ inner, n: 0 }, { shallow: true });",
            &[][..],
        ),
        (
            "const [a] = createStore({ inner, n: 0 }, { shallow: 1 });",
            &[],
        ),
        (
            "const [a] = createStore((d) => {}, { inner, n: 0 }, { shallow: true });",
            &[],
        ),
        (
            "const [a] = createStore({ inner, n: 0 }, { shallow: false });",
            &["a.n"],
        ),
        (
            "const [a] = createStore({ inner, n: 0 }, { key: \"id\" });",
            &["a.n"],
        ),
        (
            "const [a] = createStore({ o: { inner }, l: [inner], n: 0 }, { shallow: true });",
            &["a.n"],
        ),
        (
            "const [a] = createStore({ count: 0, n: 0 }, { shallow: true });",
            &["a.n"],
        ),
    ] {
        let source = format!("{header}{create}\n{timer}");
        assert_eq!(reported(&source), expected, "{create}");
    }
}

/// The live controls the declines below are measured against: each shape reported alone.
const LIVE: [&str; 3] = [
    "setTimeout(() => { state.count = 1; });",
    "const tick = () => { state.count = 1; };\nsetTimeout(tick);",
    "setInterval(() => { state.count = 1; }, 10);",
];

#[test]
fn live_controls_report() {
    for live in LIVE {
        assert_eq!(
            reported(&format!("{STORE}{live}\n")),
            ["state.count"],
            "{live}"
        );
    }
}

/// A module that may replace a timer, cancel one, or reach the global object or code in a
/// string declines the rule's timer reasoning whole, for a callback written in place and one
/// passed by name alike (review blocker 1: `document.defaultView.setTimeout = …` landed).
#[test]
fn timer_replacement_declines_the_whole_rule() {
    for decline in [
        // A member named after a timer, written, whatever the receiver.
        "document.defaultView.setTimeout = (fn) => fn();",
        "parent.setTimeout = (fn) => fn();",
        "Function(\"return this\")().setTimeout = (fn) => fn();",
        "e.view.setInterval = (fn) => fn();",
        "x.queueMicrotask = (fn) => fn();",
        "w.requestAnimationFrame ??= (fn) => fn();",
        "delete w.setTimeout;",
        "[w.setTimeout] = [(fn) => fn()];",
        "w[\"setTimeout\"] = (fn) => fn();",
        "w[`setTimeout`] = (fn) => fn();",
        // A key computed the module cannot tell, on any receiver (F4, #328).
        "w[k] = (fn) => fn();",
        "const f = w[k];",
        "const { [k]: f } = w;",
        // A store's too: F4 makes the module opaque (#328: `state[k]` may be `constructor`,
        // `Object`, whose statics the module may then call through any name), and F1 proves
        // nothing in an opaque module.
        "const read = (key) => state[key];",
        // `Object.assign`, `defineProperty`, `defineProperties`, `Reflect.set`, with a timer's
        // key or any other.
        "Object.assign(w, { setTimeout: (fn) => fn() });",
        "Object.assign(w, patch);",
        "Object.defineProperty(w, \"setTimeout\", { value: (fn) => fn() });",
        "Object.defineProperties(w, descriptors);",
        "Reflect.set(w, key, value);",
        "const patch = { setTimeout: (fn) => fn() };",
        // A way to the global object, or to code in a string.
        "const w = document.defaultView;",
        "const w = opener;",
        "const w = top;",
        "const w = self;",
        "const w = frames;",
        "const w = globalThis;",
        "const w = window;",
        "const f = (() => {}).constructor;",
        "const f = Function;",
        "(0, eval)(\"1\");",
        "el.innerHTML = html;",
        "el.setAttribute(\"onclick\", code);",
        "s.textContent = code;",
        "document.write(html);",
        "const el = document.createElement(tag);",
        "const url = \"javascript:void 0\";",
        "import(url);",
        // A canceller, called or not, or named in a string.
        "clearTimeout(1);",
        "for (let i = 0; i < 99; i++) clearInterval(i);",
        "const c = cancelAnimationFrame;",
        "const name = \"clearTimeout\";",
        "w.clearTimeout(1);",
    ] {
        for live in LIVE {
            silent(&format!("{STORE}{decline}\n{live}\n"));
            silent(&format!("{STORE}{live}\n{decline}\n"));
        }
    }
    // JSX: markup or an inline handler as a string.
    for decline in [
        "export const A = () => <div innerHTML={html} />;",
        "export const A = () => <img onerror=\"x()\" />;",
    ] {
        for live in LIVE {
            silent(&format!("{STORE}{live}\n{decline}\n"));
        }
    }
    // A store's spelled computed key, a numeric key, a parameter or local named like a route: no
    // decline (after the registration: a member read is not in `completes`' list).
    for kept in [
        "const k = \"count\";\nconst read = () => state[k];",
        "const first = [1][0];",
        "function walk(parent, top) { return parent && top; }",
        "const node = { parent: null };",
    ] {
        for live in LIVE {
            assert_eq!(
                reported(&format!("{STORE}{live}\n{kept}\n")),
                ["state.count"],
                "{kept}"
            );
        }
    }
}

/// Review blocker 2: only a registration executes proves runs, of the whitelisted shape: a
/// whole expression statement in its holder's own statement list, after the callback's `const`
/// (no temporal dead zone), with nothing before it that may complete abruptly, in a holder that
/// runs, in a module that never names a canceller; `setTimeout` or `setInterval` alone, the
/// callback and at most a number literal.
#[test]
fn registrations_executes_proves() {
    for (code, expected) in [
        // In place.
        ("setTimeout(() => { state.count = 1; });", true),
        ("setTimeout(() => { state.count = 1; }, 0);", true),
        ("setTimeout((() => { state.count = 1; }));", true),
        // Not a whole statement directly in the holder's body.
        ("const id = setTimeout(() => { state.count = 1; });", false),
        ("if (ok) setTimeout(() => { state.count = 1; });", false),
        ("{ setTimeout(() => { state.count = 1; }); }", false),
        ("void setTimeout(() => { state.count = 1; });", false),
        ("setTimeout?.(() => { state.count = 1; });", false),
        // Arguments that may throw or run code, a delay not written as a number.
        ("setTimeout(() => { state.count = 1; }, delay);", false),
        ("setTimeout(() => { state.count = 1; }, Infinity);", false),
        ("setTimeout(() => { state.count = 1; }, 2147483647);", true),
        ("setTimeout(() => { state.count = 1; }, 1e10);", false),
        ("setTimeout(() => { state.count = 1; }, 0, extra);", false),
        ("setTimeout(...[() => { state.count = 1; }]);", false),
        // Dead or unreached.
        ("if (false) setTimeout(() => { state.count = 1; });", false),
        ("throw 1;\nsetTimeout(() => { state.count = 1; });", false),
        ("helper();\nsetTimeout(() => { state.count = 1; });", false),
        (
            "function never() { setTimeout(() => { state.count = 1; }); }",
            false,
        ),
        (
            "for (const x of []) setTimeout(() => { state.count = 1; });",
            false,
        ),
        // The callback throws before the write.
        ("setTimeout(() => { null.x; state.count = 1; });", false),
        ("setTimeout(() => { helper(); state.count = 1; });", false),
        // By name.
        (
            "const tick = () => { state.count = 1; };\nsetTimeout(tick);",
            true,
        ),
        (
            "const tick = () => { state.count = 1; };\nsetInterval(tick, 10);",
            true,
        ),
        (
            "const tick = () => { state.count = 1; };\nconst id = setTimeout(tick);",
            false,
        ),
        (
            "const tick = () => { state.count = 1; };\nif (ok) setTimeout(tick);",
            false,
        ),
        (
            "const tick = () => { state.count = 1; };\nhelper();\nsetTimeout(tick);",
            false,
        ),
        (
            "try { setTimeout(tick); } catch {}\nconst tick = () => { state.count = 1; };",
            false,
        ),
        (
            "function go() { setTimeout(tick); }\nconst tick = () => { state.count = 1; };\ngo();",
            false,
        ),
        (
            "function setup() { const tick = () => { state.count = 1; }; return; setTimeout(tick); }\nsetup();",
            false,
        ),
        (
            "function setup() { const tick = () => { state.count = 1; }; null.x; setTimeout(tick); }\ntry { setup(); } catch {}",
            false,
        ),
        (
            "function never() { const tick = () => { state.count = 1; }; setTimeout(tick); }",
            false,
        ),
        // Shadowed or imported timers are anyone's function.
        (
            "const setTimeout = (f) => f();\nsetTimeout(() => { state.count = 1; });",
            false,
        ),
        (
            "var setTimeout = (f) => f();\nsetTimeout(() => { state.count = 1; });",
            false,
        ),
        (
            "setTimeout(() => { state.count = 1; });\nfunction setTimeout(f) { f(); }",
            false,
        ),
        (
            "function run(setTimeout) { setTimeout(() => { state.count = 1; }); }\nrun((f) => f());",
            false,
        ),
        // Other schedulers.
        ("requestAnimationFrame(() => { state.count = 1; });", false),
        ("requestIdleCallback(() => { state.count = 1; });", false),
        ("queueMicrotask(() => { state.count = 1; });", false),
    ] {
        let found = reported(&format!("{STORE}{code}\n"));
        assert_eq!(found.len(), usize::from(expected), "{code}: {found:?}");
    }
    // A timer imported from another module.
    silent(&format!(
        "import {{ setTimeout }} from \"x\";\n{STORE}setTimeout(() => {{ state.count = 1; }});\n"
    ));
    // In an exported component, the module's code completing; in a local one it renders.
    assert_eq!(
        reported(&format!(
            "{STORE}export const App = () => {{ setTimeout(() => {{ state.count = 1; }}); return <p />; }};\n"
        )),
        ["state.count"]
    );
    assert_eq!(
        reported(&format!(
            "{STORE}const Child = () => {{ const tick = () => {{ state.count = 1; }}; setTimeout(tick); return <p />; }};\nexport const App = () => <Child />;\n"
        )),
        ["state.count"]
    );
    // Given children: the closing tag is part of the element, so the component is an entry
    // (research F1) where its tag runs; never where nothing renders it.
    assert_eq!(
        reported(&format!(
            "{STORE}const Child = (props) => {{ const tick = () => {{ state.count = 1; }}; setTimeout(tick); return <p>{{props.children}}</p>; }};\nexport const App = () => <div><Child>x</Child></div>;\n"
        )),
        ["state.count"]
    );
    silent(&format!(
        "{STORE}const Child = (props) => {{ const tick = () => {{ state.count = 1; }}; setTimeout(tick); return <p>{{props.children}}</p>; }};\nexport const App = () => <div>{{[].map(() => <Child>x</Child>)}}</div>;\n"
    ));
    // A local component nothing renders; an exported one in a module that may throw first.
    silent(&format!(
        "{STORE}const Never = () => {{ setTimeout(() => {{ state.count = 1; }}); return <p />; }};\n"
    ));
    silent(&format!(
        "{STORE}helper();\nexport const App = () => {{ setTimeout(() => {{ state.count = 1; }}); return <p />; }};\n"
    ));
    // A timer in a timer: the inner one's registration runs when the outer callback does.
    assert_eq!(
        reported(&format!(
            "{STORE}setTimeout(() => {{ setTimeout(() => {{ state.count = 1; }}); }});\n"
        )),
        ["state.count"]
    );
}

/// The registration and write every #274 row shares: reported alone (`live_controls_report`).
const TIMER: &str = "setTimeout(() => { state.count = 1; }, 20);";

/// Each `(silent, twin)`: the module with `silent` added is silent, with `twin` reported.
#[track_caller]
fn pairs(rows: &[(&str, &str)]) {
    let rows: Vec<(String, String)> = rows
        .iter()
        .map(|(silenced, twin)| (format!("{TIMER}\n{silenced}"), format!("{TIMER}\n{twin}")))
        .collect();
    let rows: Vec<(&str, &str)> = rows.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    whole_pairs(&rows);
}

/// #274, fact F4: code from a string may cancel the timer (`Intrinsics::intact(Timer)`): a timer
/// or interval given a string, a `javascript:` URL, an inline handler, in markup too. The
/// runtime's agreement: `solid_equiv`'s `store_writes_timers.rs` (`274 …`, never ran).
#[test]
fn string_code_cancelling_the_timer_274() {
    pairs(&[
        (
            "setTimeout(\"for (let i = 0; i < 1000; i++) clear\" + \"Timeout(i)\");",
            "setTimeout(() => \"for (let i = 0; i < 1000; i++) clear\" + \"Timeout(i)\");",
        ),
        (
            "setInterval(\"for (let i = 0; i < 1000; i++) clear\" + \"Timeout(i)\", 5);",
            "setInterval(() => {}, 5);",
        ),
        (
            "export const A = () => <a href={\"javasc\" + \"ript:for(let i=0;i<99;i++)clear\" + \"Timeout(i)\"}>x</a>;",
            "export const A = () => <a href={\"#\" + \"x\"}>x</a>;",
        ),
        (
            "export const A = () => <img src=\"x\" onerror={\"for(let i=0;i<99;i++)clear\" + \"Timeout(i)\"} />;",
            "export const A = () => <img src=\"x\" onError={() => {}} />;",
        ),
        (
            "export const A = () => <img src=\"x\" onerror=\"for(let i=0;i<99;i++)clear&#84;imeout(i)\" />;",
            "export const A = () => <img src=\"x\" title=\"for(let i=0;i<99;i++)c&#108;ear(i)\" />;",
        ),
        (
            "const b = document.createElement(\"button\");\nb.setAttribute(\"onclick\", [\"clear\", \"Timeout(1)\"].join(\"\"));",
            "const b = document.createElement(\"button\");\nb.setAttribute(\"title\", [\"clear\", \"Timeout(1)\"].join(\"\"));",
        ),
    ]);
}

/// The rule's own scan kept where F4 left the value to the premise (a computed read) but the
/// route reaches a canceller, the global object or code: silent here. Since #328 (F4: a key the
/// module cannot tell is opaque) F4 declines each input too, so the private scan is redundant
/// for them (kept, behaviour-neutral, in merge train 3). The runtime's agreement: `274 kept …`
/// (never ran).
#[test]
fn routes_f4_leaves_to_the_premise_stay_declined() {
    let rows: [(&str, &str); 5] = [
        (
            "const w = document[\"default\" + \"View\"];\nfor (let i = 0; i < 1000; i++) w[\"clear\" + \"Timeout\"](i);",
            "const b = document[\"body\"];\nfor (let i = 0; i < 1000; i++) b.id = \"x\" + i;",
        ),
        (
            "const w = Reflect.get(document, \"default\" + \"View\");\nconst c = Reflect.get(w, \"clear\" + \"Timeout\");\nfor (let i = 0; i < 1000; i++) Reflect.apply(c, w, [i]);",
            "const b = document.body;\nfor (let i = 0; i < 1000; i++) b.id = \"x\" + i;",
        ),
        (
            "const { [[\"default\", \"View\"].join(\"\")]: w } = document;\nconst { [[\"clear\", \"Timeout\"].join(\"\")]: c } = w;\nfor (let i = 0; i < 1000; i++) c.call(w, i);",
            "const { body } = document;\nfor (let i = 0; i < 1000; i++) body.id = \"x\" + i;",
        ),
        (
            "Object.values(document)[0].assign(\"javasc\" + \"ript:for(let i=0;i<1000;i++)clear\" + \"Timeout(i)\");",
            "const keys = Object.keys(document);",
        ),
        (
            "const f = (() => {})[\"constr\" + \"uctor\"];\nf(\"for(let i=0;i<1000;i++)clear\" + \"Timeout(i)\")();",
            "const f = (() => {})[\"name\"];",
        ),
    ];
    for (kept, _) in rows {
        let source = format!("{STORE}{TIMER}\n{kept}\n");
        let allocator = Allocator::default();
        let document = solid_kernel::Document::new(&source, "probe.jsx");
        let module = solid_syntax::parse(&allocator, &document).unwrap();
        let scoping = solid_semantic::build_scoping(&module);
        let intrinsics = solid_semantic::intrinsics::Intrinsics::find(&module.program, &scoping);
        assert!(
            !intrinsics.intact(solid_semantic::intrinsics::Builtin::Timer),
            "F4 no longer declines it (#328): {kept}"
        );
    }
    pairs(&rows);
}

/// #390: code proven never to run starves nothing only where it never runs in every build
/// (`CheckCx::dead_in_every_build`): a certain throw resting on a premise about the build leaves
/// the endless loop after it live, so the timer may never run: silent. A read of `null` or
/// `undefined` (Rolldown's `treeshake.propertyReadSideEffects: false` deletes it, class and
/// all: review 2026-12-08), directly, in a class's static or as the only end of a function
/// called, unless the host attests the build keeps it (`RenderConfig::property_reads_kept` known
/// `true`: reported there); a member read in a temporal dead zone, under either host; any step in
/// a `console` call's arguments, under either host (a build dropping `console` deletes the call).
/// Twins: a `throw` statement, a throwing function's call (after a `console` call), reported
/// under both.
#[test]
fn starvation_needs_a_throw_every_build_keeps_390() {
    let kept = Run {
        render: RenderConfig {
            property_reads_kept: Known::Known(true),
            ..client()
        },
        ..Run::default()
    };
    // (the code beside the timer, reported where the host does not attest kept reads, where it
    // does)
    let rows = [
        (
            "setTimeout(() => { null.y; while (true) {} }, 0);",
            false,
            true,
        ),
        (
            "setTimeout(() => { undefined[0]; while (true) {} }, 0);",
            false,
            true,
        ),
        (
            "setTimeout(() => { class A { static x = null.y; } while (true) {} }, 0);",
            false,
            true,
        ),
        (
            "function boom() { null.y; }\nsetTimeout(() => { boom(); while (true) {} }, 0);",
            false,
            true,
        ),
        (
            "setTimeout(() => { u.y; while (true) {} let u = {}; }, 0);",
            false,
            false,
        ),
        (
            "setTimeout(() => { u.y; while (true) {} const u = null; }, 0);",
            false,
            false,
        ),
        // A step in a `console` call's arguments: terser's `drop_console`, esbuild's and Oxc's
        // `drop: ["console"]` delete the call, arguments and all (review of #390).
        (
            "function boom() { throw 0; }\nsetTimeout(() => { console.log(boom()); while (true) {} }, 0);",
            false,
            false,
        ),
        (
            "function boom() { throw 0; }\nsetTimeout(() => { console[\"warn\"](1, (() => boom())()); while (true) {} }, 0);",
            false,
            false,
        ),
        (
            "setTimeout(() => { console.log(null.y); while (true) {} }, 0);",
            false,
            false,
        ),
        (
            "function boom() { throw 0; }\nsetTimeout(() => { console.log((() => { throw 0; })()); while (true) {} }, 0);",
            false,
            false,
        ),
        // Twins.
        (
            "function boom() { throw 0; }\nsetTimeout(() => { console.log(1); boom(); while (true) {} }, 0);",
            true,
            true,
        ),
        (
            "setTimeout(() => { throw 0; while (true) {} }, 0);",
            true,
            true,
        ),
        (
            "function boom() { throw 0; }\nsetTimeout(() => { boom(); while (true) {} }, 0);",
            true,
            true,
        ),
    ];
    let mut failures = Vec::new();
    for (code, unknown, attested) in rows {
        let source = format!("{STORE}{TIMER}\n{code}\n");
        for (run, want) in [(&Run::default(), unknown), (&kept, attested)] {
            let reports = run.go(&source);
            let expected: &[&str] = if want { &["state.count"] } else { &[] };
            if reports != expected {
                failures.push(format!(
                    "{source}under kept {:?}: reported {reports:?}, expected {expected:?}",
                    run.render.property_reads_kept
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n---\n"));
}

/// #274: the event loop never gets to the timer while the module's code does not end. An
/// endless loop, recursion (a microtask chain, a thenable resolving itself), production's
/// flush re-run by a write its own effect or JSX makes, a listener re-dispatching, a mutation
/// observer feeding itself: silent, each next to the finite twin still reported. The runtime's
/// agreement: `store_writes_timers.rs`' `starved_timers_never_run` (production never ends).
#[test]
fn starving_code_is_silent_274() {
    let signal = "import { createSignal, createEffect, createMemo } from \"solid-js\";\nconst [n, setN] = createSignal(0);\n";
    pairs(&[
        ("while (true) {}", "for (let i = 0; i < 1000; i++) {}"),
        // A certain throw before the loop makes it dead, but not one a build deletes: a call
        // marked `/*#__PURE__*/` (or of a function marked `/*#__NO_SIDE_EFFECTS__*/`) whose
        // value is unused, class and all (terser, Rolldown; review 2026-12-08). (A read of
        // `null` is one some build deletes too: `starvation_needs_a_throw_every_build_keeps_390`.)
        (
            "const boom = () => { throw 0; };\nsetTimeout(() => { class A { static x = /*#__PURE__*/ boom(); } while (true) {} }, 0);",
            "const boom = () => { throw 0; };\nsetTimeout(() => { class A { static x = boom(); } while (true) {} }, 0);",
        ),
        (
            "/*#__NO_SIDE_EFFECTS__*/ function boom() { throw 0; }\nsetTimeout(() => { boom(); while (true) {} }, 0);",
            "function boom() { throw 0; }\nsetTimeout(() => { boom(); while (true) {} }, 0);",
        ),
        ("for (;;) {}", "for (let i = 0; i <= 1000; i += 1) {}"),
        (
            "do {} while (1);",
            "for (var i = 0; i < 4294967296; ++i) {}",
        ),
        ("while (Date.now() > 0) {}", "for (const k in { a: 1 }) {}"),
        (
            "function spin() { while (true) {} }\nspin();",
            "for (const x of [1, 2]) {}",
        ),
        // Counted loops the rule does not prove end.
        (
            "for (let i = 0; i < 10; i++) { i--; }",
            "for (let i = 0; i < 10; i++) { i + 1; }",
        ),
        (
            "for (let i = 0; i < 1e300; i++) {}",
            "for (let i = 0; i < 1e9; i++) {}",
        ),
        (
            "for (let i = 0; i < n; i++) {}",
            "for (let i = 0; i < 9; i++) {}",
        ),
        (
            "for (let i = 0; i < 9; i += 0.5) {}",
            "for (let i = 0.5; i < 9; i += 1) {}",
        ),
        ("for (const x of list) {}", "for (const x of [list]) {}"),
        (
            "for (const x of [...list]) {}",
            "for (const x of [1, list]) {}",
        ),
        // Recursion, through bindings, members and microtasks.
        (
            "const f = () => queueMicrotask(f);\nf();",
            "const f = () => queueMicrotask(() => {});\nf();",
        ),
        (
            "const f = () => Promise.resolve().then(() => f());\nf();",
            "const f = () => Promise.resolve().then(() => {});\nf();",
        ),
        (
            "function fib(k) { return k < 2 ? k : fib(k - 1) + fib(k - 2); }\nfib(9);",
            "function fib(k) { return k < 2 ? k : fib(k - 1) + fib(k - 2); }",
        ),
        (
            "const a = () => b();\nconst b = () => a();\na();",
            "const a = () => b();\nconst b = () => 1;\na();",
        ),
        // Never called (neither has a site but the other's): it never runs.
        (
            "const a = () => b();\nconst b = () => a();\nexport { a };",
            "const a = () => b();\nconst b = () => a();",
        ),
        (
            "const o = { f() { this.f(); } };",
            "const o = { f() { this.g(); } };",
        ),
        (
            "class C { m() { this.m(); } }",
            "class C { m() { this.k(); } }",
        ),
        (
            "const f = function g() { queueMicrotask(g); };",
            "const f = function g() { queueMicrotask(() => {}); };",
        ),
        // Implicit calls: a thenable, an iterator, an accessor or a coercion that calls.
        (
            "const t = { then(resolve) { resolve(this); } };",
            "const t = { them(resolve) { resolve(this); } };",
        ),
        (
            "const it = { next() { return { done: false }; } };",
            "const it = { step() { return { done: false }; } };",
        ),
        (
            "const o = { get x() { return go(); } };",
            "const o = { get x() { return 1; } };",
        ),
        (
            "const o = { toString() { return go(); } };",
            "const o = { toString() { return \"a\"; } };",
        ),
        // Dispatch from a listener, a mutation observer.
        (
            "const el = document.createElement(\"i\");\nel.addEventListener(\"x\", () => queueMicrotask(() => el.dispatchEvent(new Event(\"x\"))));",
            "const el = document.createElement(\"i\");\nel.addEventListener(\"x\", () => queueMicrotask(() => {}));\nel.dispatchEvent(new Event(\"x\"));",
        ),
        (
            "const el = document.createElement(\"i\");\nnew MutationObserver(() => { el.append(\"x\"); }).observe(el, { childList: true });",
            "const el = document.createElement(\"i\");\nel.append(\"x\");",
        ),
        ("const p = new Proxy({}, {});", "const p = new Map();"),
        (
            "function f() { return arguments.callee; }\nf();",
            "function f() { return arguments.length; }\nf();",
        ),
    ]);
    // Production's flush spins while a write keeps re-running what reads it.
    pairs(&[
        (
            &format!("{signal}createEffect(() => n(), (v) => {{ setN(v + 1); }});"),
            &format!(
                "{signal}const seen = [];\ncreateEffect(() => n(), (v) => {{ seen.push(v); }});\nsetN(1);"
            ),
        ),
        (
            &format!(
                "{signal}export const A = () => <p>{{(queueMicrotask(() => setN(n() + 1)), n())}}</p>;"
            ),
            &format!(
                "{signal}export const A = () => <button onClick={{() => setN(n() + 1)}}>{{n()}}</button>;"
            ),
        ),
        (
            &format!("{signal}export const A = () => <p>{{setN(n() + 1)}}</p>;"),
            &format!("{signal}export const A = () => <p>{{n() + 1}}</p>;"),
        ),
        (
            &format!(
                "{signal}const bump = () => setN(n() + 1);\ncreateEffect(() => n(), () => bump());"
            ),
            &format!("{signal}const bump = () => setN(n() + 1);\nbump();"),
        ),
        (
            &format!(
                "{signal}let el;\nexport const A = () => <button ref={{el}} onClick={{() => setN(n() + 1)}}>x</button>;\ncreateEffect(() => n(), () => el.click());"
            ),
            &format!(
                "{signal}let el;\nexport const A = () => <button ref={{el}} onClick={{() => setN(n() + 1)}}>x</button>;\ncreateEffect(() => n(), () => {{}});"
            ),
        ),
        (
            &format!("{signal}const m = createMemo(() => m() + 1);"),
            &format!("{signal}const m = createMemo(() => n() + 1);"),
        ),
        // A setter held as a value: anything may call it, a computation included.
        (
            &format!("{signal}const api = {{ set: setN }};"),
            &format!("{signal}export {{ setN }};"),
        ),
        (
            &format!("{signal}export const A = () => <Child onClick={{setN}}>{{n()}}</Child>;"),
            &format!("{signal}setN(1);"),
        ),
        // A setter the facts do not bind.
        (
            "import { createSignal } from \"solid-js\";\nlet [n, setN] = createSignal(() => 0);",
            "import { createSignal } from \"solid-js\";\nconst [n] = createSignal(0);",
        ),
        (
            "import { createSignal, refresh } from \"solid-js\";\nconst [n] = createSignal(0);\nexport const A = () => <p>{refresh(n)}</p>;",
            "import { createSignal, refresh } from \"solid-js\";\nconst [n] = createSignal(0);\nrefresh(n);",
        ),
    ]);
}

/// #274 review B1/B2: an endless microtask chain through a function the graph does not follow
/// by its binding (an array element, a destructured element, a later assignment, a member
/// assignment, a container's `push`/`set`, an argument): fact Starvation's escaped node. Each
/// next to its finite twin (the callback queues a function that ends). The runtime's agreement:
/// `store_writes_timers.rs`' `starved_timers_never_run` (`274 escaped …`).
#[test]
fn escaped_microtask_chains_are_silent_274() {
    pairs(&[
        (
            "const fs = [() => queueMicrotask(fs[0])];\nfs[0]();",
            "const fs = [() => queueMicrotask(() => {})];\nfs[0]();",
        ),
        (
            "const [loop] = [() => queueMicrotask(loop)];\nloop();",
            "const [loop] = [() => queueMicrotask(() => {})];\nloop();",
        ),
        (
            "let f;\nf = () => queueMicrotask(f);\nf();",
            "let f;\nf = () => queueMicrotask(() => {});\nf();",
        ),
        (
            "const box = {};\nbox.f = () => queueMicrotask(box.f);\nbox.f();",
            "const box = {};\nbox.f = () => queueMicrotask(() => {});\nbox.f();",
        ),
        (
            "let f = () => {};\nf = () => queueMicrotask(f);\nf();",
            "let f = () => {};\nf = () => queueMicrotask(() => {});\nf();",
        ),
        (
            "function f() {}\nf = () => queueMicrotask(f);\nf();",
            "function f() {}\nf = () => queueMicrotask(() => {});\nf();",
        ),
        (
            "const q = [];\nq.push(() => queueMicrotask(q[0]));\nq[0]();",
            "const q = [];\nq.push(() => queueMicrotask(() => {}));\nq[0]();",
        ),
        (
            "const m = new Map();\nm.set(\"k\", () => queueMicrotask(m.get(\"k\")));\nm.get(\"k\")();",
            "const m = new Map();\nm.set(\"k\", () => queueMicrotask(() => {}));\nm.get(\"k\")();",
        ),
        (
            "const k = [];\nconst p = Promise.resolve();\nk[0] = () => p.then(k[0]);\nk[0]();",
            "const k = [];\nconst p = Promise.resolve();\nk[0] = () => p.then(() => {});\nk[0]();",
        ),
        (
            "const g = {};\ng.f = async () => { await 0; return g[\"f\"](); };\ng.f();",
            "const g = {};\ng.f = async () => { await 0; return 1; };\ng.f();",
        ),
        (
            "const o = {};\n[o.f] = [() => queueMicrotask(() => o.f())];\no.f();",
            "const o = {};\n[o.f] = [() => queueMicrotask(() => {})];\no.f();",
        ),
        (
            "const call = (g) => queueMicrotask(() => g.call(null, g));\ncall(call);",
            "const call = (g) => queueMicrotask(() => g.length);\ncall(call);",
        ),
        // B2: self-application through a parameter, all in the module.
        (
            "const f = (g) => queueMicrotask(() => g(g));\nf(f);",
            "const f = (g) => queueMicrotask(() => g);\nf(f);",
        ),
    ]);
    // Synchronous recursion through a stored function overflows the stack and throws: the
    // task ends and the timer runs, so it is not a cycle that starves.
    assert_eq!(
        reported(&format!(
            "{STORE}{TIMER}\nconst fs = [() => {{ fs[0](); }}];\ntry {{ fs[0](); }} catch {{}}\n"
        )),
        ["state.count"]
    );
}

/// #274 review B3: a loop with no loop syntax, a `Set`'s or `Map`'s `forEach` visiting what
/// its callback adds back (`starved_timers_never_run`'s `274 set forEach`).
#[test]
fn live_iteration_that_may_add_is_silent_274() {
    pairs(&[
        (
            "const s = new Set([0]);\ns.forEach((v) => { s.delete(v); s.add(v); });",
            "const s = new Set([0]);\ns.forEach((v) => { s.delete(v); });",
        ),
        (
            "const m = new Map([[0, 0]]);\nm.forEach((v, k) => { m.delete(k); m.set(k, v); });",
            "const m = new Map([[0, 0]]);\nm.forEach((v, k) => { m.delete(k); });",
        ),
        (
            "const s = new Set([0]);\nArray.from(s, (v) => s.add(v + 1));",
            "const s = new Set([0]);\nArray.from(s);\ns.add(1);",
        ),
        (
            "const s = new Set([0]);\nconst k = \"for\" + \"Each\";\ns[k]((v) => { s.delete(v); s.add(v); });",
            "const s = new Set([0]);\nconst k = \"has\";\ns.add(1);",
        ),
    ]);
}

/// Known gap (#328, review B4, F4's to fix on `facts/f4-computed-keys`): code from a string
/// reached through an `Attr` (`toggleAttribute` then `getAttributeNode(…).value`) cancels the
/// timer (runtime: never ran), and the rule still reports it.
#[test]
#[ignore = "known gap #328: F4 does not yet treat `toggleAttribute`/`Attr.value` as string code"]
fn attr_string_code_cancelling_the_timer_328() {
    silent(&format!(
        "{STORE}{TIMER}\nconst b = document.createElement(\"button\");\ndocument.body.append(b);\nb.toggleAttribute(\"onclick\");\nb.getAttributeNode(\"onclick\").value = [\"for(let i=0;i<1e4;i++)clear\", \"Timeout(i)\"].join(\"\");\nb.click();\n"
    ));
}

/// Each `(silent, twin)`, whole modules after the store: the module with `silent` is silent,
/// with `twin` reported.
#[track_caller]
fn whole_pairs(rows: &[(&str, &str)]) {
    let mut failures = Vec::new();
    for (silenced, twin) in rows {
        let reports = reported(&format!("{STORE}{silenced}\n"));
        if !reports.is_empty() {
            failures.push(format!(
                "reported {reports:?}, silent expected:\n{silenced}"
            ));
        }
        let reports = reported(&format!("{STORE}{twin}\n"));
        if reports != ["state.count"] {
            failures.push(format!("twin of {silenced}:\n{twin}\nreported {reports:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n---\n"));
}

/// A loop that may not end, where the module provably ends otherwise.
const SPIN: &str = "while (Date.now() > 0) {}";

/// #329: only the code that may run between the registration and the timer's task counts
/// (fact Starvation's window): each silent row's code runs there and may never end, its twin's
/// runs only outside it and the write is reported. The runtime's agreement:
/// `store_writes_timers.rs`' `329 …` rows (the twins ignored, the silent ones starved).
#[test]
fn only_the_window_starves_329() {
    // Code proven never to run (the dead-code fact): a loop, recursion, a host loop, a
    // thenable, an iterator, in a function nothing calls.
    pairs(&[
        (
            &format!("function spin() {{ {SPIN} }}\nspin();"),
            &format!("function spin() {{ {SPIN} }}"),
        ),
        (
            "function never() { return new Proxy({}, {}); }\nnever();",
            "function never() { return new Proxy({}, {}); }",
        ),
        (
            "function never() { new MutationObserver(() => {}).observe(document.body, { childList: true }); }\nnever();",
            "function never() { new MutationObserver(() => {}).observe(document.body, { childList: true }); }",
        ),
        (
            "function never() { return { then(resolve) { resolve(this); } }; }\nnever();",
            "function never() { return { then(resolve) { resolve(this); } }; }",
        ),
        (
            "function never() { return { next() { return { done: false }; } }; }\nnever();",
            "function never() { return { next() { return { done: false }; } }; }",
        ),
    ]);
    // A native element's listener for a user's input only: it runs at the user's input (the
    // premise) or where the module dispatches. Another event, a component's prop, a dispatch
    // (a member read: `click`, Solid's delegated `$$click`) keep it in the window.
    pairs(&[
        (
            &format!("export const A = () => <img onLoad={{() => {{ {SPIN} }}}} />;"),
            &format!("export const A = () => <button onClick={{() => {{ {SPIN} }}}}>x</button>;"),
        ),
        (
            &format!("export const A = () => <Child onClick={{() => {{ {SPIN} }}}} />;"),
            &format!("export const A = () => <button onKeyDown={{() => {{ {SPIN} }}}}>x</button>;"),
        ),
        (
            &format!(
                "let el;\nexport const A = () => <button ref={{el}} onClick={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el.click());"
            ),
            &format!(
                "let el;\nexport const A = () => <button ref={{el}} onClick={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el.id);"
            ),
        ),
        (
            &format!(
                "let el;\nexport const A = () => <button ref={{el}} onClick={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el.$$click());"
            ),
            &format!(
                "let el;\nexport const A = () => <button ref={{el}} on:click={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el.id);"
            ),
        ),
        (
            &format!(
                "let el;\nexport const A = () => <button ref={{el}} onClick={{() => {{ {SPIN} }}}}>x</button>;\nqueueMicrotask(() => el[\"cl\" + \"ick\"]());"
            ),
            "export const A = () => <button onClick={() => Promise.resolve({ then(resolve) { resolve(this); } })}>x</button>;",
        ),
        // Recursion reached only from a listener (a helper whose every run is a site there),
        // a microtask chain too (its callback exists only once the helper ran).
        (
            "const walk = () => { queueMicrotask(() => walk()); };\nlet el;\nexport const A = () => <button ref={el} onClick={() => walk()}>x</button>;\nqueueMicrotask(() => el.click());",
            "const walk = () => { queueMicrotask(() => walk()); };\nexport const A = () => <button onClick={() => walk()}>x</button>;",
        ),
        (
            "const walk = (k) => { if (k > 0) walk(k - 1); };\nwalk(3);",
            "const walk = (k) => { if (k > 0) walk(k - 1); };\nexport const A = () => <button onClick={() => walk(3)}>x</button>;",
        ),
        (
            "new MutationObserver(() => {}).observe(document.body, { childList: true });",
            "export const A = () => <button onClick={() => new MutationObserver(() => {}).observe(document.body, { childList: true })}>x</button>;",
        ),
        // A setter given as a native element's listener: no computation calls it, unless
        // code Solid re-runs dispatches.
        (
            "import { createSignal, createEffect } from \"solid-js\";\nconst [n, setN] = createSignal(0);\nlet el;\nexport const A = () => <button ref={el} onClick={setN}>{n()}</button>;\ncreateEffect(() => n(), () => el.click());",
            "import { createSignal } from \"solid-js\";\nconst [n, setN] = createSignal(0);\nexport const A = () => <button onClick={setN}>{n()}</button>;",
        ),
        // A tuple's setter bound by name (`let`): its reads are the setter's.
        (
            "import { createSignal } from \"solid-js\";\nlet [n, setN] = createSignal(0);\nconst api = { set: setN };",
            "import { createSignal } from \"solid-js\";\nlet [n, setN] = createSignal(0);\nsetN(1);",
        ),
    ]);
    // The timers: another timer's callback may run first; the reported timer's own code, and
    // a timer it registers, run after its write.
    whole_pairs(&[
        (
            &format!("setTimeout(() => {{ {SPIN} }}, 0);\n{TIMER}"),
            &format!("setTimeout(() => {{ state.count = 1; {SPIN} }}, 20);"),
        ),
        (
            &format!(
                "setTimeout(() => {{ setTimeout(() => {{ state.count = 1; }}, 20); {SPIN} }}, 0);"
            ),
            &format!(
                "setTimeout(() => {{ state.count = 1; setTimeout(() => {{ {SPIN} }}); }}, 20);"
            ),
        ),
        (
            &format!("{TIMER}\nsetTimeout(() => queueMicrotask(() => {{ {SPIN} }}), 0);"),
            &format!(
                "setTimeout(() => {{ state.count = 1; queueMicrotask(() => {{ {SPIN} }}); }}, 20);"
            ),
        ),
        // A component registering it: its code after the registration, and the user's
        // listeners it renders.
        (
            &format!(
                "export const A = () => {{ {TIMER} for (const x of document.body.children) x.id; return <p />; }};"
            ),
            &format!(
                "export const A = () => {{ {TIMER} return <button onClick={{() => {{ for (const x of document.body.children) x.id; }}}}>x</button>; }};"
            ),
        ),
    ]);
}

/// F1-Q × #329: F1-Q's registrations (nested in an entered callback, a microtask's, a timer's)
/// are vouched on each one's own window (`CheckCx::vouch_event_loop`, `Starvation::starving`),
/// never the module-wide answer: each twin's starving code runs outside the reported timer's
/// window, and each would be silent if the vouch fell back to `Starvation::may_starve`. The
/// runtime's agreement: `store_writes_timers.rs`' `Q329 …` rows.
#[test]
fn each_registration_on_its_own_window_f1q_329() {
    whole_pairs(&[
        // A timer nested in a microtask's callback: the microtask's code after it is in its
        // window; a loop in a function never run is in none.
        (
            &format!(
                "queueMicrotask(() => {{ setTimeout(() => {{ state.count = 1; }}, 20); {SPIN} }});"
            ),
            &format!(
                "queueMicrotask(() => {{ setTimeout(() => {{ state.count = 1; }}, 20); }});\nfunction spin() {{ {SPIN} }}"
            ),
        ),
        // A timer nested in a timer's callback: the outer's code after it is in its window
        // (the outer's own label is not the inner's).
        (
            &format!(
                "setTimeout(() => {{ setTimeout(() => {{ state.count = 1; }}, 20); {SPIN} }}, 0);"
            ),
            &format!(
                "setTimeout(() => {{ setTimeout(() => {{ state.count = 1; }}, 20); }}, 0);\nexport const A = () => <button onClick={{() => {{ {SPIN} }}}}>x</button>;"
            ),
        ),
        // Per callback: a loop in one timer's own code silences the other timer, never its
        // own write before it.
        (
            &format!(
                "setTimeout(() => {{ document.title = \"x\"; {SPIN} }}, 5);\nsetTimeout(() => {{ state.count = 1; }}, 20);"
            ),
            &format!(
                "setTimeout(() => {{ state.count = 1; {SPIN} }}, 5);\nsetTimeout(() => {{ state.flag = false; }}, 20);\nfunction spin() {{ {SPIN} }}"
            ),
        ),
    ]);
}

/// Fact M6, piece P4: a component an insert container of the client build's template renders
/// runs there (the client half of `!isServer ? <C /> : null`), once what the template runs
/// before the insert completes, so a timer it registers runs its callback. Runtime twins:
/// `solid_equiv`'s `inserts`.
#[test]
fn timers_registered_in_an_insert_container() {
    let run = Run {
        dialect: SourceType::tsx(),
        render: RenderConfig {
            build: Ok(Build::Client),
            ..support::dom_render()
        },
        ..Run::default()
    };
    let module = |jsx: &str| {
        format!(
            "// @ts-nocheck\nimport {{ createStore }} from \"solid-js\";\nimport {{ isServer }} from \"@solidjs/web\";\nconst [state] = createStore({{ count: 0 }});\nfunction C() {{ setTimeout(() => {{ state.count = 2; }}); return null; }}\nexport function App() {{ return {jsx}; }}\n"
        )
    };
    assert_eq!(
        run.go(&module(
            "<div title={null.x}>{!isServer ? <C /> : null}</div>"
        )),
        ["state.count"]
    );
    for jsx in [
        "<div>{null.x}{!isServer ? <C /> : null}</div>",
        "<div>{isServer ? <C /> : null}</div>",
    ] {
        assert_eq!(run.go(&module(jsx)), Vec::<String>::new(), "{jsx}");
    }
}

/// The module body (owner ruling O7: an ES module body never runs inside a setter): a write in
/// its own code after the store's creation, where executes proves it runs. eslint-plugin-solid
/// 0.20.1's invalid cases (`.imports` #0, #0, #1, #4; twins C2-013, C2-014, C2-015).
#[test]
fn module_body_writes() {
    for (source, expected) in [
        // .imports invalid #0: an aliased import is the import binding itself.
        (
            "import { createStore as makeStore } from \"solid-js\";\nconst [store, setStore] = makeStore({ count: 0 });\nstore.count = 5;\n",
            &["store.count"][..],
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [store, setStore] = createStore({ count: 0 });\nstore.count = 5;\n",
            &["store.count"],
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [store, setStore] = createStore({ count: 0 });\nstore.count++;\n",
            &["store.count"],
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [store, setStore] = createStore({ nested: { deep: { value: 0 } } });\nstore.nested.deep.value = 1;\n",
            &["store.nested.deep.value"],
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [store] = createStore({ nested: { deep: { value: 0 } } });\nstore[\"nested\"].deep.value = 1;\nstore.nested.other = 2;\n",
            // Only the first: a store write is not in `completes`' list, so what follows it
            // may not be reached.
            &["store[\"nested\"].deep.value"],
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [store] = createStore({ nested: { deep: { value: 0 } } });\nstore.nested.other = 2;\n",
            &["store.nested.other"],
        ),
        (
            "import * as S from \"solid-js\";\nconst [store] = S.createStore({ count: 0 });\ndelete store.count;\n",
            &["store.count"],
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [store, setStore] = createStore([1]);\nstore[0] = 2;\n",
            &["store[0]"],
        ),
    ] {
        assert_eq!(reported(source), expected, "{source}");
    }
}

/// Near misses of the module-body writes: a setter's callback, a handler, a function the
/// module calls, a write before the store exists (its read throws), a raw or unknown root.
#[test]
fn module_body_near_misses_are_silent() {
    for source in [
        // The setter form, at module level.
        "import { createStore } from \"solid-js\";\nconst [store, setStore] = createStore({ count: 0 });\nsetStore((s) => { s.count = 5; });\nsetStore(() => { store.count = 5; });\n",
        // An event handler (a native event may be dispatched inside a setter's callback).
        "import { createStore } from \"solid-js\";\nconst [store] = createStore({ count: 0 });\ndocument.body.addEventListener(\"click\", () => { store.count = 5; });\n",
        // A function the module body calls: a helper may run anywhere.
        "import { createStore } from \"solid-js\";\nconst [store] = createStore({ count: 0 });\nfunction bump() { store.count = 5; }\nbump();\n",
        // Before the store's creation: the read throws in its temporal dead zone.
        "import { createStore } from \"solid-js\";\ntry { store.count = 5; } catch {}\nconst [store] = createStore({ count: 0 });\n",
        // A root Solid may serve raw.
        "import { createStore, markRaw } from \"solid-js\";\nconst [store] = createStore(markRaw({ count: 0 }));\nstore.count = 5;\n",
        "import { createStore } from \"solid-js\";\nconst seed = { count: 0 };\nconst [store] = createStore(seed);\nstore.count = 5;\n",
        // A logical assignment may write nothing.
        "import { createStore } from \"solid-js\";\nconst [store] = createStore({ flag: true });\nstore.flag ||= false;\n",
        // Not run: a dead branch, a module that throws first.
        "import { createStore } from \"solid-js\";\nconst [store] = createStore({ count: 0 });\nif (false) store.count = 5;\n",
        "import { createStore } from \"solid-js\";\nconst [store] = createStore({ count: 0 });\nthrow new Error(\"x\");\nstore.count = 5;\n",
        // solid-js/store is not Solid 2.0.4's (removed-api reports the import).
        "import { createStore } from \"solid-js/store\";\nconst [store] = createStore({ items: [] });\nstore.items = [1];\n",
    ] {
        silent(source);
    }
    // The rule's own logic declines these, before the executes filter.
    for source in [
        "import { createStore } from \"solid-js\";\nconst [store, setStore] = createStore({ count: 0 });\nsetStore((s) => { s.count = 5; });\nsetStore(() => { store.count = 5; });\n",
        "import { createStore } from \"solid-js\";\nconst [store] = createStore({ count: 0 });\ndocument.body.addEventListener(\"click\", () => { store.count = 5; });\n",
        "import { createStore } from \"solid-js\";\nconst [store] = createStore({ count: 0 });\nfunction bump() { store.count = 5; }\nbump();\n",
        "import { createStore } from \"solid-js\";\ntry { store.count = 5; } catch {}\nconst [store] = createStore({ count: 0 });\n",
        "import { createStore } from \"solid-js\";\nconst [store] = createStore(markRaw({ count: 0 }));\nstore.count = 5;\n",
        "import { createStore } from \"solid-js\";\nconst [store] = createStore({ flag: true });\nstore.flag ||= false;\n",
    ] {
        let own = solid_check::unfiltered(|| reported(source));
        assert_eq!(own, Vec::<String>::new(), "{source}");
    }
}

/// A deeper path from the module body is a proxy at every level only where nothing can have
/// made a level raw or replaced it: a `createStore` over an object literal with no options, a
/// plain object literal at each key of the path, the setter never read, the store read nowhere
/// but as these writes' root, its declaration not exported.
#[test]
fn module_body_deep_paths_need_a_literal_seed_nothing_reaches() {
    let deep = "store.nested.deep.value = 1;\n";
    for create in [
        // The setter may replace a level (`reconcile`, a raw value).
        "const [store, setStore] = createStore({ nested: { deep: { value: 0 } } });\nsetStore((s) => { s.nested = markRaw({ deep: {} }); });",
        "const [store, setStore] = createStore({ nested: { deep: { value: 0 } } });\nexport { setStore };",
        // The store read elsewhere: `unwrap` hands the raw seed out.
        "const [store] = createStore({ nested: { deep: { value: 0 } } });\nmarkRaw(unwrap(store).nested.deep);",
        "const [store] = createStore({ nested: { deep: { value: 0 } } });\nconst alias = store;",
        "const [store] = createStore({ nested: { deep: { value: 0 } } });\nexport { store };",
        "export const [store] = createStore({ nested: { deep: { value: 0 } } });",
        // Options: `shallow` serves every level raw.
        "const [store] = createStore({ nested: { deep: { value: 0 } } }, { shallow: true });",
        "const [store] = createStore({ nested: { deep: { value: 0 } } }, opts);",
        // A level that is not a plain object literal.
        "const [store] = createStore({ nested: { deep: markRaw({ value: 0 }) } });",
        "const [store] = createStore({ nested: { deep: new Date() } });",
        "const [store] = createStore({ nested: { get deep() { return raw; } } });",
        "const [store] = createStore({ nested: { deep: { value: 0 }, ...extra } });",
        "const [store] = createStore({ nested: { deep: { value: 0 }, deep: raw } });",
        "const [store] = createStore({ nested: { __proto__: null, deep: { value: 0 } } });",
        "const [store] = createStore({ nested: { [key]: raw, deep: { value: 0 } } });",
        // A derived store, a projection: their functions may write a raw level.
        "const [store] = createStore((d) => { d.nested = raw; }, { nested: { deep: { value: 0 } } });",
    ] {
        let source = format!("import {{ createStore }} from \"solid-js\";\n{create}\n{deep}");
        // The rule's own logic declines it, before the executes filter.
        let own = solid_check::unfiltered(|| reported(&source));
        assert_eq!(own, Vec::<String>::new(), "{source}");
    }
    // Control: the same module without what reaches the store reports.
    assert_eq!(
        reported(&format!(
            "import {{ createStore }} from \"solid-js\";\nconst [store, setStore] = createStore({{ nested: {{ deep: {{ value: 0 }} }} }});\n{deep}"
        )),
        ["store.nested.deep.value"]
    );
    // Through a computed key that is not a string: unknown.
    silent(
        "import { createStore } from \"solid-js\";\nconst [store] = createStore({ nested: { deep: { value: 0 } } });\nstore[k].deep.value = 1;\n",
    );
}

/// The module body's writes go through the same gates as a timer's: the TypeScript question
/// (a deeper path's asked with the executes filter at its root), the project's client build,
/// a project host; and the executes filter at the root of a deeper path still drops one that
/// never runs.
#[test]
fn module_body_gates() {
    let header = "import { createStore } from \"solid-js\";\nconst [store] = createStore({ count: 0, nested: { deep: { value: 0 } } });\n";
    for (write, expected) in [
        ("store.count = 5;\n", "store.count"),
        ("store.nested.deep.value = 1;\n", "store.nested.deep.value"),
    ] {
        let source = format!("{header}{write}");
        let tsx = Run {
            dialect: SourceType::tsx(),
            programs: TypeScope::Unknown,
            ..Run::default()
        };
        assert_eq!(tsx.go(&source), Vec::<String>::new(), "no type layer");
        let accepted = Run {
            accepted: Some(Answer::Yes),
            ..tsx.clone()
        };
        assert_eq!(accepted.go(&source), [expected]);
        let rejected = Run {
            accepted: Some(Answer::No),
            ..tsx.clone()
        };
        assert_eq!(rejected.go(&source), Vec::<String>::new());
        for render in [
            RenderConfig::UNKNOWN,
            RenderConfig {
                build: Ok(Build::Server),
                ..RenderConfig::UNKNOWN
            },
        ] {
            let run = Run {
                render,
                ..Run::default()
            };
            assert_eq!(run.go(&source), Vec::<String>::new());
        }
        // Never run: the filter asks at the write (or its root) and drops it.
        for guard in ["if (false) ", "if (Math.random() > 2) "] {
            let source = format!("{header}{guard}{write}");
            assert_eq!(reported(&source), Vec::<String>::new(), "{source}");
            let own = solid_check::unfiltered(|| reported(&source));
            assert_eq!(own, [expected], "{source}");
        }
    }
    // A module-level block, loop or class static block is still the module's own code.
    for (code, expected) in [
        ("{ store.count = 5; }\n", &["store.count"][..]),
        // The first iteration of a loop entered at once (an array literal's, F4 vouching for
        // `Array`; a counted loop; a truthy test; `do … while`).
        (
            "for (const k of [1]) { store.count = k; }\n",
            &["store.count"],
        ),
    ] {
        assert_eq!(reported(&format!("{header}{code}")), expected, "{code}");
    }
}

/// A store write in the module body completes (`Hazard::StoreWrite`: Solid 2.0.4's trap
/// returns `true` at once, development warning first, where F4 vouches for what the warning
/// runs), so a second write, and a `delete`, after it are reached too (twin `second`).
#[test]
fn module_body_writes_after_a_write() {
    let header = "import { createStore } from \"solid-js\";\nconst [store] = createStore({ count: 0, flag: false, items: [1] });\n";
    for (code, expected) in [
        (
            "store.count = 5;\nstore.flag = true;\ndelete store.items;\n",
            &["store.count", "store.flag", "store.items"][..],
        ),
        (
            "store[\"count\"] = 5;\nstore.flag = true;\n",
            &["store[\"count\"]", "store.flag"],
        ),
        // Not past a write whose key converts.
        ("store[k] = 5;\nstore.flag = true;\n", &[]),
        // Past an update, a compound and a logical assignment of a seed's primitive key: the
        // untracked `get` trap serves the literal (`module_body_writes_after_an_update`).
        (
            "store.count++;\nstore.flag = true;\n",
            &["store.count", "store.flag"],
        ),
        (
            "store.count += 1;\nstore.flag = true;\n",
            &["store.count", "store.flag"],
        ),
        (
            "store.count ||= 1;\nstore.flag = true;\n",
            &["store.count", "store.flag"],
        ),
    ] {
        assert_eq!(attested(&format!("{header}{code}")), expected, "{code}");
    }
    // An array store's shell owns a non-configurable `length`: deleting it throws (the proxy's
    // invariant, twin `attack-length`), so nothing after it is reached.
    assert_eq!(
        attested(
            "import { createStore } from \"solid-js\";\nconst [list] = createStore([1]);\nconst [store] = createStore({ a: 0 });\ndelete list.length;\nstore.a = 1;\n"
        ),
        ["list.length"]
    );
    // What the development build's warning runs, replaced anywhere in the module (twins
    // `attack-console`, `attack-set`): the first write may throw, the second is not reached.
    // Only main's F4 groups are asked (`JSON` among the conversions); `console`, the collections
    // and `RegExp` replaced are no ordinary program (the ruling of 2026-12-10), so both writes
    // are reported then, and a member write named `set`, `add` or `warn` on any object no
    // longer hides them.
    for patch in [
        "console.warn = () => { throw 1; };",
        "x.warn = null;",
        "x.add = null;",
        "x.set = null;",
        "x.exec = null;",
        "x.next = null;",
        "x.toLowerCase = null;",
        "Set = class {};",
        "WeakMap = class {};",
        "RegExp = class {};",
        "console = {};",
    ] {
        let source = format!(
            "import {{ createStore }} from \"solid-js\";\nconst [store] = createStore({{ a: 0, b: 0 }});\nexport function f(x) {{ {patch} }}\nstore.a = 1;\nstore.b = 2;\n"
        );
        assert_eq!(attested(&source), ["store.a", "store.b"], "{patch}");
    }
    let patch = "JSON.stringify = null;";
    let source = format!(
        "import {{ createStore }} from \"solid-js\";\nconst [store] = createStore({{ a: 0, b: 0 }});\nexport function f(x) {{ {patch} }}\nstore.a = 1;\nstore.b = 2;\n"
    );
    assert_eq!(attested(&source), ["store.a"], "{patch}");
}

/// An update, a compound or a logical assignment of a store's key in the module body reads it
/// through the proxy's `get` trap first: untracked (no store reference can run in a computation:
/// every one is a member in the module's own code, outside JSX and classes) and with no node or
/// staging (the setter never referenced), the trap serves the seed's primitive literal; the
/// development build's foreign-read and post-await checks run only the F4 groups of
/// `STORE_READ` (twins `base`, `attack-*`). So what follows is reached.
#[test]
fn module_body_writes_after_an_update() {
    let header = "import { createStore } from \"solid-js\";\nconst [store, setStore] = createStore({ n: 0, s: \"a\", f: false, z: null, b: 1n, o: { x: 1 } });\n";
    for (code, expected) in [
        ("store.n++;\nstore.f = true;\n", &["store.n", "store.f"][..]),
        ("--store.n;\nstore.f = true;\n", &["store.n", "store.f"]),
        ("store.b++;\nstore.f = true;\n", &["store.b", "store.f"]),
        ("store.n += 2;\nstore.f = true;\n", &["store.n", "store.f"]),
        (
            "store.s += \"x\";\nstore.f = true;\n",
            &["store.s", "store.f"],
        ),
        (
            "store.n **= 2;\nstore.n >>>= 1;\nstore.f = true;\n",
            &["store.n", "store.n", "store.f"],
        ),
        (
            "store[\"n\"] -= `1`;\nstore.f = true;\n",
            &["store[\"n\"]", "store.f"],
        ),
        (
            "store.f ||= true;\nstore.f &&= true;\nstore.z ??= 1;\nstore.n = 1;\n",
            &["store.f", "store.z", "store.n"],
        ),
        // Reads of the store's keys elsewhere in the module's own code are untracked.
        (
            "const v = store.n;\nconst w = store[\"s\"];\nstore.n++;\nstore.f = true;\n",
            &["store.n", "store.f"],
        ),
        // A function only an importer runs (exported, no site here): nothing of it runs during
        // the module's evaluation (`solid_equiv`'s "module body logical assignments that write").
        (
            "store.n++;\nstore.f = true;\nexport const m = () => store.n;\nexport function g() { return store; }\nexport const App = () => <p>{store.n}</p>;\n",
            &["store.n", "store.f"],
        ),
    ] {
        assert_eq!(attested(&format!("{header}{code}")), expected, "{code}");
    }
    // Each stays the first: what follows may not be reached.
    for (code, first) in [
        // A key holding no primitive literal.
        ("store.missing++;\nstore.f = true;\n", "store.missing"),
        // A tracked read may have made the key's node (core's `read()` then runs a devtools
        // hook, twin `attack-node`): a reference in a function the module may run (called,
        // stored, not exported), in JSX, in a class.
        (
            "store.n++;\nstore.f = true;\nexport const m = () => store.n;\nconst list = [m];\n",
            "store.n",
        ),
        (
            "const m = () => store.n;\nstore.n++;\nstore.f = true;\n",
            "store.n",
        ),
        (
            "store.n++;\nstore.f = true;\nexport const m = () => store.n;\nfunction later() { m(); }\n",
            "store.n",
        ),
        // An exported class runs its static blocks where it is evaluated.
        (
            "store.n++;\nstore.f = true;\nexport class A { static { createMemo(() => store.n); } }\n",
            "store.n",
        ),
        (
            "store.n++;\nstore.f = true;\nexport class A { static x = store.n; }\n",
            "store.n",
        ),
        (
            "store.n++;\nstore.f = true;\nconst v = <p>{store.n}</p>;\n",
            "store.n",
        ),
        (
            "store.n++;\nstore.f = true;\nclass A { x = store.n; }\n",
            "store.n",
        ),
        // The setter referenced, the store handed out, a member called, an optional read.
        (
            "store.n++;\nstore.f = true;\nsetStore((s) => { s.n = \"x\"; });\n",
            "store.n",
        ),
        ("store.n++;\nstore.f = true;\nfoo(store);\n", "store.n"),
        (
            "store.n++;\nstore.f = true;\nstore.toString();\n",
            "store.n",
        ),
        ("store.n++;\nstore.f = true;\nstore?.n;\n", "store.n"),
    ] {
        assert_eq!(attested(&format!("{header}{code}")), [first], "{code}");
    }
    // Exported: an importer in a cycle may `unwrap` it and write anything before the update
    // (this module calls into it first), so even its first update is not proven to complete.
    attested_silent(
        "import { createStore } from \"solid-js\";\nexport const [store] = createStore({ n: 0, f: false });\nstore.n++;\nstore.f = true;\n",
    );
    // Not a closed seed: with options, derived.
    for create in [
        "const [store] = createStore({ n: 0, f: false }, { shallow: true });",
        "const [store] = createOptimisticStore({ n: 0, f: false });",
    ] {
        let source = format!(
            "import {{ createStore, createOptimisticStore }} from \"solid-js\";\n{create}\nstore.n++;\nstore.f = true;\n"
        );
        assert_eq!(attested(&source), ["store.n"], "{create}");
    }
    // A later object literal converts through built-ins only (`{}++` is `NaN`, twin
    // `store-object-operand`); one whose `valueOf` is its own may throw: nothing is proven.
    let source = "import { createStore } from \"solid-js\";\nconst [store] = createStore({ n: 0, f: false, n: {} });\nstore.n++;\nstore.f = true;\n";
    assert_eq!(attested(source), ["store.n", "store.f"]);
    let source = "import { createStore } from \"solid-js\";\nconst [store] = createStore({ n: 0, f: false, n: { valueOf: () => { throw 1; } } });\nstore.n++;\nstore.f = true;\n";
    attested_silent(source);
    // A right-hand side that may throw (an unresolved global): the write's trap is not
    // reached, nothing is reported (review B1).
    attested_silent(&format!("{header}store.n += x;\nstore.f = true;\n"));
    // Review 4 of lane B, R4-B2: an operation that throws over the seed's literal before the
    // trap (`1n + 1`, `0 + 1n`: a `TypeError`; twins `h/cases/r4-b2-*`): nothing is written,
    // nothing reported, and nothing after it is reached.
    for code in [
        "store.b += 1;\nstore.f = true;\n",
        "store.n += 1n;\nstore.f = true;\n",
        "store.b -= true;\nstore.f = true;\n",
    ] {
        attested_silent(&format!("{header}{code}"));
    }
    // Over a string, `+` concatenates whatever the other side.
    for (code, written) in [
        ("store.s += 1n;\n", "store.s"),
        ("store.b += \"x\";\n", "store.b"),
    ] {
        assert_eq!(attested(&format!("{header}{code}")), [written], "{code}");
    }
    attested_silent(&format!("{header}store.o -= 1n;\n"));
    // An exported store or setter: an importer in a cycle may have changed the value before the
    // write (this module calls into it), so the seed's literal proves nothing.
    for code in [
        "store.b += 1n;\nexport { store };\n",
        "store.b += 1n;\nexport { setStore };\n",
        "store.b += 1n;\nexport default setStore;\n",
    ] {
        attested_silent(&format!("{header}{code}"));
    }
    attested_silent(
        "import { createStore } from \"solid-js\";\nexport const [store, setStore] = createStore({ b: 1n });\nstore.b += 1n;\n",
    );
    // Before the write, the value is the seed's: the setter, a store handed out or a member
    // called only after the write's statement, or only in a function an importer runs.
    for code in [
        "store.n++;\nsetStore(\"n\", Symbol());\n",
        "store.n++;\nfoo(store);\n",
        "store.n++;\nexport function g() { setStore(\"n\", Symbol()); }\n",
    ] {
        assert_eq!(attested(&format!("{header}{code}")), ["store.n"], "{code}");
    }
    // Anything that may run first (`Symbol()++` throws a `TypeError`): the setter called
    // earlier, a function declared later but called before, the store handed out before, the
    // setter later in a loop's body.
    for code in [
        "setStore(\"n\", Symbol());\nstore.n++;\n",
        "init();\nstore.n++;\nfunction init() { setStore(\"n\", Symbol()); }\n",
        "foo(store);\nstore.n++;\n",
        "for (const i of [1, 2]) { store.n++; setStore(\"n\", Symbol()); }\n",
    ] {
        attested_silent(&format!("{header}{code}"));
    }
    // A deeper path's update reads its last key through the trap first (an accessor there may
    // throw, twin `review-b/store-deep`): only a plain `=` of a literal or a `delete` is a
    // deeper write.
    attested_silent(&format!("{header}store.o.x++;\nstore.f = true;\n"));
    // A spread or an accessor in the seed: its creation is not proven to complete, nothing is
    // reached.
    for create in [
        "createStore({ ...base, n: 0, f: false })",
        "createStore({ n: 0, f: false, get n() { return {}; } })",
    ] {
        attested_silent(&format!(
            "import {{ createStore }} from \"solid-js\";\nconst [store] = {create};\nstore.n++;\nstore.f = true;\n"
        ));
    }
    // What the development build's `get` trap runs, replaced anywhere in the module (twins
    // `attack-copies`, `attack-warn`, `attack-call`, `attack-capture`): the update may throw.
    // The control: with no patch, the write after it is reported.
    assert_eq!(
        attested(
            "import { createStore } from \"solid-js\";\nconst [store] = createStore({ a: 0, b: 0 });\nexport function f(x) { x.other = 1; }\nstore.a++;\nstore.b = 2;\n"
        ),
        ["store.a", "store.b"]
    );
    // Solid's copies record, the collections, `WeakRef` and `console` replaced are no ordinary
    // program (the ruling of 2026-12-10): not modelled.
    for patch in [
        "x.copies = 2;",
        "x.running = {};",
        "x.getFunctionName = null;",
        "x.deref = null;",
        "Map = class {};",
        "WeakRef = class {};",
        "console.warn = null;",
        "x.exec = null;",
    ] {
        let source = format!(
            "import {{ createStore }} from \"solid-js\";\nconst [store] = createStore({{ a: 0, b: 0 }});\nexport function f(x) {{ {patch} }}\nstore.a++;\nstore.b = 2;\n"
        );
        assert_eq!(attested(&source), ["store.a", "store.b"], "{patch}");
    }
    for patch in [
        "Error.captureStackTrace = null;",
        "x.stackTraceLimit = 0;",
        "Function.prototype.call = null;",
        "x.call = null;",
        "queueMicrotask = null;",
        "Array.isArray = null;",
        "x.hasOwnProperty = null;",
    ] {
        let source = format!(
            "import {{ createStore }} from \"solid-js\";\nconst [store] = createStore({{ a: 0, b: 0 }});\nexport function f(x) {{ {patch} }}\nstore.a++;\nstore.b = 2;\n"
        );
        // `store.a` itself where nothing else declines it (a prototype written declines more).
        let found = attested(&source);
        assert!(
            !found.iter().any(|write| write == "store.b"),
            "{patch}: {found:?}"
        );
    }
}

/// The first iteration of a module-level loop entered at once runs its body (twin `loops`):
/// a `for … of` over an array literal (F4 vouching for `Array`), a counted `for`, a truthy
/// test, `do … while`. Not a loop that may run zero times.
#[test]
fn module_body_writes_in_loops() {
    let header =
        "import { createStore } from \"solid-js\";\nconst [store] = createStore({ a: 0 });\n";
    for code in [
        "for (const k of [1]) { store.a = k; }\n",
        "for (let i = 0; i < 2; i++) { store.a = i; }\n",
        "for (var i = 3; i > 0; i--) { store.a = 1; }\n",
        "for (;;) { store.a = 1; break; }\n",
        "while (true) { store.a = 1; break; }\n",
        "do { store.a = 1; } while (false);\n",
    ] {
        assert_eq!(reported(&format!("{header}{code}")), ["store.a"], "{code}");
    }
    for code in [
        "for (const k of []) { store.a = k; }\n",
        "for (const k of list) { store.a = k; }\n",
        "for (let i = 0; i < 0; i++) { store.a = i; }\n",
        "for (let i = 0; i < n; i++) { store.a = i; }\n",
        "for (let i = 0; i < 2; i += 1) { store.a = i; }\n",
        "while (go()) { store.a = 1; }\n",
        "for (const k of [1]) { if (k) break; store.a = 1; }\n",
        "for (let i = 0; i < 2; store.a = i++) {}\n",
        "do {} while ((store.a = 1, false));\n",
        "for (const k of [1]) {}\nstore.a = 1;\n",
        "if (Math.random() > 0.5) { store.a = 1; }\n",
    ] {
        silent(&format!("{header}{code}"));
    }
    // A replaced array iterator: an array literal's loop may run zero times.
    silent(&format!(
        "{header}export function f() {{ Array.prototype[Symbol.iterator] = function* () {{}}; }}\nfor (const k of [1]) {{ store.a = k; }}\n"
    ));
}

/// A logical assignment in the module body writes where its read returns a seed's primitive
/// literal that does not short-circuit (twin `logical`): the setter never read, every other
/// reference of the store a write's root or a member read that is no callee, the declaration
/// not exported, no options.
#[test]
fn module_body_logical_assignments() {
    let header = "import { createStore } from \"solid-js\";\nconst [store, setStore] = createStore({ flag: false, on: true, none: null, zero: 0, str: \"\", n: 1 });\n";
    for code in [
        "store.flag ||= true;\n",
        "store.zero ||= 1;\n",
        "store.str ||= \"x\";\n",
        "store.on &&= false;\n",
        "store.n &&= 2;\n",
        "store.none ??= 1;\n",
        "store[\"flag\"] ||= true;\n",
        "store.flag ||= true;\nconsole.log(store.on, store[\"n\"]);\n",
    ] {
        let found = attested(&format!("{header}{code}"));
        assert_eq!(found.len(), 1, "{code}: {found:?}");
    }
    for code in [
        // Short-circuits: writes nothing.
        "store.on ||= false;\n",
        "store.flag &&= true;\n",
        "store.zero ??= 1;\n",
        // Not a seed's primitive literal.
        "store.missing ||= 1;\n",
        // The setter read, the store handed out or a member called: the value may have changed.
        "setStore((s) => { s.flag = true; });\nstore.flag ||= true;\n",
        "store.flag ||= true;\nexport { setStore };\n",
        "store.flag ||= true;\nfoo(store);\n",
        "store.flag ||= true;\nstore.toString();\n",
        "store.flag ||= true;\nconst alias = store;\n",
    ] {
        attested_silent(&format!("{header}{code}"));
    }
    for create in [
        "createStore({ flag: false }, { shallow: true })",
        "createStore({ flag: false, ...extra })",
        "createStore({ get flag() { return false; } })",
        "createStore({ flag: false, flag: true })",
        "createStore({ [\"fl\" + \"ag\"]: true, flag: false })",
        "createStore({ flag: x })",
        "createStore((d) => {}, { flag: false })",
    ] {
        attested_silent(&format!(
            "import {{ createStore }} from \"solid-js\";\nconst [store] = {create};\nstore.flag ||= true;\n"
        ));
    }
    attested_silent(
        "import { createStore } from \"solid-js\";\nexport const [store] = createStore({ flag: false });\nstore.flag ||= true;\n",
    );
}

/// Review B1 (twins `review-b/store-deep`, `review-b/store-top`): a write is reported only where
/// it reaches the proxy's trap, which runs once the key and the right-hand side are evaluated
/// (and, for a compound or logical write, the read before them): a right-hand side or a key that
/// throws first, a deeper path's getter, never reach it.
#[test]
fn writes_reach_the_trap_review_b1() {
    let stop = "import { createStore } from \"solid-js\";\nconst stop = () => { throw new Error(\"stop\"); };\n";
    for code in [
        "const [a] = createStore({ nested: { value: 0 } });\ntry { a.nested.value = stop(); } catch (e) {}\n",
        "const [b] = createStore({ nested: { value: 0 } });\ntry { b.nested[stop()] = 1; } catch (e) {}\n",
        "const [c] = createStore({ nested: { get value() { throw new Error(\"get\"); } } });\ntry { c.nested.value++; } catch (e) {}\n",
        "const [a] = createStore({ value: 0 });\ntry { a.value = stop(); } catch (e) {}\n",
        "const [b] = createStore({ value: false });\ntry { b.value ||= stop(); } catch (e) {}\n",
        "const [b] = createStore({ value: 0 });\ntry { b.value += stop(); } catch (e) {}\n",
        "const [b] = createStore({ value: 0 });\ntry { b[stop()] = 1; } catch (e) {}\n",
    ] {
        attested_silent(&format!("{stop}{code}"));
    }
    // The controls: a literal value, a deeper path's literal, reach the trap.
    for (code, expected) in [
        (
            "const [a] = createStore({ nested: { value: 0 } });\ntry { a.nested.value = 1; } catch (e) {}\n",
            "a.nested.value",
        ),
        (
            "const [a] = createStore({ value: 0 });\ntry { a.value = 1; } catch (e) {}\n",
            "a.value",
        ),
        (
            "const [b] = createStore({ value: false });\ntry { b.value ||= true; } catch (e) {}\n",
            "b.value",
        ),
        (
            "const [b] = createStore({ value: 0 });\nsetTimeout(() => { b.value = 2; });\n",
            "b.value",
        ),
        // Review 11 of lane B, B9: a timer's write is `main`'s answer unless a seed proves it
        // writes nothing; a throwing right-hand side is no such proof, so `main`'s report stands.
        (
            "const [b] = createStore({ value: 0 });\nsetTimeout(() => { b.value = stop(); });\n",
            "b.value",
        ),
    ] {
        assert_eq!(attested(&format!("{stop}{code}")), [expected], "{code}");
    }
}

/// Review B5: a flat seed of `n` keys, each written once in the module body in every form (an
/// 8,000-key seed took 1.08 s where each key's count rescanned the list): linear.
#[test]
fn linear_in_a_flat_seed() {
    assert_linear(
        "store writes over a flat seed",
        512,
        |n| {
            let keys: Vec<String> = (0..n).map(|i| format!("k{i}: {}", i % 2)).collect();
            let deep: Vec<String> = (0..n).map(|i| format!("d{i}: 0")).collect();
            let mut source = format!(
                "import {{ createStore }} from \"solid-js\";\nconst [store] = createStore({{ {}, nested: {{ {} }} }});\n",
                keys.join(", "),
                deep.join(", ")
            );
            for i in 0..n {
                source.push_str(&match i % 5 {
                    0 => format!("store.k{i} = 1;\n"),
                    1 => format!("store.k{i} &&= 2;\n"),
                    2 => format!("store.k{i}++;\n"),
                    3 => format!("store.k{i} += 1;\n"),
                    _ => format!("store.nested.d{i} = 1;\n"),
                });
            }
            source
        },
        |source| {
            let found = attested(source);
            assert!(found.len() > 4, "{found:?}");
        },
    );
}

/// Review B2: the development build's warning for a write outside the setter calls the
/// listeners `OBSERVE.diagnostics.subscribe` registered, synchronously; one may throw, and the
/// next write never runs (twins `warning-listener`, `warning-shared`). A module that may reach
/// `OBSERVE` by its own code (named, renamed, through a namespace, `require`, `import()`) proves
/// no later step: only the first write is reported.
#[test]
fn writes_after_a_write_where_a_listener_may_throw_review_b2() {
    let listener = "createMemo(() => {\n  OBSERVE?.diagnostics.subscribe(event => { throw new Error(\"stop\"); });\n});\n";
    let body = "const [state] = createStore({ a: 0, b: 0 });\ntry {\n  state.a = 1;\n  state.b = 2;\n} catch (e) {}\n";
    for (imports, extra) in [
        (
            "import { createMemo, createStore, OBSERVE } from \"solid-js\";\n",
            "",
        ),
        (
            "import { createMemo, createStore, OBSERVE as O } from \"solid-js\";\nconst OBSERVE = O;\n",
            "",
        ),
        (
            "import { createMemo, createStore } from \"solid-js\";\nimport * as S from \"solid-js\";\nconst OBSERVE = S.OBSERVE;\n",
            "",
        ),
    ] {
        let code = format!("{imports}{extra}{listener}{body}");
        assert_eq!(attested(&code), ["state.a"], "{code}");
    }
    // Through a project facade (review 7, FN-2): where the host attests the program fact, its
    // reading followed the facade to Solid's `OBSERVE`, so this module's realm would refute
    // it; an attesting host's word is taken and the name is not matched. Under a host that
    // refutes the fact, the first write alone (the module's own proof proves nothing past it).
    let facade = format!(
        "import {{ createMemo, createStore }} from \"solid-js\";\nimport {{ OBSERVE }} from \"./facade\";\n{listener}{body}"
    );
    assert_eq!(attested(&facade), ["state.a", "state.b"], "{facade}");
    let refuted = Run {
        render: client(),
        ..Run::default()
    }
    .go(&facade);
    assert_eq!(refuted, ["state.a"], "{facade}");
    // A namespace read by a computed key, `require`, `import()`: nothing is proven (silent).
    for reach in [
        "import * as S from \"solid-js\";\nconst OBSERVE = S[\"OBS\" + \"ERVE\"];\n",
        "const { OBSERVE } = require(\"solid-js\");\n",
        "let OBSERVE;\nconst loaded = import(\"./devtools\");\n",
    ] {
        let code = format!(
            "import {{ createMemo, createStore }} from \"solid-js\";\n{reach}{listener}{body}"
        );
        assert!(!attested(&code).contains(&"state.b".to_owned()), "{code}");
    }
    // The control: no way to `OBSERVE`, both writes reported.
    let code = format!(
        "import {{ createMemo, createStore }} from \"solid-js\";\nconst OBSERVE = undefined;\n{listener}{body}"
    );
    assert_eq!(attested(&code), ["state.a", "state.b"], "{code}");
    // An update, followed by a write: the update alone. A plain read, followed by writes: the
    // read's trap (its post-await check may emit too) proves nothing after it either.
    let code = "import { createStore, OBSERVE } from \"solid-js\";\nOBSERVE;\nconst [state] = createStore({ a: 0, b: 0 });\nstate.a++;\nstate.b = 2;\n";
    assert_eq!(attested(code), ["state.a"], "{code}");
    let code = "import { createStore, OBSERVE } from \"solid-js\";\nOBSERVE;\nconst [state] = createStore({ a: 0, b: 0 });\nconst v = state.a;\nstate.a = 1;\nstate.b = 2;\n";
    assert!(attested(code).is_empty(), "{code}");
}

/// The `solid_equiv` probe "module body writes after an update and a compound write": each
/// write reported (Solid 2.0.4 ignores them all, both builds).
#[test]
fn the_runtime_probe_of_updates_reports_every_write() {
    let code = "import { createStore } from \"solid-js\";\nconst [store] = createStore({ a: 0, b: 0, c: 1, d: \"\" });\nstore.a++;\nstore.b = 2;\nstore.c += 2;\nstore.d ||= \"x\";\nexport const App = () => <p>{store.a}</p>;\nexport const result = () => [store.a, store.b, store.c, store.d];";
    assert_eq!(attested(code), ["store.a", "store.b", "store.c", "store.d"]);
}

/// Re-review of lane B, blocker 1 (twins `rereview-b/observe-*.jsx`): a diagnostics listener
/// another module subscribes before this one runs (a side-effect import, a sibling, a facade's
/// member) throws inside the first write's warning as the module's own would, so nothing past
/// the first store write is proven unless the host attests that no module installs a hook
/// (`RenderConfig::uninstrumented`). A hook the module's own code may install (a console
/// footer, any export not known inert, a Solid subpath, a whole re-export) stops it whatever
/// the host attests.
#[test]
fn writes_past_the_first_need_no_instrumentation_anywhere_rereview_b() {
    let body = "const [state] = createStore({ first: 0, second: 0 });\nstate.first = 1;\nstate.second = 2;\n";
    for imports in [
        "import \"./support/subscribe.js\";\nimport { createStore } from \"solid-js\";\n",
        "import { bag } from \"./support/facade-bag.js\";\nimport { createMemo, createStore } from \"solid-js\";\ncreateMemo(() => { bag.observer.diagnostics.subscribe(() => { throw new Error(\"facade\"); }); });\n",
        "import { subscribe } from \"./support/facade-subscribe.js\";\nimport { createMemo, createStore } from \"solid-js\";\ncreateMemo(() => { subscribe(() => { throw new Error(\"forwarded\"); }); });\n",
    ] {
        let code = format!("{imports}{body}");
        assert_eq!(reported(&code), ["state.first"], "{code}");
        // What the attestation grants (the project host's proof that no module subscribes).
        assert_eq!(attested(&code), ["state.first", "state.second"], "{code}");
        // With no host's reading, the premise of an ordinary program (the owner's ruling of
        // 2026-12-10): the same.
        let unread = Run {
            render: RenderConfig {
                build: Ok(Build::Client),
                ..RenderConfig::UNKNOWN
            },
            ..Run::default()
        };
        assert_eq!(unread.go(&code), ["state.first", "state.second"], "{code}");
    }
    for own in [
        "import { setConsoleFooter } from \"@solidjs/signals\";\ncreateMemo(() => { setConsoleFooter(() => { throw new Error(\"footer\"); }); });\n",
        "import { DEV } from \"solid-js\";\nDEV;\n",
        "import { enableExternalSource } from \"solid-js\";\nenableExternalSource;\n",
        "import { setWriteHook as hook } from \"solid-js\";\nhook;\n",
        "import \"solid-js/attribution\";\n",
        "export * from \"solid-js\";\n",
        "import * as S from \"solid-js\";\nS.configureClientErrors;\n",
    ] {
        let code = format!("import {{ createMemo, createStore }} from \"solid-js\";\n{own}{body}");
        assert_eq!(attested(&code), ["state.first"], "{code}");
    }
}

/// Re-review of lane B, recall (twins `rereview-b/store-proven-misses.jsx`,
/// `store-numeric-key.jsx`, `recall/*.jsx`): a logical write over a bigint seed (`0n ||= 1n`
/// writes), a truthy template with no substitution or a negated literal under `&&=`, and the
/// writes after an update of a number key (`state[0]++`: the key `"0"` the seed's `0:` defines).
/// Only where the host attests no module installs a hook.
#[test]
fn seeds_of_bigints_templates_negatives_and_number_keys_rereview_b() {
    let head = "import { createStore } from \"solid-js\";\n";
    for (body, expected, unattested) in [
        (
            "const [state] = createStore({ flag: 0n });\nstate.flag ||= 1n;\n",
            &["state.flag"][..],
            &[][..],
        ),
        (
            "const [state] = createStore({ negative: -1 });\nstate.negative &&= 2;\n",
            &["state.negative"],
            &[],
        ),
        (
            "const [state] = createStore({ on: `on` });\nstate.on &&= \"changed\";\n",
            &["state.on"],
            &[],
        ),
        (
            "const [state] = createStore({ 0: 1, tail: 0 });\nstate[0]++;\nstate.tail = 1;\n",
            &["state[0]", "state.tail"],
            &["state[0]"],
        ),
        (
            "const [state] = createStore({ count: 0n, flag: 0n, on: `on`, negative: -1, tail: 0 });\nstate.count++;\nstate.flag ||= 1n;\nstate.on &&= \"changed\";\nstate.negative &&= 2;\nstate.tail = 1;\n",
            &[
                "state.count",
                "state.flag",
                "state.on",
                "state.negative",
                "state.tail",
            ],
            &["state.count"],
        ),
        // Writes nothing: a truthy bigint under `||=`, an empty template or `-0` under `&&=`.
        (
            "const [state] = createStore({ flag: 1n });\nstate.flag ||= 2n;\n",
            &[],
            &[],
        ),
        (
            "const [state] = createStore({ on: `` });\nstate.on &&= \"x\";\n",
            &[],
            &[],
        ),
        (
            "const [state] = createStore({ zero: -0 });\nstate.zero &&= 1;\n",
            &[],
            &[],
        ),
    ] {
        let code = format!("{head}{body}");
        assert_eq!(attested(&code), expected, "{code}");
        // Without the attestation: an update's own read is its write's step (the first write
        // stays); a logical write's read is a step before it, which may emit a diagnostic
        // another module's listener throws in; nothing after the first.
        assert_eq!(reported(&code), unattested, "{code}");
    }
}

/// Review 3 of lane B, F2 (each in an isolated module; development warns
/// `STORE_WRITE_OUTSIDE_SETTER` for each write, production ignores each, the readback is
/// `[0,0,"0",0]` in both builds): a numeric path segment and a dense array literal on the way
/// are proxies like a plain object's key, a TypeScript-wrapped key is the key it names, and a
/// bigint compound by a bigint literal completes (`0n + 1n`), so the next write is reached.
#[test]
fn numeric_segments_arrays_wrapped_keys_and_bigints_review3_f2() {
    for (source, expected) in [
        (
            "import { createStore } from \"solid-js\";\nconst [numeric] = createStore({ 0: { v: 0 } });\nnumeric[0].v = 1;\n",
            &["numeric[0].v"][..],
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [array] = createStore({ a: [{ v: 0 }] });\narray.a[0].v = 1;\n",
            &["array.a[0].v"],
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [array] = createStore({ a: [[0, { v: 0 }]] });\narray.a[0][1].v = 1;\n",
            &["array.a[0][1].v"],
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [wrapped] = createStore({ 0: 0 });\nwrapped[0 as const] ||= 1;\n",
            &["wrapped[0 as const]"],
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [big] = createStore({ n: 0n, m: 0 });\nbig.n += 1n;\nbig.m = 1;\n",
            &["big.n", "big.m"],
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [big] = createStore({ n: 0n, m: 0 });\nbig.n *= -2n;\nbig.n %= 3n;\nbig.m = 1;\n",
            &["big.n", "big.n", "big.m"],
        ),
    ] {
        assert_eq!(attested_ts(source), expected, "{source}");
    }
    // Each stays the first: what follows may not be reached.
    for (source, first) in [
        // A hole or a spread: the index may be missing or anything.
        (
            "import { createStore } from \"solid-js\";\nconst [array] = createStore({ a: [, { v: 0 }], m: 0 });\narray.a[1].v = 1;\narray.m = 1;\n",
            None,
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [array] = createStore({ a: [...xs, { v: 0 }], m: 0 });\narray.a[0].v = 1;\n",
            None,
        ),
        // A bigint division by zero, a shift, `>>>`, `**`: may throw.
        // Review 4 of lane B, R4-B2: an operation that throws before the trap (division by
        // zero, a negative exponent, `>>>` over any bigint) writes nothing: silent.
        (
            "import { createStore } from \"solid-js\";\nconst [big] = createStore({ n: 0n, m: 0 });\nbig.n /= 0n;\nbig.m = 1;\n",
            None,
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [big] = createStore({ n: 2n, m: 0 });\nbig.n **= -1n;\nbig.m = 1;\n",
            None,
        ),
        (
            "import { createStore } from \"solid-js\";\nconst [big] = createStore({ n: 1n, m: 0 });\nbig.n >>>= 1n;\nbig.m = 1;\n",
            None,
        ),
    ] {
        let expected: Vec<String> = first.into_iter().map(str::to_owned).collect();
        assert_eq!(attested_ts(source), expected, "{source}");
    }
    // One that completes over the seed's literal (`1n << 1n`, `1n ** 2n`: bounded) is
    // reported, and what follows is reached (the shared exact evaluation,
    // `solid_semantic::operation`).
    for source in [
        "import { createStore } from \"solid-js\";\nconst [big] = createStore({ n: 1n, m: 0 });\nbig.n <<= 1n;\nbig.m = 1;\n",
        "import { createStore } from \"solid-js\";\nconst [big] = createStore({ n: 1n, m: 0 });\nbig.n **= 2n;\nbig.m = 1;\n",
    ] {
        assert_eq!(attested_ts(source), ["big.n", "big.m"], "{source}");
    }
}

/// Review 4 of lane B, R4-F2: a deeper write through a closed seed's literal path completes as
/// a depth-one write does (the nested proxy's `set` trap warns in development and ignores it
/// in production; twin `r4-f2-deep-write`), so the next write is reached. R4-F3: `-0` and a
/// bigint fold to their property keys (`s[-0]`, `s[0n]` are `s["0"]`); the strings `"-0"` and
/// `"00"` stay keys of their own (an `undefined` there: the deeper write throws a `TypeError`).
#[test]
fn deep_writes_and_folded_keys_review4() {
    let store = |seed: &str, code: &str| {
        attested_ts(&format!(
            "import {{ createStore }} from \"solid-js\";\nconst [s] = createStore({seed});\n{code}"
        ))
    };
    for (seed, code, expected) in [
        (
            "{ a: { v: 0 }, m: 0 }",
            "s.a.v = 1;\ns.m = 1;\n",
            &["s.a.v", "s.m"][..],
        ),
        (
            "{ a: { b: { v: 0 } }, m: 0 }",
            "s.a.b.v = 1;\ns.m = 1;\n",
            &["s.a.b.v", "s.m"],
        ),
        (
            "{ a: [{ v: 0 }], m: 0 }",
            "s.a[0].v = 1;\ns.m = 1;\n",
            &["s.a[0].v", "s.m"],
        ),
        (
            "{ 16: { v: 0 }, m: 0 }",
            "s[16].v = 1;\ns.m = 1;\n",
            &["s[16].v", "s.m"],
        ),
        (
            "{ 1e21: { v: 0 }, m: 0 }",
            "s[1e21].v = 1;\ns.m = 1;\n",
            &["s[1e21].v", "s.m"],
        ),
        (
            "{ 0: { v: 0 }, m: 0 }",
            "s[-0].v = 1;\ns.m = 1;\n",
            &["s[-0].v", "s.m"],
        ),
        (
            "{ 0: { v: 0 }, m: 0 }",
            "s[0n].v = 1;\ns.m = 1;\n",
            &["s[0n].v", "s.m"],
        ),
        // Not a path of the seed, a key of its own, the setter read: the deeper write may
        // throw, nothing past it is proven.
        ("{ 0: { v: 0 }, m: 0 }", "s[\"-0\"].v = 1;\ns.m = 1;\n", &[]),
        ("{ 0: { v: 0 }, m: 0 }", "s[\"00\"].v = 1;\ns.m = 1;\n", &[]),
        ("{ a: [{ v: 0 }], m: 0 }", "s.a[1].v = 1;\ns.m = 1;\n", &[]),
        ("{ a: null, m: 0 }", "s.a.v = 1;\ns.m = 1;\n", &[]),
        // The store handed out after the write: the levels were the seed's proxies when it
        // ran (`deep_proxy`), but what follows is not proven to complete.
        (
            "{ a: { v: 0 }, m: 0 }",
            "s.a.v = 1;\ns.m = 1;\nfoo(s);\n",
            &["s.a.v"],
        ),
        // Handed out before it, a level read before it (`unwrap(s.a).v = {}` would make the
        // write throw), or exported: nothing is proven.
        ("{ a: { v: 0 }, m: 0 }", "foo(s);\ns.a.v = 1;\n", &[]),
        (
            "{ a: { b: { v: 0 } }, m: 0 }",
            "foo(s.a);\ns.a.b.v = 1;\n",
            &[],
        ),
        ("{ a: { v: 0 }, m: 0 }", "s.a.v = 1;\nexport { s };\n", &[]),
    ] {
        assert_eq!(store(seed, code), expected, "{seed} {code}");
    }
}

/// Lane B, item 1 (main's reports restored where the read is proven): a compound or logical
/// write in a timer's callback reads the key first, possibly through a node a tracked read made
/// (core's `read()`). Where the host proves the read premise (no read hook in the program),
/// the store is closed module-wide (setter never referenced, every reference a static member,
/// JSX included) and the key holds a primitive literal, the read serves the seed's value and
/// the write reaches the trap (twin `item 1: timer compound and logical over a node`, client
/// and hydration). A logical write that short-circuits never reaches it: silent.
#[test]
fn timer_compound_and_logical_reach_the_trap_item1() {
    for (registration, expected) in [
        (
            "setInterval(() => { state.count += 2; }, 10);",
            &["state.count"][..],
        ),
        // `flag` is seeded `true` and nothing can change it: `||=` never writes (no warning).
        ("setInterval(() => { state.flag ||= false; }, 10);", &[]),
        (
            "setInterval(() => { state.flag &&= false; }, 10);",
            &["state.flag"],
        ),
        ("setTimeout(() => { state.count -= 1; });", &["state.count"]),
        // Nested reads, a nested member called: the root's keys stay the seed's.
        (
            "setTimeout(() => { state.count -= 1; });\nexport const f = () => [state.user.name.toString(), state.list.at(0)];",
            &["state.count"],
        ),
        ("setTimeout(() => { state.count ??= 1; });", &[]),
        // The first write only: the trap's write is not proven to complete in a timer.
        (
            "setInterval(() => { state.count += 2; state.flag &&= false; }, 10);",
            &["state.count"],
        ),
    ] {
        let source = format!(
            "{STORE}{registration}\nexport const App = () => <p>{{state.count}}{{String(state.flag)}}</p>;\n"
        );
        assert_eq!(attested(&source), expected, "{registration}");
        // An unknown host (the read premise unproven): base's answer, which the stricter filter
        // withdraws only by proof (review 11 of lane B, B9), so the same.
        assert_eq!(reported(&source), expected, "{registration}");
    }
    // Review 11 of lane B, B9: what a store no longer closed leaves is `main`'s answer, which
    // reports a write in a non-`async` timer callback (a spread, a member called, an optional
    // read, a key holding an object, the store returned) and none where the setter is
    // referenced, the module reaches a read hook, or the callback is `async`.
    for (source, expected) in [
        (
            format!(
                "{STORE}setInterval(() => {{ state.count += 2; }}, 10);\nexport const App = () => <p {{...state}} />;\n"
            ),
            &["state.count"][..],
        ),
        (
            format!(
                "{STORE}setInterval(() => {{ state.count += 2; }}, 10);\nexport const f = () => state.list();\n"
            ),
            &["state.count"],
        ),
        (
            format!(
                "{STORE}setInterval(() => {{ state.count += 2; }}, 10);\nexport const f = () => state?.count;\n"
            ),
            &["state.count"],
        ),
        (
            format!("{STORE}setInterval(() => {{ state.user += 2; }}, 10);\n"),
            &["state.user"],
        ),
        (
            format!(
                "{STORE}setInterval(() => {{ state.count += 2; }}, 10);\nexport const leak = () => state;\n"
            ),
            &["state.count"],
        ),
    ] {
        assert_eq!(attested(&source), expected, "{source}");
        assert_eq!(reported(&source), expected, "{source}");
    }
    for source in [
        format!(
            "{STORE}setInterval(() => {{ state.count += 2; }}, 10);\nexport const reset = () => setState(\"count\", 0);\n"
        ),
        format!(
            "import {{ setReadWatch }} from \"solid-js\";\n{STORE}setReadWatch(() => {{}});\nsetInterval(() => {{ state.count += 2; }}, 10);\n"
        ),
        format!("{STORE}setInterval(async () => {{ state.count += 2; }}, 10);\n"),
    ] {
        assert_eq!(attested(&source), Vec::<String>::new(), "{source}");
    }
}

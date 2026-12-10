mod support;
use solid_kernel::{Diagnostic, SourceType};
use solid_semantic::host::{Build, RenderConfig, Unbuilt};
use support::*;

#[path = "support/eslint_no_write_in_pure_computation.rs"]
mod cases;

const RULE: &str = "solid/no-write-in-pure-computation";

/// [`eslint_plugin_solid_invalid`]'s counts without the host's attestation
/// (`RenderConfig::uninstrumented`): every `count() + 1` case is silent (a dependency's read
/// hook may throw at the read: twin `rereview-b/read-hook-dependency.jsx`); the store
/// updater and the store's `ownedWrite` (no read) stay.
/// Review 3 of lane B, B1: without it, nothing at all (a dependency's `enableExternalSource`
/// may never call the compute function, a first write included).
const UNATTESTED: [usize; 13] = [0; 13];

const IMPORTS: &str = "import { createSignal, createStore, createOptimistic, createOptimisticStore, createMemo, createDeferred, createEffect, createRenderEffect, createTrackedEffect, createProjection, onSettled, onCleanup, untrack, createRoot, runWithOwner, getOwner } from 'solid-js';\n";

/// A DOM compile's render configuration with its own build, the client's
/// (`RenderConfig::build`, as `solid_compile` sets it): the build the rule judges.
/// With the host's program fact (`RenderConfig::uninstrumented`): every report rests on it
/// (review 3 of lane B, B1-B3), so the rule's own premises are tested under it.
fn client() -> RenderConfig {
    RenderConfig {
        build: Ok(Build::Client),
        uninstrumented: solid_semantic::host::Uninstrumented::PROVEN,
        ..dom_render()
    }
}

/// The rule under [`uninstrumented`]: every report rests on the host's program fact (review 3
/// of lane B, B1-B3), so the rule's own premises are tested under it.
fn check(rule: &str, source: &str) -> Vec<Diagnostic> {
    check_under(rule, source, false, SourceType::tsx(), &uninstrumented())
}

/// The rule under [`client`] where the host read a module of the program that reaches a hook
/// breaking every premise (`Uninstrumented::REFUTED`): silent (B1).
fn check_unattested(rule: &str, source: &str) -> Vec<Diagnostic> {
    let render = RenderConfig {
        uninstrumented: solid_semantic::host::Uninstrumented::REFUTED,
        ..client()
    };
    check_under(rule, source, false, SourceType::tsx(), &render)
}

/// [`client`] where the host attests that no other module installs one of Solid's runtime
/// hooks (`RenderConfig::uninstrumented`, re-review of lane B): a read hook a dependency
/// installs runs at every read, so a read of a literal signal ([`literal_reads`]) completes
/// only then.
fn uninstrumented() -> RenderConfig {
    RenderConfig {
        uninstrumented: solid_semantic::host::Uninstrumented::PROVEN,
        ..client()
    }
}

/// The rule under [`uninstrumented`].
fn check_attested(rule: &str, source: &str) -> Vec<Diagnostic> {
    check_under(rule, source, false, SourceType::tsx(), &uninstrumented())
}

fn assert_none(rule: &str, source: &str) {
    let diagnostics = check(rule, source);
    assert!(diagnostics.is_empty(), "{source}\n{diagnostics:#?}");
}

/// The text of each diagnostic on `IMPORTS` + `body`.
fn found(body: &str) -> Vec<String> {
    let source = format!("{IMPORTS}{body}");
    spans(&source, &check(RULE, &source))
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn none(body: &str) {
    assert_none(RULE, &format!("{IMPORTS}{body}"));
}

#[test]
fn eslint_plugin_solid_valid() {
    for (index, source) in cases::VALID.iter().chain(cases::IMPORTS_VALID).enumerate() {
        let diagnostics = check(RULE, source);
        assert!(
            diagnostics.is_empty(),
            "valid[{index}]: {source}\n{diagnostics:#?}"
        );
    }
}

/// The plugin's invalid cases, narrowed: a component nothing renders in the module is only a
/// function (another module, or a handler,
/// may call it with no owner). Since the #105 review, a write whose arguments run code first is
/// silent: `setLog(query())` calls a global the module does not declare (a `ReferenceError` in
/// the browser). `setCount(count() + 1)` in a module-level memo is reported: the signal still
/// holds its primitive literal at the memo's first run, and the conversion runs no code
/// (`literal_reads`); the options `{ name }` and a `const` read once complete (F1-S1).
#[test]
fn eslint_plugin_solid_invalid() {
    let expected = [
        1, // `count() + 1` in a module-level `createDeferred` (a memo over its compute)
        1, // `count() + 1` in a module-level memo
        0, 0, // `query()`, `width()` run before the write
        1, // a store's updater, a function literal
        1, // `count() + 1`, `{ name }`
        1, // options through a `const` read once
        1, // `count() + 1`, `{ ownedWrite: false }`
        1, // a store's `{ ownedWrite: true }`: `createStore` never reads it (twin `wpc-008`)
        0, 0, 0, // components never rendered here: nothing runs (twin `wpc-009`)
        1, // `count() + 1`, aliased imports
    ];
    let found: Vec<usize> = cases::INVALID
        .iter()
        .chain(cases::IMPORTS_INVALID)
        .map(|source| check_attested(RULE, source).len())
        .collect();
    assert_eq!(found, expected);
    // With no host's reading (the napi and LSP hosts, a project whose packages are not
    // installed) the premise of an ordinary program holds: the same reports (the owner's ruling
    // of 2026-12-10).
    let unread = RenderConfig {
        uninstrumented: solid_semantic::host::Uninstrumented::UNKNOWN,
        ..client()
    };
    let found_unread: Vec<usize> = cases::INVALID
        .iter()
        .chain(cases::IMPORTS_INVALID)
        .map(|source| check_under(RULE, source, false, SourceType::tsx(), &unread).len())
        .collect();
    assert_eq!(found_unread, expected);
    // Where the host read a module that reaches a hook breaking every premise nothing is
    // proven: it runs first (a read hook at the read, an external source in place of the
    // compute: B1).
    let unattested: Vec<usize> = cases::INVALID
        .iter()
        .chain(cases::IMPORTS_INVALID)
        .map(|source| check_unattested(RULE, source).len())
        .collect();
    assert_eq!(unattested, UNATTESTED);
    assert_eq!(
        expected.len(),
        cases::INVALID.len() + cases::IMPORTS_INVALID.len()
    );
}

#[test]
fn memo_compute() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst a = createMemo(() => { setN(1); return n(); });\nconst b = createMemo(function () { setN(2); return 1; }, { name: 'b' });"
        ),
        // #105 round 4: a memo with options is not proven to run its compute (`lazy`, a
        // throwing option); the later write is silent too (`a` throws first).
        ["setN(1)"]
    );
    let source = format!(
        "{IMPORTS}const [n, setN] = createSignal(0);\nconst a = createMemo(() => {{ setN(1); return n(); }});"
    );
    let diagnostics = check(RULE, &source);
    assert!(
        diagnostics[0].message.starts_with(
            "The signal setter `setN` is called inside `createMemo`'s compute function"
        )
    );
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn effect_compute_half_not_effect_half() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\ncreateEffect(() => { setN(1); return n(); }, (v) => setN(v));\ncreateRenderEffect(() => { setN(2); return n(); }, function (v) { setN(v); });"
        ),
        ["setN(1)", "setN(2)"]
    );
    // One argument: `createEffect` throws before computing (`MISSING_EFFECT_FN`).
    none(
        "const [n, setN] = createSignal(0);\ncreateEffect(() => setN(1));\ncreateRenderEffect(() => setN(2));",
    );
}

/// Review of the PR (finding 5) and its effect-half shapes: only `createEffect(fn, fn)` with
/// both literals written in place. Solid 1's `createEffect(fn, initialValue)` is TypeScript's
/// error; an effect half by name or as an `{ effect }` object is not proven here.
#[test]
fn effect_half_not_written_in_place() {
    none(
        "export function C() { const [n, setN] = createSignal(0); const init = 0; const list = [1]; createEffect(() => { setN(1); }, init); createEffect(() => { setN(2); }, list); createEffect(() => { setN(3); }, 5); return <div />; }",
    );
    none(
        "export function C() { const [n, setN] = createSignal(0); const run = () => {}; const handlers = { effect: () => {} }; createEffect(() => { setN(1); }, run); createEffect(() => { setN(2); }, handlers); return <div />; }",
    );
    let source = format!(
        "{IMPORTS}const [n, setN] = createSignal(0);\ncreateEffect(() => {{ setN(1); }}, 5);"
    );
    assert!(check_under(RULE, &source, false, SourceType::jsx(), &client()).is_empty());
}

#[test]
fn no_verified_role_is_silent() {
    none(
        "const [n, setN] = createSignal(0);\nconst [d] = createSignal(() => { setN(2); return 1; });\nconst [s] = createStore((draft) => { setN(3); }, { a: 1 });\nconst p = createProjection((draft) => { setN(4); }, { a: 1 });\nconst [o] = createOptimistic(() => { setN(5); return 1; });\ncreateTrackedEffect(() => setN(6));\nonSettled(() => setN(7));",
    );
}

/// `createDeferred(fn)` is a memo whose compute calls `fn` at once (Solid 2.0.4's
/// `@solidjs/signals`; the server's is `createMemo`): its function is a compute function, run at
/// creation with no options, as `createMemo`'s.
#[test]
fn create_deferred_computes_at_creation() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst a = createDeferred(() => { setN(1); return 1; });"
        ),
        ["setN(1)"]
    );
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst a = createDeferred(function () { setN(2); return n(); });"
        ),
        ["setN(2)"]
    );
    // With options (a `lazy` one runs when read; any other is not proven to complete), by
    // name, in a function nothing calls, after a write that throws first.
    none(
        "const [n, setN] = createSignal(0);\nconst a = createDeferred(() => { setN(1); return 1; }, { lazy: true });",
    );
    none(
        "const [n, setN] = createSignal(0);\nconst a = createDeferred(() => { setN(1); return 1; }, { name: \"d\" });",
    );
    none(
        "const [n, setN] = createSignal(0);\nconst f = () => { setN(1); return 1; };\nconst a = createDeferred(f);",
    );
    none(
        "const [n, setN] = createSignal(0);\nfunction later() { return createDeferred(() => { setN(1); return 1; }); }",
    );
}

#[test]
fn compute_function_by_name_is_silent() {
    none(
        "const [n, setN] = createSignal(0);\nfunction compute() { setN(1); return n(); }\nconst m = createMemo(compute);\nconst step = () => { setN(2); return 1; };\ncreateEffect(step, (v) => {});",
    );
}

#[test]
fn component_setup() {
    assert_eq!(
        found(
            "function Counter() {\n  const [n, setN] = createSignal(0);\n  setN(1);\n  return <div>{n()}</div>;\n}\nconst Arrow = () => { const [s, setS] = createStore({ a: 1 }); setS('a', 2); return <p />; };\nfunction App() { return <><Counter /><Arrow /></>; }\nconst root = <App />;"
        ),
        // `Counter`'s setup throws first (its write): `Arrow` is never created until it is
        // fixed (#105 review: an earlier component element may complete abruptly).
        ["setN(1)"]
    );
    assert_eq!(
        found(
            "const Arrow = () => { const [s, setS] = createStore({ a: 1 }); setS('a', 2); return <p />; };\nfunction App() { return <><Arrow /></>; }\nconst root = <App />;"
        ),
        ["setS('a', 2)"]
    );
    // Given children: the closing tag is part of the element, no use that hands `C` on. Also
    // exported, silent: F1 follows no tag of an exported component (its setup may throw where
    // the module's own tag runs it, so the module is not proven to load either: ruling RC's
    // `exported_components`).
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nfunction C(props) { setN(1); return <p>{props.children}</p>; }\nconst root = <div><C>x</C></div>;"
        ),
        ["setN(1)"]
    );
    none(
        "const [n, setN] = createSignal(0);\nfunction C(props) { setN(1); return <p>{props.children}</p>; }\nconst root = <div><C>x</C></div>;\nexport { C };",
    );
    let source = format!(
        "{IMPORTS}function C() {{ const [s, setS] = createStore({{ a: 1 }}); setS('a', 2); return <p />; }}\nconst root = <C />;"
    );
    assert!(
        check(RULE, &source)[0]
            .message
            .starts_with("The store setter `setS` is called during component setup")
    );
}

#[test]
fn optimistic_setters_are_silent() {
    none(
        "const [n, setN] = createOptimistic(0);\nconst a = createMemo(() => { setN(1); return n(); });\nconst [s, setS] = createOptimisticStore({ a: 0 });\nconst b = createMemo(() => { setS('a', 1); return 1; });",
    );
}

#[test]
fn owned_write_options() {
    for options in [
        "{ ownedWrite: true }",
        "{ 'ownedWrite': !0 }",
        "{ ['ownedWrite']: true }",
        "{ [key]: true }",
        "{ ownedWrite }",
        "{ ownedWrite() { return true; } }",
        "{ get ownedWrite() { return true; } }",
        "{ __proto__: base }",
        "{ ...base }",
        "props.options",
        "o",
    ] {
        none(&format!(
            "const o = {{ name: 'n' }};\nfunction C(props) {{ const [n, setN] = createSignal(0, {options}); const m = createMemo(() => {{ setN(1); return n(); }}); return <div />; }}"
        ));
    }
    // Derived form: another setter.
    none(
        "const [n, setN] = createSignal(() => 1, { name: 'n' });\nconst m = createMemo(() => { setN(1); return n(); });",
    );
    // Its first argument may be a function.
    none(
        "const v = 0;\nconst [n, setN] = createSignal(v);\nconst m = createMemo(() => { setN(1); return n(); });",
    );
    // #105 round 4: a primitive called with options is not proven to return (Solid reads them,
    // and what they inherit), so nothing after it on the chain is reported, whatever they say.
    none(
        "const [n, setN] = createSignal(0, { ownedWrite: false, name: 'n', equals: (a, b) => a === b });\nconst x = createMemo(() => { setN(1); return n(); });",
    );
    // A plain `createStore` never reads `ownedWrite`, and its setter guards before it calls
    // anything (`storeSetter`'s `devGuardStoreSetterWrite`): the write throws in the memo
    // (eslint-plugin-solid's invalid #8, twins `wpc-008`, `wpc-path`).
    assert_eq!(
        found(
            "const [s, setS] = createStore({ a: 0 }, { ownedWrite: true });\nconst x = createMemo(() => { setS('a', 1); return 1; });",
        ),
        ["setS('a', 1)"]
    );
    // Not where the options may run code or hold what a store reads otherwise: a getter, a
    // spread, a `name` (development may convert it), a derived store (its computation reads
    // `ownedWrite`), an optimistic store.
    for create in [
        "createStore({ a: 0 }, { get ownedWrite() { return true; } })",
        "createStore({ a: 0 }, { ...base })",
        "createStore({ a: 0 }, { ownedWrite: true, name: 'n' })",
        "createStore({ a: 0 }, opts)",
    ] {
        none(&format!(
            "const [s, setS] = {create};\nconst x = createMemo(() => {{ setS((d) => {{ d.a = 1; }}); return 1; }});"
        ));
    }
    // An absent option reads `Object.prototype`'s: not where the module may have written it.
    none(
        "Object.prototype.shallow = 1;\nconst [s, setS] = createStore({ a: 0 }, { ownedWrite: true });\nconst x = createMemo(() => { setS((d) => { d.a = 1; }); return 1; });",
    );
}

/// Only a write in the scope's own body is reached there for sure (`Reach::Yes`): anything a
/// nested function or a helper runs is unknown to the call-graph facts.
#[test]
fn nested_functions_and_helpers_are_silent() {
    none(
        "const [n, setN] = createSignal(0);\nfunction reset() { setN(0); }\nfunction C() {\n  untrack(() => setN(1));\n  (() => setN(2))();\n  [1, 2].forEach((i) => setN(i));\n  reset();\n  runWithOwner(null, () => setN(4));\n  return <div />;\n}\nconst root = <C />;\nconst m = createMemo(() => { reset(); untrack(() => setN(5)); return n(); });",
    );
}

#[test]
fn later_or_unknown_functions_are_silent() {
    none(
        "const [n, setN] = createSignal(0);\nfunction C(props) {\n  onSettled(() => setN(1));\n  onCleanup(() => setN(2));\n  createTrackedEffect(() => setN(3));\n  setTimeout(() => setN(4));\n  queueMicrotask(() => setN(5));\n  Promise.resolve().then(() => setN(6));\n  props.items.forEach(() => setN(7));\n  createRoot(() => setN(8));\n  const handler = () => setN(9);\n  return <button onClick={() => setN(10)} ref={(el) => setN(11)} onInput={handler}>{() => setN(12)}</button>;\n}\nconst root = <C />;",
    );
}

/// An `async` compute function's code after its first `await`, a generator's, an `async`
/// component's: silent. Its synchronous prefix is reported (review 3 of lane B, F3:
/// [`owner_callbacks_and_async_prefixes_review3_f3`]).
#[test]
fn async_and_generator_scopes_are_silent() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst m = createMemo(async () => { setN(1); await 0; setN(2); });\nconst g = createMemo(function* () { setN(3); });\nasync function C() { setN(4); return <div />; }\nconst root = <C />;",
        ),
        ["setN(1)"]
    );
}

#[test]
fn jsx_is_deferred() {
    none(
        "const [n, setN] = createSignal(0);\nfunction C() { return <div title={setN(1)}>{setN(2)}<Child value={setN(3)} /></div>; }\nconst root = <C />;\nconst m = createMemo(() => <p>{setN(4)}</p>);",
    );
    // A scope written inside JSX is still a scope, but a native element's expression container
    // is where `executes` (fact F1) defers: a recall loss from its entry list (a render site in
    // a native expression container), not a false report.
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst root = <div>{createMemo(() => { setN(1); return 1; })()}</div>;"
        ),
        Vec::<String>::new()
    );
}

#[test]
fn class_members_are_silent() {
    none(
        "const [n, setN] = createSignal(0);\nfunction C() { class A { x = setN(1); static { setN(2); } m() { setN(3); } } return <div />; }\nconst root = <C />;",
    );
}

#[test]
fn not_a_setter() {
    none(
        "function C(props, setP) { props.setN(1); setP(1); const pair = createSignal(0); pair[1](2); const [n, setN] = createSignal(0); const set = setN; set(3); return <div />; }\nconst root = <C />;",
    );
    // Shadowed.
    none(
        "const [n, setN] = createSignal(0);\nconst m = createMemo(() => { const setN = (v) => v; setN(1); return 1; });",
    );
    // Not Solid's.
    assert_none(
        RULE,
        "import { createSignal, createMemo } from 'my-signals';\nconst [n, setN] = createSignal(0);\nconst m = createMemo(() => { setN(1); return 1; });",
    );
    // A namespace import is Solid's.
    let source = "import * as S from 'solid-js';\nconst [n, setN] = S.createSignal(0);\nconst m = S.createMemo(() => { setN(1); return n(); });";
    assert_eq!(spans(source, &check(RULE, source)), ["setN(1)"]);
    // A `let` tuple or a reassigned setter.
    none("let [n, setN] = createSignal(0);\nconst m = createMemo(() => { setN(1); return 1; });");
}

#[test]
fn opaque_module_is_silent() {
    none(
        "const [n, setN] = createSignal(0);\nconst m = createMemo(() => { setN(1); eval('x'); return 1; });",
    );
}

#[test]
fn server_only_code_is_silent() {
    none(
        "const [n, setN] = createSignal(0);\nasync function load() { 'use server'; const m = createMemo(() => { setN(1); return 1; }); }",
    );
}

/// Review of the PR (finding 1a): a component-shaped function written anywhere but as a
/// binding rendered by its tag may be called from a handler, with no owner: its writes never
/// throw. Each was reported.
#[test]
fn anonymous_component_shapes_are_silent() {
    for body in [
        "const [open, setOpen] = createSignal(false);\nconst actions = { show: () => { setOpen(true); return <div /> } };\nexport function App() { return <button onClick={() => actions.show()}>x</button>; }",
        "export function useOpener() { const [o, setO] = createSignal(false); return [o, () => { setO(true); return <div /> }] as const; }",
        "const [n, setN] = createSignal(0);\nclass Btn { constructor(public f: () => unknown) {} }\nconst b = new Btn(() => { setN(1); return <div /> });\nexport function App() { return <button onClick={() => b.f()}>{n()}</button>; }",
        "const [n, setN] = createSignal(0);\nconst handler = n() > 0 ? () => { setN(0); return <span/> } : () => null;\nexport function App() { return <button onClick={() => handler()}>{n()}</button>; }",
        "const [n, setN] = createSignal(0);\nconst Panels = { Info: () => <div />, Reset: () => { setN(0); return null as any; } };\nexport function App() { return <button onClick={() => Panels.Reset()}>x</button>; }",
        "const [n, setN] = createSignal(0);\nexport const views = [() => { setN(1); return <p />; }];",
        "const [n, setN] = createSignal(0);\nexport default () => { setN(1); return <p />; };",
        "const [n, setN] = createSignal(0);\nconst A = Wrap(() => { setN(2); return <p />; });",
        "const [n, setN] = createSignal(0);\nconst routes = [{ path: '/', component: () => { return <div>{n()}</div>; } }];\nconst Panels = { Info: () => <div />, Reset: () => { setN(0); return null as any; } };\nexport function App() { return <button onClick={() => Panels.Reset()}>{routes.length}</button>; }",
    ] {
        none(body);
    }
}

/// Review of the PR (finding 1b): a type reference is no use; a function only called by name
/// is no component.
#[test]
fn type_references_do_not_make_a_component() {
    none(
        "const [toasts, setToasts] = createSignal<string[]>([]);\nfunction Toast(msg: string) { setToasts([...toasts(), msg]); return <div>{msg}</div>; }\ntype T = ReturnType<typeof Toast>;\nexport function App() { return <button onClick={() => Toast(\"x\")}>x</button>; }",
    );
}

/// Review of the PR (finding 3) and its neighbours: a component that is passed on, rendered
/// through an alias or also called directly may run outside `createComponent`. (An exported
/// one is set up by an importer's `createComponent`: ruling RC, `exported_components`.)
#[test]
fn components_that_escape_or_are_called_are_silent() {
    for body in [
        "const [n, setN] = createSignal(0);\nfunction A() { setN(1); return <p />; }\nconst root = <A />;\nexport function open() { return A(); }",
        "const [n, setN] = createSignal(0);\nfunction B() { setN(2); return <p />; }\nconst root = <B />;\nrender(B);",
        "const [n, setN] = createSignal(0);\nfunction D() { setN(3); return <p />; }\nconst E = D;\nconst root = <E />;",
        "const [n, setN] = createSignal(0);\nlet F = () => { setN(4); return <p />; };\nconst root = <F />;",
        "const [n, setN] = createSignal(0);\nfunction G() { setN(5); return <p />; }\nconst root = <Dynamic component={G} />;",
    ] {
        none(body);
    }
}

/// Review of the PR (finding 2): a write guarded by `isServer` runs only on the server, whose
/// build never throws this error. Since #105 the mode facts decide it (`CheckCx::reach`), not a
/// mention of `isServer` in the module: a write the client build never runs, or that the facts
/// do not prove runs there (`solid-js/web`'s `isServer`, which they do not bind, an unattested
/// `import.meta.env.SSR`), is silent.
#[test]
fn server_guards_silence_the_module() {
    for body in [
        "import { isServer } from \"@solidjs/web\";\nfunction App() { const [d, setD] = createSignal(0); if (isServer) { setD(1); } return <div>{d()}</div>; }\nconst root = <App />;",
        "import { isServer } from \"solid-js/web\";\nfunction App() { const [d, setD] = createSignal(0); if (isServer) setD(1); return <div>{d()}</div>; }\nconst root = <App />;",
        "import { isServer } from \"solid-js/web\";\nfunction App() { const [d, setD] = createSignal(0); if (!isServer) setD(1); return <div>{d()}</div>; }\nconst root = <App />;",
        "import { isServer } from \"@solidjs/web\";\nfunction App() { const [d, setD] = createSignal(0); if (!isServer) return <div>{d()}</div>; setD(1); return <div>{d()}</div>; }\nconst root = <App />;",
        "import { isServer } from \"@solidjs/web\";\nfunction App() { const [d, setD] = createSignal(0); isServer && setD(1); const x = isServer ? setD(2) : 0; return <div>{d()}</div>; }\nconst root = <App />;",
        "import * as web from \"@solidjs/web\";\nconst [d, setD] = createSignal(0);\nconst m = web.isServer ? createMemo(() => { setD(1); return 1; }) : null;",
        "const [d, setD] = createSignal(0);\nconst m = import.meta.env.SSR ? createMemo(() => { setD(1); return 1; }) : null;",
        "const [d, setD] = createSignal(0);\nconst m = !import.meta.env.SSR ? createMemo(() => { setD(1); return 1; }) : null;",
        "const [d, setD] = createSignal(0);\nconst m = createMemo(() => { if (!import.meta.env.SSR) setD(1); return 1; });",
        // An `isServer` the host does not prove is `@solidjs/web`'s (no module summaries).
        "import { isServer } from \"./env\";\nconst [d, setD] = createSignal(0);\nconst m = createMemo(() => { if (isServer) setD(1); return 1; });",
        "import { isServer } from \"./env\";\nconst [d, setD] = createSignal(0);\nconst m = createMemo(() => { if (!isServer) setD(1); return 1; });",
    ] {
        none(body);
    }
}

/// #105: a write the client build runs is reported in a module that mentions `isServer` too:
/// unconditionally (solid-start's `client-only/_component.tsx`, rendered here), in the client
/// branch, after the server's early return, under `@solidjs/web`'s namespace.
#[test]
fn client_writes_in_a_module_with_server_paths_are_reported() {
    // One component per module: an earlier one's write throws first (#105 review).
    let header = "import { isServer } from \"@solidjs/web\";\nimport * as web from \"@solidjs/web\";\nconst [d, setD] = createSignal(0);\n";
    for (component, expected) in [
        (
            "function C() { setD(1); return <p>{isServer ? \"server\" : \"client\"}</p>; }",
            &["setD(1)"][..],
        ),
        (
            "function C() { if (!isServer) setD(2); if (isServer) setD(3); return <p />; }",
            &["setD(2)"],
        ),
        (
            "function C() { if (isServer) return <p />; setD(4); return <p />; }",
            &["setD(4)"],
        ),
        (
            "function C() { if (!web.isServer) setD(5); else setD(6); return <p />; }",
            &["setD(5)"],
        ),
    ] {
        assert_eq!(
            found(&format!(
                "{header}{component}\nconst root = <div><C /></div>;"
            )),
            expected
        );
    }
    assert_eq!(
        found(&format!(
            "{header}const a = createMemo(() => {{ isServer || setD(7); return 1; }});"
        )),
        ["setD(7)"]
    );
}

/// #105 and C3 (a): a scope created only where the client build never runs (a site under a
/// server guard, a helper only the server calls) is silent; one created on the client's side
/// is reported. A site the facts do not decide (runtime data, the environment) creates
/// nothing for sure in the client build: silent.
#[test]
fn scopes_created_on_one_side() {
    assert_eq!(
        found(
            "import { isServer } from \"@solidjs/web\";\nconst [d, setD] = createSignal(0);\nfunction ServerRow() { setD(1); return <i />; }\nfunction ClientRow() { setD(2); return <b />; }\nfunction serverMemo() { return createMemo(() => { setD(3); return 1; }); }\nfunction clientMemo() { return createMemo(() => { setD(4); return 1; }); }\nfunction DataRow() { setD(5); return <i />; }\nfunction EnvRow() { setD(6); return <i />; }\nif (isServer) serverMemo(); else clientMemo();\nconst root = <div>{isServer ? <ServerRow /> : <ClientRow />}{d() ? <DataRow /> : null}{import.meta.env.SSR ? null : <EnvRow />}</div>;"
        ),
        // `clientMemo()` is a direct call the client build runs (F1-D): its memo computes at
        // creation. `<ClientRow />` is a render site in the first insert container of the
        // client build's template, which runs it (fact M6, P4). `<DataRow />` and `<EnvRow />`
        // are in dynamic containers (a call, a member read): not proven.
        ["setD(2)", "setD(4)"]
    );
    // A helper a server-only helper calls, through a chain.
    none(
        "import { isServer } from \"@solidjs/web\";\nconst [d, setD] = createSignal(0);\nfunction Leaf() { setD(1); return <i />; }\nfunction chain() { return <div><Leaf /></div>; }\nconst v = isServer ? chain() : null;",
    );
}

/// The rule under `render` (a DOM compile's otherwise), with the host's module summaries
/// answering `imported`.
fn hosted(
    body: &str,
    render: &solid_semantic::host::RenderConfig,
    imported: &dyn Fn(&str, &str) -> Option<solid_semantic::values::Exported>,
) -> Vec<String> {
    use solid_kernel::Severity;
    use solid_semantic::AnalysisOptions;
    use solid_semantic::host::{AskImport, Host};
    let source = format!("{IMPORTS}{body}");
    let allocator = oxc_allocator::Allocator::default();
    let module =
        solid_syntax::parse_source(&allocator, &source, solid_kernel::SourceType::tsx()).unwrap();
    let options = AnalysisOptions {
        host: Host {
            render,
            ask_import: Some(AskImport(imported)),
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
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    spans(&source, &diagnostics)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// #105: the build the rule judges is the client's. A module the host does not prove that build
/// loads is silent: the server build's (an SSR compile, a project on Node), a test runner's
/// (Vitest's `environment: "node"` loads Solid's server entries; and its module reads no
/// attested flag either), a universal renderer's, conditions that pick different entries, and a
/// host that does not say.
#[test]
fn modules_the_client_build_may_not_load_are_silent() {
    let source = format!(
        "{IMPORTS}const [n, setN] = createSignal(0);\nconst a = createMemo(() => {{ setN(1); return 1; }});"
    );
    assert_eq!(spans(&source, &check(RULE, &source)), ["setN(1)"]);
    for build in [
        Ok(Build::Server),
        Err(Unbuilt::TestRunner),
        Err(Unbuilt::Universal),
        Err(Unbuilt::Conditions),
        Err(Unbuilt::ServerOutput),
        Err(Unbuilt::ServerRender),
        Err(Unbuilt::Unstated),
    ] {
        let render = RenderConfig {
            build,
            ..dom_render()
        };
        let found = check_under(RULE, &source, false, SourceType::tsx(), &render);
        assert!(found.is_empty(), "{build:?}: {found:#?}");
    }
    let found = check_hosted(RULE, &source, false, SourceType::tsx(), &client(), true);
    assert!(found.is_empty(), "a test runner's module: {found:#?}");
}

/// #105 and C3 (b): `import.meta.env.SSR` folds where the host attests Vite
/// (`RenderConfig::vite_env`), `DEV`/`PROD` where it also knows `dev`; an `isServer` the host
/// proves re-exports `@solidjs/web`'s (`Exported::IsServer`) folds as the import itself. A
/// production build's `DEV`/`PROD` are not the development build's: nothing is reported in a
/// module that reads `import.meta` under `dev: false`.
#[test]
fn attested_flags_decide_the_write() {
    use solid_semantic::host::Known;
    use solid_semantic::values::Exported;
    let nothing = |_: &str, _: &str| None;
    let vite = |dev: Known<bool>| solid_semantic::host::RenderConfig {
        vite_env: Known::Known(true),
        dev,
        ..client()
    };
    let flags = "const [d, setD] = createSignal(0);\nconst a = createMemo(() => { if (!import.meta.env.SSR) setD(1); return 1; });\nconst b = createMemo(() => { if (import.meta.env.SSR) setD(2); return 1; });\nconst c = createMemo(() => { if (import.meta.env.DEV) setD(3); return 1; });\nconst e = createMemo(() => { if (import.meta.env.PROD) setD(4); return 1; });\nconst f = createMemo(() => { setD(5); return 1; });";
    assert_eq!(hosted(flags, &client(), &nothing), ["setD(5)"]);
    assert_eq!(
        hosted(flags, &vite(Known::Unknown), &nothing),
        ["setD(1)", "setD(5)"]
    );
    assert_eq!(
        hosted(flags, &vite(Known::Known(true)), &nothing),
        ["setD(1)", "setD(3)", "setD(5)"]
    );
    assert!(hosted(flags, &vite(Known::Known(false)), &nothing).is_empty());
    // A re-exported `isServer`, proven by the host, and the same import unproven.
    let reexport = |source: &str, name: &str| {
        (source == "./env" && name == "isServer").then_some(Exported::IsServer)
    };
    let body = "import { isServer } from \"./env\";\nconst [d, setD] = createSignal(0);\nconst a = createMemo(() => { if (!isServer) setD(1); return 1; });\nconst b = createMemo(() => { if (isServer) setD(2); return 1; });\nfunction Row() { setD(3); return <i />; }\nconst v = isServer ? <Row /> : null;";
    assert_eq!(hosted(body, &client(), &reexport), ["setD(1)"]);
    assert!(hosted(body, &client(), &nothing).is_empty());
}

/// Review of the PR: the remaining reproducers (a ref helper, a `switch` before an `await`, an
/// effect half and the other later scopes).
#[test]
fn review_reproducers() {
    none(
        "export function App() {\n  const [el, setEl] = createSignal<HTMLElement>();\n  function bind() { setEl(undefined); return (e: HTMLElement) => {}; }\n  return <div ref={bind()} />;\n}",
    );
    none(
        "export function App(props: { mode: number }) {\n  const [n, setN] = createSignal(0);\n  async function load() { switch (props.mode) { case 1: await Promise.resolve(); } setN(1); }\n  const go = () => { load(); };\n  return <button onClick={go}>{n()}</button>;\n}",
    );
    none(
        "export function App() {\n  const [n, setN] = createSignal(0);\n  const owner = getOwner();\n  createEffect(() => n(), (v) => { setN(v + 1); untrack(() => setN(2)); });\n  onSettled(() => setN(3));\n  createTrackedEffect(() => setN(4));\n  onCleanup(() => setN(5));\n  queueMicrotask(() => runWithOwner(owner, () => setN(6)));\n  return <div>{n()}</div>;\n}",
    );
    // `q.jsx`: an `ownedWrite` signal is allowed; options through a `const` are not proven.
    let source = "import { createSignal, createMemo } from \"solid-js\";\nconst [n, setN] = createSignal(0, { ownedWrite: true });\nconst opts = { name: \"x\" };\nconst [m, setM] = createSignal(0, opts);\nexport const x = createMemo(() => { setN(1); setM(2); return n(); });";
    assert!(check_under(RULE, source, false, SourceType::jsx(), &client()).is_empty());
}

/// Merge gate B1: Solid 2.0.4's guard stands down while an owner is disposed (`disposalDepth`:
/// `onCleanup` callbacks and effect-returned cleanups), so a scope created there writes freely.
/// Each reproducer ran under the development build without a throw, and each was reported.
#[test]
fn merge_gate_scopes_created_during_disposal_are_silent() {
    for (name, body) in [
        // p41: a farewell component rendered from a cleanup.
        (
            "p41",
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nfunction Panel() { onCleanup(() => document.body.append(<Bye />)); return <div />; }\nconst root = <Panel />;",
        ),
        // p93: rendered by `render` from a cleanup.
        (
            "p93",
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nfunction Panel() { onCleanup(() => render(() => <Bye />, el)); return <div />; }\nconst root = <Panel />;",
        ),
        // p26: a cleanup at the root.
        (
            "p26",
            "const [n, setN] = createSignal(0);\nfunction Foo() { setN(1); return <p />; }\nonCleanup(() => document.body.append(<Foo />));",
        ),
        // p40: a memo created in a cleanup.
        (
            "p40",
            "const [n, setN] = createSignal(0);\nonCleanup(() => { const m = createMemo(() => { setN(1); return 1; }); m(); });",
        ),
        // xm: an exported hook another module may call from its own `onCleanup`.
        (
            "xm",
            "export function useFlag() { const [n, setN] = createSignal(0); return createMemo(() => { setN(1); return 1; }); }",
        ),
        // The same through a namespace or an alias of `onCleanup`.
        (
            "namespace",
            "import * as S from 'solid-js';\nconst [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nconst root = <Bye />;\nS.onCleanup(() => {});",
        ),
        (
            "alias",
            "import { onCleanup as atEnd } from 'solid-js';\nconst [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nconst root = <Bye />;\natEnd(() => {});",
        ),
        // An effect's returned cleanup runs at disposal too.
        (
            "effect cleanup",
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nfunction Panel() { createEffect(() => n(), () => { return () => document.body.append(<Bye />); }); return <div />; }\nconst root = <Panel />;",
        ),
        // A non-exported component rendered by an exported one (another module's cleanup may
        // render that), or by a function that escapes.
        (
            "exported parent",
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nexport function Farewell() { return <Bye />; }",
        ),
        (
            "escaping caller",
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nconst farewell = () => <Bye />;\nregister(farewell);",
        ),
        // A memo in a non-exported function an exported one calls.
        (
            "exported caller",
            "function setup() { const [n, setN] = createSignal(0); createMemo(() => { setN(1); return 1; }); }\nexport function useIt() { setup(); }",
        ),
        // A component declared inside an exported function.
        (
            "exported enclosing",
            "export function make() { const [n, setN] = createSignal(0); function Bye() { setN(1); return <p />; } return <Bye />; }",
        ),
    ] {
        let source = format!("{IMPORTS}{body}");
        let found = check(RULE, &source);
        assert!(found.is_empty(), "{name}: {source}\n{found:#?}");
    }
    // Still reported: nothing outside the module can create the scope, and no cleanup is
    // registered here.
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nfunction App() { return <Bye />; }\nconst m = createMemo(() => { setN(2); return 1; });\nconst root = <App />;"
        ),
        ["setN(1)", "setN(2)"]
    );
}

/// Merge gate round 2, B4: a tag or a memo written in the props or children of a component
/// other than Solid's own control flow is a getter that component may read in its cleanup
/// (`onCleanup(() => document.body.append(props.children))`), where the guard stands down.
/// Each reproducer ran under the development build without a throw, and each was reported.
#[test]
fn merge_gate_scopes_in_foreign_component_props_are_silent() {
    let lib = "import { Wrapper, Wrapper2, register } from './lib';\nconst [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <i />; }\n";
    for (name, body) in [
        // n8: a child of an imported component.
        (
            "n8",
            "function App() { return <Wrapper><Bye /></Wrapper>; }\nconst root = <App />;",
        ),
        // n8b: a JSX-valued prop.
        (
            "n8b",
            "function App() { return <Wrapper2 farewell={<Bye />} />; }\nconst root = <App />;",
        ),
        // n8c: a memo created in a child.
        (
            "n8c",
            "function App() { return <Wrapper>{createMemo(() => { setN(1); return 'x'; })()}</Wrapper>; }\nconst root = <App />;",
        ),
        // n8d: a local component that hands its children to a foreign registration.
        (
            "n8d",
            "function Wrap(props) { register(() => document.body.append(props.children)); return null; }\nfunction App() { return <Wrap><Bye /></Wrap>; }\nconst root = <App />;",
        ),
        // Close variants: nested in a native element or in Solid's control flow inside the
        // foreign component, a member tag, a module-level tag, a helper called in a child.
        (
            "native inside",
            "function App() { return <Wrapper><div><Bye /></div></Wrapper>; }\nconst root = <App />;",
        ),
        (
            "Show inside",
            "import { Show } from 'solid-js';\nfunction App() { return <Wrapper><Show when={n()}><Bye /></Show></Wrapper>; }\nconst root = <App />;",
        ),
        (
            "inside Show",
            "import { Show } from 'solid-js';\nfunction App() { return <Show when={n()}><Wrapper><Bye /></Wrapper></Show>; }\nconst root = <App />;",
        ),
        (
            "member tag",
            "import * as UI from './ui';\nfunction App() { return <UI.Card><Bye /></UI.Card>; }\nconst root = <App />;",
        ),
        ("module level", "const root = <Wrapper><Bye /></Wrapper>;"),
        (
            "helper in a child",
            "function make() { return <Bye />; }\nfunction App() { return <Wrapper>{make()}</Wrapper>; }\nconst root = <App />;",
        ),
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        let found = check(RULE, &source);
        assert!(found.is_empty(), "{name}: {source}\n{found:#?}");
    }
    // Still reported: a native element's children are created in place (c1). Solid's own
    // `Show` and `Switch` (with its direct `Match` children) read theirs in their eager memos,
    // never in a cleanup (n8f), but whether they render them is runtime data to the mode facts
    // (a component element's children), which may be the build's own (#105): silent.
    for (body, reported) in [
        (
            "function App() { return <div><Bye /></div>; }\nconst root = <App />;",
            1,
        ),
        (
            "import { Show } from 'solid-js';\nfunction App() { return <div><Show when={n()} fallback={<b />}><Bye /></Show></div>; }\nconst root = <App />;",
            0,
        ),
        (
            "import { Switch, Match } from '@solidjs/web';\nfunction App() { return <div><Switch><Match when={n()}><Bye /></Match></Switch></div>; }\nconst root = <App />;",
            0,
        ),
        (
            "function App() { return <><Bye /></>; }\nconst root = <App />;",
            1,
        ),
        // Silent: a recall loss from `executes`' entry list (fact F1), the memo written in a
        // native element's expression container.
        (
            "function App() { return <div>{createMemo(() => { setN(2); return 'x'; })()}</div>; }\nconst root = <App />;",
            0,
        ),
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        assert_eq!(
            spans(&source, &check(RULE, &source)).len(),
            reported,
            "{body}"
        );
    }
}

/// Merge gate round 3, B5: `For` reads `each`, `children` and `fallback` only when its list is
/// first called, and `Match` hands its props to whoever holds it (only `Switch` reads them in a
/// memo): a foreign cleanup can be the first reader. Each ran under the development build
/// without a throw, and each was reported.
#[test]
fn merge_gate_for_and_stray_match_are_foreign() {
    let lib = "import { Wrapper, register } from './lib';\nimport { For, Match } from 'solid-js';\nconst [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <i />; }\n";
    for (name, body) in [
        (
            "b1",
            "function App() { const list = <For each={[]} fallback={<Bye />}>{(x) => x}</For>; return <Wrapper>{list}</Wrapper>; }\nconst root = <App />;",
        ),
        (
            "b2",
            "function App() { const m = <Match when={true}><Bye /></Match>; return <Wrapper>{m}</Wrapper>; }\nconst root = <App />;",
        ),
        (
            "b9",
            "function List() { return <For each={[]} fallback={<Bye />}>{(x) => x}</For>; }\nfunction App() { const l = <List />; return <Wrapper>{l}</Wrapper>; }\nconst root = <App />;",
        ),
        (
            "e3",
            "function List() { return <For each={[]} fallback={<Bye />}>{(x) => x}</For>; }\nconst v = <List />;\nregister(() => document.body.append(v()));",
        ),
        (
            "For fallback",
            "function App() { return <For each={[1]} fallback={<Bye />}>{() => null}</For>; }\nconst root = <App />;",
        ),
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        let found = check(RULE, &source);
        assert!(found.is_empty(), "{name}: {source}\n{found:#?}");
    }
}

/// Merge gate 4, B6: a `Match` inside `{…}` among a `Switch`'s children may hand its props to
/// what the expression calls or stores; a foreign cleanup then reads them, without a throw.
/// A `Match` element written among the children (or a fragment's there) stays trusted, but
/// whether it renders them is runtime data to the mode facts (#105): silent too.
#[test]
fn merge_gate_match_in_switch_expressions_is_foreign() {
    let lib = "import { wrap, register } from './lib';\nimport { Switch, Match } from 'solid-js';\nconst [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <i />; }\n";
    for (name, body) in [
        (
            "n1",
            "function App() { return <Switch>{wrap(<Match when={false}><Bye /></Match>)}</Switch>; }\nconst root = <App />;",
        ),
        (
            "n3b",
            "let saved;\nregister(() => saved.children);\nfunction App() { return <Switch>{(saved = <Match when={false}><Bye /></Match>)}</Switch>; }\nconst root = <App />;",
        ),
        (
            "n31",
            "function App() { return <Switch><>{wrap(<Match when={false}><Bye /></Match>)}</></Switch>; }\nconst root = <App />;",
        ),
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        let found = check(RULE, &source);
        assert!(found.is_empty(), "{name}: {source}\n{found:#?}");
    }
    for body in [
        "function App() { return <div><Switch><><Match when={true}><Bye /></Match></></Switch></div>; }\nconst root = <App />;",
        "function App() { return <div><Switch><Match when={false}>a</Match><><Match when={true}><Bye /></Match></></Switch></div>; }\nconst root = <App />;",
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        assert_eq!(spans(&source, &check(RULE, &source)).len(), 0, "{body}");
    }
}

/// Merge gate B3: `createComponent` always passes props (`props || {}`), so a component's
/// parameter default never runs. A compute function's does (`prev` is `undefined` at first),
/// but whether a default runs is runtime data to the mode facts (#105): silent too.
#[test]
fn merge_gate_component_parameter_defaults_never_run() {
    none(
        "const [n, setN] = createSignal(0);\nfunction Foo(props = (setN(1), {})) { return <p />; }\nconst root = <Foo />;\nconst m = createMemo((prev = (setN(2), 0)) => prev);",
    );
}

/// The rule's own work (`solid_kernel::work`, counted, never timed: the parse and the facts
/// outside the count) on `input` at `n`, `2n` and `4n` writes grows linearly, each write
/// reported.
fn assert_linear(name: &str, input: impl Fn(usize) -> String, n: usize) {
    support::scaling::assert_linear(
        name,
        n,
        |count| {
            let source = format!("{IMPORTS}{}", input(count));
            let render: &'static RenderConfig = Box::leak(Box::new(client()));
            let analyzed = Analyzed::new(
                source,
                solid_kernel::SourceType::jsx(),
                solid_semantic::AnalysisOptions {
                    host: solid_semantic::host::Host {
                        render,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
            (analyzed, count)
        },
        |(analyzed, count)| assert_eq!(analyzed.run(RULE).len(), *count),
    );
}

/// Merge gate B2: the JSX containment test scanned every JSX element per write (8k: +29 ms,
/// 16k: +117, 32k: +369 in release). The rule's own cost now grows linearly.
#[test]
fn merge_gate_many_writes_and_jsx_are_linear() {
    assert_linear(
        "many writes beside many JSX elements",
        |count| {
            // One write per memo (an earlier write in the same scope throws first), each
            // beside JSX.
            let mut body = String::from("function C() {\nconst [n, setN] = createSignal(0);\n");
            for index in 0..count {
                body.push_str(&format!(
                    "createMemo(() => {{ setN({index}); return <div>{{n()}}</div>; }});\n"
                ));
            }
            body.push_str("return <p />;\n}\nconst root = <C />;");
            body
        },
        1_000,
    );
}

/// Whether a scope is created only here is decided once per scope: one component rendered by
/// many tags and holding many writes stays linear.
#[test]
fn many_tags_and_writes_of_one_component_are_linear() {
    assert_linear(
        "one component, many tags and writes",
        |count| {
            // One write per memo of the component (an earlier write in the same scope throws
            // first).
            let mut body = String::from("const [n, setN] = createSignal(0);\nfunction Foo() {\n");
            for index in 0..count {
                body.push_str(&format!(
                    "createMemo(() => {{ setN({index}); return 1; }});\n"
                ));
            }
            body.push_str("return <p />;\n}\nconst root = <>");
            for _ in 0..count {
                body.push_str("<Foo />");
            }
            body.push_str("</>;");
            body
        },
        1_000,
    );
}

/// Merge gate 5, B7: a `Show`'s, a `Switch`'s or a fragment `{…}`'s value is a memo's accessor.
/// Not held by a native element, it may reach another module, whose cleanup reads it while a
/// root is disposed in a flush (a foreign memo calling a disposer): the memo recomputes with the
/// guard down and the write runs without a throw (h2, h4, h13, h16, h20). Held by a native
/// element's `insert`, nothing else can read it (k1, k2, p10, which throw), but whether the flow
/// renders its children is runtime data to the mode facts (#105): silent too.
#[test]
fn merge_gate_flow_memos_not_held_by_native_elements_are_foreign() {
    let lib = "import { readerRoot, Kill } from './lib';\nimport { Show, Switch, Match } from 'solid-js';\nconst [n, setN] = createSignal(0);\nconst [on, setOn] = createSignal(false);\nfunction Bye() { setN(1); return <i />; }\n";
    let kill = "const kill = readerRoot(s); return <Kill when={on()} kill={kill} />; }\nconst root = <App />;";
    for (name, body) in [
        ("h2", format!("function App() {{ const s = <Show when={{on()}}><Bye /></Show>; {kill}")),
        ("h4", format!("function App() {{ const s = <Switch><Match when={{on()}}><Bye /></Match></Switch>; {kill}")),
        ("h13", format!("function App() {{ const s = <>{{on() ? <Bye /> : null}}</>; {kill}")),
        ("h20", format!("function Box() {{ return <Show when={{on()}}><Bye /></Show>; }}\nfunction App() {{ const s = <Box />; {kill}")),
        ("p2", format!("function App() {{ const s = <div>{{(<Show when={{on()}}><Bye /></Show>)}}</div>; {kill}")),
        ("h16", "function App() { return <Show when={on()}><Bye /></Show>; }\nconst x = <App />;\nconst kill = readerRoot(x);\nconst k = <Kill when={on()} kill={kill} />;".to_string()),
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        let found = check(RULE, &source);
        assert!(found.is_empty(), "{name}: {source}\n{found:#?}");
    }
    for body in [
        format!(
            "function App() {{ const s = <div><Show when={{on()}}><Bye /></Show></div>; {kill}"
        ),
        format!(
            "function App() {{ const s = <div><Switch><Match when={{on()}}><Bye /></Match></Switch></div>; {kill}"
        ),
        format!(
            "function App() {{ const s = <><div><Show when={{on()}}><Bye /></Show></div></>; {kill}"
        ),
        format!("function App() {{ const s = <div>{{on() ? <Bye /> : null}}</div>; {kill}"),
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        assert_eq!(spans(&source, &check(RULE, &source)).len(), 0, "{body}");
    }
}

/// Merge gate B3 (p85) and the mode facts: a write the client build never runs is silent; so,
/// since #105, is one the facts do not prove runs there (`Run::Runs`): under runtime data, which
/// may be the build's own (an import's flag), or an environment test.
#[test]
fn writes_the_client_build_never_runs_are_silent() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst DEBUG = false;\nconst a = createMemo(() => { return 1; setN(1); });\nconst b = createMemo(() => { if (false) setN(2); return 1; });\nconst c = createMemo(() => { if (DEBUG) setN(3); return 1; });\nconst d = createMemo(() => { if (typeof window === \"undefined\") setN(4); return 1; });\nconst e = createMemo(() => { if (n()) setN(5); return 1; });\nconst f = createMemo(() => { if (import.meta.env.DEV) setN(6); return 1; });\nconst g = createMemo(() => { if (n()) { return 1; } else { throw 0; } setN(7); });\nconst h = createMemo(() => { if (typeof window !== \"undefined\") setN(8); return 1; });\nconst i = createMemo(() => { if (!DEBUG) setN(9); return 1; });"
        ),
        ["setN(8)", "setN(9)"]
    );
}

/// sol-pr76 §1, §3, §6: a write that does run is reported though a dead range is near it: in a
/// `switch` case's test that matches nothing, after a jump a finalizer cancels; a function
/// declared in another case too. A fold through a built-in a program may replace proves
/// nothing (`Why::Builtins`): silent since #105.
#[test]
fn writes_near_dead_code_that_do_run_are_reported() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst a = createMemo(() => { switch (0) { case (setN(1), 1): break; } return 1; });\nconst b = createMemo(() => { if (String(\"\")) setN(2); return 1; });\nconst c = createMemo(() => { if (\" \".trim()) setN(3); return 1; });\nconst d = createMemo(() => { out: { try { return 1; } finally { break out; } } setN(4); return 1; });\nconst e = createMemo(() => { while (true) { try { break; } finally { return 1; } } setN(5); return 1; });\nconst f = createMemo(() => { switch (0) { case 0: break; case (setN(6), 1): break; } return 1; });"
        ),
        // `setN(4)` runs (the finalizer's `break` cancels the `return`), but a `return`, `break`
        // or `continue` before a write is not followed (#105 review): silent.
        ["setN(1)"]
    );
}

/// #105 review (block): `Run::Runs` claims nothing of a call before the write. Anything before
/// the write in the scope, or before the site on the way to it, that is not proven to complete
/// normally in the client build hides it: a server-only assertion (the review's four
/// reproducers), a helper that always throws, a getter, a conversion, an undeclared global, a
/// loop, a `return` the facts do not decide, a binding in its temporal dead zone, an earlier
/// write; a write in a loop or a `catch` clause, or created by a callback nothing proves is
/// called.
#[test]
fn what_may_complete_abruptly_before_the_write_hides_it() {
    let web = "import { isServer } from \"@solidjs/web\";\nconst [d, setD] = createSignal(0);\nfunction assertServer() { if (!isServer) throw new Error(\"server only\"); }\n";
    for body in [
        // The review's reproducers.
        "const App = () => { assertServer(); setD(1); return <p />; };\nconst root = <App />;",
        "function invariant(c, m) { if (!c) throw new Error(m); }\nconst App = () => { invariant(isServer, \"server only\"); setD(1); return <p />; };\nconst root = <App />;",
        "function Row() { setD(1); return <p />; }\nconst App = () => { assertServer(); return <div><Row /></div>; };\nconst root = <App />;",
        "const App = () => { createMemo(() => { assertServer(); setD(1); return 1; }); return <p />; };\nconst root = <App />;",
        "function fail() { throw new Error(\"x\"); }\nconst App = () => { fail(); setD(1); return <p />; };\nconst root = <App />;",
        // Calls not proven: another module's, a method, a recursive helper, an async one.
        "import { check } from \"./check\";\nconst App = () => { check(); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { console.log(1); setD(1); return <p />; };\nconst root = <App />;",
        "function loop(n) { return n ? loop(n - 1) : 0; }\nconst App = () => { loop(1); setD(1); return <p />; };\nconst root = <App />;",
        "async function later() {}\nconst App = () => { later(); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createRenderEffect(() => { assertServer(); }, () => {}); setD(1); return <p />; };\nconst root = <App />;",
        // Getters, conversions, globals, iterators.
        "const o = { get x() { if (!isServer) throw 0; return 1; } };\nconst App = () => { o.x; setD(1); return <p />; };\nconst root = <App />;",
        "const v = { valueOf() { if (!isServer) throw 0; return 1; } };\nconst App = () => { const n = v + 1; setD(1); return <p />; };\nconst root = <App />;",
        "const v = {};\nconst App = () => { `${v}`; setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { const k = process.env.KEY; setD(1); return <p />; };\nconst root = <App />;",
        "const App = (props) => { const { a } = props; setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { const [a] = [1]; setD(1); return <p />; };\nconst root = <App />;",
        // Control: an earlier `return` the facts do not decide, a loop, `try`.
        "const App = () => { if (!import.meta.env.SSR) return <p />; setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { for (;;) { break; } setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { try { assertServer(); } catch { } setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { for (const x of []) setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { try { } catch { setD(1); } return <p />; };\nconst root = <App />;",
        // Temporal dead zones: a hoisted helper that throws, a `const` the module declares
        // after the memo that reads it, one declared in a `switch` case.
        "const App = () => { f(); setD(1); return <p />; function f() { if (!isServer) throw 0; } };\nconst root = <App />;",
        "createMemo(() => { if (!S) setD(1); return 1; });\nconst S = isServer;",
        "const App = () => { switch (d()) { case 0: const k = 1; default: } setD(1); return <p />; };\nconst root = <App />;",
        // A callback nothing proves is called creates nothing for sure.
        "const App = () => { [].forEach(() => { createMemo(() => { setD(1); return 1; }); }); return <p />; };\nconst root = <App />;",
        "const App = () => { setTimeout(() => { createMemo(() => { setD(1); return 1; }); }, 1); return <p />; };\nconst root = <App />;",
        // A generator's body: a call runs none of it.
        "function* rows() { createMemo(() => { setD(1); return 1; }); yield 1; }\nconst App = () => { rows(); return <p />; };\nconst root = <App />;",
        // A component element before the site: its setup may throw.
        "function Boom() { assertServer(); return <i />; }\nfunction Row() { setD(1); return <p />; }\nconst App = () => <div><Boom /><Row /></div>;\nconst root = <App />;",
        // A `ref` before the site: it may throw.
        "const boom = () => { throw 0; };\nfunction Row() { setD(1); return <p />; }\nconst App = () => <div><span ref={boom} /><Row /></div>;\nconst root = <App />;",
        // Re-review: a tag read in its temporal dead zone (native ESM: a `ReferenceError`;
        // esbuild's bundle: `createComponent(undefined)`), a member tag, a spread of props.
        "const Box = () => <div><Late2 /></div>;\ncreateRoot(() => <Box />);\nconst Late2 = () => { setD(1); return <i />; };",
        "function Box() { return <div><Late2 /></div>; }\ncreateRoot(() => <Box />);\nconst Late2 = () => { setD(1); return <i />; };",
        "const Box = () => <div><Late2 /></div>;\ncreateRoot(() => <Box />);\nconst Late2 = () => { createMemo(() => { setD(1); return 1; }); return <i />; };",
        "const App = () => { const v = <Late />; const Late = () => { setD(1); return <i />; }; return v; };\nconst root = <App />;",
        "const ns = { Row() { setD(1); return <p />; } };\nconst App = () => <div><ns.Row /></div>;\nconst root = <App />;",
        "function Row() { setD(1); return <p />; }\nconst App = () => <div><Row {...late} /></div>;\nconst root = <App />;\nconst late = {};",
        // Re-review: `createStore` over anything but an object or array literal throws.
        "const App = () => { createStore(null); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore(\"s\"); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore(true); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore(5); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore(`s`); setD(1); return <p />; };\nconst root = <App />;",
        // Round 3: options (or a store's seed) whose absent keys Solid reads: a `__proto__`
        // installing a getter, `__proto__: null`, a spread, an own getter, a method.
        "const App = () => { createStore({}, { __proto__: { get shallow() { throw 0; } } }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore({}, { __proto__: null }); setD(1); return <p />; };\nconst root = <App />;",
        "const opts = {};\nconst App = () => { createStore({}, { ...opts }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore({}, { get shallow() { throw 0; } }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createStore({ __proto__: { get x() { throw 0; } } }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createSignal(0, { __proto__: { get equals() { throw 0; } } }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createMemo(() => 1, { __proto__: { get equals() { throw 0; } } }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createMemo(() => 1, { equals() { return true; } }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createMemo(() => 1, { [\"name\"]: 1 }); setD(1); return <p />; };\nconst root = <App />;",
        // Round 4: no options at all, an explicit `undefined` included; a derived signal; a
        // spread of arguments; an effect's second half (it runs later, and not when the
        // compute half throws).
        "const App = () => { createMemo(() => { setD(1); return 1; }, { lazy: true }); return <p />; };\nconst root = <App />;",
        "const App = () => { createMemo(() => { setD(1); return 1; }, { get lazy() { throw 0; } }); return <p />; };\nconst root = <App />;",
        "const App = () => { createMemo(() => 1, { _extraConfig: 1n }); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createEffect(() => { setD(1); }, () => {}, { get name() { throw 0; } }); return <p />; };\nconst root = <App />;",
        "const App = () => { createRenderEffect(() => { setD(1); }, () => {}, { get name() { throw 0; } }); return <p />; };\nconst root = <App />;",
        "const App = () => { createMemo(() => 1, undefined); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createSignal(0, undefined); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createSignal(() => 1); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createMemo(...[() => 1]); setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { createMemo(...[() => { setD(1); return 1; }]); return <p />; };\nconst root = <App />;",
        "const App = () => { createEffect(() => { throw 0; }, () => { createMemo(() => { setD(1); return 1; }); }); return <p />; };\nconst root = <App />;",
        // Re-review: a parameter read before it is initialized, a body's declaration read by a
        // default (not visible there).
        "createMemo(function (p = q, q) { setD(1); return 1; });",
        "createMemo((p = p) => { setD(1); return 1; });",
        "createMemo((p = (q = 1), q) => { setD(1); return 1; });",
        "createMemo((p = (() => q)(), q) => { setD(1); return 1; });",
        "createMemo(function (p = g()) { setD(1); return 1; function g() { return 1; } });",
        // A Web Worker has no `window` or `document`.
        "const App = () => { window; setD(1); return <p />; };\nconst root = <App />;",
        "const App = () => { document; setD(1); return <p />; };\nconst root = <App />;",
        // Self-review: other reads of a binding in its temporal dead zone.
        "const App = () => { const C = class extends Late {}; setD(1); return <p />; };\nconst root = <App />;\nclass Late {}",
        "const App = () => { const o = { [late]: 1 }; setD(1); return <p />; };\nconst root = <App />;\nconst late = 'k';",
        "const App = () => { const el = <div {...late} />; setD(1); return el; };\nconst root = <App />;\nconst late = {};",
        "const App = () => { late`x`; setD(1); return <p />; };\nconst root = <App />;\nconst late = () => 1;",
        "const App = () => { new Late(); setD(1); return <p />; };\nconst root = <App />;\nclass Late {}",
        "const App = () => { typeof late; setD(1); return <p />; };\nconst root = <App />;\nconst late = 1;",
        "const App = () => { Late; setD(1); return <p />; };\nconst root = <App />;\nexport default class Late {}",
        "const App = () => { const v = late; setD(1); return <p />; };\nconst root = <App />;\nlet late = 1;",
    ] {
        none(&format!("{web}{body}"));
    }
    // Proven to complete normally: a helper of the module that only returns, a client-only
    // assertion (it throws on the server only), Solid's primitives (a memo's or an effect's
    // compute function may throw: Solid catches it), a local signal, native elements.
    assert_eq!(
        found(&format!(
            "{web}function noop(x) {{ const y = x; return y; }}\nfunction assertClient() {{ if (isServer) throw new Error(\"client only\"); }}\nfunction Row() {{ createMemo(() => {{ throw 0; }}); createEffect(() => {{ throw 0; }}, () => {{}}); const [a, setA] = createSignal(0); const el = <div class=\"x\" onClick={{() => setA(1)}}>text</div>; setD(1); return el; }}\nconst App = () => {{ noop(1); assertClient(); return <div><span /><Row /></div>; }};\nconst root = <App />;"
        )),
        ["setD(1)"]
    );
    // `createStore` over an object or array literal, parameters read once initialized, a tag
    // declared before the site.
    assert_eq!(
        found(&format!(
            "{web}const App = (props, n = props) => {{ createStore({{ a: null }}); createStore([]); createMemo(() => 1); const v = n; setD(1); return <p />; }};\nconst root = <App />;"
        )),
        ["setD(1)"]
    );
    assert_eq!(
        found(&format!(
            "{web}const Early = () => {{ setD(1); return <i />; }};\nconst Box = () => <div><Early /></div>;\ncreateRoot(() => <Box />);"
        )),
        // Lane B item 2: a `createRoot` callback is entered (`Entry::Root`), its components
        // rendered under the root (twin `pure_writes::local_components_in_roots`).
        ["setD(1)"]
    );
    // What comes after the site in the source runs after it (`pure_writes_reach`: the compiled
    // order is the source's).
    assert_eq!(
        found(&format!(
            "{web}const boom = () => {{ throw 0; }};\nfunction Row() {{ setD(1); return <p />; }}\nconst App = () => <div><Row /><span ref={{boom}} /></div>;\nconst root = <App />;"
        )),
        ["setD(1)"]
    );
}

/// Review of #F1 (B1): a step that runs before a later operand stops it, wherever the
/// expression holding both ends: a template substitution's conversion, a computed key's, a
/// compound assignment's read of its target, a destructuring pattern's value (written after
/// the pattern, evaluated first). These seven writes never run; main reported each.
#[test]
fn a_step_before_a_later_operand_stops_it() {
    for body in [
        "function App() { const [d, setD] = createSignal(0); createMemo(() => { `${{ toString() { throw new Error(\"x\"); } }}${setD(1)}`; return 1; }); return <div>{d()}</div>; }\nconst root = <App />;",
        "function App() { const [d, setD] = createSignal(0); const s = `${{ toString() { throw new Error(\"x\"); } }}${setD(1)}`; return <div>{d()}</div>; }\nconst root = <App />;",
        "function App() { const [d, setD] = createSignal(0); `${{ toString() { throw new Error(\"x\"); } }}${setD(1)}`; return <div>{d()}</div>; }\nconst root = <App />;",
        "function App() { const [d, setD] = createSignal(0); createMemo(() => { ({ [{ toString() { throw 0; } }]: setD(1) }); return 1; }); return <div>{d()}</div>; }\nconst root = <App />;",
        "const o = { get b() { throw 0; } };\nfunction App() { const [d, setD] = createSignal(0); createMemo(() => { o.b += setD(1); return 1; }); return <div>{d()}</div>; }\nconst root = <App />;",
        "function App() { const [d, setD] = createSignal(0); createMemo(() => { x += setD(1); let x = 1; return 1; }); return <div>{d()}</div>; }\nconst root = <App />;",
        "const t = () => { throw 0; };\nfunction App() { const [d, setD] = createSignal(0); createMemo(() => { const { [setD(1)]: y } = t(); return 1; }); return <div>{d()}</div>; }\nconst root = <App />;",
    ] {
        none(body);
    }
    // A primitive literal's conversion runs nothing; a plain assignment writes after its
    // right-hand side.
    assert_eq!(
        found(
            "function App() { const [d, setD] = createSignal(0); createMemo(() => { `${1}${\"a\"}${setD(1)}`; return 1; }); return <div>{d()}</div>; }\nconst root = <App />;"
        ),
        ["setD(1)"]
    );
    assert_eq!(
        found(
            "function App() { const [d, setD] = createSignal(0); createMemo(() => { let x; x = setD(2); return 1; }); return <div>{d()}</div>; }\nconst root = <App />;"
        ),
        ["setD(2)"]
    );
}

/// Research F1, section S: each row silent under the `executes` filter, beside a control the
/// rule reports (the same write where it runs), so the silence is the row's.
#[test]
fn section_s_rows_are_silent() {
    let head = "import { Show } from 'solid-js';\nconst [d, setD] = createSignal(0);\n";
    for (row, silent, control) in [
        (
            "S1 if (false)",
            "function App() { if (false) { setD(1); } return <p />; }\nconst root = <App />;",
            "function App() { if (true) { setD(1); } return <p />; }\nconst root = <App />;",
        ),
        (
            "S1 after a return",
            "function App() { return <p />; setD(1); }\nconst root = <App />;",
            "function App() { setD(1); return <p />; }\nconst root = <App />;",
        ),
        (
            "S2 a throwing predecessor",
            "function fail() { throw new Error(\"x\"); }\nfunction App() { fail(); setD(1); return <p />; }\nconst root = <App />;",
            "function pass() { return 1; }\nfunction App() { pass(); setD(1); return <p />; }\nconst root = <App />;",
        ),
        (
            "S2 a temporal dead zone",
            "function App() { late; setD(1); return <p />; }\nconst root = <App />;\nconst late = 1;",
            "const late = 1;\nfunction App() { late; setD(1); return <p />; }\nconst root = <App />;",
        ),
        (
            "S2 createStore(null)",
            "function App() { createStore(null); setD(1); return <p />; }\nconst root = <App />;",
            "function App() { createStore({}); setD(1); return <p />; }\nconst root = <App />;",
        ),
        (
            "S3 a function never called",
            "function App() { function never() { setD(1); } return <p />; }\nconst root = <App />;",
            "function App() { setD(1); return <p />; }\nconst root = <App />;",
        ),
        (
            "S3 a generator",
            "function* rows() { setD(1); }\nfunction App() { rows(); return <p />; }\nconst root = <App />;",
            "function App() { setD(1); return <p />; }\nconst root = <App />;",
        ),
        (
            "S3 a local component never rendered",
            "function Row() { setD(1); return <i />; }\nfunction App() { return <p />; }\nconst root = <App />;",
            "function Row() { setD(1); return <i />; }\nfunction App() { return <p><Row /></p>; }\nconst root = <App />;",
        ),
        (
            "S3 under <Show when={false}>",
            "function Row() { setD(1); return <i />; }\nfunction App() { return <Show when={false}><Row /></Show>; }\nconst root = <App />;",
            "function Row() { setD(1); return <i />; }\nfunction App() { return <p><Row /></p>; }\nconst root = <App />;",
        ),
        (
            "S3 a JSX value never mounted (a memo in its expression container)",
            "function App() { const view = <p>{createMemo(() => { setD(1); return 1; })()}</p>; return <i />; }\nconst root = <App />;",
            "function App() { createMemo(() => { setD(1); return 1; }); return <i />; }\nconst root = <App />;",
        ),
    ] {
        assert_eq!(
            found(&format!("{head}{silent}")),
            Vec::<String>::new(),
            "{row}"
        );
        assert_eq!(
            found(&format!("{head}{control}")),
            ["setD(1)"],
            "{row}: control"
        );
    }
}

/// Fact F1-Q gains nothing here, by construction: a setter called in a scope this rule judges
/// (a compute function, a component Solid renders) is code Solid may re-run, so fact Starvation
/// says the module may not end (production's flush re-run) and no timer's callback is entered.
/// A write in a memo created in a timer's callback stays silent.
#[test]
fn a_scope_in_a_timer_callback_stays_silent_f1q() {
    none(
        "const [n, setN] = createSignal(0);\nsetTimeout(() => { createMemo(() => { setN(1); return n(); }); });",
    );
    none(
        "const [n, setN] = createSignal(0);\nconst Bye = () => { setN(1); return null; };\nconst App = () => <div><Bye /></div>;\nsetTimeout(() => { const v = <App />; });",
    );
}

/// Fact M6, piece P4: a component an insert container of the client build's template renders
/// is set up there (the client half of `!isServer ? <C /> : null`), once what the template
/// runs before the insert completes. Runtime twins: `solid_equiv`'s `inserts`. (The module
/// renders it: an exported component is silent, `component_setup`.)
#[test]
fn set_up_in_an_insert_container() {
    let c = "import { isServer } from '@solidjs/web';\nfunction C() { const [n, setN] = createSignal(0); setN(1); return null; }\n";
    assert_eq!(
        found(&format!(
            "{c}const root = <div title={{null.x}}>{{!isServer ? <C /> : null}}</div>;"
        )),
        ["setN(1)"]
    );
    none(&format!(
        "{c}const root = <div>{{null.x}}{{!isServer ? <C /> : null}}</div>;"
    ));
    none(&format!(
        "{c}const root = <div>{{isServer ? <C /> : null}}</div>;"
    ));
}

/// Ruling RC (rendered context): an exported component is set up by Solid 2.0.4's
/// `createComponent` wherever an importer renders it (a tag, `<Dynamic>`, `lazy`, `render()`):
/// its development build runs the setup under a fresh root that allows children, so a write in
/// its own setup, or in a compute function that setup creates in place, throws. Every module
/// gate stays: no `onCleanup` in the module (B1), no direct call, no other use that hands it
/// on, no tag in a foreign component's props, the module loaded (ruling L). Nothing deeper: a
/// local component it renders, a helper it calls. Residual (documented): an importer calling it
/// as a plain function with no owner, or rendering it while a cleanup runs. Runtime twins:
/// `solid_equiv`'s `pure_writes::exported_components`.
#[test]
fn exported_components() {
    for (body, write) in [
        (
            "export function C() { const [a, setA] = createSignal(0); setA(1); return <p />; }",
            "setA(1)",
        ),
        (
            "export const C = () => { const [s, setS] = createStore({ a: 1 }); setS('a', 2); return <p />; };",
            "setS('a', 2)",
        ),
        (
            "export default function C() { const [a, setA] = createSignal(0); const m = createMemo(() => { setA(1); return 1; }); return <p>{m()}</p>; }",
            "setA(1)",
        ),
        (
            "const [n, setN] = createSignal(0);\nexport function OpenDialog() { setN(1); return <div />; }",
            "setN(1)",
        ),
        (
            "function C() { const [a, setA] = createSignal(0); setA(1); return <p />; }\nexport { C as D };",
            "setA(1)",
        ),
        // B6's twin (`route.jsx`; `entry.jsx` calls `Route()` then flushes: `route`, `1`).
        (
            "const [value, set] = createSignal(0);\nexport { value };\nexport function Route() { set(1); return <p>route</p>; }",
            "set(1)",
        ),
    ] {
        // Review 3 of lane B, B6: an importer may call the export as a plain function, with
        // no owner (twin `review3/b6-plain-call`: both builds render `route` and write `1`).
        // `main`'s report, asked of the host (`Ask::Owned`, at the component): withdrawn only
        // where it refutes every invocation (review 9 of lane B: an answer it cannot give is
        // `main`'s, so with no host the report stands).
        assert_eq!(found(body), [write], "{body}");
        let (reported, asked) = owned_asked(body);
        assert_eq!(reported, Vec::<String>::new(), "{body}");
        assert_eq!(asked.len(), 1, "{body}: {asked:?}");
        let (questions, holder, yes) = &asked[0];
        assert_eq!(questions, &[solid_check::types::Ask::Owned], "{body}");
        assert!(holder.contains(write), "{body}: {holder}");
        assert_eq!(yes, &[write.to_owned()], "{body}");
    }
    for (name, body) in [
        // B1: a cleanup of the module's own.
        (
            "cleanup",
            "export function C() { const [a, setA] = createSignal(0); setA(1); return <p />; }\nonCleanup(() => {});",
        ),
        // Called directly here, passed on, rendered through `<Dynamic>` here, written.
        (
            "called",
            "export function C() { const [a, setA] = createSignal(0); setA(1); return <p />; }\nexport function open() { return C(); }",
        ),
        (
            "passed",
            "export function C() { const [a, setA] = createSignal(0); setA(1); return <p />; }\nregister(C);",
        ),
        (
            "dynamic here",
            "import { Dynamic } from '@solidjs/web';\nexport function C() { const [a, setA] = createSignal(0); setA(1); return <p />; }\nconst root = <Dynamic component={C} />;",
        ),
        (
            "written",
            "export let C = () => { const [a, setA] = createSignal(0); setA(1); return <p />; };\nC = () => <p />;",
        ),
        // B3: a parameter default never runs.
        (
            "default",
            "export function C(props = (() => { const [a, setA] = createSignal(0); setA(1); return {}; })()) { return <p />; }",
        ),
        // Not component-shaped: a hook.
        (
            "hook",
            "export function useFlag() { const [n, setN] = createSignal(0); return createMemo(() => { setN(1); return 1; }); }",
        ),
        // Nothing deeper than its own setup and its compute functions: a helper it calls, a
        // local component it renders, a memo in a nested function.
        (
            "helper",
            "function setup() { const [n, setN] = createSignal(0); setN(1); }\nexport function C() { setup(); return <p />; }",
        ),
        (
            "child",
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nexport function C() { return <Bye />; }",
        ),
        (
            "nested",
            "export function C() { const [n, setN] = createSignal(0); const make = () => createMemo(() => { setN(1); return 1; }); make(); return <p />; }",
        ),
        // Rendered by the module's own top level too: F1 follows no tag of an exported
        // component, and the module may not load (the tag runs its setup, which may throw).
        (
            "rendered here",
            "const [n, setN] = createSignal(0);\nexport function OpenDialog() { setN(1); return <div />; }\nconst root = <OpenDialog />;",
        ),
        // Rendered by another exported component here (its tag runs in code outside may run).
        (
            "rendered by an export",
            "export function C() { const [a, setA] = createSignal(0); setA(1); return <p />; }\nexport function App() { return <C />; }",
        ),
        // More than one parameter (or a rest): `createComponent` passes props alone, so a
        // function declaring more is called some other way (review: `Toast(message, opts)`
        // called by an importer's handler, no owner open).
        (
            "two parameters",
            "export function Toast(message, options) { const [a, setA] = createSignal(0); setA(1); return <p />; }",
        ),
        (
            "rest parameter",
            "export const Toast = (...args) => { const [a, setA] = createSignal(0); setA(1); return <p />; };",
        ),
        // `async`, a generator: never a component's setup.
        (
            "async",
            "export async function C() { const [a, setA] = createSignal(0); setA(1); return <p />; }",
        ),
        // The module may not load (a certain throw at its top level, ruling L).
        (
            "throws at load",
            "null.x;\nexport function C() { const [a, setA] = createSignal(0); setA(1); return <p />; }",
        ),
        // Before the write, a step that may complete abruptly.
        (
            "abrupt",
            "export function C(props) { const [a, setA] = createSignal(0); props.f(); setA(1); return <p />; }",
        ),
    ] {
        let source = format!("{IMPORTS}{body}");
        let found = check(RULE, &source);
        assert!(found.is_empty(), "{name}: {source}\n{found:#?}");
        // Not asked either: the module's own premises fail before the host's.
        assert_eq!(owned_asked(body).1, Vec::new(), "{name}");
    }
}

/// The rule's reports on `IMPORTS` + `body` under [`client`], and each case it leaves to the
/// host: its questions, the text at the [`solid_check::types::Ask::Owned`] question's span (the
/// exported component), and the texts of the diagnostics a yes reports.
#[allow(clippy::type_complexity)]
fn owned_asked(
    body: &str,
) -> (
    Vec<String>,
    Vec<(Vec<solid_check::types::Ask>, String, Vec<String>)>,
) {
    let source = format!("{IMPORTS}{body}");
    let allocator = oxc_allocator::Allocator::default();
    let module = solid_syntax::parse_source(&allocator, &source, SourceType::tsx()).unwrap();
    let render = client();
    let options = solid_semantic::AnalysisOptions {
        host: solid_semantic::host::Host {
            render: &render,
            ..solid_semantic::host::Host::default()
        },
        ..solid_semantic::AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let rule = solid_check::rule(RULE).expect("a rule");
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(
            rule,
            solid_kernel::Severity::Warning,
        )],
        &solid_check::Shared::default(),
    );
    let text = |span: solid_kernel::Span| source[span.start as usize..span.end as usize].to_owned();
    (
        checked.diagnostics.iter().map(|d| text(d.span)).collect(),
        checked
            .pending
            .iter()
            .map(|case| {
                let holder = case
                    .questions
                    .iter()
                    .find(|question| question.ask == solid_check::types::Ask::Owned)
                    .map(|question| text(question.span))
                    .unwrap_or_default();
                (
                    case.questions.iter().map(|question| question.ask).collect(),
                    holder,
                    case.yes.iter().map(|d| text(d.span)).collect(),
                )
            })
            .collect(),
    )
}

/// Review 3 of lane B, B6: ruling RC's exported entry is not taken (see `exported_components`),
/// so only the module's own chains remain; any order of asking still reports each.
///
/// Ruling RC's steps are taken lazily (`Prefix::runs_to`): a write the module's own chains
/// reach (a module-level memo) needs none, a write in an exported component's own setup the
/// entry alone, a write in a memo that setup creates the entry and its chains (a memo of the
/// module's an exported component reads is reached before either). Whatever order
/// the writes are asked in, each is reported: asking a reached function first must not end the
/// steps a later write needs (review of the lazy steps).
#[test]
fn exported_components_any_order() {
    let pieces = [
        (
            "const [g, setG] = createSignal(0);\nconst mg = createMemo(() => { setG(1); return 1; });",
            "setG(1)",
        ),
        (
            "const [e, setE] = createSignal(0);\nconst me = createMemo(() => { setE(1); return 1; });\nexport function E() { return <p>{me()}</p>; }",
            "setE(1)",
        ),
    ];
    for (body, write) in pieces {
        assert_eq!(found(body), [write], "{body}");
    }
    let mut orders = vec![vec![]];
    for _ in 0..pieces.len() {
        orders = orders
            .into_iter()
            .flat_map(|order: Vec<usize>| {
                (0..pieces.len())
                    .filter(|index| !order.contains(index))
                    .map(|index| [order.as_slice(), &[index]].concat())
                    .collect::<Vec<_>>()
            })
            .collect();
    }
    assert_eq!(orders.len(), 2);
    for order in orders {
        let body = order
            .iter()
            .map(|&index| pieces[index].0)
            .collect::<Vec<_>>()
            .join("\n");
        let expected: Vec<&str> = order.iter().map(|&index| pieces[index].1).collect();
        assert_eq!(found(&body), expected, "{body}");
    }
}

/// `setCount(count() + 1)` (`literal_reads`): reported in a memo written in the module's own
/// code, where the signal still holds its primitive literal; near misses stay silent.
#[test]
fn module_memo_reads_a_literal_signal() {
    let header = "import { createSignal, createMemo, createEffect } from \"solid-js\";\n";
    for (body, expected) in [
        (
            "const [count, setCount] = createSignal(0);\nconst bad = createMemo(() => { setCount(count() + 1); return count(); });",
            &["setCount(count() + 1)"][..],
        ),
        (
            "const [count, setCount] = createSignal(\"a\");\nconst bad = createMemo(() => { setCount(count()); return 1; });",
            &["setCount(count())"],
        ),
        (
            "const [count, setCount] = createSignal(null);\nconst [other] = createSignal(true);\nconst bad = createMemo(() => { setCount(1 < other()); return 1; });",
            &["setCount(1 < other())"],
        ),
        (
            "const [count, setCount] = createSignal(0, { name: `count` });\nconst bad = createMemo(() => { setCount(count() * 2); return 1; });",
            &["setCount(count() * 2)"],
        ),
        (
            "const opts = { name: \"count\" };\nconst [count, setCount] = createSignal(0, opts);\ncreateEffect(() => { setCount(count() - 1); return 1; }, () => {});",
            &["setCount(count() - 1)"],
        ),
        // A memo that only reads.
        (
            "const [count, setCount] = createSignal(0);\nconst ok = createMemo(() => count() + 1);",
            &[],
        ),
        // A write in an event handler.
        (
            "const [count, setCount] = createSignal(0);\ndocument.addEventListener(\"click\", () => setCount(count() + 1));",
            &[],
        ),
        // A value that may run code: an object, a `BigInt`, a value nothing shows.
        (
            "const [count, setCount] = createSignal({ n: 0 });\nconst bad = createMemo(() => { setCount(count() + 1); return 1; });",
            &[],
        ),
        (
            "const [count, setCount] = createSignal(0n);\nconst bad = createMemo(() => { setCount(count() + 1); return 1; });",
            &[],
        ),
        (
            "const [count, setCount] = createSignal(0);\nconst bad = createMemo(() => { setCount(count() + other()); return 1; });",
            &[],
        ),
        (
            "const [count, setCount] = createSignal(0);\nconst bad = createMemo(() => { setCount(count() in {}); return 1; });",
            &[],
        ),
        // A setter call before it: the value may be anything.
        (
            "const [count, setCount] = createSignal(0);\nsetCount({ valueOf() { throw 1; } });\nconst bad = createMemo(() => { setCount(count() + 1); return 1; });",
            &[],
        ),
        // A memo of a component's: its first run is not the module body's.
        (
            "const [count, setCount] = createSignal(0);\nexport const App = () => { createMemo(() => { setCount(count() + 1); return 1; }); return null; };",
            &[],
        ),
        // A read hook the module may install.
        (
            "import { setReadWatch } from \"solid-js\";\nconst [count, setCount] = createSignal(0);\nconst bad = createMemo(() => { setCount(count() + 1); return 1; });",
            &[],
        ),
        // Options `ownedWrite` may reach: a `const` read twice, exported, or a non-string name.
        (
            "const opts = { name: \"count\" };\nopts.ownedWrite = true;\nconst [count, setCount] = createSignal(0, opts);\nconst bad = createMemo(() => { setCount(count() + 1); return 1; });",
            &[],
        ),
        (
            "export const opts = { name: \"count\" };\nconst [count, setCount] = createSignal(0, opts);\nconst bad = createMemo(() => { setCount(count() + 1); return 1; });",
            &[],
        ),
        (
            "const [count, setCount] = createSignal(0, { ownedWrite: true });\nconst bad = createMemo(() => { setCount(count() + 1); return 1; });",
            &[],
        ),
        // A getter or the setter read in its temporal dead zone: the write never runs.
        (
            "const [count, setCount] = createSignal(0);\nconst bad = createMemo(() => { setCount(later() + 1); return 1; });\nconst [later] = createSignal(0);",
            &[],
        ),
        (
            "let bad;\ntry { bad = createMemo(() => { setLate(1 + 1); return 1; }); } catch {}\nconst [late, setLate] = createSignal(0);",
            &[],
        ),
        // A memo with options: not proven to run its compute at creation.
        (
            "const [count, setCount] = createSignal(0);\nconst bad = createMemo(() => { setCount(count() + 1); return 1; }, { lazy: true });",
            &[],
        ),
    ] {
        let source = format!("{header}{body}");
        assert_eq!(
            spans(&source, &check_attested(RULE, &source)),
            expected,
            "{body}"
        );
        assert!(check_unattested(RULE, &source).is_empty(), "{body}");
    }
}

/// Review B3 (`literal_reads`): the read signal holds its literal only where no write of it may
/// run first, and no read hook the module may install under any name.
/// - `signal-after-flush`: an `ownedWrite` signal written `1n` in an earlier memo (no throw),
///   then `value() + 1` throws a `TypeError` before the write.
/// - an effect's apply half (`setValue(1n)`) `flush()` runs from `runWithOwner(null, …)` in an
///   earlier memo: no owner, no throw (the twin wrote `1n`).
/// - `signal-escaped-hook`: `setReadWatch` imported under another name;
///   `signal-facade-hook`: a facade's `export { setReadWatch as watch } from "solid-js"`.
#[test]
fn literal_reads_need_no_earlier_write_and_no_hook_review_b3() {
    let header = "import { createSignal, createMemo, createEffect, flush, runWithOwner } from \"solid-js\";\n";
    for body in [
        "const [value, setValue] = createSignal(0, { ownedWrite: true });\nconst [, setTarget] = createSignal(0);\ncreateMemo(() => { setValue(1n); flush(); });\ncreateMemo(() => setTarget(value() + 1));",
        "const [value, setValue] = createSignal(0);\nconst [, setTarget] = createSignal(0);\ncreateEffect(() => 0, () => { setValue(1n); });\ncreateMemo(() => runWithOwner(null, flush));\ncreateMemo(() => setTarget(value() + 1));",
        // A hoisted export an import cycle's module evaluated first may call.
        "const [value, setValue] = createSignal(0);\nconst [, setTarget] = createSignal(0);\nexport function write() { setValue(1n); }\ncreateMemo(() => setTarget(value() + 1));",
        "const [value, setValue] = createSignal(0);\nconst [, setTarget] = createSignal(0);\nconst write = () => setValue(1n);\nqueueMicrotask(write);\ncreateMemo(() => setTarget(value() + 1));",
        "const [value, ...rest] = createSignal(0);\nconst [, setTarget] = createSignal(0);\ncreateMemo(() => setTarget(value() + 1));",
        "import { createSignal as s, setReadW\\u0061tch as watch } from \"solid-js\";\nconst [value, setValue] = createSignal(0);\ncreateMemo(() => { watch(() => { throw new Error(\"read hook\"); }); });\ncreateMemo(() => setValue(value() + 1));",
    ] {
        let source = format!("{header}{body}");
        let found = spans(&source, &check_attested(RULE, &source));
        assert!(
            !found.iter().any(|span| span.contains("value() + 1")),
            "{body}\n{found:?}"
        );
    }
    // Review 3 of lane B, F4: a `const` export only an importer runs, after the module's
    // evaluation (its binding is in its temporal dead zone until the body reaches it, and an
    // importer evaluates after this module, cycle or not): the memo's first read comes first.
    let source = format!(
        "{header}const [value, setValue] = createSignal(0);\nconst [, setTarget] = createSignal(0);\nexport const write = () => setValue(1n);\ncreateMemo(() => setTarget(value() + 1));"
    );
    assert_eq!(
        spans(&source, &check_attested(RULE, &source)),
        ["setTarget(value() + 1)"]
    );
    // A setter's only other use is in a function nothing calls and nothing can reach (dead in
    // every build): its write never happens, the literal holds (`solid_equiv`'s `pure_writes`
    // m1: an unrendered component writing the signal).
    for body in [
        "const [value, setValue] = createSignal(0);\nconst [, setTarget] = createSignal(0);\nconst write = () => setValue(1n);\ncreateMemo(() => setTarget(value() + 1));",
        "const [value, setValue] = createSignal(0);\nconst [, setTarget] = createSignal(0);\nconst Bye = () => { setValue(1n); return null; };\ncreateMemo(() => setTarget(value() + 1));",
    ] {
        let source = format!("{header}{body}");
        let found = spans(&source, &check_attested(RULE, &source));
        assert_eq!(found, ["setTarget(value() + 1)"], "{body}");
    }
    // Writes in a synchronous memo throw first in the development build: the literal holds.
    let body = "const [value, setValue] = createSignal(0);\nconst [, setTarget] = createSignal(0);\ncreateMemo(() => { try { setValue(1n); } catch {} });\ncreateMemo(() => setTarget(value() + 1));";
    let source = format!("{header}{body}");
    assert_eq!(
        spans(&source, &check_attested(RULE, &source)),
        ["setValue(1n)", "setTarget(value() + 1)"]
    );
    // The facade, proven by the host, and the same import with nothing proven.
    use solid_semantic::values::Exported;
    let facade = |source: &str, name: &str| {
        (source == "./watch.js" && name == "watch")
            .then(|| Exported::Solid("setReadWatch".to_owned()))
    };
    let nothing = |_: &str, _: &str| None;
    let body = "import { watch } from \"./watch.js\";\nconst [value, setValue] = createSignal(0);\ncreateMemo(() => { watch(() => { throw new Error(\"read hook\"); }); });\ncreateMemo(() => setValue(value() + 1));";
    assert!(hosted(body, &uninstrumented(), &facade).is_empty());
    assert_eq!(
        hosted(body, &uninstrumented(), &nothing),
        ["setValue(value() + 1)"]
    );
}

/// A setter call in a `runWithOwner` callback before the read (`owner_write`): counted where
/// Solid 2.0.4 proves the read signal still holds its literal at the later memo's first run.
/// Twins (dev and prod, `rwo/*.tsx` of the lane B part 4 run): `getOwner()` written directly in
/// a synchronous compute function runs the callback under that compute's owner, which throws
/// before writing (`getowner`, `getowner_effect`); `null` writes, but staged and unpromoted, so
/// a read outside a flush serves the committed value (`null_base`: the later memo throws
/// `REACTIVE_WRITE_IN_OWNED_SCOPE`), where the module calls nothing that may flush, never
/// yields and Vite evaluates it.
#[test]
fn run_with_owner_callbacks_hold_the_literal() {
    use solid_semantic::host::Known;
    let header = "import { createSignal, createMemo, createEffect, runWithOwner, getOwner, flush } from \"solid-js\";\nconst [value, setValue] = createSignal(0);\nconst [, setTarget] = createSignal(0);\n";
    let read = "createMemo(() => setTarget(value() + 1));\n";
    let vite = RenderConfig {
        vite_env: Known::Known(true),
        ..uninstrumented()
    };
    let unattested = RenderConfig {
        vite_env: Known::Known(true),
        uninstrumented: solid_semantic::host::Uninstrumented::REFUTED,
        ..client()
    };
    let run = |before: &str, after: &str, render: &RenderConfig| {
        let source = format!("{header}{before}{read}{after}");
        let found = check_under(RULE, &source, false, SourceType::tsx(), render);
        (
            spans(&source, &found)
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
            source,
        )
    };
    // The report B3 lost, back: `null` (Vite) and `getOwner()` (any host). Under `getOwner()`
    // the callback's own write is reported too (review 3 of lane B, F3).
    for (before, render, owned) in [
        (
            "createMemo(() => runWithOwner(null, () => setValue(1n)));\n",
            &vite,
            false,
        ),
        (
            "createMemo(() => runWithOwner(getOwner(), () => setValue(1n)));\n",
            &uninstrumented(),
            true,
        ),
        (
            "createEffect(() => { runWithOwner(getOwner(), () => { setValue(1n); }); }, () => {});\n",
            &uninstrumented(),
            true,
        ),
        (
            "createMemo(() => runWithOwner((null), function () { setValue(1n); }));\n",
            &vite,
            false,
        ),
    ] {
        let (found, source) = run(before, "", render);
        let expected: &[&str] = if owned {
            &["setValue(1n)", "setTarget(value() + 1)"]
        } else {
            &["setTarget(value() + 1)"]
        };
        assert_eq!(found, expected, "{source}");
    }
    // The attacks: each may leave `1n` in the signal at the read, or proves nothing.
    for (before, after, render) in [
        // No attestation of the other modules, or no Vite for `null`.
        (
            "createMemo(() => runWithOwner(null, () => setValue(1n)));\n",
            "",
            &unattested,
        ),
        (
            "createMemo(() => runWithOwner(getOwner(), () => setValue(1n)));\n",
            "",
            &unattested,
        ),
        (
            "createMemo(() => runWithOwner(null, () => setValue(1n)));\n",
            "",
            &uninstrumented(),
        ),
        // `undefined` is promoted (twin `undef_owner`); an `async` callback (`async_cb`).
        (
            "createMemo(() => runWithOwner(undefined, () => setValue(1n)));\n",
            "",
            &vite,
        ),
        (
            "createMemo(() => runWithOwner(null, async () => { setValue(1n); }));\n",
            "",
            &vite,
        ),
        // A flush carries the staged write (`null_flush`, `null_flush_later`); so may a
        // thenable a compute returns; a top-level `await` yields to Solid's microtask
        // (`null_microtask`).
        (
            "createMemo(() => { runWithOwner(null, () => setValue(1n)); flush(); });\n",
            "",
            &vite,
        ),
        (
            "createMemo(() => runWithOwner(null, () => setValue(1n)));\nflush();\n",
            "",
            &vite,
        ),
        (
            "createMemo(() => runWithOwner(null, () => setValue(1n)));\nconst later = createMemo(() => ({ then(resolve) { resolve(5); } }));\n",
            "",
            &vite,
        ),
        (
            "createMemo(() => runWithOwner(null, () => setValue(1n)));\nawait 0;\n",
            "",
            &vite,
        ),
        // Foreign code may flush: a global's member, an import of another module, JSX.
        (
            "createMemo(() => runWithOwner(null, () => setValue(1n)));\nconsole.log(1);\n",
            "",
            &vite,
        ),
        (
            "import { helper } from \"./helper\";\ncreateMemo(() => runWithOwner(null, () => setValue(1n)));\nhelper();\n",
            "",
            &vite,
        ),
        (
            "createMemo(() => runWithOwner(null, () => setValue(1n)));\n",
            "export const App = () => <p />;\n",
            &vite,
        ),
        // Not Solid's `runWithOwner` as the facts prove it: an alias (twin `aliased_rwo`), a
        // function of the module's (`patched_rwo`).
        (
            "const rwo = runWithOwner;\ncreateMemo(() => rwo(null, () => setValue(1n)));\n",
            "",
            &vite,
        ),
        (
            "const own = (owner, fn) => fn();\ncreateMemo(() => own(null, () => setValue(1n)));\n",
            "",
            &vite,
        ),
        // The setter in a function the callback holds, not its own code.
        (
            "createMemo(() => runWithOwner(null, () => { const write = () => setValue(1n); write(); }));\n",
            "",
            &vite,
        ),
        // `getOwner()` not written directly in a synchronous compute function: the module's
        // (null: `getowner_module`), after an `await` (`getowner_async_compute`), a helper's.
        (
            "const owner = getOwner();\ncreateMemo(() => runWithOwner(owner, () => setValue(1n)));\n",
            "",
            &vite,
        ),
        (
            "createMemo(async () => { await 0; runWithOwner(getOwner(), () => setValue(1n)); });\n",
            "",
            &uninstrumented(),
        ),
        (
            "createMemo(() => { const write = () => runWithOwner(getOwner(), () => setValue(1n)); write(); });\n",
            "",
            &uninstrumented(),
        ),
    ] {
        let (found, source) = run(before, after, render);
        assert!(
            !found.iter().any(|span| span == "setTarget(value() + 1)"),
            "{source}\n{found:?}"
        );
    }
}

/// Re-review of lane B (twins `rereview-b/*.jsx`): a hook the module's own code may install
/// silences the rule whatever the host attests (`enableExternalSource`: a `track` that never
/// calls the compute function; `setWriteHook`: runs before the guard; `runRefCallback`: lifts
/// it); one another module installs (a dependency's read hook, an import cycle's, a
/// diagnostics listener after a store write) is ruled out only by the host's attestation.
#[test]
fn hooks_installed_anywhere_rereview_b() {
    let local = [
        "import { enableExternalSource } from \"solid-js\";\nenableExternalSource({ factory: () => ({ track: () => 7, dispose() {} }) });\nimport { createMemo, createSignal } from \"solid-js\";\nconst [, setTarget] = createSignal(0);\nconst memo = createMemo(() => { setTarget(1); });",
        "import { createMemo, createSignal, setWriteHook } from \"solid-js\";\nconst [value] = createSignal(0);\nconst [, setTarget] = createSignal(0);\ncreateMemo(() => { setWriteHook(() => { throw new Error(\"write hook\"); }); });\ncreateMemo(() => { setTarget(value() + 1); });",
        "import { createMemo, createSignal, flush, runRefCallback } from \"solid-js\";\nconst [value, setValue] = createSignal(0);\nconst [, setTarget] = createSignal(0);\ncreateMemo(() => { runRefCallback(() => { createMemo(() => { setValue(1n); }); }); flush(); });\ncreateMemo(() => { setTarget(value() + 1); });",
        "import * as S from \"solid-js\";\nimport { createMemo, createSignal } from \"solid-js\";\nconst [, setTarget] = createSignal(0);\nS[\"enable\" + \"ExternalSource\"];\ncreateMemo(() => { setTarget(1); });",
    ];
    for source in local {
        assert!(check_attested(RULE, source).is_empty(), "{source}");
    }
    // Review 11 of lane B, B6: a bridge installed inside another compute function is no
    // leading install, so nothing proves it runs before the write: base's report stands.
    let source = "import { createMemo, createSignal, enableExternalSource } from \"solid-js\";\nconst [, setTarget] = createSignal(0);\ncreateMemo(() => { enableExternalSource({ factory() { return { track: () => 7, dispose() {} }; } }); });\nconst memo = createMemo(() => { setTarget(1); });";
    assert_eq!(
        spans(source, &check_attested(RULE, source)),
        ["setTarget(1)"]
    );
    // Loading the attribution engine installs nothing (`attribution.enable()` does, in 2.0.4's
    // `dev.attribution.js`): `main`'s report stands.
    let source = "import \"solid-js/attribution\";\nimport { createMemo, createSignal } from \"solid-js\";\nconst [, setTarget] = createSignal(0);\ncreateMemo(() => { setTarget(1); });";
    assert_eq!(
        spans(source, &check_attested(RULE, source)),
        ["setTarget(1)"]
    );
    // The literal version on `origin/main` was reported; with the hook gone it still is.
    let source = "import { createMemo, createSignal } from \"solid-js\";\nconst [, setTarget] = createSignal(0);\nconst memo = createMemo(() => { setTarget(1); });";
    assert_eq!(spans(source, &check(RULE, source)), ["setTarget(1)"]);
    // Another module's: a dependency's read hook, an import cycle's, a listener after a store
    // write. Silent unless the host attests no module installs one.
    for source in [
        "import \"./support/read-hook.js\";\nimport { createMemo, createSignal } from \"solid-js\";\nconst [value] = createSignal(0);\nconst [, setTarget] = createSignal(0);\ncreateMemo(() => { setTarget(value() + 1); });",
        "import { failure } from \"./support/cycle-peer.js\";\nimport { createMemo, createSignal } from \"solid-js\";\nexport const [value, setValue] = createSignal(0);\nconst [, setTarget] = createSignal(0);\ncreateMemo(() => { setTarget(value() + 1); });",
        "import { createMemo, createSignal, createStore } from \"solid-js\";\nconst [state] = createStore({ first: 0 });\nconst [, setTarget] = createSignal(0);\nstate.first = 1;\ncreateMemo(() => { setTarget(1); });",
    ] {
        assert!(check_unattested(RULE, source).is_empty(), "{source}");
    }
}

/// Review 3 of lane B, B1-B3 (twins `review3/b1-external-source`, `b2-then-getter`,
/// `b3-inherited-owned-write`): another module's `enableExternalSource` replaces even the
/// first compute (both builds print `7`, no guard diagnostic); an inherited `then` getter runs
/// in Solid's thenable probe and flushes; an inherited `ownedWrite` lifts the guard. Each
/// module is clean on its own: only the host's program fact (which reads the other module)
/// rules them out, so without it nothing is reported, the literal first write included.
#[test]
fn every_report_rests_on_the_program_fact_review3_b1_b3() {
    for source in [
        // B1: `hook.js` installs the external source.
        "import \"./hook.js\";\nimport { createMemo, createSignal } from \"solid-js\";\nconst [, set] = createSignal(0);\nconst read = createMemo(() => { set(1); return 2; });\nconsole.log(read());",
        // B2: `then.js` defines `Object.prototype.then`.
        "import \"./then.js\";\nimport { createSignal, createMemo, runWithOwner } from \"solid-js\";\nconst [value, setValue] = createSignal(0);\nconst [, setTarget] = createSignal(0);\ncreateMemo(() => runWithOwner(null, () => setValue(1n)));\ncreateMemo(() => ({}));\nexport const result = createMemo(() => setTarget(value() + 1));\nexport { value };",
        // B3: `options.js` defines `Object.prototype.ownedWrite`.
        "import \"./options.js\";\nimport { createMemo, createSignal, flush } from \"solid-js\";\nconst [value, set] = createSignal(0, { name: \"value\" });\nconst result = createMemo(() => set(1));\nflush();\nconsole.log(result(), value());",
    ] {
        assert!(check_unattested(RULE, source).is_empty(), "{source}");
    }
    // Under the fact (no module installs one: `solid_project::instrumentation` proves it over
    // `hook.js` too), B1's literal first write is reported.
    let source = "import \"./hook.js\";\nimport { createMemo, createSignal } from \"solid-js\";\nconst [, set] = createSignal(0);\nconst read = createMemo(() => { set(1); return 2; });";
    assert_eq!(spans(source, &check(RULE, source)), ["set(1)"]);
}

/// Review 3 of lane B, F3 (dev and prod): a setter called directly in a `runWithOwner(getOwner(),
/// …)` callback a synchronous compute function writes in its own code runs under that
/// compute's owner (development: `REACTIVE_WRITE_IN_OWNED_SCOPE` on reading the memo;
/// production: the write lands, `value() == 1` after a flush); and an `async` compute
/// function's own code up to its first `await` runs at once (development throws before
/// suspending, production resolves to `2`).
#[test]
fn owner_callbacks_and_async_prefixes_review3_f3() {
    for (body, expected) in [
        (
            "const [value, set] = createSignal(0);\nconst result = createMemo(() => runWithOwner(getOwner(), () => set(1)));\n",
            &["set(1)"][..],
        ),
        (
            "const [value, set] = createSignal(0);\ncreateEffect(() => { runWithOwner(getOwner(), () => { set(1); }); }, () => {});\n",
            &["set(1)"],
        ),
        (
            "const [value, set] = createSignal(0);\nconst result = createMemo(async () => { set(1); await 0; return 2; });\n",
            &["set(1)"],
        ),
        (
            "const [value, set] = createSignal(0);\nconst result = createMemo(async function () { set(1); for await (const x of xs) {} set(2); });\n",
            &["set(1)"],
        ),
    ] {
        assert_eq!(found(body), expected, "{body}");
    }
    for body in [
        // After the first suspension, or in its operand.
        "const [value, set] = createSignal(0);\nconst result = createMemo(async () => { await 0; set(1); });\n",
        "const [value, set] = createSignal(0);\nconst result = createMemo(async () => set(await 0));\n",
        "const [value, set] = createSignal(0);\nconst result = createMemo(async () => { for await (const x of xs) set(1); });\n",
        // An async generator, an `async` component.
        "const [value, set] = createSignal(0);\nconst result = createMemo(async function* () { set(1); });\n",
        "const [value, set] = createSignal(0);\nasync function C() { set(1); return <div />; }\nconst root = <C />;\n",
        // Another owner, an `async` callback, a module-level `getOwner()`.
        "const [value, set] = createSignal(0);\nconst result = createMemo(() => runWithOwner(null, () => set(1)));\n",
        "const [value, set] = createSignal(0);\nconst result = createMemo(() => runWithOwner(getOwner(), async () => set(1)));\n",
        "const [value, set] = createSignal(0);\nconst owner = getOwner();\nconst result = createMemo(() => runWithOwner(owner, () => set(1)));\n",
        // `getOwner()` after an `await`: the owner is gone.
        "const [value, set] = createSignal(0);\nconst result = createMemo(async () => { await 0; runWithOwner(getOwner(), () => set(1)); });\n",
    ] {
        none(body);
    }
    // Every report rests on the program fact.
    let source = format!(
        "{IMPORTS}const [value, set] = createSignal(0);\nconst result = createMemo(() => runWithOwner(getOwner(), () => set(1)));\n"
    );
    assert!(check_unattested(RULE, &source).is_empty());
}

/// Review 3 of lane B, F4 (dev logs `REACTIVE_WRITE_IN_OWNED_SCOPE`, prod logs `1`): a live
/// setter use in the module's own code after the memo's creation runs past its first
/// computation, so the read there still holds the literal. One before it, or in a function,
/// may write first.
#[test]
fn setter_uses_after_the_first_read_review3_f4() {
    let header =
        "const [value, setValue] = createSignal(0);\nconst [, setTarget] = createSignal(0);\n";
    for tail in [
        "const result = createMemo(() => setTarget(value() + 1));\ntry { console.log(result()); } catch (e) { console.log(e.message); }\nsetValue(1n);\n",
        "const result = createMemo(() => setTarget(value() + 1));\nsetValue(1n);\nexport const later = () => 0;\n",
        // Only an importer runs it, after the module's evaluation.
        "const result = createMemo(() => setTarget(value() + 1));\nexport const bump = () => setValue(1n);\n",
        "export const bump = () => { const go = () => setValue(1n); go(); };\nconst result = createMemo(() => setTarget(value() + 1));\n",
    ] {
        assert_eq!(
            found(&format!("{header}{tail}")),
            ["setTarget(value() + 1)"],
            "{tail}"
        );
    }
    for tail in [
        // Before the creation.
        "setValue(1n);\nconst result = createMemo(() => setTarget(value() + 1));\n",
        // In a function the module may call before (hoisted), or that escapes.
        "bump();\nconst result = createMemo(() => setTarget(value() + 1));\nfunction bump() { setValue(1n); }\n",
        // A hoisted export an import cycle may call first; one the module also calls.
        "const result = createMemo(() => setTarget(value() + 1));\nexport function bump() { setValue(1n); }\n",
        "export const bump = () => setValue(1n);\nbump();\nconst result = createMemo(() => setTarget(value() + 1));\n",
    ] {
        let found = found(&format!("{header}{tail}"));
        assert!(
            !found.iter().any(|span| span == "setTarget(value() + 1)"),
            "{tail}\n{found:?}"
        );
    }
}

/// Lane B item 2: a local component rendered only through a root's callback in its own module
/// (`render` from `@solidjs/web` with the callback in place, `createRoot`) is
/// entered under the app-renders premise (`Entry::Root`): a `createRoot` callback is a Solid
/// site, reported at once; a `render`/`hydrate` one is gated on the project's owned answer
/// (`Ask::Owned`, which proves the mount, the page and the build). Twin:
/// `solid_equiv` `pure_writes::local_components_in_roots`.
#[test]
fn local_components_in_roots_item2() {
    let local = "function Local() { const [a, setA] = createSignal(0); setA(1); return <p />; }\n";
    let owned = |body: &str| {
        let (reports, asked) = owned_asked(body);
        let asked: Vec<String> = asked
            .into_iter()
            .filter(|(asks, ..)| asks.contains(&solid_check::types::Ask::Owned))
            .flat_map(|(_, _, writes)| writes)
            .collect();
        (reports, asked)
    };
    let set = || vec!["setA(1)".to_owned()];
    assert_eq!(
        owned(&format!(
            "import {{ render }} from '@solidjs/web';\n{local}render(() => <Local />, document.body);"
        )),
        (vec![], set()),
        "render"
    );
    assert_eq!(
        owned(
            "import { render } from '@solidjs/web';\nfunction Inner() { const [a, setA] = createSignal(0); setA(1); return <p />; }\nfunction Outer() { return <div><Inner /></div>; }\nrender(() => <Outer />, document.body);"
        ),
        (vec![], set()),
        "nested"
    );
    assert_eq!(
        owned(&format!("{local}createRoot(() => <Local />);")),
        (set(), vec![]),
        "createRoot"
    );
    for (name, body) in [
        (
            "the setter's temporal dead zone",
            "import { render } from '@solidjs/web';\nrender(() => <Local />, document.body);\nconst [a, setA] = createSignal(0);\nfunction Local() { setA(1); return <p />; }"
                .to_owned(),
        ),
        (
            "a root under an unknown condition",
            format!("import {{ render }} from '@solidjs/web';\n{local}if (globalThis.x) render(() => <Local />, document.body);"),
        ),
        (
            "a root under a constant false",
            format!("import {{ render }} from '@solidjs/web';\n{local}if (false) render(() => <Local />, document.body);"),
        ),
        ("a plain call (no owner)", format!("{local}Local();")),
        (
            "a root rendered from a cleanup",
            format!("import {{ render }} from '@solidjs/web';\n{local}createRoot(() => {{ onCleanup(() => render(() => <Local />, document.body)); }});"),
        ),
        (
            "a hydrate (no hydration script proven, R5-B5)",
            format!("import {{ hydrate }} from '@solidjs/web';\n{local}hydrate(() => <Local />, document.body);"),
        ),
        (
            "a render not Solid 2's",
            format!("import {{ render }} from 'solid-js/web';\n{local}render(() => <Local />, document.body);"),
        ),
        (
            "a render with one argument (throws before its code)",
            format!("import {{ render }} from '@solidjs/web';\n{local}render(() => <Local />);"),
        ),
    ] {
        assert_eq!(owned(&body), (vec![], vec![]), "{name}");
    }
}

/// Review 5 of lane B, R5-F3: an anonymous component `export default` declares in place is
/// asked of the host as a named one is (`Ask::Owned`): its export is its only name
/// (`Calls::anonymous_default`). Twin: `solid_equiv` `pure_writes::exported_components` (the
/// same setup, an importer rendering it).
#[test]
fn anonymous_default_components_r5_f3() {
    let asked = |body: &str| {
        let (reports, asked) = owned_asked(body);
        assert!(reports.is_empty(), "{body}: {reports:?}");
        asked
            .into_iter()
            .filter(|(asks, ..)| asks.contains(&solid_check::types::Ask::Owned))
            .flat_map(|(_, _, writes)| writes)
            .collect::<Vec<_>>()
    };
    let set = vec!["setA(1)".to_owned()];
    for body in [
        "export default () => { const [a, setA] = createSignal(0); setA(1); return <p>{a()}</p>; };",
        "export default function () { const [a, setA] = createSignal(0); setA(1); return <p>{a()}</p>; }",
        "export default function C() { const [a, setA] = createSignal(0); setA(1); return <p>{a()}</p>; }",
        "const [a, setA] = createSignal(0);\nexport default () => { setA(1); return <p>{a()}</p>; };",
    ] {
        assert_eq!(asked(body), set, "{body}");
    }
    // Not a component's shape (two parameters, no JSX), or wrapped: not asked.
    for body in [
        "export default (props, more) => { const [a, setA] = createSignal(0); setA(1); return <p>{a()}</p>; };",
        "export default () => { const [a, setA] = createSignal(0); setA(1); return a(); };",
        "export default wrap(() => { const [a, setA] = createSignal(0); setA(1); return <p>{a()}</p>; });",
    ] {
        assert_eq!(asked(body), Vec::<String>::new(), "{body}");
    }
}

/// Review 6 of lane B, R6-F4: a write directly in `createRoot`'s function runs at once under
/// the root's owner, where Solid 2.0.4's development build throws
/// (`REACTIVE_WRITE_IN_OWNED_SCOPE`; the review's twins, dev and prod, every variant below). A
/// `runWithOwner(null, …)` inside it and a cleanup of the root do not run there.
#[test]
fn a_write_directly_in_a_root_r6_f4() {
    let header = "import { createSignal, createRoot, runWithOwner, onCleanup } from \"solid-js\";\nconst [v, set] = createSignal(0);\n";
    for (body, expected) in [
        ("createRoot(() => { set(1); });\n", vec!["set(1)"]),
        ("createRoot(() => set(1));\n", vec!["set(1)"]),
        (
            "createRoot(() => { createRoot(() => { set(1); }); });\n",
            vec!["set(1)"],
        ),
        // Its `dispose` called first: the completion facts do not read what a root's dispose
        // runs (the root's cleanups), so nothing past it is proven (a false negative).
        ("createRoot((dispose) => { dispose(); set(1); });\n", vec![]),
        // An options argument: the call facts start a root's chain at a one-argument call
        // alone (`starts`, `Executes`), so `{ detached: true }` is not read (a false negative).
        (
            "createRoot(() => { set(1); }, { detached: true });\n",
            vec![],
        ),
        // Not under the root's owner, or never run.
        (
            "createRoot(() => { runWithOwner(null, () => { set(1); }); });\n",
            vec![],
        ),
        ("createRoot(() => { onCleanup(() => set(1)); });\n", vec![]),
        (
            "const later = () => createRoot(() => { set(1); });\n",
            vec![],
        ),
        (
            "if (globalThis.flag) createRoot(() => { set(1); });\n",
            vec![],
        ),
    ] {
        let source = format!("{header}{body}");
        assert_eq!(
            spans(&source, &check_attested(RULE, &source)),
            expected,
            "{body}"
        );
    }
}

/// Review 7 of lane B, FN-2 (twins `tw/mod-dev`, `mod-usehead`, `mod-setctx`: dev throws
/// `REACTIVE_WRITE_IN_OWNED_SCOPE`, prod logs `1 1`): a project module's export merely named
/// like one of Solid's hooks (`export const DEV = import.meta.env.DEV`, a local `useHead` or
/// `setContext`) silences nothing. Where the host attests the program fact it read that module;
/// elsewhere only an import the host's summaries prove is Solid's hook re-exported is one.
#[test]
fn a_project_export_named_like_a_hook_is_none_review7_fn2() {
    use solid_semantic::host::{Known, Uninstrumented};
    use solid_semantic::values::Exported;
    let nothing = |_: &str, _: &str| None;
    let write = "const [value, set] = createSignal(0, { name: \"value\" });\nconst result = createMemo(() => set(1));\nflush();\n";
    let unknown = RenderConfig {
        uninstrumented: Uninstrumented::UNKNOWN,
        ..client()
    };
    // (The imports are not read here: this host answers no question of an import's
    // initialization, which the project host does: the CLI twins read them.)
    for import in [
        "",
        "import { DEV } from \"./env.js\";\n",
        "import { DEV as isDev } from \"./env.js\";\n",
        "import { useHead } from \"./head.js\";\n",
        "import { setContext } from \"./ctx.js\";\n",
        "import { verdict, OBSERVE, setWriteHook } from \"./mine.js\";\n",
        "import { useHead } from \"@unhead/solid-js\";\n",
    ] {
        let body = format!("import {{ flush }} from \"solid-js\";\n{import}{write}");
        for render in [&uninstrumented(), &unknown] {
            assert_eq!(hosted(&body, render, &nothing), ["set(1)"], "{body}");
        }
    }
    // A facade the host's summaries prove re-exports Solid's hook: silent where the host does
    // not attest the fact (one that did would have read the facade and refuted it).
    let facade = |source: &str, name: &str| {
        (source == "./mine.js" && name == "hook")
            .then(|| Exported::Solid("setWriteHook".to_owned()))
    };
    let body = format!(
        "import {{ flush }} from \"solid-js\";\nimport {{ hook }} from \"./mine.js\";\nhook(() => {{}});\n{write}"
    );
    assert!(hosted(&body, &unknown, &facade).is_empty());
    let refuted = RenderConfig {
        uninstrumented: Uninstrumented {
            write: Known::Known(false),
            ..Uninstrumented::PROVEN
        },
        ..client()
    };
    assert!(hosted(&body, &refuted, &nothing).is_empty());
}

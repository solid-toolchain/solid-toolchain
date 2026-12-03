mod support;
use support::*;

#[path = "support/eslint_no_write_in_pure_computation.rs"]
mod cases;

const RULE: &str = "solid/no-write-in-pure-computation";

const IMPORTS: &str = "import { createSignal, createStore, createOptimistic, createOptimisticStore, createMemo, createDeferred, createEffect, createRenderEffect, createTrackedEffect, createProjection, onSettled, onCleanup, untrack, createRoot, runWithOwner, getOwner } from 'solid-js';\n";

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

/// The plugin's invalid cases, narrowed: `createDeferred` has no verified role, `opts` held in
/// a `const` may be changed before the call, and a component nothing renders in the module is
/// only a function (another module, or a handler, may call it with no owner).
#[test]
fn eslint_plugin_solid_invalid() {
    let expected = [
        0, // createDeferred
        1, 1, 1, 1, 1, // memo, effect and render effect computes, a store, `{ name }` options
        0, // options through a `const`
        1, 1, // `ownedWrite: false`, a store's `ownedWrite` (no effect on stores)
        0, 0, 0, // components never rendered here
        1, // aliased imports
    ];
    for (index, source) in cases::INVALID
        .iter()
        .chain(cases::IMPORTS_INVALID)
        .enumerate()
    {
        let diagnostics = check(RULE, source);
        assert_eq!(
            diagnostics.len(),
            expected[index],
            "invalid[{index}]: {source}\n{diagnostics:#?}"
        );
    }
    assert_eq!(
        expected.len(),
        cases::INVALID.len() + cases::IMPORTS_INVALID.len()
    );
}

#[test]
fn memo_compute() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst a = createMemo(() => { setN(1); return n(); });\nconst b = createMemo(function () { if (n()) setN(2); return 1; }, { name: 'b' });"
        ),
        ["setN(1)", "setN(2)"]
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
    assert!(check_in(RULE, &source, false, solid_kernel::SourceType::jsx()).is_empty());
}

#[test]
fn no_verified_role_is_silent() {
    none(
        "const [n, setN] = createSignal(0);\nconst a = createDeferred(() => { setN(1); return 1; });\nconst [d] = createSignal(() => { setN(2); return 1; });\nconst [s] = createStore((draft) => { setN(3); }, { a: 1 });\nconst p = createProjection((draft) => { setN(4); }, { a: 1 });\nconst [o] = createOptimistic(() => { setN(5); return 1; });\ncreateTrackedEffect(() => setN(6));\nonSettled(() => setN(7));",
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
        ["setN(1)", "setS('a', 2)"]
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
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0, { ownedWrite: false, name: 'n', equals: (a, b) => a === b });\nconst [m, setM] = createSignal('', { 'name': 'm' });\nconst x = createMemo(() => { setN(1); setM(''); return n(); });"
        ),
        ["setN(1)", "setM('')"]
    );
    // A store's setter has no such exemption.
    assert_eq!(
        found(
            "const [s, setS] = createStore({ a: 0 }, { ownedWrite: true });\nconst x = createMemo(() => { setS('a', 1); return 1; });"
        ),
        ["setS('a', 1)"]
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

#[test]
fn async_and_generator_scopes_are_silent() {
    none(
        "const [n, setN] = createSignal(0);\nconst m = createMemo(async () => { setN(1); await 0; setN(2); });\nconst g = createMemo(function* () { setN(3); });\nasync function C() { setN(4); return <div />; }\nconst root = <C />;",
    );
}

#[test]
fn jsx_is_deferred() {
    none(
        "const [n, setN] = createSignal(0);\nfunction C() { return <div title={setN(1)}>{setN(2)}<Child value={setN(3)} /></div>; }\nconst root = <C />;\nconst m = createMemo(() => <p>{setN(4)}</p>);",
    );
    // A scope written inside JSX is still a scope.
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst root = <div>{createMemo(() => { setN(1); return 1; })()}</div>;"
        ),
        ["setN(1)"]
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

/// Review of the PR (finding 3) and its neighbours: a component that is exported, passed on,
/// rendered through an alias or also called directly may run outside `createComponent`.
#[test]
fn components_that_escape_or_are_called_are_silent() {
    for body in [
        "const [n, setN] = createSignal(0);\nexport function OpenDialog() { setN(1); return <div />; }",
        "const [n, setN] = createSignal(0);\nexport function OpenDialog() { setN(1); return <div />; }\nconst root = <OpenDialog />;",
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
/// build never throws this error. Nothing is reported in a module that mentions `isServer`.
#[test]
fn server_guards_silence_the_module() {
    for body in [
        "import { isServer } from \"@solidjs/web\";\nfunction App() { const [d, setD] = createSignal(0); if (isServer) { setD(1); } return <div>{d()}</div>; }\nconst root = <App />;",
        "import { isServer } from \"solid-js/web\";\nfunction App() { const [d, setD] = createSignal(0); if (isServer) setD(1); return <div>{d()}</div>; }\nconst root = <App />;",
        "import { isServer } from \"@solidjs/web\";\nfunction App() { const [d, setD] = createSignal(0); if (!isServer) return <div>{d()}</div>; setD(1); return <div>{d()}</div>; }\nconst root = <App />;",
        "import { isServer } from \"@solidjs/web\";\nfunction App() { const [d, setD] = createSignal(0); isServer && setD(1); const x = isServer ? setD(2) : 0; return <div>{d()}</div>; }\nconst root = <App />;",
        "import * as web from \"@solidjs/web\";\nconst [d, setD] = createSignal(0);\nconst m = web.isServer ? createMemo(() => { setD(1); return 1; }) : null;",
        "const [d, setD] = createSignal(0);\nconst m = import.meta.env.SSR ? createMemo(() => { setD(1); return 1; }) : null;",
    ] {
        none(body);
    }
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
    assert!(check_in(RULE, source, false, solid_kernel::SourceType::jsx()).is_empty());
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
            "const [n, setN] = createSignal(0);\nfunction Bye() { setN(1); return <p />; }\nfunction App() { return <Bye />; }\nconst root = <App />;\nconst m = createMemo(() => { setN(2); return 1; });"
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
    // Still reported: a native element's children are created in place (c1), and Solid's own
    // `Show` and `Switch` (with its direct `Match` children) read theirs in their eager memos,
    // never in a cleanup (n8f).
    for body in [
        "function App() { return <div><Bye /></div>; }\nconst root = <App />;",
        "import { Show } from 'solid-js';\nfunction App() { return <div><Show when={n()} fallback={<b />}><Bye /></Show></div>; }\nconst root = <App />;",
        "import { Switch, Match } from '@solidjs/web';\nfunction App() { return <div><Switch><Match when={n()}><Bye /></Match></Switch></div>; }\nconst root = <App />;",
        "function App() { return <><Bye /></>; }\nconst root = <App />;",
        "function App() { return <div>{createMemo(() => { setN(2); return 'x'; })()}</div>; }\nconst root = <App />;",
    ] {
        let source = format!("{IMPORTS}{lib}{body}");
        assert_eq!(spans(&source, &check(RULE, &source)).len(), 1, "{body}");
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
/// A `Match` element written among the children (or a fragment's there) stays trusted.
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
        assert_eq!(spans(&source, &check(RULE, &source)).len(), 1, "{body}");
    }
}

/// Merge gate B3: `createComponent` always passes props (`props || {}`), so a component's
/// parameter default never runs. A compute function's does (`prev` is `undefined` at first).
#[test]
fn merge_gate_component_parameter_defaults_never_run() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nfunction Foo(props = (setN(1), {})) { return <p />; }\nconst root = <Foo />;\nconst m = createMemo((prev = (setN(2), 0)) => prev);"
        ),
        ["setN(2)"]
    );
}

/// The rule's own time on `IMPORTS` + `body`, with its report count (the analysis outside the
/// timer).
fn rule_time(body: &str) -> (std::time::Duration, usize) {
    use oxc_allocator::Allocator;
    use solid_kernel::Severity;
    use solid_semantic::AnalysisOptions;
    let source = format!("{IMPORTS}{body}");
    let allocator = Allocator::default();
    let module =
        solid_syntax::parse_source(&allocator, &source, solid_kernel::SourceType::jsx()).unwrap();
    let options = AnalysisOptions::default();
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).unwrap();
    let started = std::time::Instant::now();
    let found = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    (started.elapsed(), found.len())
}

/// Four times the input costs about four times as much when linear, sixteen when quadratic.
fn assert_linear(input: impl Fn(usize) -> String, small: usize) {
    let time = |count: usize| {
        let (elapsed, found) = rule_time(&input(count));
        assert_eq!(found, count);
        elapsed
    };
    time(small / 8);
    let first = time(small);
    let _ = time(small * 2);
    let large = time(small * 4);
    assert!(
        large < first * 9 + std::time::Duration::from_millis(30),
        "{small}: {first:?}, {}: {large:?}",
        small * 4
    );
}

/// Merge gate B2: the JSX containment test scanned every JSX element per write (8k: +29 ms,
/// 16k: +117, 32k: +369 in release). The rule's own cost now grows linearly.
#[test]
fn merge_gate_many_writes_and_jsx_are_linear() {
    assert_linear(
        |count| {
            let mut body = String::from("function C() {\nconst [n, setN] = createSignal(0);\n");
            for index in 0..count {
                body.push_str(&format!(
                    "const e{index} = <div>{{n()}}</div>; setN({index});\n"
                ));
            }
            body.push_str("return <p />;\n}\nconst root = <C />;");
            body
        },
        8_000,
    );
}

/// Whether a scope is created only here is decided once per scope: one component rendered by
/// many tags and holding many writes stays linear.
#[test]
fn many_tags_and_writes_of_one_component_are_linear() {
    assert_linear(
        |count| {
            let mut body = String::from("const [n, setN] = createSignal(0);\nfunction Foo() {\n");
            for index in 0..count {
                body.push_str(&format!("setN({index});\n"));
            }
            body.push_str("return <p />;\n}\nconst root = <>");
            for _ in 0..count {
                body.push_str("<Foo />");
            }
            body.push_str("</>;");
            body
        },
        8_000,
    );
}

/// Merge gate 5, B7: a `Show`'s, a `Switch`'s or a fragment `{…}`'s value is a memo's accessor.
/// Not held by a native element, it may reach another module, whose cleanup reads it while a
/// root is disposed in a flush (a foreign memo calling a disposer): the memo recomputes with the
/// guard down and the write runs without a throw (h2, h4, h13, h16, h20). Held by a native
/// element's `insert`, nothing else can read it (k1, k2, p10 still reported, and throw).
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
        assert_eq!(spans(&source, &check(RULE, &source)).len(), 1, "{body}");
    }
}

/// Merge gate B3 (p85) and the mode facts: a write the client build never runs is silent; one
/// under runtime data or an environment test the development build may pass is reported.
#[test]
fn writes_the_client_build_never_runs_are_silent() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst DEBUG = false;\nconst a = createMemo(() => { return 1; setN(1); });\nconst b = createMemo(() => { if (false) setN(2); return 1; });\nconst c = createMemo(() => { if (DEBUG) setN(3); return 1; });\nconst d = createMemo(() => { if (typeof window === \"undefined\") setN(4); return 1; });\nconst e = createMemo(() => { if (n()) setN(5); return 1; });\nconst f = createMemo(() => { if (import.meta.env.DEV) setN(6); return 1; });\nconst g = createMemo(() => { if (n()) { return 1; } else { throw 0; } setN(7); });"
        ),
        ["setN(5)", "setN(6)"]
    );
}

/// sol-pr76 §1, §3, §6: a write that does run is reported though a dead range is near it: in a
/// `switch` case's test that matches nothing, under a fold through a built-in a program may
/// replace, after a jump a finalizer cancels; a function declared in another case too.
#[test]
fn writes_near_dead_code_that_do_run_are_reported() {
    assert_eq!(
        found(
            "const [n, setN] = createSignal(0);\nconst a = createMemo(() => { switch (0) { case (setN(1), 1): break; } return 1; });\nconst b = createMemo(() => { if (String(\"\")) setN(2); return 1; });\nconst c = createMemo(() => { if (\" \".trim()) setN(3); return 1; });\nconst d = createMemo(() => { out: { try { return 1; } finally { break out; } } setN(4); return 1; });\nconst e = createMemo(() => { while (true) { try { break; } finally { return 1; } } setN(5); return 1; });\nconst f = createMemo(() => { switch (0) { case 0: break; case (setN(6), 1): break; } return 1; });"
        ),
        ["setN(1)", "setN(2)", "setN(3)", "setN(4)"]
    );
}

mod support;
use support::*;

const RULE: &str = "solid/components-return-once";

#[test]
fn early_return() {
    let source = "function Profile(props) {\n  if (!props.user) return <p>Loading</p>;\n  return <h1>{props.user.name}</h1>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["return <p>Loading</p>;"]);
    // A guard right before the final return: see `a_guard_before_the_final_return`.
    assert_eq!(diagnostics[0].suggestions.len(), 2);
}

#[test]
fn ternary_to_show_or_fragment() {
    let source = "function Profile(props) {\n  return props.user ? <h1>{props.user.name}</h1> : <p>Loading</p>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(
        spans(source, &diagnostics),
        ["props.user ? <h1>{props.user.name}</h1> : <p>Loading</p>"]
    );
    assert_eq!(diagnostics[0].suggestions.len(), 2);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "function Profile(props) {\n  return <Show when={props.user} fallback={<p>Loading</p>}><h1>{props.user.name}</h1></Show>;\n}"
    );
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 1),
        "function Profile(props) {\n  return <>{props.user ? <h1>{props.user.name}</h1> : <p>Loading</p>}</>;\n}"
    );
}

#[test]
fn ternary_with_nothing() {
    let source = "const A = (props) => { return props.hidden ? null : <i>{props.label}</i>; };";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "const A = (props) => { return <Show when={!(props.hidden)}><i>{props.label}</i></Show>; };"
    );
    // An empty fragment is nothing too; a non-JSX branch becomes an expression child.
    let source = "const A = (props) => { return props.on ? props.label : <></>; };";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "const A = (props) => { return <Show when={props.on}>{props.label}</Show>; };"
    );
}

#[test]
fn nested_ternary_to_switch() {
    let source = "function S(props) {\n  return props.a ? <A /> : props.b ? <B /> : <C />;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "function S(props) {\n  return <Switch fallback={<C />}>\n<Match when={props.a}><A /></Match>\n<Match when={props.b}><B /></Match>\n</Switch>;\n}"
    );
}

#[test]
fn logical() {
    let source = "function A(props) { return props.open && <dialog>{props.children}</dialog>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "function A(props) { return <Show when={props.open}><dialog>{props.children}</dialog></Show>; }"
    );
    let source = "function A(props) { return props.content || <Empty />; }";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics[0].suggestions.len(), 1);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "function A(props) { return <>{props.content || <Empty />}</>; }"
    );
}

#[test]
fn show_only_where_it_is_the_built_in() {
    // A local `Show` that is not Solid's: only the fragment.
    let source =
        "import { Show } from './ui';\nfunction A(props) { return props.a ? <i /> : <b />; }";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics[0].suggestions.len(), 1);
    assert!(diagnostics[0].suggestions[0].message.contains("fragment"));
    // Solid's own import is fine.
    let source =
        "import { Show } from 'solid-js';\nfunction A(props) { return props.a ? <i /> : <b />; }";
    assert_eq!(check(RULE, source)[0].suggestions.len(), 2);
}

#[test]
fn not_reported() {
    for source in [
        // One final return of JSX; declarations after it.
        "function A(props) { const x = 1; return <i>{x}</i>; function helper() { return 1; } }",
        // Returns in nested functions.
        "function A(props) { const f = () => { if (a) return 1; return 2; }; return <i onClick={f} />; }",
        // Render props and callbacks may return early.
        "function A(props) { return <For each={props.items}>{(item) => { if (!item) return null; return <i />; }}</For>; }",
        "const memo = createMemo(() => (a() ? <i /> : <b />));",
        "function A(props) { const view = createMemo(() => { if (!props.a) return <i />; return <b />; }); return <>{view()}</>; }",
        // Lowercase helpers are not components.
        "function renderItem(item) { if (!item) return null; return <i />; }",
        // An expression-bodied arrow.
        "const A = (props) => (props.a ? <i /> : <b />);",
        // Not a component: no JSX of its own.
        "function Util(a) { if (a) return 1; return 2; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn methods_are_not_components() {
    for source in [
        "class View { render() { if (!this.ready) return <i />; return <b />; } }",
        "class View { Render = () => { if (!this.ready) return <i />; return <b />; }; }",
        "const view = { Render() { if (!a) return <i />; return <b />; }, get Body() { return a ? <i /> : <b />; } };",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn iife_is_not_a_component() {
    assert_none(
        RULE,
        "function A(props) { return <div>{(() => { if (props.error) return <i />; return <b />; })()}</div>; }",
    );
}

#[test]
fn a_guard_before_the_final_return() {
    let source = "function Profile(props) {\n  const name = () => props.user.name;\n  if (!props.user) {\n    return <Spinner />;\n  }\n  return <p>{name()}</p>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "function Profile(props) {\n  const name = () => props.user.name;\n  return <Show when={!props.user} fallback={<p>{name()}</p>}><Spinner /></Show>;\n}"
    );
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 1),
        "function Profile(props) {\n  const name = () => props.user.name;\n  return <>{!props.user ? <Spinner /> : <p>{name()}</p>}</>;\n}"
    );
    // Nothing on one side: `<Show>` without a fallback, or on the negated condition.
    for (source, show) in [
        (
            "function A(props) { if (props.hidden) return null; return <i />; }",
            "function A(props) { return <Show when={!(props.hidden)}><i /></Show>; }",
        ),
        (
            "function A(props) { if (props.open) return <i />; return; }",
            "function A(props) { return <Show when={props.open}><i /></Show>; }",
        ),
        (
            "function A(props) { if ((x = props.v)) return x; return <b />; }",
            "function A(props) { return <Show when={(x = props.v)} fallback={<b />}>{x}</Show>; }",
        ),
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(fixed_by(RULE, source, &diagnostics[0], 0), show, "{source}");
    }
}

#[test]
fn an_early_return_without_a_fix() {
    for source in [
        // Something runs between the guard and the final return.
        "function A(props) { if (props.a) return <i />; track(); return <b />; }",
        // An `else`, more than the return in it, two early returns, a nested return.
        "function A(props) { if (props.a) return <i />; else log(); return <b />; }",
        "function A(props) { if (props.a) { log(); return <i />; } return <b />; }",
        "function A(props) { if (props.a) return <i />; if (props.b) return <u />; return <b />; }",
        "function A(props) { for (const x of props.xs) { if (x) return <i />; } return <b />; }",
    ] {
        let diagnostics = check(RULE, source);
        assert!(!diagnostics.is_empty(), "{source}");
        assert!(
            diagnostics
                .iter()
                .all(|diagnostic| diagnostic.suggestions.is_empty()),
            "{source}"
        );
    }
}

/// A condition whose value never changes decides the branch once and for all: a runtime oracle
/// flipping every reactive source saw the same DOM as the condition moved into JSX.
#[test]
fn conditions_that_never_change_not_reported() {
    for source in [
        "function A() { if (typeof window === 'undefined') return null; return <i />; }",
        "import { isServer } from '@solidjs/web';\nfunction A() { if (isServer) { return <b />; } return <i />; }",
        "const SSR = typeof document === 'undefined';\nfunction A() { if (SSR) return null; return <i />; }",
        "function A() { const flag = true; if (!flag) return null; return <i />; }",
        "const DEBUG = false;\nfunction A() { if (DEBUG) { if (DEBUG === undefined) return <b />; } return <i />; }",
        "function A() { const flag = true; return flag ? <b /> : <i />; }",
        "function A() { return typeof window !== 'undefined' && <i />; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn conditions_that_may_change_stay_reported() {
    for source in [
        // A snapshot of a reactive read, a parameter, a call, a member, an import from elsewhere.
        "function A(props) { const on = props.on; if (!on) return null; return <i />; }",
        "function A({ on }) { if (!on) return null; return <i />; }",
        "function A() { if (untrack(() => on())) return null; return <i />; }",
        "function A() { if (import.meta.env.SSR) return null; return <i />; }",
        "import { enabled } from './flags';\nfunction A() { if (!enabled) return null; return <i />; }",
        "function A() { let flag = true; if (!flag) return null; return <i />; }",
        // A global's value (undeclared here: it may be anything).
        "function A() { if (condition) return null; return <i />; }",
        // A static test inside a dynamic one, or a loop, `switch` or `try` deciding.
        "const DEBUG = true;\nfunction A(props) { if (props.a) { if (DEBUG) return <b />; } return <i />; }",
        "const DEBUG = true;\nfunction A() { for (const x of [1]) { if (DEBUG) return <b>{x}</b>; } return <i />; }",
        "const MODE = 1;\nfunction A() { switch (MODE) { case 1: return <b />; } return <i />; }",
        "function A(props) { const flag = true; return flag && props.a ? <b /> : <i />; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// PR #68 review, findings 1 and 2: guards Solid 2.0.4 shows are reactive (the original stays
/// on its first branch after the signal changes, the fragment form switches). A function
/// passed on from a literal can be given a getter; a spread copies a conversion method; a
/// constant object may hold one; `typeof` of a global nobody's host defines runs its accessor.
#[test]
fn guards_that_run_user_code_stay_reported() {
    let prelude =
        "import { createSignal } from 'solid-js';\nconst [s, set] = createSignal(true);\n";
    for body in [
        "const o = { f() {} };\nconst alias = o.f;\nObject.defineProperty(alias, 'x', { get: s });\nexport function App() { if (o.f.x) return <div>A</div>; return <div>B</div>; }",
        "const o = Object.freeze({ f() {} });\nconst alias = o.f;\nObject.defineProperty(alias, 'x', { get: s });\nexport function App() { if (o.f.x) return <div>A</div>; return <div>B</div>; }",
        "const o = [function () {}];\nconst alias = o[0];\nObject.defineProperty(alias, 'x', { get: s });\nexport function App() { if (o[0].x) return <div>A</div>; return <div>B</div>; }",
        "export function App() { if (String({ ...{ toString: () => (s() ? 'yes' : '') } })) return <div>A</div>; return <div>B</div>; }",
        "export function App() { if (String({ __proto__: { toString: () => (s() ? 'yes' : '') } })) return <div>A</div>; return <div>B</div>; }",
        "export function App() { if (Boolean({ ...{ get x() { return s(); } } })) return <div>A</div>; return <div>B</div>; }",
        "const hook = { toString: () => (s() ? 'yes' : '') };\nexport function App() { if (`${hook}`) return <div>A</div>; return <div>B</div>; }",
        "Object.defineProperty(globalThis, 'PR68Global', { get: s, configurable: true });\nexport function App() { if (typeof PR68Global === 'boolean') return <div>A</div>; return <div>B</div>; }",
    ] {
        let source = format!("{prelude}{body}");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    // The closed forms beside them stay silent.
    for body in [
        "const o = { on: true, f() {} };\nexport function App() { if (o.on) return <div>A</div>; return <div>B</div>; }",
        "const o = { on: true, f() {} };\nexport function App() { if (o.f.x) return <div>A</div>; return <div>B</div>; }",
        "export function App() { if (String({ a: 1 })) return <div>A</div>; return <div>B</div>; }",
    ] {
        let source = format!("{prelude}{body}");
        assert_none(RULE, &source);
    }
}

mod support;
use support::*;

const RULE: &str = "solid/components-return-once";

#[test]
fn early_return() {
    let source = "function Profile(props) {\n  if (!props.user) return <p>Loading</p>;\n  return <h1>{props.user.name}</h1>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["return <p>Loading</p>;"]);
    // A guard right before the final return: see `a_guard_before_the_final_return`. Its final
    // return reads `props.user`, which the condition narrows: the fragment alone (#124).
    assert_eq!(diagnostics[0].suggestions.len(), 1);
}

#[test]
fn ternary_to_show_or_fragment() {
    let source = "function Profile(props) {\n  return props.ready ? <h1>{props.name}</h1> : <p>Loading</p>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(
        spans(source, &diagnostics),
        ["props.ready ? <h1>{props.name}</h1> : <p>Loading</p>"]
    );
    assert_eq!(diagnostics[0].suggestions.len(), 2);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nfunction Profile(props) {\n  return <Show when={props.ready} fallback={<p>Loading</p>}><h1>{props.name}</h1></Show>;\n}"
    );
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 1),
        "function Profile(props) {\n  return <>{props.ready ? <h1>{props.name}</h1> : <p>Loading</p>}</>;\n}"
    );
}

#[test]
fn ternary_with_nothing() {
    let source = "const A = (props) => { return props.hidden ? null : <i>{props.label}</i>; };";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nconst A = (props) => { return <Show when={!(props.hidden)}><i>{props.label}</i></Show>; };"
    );
    // An empty fragment is nothing too; a branch that is never a function becomes an
    // expression child.
    let source = "const A = (props) => { return props.on ? `${props.label}` : <></>; };";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nconst A = (props) => { return <Show when={props.on}>{`${props.label}`}</Show>; };"
    );
}

/// F2 (crates/solid_fuzz README): a branch that may be a function is no `<Show>` or `<Match>`
/// child, which would make it a render callback (called with the condition's accessor) where
/// the component returned it for the runtime to call with no argument. The fragment keeps it a
/// value.
#[test]
fn a_branch_that_may_be_a_function_is_no_show_child() {
    for (source, fragment) in [
        (
            "const A = (props) => { return props.on ? props.label : <></>; };",
            "const A = (props) => { return <>{props.on ? props.label : <></>}</>; };",
        ),
        (
            "function A(props) { if ((x = props.v)) return x; return <b />; }",
            "function A(props) { return <>{(x = props.v) ? x : <b />}</>; }",
        ),
        (
            "function A(props) { if (props.on) return props.render; return <i />; }",
            "function A(props) { return <>{props.on ? props.render : <i />}</>; }",
        ),
        (
            "function A(props) { const b = <b />; return props.on && props.label; }",
            "function A(props) { const b = <b />; return <>{props.on && props.label}</>; }",
        ),
        (
            "function S(props) {\n  return props.a ? <A /> : props.b ? props.label : <C />;\n}",
            "function S(props) {\n  return <>{props.a ? <A /> : props.b ? props.label : <C />}</>;\n}",
        ),
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        let messages: Vec<&str> = diagnostics[0]
            .suggestions
            .iter()
            .map(|suggestion| suggestion.message.as_str())
            .collect();
        assert_eq!(messages.len(), 1, "{source}: {messages:?}");
        assert_eq!(
            fixed_by(RULE, source, &diagnostics[0], 0),
            fragment,
            "{source}"
        );
    }
}

#[test]
fn nested_ternary_to_switch() {
    let source = "function S(props) {\n  return props.a ? <A /> : props.b ? <B /> : <C />;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Switch, Match } from \"solid-js\";\nfunction S(props) {\n  return <Switch fallback={<C />}>\n<Match when={props.a}><A /></Match>\n<Match when={props.b}><B /></Match>\n</Switch>;\n}"
    );
}

#[test]
fn logical() {
    let source = "function A(props) { return props.open && <dialog>{props.children}</dialog>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nfunction A(props) { return <Show when={props.open}><dialog>{props.children}</dialog></Show>; }"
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
        "import { Show } from \"solid-js\";\nfunction Profile(props) {\n  const name = () => props.user.name;\n  return <Show when={!props.user} fallback={<p>{name()}</p>}><Spinner /></Show>;\n}"
    );
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 1),
        "function Profile(props) {\n  const name = () => props.user.name;\n  return <>{!props.user ? <Spinner /> : <p>{name()}</p>}</>;\n}"
    );
    // Nothing on one side: `<Show>` without a fallback, or on the negated condition.
    for (source, show) in [
        (
            "function A(props) { if (props.hidden) return null; return <i />; }",
            "import { Show } from \"solid-js\";\nfunction A(props) { return <Show when={!(props.hidden)}><i /></Show>; }",
        ),
        (
            "function A(props) { if (props.open) return <i />; return; }",
            "import { Show } from \"solid-js\";\nfunction A(props) { return <Show when={props.open}><i /></Show>; }",
        ),
        (
            "function A(props) { if ((x = props.v)) return <i />; return <b />; }",
            "import { Show } from \"solid-js\";\nfunction A(props) { return <Show when={(x = props.v)} fallback={<b />}><i /></Show>; }",
        ),
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(fixed_by(RULE, source, &diagnostics[0], 0), show, "{source}");
    }
}

/// #124: a `<Show>`'s or `<Match>`'s child is typed outside the condition, so a branch that
/// reads what the condition narrows would lose the narrowing (`tsc --strict`: TS2604, TS18048,
/// TS2349, TS2339, TS18046 on these). The fragment keeps the conditional, which narrows.
#[test]
fn a_branch_reading_what_the_condition_narrows_keeps_the_fragment() {
    for (source, fragment) in [
        // An identifier (the issue's `RootComp`), in a guard.
        (
            "function A(props) { const RootComp = props.root; if (RootComp) return <RootComp />; return null; }",
            "function A(props) { const RootComp = props.root; return <>{RootComp ? <RootComp /> : null}</>; }",
        ),
        // A member chain, read as a tag and as a value.
        (
            "function A(props) { return props.icon ? <props.icon size={2} /> : <span />; }",
            "function A(props) { return <>{props.icon ? <props.icon size={2} /> : <span />}</>; }",
        ),
        (
            "function A(props) { return props.a.b ? <i>{props.a.b.c}</i> : null; }",
            "function A(props) { return <>{props.a.b ? <i>{props.a.b.c}</i> : null}</>; }",
        ),
        // `!== undefined`, in a guard.
        (
            "function A(props) { if (props.user !== undefined) return <h1>{props.user.name}</h1>; return <p />; }",
            "function A(props) { return <>{props.user !== undefined ? <h1>{props.user.name}</h1> : <p />}</>; }",
        ),
        // `typeof … === \"function\"`, the fallback narrowed too.
        (
            "function A(props) { return typeof props.render === \"function\" ? <div>{props.render()}</div> : <i>{props.render.length}</i>; }",
            "function A(props) { return <>{typeof props.render === \"function\" ? <div>{props.render()}</div> : <i>{props.render.length}</i>}</>; }",
        ),
        // `&&`.
        (
            "function A(props) { return props.item && <b>{props.item.title}</b>; }",
            "function A(props) { return <>{props.item && <b>{props.item.title}</b>}</>; }",
        ),
        // `instanceof`, a type guard's argument, `in`.
        (
            "function A(props) { const e = props.error; return e instanceof Error ? <i>{e.message}</i> : <b />; }",
            "function A(props) { const e = props.error; return <>{e instanceof Error ? <i>{e.message}</i> : <b />}</>; }",
        ),
        (
            "function A(props) { return isUser(props.who) ? <i>{props.who.name}</i> : <b />; }",
            "function A(props) { return <>{isUser(props.who) ? <i>{props.who.name}</i> : <b />}</>; }",
        ),
        (
            "function A(props) { const r = props.r; return \"error\" in r ? <i>{r.error}</i> : <b />; }",
            "function A(props) { const r = props.r; return <>{\"error\" in r ? <i>{r.error}</i> : <b />}</>; }",
        ),
        // A discriminant narrows its object: by truthiness (not on the props), by a comparison
        // with a literal (on the props too).
        (
            "function A(props) { const r = props.result; return r.ok ? <b>{r.value}</b> : <i>{r.error}</i>; }",
            "function A(props) { const r = props.result; return <>{r.ok ? <b>{r.value}</b> : <i>{r.error}</i>}</>; }",
        ),
        (
            "function A(props) { return props.kind === \"a\" ? <b>{props.a}</b> : <i>{props.b}</i>; }",
            "function A(props) { return <>{props.kind === \"a\" ? <b>{props.a}</b> : <i>{props.b}</i>}</>; }",
        ),
        // A branch reading what holds the narrowed member, or reading it in a callback.
        (
            "function A(props) { return props.user ? <Card {...props} /> : null; }",
            "function A(props) { return <>{props.user ? <Card {...props} /> : null}</>; }",
        ),
        (
            "function A(props) { return props.user ? <i onClick={() => save(props.user.id)} /> : null; }",
            "function A(props) { return <>{props.user ? <i onClick={() => save(props.user.id)} /> : null}</>; }",
        ),
        // A chain: no `<Switch>`.
        (
            "function A(props) { return props.a ? <i>{props.a.x}</i> : props.b ? <b>{props.b.y}</b> : null; }",
            "function A(props) { return <>{props.a ? <i>{props.a.x}</i> : props.b ? <b>{props.b.y}</b> : null}</>; }",
        ),
    ] {
        let diagnostics = check(RULE, source);
        let fixes: Vec<_> = diagnostics[0]
            .suggestions
            .iter()
            .map(|suggestion| suggestion.message.as_str())
            .collect();
        assert_eq!(fixes.len(), 1, "{source}: {fixes:?}");
        assert_eq!(
            fixed_by(RULE, source, &diagnostics[0], 0),
            fragment,
            "{source}"
        );
    }
    // Still `<Show>`: the branches read nothing the condition narrows (a props member's
    // truthiness narrows the member, not the props; a call's result is never narrowed; `x !==
    // undefined` narrows `x`, not `undefined`; `s.a.on` may narrow `s.a`, not `s`).
    for (source, show) in [
        (
            "function A(props) { return props.open && <dialog>{props.children}</dialog>; }",
            "import { Show } from \"solid-js\";\nfunction A(props) { return <Show when={props.open}><dialog>{props.children}</dialog></Show>; }",
        ),
        (
            "function A(props) { return !props.post() ? <p /> : <h2>{props.post().title}</h2>; }",
            "import { Show } from \"solid-js\";\nfunction A(props) { return <Show when={!props.post()} fallback={<h2>{props.post().title}</h2>}><p /></Show>; }",
        ),
        (
            "function A(props) { const v = props.v; return v !== undefined ? <i>{props.w}</i> : <b>{undefined}</b>; }",
            "import { Show } from \"solid-js\";\nfunction A(props) { const v = props.v; return <Show when={v !== undefined} fallback={<b>{undefined}</b>}><i>{props.w}</i></Show>; }",
        ),
        (
            "function A(props) { const s = props.s; return s.a.on ? <i>{s.b}</i> : null; }",
            "import { Show } from \"solid-js\";\nfunction A(props) { const s = props.s; return <Show when={s.a.on}><i>{s.b}</i></Show>; }",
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

/// #104: the build's environment is one value per build (the bundler replaces
/// `import.meta.env.NAME`), so a return it decides is decided once and for all: Solid 2.0.4
/// renders the same DOM with the condition in JSX (`solid_equiv`'s probe, both builds).
#[test]
fn the_build_environment_never_changes() {
    for source in [
        // codeimage `UmamiScript.tsx`.
        "export function Umami() {\n  const id = import.meta.env.VITE_ID;\n  if (!id) return null;\n  return <script data-id={id} />;\n}",
        "function A() { if (!import.meta.env.VITE_ID) return null; return <i />; }",
        "function A() { if (import.meta.env.SSR) return null; return <i />; }",
        "function A() { if (import.meta.env.DEV && !import.meta.env.PROD) return <b />; return <i />; }",
        "function A() { if (import.meta.env.MODE === 'test') return <b />; return <i />; }",
        "function A() { if (import.meta.env.VITE_X == null) return <b />; return <i />; }",
        "function A() { return import.meta.env.DEV ? <b /> : <i />; }",
        "function A() { return (import.meta.env.MODE as string) !== 'x' && <i />; }",
        "const mode = import.meta.env.MODE;\nconst DEBUG = true;\nfunction A() { if (DEBUG || mode === 'dev') return <b />; return <i />; }",
    ] {
        assert_none(RULE, source);
    }
    // Not the build's environment, or a reactive part beside it.
    for source in [
        "function A() { if (import.meta.url) return null; return <i />; }",
        "function A() { if (import.meta.hot) return null; return <i />; }",
        "function A() { if (import.meta.env) return null; return <i />; }",
        "function A() { if (import.meta.env.VITE_X.length) return null; return <i />; }",
        "function A() { if (import.meta.env?.VITE_X) return null; return <i />; }",
        "function A() { if (import.meta.env['VITE_X']) return null; return <i />; }",
        "function A() { let id = import.meta.env.VITE_ID; if (!id) return null; return <i />; }",
        "function A(props) { if (import.meta.env.DEV && props.debug) return <b />; return <i />; }",
        "function A() { if (import.meta.env.VITE_N > 1) return <b />; return <i />; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// #104: a function that is an object literal's property under a lowercase key is named like a
/// helper, not a component (as a lowercase declarator is): codeimage `sections.tsx` calls such
/// a `control` inside a JSX child, which re-runs it on every change it reads.
#[test]
fn lowercase_object_properties_are_not_components() {
    for source in [
        "const RELEASES = [{ id: 'a', where: null }, { id: 'b', where: 'x' }];\nexport const rows = RELEASES.map((h) => ({\n  control: () => {\n    if (h.where === null) return;\n    return <button>{h.id}</button>;\n  },\n}));\nexport function Row(props) { return <div>{props.row.control()}</div>; }",
        // The same with a store row: the call in the JSX child re-runs on its writes, so the
        // original switches branches as `<Show>` would (Solid 2.0.4).
        "import { createStore } from 'solid-js';\nconst [releases] = createStore([{ id: 'a', where: null }]);\nexport const rows = [0].map((i) => ({ control: () => { const h = releases[i]; if (h.where === null) return; return <button>{h.id}</button>; } }));",
        "const view = { render: function () { if (!a) return <i />; return <b />; }, 'body': () => (a ? <i /> : <b />) };",
    ] {
        assert_none(RULE, source);
    }
    // A PascalCase key (`<ui.Card />`), a named function expression with a PascalCase name, a
    // computed key: still components.
    for source in [
        // (A value not proven constant: `title='x'` at its only tag is a constant, audit 3 FP-4.)
        "const ui = { Card: (props) => { if (!props.title) return null; return <b>{props.title}</b>; } };\nexport const App = (p) => <ui.Card title={p.title} />;",
        "const ui = { card: function Card(props) { if (!props.title) return null; return <b />; } };",
        "const ui = { [name]: (props) => { if (!props.title) return null; return <b />; } };",
        // Passed to a call, or a key naming a component: code that renders it may get it
        // (TanStack Router's `createFileRoute(…)({ errorComponent })`).
        "export const Route = createFileRoute('/a')({ errorComponent: (props) => { if (props.error.message === 'x') return <Login />; return <b />; } });",
        "const options = { pendingComponent: (props) => { if (!props.title) return null; return <b />; } };",
        "const options = { component: (props) => { if (!props.title) return null; return <b />; } };",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// #109 (`solid_semantic::calls::FunctionUse`): a lowercase key a member tag or a `<Dynamic
/// component>` renders is a component, run once. Rows and calls keep the shape rule (opus-pr116
/// B1e, B2a): a `<For>` row and a call in setup code run once, untracked, so their early return
/// never re-evaluates.
#[test]
fn rendered_lowercase_keys_and_untracked_runs() {
    for source in [
        "const rows = { item: (props) => { if (!props.label) return null; return <li>{props.label}</li>; } };\nexport function List(props) { return <ul><rows.item label={props.label} /></ul>; }",
        "import { Dynamic } from '@solidjs/web';\nconst icons = { close: (props) => { if (!props.size) return null; return <svg width={props.size} />; } };\nexport function Button(props) { return <Dynamic component={icons.close} size={props.size} />; }",
        // B1e: a `<For>` row.
        "import { For } from 'solid-js';\nconst Row = (item) => { if (!item.ok) return <li>OLD</li>; return <li>{item.label}</li>; };\nexport const App = (props) => <ul><For each={props.items}>{Row}</For></ul>;",
        // B2a: called once in setup code with a primitive argument.
        "import { createSignal } from 'solid-js';\nconst [user, setUser] = createSignal('OLD');\nfunction Card({ title }) { if (user() === 'OLD') return <h1>OLD</h1>; return <h1>{title}</h1>; }\nexport function App() { const c = Card({ title: 'NEW' }); return <div>{c}</div>; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

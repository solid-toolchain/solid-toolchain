mod support;
use solid_kernel::SourceType;
use solid_semantic::host::RenderConfig;
use support::*;

const RULE: &str = "solid/components-return-once";

#[test]
fn early_return() {
    let source = "export function Profile(props) {\n  if (!props.user) return <p>Loading</p>;\n  return <h1>{props.user.name}</h1>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["return <p>Loading</p>;"]);
    // A guard right before the final return: see `a_guard_before_the_final_return`. Its final
    // return reads `props.user`, which the condition narrows: the fragment alone (#124).
    assert_eq!(diagnostics[0].suggestions.len(), 1);
}

#[test]
fn ternary_to_show_or_fragment() {
    let source = "export function Profile(props) {\n  return props.ready ? <h1>{props.name}</h1> : <p>Loading</p>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(
        spans(source, &diagnostics),
        ["props.ready ? <h1>{props.name}</h1> : <p>Loading</p>"]
    );
    assert_eq!(diagnostics[0].suggestions.len(), 2);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nexport function Profile(props) {\n  return <Show when={props.ready} fallback={<p>Loading</p>}><h1>{props.name}</h1></Show>;\n}"
    );
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 1),
        "export function Profile(props) {\n  return <>{props.ready ? <h1>{props.name}</h1> : <p>Loading</p>}</>;\n}"
    );
}

#[test]
fn ternary_with_nothing() {
    let source = "export function A(props) { return props.hidden ? null : <i>{props.label}</i>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={!(props.hidden)}><i>{props.label}</i></Show>; }"
    );
    // An empty fragment is nothing too; a branch that is never a function becomes an
    // expression child.
    let source = "export function A(props) { return props.on ? `${props.label}` : <></>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={props.on}>{`${props.label}`}</Show>; }"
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
            "export const A = (props) => { return props.on ? props.label : <></>; };",
            "export const A = (props) => { return <>{props.on ? props.label : <></>}</>; };",
        ),
        (
            "let x;\nexport function A(props) { if ((x = props.v)) return x; return <b />; }",
            "let x;\nexport function A(props) { return <>{(x = props.v) ? x : <b />}</>; }",
        ),
        (
            "export function A(props) { if (props.on) return props.render; return <i />; }",
            "export function A(props) { return <>{props.on ? props.render : <i />}</>; }",
        ),
        (
            "export function A(props) { const b = <b />; return props.on && props.label; }",
            "export function A(props) { const b = <b />; return <>{props.on && props.label}</>; }",
        ),
        (
            "export function S(props) {\n  return props.a ? <A /> : props.b ? props.label : <C />;\n}",
            "export function S(props) {\n  return <>{props.a ? <A /> : props.b ? props.label : <C />}</>;\n}",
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
    let source =
        "export function S(props) {\n  return props.a ? <A /> : props.b ? <B /> : <C />;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Switch, Match } from \"solid-js\";\nexport function S(props) {\n  return <Switch fallback={<C />}>\n<Match when={props.a}><A /></Match>\n<Match when={props.b}><B /></Match>\n</Switch>;\n}"
    );
}

#[test]
fn logical() {
    // `<Show>` for `&&` only where the left renders nothing whenever it is falsy: `{0 && x}`
    // renders `0`, `<Show when={0}>` nothing. A prop may be `0` or `""`: the fragment only.
    let source =
        "export function A(props) { return props.open && <dialog>{props.children}</dialog>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics[0].suggestions.len(), 1, "{source}");
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "export function A(props) { return <>{props.open && <dialog>{props.children}</dialog>}</>; }"
    );
    let source =
        "export function A(props) { return !props.closed && <dialog>{props.children}</dialog>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={!props.closed}><dialog>{props.children}</dialog></Show>; }"
    );
    let source = "export function A(props) { return props.content || <Empty />; }";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics[0].suggestions.len(), 1);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "export function A(props) { return <>{props.content || <Empty />}</>; }"
    );
}

#[test]
fn show_only_where_it_is_the_built_in() {
    // A local `Show` that is not Solid's: only the fragment.
    let source = "import { Show } from './ui';\nexport function A(props) { return props.a ? <i /> : <b />; }";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics[0].suggestions.len(), 1);
    assert!(diagnostics[0].suggestions[0].message.contains("fragment"));
    // Solid's own import is fine.
    let source = "import { Show } from 'solid-js';\nexport function A(props) { return props.a ? <i /> : <b />; }";
    assert_eq!(check(RULE, source)[0].suggestions.len(), 2);
}

#[test]
fn not_reported() {
    for source in [
        // One final return of JSX; declarations after it.
        "export function A(props) { const x = 1; return <i>{x}</i>; function helper() { return 1; } }",
        // Returns in nested functions.
        "export function A(props) { const f = () => { if (a) return 1; return 2; }; return <i onClick={f} />; }",
        // Render props and callbacks may return early.
        "export function A(props) { return <For each={props.items}>{(item) => { if (!item) return null; return <i />; }}</For>; }",
        "const memo = createMemo(() => (a() ? <i /> : <b />));",
        "export function A(props) { const view = createMemo(() => { if (!props.a) return <i />; return <b />; }); return <>{view()}</>; }",
        // Lowercase helpers are not components.
        "function renderItem(item) { if (!item) return null; return <i />; }",
        // An expression-bodied arrow.
        "export const A = (props) => (props.a ? <i /> : <b />);",
        // Not a component: no JSX of its own.
        "export function Util(a) { if (a) return 1; return 2; }",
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
        "export function A(props) { return <div>{(() => { if (props.error) return <i />; return <b />; })()}</div>; }",
    );
}

#[test]
fn a_guard_before_the_final_return() {
    let source = "export function Profile(props) {\n  const name = () => props.user.name;\n  if (!props.user) {\n    return <Spinner />;\n  }\n  return <p>{name()}</p>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 0),
        "import { Show } from \"solid-js\";\nexport function Profile(props) {\n  const name = () => props.user.name;\n  return <Show when={!props.user} fallback={<p>{name()}</p>}><Spinner /></Show>;\n}"
    );
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 1),
        "export function Profile(props) {\n  const name = () => props.user.name;\n  return <>{!props.user ? <Spinner /> : <p>{name()}</p>}</>;\n}"
    );
    // Nothing on one side: `<Show>` without a fallback, or on the negated condition.
    for (source, show) in [
        (
            "export function A(props) { if (props.hidden) return null; return <i />; }",
            "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={!(props.hidden)}><i /></Show>; }",
        ),
        (
            "export function A(props) { if (props.open) return <i />; return; }",
            "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={props.open}><i /></Show>; }",
        ),
        (
            "export function A(props) { if ((x = props.v)) return <i />; return <b />; }",
            "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={(x = props.v)} fallback={<b />}><i /></Show>; }",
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
        // A member chain, read as a tag and as a value.
        (
            "export function A(props) { return props.icon ? <props.icon size={2} /> : <span />; }",
            "export function A(props) { return <>{props.icon ? <props.icon size={2} /> : <span />}</>; }",
        ),
        (
            "export function A(props) { return props.a.b ? <i>{props.a.b.c}</i> : null; }",
            "export function A(props) { return <>{props.a.b ? <i>{props.a.b.c}</i> : null}</>; }",
        ),
        // `!== undefined`, in a guard.
        (
            "export function A(props) { if (props.user !== undefined) return <h1>{props.user.name}</h1>; return <p />; }",
            "export function A(props) { return <>{props.user !== undefined ? <h1>{props.user.name}</h1> : <p />}</>; }",
        ),
        // `typeof … === \"function\"`, the fallback narrowed too.
        (
            "export function A(props) { return typeof props.render === \"function\" ? <div>{props.render()}</div> : <i>{props.render.length}</i>; }",
            "export function A(props) { return <>{typeof props.render === \"function\" ? <div>{props.render()}</div> : <i>{props.render.length}</i>}</>; }",
        ),
        // `&&`.
        (
            "export function A(props) { return props.item && <b>{props.item.title}</b>; }",
            "export function A(props) { return <>{props.item && <b>{props.item.title}</b>}</>; }",
        ),
        // `instanceof`, a type guard's argument, `in`.
        (
            "export function A(props) { return isUser(props.who) ? <i>{props.who.name}</i> : <b />; }",
            "export function A(props) { return <>{isUser(props.who) ? <i>{props.who.name}</i> : <b />}</>; }",
        ),
        (
            "export function A(props) { const r = props.r; return \"error\" in r ? <i>{r.error}</i> : <b />; }",
            "export function A(props) { const r = props.r; return <>{\"error\" in r ? <i>{r.error}</i> : <b />}</>; }",
        ),
        // A discriminant narrows its object: by truthiness (not on the props), by a comparison
        // with a literal (on the props too).
        (
            "export function A(props) { const r = props.result; return r.ok ? <b>{r.value}</b> : <i>{r.error}</i>; }",
            "export function A(props) { const r = props.result; return <>{r.ok ? <b>{r.value}</b> : <i>{r.error}</i>}</>; }",
        ),
        (
            "export function A(props) { return props.kind === \"a\" ? <b>{props.a}</b> : <i>{props.b}</i>; }",
            "export function A(props) { return <>{props.kind === \"a\" ? <b>{props.a}</b> : <i>{props.b}</i>}</>; }",
        ),
        // A branch reading what holds the narrowed member, or reading it in a callback.
        (
            "export function A(props) { return props.user ? <Card {...props} /> : null; }",
            "export function A(props) { return <>{props.user ? <Card {...props} /> : null}</>; }",
        ),
        (
            "export function A(props) { return props.user ? <i onClick={() => save(props.user.id)} /> : null; }",
            "export function A(props) { return <>{props.user ? <i onClick={() => save(props.user.id)} /> : null}</>; }",
        ),
        // A chain: no `<Switch>`.
        (
            "export function A(props) { return props.a ? <i>{props.a.x}</i> : props.b ? <b>{props.b.y}</b> : null; }",
            "export function A(props) { return <>{props.a ? <i>{props.a.x}</i> : props.b ? <b>{props.b.y}</b> : null}</>; }",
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
    // truthiness narrows the member, not the props; a call's result is never narrowed; `s.a.on`
    // may narrow `s.a`, not `s`).
    for (source, show) in [
        (
            "export function A(props) { return !!props.open && <dialog>{props.children}</dialog>; }",
            "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={!!props.open}><dialog>{props.children}</dialog></Show>; }",
        ),
        (
            "export function A(props) { return !props.post() ? <p /> : <h2>{props.post().title}</h2>; }",
            "import { Show } from \"solid-js\";\nexport function A(props) { return <Show when={!props.post()} fallback={<h2>{props.post().title}</h2>}><p /></Show>; }",
        ),
        (
            "export function A(props) { const s = props.s; return s.a.on ? <i>{s.b}</i> : null; }",
            "import { Show } from \"solid-js\";\nexport function A(props) { const s = props.s; return <Show when={s.a.on}><i>{s.b}</i></Show>; }",
        ),
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(fixed_by(RULE, source, &diagnostics[0], 0), show, "{source}");
    }
    // No fix at all where the condition reads a `const` holding a snapshot of a changing prop
    // as a whole (#149 B3): moved into JSX it reads the same snapshot (`s.a.on` above reads a
    // member again, `"error" in r` the object's keys).
    for source in [
        "export function A(props) { const RootComp = props.root; if (RootComp) return <RootComp />; return null; }",
        "export function A(props) { const e = props.error; return e instanceof Error ? <i>{e.message}</i> : <b />; }",
        "export function A(props) { const v = props.v; return v !== undefined ? <i>{props.w}</i> : <b>{undefined}</b>; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

#[test]
fn an_early_return_without_a_fix() {
    for source in [
        // Something runs between the guard and the final return.
        "export function A(props) { if (props.a) return <i />; track(); return <b />; }",
        // An `else`, more than the return in it, two early returns, a nested return.
        "export function A(props) { if (props.a) return <i />; else log(); return <b />; }",
        "export function A(props) { if (props.a) { log(); return <i />; } return <b />; }",
        "export function A(props) { if (props.a) return <i />; if (props.b) return <u />; return <b />; }",
        "export function A(props) { for (const x of props.xs) { if (x) return <i />; } return <b />; }",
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
        "export function A() { if (typeof window === 'undefined') return null; return <i />; }",
        "import { isServer } from '@solidjs/web';\nexport function A() { if (isServer) { return <b />; } return <i />; }",
        "export const SSR = typeof document === 'undefined';\nexport function A() { if (SSR) return null; return <i />; }",
        "export function A() { const flag = true; if (!flag) return null; return <i />; }",
        "export const DEBUG = false;\nexport function A() { if (DEBUG) { if (DEBUG === undefined) return <b />; } return <i />; }",
        "export function A() { const flag = true; return flag ? <b /> : <i />; }",
        "export function A() { return typeof window !== 'undefined' && <i />; }",
    ] {
        assert_none(RULE, source);
    }
}

/// Reported only where a condition deciding the return is proven able to change: a props
/// member (the props premise), a snapshot of a source that changes, a local the props pattern
/// binds, a signal whose setter is used; through operators, calls and members evaluated
/// whenever the condition is.
#[test]
fn conditions_that_may_change_stay_reported() {
    let signal = "import { createSignal } from 'solid-js';\nconst [s, set] = createSignal(1);\nexport const bump = () => set(2);\n";
    for source in [
        // A snapshot of a prop, a local the props pattern binds.
        "export function A(props) { const on = props.on; if (!on) return null; return <i />; }",
        "export function A({ on }) { if (!on) return null; return <i />; }",
        "export function A({ on = false }) { if (!on) return null; return <i />; }",
        // A top-level pattern of the props object (sierpinski's `let { x, y, s } = props`).
        "export function A(props) { const { on } = props; if (!on) return null; return <i />; }",
        "export function A(props: { s: number }) { let { s } = props; if (s <= 1) return null; return <i />; }",
        "import { merge } from 'solid-js';\nexport function A(props) { const p = merge({ on: true }, props); const { on } = p; if (!on) return null; return <i />; }",
        // A `const` holding an operator over reactive reads (audit 3, FN-CRO1).
        "export function A(props) { const ok = props.user === 1; if (ok) return null; return <b>x</b>; }",
        "export function A(props) { const ok = !props.user; if (ok) return null; return <b>x</b>; }",
        "export function A(props) { const big = props.n > 1; return big ? <i /> : <b />; }",
        &format!(
            "{signal}export function A() {{ const ok = s() === 1; if (ok) return null; return <b>x</b>; }}"
        ),
        &format!("{signal}export function A() {{ if (s() > 1) return null; return <b>x</b>; }}"),
        // A call reading a prop, a member of a prop, a prop called.
        "export function A(props) { if (!isValid(props.value)) return null; return <i />; }",
        "export function A(props) { if (props.items.length === 0) return null; return <i />; }",
        "export function A(props) { if (props.when()) return null; return <i />; }",
        "export function A(props) { if (props.user?.name) return null; return <i />; }",
        // A static test inside a dynamic one; a loop or a `switch` over a prop.
        "export const DEBUG = true;\nexport function A(props) { if (props.a) { if (DEBUG) return <b />; } return <i />; }",
        "export function A(props) { for (const x of props.xs) { if (x) return <b />; } return <i />; }",
        "export function A(props) { switch (props.kind) { case 1: return <b />; } return <i />; }",
        "export function A(props) { while (props.more) { return <b />; } return <i />; }",
        // The constants select the side that reads the prop.
        "export function A(props) { const flag = true; return flag && props.a ? <b /> : <i />; }",
        "export function A(props) { if (false || props.a) return null; return <i />; }",
        // Through an assignment's value, a sequence, a template.
        "export function A(props) { let x; if ((x = props.v)) return <i />; return <b />; }",
        "export function A(props) { if (`${props.v}`) return <i />; return <b />; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// Audit 3, item 8 (L3): a condition nothing shows can change is unknown, and the rule is
/// silent there (it may hold a value that never changes: `matchMedia`, `localStorage`, a
/// module `let`, an imported context or flag, a global, `Math.random()`).
#[test]
fn conditions_not_proven_to_change_not_reported() {
    for source in [
        "export function A() { const dark = window.matchMedia('(prefers-color-scheme: dark)').matches; if (dark) return null; return <i />; }",
        "export function A() { if (localStorage.getItem('k')) return null; return <i />; }",
        "let count = 0;\nexport function A() { count++; if (count > 1) return null; return <i />; }",
        "import { useContext } from 'solid-js';\nimport { RouterCtx } from './router';\nexport function A() { if (useContext(RouterCtx).isServer) return null; return <i />; }",
        "import { enabled } from './flags';\nexport function A() { if (!enabled) return null; return <i />; }",
        "import { CFG } from '#c';\nexport function A() { if (CFG.debug) return null; return <i />; }",
        "export function A() { if (condition) return null; return <i />; }",
        "export function A() { return Math.random() > 0.5 ? <i /> : <b />; }",
        "export function A() { if (untrack(() => on())) return null; return <i />; }",
        "export function A() { let flag = true; if (!flag) return null; return <i />; }",
        // A signal nothing writes never notifies.
        "import { createSignal } from 'solid-js';\nconst [s] = createSignal(1);\nexport function A() { if (s() > 1) return null; return <i />; }",
        // Constants deciding, a loop over constants, a `switch` on a constant, a `try`.
        "export const DEBUG = true;\nexport function A() { for (const x of [1]) { if (DEBUG) return <b>{x}</b>; } return <i />; }",
        "export const MODE = 1;\nexport function A() { switch (MODE) { case 1: return <b />; } return <i />; }",
        "export function A() { try { return <b>{run()}</b>; } catch { return <i />; } }",
        // A prop read only where an unknown operand lets it run.
        "export function A(props) { if (window.x && props.a) return null; return <i />; }",
        "export function A(props) { return window.x ? (props.a ? <b /> : <i />) : <u />; }",
        "export function A(props) { if (window.x?.[props.k]) return null; return <i />; }",
        // A branch the constants never take: its return never runs.
        "export const DEBUG = false;\nexport function A(props) { if (props.a) { if (DEBUG) return <b />; } return <i />; }",
        // A truthiness the constants settle, whatever the prop.
        "export function A(props) { if (props.a ? 1 : 2) return null; return <i />; }",
        // A local of a pattern written later, a key `omit` hides, a pattern of something else.
        "export function A(props) { let { s } = props; s = 2; if (s <= 1) return null; return <i />; }",
        "import { omit } from 'solid-js';\nexport function A(props) { const rest = omit(props, 'on'); const { on } = rest; if (!on) return null; return <i />; }",
        "export function A(props) { const { on } = window.cfg; if (!on) return null; return <i />; }",
        // A function only ever called with primitives: its props hold what the call wrote.
        "function Card(props) { if (!props.x) return null; return <b>{props.x}</b>; }\nexport const c = Card({ x: 1 });",
    ] {
        assert_none(RULE, source);
    }
}

/// Audit 3, item 8: the final return is the first one at the top of the body; what follows it
/// never runs, a return there included.
#[test]
fn a_final_return_followed_by_dead_code() {
    for source in [
        "export function A(props) { return <i>{props.a}</i>; console.log('never'); }",
        "export function A(props) { return <i>{props.a}</i>; if (props.b) return <b />; }",
        "export function A(props) { return <i>{props.a}</i>; function helper() { if (props.b) return 1; return 2; } }",
    ] {
        assert_none(RULE, source);
    }
    // The final return keeps its own report, an early one before it too.
    let source = "export function A(props) { if (props.b) return <b />; return props.a ? <i /> : <u />; foo(); }";
    assert_eq!(check(RULE, source).len(), 2, "{source}");
}

/// PR #68 review, findings 1 and 2: guards Solid 2.0.4 shows are reactive (the original stays
/// on its first branch after the signal changes, the fragment form switches). A function
/// passed on from a literal can be given a getter; a spread copies a conversion method; a
/// constant object may hold one; `typeof` of a global nobody's host defines runs its accessor.
/// No fact proves these change (the getters are user code): unknown, so not reported (audit 3,
/// item 8). They stay out of what the rule takes for constant either way.
#[test]
fn guards_that_run_user_code_are_unknown() {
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
        assert_none(RULE, &source);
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
        "export function A() { if (!import.meta.env.VITE_ID) return null; return <i />; }",
        "export function A() { if (import.meta.env.SSR) return null; return <i />; }",
        "export function A() { if (import.meta.env.DEV && !import.meta.env.PROD) return <b />; return <i />; }",
        "export function A() { if (import.meta.env.MODE === 'test') return <b />; return <i />; }",
        "export function A() { if (import.meta.env.VITE_X == null) return <b />; return <i />; }",
        "export function A() { return import.meta.env.DEV ? <b /> : <i />; }",
        "export function A() { return (import.meta.env.MODE as string) !== 'x' && <i />; }",
        "const mode = import.meta.env.MODE;\nconst DEBUG = true;\nexport function A() { if (DEBUG || mode === 'dev') return <b />; return <i />; }",
    ] {
        assert_none(RULE, source);
    }
    // Not the build's environment: unknown, so silent too (audit 3, item 8).
    for source in [
        "export function A() { if (import.meta.url) return null; return <i />; }",
        "export function A() { if (import.meta.hot) return null; return <i />; }",
        "export function A() { if (import.meta.env) return null; return <i />; }",
        "export function A() { if (import.meta.env.VITE_X.length) return null; return <i />; }",
        "export function A() { if (import.meta.env?.VITE_X) return null; return <i />; }",
        "export function A() { if (import.meta.env['VITE_X']) return null; return <i />; }",
        "export function A() { let id = import.meta.env.VITE_ID; if (!id) return null; return <i />; }",
        "export function A() { if (import.meta.env.VITE_N > 1) return <b />; return <i />; }",
        // The prop is read only in the builds where the environment's value lets it run.
        "export function A(props) { if (import.meta.env.DEV && props.debug) return <b />; return <i />; }",
    ] {
        assert_none(RULE, source);
    }
    // A reactive part beside it, read whatever the build.
    let source = "export function A(props) { if (props.debug && import.meta.env.DEV) return <b />; return <i />; }";
    assert_eq!(check(RULE, source).len(), 1, "{source}");
}

/// #104: a function that is an object literal's property under a lowercase key is named like a
/// helper, not a component (as a lowercase declarator is): codeimage `sections.tsx` calls such
/// a `control` inside a JSX child, which re-runs it on every change it reads.
#[test]
fn lowercase_object_properties_are_not_components() {
    for source in [
        "export const RELEASES = [{ id: 'a', where: null }, { id: 'b', where: 'x' }];\nexport const rows = RELEASES.map((h) => ({\n  control: () => {\n    if (h.where === null) return;\n    return <button>{h.id}</button>;\n  },\n}));\nexport function Row(props) { return <div>{props.row.control()}</div>; }",
        // The same with a store row: the call in the JSX child re-runs on its writes, so the
        // original switches branches as `<Show>` would (Solid 2.0.4).
        "import { createStore } from 'solid-js';\nconst [releases] = createStore([{ id: 'a', where: null }]);\nexport const rows = [0].map((i) => ({ control: () => { const h = releases[i]; if (h.where === null) return; return <button>{h.id}</button>; } }));",
        "const view = { render: function () { if (!a) return <i />; return <b />; }, 'body': () => (a ? <i /> : <b />) };",
    ] {
        assert_none(RULE, source);
    }
    // #109: a PascalCase or computed key is no evidence either: a `<For>` row is kept under
    // one (`dynamic-tag.bench.tsx`). An exported object's member tag proves nothing (an
    // importer may replace the key).
    for source in [
        "export const ui = { Card: (props) => { if (!props.title) return null; return <b>{props.title}</b>; } };\nexport const App = (p) => <ui.Card title={p.title} />;",
        "export const ui = { [name]: (props) => { if (!props.title) return null; return <b />; } };",
        "import { For } from 'solid-js';\nconst forms = { Dynamic: (row) => { if (!row.ok) return null; return <b>{row.label}</b>; } };\nexport const App = (p) => <For each={p.rows}>{forms.Dynamic}</For>;",
    ] {
        assert_none(RULE, source);
    }
    // A PascalCase key a proven render site renders (`<ui.Card />` of a `const` nothing else
    // reaches), a named function expression with a PascalCase name: still components.
    for source in [
        // (A value not proven constant: `title='x'` at its only tag is a constant, audit 3 FP-4.)
        "const ui = { Card: (props) => { if (!props.title) return null; return <b>{props.title}</b>; } };\nexport const App = (p) => <ui.Card title={p.title} />;",
        "export const ui = { card: function Card(props) { if (!props.title) return null; return <b />; } };",
        // Passed to a call, or a key naming a component: code that renders it may get it
        // (TanStack Router's `createFileRoute(…)({ errorComponent })`).
        "export const Route = createFileRoute('/a')({ errorComponent: (props) => { if (props.error.message === 'x') return <Login />; return <b />; } });",
        "export const options = { pendingComponent: (props) => { if (!props.title) return null; return <b />; } };",
        "export const options = { component: (props) => { if (!props.title) return null; return <b />; } };",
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
        "import { createSignal } from 'solid-js';\nconst [user, setUser] = createSignal('OLD');\nexport const reset = () => setUser('NEW');\nexport function Card({ title }) { if (user() === 'OLD') return <h1>OLD</h1>; return <h1>{title}</h1>; }\nexport function App() { const c = Card({ title: 'NEW' }); return <div>{c}</div>; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// Audit 3, item 8 (FP-CRO1 to FP-CRO3): three narrowings #126 missed, where the `<Show>` or
/// `<Switch>` fix failed `tsc --strict` (TS18048, TS18047, TS2339). The fragment alone.
#[test]
fn narrowings_the_show_fix_would_lose() {
    for source in [
        // A later `<Match when>` reads what an earlier test narrowed.
        "type U = { admin: boolean };\nexport function T2(props: { user?: U }) { return !props.user ? <i>login</i> : props.user.admin ? <b>admin</b> : <u>user</u>; }",
        // A destructured discriminated union: the test reads `kind`, the branch `payload`.
        "type A = { kind: 'a'; payload: { x: string } } | { kind: 'b'; payload: null };\nexport function T4(props: { action: A; off?: boolean }) {\n  const { kind, payload } = props.action;\n  if (props.off || kind !== 'a') return null;\n  return <b>{payload.x}</b>;\n}",
        "type A = { kind: 'a'; payload: { x: string } } | { kind: 'b'; payload: null };\nexport function T5({ kind, payload }: A) { return kind === 'a' ? <b>{payload.x}</b> : null; }",
        // Props told apart by a prop's truthiness: a union type.
        "type R = { ok: true; value: string } | { ok: false; error: string };\nexport function T1(props: R) { return props.ok ? <b>{props.value}</b> : <i>{props.error}</i>; }",
        // A type that may be a union: imported, generic, or an arrow's contextual type.
        "import type { R } from './r';\nexport function T1(props: R) { return props.ok ? <b>{props.value}</b> : <i />; }",
        "import type { ParentProps } from 'solid-js';\nexport function T1(props: ParentProps<{ ok: boolean; value: string }>) { return props.ok ? <b>{props.value}</b> : <i />; }",
        "import type { Component } from 'solid-js';\nexport const T1: Component<{ ok: boolean; value: string }> = (props) => { return props.ok ? <b>{props.value}</b> : <i />; };",
        "type R = { ok: true; value: string } | { ok: false };\ntype P = R;\nexport function T1(props: P) { return props.ok ? <b>{props.value}</b> : <i />; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        let fixes: Vec<_> = diagnostics[0]
            .suggestions
            .iter()
            .map(|suggestion| suggestion.message.as_str())
            .collect();
        assert!(
            fixes.iter().all(|fix| fix.contains("fragment")),
            "{source}: {fixes:?}"
        );
    }
    // A props type proven not a union keeps `<Show>`: a type literal, an interface, a type
    // alias of one (exported too), an intersection of these; a `function` with no type in a
    // TypeScript file (no contextual type).
    for source in [
        "export function T(props: { ok: boolean; value: string }) { return props.ok ? <b>{props.value}</b> : <i />; }",
        "interface P { ok: boolean; value: string }\nexport function T(props: P) { return props.ok ? <b>{props.value}</b> : <i />; }",
        "type P = { ok: boolean; value: string };\nexport function T(props: P) { return props.ok ? <b>{props.value}</b> : <i />; }",
        "export type P = { ok: boolean } & Q;\ninterface Q { value: string }\nexport const T = (props: P) => { return props.ok ? <b>{props.value}</b> : <i />; };",
        "export function T(props) { return props.ok ? <b>{props.value}</b> : <i />; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert_eq!(diagnostics[0].suggestions.len(), 2, "{source}");
        assert!(
            diagnostics[0].suggestions[0].message.contains("<Show>"),
            "{source}"
        );
    }
    // A chain whose later tests read nothing an earlier one narrowed keeps `<Switch>`.
    let source = "export function S(props: { a: boolean; b: boolean }) { return props.a ? <i /> : props.b ? <b /> : <u />; }";
    let diagnostics = check(RULE, source);
    assert!(
        diagnostics[0].suggestions[0].message.contains("<Switch>"),
        "{source}"
    );
}

/// #161 review B1: a truthiness settled whatever the unknown part holds: a constant on either
/// side of `&&`/`||`, a literal that is always truthy, `typeof`. Solid 2.0.4 (`solid_equiv`)
/// shows no difference: the branch can never change.
#[test]
fn a_truthiness_settled_whatever_the_rest_holds_not_reported() {
    let signal = "import { createSignal } from 'solid-js';\nconst [s, set] = createSignal(1);\nexport const bump = () => set(2);\n";
    for body in [
        "const SHOW_DEBUG = false;\nexport function Panel(props) { if (props.debug && SHOW_DEBUG) return <pre>debug</pre>; return <div>panel</div>; }",
        "const FORCE_SPINNER = true;\nexport function Loader(props) { if (props.loading || FORCE_SPINNER) return <i>spinner</i>; return <div>content</div>; }",
        "const FORCE_SPINNER = true;\nexport function Final(props) { return props.loading || FORCE_SPINNER ? <i>spinner</i> : <div>content</div>; }",
        "export function A() { if ([s()]) return <i />; return <b />; }",
        "export function A() { if ({ v: s() }) return <i />; return <b />; }",
        "export function A() { if (`${s()}x`) return <i />; return <b />; }",
        "export function A() { if (typeof s()) return <i />; return <b />; }",
        "export function A() { return [s()] && <i />; }",
        "export function A(props) { if (!(props.a || [])) return <i />; return <b />; }",
        "export function A(props) { if (props.a ? true : 'yes') return <i />; return <b />; }",
    ] {
        let source = format!("{signal}{body}");
        assert_none(RULE, &source);
    }
    // Not settled: the changing side decides.
    for body in [
        "const ON = true;\nexport function A(props) { if (props.debug && ON) return <i />; return <b />; }",
        "const OFF = false;\nexport function A(props) { if (props.debug || OFF) return <i />; return <b />; }",
        "export function A() { if (`${s()}`) return <i />; return <b />; }",
    ] {
        let source = format!("{signal}{body}");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #161 review S3: returns never decided by what the condition reads: a finalizer that
/// returns overrides the block's return; a `do … while` body's first pass runs whatever the
/// test; `default` alone runs whatever the discriminant; a loop over a literal runs as many
/// times; a return after an `if`/`else` that always returns is dead.
#[test]
fn returns_the_condition_does_not_decide_not_reported() {
    // `set(0)` flips the truthiness: `set(2)` would not (`Calls::range`, #207).
    let signal = "import { createSignal } from 'solid-js';\nconst [s, set] = createSignal(1);\nexport const bump = () => set(0);\n";
    for body in [
        "export function A(props) { try { if (props.on) return <i />; } finally { return <b>fin</b>; } }",
        "export function A(props) { do { return <i>yes</i>; } while (props.on); }",
        "export function A() { switch (s()) { default: return <i />; } }",
        "export function A() { for (const _ of [s()]) return <i />; return <b />; }",
        "export function A() { if (true) { return <i />; } else { return <b />; } return s() ? <u /> : <p />; }",
    ] {
        let source = format!("{signal}{body}");
        assert_none(RULE, &source);
    }
    // The returns before a dead final return keep their reports; a dead one has none.
    let source = format!(
        "{signal}export function A() {{ if (s()) return <a />; else return <b />; return s() ? <u /> : <p />; }}"
    );
    let diagnostics = check(RULE, &source);
    assert_eq!(
        spans(&source, &diagnostics),
        ["return <a />;", "return <b />;"]
    );
    // A finalizer that does not return, a `do … while` test deciding a later pass's return.
    for body in [
        "export function A(props) { try { if (props.on) return <i />; } finally { log(); } return <b />; }",
        "export function A(props) { let n = 0; do { if (props.on) return <i />; n++; } while (n < 2); return <b />; }",
        "export function A() { switch (s()) { case 1: return <i />; default: return <b />; } }",
    ] {
        let source = format!("{signal}{body}");
        assert!(!check(RULE, &source).is_empty(), "{source}");
    }
}

/// #161 review S4: a function used only as the rows of a `const` list of constants is handed
/// those items, no props' getters: its early return is never stale (Solid 2.0.4,
/// `solid_equiv`: no difference). Per-prop constancy's row sites (#159), `<For>` too.
#[test]
fn rows_of_a_constant_list_not_reported() {
    for source in [
        "const ROWS = [{ hidden: true, n: 1 }, { hidden: false, n: 2 }];\nfunction Row(props) { if (props.hidden) return null; return <li>{props.n}</li>; }\nexport const App = () => <ul>{ROWS.map(Row)}</ul>;",
        "import { For } from 'solid-js';\nconst ROWS = [{ hidden: true, n: 1 }];\nfunction Row(item) { if (item.hidden) return null; return <li>{item.n}</li>; }\nexport const App = () => <ul><For each={ROWS}>{Row}</For></ul>;",
    ] {
        assert_none(RULE, source);
    }
    // A list that may change or hold a proxy, a row also rendered or exported: reported.
    for source in [
        "import { createSignal } from 'solid-js';\nconst [items, set] = createSignal([{ hidden: true }]);\nexport const reset = () => set([]);\nfunction Row(props) { if (props.hidden) return null; return <li />; }\nexport const App = () => <ul>{items().map(Row)}</ul>;",
        "import { createStore } from 'solid-js';\nconst [store, set] = createStore({ a: { hidden: true } });\nexport const write = () => set('a', 'hidden', false);\nconst first = store.a;\nfunction Row(props) { if (props.hidden) return null; return <li />; }\nexport const App = () => <ul>{[first].map(Row)}</ul>;",
        "const ROWS = [{ hidden: true }];\nexport function Row(props) { if (props.hidden) return null; return <li />; }\nexport const App = () => <ul>{ROWS.map(Row)}</ul>;",
        "const ROWS = [{ hidden: true }];\nfunction Row(props) { if (props.hidden) return null; return <li />; }\nexport const App = (props) => <ul>{ROWS.map(Row)}<Row hidden={props.h} /></ul>;",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// #161 review S7: `untrack(fn)` runs `fn` whenever the test runs, read once there: as stale
/// as the read itself (base reported these; Solid 2.0.4 shows them stale).
#[test]
fn untracked_reads_of_changing_sources_stay_reported() {
    for source in [
        "import { createSignal, untrack } from 'solid-js';\nconst [s, set] = createSignal(false);\nexport const flip = () => set(true);\nexport function A() { if (untrack(s)) return <i />; return <b />; }",
        "import { untrack } from 'solid-js';\nexport function A(props) { if (untrack(() => props.x)) return <i />; return <b />; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// Research 2.2: `untrack(a)` reads `a` directly, so a source not shown to change
/// (`Changes::NotShown`) and one proven never to (`Changes::Never`) both only silence that read
/// (`main`'s answer); a read beside it that changes keeps the report.
#[test]
fn untrack_of_an_accessor_is_silenced_only_as_its_own_read() {
    let page = |declaration: &str, test: &str| {
        format!(
            "import {{ createSignal, createOptimistic, untrack }} from 'solid-js';\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);\n{declaration}\nexport function A() {{ if ({test}) return <i />; return <b />; }}"
        )
    };
    let shown = "const [a, setA] = createSignal(false);\nsetTimeout(() => setA(true));";
    let quiet = [
        "const [a] = createSignal(false);",
        "const [a, setA] = createSignal(false);",
        "const [a] = createOptimistic(false);",
        "const [a] = createSignal(() => false);",
    ];
    let source = page(shown, "untrack(a)");
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    for declaration in quiet {
        assert_none(RULE, &page(declaration, "untrack(a)"));
        for test in ["untrack(a) + b()", "b() || untrack(a)"] {
            let source = page(declaration, test);
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
}

/// #161 review B2, B3, S1: three more narrowings a `<Show>` fix would lose (tsc 6.0.3 with Solid
/// 2.0.4's types: TS18048, TS2339): through a `const` alias of the condition (TS 4.4's
/// aliased conditions, a readonly prop); through a default parameter of a union type; through
/// a `this is` method guard. The fragment alone.
#[test]
fn more_narrowings_the_show_fix_would_lose() {
    for source in [
        "export function Profile(props: Readonly<{ user?: { name: string } }>) {\n  const none = !props.user;\n  return none ? <b>none</b> : <i>{props.user.name}</i>;\n}",
        "export function Profile(props: Readonly<{ user?: { name: string } }>) {\n  const none = !props.user;\n  if (none) return <b>none</b>;\n  return <i>{props.user.name}</i>;\n}",
        "export function V(props: { readonly value: string | number }) {\n  const str = typeof props.value === 'string';\n  return str ? <b>{props.value.toUpperCase()}</b> : <i>{props.value.toFixed(1)}</i>;\n}",
        "interface P { readonly user?: { admin: boolean } }\nexport function U(props: P) {\n  const ok = !!props.user;\n  return ok && <i>{props.user.admin ? 'a' : 'b'}</i>;\n}",
        // An alias of an alias, beside a prop that decides.
        "export function Profile(props: Readonly<{ on?: boolean; user?: { name: string } }>) {\n  const has = !!props.user;\n  const none = !has;\n  return props.on || none ? <b>none</b> : <i>{props.user.name}</i>;\n}",
        "type Result = { ok: true; value: string } | { ok: false; error: string };\nconst DEFAULT: Result = { ok: false, error: 'none' };\nexport function Outcome(props = DEFAULT) {\n  return props.ok ? <b>{props.value}</b> : <i>{props.error}</i>;\n}",
        "class Circle { r = 1; isCircle(): this is Circle { return true; } }\nclass Square { s = 1; isCircle(): this is Circle { return false; } }\nexport function Shape(props: { shape: Circle | Square }) {\n  return props.shape.isCircle() ? <i>{props.shape.r}</i> : <b>x</b>;\n}",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        let fixes: Vec<&str> = diagnostics[0]
            .suggestions
            .iter()
            .map(|suggestion| suggestion.message.as_str())
            .collect();
        assert!(
            fixes.iter().all(|fix| fix.contains("fragment")),
            "{source}: {fixes:?}"
        );
    }
    // #149 B3: an alias holding a snapshot of a changing prop is reported with no fix (moved
    // into JSX it reads the same snapshot); an alias the evidence does not rest on (Solid's
    // `isServer`) keeps `<Show>` where the branches read nothing.
    let source = "export function A(props: { on: boolean }) { const on = props.on; if (!on) return null; return <i />; }";
    let diagnostics = check(RULE, source);
    assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    let source = "import { isServer } from 'solid-js';\nexport function A(props: { off?: boolean }) { const client = !isServer; if (props.off || !client) return null; return <i />; }";
    let diagnostics = check(RULE, source);
    assert!(
        diagnostics[0].suggestions[0].message.contains("<Show>"),
        "{source}"
    );
}

/// #161 review S6: what the narrowing compares costs what the tests and branches read, not
/// their product (the work meter counts each step: one test reading `n` members of the props,
/// one branch reading `n` others).
#[test]
fn the_narrowing_check_is_linear() {
    let source = |n: usize| {
        let reads = |prefix: &str| {
            (0..n)
                .map(|i| format!("props.{prefix}{i}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "export function A(props) {{ return f({}) ? <i>{{g({})}}</i> : null; }}",
            reads("a"),
            reads("b")
        )
    };
    support::scaling::assert_linear("narrowed_in, n tested and n read", 256, source, |source| {
        check(RULE, source).len()
    });
}

/// #149 (audit 3, FN-CRO1): a `const` the component's run initializes decides its return as its
/// initializer would, written in place: holding a choice made from a prop or a signal (`const
/// ok = !props.user`), it holds a snapshot, as `const on = props.on` does, and is reported.
/// These were all silent. The report has no fix (#149 B3): moved into JSX, `ok` reads the same
/// snapshot.
#[test]
fn a_const_holding_a_choice_is_a_snapshot() {
    let prelude = "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(0);\nexport const bump = () => setS(1);\n";
    for body in [
        "export function V2(props) { const ok = props.user === 1; if (ok) return null; return <b>x</b>; }",
        "export function V3(props) { const ok = !props.user; if (ok) return null; return <b>x</b>; }",
        "export function V5() { const ok = s() === 1; if (ok) return null; return <b>x</b>; }",
        "export function V9(props) { const big = props.n > 1; return big ? <i /> : <b />; }",
        "export function V10(props) { const ok = props.a !== undefined && props.b === 2; if (!ok) return null; return <b>x</b>; }",
        "export function V11(props) { const kind = props.wide ? 'wide' : 'narrow'; if (kind === 'wide') return <i />; return <b />; }",
        "export function V12(props) { const kind = props.wide ? 'ab' : 'c'; if (kind.length > 1) return <i />; return <b />; }",
        // Through another `const` of the component.
        "export function V14(props) { const u = props.user; const ok = u !== undefined; if (!ok) return null; return <b>x</b>; }",
    ] {
        let source = format!("{prelude}{body}");
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    // Chosen by what never changes: still silent.
    for body in [
        "const PICK = typeof window === 'undefined' ? 'server' : 'client';\nexport function A() { if (PICK === 'server') return null; return <b>x</b>; }",
        "import { isServer } from '@solidjs/web';\nexport function A() { const on = isServer ? 1 : 2; if (on === 1) return null; return <b>x</b>; }",
        "const DEBUG = false;\nexport function A() { const on = !DEBUG; if (on) return null; return <b>x</b>; }",
    ] {
        let source = format!("{prelude}{body}");
        assert_none(RULE, &source);
    }
}

/// #149 B1 (review of #157): a `const` the component initializes is decided exactly as its
/// initializer written in place: by the evaluation fact (a Solid namespace member, closed data
/// nothing writes), the props premise (a prop constant at every render site), the context
/// premise, the build's environment. Each of these was silent before #157, which reported them;
/// each inline form is silent.
#[test]
fn a_const_decides_as_its_initializer_written_in_place() {
    for source in [
        // A Solid namespace member.
        "import * as Web from '@solidjs/web';\nexport function C() { const ssr = Web.isServer === true; if (ssr) return null; return <b />; }",
        "import * as Web from '@solidjs/web';\nexport function B() { if (Web.isServer) return null; return <b />; }",
        // Closed data nothing writes.
        "const CONFIG = { theme: 'dark', n: 2 };\nexport function P3() { const dark = CONFIG.theme === 'dark'; if (dark) return <b />; return <i />; }",
        "const CONFIG = { theme: 'dark', n: 2 };\nexport function P4() { const big = CONFIG.n > 1; if (big) return <b />; return <i />; }",
        "const CONFIG = { theme: 'dark', n: 2 };\nexport function P5() { if (CONFIG.n > 1) return <b />; return <i />; }",
        "const CONFIG = { theme: 'dark', n: 2 };\nexport function P9() { const c = CONFIG.n > 1 ? 'x' : 'y'; if (c === 'x') return <b />; return <i />; }",
        // A prop constant at every render site.
        "function Avatar(props) { const missing = !props.user; if (missing) return null; return <img alt={props.user} />; }\nfunction AvatarDirect(props) { if (!props.user) return null; return <img alt={props.user} />; }\nfunction Card(props) { const big = props.size > 2; if (big) return <b />; return <i />; }\nfunction CardDirect(props) { if (props.size > 2) return <b />; return <i />; }\nexport function App() { return <><Avatar user=\"ann\" /><AvatarDirect user=\"ann\" /><Card size={3} /><Card size={1} /><CardDirect size={3} /></>; }",
        // A context value constant at every provider and the default.
        "import { createContext, useContext } from 'solid-js';\nconst Ctx = createContext({ mode: 'a' });\nfunction P7() { const ctx = useContext(Ctx); const isA = ctx.mode === 'a'; if (isA) return <b />; return <i />; }\nfunction P8() { const ctx = useContext(Ctx); if (ctx.mode === 'a') return <b />; return <i />; }\nexport function App2() { return <Ctx value={{ mode: 'a' }}><P7 /><P8 /></Ctx>; }",
        // The build's environment, through two `const`s.
        "export function E() { const mode = import.meta.env.MODE; const dev = mode === 'development'; if (!dev) return null; return <b />; }",
    ] {
        assert_none(RULE, source);
    }
}

/// #149 B2 (review of #157): a `const` declared outside the component (the module, an enclosing
/// function) is initialized before the component runs and never written: whatever it was read
/// from, it holds one value for the component's whole life, and its fix would read that same
/// value. Not reported, whether the constants know it as a choice (`Settled::Fixed`) or not
/// (a snapshot, S1): runtime `opus-module-choice` saw no difference.
#[test]
fn a_const_declared_outside_the_component_never_changes_during_it() {
    for source in [
        "const PICK = window.innerWidth > 600;\nexport function V13() { if (PICK) return null; return <b>x</b>; }",
        "const isMac = navigator.platform === 'MacIntel';\nexport function Kbd() { if (isMac) return <kbd>Cmd</kbd>; return <kbd>Ctrl</kbd>; }",
        "const plat = navigator.platform;\nexport function Kbd() { if (plat === 'MacIntel') return <kbd>Cmd</kbd>; return <kbd>Ctrl</kbd>; }",
        "const dev = process.env.NODE_ENV !== 'production';\nexport function Debug() { if (!dev) return null; return <pre>debug</pre>; }",
        "const flag = globalThis.__FLAG__ === true;\nexport function A5() { if (!flag) return null; return <b />; }",
        "const testMode = import.meta.env.MODE === 'test' || process.env.VITEST === 'true';\nexport function A6() { if (testMode) return null; return <b />; }",
        "import { LEGACY } from './flags.js';\nconst legacyOff = !LEGACY;\nexport function G3() { if (legacyOff) return null; return <b />; }",
        "const debug = new URL(location.href).searchParams.get('debug') === '1';\nexport function H3() { if (debug) return <pre>debug</pre>; return null; }",
        "import { createSignal } from 'solid-js';\nconst [mode] = createSignal('dark');\nconst darkAtLoad = mode() === 'dark';\nexport function M() { if (darkAtLoad) return <b>dark</b>; return <i>light</i>; }",
        "import { createSignal } from 'solid-js';\nconst [t, setT] = createSignal('OLD');\nexport const write = () => setT('NEW');\nconst PICK = t() === 'OLD';\nexport function Box() { if (PICK) return <s>a</s>; return <u>b</u>; }",
        // An enclosing function's `const`.
        "export function make(options) { const compact = options.size < 2; return function Item() { if (compact) return <i />; return <b />; }; }",
    ] {
        assert_none(RULE, source);
    }
    // A parameter of the component is its own run's: a prop's value read once, reported (with
    // no fix: moved into JSX it reads the same value, #149 B3).
    let source = "export function A({ on }) { if (!on) return null; return <b />; }";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1, "{source}");
    assert!(diagnostics[0].suggestions.is_empty(), "{source}");
}

/// The fix gate's reproduction (`solid_fuzz/fixes`, #149 B3): reported, with no fix.
#[test]
fn the_snapshot_reproduction_is_reported_without_a_fix() {
    let source = include_str!("../../solid_fuzz/fixes/components-return-once-snapshot-const.tsx");
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(diagnostics[0].suggestions.is_empty());
}

/// #149: the `const`s a component initializes are decided once each, in source order, and
/// every test asks a lookup: a chain of n `const`s, each read by a nested `if`, costs linear work.
#[test]
fn aliases_decided_once_cost_linear_work() {
    let chain = |n: usize| {
        let mut source = String::from("export function Gate(props) {\n  const c0 = props.on;\n");
        for index in 1..n {
            source.push_str(&format!("  const c{index} = c{} === {index};\n", index - 1));
        }
        for index in 0..n {
            source.push_str(&format!("  if (c{index}) {{\n"));
        }
        source.push_str("  return <i />;\n");
        for _ in 0..n {
            source.push_str("  }\n");
        }
        source.push_str("  return <b />;\n}\n");
        support::Analyzed::new(
            source,
            solid_kernel::SourceType::tsx(),
            support::dom_options(),
        )
    };
    support::scaling::assert_linear(
        "components-return-once: a chain of consts",
        32,
        chain,
        |a| a.run(RULE),
    ); // Their truthiness too, once each (R1): a chain of `const`s each settled by the one before.
    let settled = |n: usize| {
        let mut source = String::from(
            "const FORCE = true;\nexport function Gate(props) {\n  const c0 = props.on || FORCE;\n",
        );
        for index in 1..n {
            source.push_str(&format!("  const c{index} = !c{};\n", index - 1));
        }
        for index in 0..n {
            source.push_str(&format!("  if (c{index} || props.off) {{\n"));
        }
        source.push_str("  return <i />;\n");
        for _ in 0..n {
            source.push_str("  }\n");
        }
        source.push_str("  return <b />;\n}\n");
        support::Analyzed::new(
            source,
            solid_kernel::SourceType::tsx(),
            support::dom_options(),
        )
    };
    support::scaling::assert_linear("components-return-once: settled consts", 32, settled, |a| {
        a.run(RULE)
    });
}

/// #149 review round 2, R1: a test whose truthiness is settled whatever its unknown parts hold
/// decides nothing (`if (v || FORCE)`), through a `const` of the component too: `settled` reads
/// each `const`'s settled truthiness (`Evidence::truthiness`, once per `const`, in source
/// order). The direct snapshot forms were false reports on #161 already; runtime: `solid_equiv`
/// `settled-alias-*` (no difference).
#[test]
fn a_const_whose_truthiness_is_settled_decides_nothing() {
    let prelude = "const FORCE = true;\n";
    for body in [
        // Through an alias of a snapshot.
        "export function A1(props: { v?: string }) { const v = props.v; const ok = v || FORCE; if (ok) return <b />; return <i />; }",
        "export function A1i(props: { v?: string }) { const v = props.v; if (v || FORCE) return <b />; return <i />; }",
        "export function A2(props: { name: string }) { const n = props.name; const label = `Hi ${n}`; if (!label) return null; return <b>{label}</b>; }",
        "export function A4(props: { v?: string }) { const v = props.v; const off = v && false; if (off) return <b />; return <i />; }",
        "export function A4i(props: { v?: string }) { const v = props.v; if (v && false) return <b />; return <i />; }",
        "export function A5(props: { v?: string }) { const v = props.v; const t = typeof v; if (!t) return null; return <b />; }",
        "export function D6(props: { v?: string }) { const v = props.v; const ok = v || FORCE; return ok && <b />; }",
        "export function D5(props: { v?: string }) { const v = props.v; const label = `Hi ${v}`; return !label ? null : <b />; }",
        // A snapshot itself (false reports on #161).
        "export function S1(props: { v?: string }) { const ok = props.v || FORCE; if (ok) return <b />; return <i />; }",
        "export function S2(props: { name: string }) { const label = `Hi ${props.name}`; if (!label) return null; return <b />; }",
        "export function S3(props: { v?: string }) { const off = props.v && false; if (off) return <b />; return <i />; }",
        "export function S4(props: { v?: string }) { const t = typeof props.v; if (!t) return null; return <b />; }",
        // A chain of them.
        "export function C(props: { v?: string }) { const ok = props.v || FORCE; const again = ok; const not = !again; if (not) return null; return <b />; }",
    ] {
        let source = format!("{prelude}{body}");
        assert_none(RULE, &source);
    }
    // Not settled: the value, or a test of it, still changes.
    for body in [
        "export function V(props: { v?: string }) { const v = props.v; const label = `Hi ${v}`; if (label === 'Hi x') return null; return <b />; }",
        "export function W(props: { v?: string }) { const v = props.v; const ok = v || ''; if (ok) return null; return <b />; }",
    ] {
        let source = format!("{prelude}{body}");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #149 review round 2, R2: a memo's call is evidence only when its value is shown to change
/// (`Timing::changes`), as `Captures` holds of a snapshot of it: `createMemo(() => { s(); return
/// "x"; })` re-runs to the same value. Inline (a false report on #161 already, its fix a
/// no-op), through a `const` the captures hold no record of (a block, `untrack`, an array), and
/// through one they do. Runtime: `solid_equiv` `memo-same-*` (no difference).
#[test]
fn a_memo_that_reruns_to_the_same_value_decides_nothing() {
    let prelude = "import { createSignal, createMemo, untrack } from 'solid-js';\nconst [s, setS] = createSignal(0);\nexport const bump = () => setS(1);\n";
    let memo = "const m = createMemo(() => { s(); return 'x'; });";
    for body in [
        "if (m() === 'x') return <b />; return <i />;",
        "const v = m(); if (v === 'x') return <b />; return <i />;",
        "const v = m(); const w = v; if (w === 'x') return <b />; return <i />;",
        "{ const v = m(); if (v === 'x') return <b />; } return <i />;",
        "const v = [m()][0]; if (v === 'x') return <b />; return <i />;",
        "const v = untrack(() => m()); if (v === 'x') return <b />; return <i />;",
        "if (untrack(m) === 'x') return <b />; return <i />;",
    ] {
        let source = format!("{prelude}export function M() {{ {memo} {body} }}");
        assert_none(RULE, &source);
    }
    // A memo whose value follows the signal changes: reported, inline and through a `const`.
    let changing = "const m = createMemo(() => s() + 1);";
    for body in [
        "if (m() === 1) return <b />; return <i />;",
        "{ const v = m(); if (v === 1) return <b />; } return <i />;",
        "const v = untrack(() => m()); if (v === 1) return <b />; return <i />;",
    ] {
        let source = format!("{prelude}export function M() {{ {changing} {body} }}");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #160, #162: an early return whose whole test is one read of a plain signal nothing writes
/// (`Calls::never`, `Never::Inert`: a setter used only in a function nothing runs, or only ever given the
/// literal the signal was created with) is silent: the test decides the same way on every run
/// (`solid_equiv`'s `signal_writes` probes: no difference under Solid 2.0.4). `!s()` and `s()
/// === literal` too. A write that may run, of another value or through code the facts do not
/// follow, keeps the report; so does one only a branch the constants never take holds (#173),
/// and so does every other test or source, which keeps `main`'s answer (#166 round 4).
#[test]
fn sources_no_write_can_change_not_reported() {
    let page = |test: &str| {
        format!("\nexport function Page() {{ if ({test}) return <i>yes</i>; return <b>no</b>; }}")
    };
    let silent = [
        // A setter nothing names (#160, `main`'s answer).
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);",
        // Used only in a function nothing runs, directly or through another one.
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nfunction never() { setS(true); }",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nfunction write() { setS(true); }\nfunction caller() { write(); }",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nfunction later() { setTimeout(() => setS(true)); }",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nconst never = () => { setS(true); };",
        // Only ever the initial literal (#162).
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => setS(false));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nexport const reset = () => setS(false);",
    ];
    for declarations in silent {
        for test in ["s()", "!s()", "(s())", "s() === true", "false !== s()"] {
            assert_none(RULE, &format!("{declarations}{}", page(test)));
        }
    }
    // Writes of other values of the same truthiness, from a timer: the test never flips
    // (`Calls::range`, #207; runtime: `signal_writes` `flip-never-*`).
    for declarations in [
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(0);\nsetTimeout(() => setS(0.0));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(0);\nsetTimeout(() => setS(''));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => setS(() => null));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false, { equals: false });\nsetTimeout(() => setS(false));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(1);\nsetTimeout(() => setS('x'));\nexport const more = () => setS(1e999);",
    ] {
        for test in ["s()", "!s()", "(s())", "!!s() && true"] {
            assert_none(RULE, &format!("{declarations}{}", page(test)));
        }
    }
    let narrowed = "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nfunction never() { setS(true); }";
    // Beside or compared with what never changes either (a `const` the constants know, a
    // literal; `s` holds a primitive, so a conversion of it runs no code): every leaf never
    // changes, and neither does the test (#207, `Slots::never`).
    for test in [
        "s() || x",
        "s() == true",
        "s() > 0",
        "s() === y",
        "`${s()}` === 'x'",
    ] {
        assert_none(
            RULE,
            &format!(
                "{narrowed}\nconst x = 0, y = 0;\nexport function Page() {{ if ({test}) return <i>yes</i>; return <b>no</b>; }}"
            ),
        );
    }
    // The read through a `?.`, beside what may change, through a `const`: `main`'s answer (a
    // conservative report here: the test never changes).
    for test in ["s()?.on", "s() || z()", "s() || w"] {
        let source = format!(
            "{narrowed}\nconst z = () => 0;\nlet w = 0;\nexport function Page() {{ if ({test}) return <i>yes</i>; return <b>no</b>; }}"
        );
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    let source = format!(
        "{narrowed}\nexport function Page() {{ const on = s(); if (on) return <i>yes</i>; return <b>no</b>; }}"
    );
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    // A final conditional return keeps `main`'s answer: a later test may change.
    let source =
        format!("{narrowed}\nexport function Page() {{ return s() ? <i>yes</i> : <b>no</b>; }}");
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    let reported = [
        // A write of another value that runs.
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => setS(true));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nfunction write() { setS(true); }\nfunction caller() { write(); }\nsetTimeout(caller);",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nif (Math.random() >= 0) setTimeout(() => setS(true));",
        "import { createSignal } from 'solid-js';\nimport { isServer } from '@solidjs/web';\nconst [s, setS] = createSignal(false);\nif (!isServer) setTimeout(() => setS(true));",
        // Before mount, in the component's body: Solid 2.0 defers it, the body read the old value.
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nexport function Other() { setS(true); return null; }",
        // The initial literal, then another; a literal of other text, or not a literal, of
        // the other truthiness (one of the same never flips the test: `Calls::range`, #207).
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => { setS(false); setS(true); });",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(0);\nsetTimeout(() => setS(0.5));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => setS(() => true));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => setS((v) => !v));",
        // Options (`equals: false` notifies on every write), an optimistic signal.
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false, { equals: false });\nsetTimeout(() => setS(true));",
        "import { createOptimistic } from 'solid-js';\nconst [s, setS] = createOptimistic(false);\nsetTimeout(() => setS(false));",
        "import { createOptimistic } from 'solid-js';\nconst [s, setS] = createOptimistic(false);\nfunction never() { setS(true); }",
        // Only in a branch the constants never take, but the constant a `let` (fact M1 rules
        // out the `const`'s, #173: `a_write_that_never_changes_the_signal_is_no_change`).
        "import { createSignal } from 'solid-js';\nlet DEBUG = false;\nconst [s, setS] = createSignal(false);\nif (DEBUG) setS(true);",
        // A use the facts do not follow: passed on, exported, aliased, `new`, a tagged template.
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nregister(setS);",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nexport { setS };",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nconst set = setS;\nsetTimeout(() => set(false));",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nsetTimeout(() => new setS(false));",
        // A function the facts cannot follow may run: exported, passed by name, a handler.
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nexport function write() { setS(true); }",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nfunction write() { setS(true); }\nregister(write);",
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nexport const B = () => <button onClick={() => setS(true)} />;",
    ];
    for declarations in reported {
        let source = format!("{declarations}{}", page("s()"));
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    // A store is never narrowed: `main`'s answer (a conservative report here).
    let source = "import { createStore } from 'solid-js';\nconst [st, setSt] = createStore({ on: false });\nfunction never() { setSt((d) => { d.on = true; }); }\nexport function Page() { if (st.on) return <i>yes</i>; return <b>no</b>; }";
    assert_eq!(check(RULE, source).len(), 1, "{source}");
}

/// #166 round 3, 1: a derived signal, optimistic signal or store (a function given) changes
/// with what its function reads, whatever its setter does: never narrowed (runtime:
/// `signal_writes` `derived-*`, stale).
#[test]
fn a_derived_source_is_never_narrowed() {
    let live = "const [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));";
    for (source, test) in [
        (
            "const [a, setA] = createSignal(() => b() > 0);\nfunction never() { setA(true); }",
            "a()",
        ),
        (
            "const [a, setA] = createOptimistic(() => b() > 0);\nfunction never() { setA(true); }",
            "a()",
        ),
        (
            "const [st, setSt] = createStore((d) => { d.on = b() > 0; }, { on: false });\nfunction never() { setSt((d) => { d.on = true; }); }",
            "st.on",
        ),
    ] {
        let source = format!(
            "import {{ createSignal, createOptimistic, createStore }} from 'solid-js';\nexport function App() {{\n{live}\n{source}\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        );
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #166 B1, B2: a signal narrowed by this fact (a setter with uses, none of which can run and
/// write another value) keeps `main`'s answer everywhere but a lone read, so it never hides a
/// changing read beside or behind it. A memo that calls it whenever it runs changes by any read
/// behind its guard (`a() ? b() : 0`); a condition it decides may read a changing one (`a() ||
/// m()`). Each is stale at runtime (`solid_equiv` `signal_writes`: `memo-*`, `cro-*`), and
/// reported on `main`. A memo's early return (`if (!a()) return 0; return b();`) is silent, as
/// on `main` (a follow-up).
#[test]
fn an_unchanging_source_hides_no_changing_read() {
    let guards = |init: &str| {
        [
            format!("const [a, setA] = createSignal({init});\nfunction never() {{ setA(0); }}"),
            format!("const [a, setA] = createSignal({init});\nsetTimeout(() => setA({init}));"),
        ]
    };
    let memo = |guard: &str, memo: &str| {
        format!(
            "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App() {{\n{guard}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst n = createMemo({memo});\nif (n()) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        )
    };
    for guard in guards("true") {
        for body in ["() => a() ? b() : 0", "() => a() && b()", "() => a() + b()"] {
            let source = memo(&guard, body);
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
        assert_none(
            RULE,
            &memo(&guard, "() => { if (!a()) return 0; return b(); }"),
        );
    }
    for guard in guards("false") {
        let source = memo(&guard, "() => a() || b()");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
        for test in ["a() || m()", "a() ? 1 : m()", "!a() && m()"] {
            let source = format!(
                "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App() {{\n{guard}\nconst [b, setB] = createSignal(0);\nconst m = createMemo(() => b() * 2);\nsetTimeout(() => setB(1));\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
            );
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
    // A setterless guard whose literal skips the read: `main`'s answer, silent.
    for (init, test) in [
        ("true", "a() || m()"),
        ("0", "a() ? m() : 1"),
        ("false", "a() && m()"),
    ] {
        let source = format!(
            "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App() {{\nconst [a] = createSignal({init});\nconst [b, setB] = createSignal(0);\nconst m = createMemo(() => b() * 2);\nsetTimeout(() => setB(1));\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        );
        assert_none(RULE, &source);
    }
}

/// #166 round 2, 1: a function declaration after `if (ready()) return …` is hoisted and runs
/// from the `return` (`<Inner />`): its reads stay reads. Stale at runtime (`solid_equiv`
/// `signal_writes`: `hoisted-*`). The guard `ready()` alone, narrowed, is silent; one no writer
/// is named for is silent on `main` too.
#[test]
fn a_hoisted_declaration_after_a_folded_return_still_runs() {
    for ready in [
        "const [ready] = createSignal(true);",
        "const [ready, setReady] = createSignal(true);\nfunction never() { setReady(false); }",
    ] {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\n{ready}\nconst [n, setN] = createSignal(0);\nsetTimeout(() => setN(1));\nif (ready()) return <Inner />;\nfunction Inner() {{\nif (n()) return <i>yes</i>;\nreturn <b>no</b>;\n}}\nreturn null;\n}}"
        );
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    // What follows the `if` never runs (#326): `ready` only ever holds `true` (no setter), and
    // the branch it takes always returns, so the early return after it is not reported.
    let source = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [ready] = createSignal(true);\nconst [n, setN] = createSignal(0);\nsetTimeout(() => setN(1));\nif (ready()) return <b>done</b>;\nif (n()) return <i>yes</i>;\nreturn <b>no</b>;\n}";
    assert_eq!(check(RULE, source).len(), 0, "{source}");
}

/// #166 round 2, 2: a narrowed source anywhere in what decides a branch (`(a() + zero()) ||
/// b()`, either operand order) keeps the branch's reads: `main` reported by `a()` alone, and the
/// branch's `b()` runs on every evaluation (runtime: `signal_writes` `cro-compound-*`).
#[test]
fn a_narrowed_operand_beside_an_unknown_one_keeps_the_branch() {
    for left in ["a() + zero()", "zero() + a()"] {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\nconst [a, setA] = createSignal(0);\nfunction never() {{ setA(1); }}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nfunction zero() {{ return 0; }}\nif (({left}) || b()) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        );
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #166 round 3, 2: a second short-circuit keeps the live read behind a narrowed decider:
/// `main`'s answer (runtime: `signal_writes` `nested-or-*`, stale). Both setter variants.
#[test]
fn a_second_short_circuit_keeps_the_live_read() {
    for guard in [
        "const [a, setA] = createSignal(0);\nfunction never() { setA(1); }",
        "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(0));",
    ] {
        for (local, test) in [
            (
                "const [hold, setHold] = createSignal(0, {});",
                "a() || (hold() || b())",
            ),
            ("function zero() { return 0; }", "a() || (zero() || b())"),
            (
                "const m = createMemo(() => { b(); return 0; });",
                "(a() || m()) || b()",
            ),
        ] {
            let source = format!(
                "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App() {{\n{guard}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\n{local}\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
            );
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
}

/// #166 round 2, 3: a source no writer is named for decides nothing about a branch: `main`'s
/// answer, silent (runtime: `signal_writes` `cro-setterless-or`: equal, `b` never runs).
#[test]
fn a_source_no_writer_is_named_for_keeps_branches_conditional() {
    let source = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [a] = createSignal(true, {});\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nif (a() || b()) return <i>yes</i>;\nreturn <b>no</b>;\n}";
    assert_none(RULE, source);
}

/// #166 round 2, 4 and round 3, 4: a read of a source a memo subscribes to whenever it runs is
/// no evidence that it reads what a dead branch reads (`false ? b() : 0` never reads `b`):
/// `main`'s answer, silent, for a source no writer is named for and for a narrowed one
/// (runtime: `signal_writes` `memo-dead-branch*`: equal).
#[test]
fn an_unrelated_subscription_adds_no_branch_read() {
    for guard in [
        "const [a] = createSignal(0, {});",
        "const [a, setA] = createSignal(0);\nfunction never() { setA(1); }",
        "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(0));",
    ] {
        let source = format!(
            "import {{ createMemo, createSignal }} from 'solid-js';\nexport function App() {{\n{guard}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst n = createMemo(() => {{ a(); return false ? b() : 0; }});\nif (n()) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        );
        assert_none(RULE, &source);
    }
}

/// Review of #166, round 4: a narrowed test runs its branch as plain code, but a return there
/// that is itself a conditional or logical choice that may change keeps the early return's
/// report (`main`'s answer). `solid_equiv`: each is stale under Solid 2.0.4 (the client keeps
/// `<b>y</b>` where the fragment shows `<i>x</i>`). A narrowed branch returning plain JSX
/// stays silent.
#[test]
fn a_narrowed_branch_returning_a_changing_choice_is_reported() {
    let declarations = "import { createSignal } from 'solid-js';\nconst [a, setA] = createSignal(false);\nfunction never() { setA(true); }\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);";
    for (body, reports) in [
        (
            "if (!a()) return b() ? <i>x</i> : <b>y</b>; return <b>no</b>;",
            1,
        ),
        (
            "if (!a()) { return b() ? <i>x</i> : <b>y</b>; } return <b>no</b>;",
            1,
        ),
        ("if (!a()) return b() && <i>x</i>; return <b>no</b>;", 1),
        // #237: `a` is only ever `false`, so the first branch never runs.
        (
            "if (a()) return <i>y</i>; else return b() ? <i>x</i> : <b>y</b>;",
            1,
        ),
    ] {
        let source = format!("{declarations}\nexport function App() {{ {body} }}");
        assert_eq!(check(RULE, &source).len(), reports, "{source}");
    }
    // The initial-literal form of the narrowing too.
    let source = "import { createSignal } from 'solid-js';\nconst [a, setA] = createSignal(false);\nsetTimeout(() => setA(false));\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);\nexport function App() { if (!a()) return b() ? <i>x</i> : <b>y</b>; return <b>no</b>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1, "{source}");
    // #326: the final return after the `if` never runs, but the guard's fix keeps it as a
    // fallback that never shows: the same output, the choice moved into JSX.
    assert_eq!(diagnostics[0].suggestions.len(), 2);
    assert!(
        fixed_by(RULE, source, &diagnostics[0], 1)
            .ends_with("return <>{!a() ? b() ? <i>x</i> : <b>y</b> : <b>no</b>}</>; }")
    );
    // A return in a function inside the branch is no return of the branch: still silent.
    let source = format!(
        "{declarations}\nexport function App() {{ if (!a()) {{ const f = () => b() ? 1 : 2; return <i>{{f}}</i>; }} return <b>no</b>; }}"
    );
    assert_none(RULE, &source);
}

/// #237: an `if`'s branch its test never takes is not walked: the test reads a plain signal
/// proven never to change, holding a literal (`Calls::held`: no setter, setter uses that never
/// run, writes of the same literal), every value its sources can take shares one truthiness
/// (`Calls::range`), or the constants settle it. Only the branch it takes reports. Each dead
/// form beside a live twin a token apart (the signal written the other truthiness where it
/// runs, a prop, an unknown call): the twin keeps every report. `solid_equiv`
/// (`components_return_once`, `DEAD_FORMS`) runs the dead forms under Solid 2.0.4: the return
/// is never reached.
#[test]
fn a_branch_the_test_never_takes_is_not_reported() {
    const CHOICE: &str = "return b() ? <i>x</i> : <b>y</b>;";
    const OTHER: &str = "return b() ? <s>x</s> : <u>y</u>;";
    let live_b = "const [b, setB] = createSignal(false);\nexport const flip = () => setB(true);";
    let page = |declaration: &str, params: &str, body: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';\nimport {{ check }} from './check';\n{live_b}\n{declaration}\nexport function App({params}) {{\n  {body}\n}}"
        )
    };
    // `a` always `false` (or falsy): a declaration, and the test reading it.
    let falsy = [
        "const [a, setA] = createSignal(false);\nfunction never() { setA(true); }",
        "const [a, setA] = createSignal(false);\nsetTimeout(() => setA(false));",
        "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(\"\"));",
        "const [a, setA] = createSignal(0);\nexport const zero = () => setA(() => null);",
    ];
    // Its twin a token apart, `a` always truthy: the branch runs.
    let truthy = [
        "const [a, setA] = createSignal(true);\nfunction never() { setA(false); }",
        "const [a, setA] = createSignal(true);\nsetTimeout(() => setA(true));",
        "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(\"x\"));",
        "const [a, setA] = createSignal(1);\nexport const one = () => setA(() => 2);",
    ];
    // Live: nothing proves which branch runs, so each keeps its report.
    let live = [
        (
            "const [a, setA] = createSignal(false);\nsetTimeout(() => setA(true));",
            "",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(false);\nexport const on = () => setA(true);",
            "",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(1));",
            "",
            "a()",
        ),
        ("", "props", "props.on"),
        // A setter an importer may call: its values are unknown.
        (
            "const [a, setA] = createSignal(false);\nexport { setA };",
            "",
            "a()",
        ),
        // A writer only a TypeScript `import D = C` alias names (oxc leaves `C` unresolved):
        // the call graph counts it used, so the write may run (c163be366).
        (
            "const [a, setA] = createSignal(false);\nfunction write() { setA(true); }\nexport import run = write;",
            "",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(false);\nfunction write() { setA(true); }\nimport run = write;\nsetTimeout(run);",
            "",
            "a()",
        ),
    ];
    const X: &str = "return <i>x</i>;";
    const NO: &str = "return <u>no</u>;";
    // `(body, its reports where `a` is falsy, where it is truthy, where nothing proves which
    // branch runs)`; `T` is the test, `N` its negation.
    type Row = (
        &'static str,
        &'static [&'static str],
        &'static [&'static str],
        &'static [&'static str],
    );
    let bodies: [Row; 5] = [
        // The issue's: a choice returned directly in the branch never taken.
        (
            "if ({T}) CHOICE\n  return <b>no</b>;",
            &[],
            &[CHOICE],
            &[CHOICE],
        ),
        // Both branches of an `if`/`else`, each a choice: only the one taken.
        (
            "if ({T}) CHOICE\n  else OTHER",
            &[OTHER],
            &[CHOICE],
            &[CHOICE, OTHER],
        ),
        (
            "if ({N}) OTHER\n  else CHOICE",
            &[OTHER],
            &[CHOICE],
            &[OTHER, CHOICE],
        ),
        // An early return under a changing test, inside the branch never taken.
        (
            "if ({T}) {\n    if (b()) return <i>x</i>;\n  }\n  return <b>no</b>;",
            &[],
            &[X],
            &[X],
        ),
        // The never-taken branch's choice does not make the taken one's plain return reported.
        (
            "if ({T}) CHOICE\n  else return <u>no</u>;",
            &[],
            &[CHOICE],
            &[CHOICE, NO],
        ),
    ];
    let fill = |body: &str, test: &str| {
        body.replace("CHOICE", CHOICE)
            .replace("OTHER", OTHER)
            .replace("{N}", &format!("!{test}"))
            .replace("{T}", test)
    };
    let mut failures = Vec::new();
    let mut expect = |source: String, expected: &[&str]| {
        let found = spans(&source, &check(RULE, &source))
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if found != expected {
            failures.push(format!(
                "{source}\n  expected {expected:?}, found {found:?}"
            ));
        }
    };
    for (body, when_falsy, when_truthy, when_live) in bodies {
        for (dead, twin) in falsy.iter().zip(truthy) {
            expect(page(dead, "", &fill(body, "a()")), when_falsy);
            expect(page(twin, "", &fill(body, "a()")), when_truthy);
        }
        for (declaration, params, test) in live {
            expect(page(declaration, params, &fill(body, test)), when_live);
        }
        // A signal with no setter: its test is no condition that changes (`main`'s answer,
        // `Changes::Never`), but the branch it takes runs whenever the component reaches the
        // `if`, so a changing choice returned there is reported as the setter's twin reports
        // it (#327, `Returns::chosen`).
        for (literal, expected) in [("false", when_falsy), ("true", when_truthy)] {
            let declaration = format!("const [a] = createSignal({literal});");
            expect(page(&declaration, "", &fill(body, "a()")), expected);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #237: a return in a branch never taken is no early return of the component: the guard
/// after it is the only one, and its fix leaves the dead `if` as it was (it still never runs).
#[test]
fn a_return_never_taken_leaves_the_guard_fix() {
    let source = "import { createSignal } from 'solid-js';\nconst [a, setA] = createSignal(false);\nfunction never() { setA(true); }\nconst [b, setB] = createSignal(false);\nexport const Flip = () => <button onClick={() => setB(true)} />;\nexport function App() {\n  if (a()) return <s>dead</s>;\n  if (b()) return <i>x</i>;\n  return <b>no</b>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["return <i>x</i>;"]);
    assert_eq!(diagnostics[0].suggestions.len(), 2);
    assert_eq!(
        fixed_by(RULE, source, &diagnostics[0], 1),
        "import { createSignal } from 'solid-js';\nconst [a, setA] = createSignal(false);\nfunction never() { setA(true); }\nconst [b, setB] = createSignal(false);\nexport const Flip = () => <button onClick={() => setB(true)} />;\nexport function App() {\n  if (a()) return <s>dead</s>;\n  return <>{b() ? <i>x</i> : <b>no</b>}</>;\n}"
    );
}

/// #326: an `if` whose test is proven to take one branch ([`Evidence::taken`] of #237, or the
/// constants), where that branch always leaves the component (a `return` or a `throw` on every
/// path: nested blocks, an `if`/`else` both of whose arms do, a `try` whose block does), is like
/// an unconditional `return`: the code after it never runs, so nothing there is reported. Only
/// silence: each dead shape beside live twins a token apart (the signal written the other
/// truthiness where it runs, a prop, an exported setter, an unknown test) and live shapes (a
/// path that falls through, a `try` whose handler completes, a labelled `break` out of the
/// branch) that keep every report after the `if`. `solid_equiv` (`components_return_once`,
/// `DEAD_FORMS`) runs the dead forms under Solid 2.0.4: the code after the `if` is never reached.
#[test]
fn code_after_an_always_taken_leaving_if_is_not_reported() {
    let page = |declaration: &str, params: &str, body: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);\ndeclare function unknown(): boolean;\n{declaration}\nexport function App({params}) {{\n  {body}\n  if (b()) return <i>x</i>;\n  return b() ? <s>x</s> : <u>y</u>;\n}}"
        )
    };
    const AFTER: [&str; 2] = ["return <i>x</i>;", "b() ? <s>x</s> : <u>y</u>"];
    // `(declaration, T: a test always truthy, N: one always falsy)`: proven.
    let proven = [
        ("const [a] = createSignal(true);", "a()", "!a()"),
        ("const [a] = createSignal(false);", "!a()", "a()"),
        (
            "const [a, setA] = createSignal(true);\nfunction never() { setA(false); }",
            "a()",
            "!a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));",
            "a()",
            "!a()",
        ),
        (
            "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(\"\"));",
            "!a()",
            "a()",
        ),
        ("", "true", "false"),
    ];
    // Twins a token apart: nothing proves which branch runs.
    let live = [
        (
            "const [a, setA] = createSignal(true);\nsetTimeout(() => setA(false));",
            "",
            "a()",
            "!a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(0));",
            "",
            "a()",
            "!a()",
        ),
        (
            "const [a, setA] = createSignal(true);\nexport { setA };",
            "",
            "a()",
            "!a()",
        ),
        ("", "props", "props.on", "!props.on"),
        ("", "", "unknown()", "!unknown()"),
    ];
    // Branches that always leave, `T` and `N` filled in.
    let leaving = [
        "if (T) return <b>a</b>;",
        "if (T) { return <b>a</b>; }",
        "if (T) { void 0; { throw new Error(\"x\"); } }",
        "if (T) { if (unknown()) return <b>a</b>; else return <b>c</b>; }",
        "if (T) { if (unknown()) return <b>a</b>; throw new Error(\"x\"); }",
        "if (T) { try { return <b>a</b>; } finally { void 0; } }",
        "if (T) { try { return <b>a</b>; } catch { return <b>c</b>; } }",
        "if (T) { if (T) return <b>a</b>; }",
        "if (T) { if (N) {} else return <b>a</b>; }",
        "if (N) { void 0; } else { return <b>a</b>; }",
        "if (N) {} else if (T) return <b>a</b>;",
        "{ if (T) return <b>a</b>; }",
    ];
    // Branches with a path that completes normally: what follows runs.
    let falling = [
        "if (T) { if (unknown()) return <b>a</b>; }",
        "if (T) { try { unknown(); return <b>a</b>; } catch {} }",
        "if (T) { l: { break l; return <b>a</b>; } }",
        "l: { if (T) { break l; return <b>a</b>; } }",
        "if (T) {} else return <b>a</b>;",
        "if (N) return <b>a</b>;",
        "if (T) { for (;;) { break; } }",
        "if (T) { switch (0) { case 0: break; default: return <b>a</b>; } }",
    ];
    let fill = |shape: &str, test: &str, negation: &str| {
        shape
            .replace('N', "\u{0}")
            .replace('T', test)
            .replace('\u{0}', negation)
    };
    let mut failures = Vec::new();
    let mut check_after = |source: String, silent: bool| {
        let found = spans(&source, &check(RULE, &source))
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let after = AFTER
            .iter()
            .filter(|span| found.iter().any(|found| found == *span));
        let after = after.count();
        if (silent && after != 0) || (!silent && after != AFTER.len()) {
            failures.push(format!(
                "{source}\n  silent after the if: {silent}, found {found:?}"
            ));
        }
    };
    for shape in leaving {
        for (declaration, test, negation) in proven {
            check_after(page(declaration, "", &fill(shape, test, negation)), true);
        }
        for (declaration, params, test, negation) in live {
            check_after(
                page(declaration, params, &fill(shape, test, negation)),
                false,
            );
        }
    }
    for shape in falling {
        for (declaration, test, negation) in proven {
            check_after(page(declaration, "", &fill(shape, test, negation)), false);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #326 inside a statement list: what follows an always-taken leaving `if` in a block, a
/// labelled block or a `case` never runs, so it is not walked; a later `case` (reached by its
/// own label, or by falling through) and the code after a labelled block still are.
#[test]
fn code_after_an_always_taken_leaving_if_in_a_block_is_not_reported() {
    let cases = [
        // (body, where `a` always holds `true`, where it may change)
        (
            "if (b()) {\n    if (a()) return <b>a</b>;\n    return <i>x</i>;\n  }\n  return <u>no</u>;",
            &["return <b>a</b>;"][..],
            &["return <b>a</b>;", "return <i>x</i>;"][..],
        ),
        (
            "switch (k()) {\n    case 0: if (a()) return <b>a</b>; return <i>x</i>;\n    case 1: return <s>y</s>;\n  }\n  return <u>no</u>;",
            &["return <b>a</b>;", "return <s>y</s>;"][..],
            &["return <b>a</b>;", "return <i>x</i>;", "return <s>y</s>;"][..],
        ),
        (
            "l: {\n    if (a()) return <b>a</b>;\n    if (b()) return <i>x</i>;\n  }\n  if (b()) return <s>y</s>;\n  return <u>no</u>;",
            &["return <s>y</s>;"][..],
            &["return <b>a</b>;", "return <i>x</i>;", "return <s>y</s>;"][..],
        ),
        (
            "while (b()) {\n    if (a()) return <b>a</b>;\n    return <i>x</i>;\n  }\n  return <u>no</u>;",
            &["return <b>a</b>;"][..],
            &["return <b>a</b>;", "return <i>x</i>;"][..],
        ),
    ];
    for (body, dead, live) in cases {
        for (declaration, expected) in [
            ("const [a] = createSignal(true);", dead),
            (
                "const [a, setA] = createSignal(true);\nsetTimeout(() => setA(false));",
                live,
            ),
        ] {
            let source = format!(
                "import {{ createSignal }} from 'solid-js';\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);\nconst [k, setK] = createSignal(0);\nexport const next = () => setK(1);\n{declaration}\nexport function App() {{\n  {body}\n}}"
            );
            assert_eq!(spans(&source, &check(RULE, &source)), expected, "{source}");
        }
    }
}

/// #327: a return in the branch an `if`'s test is proven to take ([`Evidence::taken`], or the
/// constants), reached through such branches alone, runs whenever the component reaches the
/// `if`, as its final return does: a choice it returns whose first test changes
/// (`Evidence::decides`, the final return's evidence) is decided once, and is reported (before,
/// only where the test itself was a condition that changes: a setter that never runs, not a
/// signal with no setter). Not where anything less proven decides whether it runs (an unknown
/// test, a loop, a `try`), nor where the choice's own test does not change.
#[test]
fn a_changing_choice_in_a_branch_always_taken_is_reported() {
    const CHOICE: &str = "return b() ? <i>x</i> : <b>y</b>;";
    let cases: [(&str, &str, &[&str]); 16] = [
        (
            "const [a] = createSignal(true);",
            "if (a()) CHOICE\n  return <u>no</u>;",
            &[CHOICE],
        ),
        (
            "const [a] = createSignal(true);",
            "if (a()) { void 0; CHOICE }",
            &[CHOICE],
        ),
        (
            "const [a] = createSignal(false);",
            "if (a()) {} else CHOICE",
            &[CHOICE],
        ),
        (
            "const [a] = createSignal(false);",
            "if (!a()) CHOICE\n  return <u>no</u>;",
            &[CHOICE],
        ),
        (
            "const [a] = createSignal(true);",
            "if (a()) { if (a()) CHOICE }\n  return <u>no</u>;",
            &[CHOICE],
        ),
        (
            "const [a] = createSignal(true);",
            "if (a()) return b() && <i>x</i>;\n  return <u>no</u>;",
            &["return b() && <i>x</i>;"],
        ),
        ("", "if (true) CHOICE\n  return <u>no</u>;", &[CHOICE]),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));",
            "if (a()) CHOICE\n  return <u>no</u>;",
            &[CHOICE],
        ),
        // Not proven to run, or no choice that changes.
        (
            "const [a] = createSignal(true);",
            "if (a()) { if (unknown()) CHOICE }\n  return <u>no</u>;",
            &[],
        ),
        (
            "const [a] = createSignal(true);",
            "if (a()) { try { CHOICE } catch {} }\n  return <u>no</u>;",
            &[],
        ),
        (
            "const [a] = createSignal(true);",
            "for (const x of list()) { if (a()) CHOICE }\n  return <u>no</u>;",
            &[],
        ),
        ("", "if (unknown()) CHOICE\n  return <u>no</u>;", &[]),
        // A `break` to a label skips the rest of it: dead here (review of #327).
        (
            "const [a] = createSignal(true);",
            "l: { if (a()) break l; if (a()) CHOICE }\n  return <u>no</u>;",
            &[],
        ),
        (
            "const [a] = createSignal(true);",
            "o: { i: { if (a()) break o; } if (a()) CHOICE }\n  return <u>no</u>;",
            &[],
        ),
        (
            "const [a] = createSignal(true);",
            "if (a()) return unknown() ? b() : <b>y</b>;\n  return <u>no</u>;",
            &[],
        ),
        (
            "const [a] = createSignal(false);",
            "if (a()) CHOICE\n  return <u>no</u>;",
            &[],
        ),
    ];
    for (declaration, body, expected) in cases {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);\ndeclare function unknown(): boolean;\ndeclare function list(): number[];\n{declaration}\nexport function App() {{\n  {}\n}}",
            body.replace("CHOICE", CHOICE)
        );
        assert_eq!(spans(&source, &check(RULE, &source)), expected, "{source}");
    }
}

/// #332: a test that reads a source that changes but decides the same way on every run (its
/// truthiness never flips: `w` written `1` then `2` by a timer) runs its branch as plain code,
/// as a test that reads no source that changes does (`a`, a signal with no setter): a return
/// there is reported where its own reach or choice changes, never because the branch holds a
/// changing choice somewhere. Each `w` row beside its setterless twin: the same reports.
#[test]
fn a_branch_whose_test_never_flips_reports_only_what_changes_in_it() {
    const CHOICE: &str = "return b() ? <s/> : <u/>;";
    for declaration in [
        "const [w, setW] = createSignal(1);\nsetTimeout(() => setW(2));",
        "const [w] = createSignal(1);",
    ] {
        for (body, expected) in [
            // The issue's: the plain return under an unknown test is no report; the choice,
            // reached as surely as the final return, is (#327).
            (
                "if (w()) { if (unknown()) return <x/>; CHOICE }\n  return <p/>;",
                &[CHOICE][..],
            ),
            // Reached only under an unknown test: as for the setterless twin, silent.
            ("if (w()) { if (unknown()) CHOICE }\n  return <p/>;", &[]),
            // A choice whose own test never flips: nothing changes.
            (
                "if (w()) { return w() ? <s/> : <u/>; }\n  return <p/>;",
                &[],
            ),
            // A return whose reach changes: reported.
            (
                "if (w()) { if (b()) return <x/>; }\n  return <p/>;",
                &["return <x/>;"],
            ),
            // A plain branch: silent.
            ("if (w()) { return <x/>; }\n  return <p/>;", &[]),
        ] {
            let body = body.replace("CHOICE", CHOICE);
            let source = format!(
                "import {{ createSignal }} from 'solid-js';\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);\ndeclare function unknown(): boolean;\n{declaration}\nexport function App() {{\n  {body}\n}}"
            );
            assert_eq!(spans(&source, &check(RULE, &source)), expected, "{source}");
        }
    }
}

/// #240: a read in a discarded part of a sequence decides nothing: `(s(), setS(1))` is the
/// setter's result, `(s(), x)` is `x` (`main` reported both). A write before the read keeps the
/// report: Solid 2.0.4 stages the write, so `(setS(1), s())` reads the committed value and the
/// write commits after the run (`solid_equiv` `signal_writes` `w240-*`: stale; a write of the
/// value it holds changes nothing: silent).
#[test]
fn a_read_whose_value_a_sequence_discards_is_no_evidence() {
    for (local, test, reports) in [
        (
            "const [s, setS] = createSignal(0);\n  setTimeout(() => setS(1));",
            "s()",
            1,
        ),
        ("const [s, setS] = createSignal(0);", "(setS(1), s())", 1),
        (
            "const [s, setS] = createSignal(0, { ownedWrite: true });",
            "(setS(1), s())",
            1,
        ),
        ("const [s, setS] = createSignal(0);", "(setS(0), s())", 0),
        ("const [s, setS] = createSignal(0);", "(s(), setS(1))", 0),
        // The value read is the last expression's, whatever the discarded parts write: an
        // identity updater, a run of literal writes netting to the value held (no code runs
        // between two parts): silent (`w240-identity-then-read`, `w240-write-back-then-read`:
        // no difference). A run ending at another value, a `flush()` committing the write
        // before the read: reported (stale, `w240-write-run-then-read`, `w240-flush-then-read`).
        (
            "const [s, setS] = createSignal(0);",
            "(setS((p) => p), s())",
            0,
        ),
        ("const [s, setS] = createSignal(0);", "(setS(s()), s())", 0),
        (
            "const [s, setS] = createSignal(0);",
            "(setS(1), setS(0), s())",
            0,
        ),
        (
            "const [s, setS] = createSignal(0);",
            "!(setS(1), setS(0), s())",
            0,
        ),
        (
            "const [s, setS] = createSignal(0);",
            "(setS(0), setS(1), s())",
            1,
        ),
        (
            "const [s, setS] = createSignal(0);",
            "(setS(1), flush(), setS(0), s())",
            1,
        ),
        (
            "const [s, setS] = createSignal(0);",
            "(setS(1), flush(), s())",
            1,
        ),
        (
            "const [s, setS] = createSignal(0);",
            "(setS((p) => p + 1), s())",
            1,
        ),
        (
            "const [s, setS] = createSignal(0);\n  setTimeout(() => setS(1));",
            "(s(), unknown())",
            0,
        ),
        (
            "const [s, setS] = createSignal(0);\n  setTimeout(() => setS(1));",
            "check((s(), unknown()))",
            0,
        ),
        (
            "const [s, setS] = createSignal(0);\n  setTimeout(() => setS(1));",
            "untrack(() => (s(), unknown()))",
            0,
        ),
        // The last expression is the value: still reported.
        (
            "const [s, setS] = createSignal(0);\n  setTimeout(() => setS(1));",
            "(unknown(), s())",
            1,
        ),
        (
            "const [s, setS] = createSignal(0);\n  setTimeout(() => setS(1));",
            "check((unknown(), s()))",
            1,
        ),
        (
            "const [s, setS] = createSignal(0);\n  setTimeout(() => setS(1));",
            "untrack(() => (unknown(), s()))",
            1,
        ),
    ] {
        let source = format!(
            "import {{ createSignal, flush, untrack }} from 'solid-js';\ndeclare function unknown(): boolean;\ndeclare function check(v: unknown): boolean;\nexport function App() {{\n  {local}\n  if ({test}) return <i>yes</i>;\n  return <b>no</b>;\n}}"
        );
        assert_eq!(check(RULE, &source).len(), reports, "{source}");
    }
    // The final conditional the same way.
    let final_return = |test: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';\ndeclare function unknown(): boolean;\nexport function App() {{\n  const [s, setS] = createSignal(0);\n  setTimeout(() => setS(1));\n  return {test} ? <i>yes</i> : <b>no</b>;\n}}"
        )
    };
    assert_none(RULE, &final_return("(s(), unknown())"));
    assert_eq!(check(RULE, &final_return("(unknown(), s())")).len(), 1);
}

/// #318: a write a timer or a microtask may make commits as the first render settles, so a fix
/// that moves the condition into JSX would change what that render settles to (the fix check:
/// `solid_fuzz/fixes/components-return-once-{timer-write,module-timer}.tsx`). The report
/// stands, with no fix: the guard and the final conditional alike, whether the timer is the
/// component's, the module's, under a flag, or reaches the setter through functions it calls.
/// A test made of plain signals' reads asks only their setters (#343): a timer writing another
/// signal keeps both fixes there. A write only a listener or nothing runs keeps both fixes, and
/// so does a timer writing the literal a signal holds; an exported writer or setter withholds
/// them (#345: an importer may call it before `render()`).
#[test]
fn a_timer_write_withholds_the_fixes() {
    let guard = "  if (s()) return <i>yes</i>;\n  return <b>no</b>;";
    let ternary = "  return s() ? <i>yes</i> : <b>no</b>;";
    let logical = "  return s() && <i>yes</i>;";
    for (module, local, fixes) in [
        (
            "",
            "const [s, setS] = createSignal(false);\n  setTimeout(() => setS(true));",
            0,
        ),
        (
            "",
            "const [s, setS] = createSignal(false);\n  queueMicrotask(() => setS(true));",
            0,
        ),
        (
            "const [s, setS] = createSignal(false);\nsetTimeout(() => setS(true));",
            "",
            0,
        ),
        (
            "const DEBUG = true;\nconst [s, setS] = createSignal(false);\nif (DEBUG) setTimeout(() => setS(true));",
            "",
            0,
        ),
        (
            "const [s, setS] = createSignal(false);\nfunction write() { setS(true); }\nfunction later() { write(); }\nqueueMicrotask(later);",
            "",
            0,
        ),
        (
            "const [s, setS] = createSignal(false);\nconst set = setS;\nsetTimeout(() => set(true));",
            "",
            0,
        ),
        (
            "const [s, setS] = createSignal(false);\nasync function load() { await 0; setS(true); }\nload();",
            "",
            0,
        ),
        // Another signal's timer write: the test reads `s` alone (#343).
        (
            "const [s, setS] = createSignal(false);\nexport const Flip = () => <button onClick={() => setS(true)} />;\nconst [o, setO] = createSignal(0);\nsetTimeout(() => setO(1));",
            "",
            2,
        ),
        // Twins: no write the first render settles with.
        (
            "const [s, setS] = createSignal(false);\nexport const Flip = () => <button onClick={() => setS(true)} />;",
            "",
            2,
        ),
        (
            "const [s, setS] = createSignal(false);\nexport const Flip = () => <button onClick={() => setS(true)} />;\nconst [o, setO] = createSignal(0);\nsetTimeout(() => setO(0));",
            "",
            2,
        ),
        // An exported writer or setter (#345): an importer may call it before `render()`.
        (
            "const [s, setS] = createSignal(false);\nexport const flip = () => setS(true);",
            "",
            0,
        ),
        (
            "const [s, setS] = createSignal(false);\nexport { setS };",
            "",
            0,
        ),
        // A timer only a function nothing calls registers: the write never runs
        // (`CheckCx::dead`, #343).
        (
            "const [s, setS] = createSignal(false);\nexport const Flip = () => <button onClick={() => setS(true)} />;\nfunction never() { setTimeout(() => setS(true)); }",
            "",
            2,
        ),
    ] {
        for (body, shown) in [(guard, fixes), (ternary, fixes), (logical, fixes)] {
            let source = format!(
                "import {{ createSignal }} from 'solid-js';\n{module}\nexport function App() {{\n  {local}\n{body}\n}}"
            );
            let diagnostics = check(RULE, &source);
            assert_eq!(diagnostics.len(), 1, "{source}");
            assert_eq!(diagnostics[0].suggestions.len(), shown, "{source}");
        }
    }
}

/// #343: a write that runs before the first render settles commits at the first flush, after
/// the component's run read the value, so a fix moving the test into JSX would change what that
/// render settles to (the fix check: `solid_fuzz/fixes/components-return-once-{effect-write,
/// module-write}.tsx` fail every fix without the gate). Each role that runs then withholds both
/// fixes: either half of an effect, a render effect's apply half, a memo's compute function,
/// `onSettled`, the component's own run, the module body, an exported writer the module
/// calls, a root's effect, a ref, an inserted child, a component's setup, a callback or a
/// setter given to a component's props, and (#345) an exported writer or setter in any form:
/// an importer may call it before `render()`. An `onCleanup` callback, a user's listener no
/// code dispatches to, a function nothing runs and code the constants never run keep them. A
/// test of plain signals asks only their setters
/// (`confined-write.tsx`); one read through a memo asks every setter of the module.
#[test]
fn a_write_before_the_render_settles_withholds_the_fixes() {
    let guard = "  if (s()) return <i>yes</i>;\n  return <b>no</b>;";
    let ternary = "  return s() ? <i>yes</i> : <b>no</b>;";
    let logical = "  return s() && <i>yes</i>;";
    let signal = "const [s, setS] = createSignal(false);";
    for (module, local, fixes) in [
        ("", "createEffect(() => 1, () => { setS(true); });", 0),
        ("", "createEffect(() => 1, () => setS(true));", 0),
        ("", "createEffect(() => 1, setS);", 0),
        ("", "createRenderEffect(() => 1, () => { setS(true); });", 0),
        (
            "",
            "createEffect(() => { setS(true); return 1; }, () => {});",
            0,
        ),
        (
            "",
            "const m = createMemo(() => { setS(true); return 1; });\n  m();",
            0,
        ),
        ("", "onSettled(() => { setS(true); });", 0),
        ("", "setS(true);", 0),
        ("", "const write = () => setS(true);\n  write();", 0),
        ("setS(true);", "", 0),
        ("export function flip() { setS(true); }\nflip();", "", 0),
        (
            "const flip = () => setS(true);\nexport { flip };\nflip();",
            "",
            0,
        ),
        (
            "createRoot(() => createEffect(() => 1, () => { setS(true); }));",
            "",
            0,
        ),
        // Twins.
        ("", "onCleanup(() => setS(true));", 2),
        (
            "export const Flip = () => <button onClick={() => setS(true)} />;",
            "",
            2,
        ),
        // An exported writer, whatever the module does with it (#345): an importer may call it
        // before `render()`.
        ("export function flip() { setS(true); }", "", 0),
        (
            "function write() { setS(true); }\nexport const flip = () => write();",
            "",
            0,
        ),
        ("export default function () { setS(true); }", "", 0),
        ("export const [t, setT] = [s, setS];", "", 0),
        // A write the constants never run (`CheckCx::dead`), and its live twin.
        (
            "export const Flip = () => <button onClick={() => setS(true)} />;\nif (false) setS(true);",
            "",
            2,
        ),
        (
            "export const Flip = () => <button onClick={() => setS(true)} />;\nif (true) setS(true);",
            "",
            0,
        ),
    ] {
        for (body, shown) in [(guard, fixes), (ternary, fixes), (logical, fixes)] {
            let (module, local) = if module.is_empty() {
                (String::new(), format!("{signal}\n  {local}"))
            } else {
                (format!("{signal}\n{module}"), local.to_string())
            };
            let source = format!(
                "import {{ createEffect, createMemo, createRenderEffect, createRoot, createSignal, onCleanup, onSettled }} from 'solid-js';\n{module}\nexport function App() {{\n  {local}\n{body}\n}}"
            );
            let diagnostics = check(RULE, &source);
            assert_eq!(diagnostics.len(), 1, "{source}");
            assert_eq!(diagnostics[0].suggestions.len(), shown, "{source}");
        }
    }
    // An exported setter, in every export form (#345): an importer may call it before
    // `render()`. Reported, with no fix.
    for export in [
        "export { setS };",
        "export { setS as set };",
        "export default setS;",
        "export const api = { setS };",
    ] {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';\nconst [s, setS] = createSignal(false);\n{export}\nexport function App() {{\n  if (s()) return <i>yes</i>;\n  return <b>no</b>;\n}}"
        );
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert_eq!(diagnostics[0].suggestions.len(), 0, "{source}");
    }
    let source = "import { createSignal } from 'solid-js';\nexport const [s, setS] = createSignal(false);\nexport function App() {\n  if (s()) return <i>yes</i>;\n  return <b>no</b>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1, "{source}");
    assert_eq!(diagnostics[0].suggestions.len(), 0, "{source}");
    // In the returned JSX, or a component's: a ref, an inserted child, a component's setup, a
    // callback or the setter given to a component's props; a listener keeps both fixes.
    let child = "function Child() { setS(true); return null; }\nfunction Ready(props: any) { props.onReady(true); return null; }";
    for (jsx, fixes) in [
        ("<b ref={() => setS(true)}>no</b>", 0),
        ("<b>no{() => { setS(true); return ''; }}</b>", 0),
        ("<b>no<Child /></b>", 0),
        ("<b>no<Ready onReady={(v: boolean) => setS(v)} /></b>", 0),
        ("<b>no<Ready onReady={setS} /></b>", 0),
        ("<b onClick={() => setS(true)}>no</b>", 2),
    ] {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';\nconst [s, setS] = createSignal(false);\n{child}\nexport function App() {{\n  if (s()) return <i>yes</i>;\n  return {jsx};\n}}"
        );
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert_eq!(diagnostics[0].suggestions.len(), fixes, "{source}");
    }
    // Narrowed to the plain signals the test reads: through a derived accessor, `!`, `===` and
    // a logical; a memo, a call with an argument or a prop reads more: every setter is asked.
    let module = "import { createMemo, createSignal } from 'solid-js';\nconst [s, setS] = createSignal(false);\nexport const Flip = () => <button onClick={() => setS(true)} />;\nconst [o, setO] = createSignal(0);\nsetTimeout(() => setO(1));\nconst m = createMemo(() => o() > 0);\nexport const is = (v: number) => v;";
    for (test, fixes) in [
        ("s()", 2),
        ("!s()", 2),
        ("s() === true", 2),
        ("s() && shown()", 2),
        ("s() || o() === 1", 0),
        ("s() && shownO()", 0),
        ("m()", 0),
        ("s() && m()", 0),
        ("s() && is(1)", 0),
        ("s() && props.on", 0),
        ("s() && o() > 0", 0),
    ] {
        let source = format!(
            "{module}\nexport function App(props: any) {{\n  const shown = () => s();\n  const shownO = () => o() === 1;\n  if ({test}) return <i>yes</i>;\n  return <b>no</b>;\n}}"
        );
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert_eq!(diagnostics[0].suggestions.len(), fixes, "{source}");
    }
}

/// #332 (review of #327, note 1): whether a statement always leaves is followed 32 statements
/// deep; past that it is not known, and what follows it is never walked: silent. A leaving
/// branch nested past the limit before a proven-taken changing choice or a final conditional
/// reports nothing; the same nesting shorter is still followed (the code after it is dead:
/// silent too), and with no `return` in the nesting the code after it is reported there.
#[test]
fn past_the_depth_limit_what_follows_is_not_walked() {
    let nest =
        |depth: usize, inner: &str| format!("{}{inner}{}", "{ ".repeat(depth), " }".repeat(depth));
    for depth in [10, 31, 40] {
        for tail in [
            "if (a()) return b() ? <s/> : <u/>;\n  return <p/>;",
            "return b() ? <s/> : <u/>;",
        ] {
            let body = format!("if (a()) {}\n  {tail}", nest(depth, "return <x/>;"));
            let source = format!(
                "import {{ createSignal }} from 'solid-js';\nconst [a] = createSignal(true);\nconst [b, setB] = createSignal(false);\nexport const flip = () => setB(true);\nexport function App() {{\n  {body}\n}}"
            );
            assert_none(RULE, &source);
            // No leaving statement in the nesting: the code after it runs, and is reported
            // where the nesting is followed; past the limit, silent all the same.
            let live = source.replace("return <x/>;", "void 0;");
            assert_eq!(check(RULE, &live).len(), usize::from(depth < 31), "{live}");
        }
    }
}

/// Research 2.2: the narrowed `if` runs its branch as plain code only on a proof that its lone
/// read never changes (`Calls::never`: `Never::Inert` or `Never::Setterless`). A source not
/// shown to change (`Changes::NotShown`: an optimistic signal or a derived one with no setter
/// use) only silences a test that is its direct read (`main`'s answer), and silences nothing
/// beside a read that changes.
#[test]
fn only_a_proof_narrows_and_a_source_not_shown_silences_only_its_own_read() {
    let live = "const [b, setB] = createSignal(false);\nexport const flip = () => setB(true);";
    let page = |declaration: &str, test: &str| {
        format!(
            "import {{ createSignal, createOptimistic }} from 'solid-js';\n{live}\n{declaration}\nexport function App() {{ if ({test}) return <i>yes</i>; return <b>no</b>; }}"
        )
    };
    let shown = "const [a, setA] = createSignal(false);\nsetTimeout(() => setA(true));";
    let inert = "const [a, setA] = createSignal(false);\nfunction never() { setA(true); }";
    let setterless = "const [a] = createSignal(false);";
    let not_shown = [
        "const [a] = createOptimistic(false);",
        "const [a, setA] = createOptimistic(false);",
        "const [a] = createSignal(() => false);",
    ];
    // The lone read: reported only when a write is shown and not proven inert.
    let source = page(shown, "!a()");
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    for declaration in [inert, setterless].into_iter().chain(not_shown) {
        assert_none(RULE, &page(declaration, "!a()"));
    }
    // Beside a read that changes whenever the test runs, in either order: no tier silences it,
    // unless every value the signals can take settles the test's truthiness (`Calls::range`,
    // #207: `b() && a()`, `a` only ever `false`, is always falsy).
    for declaration in [shown, inert, setterless].into_iter().chain(not_shown) {
        for test in ["b() || a()", "a() + b()", "b() + a()", "b() && a()"] {
            let source = page(declaration, test);
            let reports = usize::from(!(declaration == setterless && test == "b() && a()"));
            assert_eq!(check(RULE, &source).len(), reports, "{source}");
        }
    }
    // Behind a source not shown to change (`Changes::NotShown`), a read that may not run is no
    // evidence: silent, `main`'s answer (stale: `signal_writes` `cro-optimistic-false-or`).
    // Behind a proof (`Never`) of a signal holding `false`, `b()` runs on every evaluation,
    // but the grant (#198) takes only a prop as evidence there, never a signal's read: silent
    // (reported with a prop: `a_signal_that_never_changes_decides_only_its_own_branch`).
    for declaration in not_shown.into_iter().chain([setterless]) {
        assert_none(RULE, &page(declaration, "a() || b()"));
    }
    for declaration in [shown, inert] {
        let source = page(declaration, "a() || b()");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #207: a write that runs only where nothing reaches it, or that nets to nothing, leaves its
/// signal inert (`Calls::never`): a member only a binding nothing uses holds (a getter,
/// `valueOf`, an arrow property, a class nothing constructs), a timer callback cleared by the
/// very next statement (a `const` handle with no other use, each timer by its own global),
/// a run of literal writes ending on the initial value with nothing between them. Runtime:
/// `signal_writes` `inert-*` (equal) and `kept-*`.
#[test]
fn writes_nothing_reaches_or_that_net_to_nothing_are_inert() {
    let page = |local: &str| {
        format!(
            "import {{ createSignal, flush }} from 'solid-js';\nexport function App() {{\nconst [a, setA] = createSignal(0);\n{local}\nif (a()) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        )
    };
    for local in [
        "const o = { get v() { setA(1); return 0; } };",
        "const o = { valueOf() { setA(1); return 0; } };",
        "const o = { set v(x) { setA(x); } };",
        "const o = { f: () => setA(1), g: function () { setA(2); } };",
        "const o = { __proto__: null, get v() { setA(1); return 0; }, w() { return this.v; } };",
        "class K { x = setA(2); constructor() { setA(1); } get g() { setA(3); return 0; } static m() { setA(4); } }",
        "const t = setTimeout(() => setA(1));\nclearTimeout(t);",
        "const t = setTimeout(() => setA(1), 10);\nclearTimeout(t);",
        "const t = setInterval(() => setA(1));\nclearInterval(t);",
        "const t = requestAnimationFrame(() => setA(1));\ncancelAnimationFrame(t);",
        "const t = requestIdleCallback(() => setA(1));\ncancelIdleCallback(t);",
        "setTimeout(() => { setA(1); setA(0); });",
        "setTimeout(() => { setA(1); setA(2); setA(0); });",
        "setA(1);\nsetA(0);",
    ] {
        assert_none(RULE, &page(local));
    }
    for local in [
        // Reached: read, spread, converted, exported through an alias, constructed, nested in
        // an object passed on while it is built.
        "const o = { get v() { setA(1); return 0; } };\no.v;",
        "const o = { get v() { setA(1); return 0; } };\nconst p = { ...o };",
        "const o = { valueOf() { setA(1); return 0; } };\nsetTimeout(() => +o);",
        "const o = { get v() { setA(1); return 0; } };\nconst p = o;",
        "const o = { inner: { get v() { setA(1); return 0; } } };",
        "let o = { get v() { setA(1); return 0; } };",
        "class K { constructor() { setA(1); } }\nsetTimeout(() => new K());",
        "class K { constructor() { setA(1); } }\nconst C = K;",
        // A class whose definition runs its code, or may hand it on.
        "class K { static { setA(1); } }",
        "class K { static x = setA(1); }",
        "class K { constructor() { setA(1); } static { new this(); } }",
        "class K { [setA(1)]() {} }",
        "class K extends Object { constructor() { super(); setA(1); } }",
        // A clear not proven to run right after the registration, or of another handle.
        "const t = setTimeout(() => setA(1));\nif (a() > 5) clearTimeout(t);",
        "const t = setTimeout(() => setA(1));\nconsole.log(t);\nclearTimeout(t);",
        "const t = setTimeout(() => setA(1));\nclearTimeout(t);\n(globalThis as any).t = t;",
        "const t = setTimeout(() => setA(1));\nclearInterval(t);",
        "let t = setTimeout(() => setA(1));\nclearTimeout(t);",
        "const t = setTimeout(() => setA(1)), u = 0;\nclearTimeout(t);",
        "function cb() { setA(1); }\nconst t = setTimeout(cb);\nclearTimeout(t);\nsetTimeout(cb);",
        "const t = setTimeout(() => setA(1), { valueOf: () => 0 } as any);\nclearTimeout(t);",
        "function clearTimeout(_: unknown) {}\nconst t = setTimeout(() => setA(1));\nclearTimeout(t);",
        // A revert not proven: code between, a flush, another end, a spelling not the initial's.
        "setTimeout(() => { setA(1); flush(); setA(0); });",
        "setTimeout(() => { setA(1); console.log(1); setA(0); });",
        "setTimeout(async () => { setA(1); await 0; setA(0); });",
        "setTimeout(() => { setA(0); setA(1); });",
        "setTimeout(() => { setA(1); setA(0x0); });",
        "setTimeout(() => { setA(1); if (a()) setA(0); });",
    ] {
        let source = page(local);
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #198 (research 2.9): a plain signal proven never to change (`Calls::held`: setterless, or
/// every write the literal it holds) decides the branch it guards by its literal, and only
/// that branch moves: a prop it selects is evidence (the props premise), the read it skips is
/// none, and the guard's own read stays a read of a source that does not change (checklist K:
/// both operand orders, beside each sibling class). A signal's read it selects is no evidence
/// (nothing local proves it changes after the read): `main`'s answer. Runtime: `signal_writes`
/// `held-*`, `rm-*`.
#[test]
fn a_signal_that_never_changes_decides_only_its_own_branch() {
    let guards = |init: &str| {
        [
            format!("const [a] = createSignal({init});"),
            format!("const [a, setA] = createSignal({init});\nsetTimeout(() => setA({init}));"),
        ]
    };
    let page = |guard: &str, test: &str| {
        format!(
            "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App(props) {{\n{guard}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst [c] = createSignal(0);\nfunction hold() {{ return 0; }}\nconst m = createMemo(() => {{ b(); return false ? b() : 0; }});\nconst [d] = createSignal(() => false);\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        )
    };
    // The selected branch reads `props.on` whenever the test runs: reported. The same branch
    // reading `b()` (a timer writes it) keeps `main`'s answer: silent beside the setterless
    // guard, reported beside the inert one by its own read (a write shown).
    for (init, test) in [
        ("false", "a() || b()"),
        ("false", "!a() && b()"),
        ("false", "a() ? 1 : b()"),
        ("false", "!a() ? b() : 1"),
        ("0", "a() || b()"),
        ("''", "a() || b()"),
        ("null", "a() ?? b()"),
        ("true", "a() && b()"),
        ("true", "a() ? b() : 1"),
        ("false", "a() || (c() || b())"),
        ("false", "b() || a()"),
    ] {
        for guard in guards(init) {
            let source = page(&guard, &test.replace("b()", "props.on"));
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
        let [setterless, inert] = guards(init);
        if test != "b() || a()" {
            assert_none(RULE, &page(&setterless, test));
        }
        let source = page(&inert, test);
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    // The branch it skips is never read; a sibling that does not change, an unknown call, a
    // memo over a dead branch or a derived signal decides nothing new. The inert guard's read
    // beside them keeps `main`'s conservative report (its setter's use is a write shown),
    // unless every leaf the test evaluates never changes (#207 track B, `Slots::never`: alone,
    // beside a setterless signal, behind a branch the constants skip), or the test's
    // truthiness never flips whatever values its signals take (#207 track A, `Calls::range`:
    // `a() && b()`, `a` only ever `false`, is always falsy; `signal_writes` `flip-never-*`);
    // nothing it decides adds one.
    for (init, test, inert_reports) in [
        ("false", "a() && b()", 0),
        ("false", "a() ? b() : 1", 0),
        ("false", "a() ?? b()", 1),
        ("true", "a() || b()", 0),
        ("false", "false ? b() : a()", 0),
        ("false", "a() || (false && b())", 0),
        ("false", "a() || c()", 0),
        ("false", "a() || hold()", 1),
        // Not in the test's deciding position (an operator between): no grant.
        ("false", "(a() || b()) && 1", 1),
        ("false", "(a() || b()) === 5", 1),
        ("false", "a() || b() === 5", 1),
        ("false", "a() || b() + 1", 1),
        ("false", "a() || m()", 1),
        ("false", "a() || d()", 1),
        ("false", "a()", 0),
    ] {
        let [setterless, inert] = guards(init);
        assert_none(RULE, &page(&setterless, test));
        let source = page(&inert, test);
        assert_eq!(check(RULE, &source).len(), inert_reports, "{source}");
    }
    // Not a proof: a function given, a value not written as a primitive literal.
    for guard in [
        "const [a] = createSignal(() => false);",
        "const [a] = createSignal(-0);",
        "const [a] = createSignal(undefined);",
    ] {
        assert_none(RULE, &page(guard, "a() || b()"));
    }
}

/// #198's grant needs a proof that the branch a held signal opens can move the test: a prop
/// under the props premise. A signal's read there is none, whatever writes it (a timer, a
/// microtask: the write may come before the read, be cleared, reset, or write the same value;
/// opus-29 rounds 2 and 3), nor a memo or a snapshot the fold alone made (runtime:
/// `signal_writes` `rm-*`, equal). The other operand order keeps `main`'s answer.
#[test]
fn a_branch_a_held_signal_opens_needs_a_proof_the_test_moves() {
    let page = |local: &str, test: &str| {
        format!(
            "import {{ createSignal, createMemo, createEffect, onCleanup }} from 'solid-js';\nexport function App(props) {{\n{local}\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        )
    };
    for (local, test) in [
        (
            "const [a] = createSignal(1);\nconst [b, setB] = createSignal(2);\nsetTimeout(() => setB(3));",
            "a() && b()",
        ),
        (
            "const [b] = createSignal(2);\nconst [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));",
            "b() && a()",
        ),
        (
            "const [b] = createSignal(2);\nconst [a, setA] = createSignal(1);\nfunction never() { setA(0); }",
            "b() && a()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst n = createMemo(() => b());",
            "a() || n()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst x = a() || b();",
            "x",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(v => v + 1));",
            "a() || b()",
        ),
        // A flip not deferred: before the read, in an IIFE, at disposal.
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetB(1);",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\n(() => setB(1))();",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nonCleanup(() => setB(1));",
            "a() || b()",
        ),
        // A prop not in the deciding position.
        ("const [a] = createSignal(false);", "a() || props.on === 1"),
        // opus-29: a handle that may be cleared, a write of the first truthiness back, another
        // timer resetting it, a write guarded by a value that never holds, an observer.
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nconst t = setTimeout(() => setB(1));\nclearTimeout(t);",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nconst t = setInterval(() => setB(1));\nclearInterval(t);",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nwindow.t = requestAnimationFrame(() => setB(1));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => { setB(1); setB(0); });",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nsetTimeout(() => setB(0));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => { if (b() > 5) setB(1); });",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nnew ResizeObserver(() => setB(1));",
            "a() || b()",
        ),
        // A deferred flip only a branch the constants never take holds, or after a return.
        (
            "const DEBUG = false;\nconst [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nif (DEBUG) setTimeout(() => setB(1));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => { if (false) setB(1); });",
            "a() || b()",
        ),
    ] {
        assert_none(RULE, &page(local, test));
    }
    // A timer's or a microtask's flip: no proof (the timer grant is dropped), silent.
    for (local, test) in [
        (
            "const [a] = createSignal(1);\nconst [b, setB] = createSignal(2);\nsetTimeout(() => setB(0));",
            "a() && b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetInterval(() => setB(1));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nqueueMicrotask(() => setB(1));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => { setB(1); });",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(0.0));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(async () => { await new Promise(() => {}); setB(1); });",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [c] = createSignal(0);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));",
            "a() || (c() || b())",
        ),
    ] {
        assert_none(RULE, &page(local, test));
    }
    // A prop under the premise: reported.
    for (local, test) in [
        ("const [a] = createSignal(1);", "a() && props.on"),
        ("const [a] = createSignal(1);", "a() && props.f()"),
        ("const [a] = createSignal(1);", "!!a() && !props.on"),
        ("const [a] = createSignal(true);", "a() ? props.on : 1"),
        (
            "const [a] = createSignal(false);\nconst [c] = createSignal(0);",
            "a() || (c() || props.on)",
        ),
    ] {
        let source = page(local, test);
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #170 review: a `this is` method of a props object proven not a union narrows it (to the
/// intersection with the guard's type), so a `<Show>` whose child reads the props loses that
/// narrowing; nine aliases read first do not hide it. Untyped props (`any`) have no guard: the
/// `<Show>` of `!props.post() ? … : props.post().title` above stays.
#[test]
fn a_this_guard_on_props_proven_not_a_union_keeps_the_fragment() {
    let aliases: String = (0..9)
        .map(|i| format!("const c{i} = Math.random() > 0.01;\n"))
        .collect();
    let source = format!(
        "{aliases}interface Props {{\n  flag: boolean;\n  inbox: {{ value: string | number }};\n  ready(): this is {{ inbox: {{ value: string }} }};\n}}\nexport function View(props: Props) {{\n  return props.flag && c0 && c1 && c2 && c3 && c4 && c5 && c6 && c7 && c8 && props.ready() ? <b>{{props.inbox.value.toUpperCase()}}</b> : <i />;\n}}\n"
    );
    let diagnostics = check(RULE, &source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    let fixes: Vec<&str> = diagnostics[0]
        .suggestions
        .iter()
        .map(|suggestion| suggestion.message.as_str())
        .collect();
    assert!(
        !fixes.is_empty() && fixes.iter().all(|fix| !fix.contains("<Show>")),
        "{fixes:?}"
    );
}

/// Checklist M: a decider whose setter escapes (exported with its tuple, aliased, handed on,
/// published) is no held signal: `a() || b()` keeps `main`'s answer, reported by `a()` itself
/// (a write shown), and the same with nothing writing `b` (so not by the grant).
#[test]
fn an_escaping_setter_is_no_held_decider() {
    for (module, local) in [
        ("export const [a, setA] = createSignal(false);", ""),
        (
            "",
            "const [a, setA] = createSignal(false);\nconst s = setA;\nsetTimeout(() => s(true));",
        ),
        (
            "",
            "const [a, setA] = createSignal(false);\nprops.take(setA);",
        ),
        (
            "",
            "const [a, setA] = createSignal(false);\nObject.assign(window, { setA });",
        ),
    ] {
        for write in ["setTimeout(() => setB(1));", ""] {
            let source = format!(
                "import {{ createSignal }} from 'solid-js';\n{module}\nexport function App(props) {{\n{local}\nconst [b, setB] = createSignal(0);\n{write}\nif (a() || b()) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
            );
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
}

/// #207: a test whose truthiness every value its signals can take settles never decides
/// differently (`Calls::range`): `a() && b()` with `a` written `1` then `2` and `b` holding `2`
/// is always truthy, in either operand order. A write of the other truthiness, of a value the
/// module does not know, or through a use it does not follow keeps the report. Runtime:
/// `signal_writes` `main-fp-*-same-truthiness` (silent, equal), `keep-flip-*` (stale).
#[test]
fn a_test_whose_truthiness_never_flips_is_not_reported() {
    let page = |declarations: &str, test: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App(props) {{\n{declarations}\nif ({test}) return <i>yes</i>;\nreturn <b>no</b>;\n}}"
        )
    };
    let reachable = "const [b] = createSignal(2);\nconst [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));";
    let changing = "const [a] = createSignal(1);\nconst [b, setB] = createSignal(2);\nsetTimeout(() => setB(3));";
    for (declarations, test) in [
        (reachable, "a() && b()"),
        (reachable, "b() && a()"),
        (reachable, "!a() || !b()"),
        (changing, "b() && a()"),
        (changing, "a() ? b() : 0"),
        (
            "const [a, setA] = createSignal('x');\nsetTimeout(() => setA('y'));\nsetTimeout(() => setA((v) => 'z'));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(''));\nsetTimeout(() => setA(null));",
            "a() || false",
        ),
    ] {
        assert_none(RULE, &page(declarations, test));
    }
    // Always falsy, so the test is what it opens: a prop, which may change (the props premise).
    let source = page(
        "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(''));\nsetTimeout(() => setA(null));",
        "a() || props.on",
    );
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    for (declarations, test) in [
        // The other truthiness: `2` to `0`, `'x'` to `''`, `1` to `null`.
        (
            "const [b] = createSignal(2);\nconst [a, setA] = createSignal(2);\nsetTimeout(() => setA(0));",
            "a() && b()",
        ),
        (
            "const [a, setA] = createSignal('x');\nsetTimeout(() => setA(''));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(() => null));",
            "a()",
        ),
        // A value the module does not know: a prop, a global, a computed value, an updater.
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(props.v));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(NaN));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(-0));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(0n));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA((v) => v - 1));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA({ valueOf: () => 0 }));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(async () => 1));",
            "a()",
        ),
        // A use the facts do not follow: passed on, aliased, `.call`, a spread.
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));\nregister(setA);",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nconst set = setA;\nsetTimeout(() => set(0));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA.call(null, 0));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nconst v = [0];\nsetTimeout(() => setA(...v));",
            "a()",
        ),
        // The closed world of the setter's uses (checklist M): exported, handed to the global
        // object, called through `Reflect.apply` or a sequence, written through `eval` (an
        // opaque module reports nothing: `main`'s answer, silent, so not listed).
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));\nexport { setA };",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));\nObject.assign(window, { setA });",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => Reflect.apply(setA, null, [0]));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => (0, setA)(0));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA((0)));",
            "a()",
        ),
        // A derived signal, a nullish test.
        (
            "const [a, setA] = createSignal(() => 1);\nsetTimeout(() => setA(2));",
            "a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));",
            "a() ?? props.on",
        ),
    ] {
        let source = page(declarations, test);
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    // A test that never flips runs its branch as plain code, but a changing choice it returns
    // keeps the early return's report (review of #166, round 4), as for a narrowed read.
    let source = page(
        "const [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));\nconst [c, setC] = createSignal(false);\nsetTimeout(() => setC(true));",
        "a()",
    )
    .replace("return <i>yes</i>;", "return c() ? <i>x</i> : <b>y</b>;");
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    // A final conditional return whose test never flips: silent.
    let source = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [a, setA] = createSignal(1);\nsetTimeout(() => setA(2));\nreturn a() ? <i>yes</i> : <b>no</b>;\n}";
    assert_none(RULE, source);
}

/// #207 (review of #215, round 2): every signal a test reads counts, however many. Three to
/// six signals whose setters only a function nothing calls uses, `if (a() + b() + c() > 0)`:
/// silent (runtime: `signal_writes` `inert-three-dormant`, equal), past the evaluation's
/// inline set too (`Unchanging::join` proves the signals it holds on the spot); any one of
/// them written where it runs, first, in the middle or last, keeps the report.
#[test]
fn every_never_changing_signal_a_test_reads_counts_however_many() {
    let page = |count: usize, changing: Option<usize>| {
        let mut body = String::new();
        for index in 0..count {
            body += &format!("const [s{index}, set{index}] = createSignal({index});\n");
        }
        let writes: Vec<String> = (0..count).map(|index| format!("set{index}(9);")).collect();
        body += &format!("function dormant() {{ {} }}\n", writes.join(" "));
        if let Some(index) = changing {
            body += &format!("setTimeout(() => set{index}(7));\n");
        }
        let sum: Vec<String> = (0..count).map(|index| format!("s{index}()")).collect();
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\n{body}if ({} > 0) return <i>yes</i>;\nreturn <b>no</b>;\n}}",
            sum.join(" + ")
        )
    };
    for count in 3..=6 {
        assert_none(RULE, &page(count, None));
        for changing in [0, count / 2, count - 1] {
            let source = page(count, Some(changing));
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
}

/// Facts C7 and F2: a test that calls one of the component's derived accessors (`const open =
/// () => b()`, `Slots::derived`) is evidence where fact F2 proves the plain signal it reads
/// flips after the component's run read it, and moves the run to another `return`
/// (`CheckCx::flips_choice`), the two rendering different output. Runtime: `solid_equiv`
/// `writes` `consumers_hold_at_runtime` (six builds).
#[test]
fn a_derived_accessor_reported_where_f2_proves_the_choice_flips() {
    let page = |accessors: &str, test: &str, yes: &str, no: &str| {
        format!(
            "import {{ createSignal, createMemo, untrack, flush }} from 'solid-js';\nimport {{ Button }} from './button';\nexport function App(props) {{\nconst [b, setB] = createSignal(false);\nconst [t, setT] = createSignal(1);\n{accessors}\nif ({test}) return {yes};\nreturn {no};\n}}"
        )
    };
    let open = "const open = () => b();";
    let yes = "<i>yes</i>";
    let no = "<b onClick={() => setB(true)}>no</b>";
    for (accessors, test, yes, no) in [
        (open, "open()", yes, no),
        (
            open,
            "!open()",
            "<i onClick={() => setB(true)}>yes</i>",
            "<b>no</b>",
        ),
        (
            "const open = () => !b();",
            "open()",
            "<i onClick={() => setB(true)}>yes</i>",
            "<b>no</b>",
        ),
        (
            open,
            "open()",
            yes,
            "<b><u onClick={() => setB(true)}>no</u></b>",
        ),
        (
            open,
            "open()",
            yes,
            "<b class=\"x\">{'label'}<i onClick={() => setB(true)}>no {`n`}</i></b>",
        ),
        // F2-b: `!` however many, and `+` and comparisons of primitives in the template.
        (open, "!!open()", yes, no),
        (
            "const open = () => !!b();",
            "!!!open()",
            "<i onClick={() => setB(true)}>yes</i>",
            "<b>no</b>",
        ),
        (
            open,
            "open()",
            yes,
            "<b title={'n: ' + (b() === false)} onClick={() => setB(true)}>no</b>",
        ),
    ] {
        let source = page(accessors, test, yes, no);
        let diagnostics = check(RULE, &source);
        assert_eq!(
            spans(&source, &diagnostics),
            [format!("return {yes};")],
            "{source}"
        );
    }
    // A timer the run registers right before the `return` it takes.
    let timer = "import { createSignal } from 'solid-js';\nexport const App = () => {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <i>yes</i>;\nsetTimeout(() => setB(true));\nreturn <b>no</b>;\n};";
    assert_eq!(check(RULE, timer).len(), 1);
    // The guard's fixes, as on the certain path.
    let source = page(open, "open()", yes, no);
    let diagnostics = check(RULE, &source);
    assert_eq!(
        fixed_by(RULE, &source, &diagnostics[0], 0),
        source
            .replace("untrack, flush }", "untrack, flush, Show }")
            .replace(
                "if (open()) return <i>yes</i>;\nreturn <b onClick={() => setB(true)}>no</b>;",
                "return <Show when={open()} fallback={<b onClick={() => setB(true)}>no</b>}><i>yes</i></Show>;"
            )
    );
    assert_eq!(
        fixed_by(RULE, &source, &diagnostics[0], 1),
        source.replace(
            "if (open()) return <i>yes</i>;\nreturn <b onClick={() => setB(true)}>no</b>;",
            "return <>{open() ? <i>yes</i> : <b onClick={() => setB(true)}>no</b>}</>;"
        )
    );
}

/// Facts C7 and F2: silent wherever F2 declines (each a case the parked consumers' reviews, C7
/// rounds 1 to 3, found reported and never stale, or a shape not proven), or the two
/// `return`s may render alike.
#[test]
fn a_derived_accessor_silent_where_f2_declines() {
    let page = |accessors: &str, test: &str, yes: &str, no: &str| {
        format!(
            "import {{ createSignal, createMemo, untrack, flush }} from 'solid-js';\nimport {{ Button }} from './button';\nexport function App(props) {{\nconst [b, setB] = createSignal(false);\nconst [t, setT] = createSignal(1);\n{accessors}\nif ({test}) return {yes};\nreturn {no};\n}}"
        )
    };
    let open = "const open = () => b();";
    let yes = "<i>yes</i>";
    let no = "<b onClick={() => setB(true)}>no</b>";
    let listener = |template: &'static str| (open, "open()", yes, template);
    for (accessors, test, yes, no) in [
        // A body that may never flip, or not a direct read (C7 round 1: `b() === b()`, a
        // comparison of another kind, a memo re-running to the same value, JSX in it).
        ("const open = () => (b());", "open() && 1", yes, no),
        // F2-b's twins: `!!` of another read; `+` of an object in the template taken.
        (open, "!!open(1)", yes, no),
        (
            open,
            "open()",
            yes,
            "<b title={'n: ' + props} onClick={() => setB(true)}>no</b>",
        ),
        ("const open = () => b() === b();", "open()", yes, no),
        ("const open = () => b() === 'on';", "open()", yes, no),
        ("const open = () => b() && t();", "open()", yes, no),
        (
            "const m = createMemo(() => b()); const open = () => m();",
            "open()",
            yes,
            no,
        ),
        ("const open = () => `${b()}`;", "open()", yes, no),
        ("const open = () => (<i />, b());", "open()", yes, no),
        ("const open = () => t();", "open()", yes, no),
        // Not a derived accessor read where it is initialized, or one that escapes.
        ("const open = () => b(); untrack(open);", "open()", yes, no),
        (
            "const open = () => b(); const memo = createMemo(open);",
            "open()",
            yes,
            no,
        ),
        (
            "const open = () => b(); props.ref?.(open);",
            "open()",
            yes,
            no,
        ),
        ("let open = () => b();", "open()", yes, no),
        (
            "const open = function () { return b(); };",
            "open()",
            yes,
            no,
        ),
        ("const open = () => { return b(); };", "open()", yes, no),
        ("const open = async () => b();", "open()", yes, no),
        ("const open = (n) => b();", "open()", yes, no),
        (open, "open(1)", yes, no),
        (open, "open?.()", yes, no),
        (
            "const inner = () => b(); const open = () => inner();",
            "open()",
            yes,
            no,
        ),
        ("const open = () => props.open;", "open()", yes, no),
        // No write provably changes it after the read: one that never runs, one before the
        // read, one of the same truthiness, none in the template taken.
        (
            "if (false) setB(true); const open = () => b();",
            "open()",
            yes,
            "<b>no</b>",
        ),
        (
            "setB(true); flush(); const open = () => b();",
            "open()",
            yes,
            no,
        ),
        listener("<b onClick={() => setB(0)}>no</b>"),
        (
            open,
            "open()",
            "<i onClick={() => setB(true)}>yes</i>",
            "<b>no</b>",
        ),
        // Something may stop the event or call the listener first (C7 rounds 2 and 3).
        listener("<b><Button onClick={() => setB(true)} /></b>"),
        listener("<b>{<u onClick={() => setB(true)} />}</b>"),
        listener("<Button onClick={() => setB(true)} />"),
        listener("<b {...props} onClick={() => setB(true)}>no</b>"),
        listener("<b ref={(el) => el.click()} onClick={() => setB(true)}>no</b>"),
        listener("<b onLoad={() => setB(true)}>no</b>"),
        listener("<b onClickCapture={() => setB(true)}>no</b>"),
        listener("<b onClick={() => setB(false)}><u onClick={() => setB(true)}>no</u></b>"),
        listener(
            "<b><u ref={(el) => el.parentElement.addEventListener('click', (e) => e.stopPropagation(), true)} /><i onClick={() => setB(true)}>no</i></b>",
        ),
        listener("<b use:stop><i onClick={() => setB(true)}>no</i></b>"),
        listener(
            "<b on:click={(e) => e.stopPropagation()}><i onClick={() => setB(true)}>no</i></b>",
        ),
        listener("<b>{props.icon}<i onClick={() => setB(true)}>no</i></b>"),
        listener(
            "<b onClick={() => setB(true)}><u onClick={(e) => e.stopPropagation()}>no</u></b>",
        ),
        // C7 round 3's open findings: an inline string handler; a tag that never renders.
        listener("<b onclick=\"event.stopPropagation()\"><u onClick={() => setB(true)}>no</u></b>"),
        listener("<b><audio><u onClick={() => setB(true)}>no</u></audio></b>"),
        listener("<b><svg><defs><g onClick={() => setB(true)} /></defs></svg></b>"),
        listener("<b><datalist><u onClick={() => setB(true)}>no</u></datalist></b>"),
        // No pointer reaches it.
        listener("<b disabled onClick={() => setB(true)}>no</b>"),
        listener("<b hidden><u onClick={() => setB(true)}>no</u></b>"),
        listener("<input type=\"hidden\" onClick={() => setB(true)} />"),
        listener("<input type={props.type} onClick={() => setB(true)} />"),
        listener("<b><template><u onClick={() => setB(true)}>no</u></template></b>"),
        listener("<dialog onClick={() => setB(true)}>no</dialog>"),
        listener("<dialog open={props.open} onClick={() => setB(true)}>no</dialog>"),
        listener("<details open><u onClick={() => setB(true)}>no</u></details>"),
        listener("<b hidden={props.hidden} onClick={() => setB(true)}>no</b>"),
        // A run may render nothing.
        listener("props.fallback"),
        // The two `return`s may render alike (one tag, the same static markup; one tag, a part
        // not static or not written as is: F2-c declines), or the other may not complete.
        (open, "open()", "<b>no</b>", no),
        (open, "open()", "<b>\n  no\n</b>", no),
        (open, "open()", "<b tabindex=\"0\">no</b>", no),
        (open, "open()", "<b>yes &amp; no</b>", no),
        (
            open,
            "open()",
            "<b><u>yes</u></b>",
            "<b onClick={() => setB(true)}><Button /></b>",
        ),
        (open, "open()", "<i>{props.x.y}</i>", no),
        (open, "open()", "<i><Button /></i>", no),
        (open, "open()", "fail()", no),
        (open, "open()", "<i ref={props.ref}>yes</i>", no),
    ] {
        assert_none(RULE, &page(accessors, test, yes, no));
    }
    // Returns that cannot run, and runs that render nothing (C7 round 3).
    let body = |body: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\nconst [b, setB] = createSignal(false);\nconst open = () => b();\n{body}\n}}"
        )
    };
    for statements in [
        format!("if (open()) return {yes};\nthrow new Error('off');\nreturn {no};"),
        format!("{{ return {no}; if (open()) return {yes}; }}\nreturn {no};"),
        format!("if (open()) return {yes};\nwhile (true) {{}}\nreturn {no};"),
        format!("while (true) {{}}\nif (open()) return {yes};\nreturn {no};"),
    ] {
        assert_none(RULE, &body(&statements));
    }
    // Called before its declarator; shadowed; a signal of the module (another run may have
    // written it); a component the module itself renders.
    for source in [
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\nconst [b, setB] = createSignal(false);\nif (open()) return {yes};\nconst open = () => b();\nreturn {no};\n}}"
        ),
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\nconst [b, setB] = createSignal(false);\nconst open = () => b();\n{{\nconst open = () => 1;\nif (open()) return {yes};\n}}\nreturn {no};\n}}"
        ),
        format!(
            "import {{ createSignal }} from 'solid-js';\nconst [b, setB] = createSignal(false);\nexport const App = () => {{\nconst open = () => b();\nif (open()) return {yes};\nreturn {no};\n}};"
        ),
        format!(
            "import {{ createSignal }} from 'solid-js';\nfunction App() {{\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return {yes};\nreturn {no};\n}}\nexport const Page = () => <App />;"
        ),
    ] {
        assert_none(RULE, &source);
    }
}

/// Fact F2's questions share one visit of the module (`solid_semantic::writes::Module`), and
/// each reads only its component's code: asked once per signal and component (memoized), with
/// no bound on the module's primitive calls or a component's accessors. n exported components
/// each with a derived guard, each reported; n components each with four accessors over three
/// signals, each signal asked; one component with n signals, each in a guard (F2 declines a
/// component creating more than 16); one component with n guards on one signal: asked once.
#[test]
fn derived_guards_cost_linear_time() {
    let components = |n: usize| {
        let mut source = String::from("import { createSignal } from 'solid-js';\n");
        for index in 0..n {
            source.push_str(&format!(
                "export function A{index}() {{\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <i>yes</i>;\nreturn <b onClick={{() => setB(true)}}>no</b>;\n}}\n"
            ));
        }
        source
    };
    // Past the 16 primitive calls #288 bounded F2 to.
    assert_eq!(check(RULE, &components(17)).len(), 17);
    assert_eq!(check(RULE, &components(40)).len(), 40);
    support::scaling::assert_linear(
        "components-return-once: derived guards, one per component",
        32,
        components,
        |source| check(RULE, source).len(),
    );
    // Four accessors over three signals per component, each signal's in a guard (#288 asked
    // of two signals at most): `shut`'s branch is the one taken, `open`'s the other run's;
    // `on` and `up` are asked too, and declined (their runs read `b` first, which F2 vouches
    // for only in `b`'s question).
    let accessors = |n: usize| {
        let mut source = String::from("import { createSignal } from 'solid-js';\n");
        for index in 0..n {
            source.push_str(&format!(
                "export function A{index}() {{\nconst [b, setB] = createSignal(false);\nconst [c, setC] = createSignal(false);\nconst [d, setD] = createSignal(false);\nconst open = () => b();\nconst shut = () => !b();\nconst on = () => c();\nconst up = () => d();\nif (open()) return <i>yes</i>;\nif (shut()) return <s onClick={{() => setB(true)}}>shut</s>;\nif (on()) return <u onClick={{() => setC(true)}}>on</u>;\nif (up()) return <em onClick={{() => setD(true)}}>up</em>;\nreturn <b>no</b>;\n}}\n"
            ));
        }
        source
    };
    assert_eq!(check(RULE, &accessors(1)).len(), 2, "{}", accessors(1));
    assert_eq!(check(RULE, &accessors(9)).len(), 18);
    support::scaling::assert_linear(
        "components-return-once: four accessors, three signals per component",
        32,
        accessors,
        |source| check(RULE, source).len(),
    );
    // One component with n signals, each in a guard (the review of #293's B1): F2 reads the
    // component once per signal it is asked of, and answers only for a component creating at
    // most `writes::SIGNALS` (16) signals, so the questions past it stop before its code.
    let signals = |n: usize| {
        let mut source =
            String::from("import { createSignal } from 'solid-js';\nexport function App() {\n");
        for k in 0..n {
            source.push_str(&format!(
                "const [s{k}, set{k}] = createSignal(false);\nconst g{k} = () => s{k}();\n"
            ));
        }
        for k in 0..n {
            source.push_str(&format!("if (g{k}()) return <i>{k}</i>;\n"));
        }
        let writes: String = (0..n).map(|k| format!("set{k}(true);")).collect();
        source.push_str(&format!(
            "return <b onClick={{() => {{{writes}}}}}>no</b>;\n}}\n"
        ));
        source
    };
    support::scaling::assert_linear(
        "components-return-once: one component, n signals in guards",
        32,
        signals,
        |source| check(RULE, source).len(),
    );
    let guards = |n: usize| {
        let mut source = String::from(
            "import { createSignal } from 'solid-js';\nexport function App(props) {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\n",
        );
        for index in 0..n {
            source.push_str(&format!("if (props.x{index}) {{ const y = 1; }}\n"));
        }
        source.push_str(
            "if (open()) return <i>yes</i>;\nreturn <b onClick={() => setB(true)}>no</b>;\n}\n",
        );
        source
    };
    assert_eq!(check(RULE, &guards(2)).len(), 1);
    support::scaling::assert_linear(
        "components-return-once: one derived guard, n statements before it",
        32,
        guards,
        |source| check(RULE, source).len(),
    );
}

/// F2-b's shapes as plain sources (the delta gate reads string literals, not `format!`): a
/// `!!` test, and `+` and `===` in the template taken; each reported, its twin one token apart
/// (the same truthiness written) silent. Each is a `solid_equiv` `writes` consumer probe, stale
/// in all six builds.
#[test]
fn f2b_literal_sources() {
    const DOUBLE_NOT: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (!!open()) return <i>yes</i>;\nreturn <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const DOUBLE_NOT_SAME: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (!!open()) return <i>yes</i>;\nreturn <b id=\"t\" onClick={() => setB(0)}>no</b>;\n}\n";
    const PLUS: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <i>yes</i>;\nreturn <b id=\"t\" title={'n: ' + (b() === false)} onClick={() => setB(true)}>no</b>;\n}\n";
    const PLUS_SAME: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <i>yes</i>;\nreturn <b id=\"t\" title={'n: ' + (b() === false)} onClick={() => setB(0)}>no</b>;\n}\n";
    for source in [DOUBLE_NOT, PLUS] {
        assert_eq!(
            spans(source, &check(RULE, source)),
            ["return <i>yes</i>;"],
            "{source}"
        );
    }
    for source in [DOUBLE_NOT_SAME, PLUS_SAME] {
        assert!(check(RULE, source).is_empty(), "{source}");
    }
}

/// M17's shapes as plain sources (the delta gate reads string literals): each reported, its
/// twin silent. Each is a `solid_equiv` `writes` consumer probe, stale in all six builds where
/// reported.
/// - F2-c: two `return`s of one tag, different static markup (text; class tokens); twins: the
///   same markup, or a difference the browser may not show (white space in a class or at an
///   edge, a class's order or repeats).
/// - `x() || …` returning the written literal; twin: a literal the server inserts as markup.
/// - `??`: a nullish first literal; twin: neither literal nullish (`false ?? …` is `false`).
/// - A setter use in a branch never run (a listener of an early return the run skips; an `if`
///   whose test is a literal); twin: one in the branch taken.
/// - An accessor nothing names; twin: one handed to a timer.
#[test]
fn m17_literal_sources() {
    const SAME_TAG: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <b>yes</b>;\nreturn <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const CLASS_TOKENS: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <b class=\"yes\">x</b>;\nreturn <b id=\"t\" class=\"no\" onClick={() => setB(true)}>x</b>;\n}\n";
    const CLASS_RUN: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <b id=\"t\" class=\"x  y\" onClick={() => setB(true)}>no</b>;\nreturn <b id=\"t\" class=\"x y\" onClick={() => setB(true)}>no</b>;\n}\n";
    const CLASS_NBSP: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <b id=\"t\" class=\"x\u{a0}y\" onClick={() => setB(true)}>no</b>;\nreturn <b id=\"t\" class=\"x y\" onClick={() => setB(true)}>no</b>;\n}\n";
    const CLASS_EDGE: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <b id=\"t\" class=\"x y \" onClick={() => setB(true)}>no</b>;\nreturn <b id=\"t\" class=\"x y\" onClick={() => setB(true)}>no</b>;\n}\n";
    const CLASS_REPEAT: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <b id=\"t\" class=\"x x\" onClick={() => setB(true)}>no</b>;\nreturn <b id=\"t\" class=\"x\" onClick={() => setB(true)}>no</b>;\n}\n";
    const CLASS_ORDER: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <b id=\"t\" class=\"y x\" onClick={() => setB(true)}>no</b>;\nreturn <b id=\"t\" class=\"x y\" onClick={() => setB(true)}>no</b>;\n}\n";
    const TITLE_EDGE: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <b id=\"t\" title=\"a \" onClick={() => setB(true)}>no</b>;\nreturn <b id=\"t\" title=\"a\" onClick={() => setB(true)}>no</b>;\n}\n";
    const TEXT_EDGE: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <b id=\"t\">no </b>;\nreturn <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const SAME_TAG_SAME: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <b id=\"t\">no</b>;\nreturn <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const OR_WRITTEN: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal('');\nconst open = () => b();\nreturn open() || <b id=\"t\" onClick={() => setB('yes')}>no</b>;\n}\n";
    const OR_WRITTEN_MARKUP: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal('');\nconst open = () => b();\nreturn open() || <b id=\"t\" onClick={() => setB('<i>yes</i>')}>no</b>;\n}\n";
    const COALESCE: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(null);\nconst open = () => b();\nreturn open() ?? <b id=\"t\" onClick={() => setB('yes')}>no</b>;\n}\n";
    const COALESCE_FALSE: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nreturn open() ?? <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const SKIPPED: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return <i onClick={() => setB(true)}>yes</i>;\nreturn <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const TAKEN: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (!open()) setB(true);\nif (open()) return <i>yes</i>;\nreturn <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const DEAD: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (false) setB(true);\nif (open()) return <i>yes</i>;\nreturn <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const LIVE: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (true) setB(true);\nif (open()) return <i>yes</i>;\nreturn <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const UNUSED: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nconst unused = () => b();\nif (open()) return <i>yes</i>;\nreturn <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const UNUSED_TIMER: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nconst unused = () => b();\nsetTimeout(unused);\nif (open()) return <i>yes</i>;\nreturn <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    for (source, reported) in [
        (SAME_TAG, "return <b>yes</b>;"),
        (CLASS_TOKENS, "return <b class=\"yes\">x</b>;"),
        (
            OR_WRITTEN,
            "open() || <b id=\"t\" onClick={() => setB('yes')}>no</b>",
        ),
        (
            COALESCE,
            "open() ?? <b id=\"t\" onClick={() => setB('yes')}>no</b>",
        ),
        (SKIPPED, "return <i onClick={() => setB(true)}>yes</i>;"),
        (DEAD, "return <i>yes</i>;"),
        (UNUSED, "return <i>yes</i>;"),
    ] {
        assert_eq!(spans(source, &check(RULE, source)), [reported], "{source}");
    }
    for source in [
        SAME_TAG_SAME,
        CLASS_RUN,
        CLASS_NBSP,
        CLASS_EDGE,
        CLASS_REPEAT,
        CLASS_ORDER,
        TITLE_EDGE,
        TEXT_EDGE,
        OR_WRITTEN_MARKUP,
        COALESCE_FALSE,
        TAKEN,
        LIVE,
        UNUSED_TIMER,
    ] {
        assert!(check(RULE, source).is_empty(), "{source}");
    }
}

/// F2-a: a final `return` of a conditional (`?:`, `&&`, `||`; parentheses and TypeScript's
/// wrappers aside) whose first test calls a derived accessor (or the signal), where fact F2
/// proves the signal flips after the run read it and a run would then return the other branch
/// (`CheckCx::flips_choice`, `Choice::other_value`), the two rendering different output (an
/// element of another tag, or a primitive that renders none). The compiler leaves a
/// `return`'s conditional plain JavaScript in every build; Solid 2.0.4 runs the component
/// once. Runtime: `solid_equiv` `writes` `consumers_hold_at_runtime` (six builds), each with a
/// twin one token apart.
#[test]
fn a_returned_conditional_reported_where_f2_proves_the_choice_flips() {
    let page = |before: &str, value: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\nconst [b, setB] = createSignal(false);\nconst open = () => b();\n{before}\nreturn {value};\n}}"
        )
    };
    let no = "<b onClick={() => setB(true)}>no</b>";
    for (before, value, reported) in [
        (
            "",
            format!("open() ? <i>yes</i> : {no}"),
            "open() ? <i>yes</i> : <b onClick={() => setB(true)}>no</b>",
        ),
        (
            "",
            format!("(open() ? <i>yes</i> : {no}) as any"),
            "open() ? <i>yes</i> : <b onClick={() => setB(true)}>no</b>",
        ),
        (
            "",
            format!("!open() ? {no} : <i>yes</i>"),
            "!open() ? <b onClick={() => setB(true)}>no</b> : <i>yes</i>",
        ),
        (
            "",
            format!("open() ? <i>yes</i> : !open() ? {no} : null"),
            "open() ? <i>yes</i> : !open() ? <b onClick={() => setB(true)}>no</b> : null",
        ),
        (
            "",
            format!("open() ? null : {no}"),
            "open() ? null : <b onClick={() => setB(true)}>no</b>",
        ),
        (
            "",
            format!("!open() && {no}"),
            "!open() && <b onClick={() => setB(true)}>no</b>",
        ),
        (
            "",
            format!("open() ? <i onClick={{() => setB(true)}}>yes</i> : {no}"),
            "open() ? <i onClick={() => setB(true)}>yes</i> : <b onClick={() => setB(true)}>no</b>",
        ),
        (
            "setTimeout(() => setB(true));",
            "open() && <b>yes</b>".to_owned(),
            "open() && <b>yes</b>",
        ),
        (
            "setTimeout(() => setB(true));",
            "open() ? <b>yes</b> : null".to_owned(),
            "open() ? <b>yes</b> : null",
        ),
        // M17: one tag, different static markup (F2-c); `||` returning the written literal.
        (
            "",
            format!("open() ? <b>yes</b> : {no}"),
            "open() ? <b>yes</b> : <b onClick={() => setB(true)}>no</b>",
        ),
        (
            "",
            format!("open() || {no}"),
            "open() || <b onClick={() => setB(true)}>no</b>",
        ),
    ] {
        let source = page(before, &value);
        assert_eq!(
            spans(&source, &check(RULE, &source)),
            [reported],
            "{source}"
        );
    }
    // `!x || …` from a truthy first literal: the other run returns `true`.
    let source = page(
        "",
        &format!("!open() || {}", no.replace("setB(true)", "setB(false)")),
    )
    .replace("createSignal(false)", "createSignal(true)");
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    // Silent: F2 declines, or the two values may render alike.
    for (before, value) in [
        // The same truthiness written; a delay past 10 s; disabled.
        (
            "",
            format!(
                "open() ? <i>yes</i> : {}",
                no.replace("setB(true)", "setB(0)")
            ),
        ),
        (
            "setTimeout(() => setB(true), 10001);",
            "open() && <b>yes</b>".to_owned(),
        ),
        (
            "",
            "!open() && <button disabled onClick={() => setB(true)}>no</button>".to_owned(),
        ),
        // The choice already in JSX: the compiler memoizes it.
        ("", format!("<>{{open() ? <i>yes</i> : {no}}}</>")),
        // One tag, the same markup; two primitives; a string the server inserts as markup; a
        // branch that is not static markup; `??` with neither literal nullish; `||` whose
        // written literal is a string the server inserts as markup.
        ("", format!("open() ? <b>no</b> : {no}")),
        (
            "setTimeout(() => setB(true));",
            "open() ? 'yes' : null".to_owned(),
        ),
        ("", format!("open() ? '<i>yes</i>' : {no}")),
        ("", format!("open() ? <i>{{fail()}}</i> : {no}")),
        ("", format!("open() ?? {no}")),
        (
            "",
            format!(
                "open() || {}",
                no.replace("setB(true)", "setB('<i>yes</i>')")
            ),
        ),
        // A later test only: the first decides nothing F2 proves.
        (
            "",
            format!("fail() ? <i>yes</i> : open() ? <u>u</u> : {no}"),
        ),
    ] {
        assert_none(RULE, &page(before, &value));
    }
    // No fix where only a timer's write is proven: it commits as the first render settles,
    // which the fix would change (the fix check's contract).
    let timer = page("setTimeout(() => setB(true));", "open() && <b>yes</b>");
    assert!(check(RULE, &timer)[0].suggestions.is_empty(), "{timer}");
    // The fixes, as on the certain path: `<Show>` and the fragment.
    let source = page("", &format!("open() ? <i>yes</i> : {no}"));
    let diagnostics = check(RULE, &source);
    assert_eq!(
        fixed_by(RULE, &source, &diagnostics[0], 0),
        source
            .replace("import { createSignal }", "import { createSignal, Show }")
            .replace(
                "return open() ? <i>yes</i> : <b onClick={() => setB(true)}>no</b>;",
                "return <Show when={open()} fallback={<b onClick={() => setB(true)}>no</b>}><i>yes</i></Show>;"
            )
    );
    assert_eq!(
        fixed_by(RULE, &source, &diagnostics[0], 1),
        source.replace(
            "return open() ? <i>yes</i> : <b onClick={() => setB(true)}>no</b>;",
            "return <>{open() ? <i>yes</i> : <b onClick={() => setB(true)}>no</b>}</>;"
        )
    );
}

/// F2-a's early returns of a primitive (`Returned::primitive`): `return null;` and `return;`
/// render no element, the other `return` an element. Runtime: `solid_equiv` `writes`.
#[test]
fn an_early_primitive_return_reported_where_f2_proves_the_choice_flips() {
    let page = |early: &str, write: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) {early}\nreturn <b onClick={{() => setB({write})}}>no</b>;\n}}"
        )
    };
    for early in ["return null;", "return;", "return false;"] {
        let source = page(early, "true");
        assert_eq!(spans(&source, &check(RULE, &source)), [early], "{source}");
        assert_none(RULE, &page(early, "0"));
    }
}

/// F2-a's shapes as plain sources (the delta gate reads string literals, not `format!`): each
/// reported, its twin one token apart silent; each a `solid_equiv` `writes` consumer probe.
#[test]
fn f2a_literal_sources() {
    const TERNARY: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nreturn open() ? <i>yes</i> : <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const TERNARY_SAME: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nreturn open() ? <i>yes</i> : <b id=\"t\" onClick={() => setB(0)}>no</b>;\n}\n";
    const TERNARY_FRAGMENT: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nreturn <>{open() ? <i>yes</i> : <b id=\"t\" onClick={() => setB(true)}>no</b>}</>;\n}\n";
    const NOT_AND: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nreturn !open() && <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const NOT_AND_DISABLED: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nreturn !open() && <button id=\"t\" disabled onClick={() => setB(true)}>no</button>;\n}\n";
    const AND_TIMER: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nsetTimeout(() => setB(true));\nreturn open() && <b>yes</b>;\n}\n";
    const AND_LATE_TIMER: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nsetTimeout(() => setB(true), 10001);\nreturn open() && <b>yes</b>;\n}\n";
    const EARLY_NULL: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return null;\nreturn <b id=\"t\" onClick={() => setB(true)}>no</b>;\n}\n";
    const EARLY_NULL_SAME: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nif (open()) return null;\nreturn <b id=\"t\" onClick={() => setB(0)}>no</b>;\n}\n";
    const UNSELECTED: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(0);\nconst open = () => b();\nreturn open() ? <i id=\"t\" onClick={() => setB(1)}>yes</i> : <b id=\"t\" onClick={() => setB(1)}>no</b>;\n}\n";
    const UNSELECTED_OTHER: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(0);\nconst open = () => b();\nreturn open() ? <i id=\"t\" onClick={() => setB(1)}>yes</i> : <b id=\"t\" onClick={() => setB(0)}>no</b>;\n}\n";
    for source in [TERNARY, NOT_AND, AND_TIMER, EARLY_NULL, UNSELECTED] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
    for source in [
        TERNARY_SAME,
        TERNARY_FRAGMENT,
        NOT_AND_DISABLED,
        AND_LATE_TIMER,
        EARLY_NULL_SAME,
        UNSELECTED_OTHER,
    ] {
        assert!(check(RULE, source).is_empty(), "{source}");
    }
}

/// F2-a's cost: n exported components each with a returned conditional, each reported; one
/// component returning a chain of n conditionals the signal decides. Linear.
#[test]
fn returned_conditionals_cost_linear_time() {
    let components = |n: usize| {
        let mut source = String::from("import { createSignal } from 'solid-js';\n");
        for index in 0..n {
            source.push_str(&format!(
                "export function A{index}() {{\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nreturn open() ? <i>yes</i> : <b onClick={{() => setB(true)}}>no</b>;\n}}\n"
            ));
        }
        source
    };
    assert_eq!(check(RULE, &components(20)).len(), 20);
    support::scaling::assert_linear(
        "components-return-once: a returned conditional per component",
        32,
        components,
        |source| check(RULE, source).len(),
    );
    let chain = |n: usize| {
        let mut value = String::from("<b onClick={() => setB(true)}>no</b>");
        for index in 0..n {
            value = format!("open() ? <i>{index}</i> : !open() ? {value} : null");
        }
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\nconst [b, setB] = createSignal(false);\nconst open = () => b();\nreturn {value};\n}}\n"
        )
    };
    assert_eq!(check(RULE, &chain(3)).len(), 1);
    support::scaling::assert_linear(
        "components-return-once: a chain of returned conditionals",
        32,
        chain,
        |source| check(RULE, source).len(),
    );
}

/// The review of F2-a: `<Show when={left}>right</Show>` for a returned `left && right` only
/// where `left` renders nothing whenever it is falsy (a boolean, or a source none of whose
/// literals is `0` or `""`: `Range::blank`): `{0 && x}` renders `0`, `<Show when={0}>`
/// nothing. The fragment fix always. Plain sources (the fix and delta gates read them);
/// runtime: `solid_equiv` `writes` `and_fixes_render_what_the_expression_means`.
#[test]
fn the_and_show_fix_only_where_falsy_renders_nothing() {
    const REVIEW: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(1);\nconst open = () => b();\nreturn open() && <b onClick={() => setB(0)}>yes</b>;\n}\n";
    const REVIEW_BOOLEAN: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(true);\nconst open = () => b();\nreturn open() && <b onClick={() => setB(false)}>yes</b>;\n}\n";
    const DIRECT_NUMBER: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(1);\nreturn b() && <b onClick={() => setB(0)}>yes</b>;\n}\n";
    const DIRECT_BOOLEAN: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(true);\nreturn b() && <b onClick={() => setB(false)}>yes</b>;\n}\n";
    const EMPTY_STRING: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal('a');\nreturn b() && <b onClick={() => setB('')}>yes</b>;\n}\n";
    const NEGATED: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(false);\nconst open = () => !b();\nreturn open() && <b onClick={() => setB(true)}>yes</b>;\n}\n";
    const COMPARED: &str = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(1);\nreturn b() > 0 && <b onClick={() => setB(0)}>yes</b>;\n}\n";
    for (source, show) in [
        (REVIEW, false),
        (REVIEW_BOOLEAN, true),
        (DIRECT_NUMBER, false),
        (DIRECT_BOOLEAN, true),
        (EMPTY_STRING, false),
        (NEGATED, true),
        (COMPARED, true),
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        let messages: Vec<&str> = diagnostics[0]
            .suggestions
            .iter()
            .map(|suggestion| suggestion.message.as_str())
            .collect();
        assert_eq!(
            messages.iter().any(|message| message.contains("<Show>")),
            show,
            "{source}: {messages:?}"
        );
        assert!(
            messages.iter().any(|message| message.contains("fragment")),
            "{source}: {messages:?}"
        );
    }
}

/// Fact M1 (effective change, `CheckCx::unchanging`): an early return on a lone read of a
/// signal no write of which can change it is silent; each twin, one token apart, is reported.
/// The writes: one in a branch the constants never take (#173), under a literal `<Show
/// when={false}>`, in a slot a local component never reads, in an empty array's callback,
/// after a certain throw, of the value read, by an identity updater. A write before the read
/// in the same run (#240) is reported: Solid 2.0.4 stages it, the read returns the committed
/// value, and the flush then changes it (`solid_equiv`'s `signal_writes`, `m1-*`).
#[test]
fn a_write_that_never_changes_the_signal_is_no_change() {
    let page = |module: &str, writer: &str| {
        format!(
            "import {{ createSignal, Show }} from \"solid-js\";\n{module}\nconst [s, setS] = createSignal(false);\nexport function Page() {{\n  if (s()) return <i>yes</i>;\n  return <b>no</b>;\n}}\nexport function App() {{\n  return <div>{writer}<Page /></div>;\n}}\n"
        )
    };
    let kid = "function Kid() { return <p />; }";
    let reads = "function Kid(props) { return <p onClick={props.onPick} />; }";
    for (module, writer, reported) in [
        ("const DEBUG = false;\nif (DEBUG) setS(true);", "", false),
        ("let DEBUG = false;\nif (DEBUG) setS(true);", "", true),
        (
            "",
            "<Show when={false}><i onClick={() => setS(true)} /></Show>",
            false,
        ),
        (
            "",
            "<Show when={s}><i onClick={() => setS(true)} /></Show>",
            true,
        ),
        (kid, "<Kid onPick={() => setS(true)} />", false),
        (reads, "<Kid onPick={() => setS(true)} />", true),
        (
            "",
            "<i onClick={() => [].forEach(() => setS(true))} />",
            false,
        ),
        (
            "",
            "<i onClick={() => [0].forEach(() => setS(true))} />",
            true,
        ),
        ("", "<i onClick={() => { null.x; setS(true); }} />", false),
        ("", "<i onClick={() => { null?.x; setS(true); }} />", true),
        ("", "<i onClick={() => setS(s())} />", false),
        ("", "<i onClick={() => setS(!s())} />", true),
        ("", "<i onClick={() => setS((p) => p)} />", false),
        ("", "<i onClick={() => setS((p) => !p)} />", true),
        // Passed on: whoever receives it may write another value (the premise).
        ("", "<i onClick={setS} />", true),
    ] {
        let source = page(module, writer);
        assert_eq!(!check(RULE, &source).is_empty(), reported, "{source}");
    }
    // A `NaN` seed: `setS(s())` notifies (`NaN !== NaN`) and every read is `NaN`, but
    // `createSignal(NaN)` is not proven given a value (`NaN` is a global the module reads):
    // no plain signal, so fact M1 does not narrow it; a conservative report, as on `main`
    // (`solid_equiv`'s `m1-nan-*`: no difference at run time). Given `0 / 0`, a value: the
    // write leaves `NaN`, silent (N1); its twin writes another value.
    for (seed, write, reported) in [
        ("NaN", "setS(s())", true),
        ("NaN", "setS(1)", true),
        ("0 / 0", "setS(s())", false),
        ("0 / 0", "setS(1)", true),
    ] {
        let source = format!(
            "import {{ createSignal }} from \"solid-js\";\nconst [s, setS] = createSignal({seed});\nexport function Page() {{\n  if (s()) return <i>yes</i>;\n  return <b>no</b>;\n}}\nexport const W = () => <i onClick={{() => {write}}} />;\n"
        );
        assert_eq!(!check(RULE, &source).is_empty(), reported, "{source}");
    }
    // #240: written before the read, in the same run.
    for test in ["(setS(1), s())", "(s(), setS(1), s())"] {
        let source = format!(
            "import {{ createSignal }} from \"solid-js\";\nexport function Page() {{\n  const [s, setS] = createSignal(false);\n  if ({test}) return <i>yes</i>;\n  return <b>no</b>;\n}}\n"
        );
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    // Such a signal beside a changing one keeps the changing read's evidence (#166).
    let source = "import { createSignal } from \"solid-js\";\nconst DEBUG = false;\nconst [a, setA] = createSignal(false);\nif (DEBUG) setA(true);\nconst [b, setB] = createSignal(0);\nexport const W = () => <i onClick={() => setB(1)} />;\nexport function Page() {\n  if (a() || b()) return <i>yes</i>;\n  return <b>no</b>;\n}\n";
    assert_eq!(check(RULE, source).len(), 1, "{source}");
}

/// The `<Show>` fix of `a && b` a type grant offers (`CheckCx::never_blank_renders`, the
/// T-gates of adviser rulings 2026-12-07 §4): where the facts cannot prove `a` never `0`, `""`,
/// `0n` or `NaN`, the type layer may, and only with every one of its questions answering yes.
/// The questions as `kind@token`; `None`: no grant (the fragment alone, whatever the answers).
fn grant_questions(source: &str) -> Option<Vec<String>> {
    use solid_check::types::{Answer, Ask};
    let (found, pending) = check_typed(RULE, source, |_, _| Answer::Yes);
    let (unknown, _) = check_typed(RULE, source, |_, _| Answer::Unknown);
    // Without the type layer: the report and the fragment, as before.
    assert_eq!(unknown.len(), 1, "{source}: {unknown:#?}");
    assert_eq!(unknown[0].suggestions.len(), 1, "{source}");
    assert_eq!(check(RULE, source), unknown, "{source}");
    assert_eq!(found.len(), 1, "{source}: {found:#?}");
    let case = pending.iter().find(|case| !case.fixes.is_empty())?;
    assert_eq!(found[0].suggestions.len(), 2, "{source}");
    assert_eq!(found[0].suggestions[0].message, "Render it with <Show>");
    let questions: Vec<String> = case.fixes[0]
        .questions
        .iter()
        .filter(|question| !matches!(question.ask, Ask::Verify(_)))
        .map(|question| {
            format!(
                "{}@{}",
                question.ask.as_str(),
                &source[question.span.start as usize..question.span.end as usize]
            )
        })
        .collect();
    assert!(
        case.fixes[0]
            .questions
            .iter()
            .any(|question| matches!(question.ask, Ask::Verify(_))),
        "{source}: the fix gate (T7)"
    );
    // Any one answer but yes withholds it.
    for (index, _) in case.fixes[0].questions.iter().enumerate() {
        for refused in [Answer::No, Answer::Unknown] {
            let (found, _) = check_typed(RULE, source, |ask, token| {
                let question = &case.fixes[0].questions[index];
                if ask == question.ask
                    && token == &source[question.span.start as usize..question.span.end as usize]
                {
                    refused
                } else {
                    Answer::Yes
                }
            });
            assert_eq!(
                found[0].suggestions.len(),
                1,
                "{source}: {index} {refused:?}"
            );
        }
    }
    Some(questions)
}

#[test]
fn a_type_grant_offers_show_for_a_prop() {
    let source = "export function A(props: { open: boolean }) { return props.open && <dialog>{props.children}</dialog>; }";
    assert_eq!(
        grant_questions(source).unwrap(),
        [
            "checked@",
            "declared@open",
            // The property as declared: from the props' binding to the property's name.
            "never-blank-member@props: { open: boolean }) { return props.open",
            // No error over the exporting statement (an overload, an annotation).
            "unreported@export function A(props: { open: boolean }) { return props.open && <dialog>{props.children}</dialog>; }",
            "unreported@props.open"
        ]
    );
    let (found, _) = check_typed(RULE, source, |_, _| solid_check::types::Answer::Yes);
    assert_eq!(
        fixed_by(RULE, source, &found[0], 0),
        "import { Show } from \"solid-js\";\nexport function A(props: { open: boolean }) { return <Show when={props.open}><dialog>{props.children}</dialog></Show>; }"
    );
    // A canonical `// @ts-check` decides T1 without asking.
    let source = "// @ts-check\nexport function A(props) { return props.open && <dialog />; }";
    assert_eq!(
        grant_questions(source).unwrap(),
        [
            "declared@open",
            "never-blank-member@props) { return props.open",
            "unreported@export function A(props) { return props.open && <dialog />; }",
            "unreported@props.open"
        ]
    );
    // Exported as itself, every form.
    for source in [
        "export default function A(props: { open: boolean }) { return props.open && <dialog />; }",
        "export default function (props: { open: boolean }) { return props.open && <dialog />; }",
        "export default (props: { open: boolean }) => { return props.open && <dialog />; };",
        "export const A = (props: { open: boolean }) => { return props.open && <dialog />; };",
        "export const A = function (props: { open: boolean }) { return props.open && <dialog />; };",
    ] {
        let questions = grant_questions(source).unwrap();
        assert!(
            questions
                .iter()
                .any(|question| question.starts_with("never-blank-member@")),
            "{source}: {questions:?}"
        );
    }
    // An arrow component, its props typed by the context.
    let source = "import type { Component } from \"solid-js\";\nexport const A: Component<{ open: boolean }> = (props) => { return props.open && <dialog />; };";
    assert_eq!(
        grant_questions(source).unwrap(),
        [
            "checked@",
            "declared@open",
            "never-blank-member@props) => { return props.open",
            "unreported@export const A: Component<{ open: boolean }> = (props) => { return props.open && <dialog />; };",
            "unreported@props.open"
        ]
    );
}

#[test]
fn a_type_grant_offers_show_for_a_signal() {
    let source = "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <dialog onDblClick={() => setOpen(false)} onKeyUp={(e) => setOpen(e.currentTarget.checked)} onClick={() => setOpen((v) => !v)} />;\n}";
    assert_eq!(
        grant_questions(source).unwrap(),
        [
            "checked@",
            "declared@checked",
            "never-blank@checked",
            "never-blank-called@open",
            "unreported@open()",
            "unreported@e.currentTarget.checked"
        ]
    );
    // Through a `const` of a `const` of a handler's value.
    let source = "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal<boolean>(false);\n  return open() && <input onKeyUp={(e) => { const initial = e.currentTarget.checked; const on = initial; setOpen(on); }} />;\n}";
    assert_eq!(
        grant_questions(source).unwrap(),
        [
            "checked@",
            "declared@checked",
            "declared@initial",
            "declared@on",
            "never-blank@checked",
            "never-blank@initial",
            "never-blank@on",
            "never-blank-called@open",
            "unreported@open()",
            "unreported@e.currentTarget.checked",
            "unreported@initial",
            "unreported@on"
        ]
    );
    // A module's signal, not exported; one in an exported arrow; a handler's first parameter
    // beside a later one (no default); an updater's first parameter beside a later one.
    for source in [
        "import { createSignal } from \"solid-js\";\nconst [open, setOpen] = createSignal<boolean>(false);\nexport function A() { return open() && <input onKeyUp={(e) => setOpen(e.currentTarget.checked)} />; }",
        "import { createSignal } from \"solid-js\";\nexport const A = () => { const [open, setOpen] = createSignal<boolean>(false); return open() && <input onKeyUp={(e) => setOpen(e.currentTarget.checked)} />; };",
        "import { createSignal } from \"solid-js\";\nexport function A() { const [open, setOpen] = createSignal<boolean>(false); return open() && <input onKeyUp={(e, _x) => setOpen(e.currentTarget.checked)} onClick={() => setOpen((v, _w) => !v)} />; }",
    ] {
        let questions = grant_questions(source).unwrap();
        assert!(
            questions.contains(&"never-blank-called@open".to_owned()),
            "{source}: {questions:?}"
        );
    }
    // Written only literals: the facts prove it (`Range::blank`), no grant asked.
    let source = "import { createSignal } from \"solid-js\";\nexport function A() {\n  const [open, setOpen] = createSignal(false);\n  return open() && <dialog onDblClick={() => setOpen(true)} />;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics[0].suggestions.len(), 2, "{source}");
}

/// The twins: nothing grants, whatever the type layer says.
#[test]
fn no_type_grant_where_a_gate_fails() {
    const SIGNAL: &str = "import { createSignal } from \"solid-js\";\n";
    for source in [
        // T4: a cast, a non-null assertion, a user-defined guard over the value or a producer. A
    // write is in a handler: one as the component renders withholds every fix (#343).
        "export function A(props: { open: boolean }) { return (props.open as boolean) && <dialog />; }".to_owned(),
        "export function A(props: { open?: boolean }) { return props.open! && <dialog />; }".to_owned(),
        "function assertOn(v: unknown): asserts v is boolean {}\nexport function A(props: { open: unknown }) { assertOn(props.open); return props.open && <dialog />; }".to_owned(),
        "export function A(props: { open: unknown }) { props.isOn(); return props.open && <dialog />; }".to_owned(),
        format!("{SIGNAL}export function A(props: {{ v: any }}) {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ setOpen(props.v as boolean); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}export function A(props: {{ v: any }}) {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ setOpen(props.v!); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}function isOn(v: unknown): v is boolean {{ return true; }}\nexport function A(props: {{ v: unknown }}) {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ if (isOn(props.v)) setOpen(props.v); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        // T2: a suppression over a producer, or over the value.
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ const v: boolean = true;\n  // @ts-ignore\n  setOpen(v);\n }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{\n  // @ts-ignore\n  const v: boolean = 0;\n  setOpen(v);\n }}; return open() && <dialog onDblClick={{go}} />; }}"),
        // T4 through a `const`: the cast is in its initializer; a `let`, a plain parameter, a
        // local function's return; a handler parameter written over.
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ const v = JSON.parse(\"0\") as boolean; setOpen(v); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ let v = true; setOpen(v); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}export function A(props: {{ v: boolean }}) {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ setOpen(props.v); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}function on(): boolean {{ return true; }}\nexport function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ setOpen(on()); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <input onKeyUp={{(e) => {{ e = 0 as any; setOpen(e.currentTarget.checked); }}}} />; }}"),
        "export function A(props: { open: boolean }) {\n  // @ts-expect-error\n  return props.open && <dialog />; }".to_owned(),
        // T1: `@ts-nocheck`.
        "// @ts-nocheck\nexport function A(props: { open: boolean }) { return props.open && <dialog />; }".to_owned(),
        // T6: a caller the module shows, a hand-off of the props, a write to them.
        "export function A(props: { open: boolean }) { return props.open && <dialog />; }\nexport const B = () => <A open={false} />;".to_owned(),
        "declare function keep(p: object): void;\nexport function A(props: { open: boolean }) { keep(props); return props.open && <dialog />; }".to_owned(),
        "export function A(props: { open: boolean }) { props.open = true; return props.open && <dialog />; }".to_owned(),
        // A setter handed off, exported, or given a function; a computed initial value.
        format!("{SIGNAL}export function A(props: {{ v: boolean }}) {{ const [open, setOpen] = createSignal<boolean>(props.v); return open() && <dialog onDblClick={{() => setOpen(false)}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <dialog onDblClick={{() => setOpen(function () {{ return false; }})}} />; }}"),
        // Checklist L's probes. Assertion functions: `asserts x`, an optional call.
        "function check(v: unknown): asserts v {}\nexport function A(props: { open: boolean | number }) { check(props.open); return props.open && <dialog />; }".to_owned(),
        "declare const assertOn: ((v: unknown) => asserts v is boolean) | undefined;\nexport function A(props: { open: unknown }) { assertOn?.(props.open); return props.open && <dialog />; }".to_owned(),
        // Narrowing in `do…while`, a `for` initializer, `for…of` and `for…in` heads.
        format!("{SIGNAL}declare function isOn(v: unknown): v is boolean;\nexport function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ const v: unknown = 1; do {{ setOpen(v as boolean); }} while (!isOn(v)); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}declare function isOn(v: unknown): v is boolean;\nexport function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ for (const v: unknown = 1; isOn(v); ) {{ setOpen(v); break; }} }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}export function A(props: {{ list: boolean[] }}) {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ for (const v of props.list) setOpen(v); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}export function A(props: {{ o: {{ [k: string]: 1 }} }}) {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ for (const k in props.o) setOpen(k === \"a\" ? true : k as any); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        // Assignment narrowing, a destructured discriminant, an aliased condition, `typeof` in
        // a type position.
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ let v: boolean | number = 0; v = true; setOpen(v); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        "export function A(props: { kind: \"a\"; open: boolean } | { kind: \"b\"; open: number }) { const { kind } = props; return props.open && <dialog>{kind === \"a\" && props.open}</dialog>; }".to_owned(),
        "declare function isOn(v: unknown): v is boolean;\nexport function A(props: { open: unknown }) { const ok = isOn(props.open); return props.open && <dialog>{String(ok)}</dialog>; }".to_owned(),
        "export function A(props: { open: boolean }) { type T = typeof props.open; const t: T = true; return props.open && <dialog>{String(t)}</dialog>; }".to_owned(),
        // A producer in unchecked JavaScript or an ambient `declare`, a cast to `any`,
        // `JSON.parse`, a sparse array's element.
        format!("{SIGNAL}declare const flag: boolean;\nexport function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ setOpen(flag); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ const v = true; setOpen(v as any); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ setOpen(JSON.parse(\"0\")); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ const list: boolean[] = [, true]; setOpen(list[0]); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); const go = () => {{ const list: boolean[] = [, true]; setOpen(list.at(0)!); }}; return open() && <dialog onDblClick={{go}} />; }}"),
        // A props-rooted reference passed to any call in the component's own code: it may be a
        // user-defined guard narrowing the props object (a recall cost, conservative).
        "export function A(props: { open: boolean; n: number }) { return props.open && <b>{String(props.n)}</b>; }".to_owned(),
        // Review round 2, B5 and B6: what importers see is not the parameter's own type (a
        // cast, an alias, an annotation, a wrapper, an overload), or not exported as itself.
        "function A(props: { open: true }) { return props.open && <dialog />; }\nexport const B = A as (props: { open: number }) => any;".to_owned(),
        "function A(props: { open: true }) { return props.open && <dialog />; }\nexport default A as unknown as (props: { open: number }) => any;".to_owned(),
        "function A(props: { open: true }) { return props.open && <dialog />; }\nexport default A;".to_owned(),
        "function A(props: { open: true }) { return props.open && <dialog />; }\nexport { A };".to_owned(),
        "function A(props: { open: true }) { return props.open && <dialog />; }\nconst B: (props: { open: boolean }) => any = A;\nexport { B };".to_owned(),
        "function A(props: { open: true }) { return props.open && <dialog />; }\nconst wrap = <T,>(f: T): any => f;\nexport const B = wrap(A);".to_owned(),
        "export function A(props: { open: true }) { return props.open && <dialog />; }\nexport const B = A;".to_owned(),
        "export const A: (props: { open: number }) => any = (props: { open: 1 }) => { return props.open && <dialog />; };".to_owned(),
        "export const A = ((props: { open: true }) => { return props.open && <dialog />; }) as (props: { open: number }) => any;".to_owned(),
        "export const A = ((props: { open: true }) => { return props.open && <dialog />; }) satisfies (props: { open: true }) => any;".to_owned(),
        "export const A = function B(props: { open: true }) { B; return props.open && <dialog />; };".to_owned(),
        "export function A(props: { open: number }): any;\nexport function A(props: { open: 1 }) { return props.open && <dialog />; }".to_owned(),
        "export let A = (props: { open: true }) => { return props.open && <dialog />; };".to_owned(),
        // Review round 2, B7: an annotated first parameter of a handler, a `ref`, an updater.
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean | 1>(true); return open() && <button onClick={{(e: MouseEvent & {{ detail: 1 }}) => setOpen(e.detail)}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <dialog onDblClick={{() => setOpen((v: true) => v)}} />; }}"),
        // Review B1: a parameter with a default, or not the first: the function produces it.
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(); return open() && <dialog onDblClick={{() => setOpen((v = JSON.parse(\"0\")) => v)}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <dialog onDblClick={{() => setOpen((v, x: boolean = JSON.parse(\"0\")) => x)}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <dialog onDblClick={{(e, extra: boolean = JSON.parse(\"0\")) => setOpen(extra)}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <dialog onDblClick={{(e: any = 0) => setOpen(e)}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <input onKeyUp={{function (e, extra: boolean = JSON.parse(\"0\")) {{ setOpen(extra); }}}} />; }}"),
        format!("{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <input onKeyUp={{({{ currentTarget }}) => setOpen(currentTarget.checked)}} />; }}"),
        // Review B2: an import, read bare or called (what produces it is another module's).
        format!("{SIGNAL}import {{ flag }} from \"./lib\";\nexport function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <dialog onDblClick={{() => setOpen(flag)}} />; }}"),
        format!("{SIGNAL}import {{ get }} from \"./lib\";\nexport function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <dialog onDblClick={{() => setOpen(get())}} />; }}"),
        format!("{SIGNAL}import * as lib from \"./lib\";\nexport function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <dialog onDblClick={{() => setOpen(lib.flag)}} />; }}"),
        format!("{SIGNAL}import {{ initial }} from \"./config\";\nexport function A() {{ const [open, setOpen] = createSignal<boolean>(false); const on = initial; return open() && <dialog onDblClick={{() => setOpen(on)}} />; }}"),
        // Review B3: the signal's getter exported (its setter is withheld below, #345).
        format!(
            "{SIGNAL}const [open, setOpen] = createSignal<boolean>(true);\nexport {{ open }};\nexport function A() {{ return open() && <input onKeyUp={{(e) => setOpen(e.currentTarget.checked)}} />; }}"
        ),
        format!(
            "{SIGNAL}const [open, setOpen] = createSignal<boolean>(true);\nexport default open;\nexport function A() {{ return open() && <input onKeyUp={{(e) => setOpen(e.currentTarget.checked)}} />; }}"
        ),
        // An optional chain, a computed member, a derived value: not read.
        "export function A(props: { o?: { open: boolean } }) { return props.o?.open && <dialog />; }".to_owned(),
        "export function A(props: { open: boolean }) { return props[\"open\"] && <dialog />; }".to_owned(),
    ] {
        assert_eq!(grant_questions(&source), None, "{source}");
    }
    // No fix at all, whatever the type layer says (#343, #345): a component's handler (the component
    // calls it with what it likes, and may call it as it renders); the setter handed off as a
    // value; a `ref` callback (it runs as the component renders).
    for source in [
        // Review B3: the signal's bindings exported, in any form: an importer may write it before the first render settles (#345).
        format!(
            "{SIGNAL}export const [open, setOpen] = createSignal(true);\nexport function A() {{ return open() && <dialog />; }}"
        ),
        format!(
            "{SIGNAL}export const [open, setOpen] = createSignal<boolean>(true);\nexport function A() {{ return open() && <input onKeyUp={{(e) => setOpen(e.currentTarget.checked)}} />; }}"
        ),
        format!(
            "{SIGNAL}const [open, setOpen] = createSignal<boolean>(true);\nexport {{ setOpen as set }};\nexport function A() {{ return open() && <input onKeyUp={{(e) => setOpen(e.currentTarget.checked)}} />; }}"
        ),
        format!(
            "{SIGNAL}import {{ Box }} from \"./box\";\nexport function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <Box onInput={{(e: {{ on: boolean }}) => setOpen(e.on)}} />; }}"
        ),
        format!(
            "{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean>(false); return open() && <dialog onClose={{setOpen}} />; }}"
        ),
        format!(
            "{SIGNAL}export function A() {{ const [open, setOpen] = createSignal<boolean | \"x\">(true); return open() && <input ref={{(el: HTMLInputElement & {{ value: \"x\" }}) => setOpen(el.value)}} />; }}"
        ),
    ] {
        let (found, _) = check_typed(RULE, &source, |_, _| solid_check::types::Answer::Yes);
        assert_eq!(found.len(), 1, "{source}");
        assert!(found[0].suggestions.is_empty(), "{source}: {found:#?}");
    }
}

#[path = "support/cro_dead_forms.rs"]
mod cro_dead_forms;
use cro_dead_forms::{DEAD_FORMS, STILL_REPORTED, dead_form_probe};

/// The probe without its reach markers.
fn plain_probe(fields: [&str; 5]) -> String {
    dead_form_probe(fields)
        .replace("    SITE\n", "")
        .replace("HOST\n", "")
}

#[test]
fn code_that_never_runs_is_not_reported() {
    let mut failures = Vec::new();
    for (dead, twin) in DEAD_FORMS {
        let source = plain_probe(*dead);
        if !check(RULE, &source).is_empty() {
            failures.push(format!("dead form reported:\n{source}"));
        }
        // The twin reports the early return (#237's choice form, the choice after it too).
        let source = plain_probe(*twin);
        if spans(&source, &check(RULE, &source)).first() != Some(&"return <b>early</b>;") {
            failures.push(format!("twin not reported:\n{source}"));
        }
    }
    for (form, _) in STILL_REPORTED {
        let source = plain_probe(*form);
        if spans(&source, &check(RULE, &source)) != ["return <b>early</b>;"] {
            failures.push(format!("not reported:\n{source}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #260, D2: a module whose body throws at load never runs the components it only renders or
/// exports, where Vite is attested and no import cycle may read them first; reported where the
/// module loads, may be in a cycle, or no bundler is attested.
#[test]
fn a_module_that_throws_at_load() {
    let vite = vite_render();
    let under = |render: &RenderConfig, source: &str| -> Vec<String> {
        let found = check_under(RULE, source, false, SourceType::tsx(), render);
        spans(source, &found)
            .into_iter()
            .map(str::to_owned)
            .collect()
    };
    let local = plain_probe(["", "", "", "TAG", "null.x;"]);
    let twin = plain_probe(["", "", "", "TAG", "void null;"]);
    let hoisted = "// @ts-nocheck\nimport { createSignal } from \"solid-js\";\nconst [on, setOn] = createSignal(true);\nexport function C() {\n  if (on()) return <b>early</b>;\n  return <i>late</i>;\n}\nexport function App() {\n  return <main><C /><button onClick={() => setOn(!on())}>t</button></main>;\n}\nnull.x;\n";
    let cycle = |source: &str| source.replacen("const [on", "import \"./b\";\nconst [on", 1);
    // Vite attested, no cycle: dead.
    assert!(under(&vite, &local).is_empty(), "{local}");
    assert!(under(&vite, hoisted).is_empty(), "{hoisted}");
    for (render, source) in [
        (&vite, twin.clone()),
        (&vite, cycle(&local)),
        (&vite, cycle(hoisted)),
        (&dom_render(), local.clone()),
        (&dom_render(), hoisted.to_owned()),
    ] {
        assert_eq!(under(render, &source), ["return <b>early</b>;"], "{source}");
    }
}

/// `import D = C` compiles to `var D = C`, and the scoping leaves `C` unresolved: `C` is used
/// (rendered or exported through `D`), never proven dead.
#[test]
fn an_import_equals_alias_runs_the_component() {
    let declared = "// @ts-nocheck\nimport { createSignal } from \"solid-js\";\nconst [on, setOn] = createSignal(true);\nexport const toggle = () => setOn(!on());\nfunction C() {\n  if (on()) return <b>early</b>;\n  return <i>late</i>;\n}\n";
    for source in [
        plain_probe(["", "", "", "<D />", "import D = C;"]),
        plain_probe(["", "", "", "", "export import D = C;"]),
        format!("{declared}import D = C;\nexport const App = () => <D />;\n"),
        format!("{declared}export import D = C;\n"),
    ] {
        assert_eq!(
            spans(&source, &check(RULE, &source)),
            ["return <b>early</b>;"],
            "{source}"
        );
    }
}

/// #345: a listener counts as running only after the first render settles where only a user's
/// input fires its event and no code of the module may dispatch one (`CheckCx::listener_settles`).
/// The module's own dispatch (a ref's or a microtask's `click()`, `dispatchEvent`, a synthetic
/// event, `requestSubmit`, `execCommand`, a computed call) and an event the browser fires on its
/// own (`load`, `error`, `focus` with `autofocus`, `toggle`, `input`/`change` from autofill,
/// scroll, animation, transition, pointer boundary events) may run it as the render settles:
/// reported, with no fix (the fix check: `solid_fuzz/fixes/components-return-once-{dispatch,
/// browser-event}.tsx`). Twins a token apart keep both fixes: a user's event, a `focus()` call,
/// a dispatch the constants never run, a TypeScript type named `…Event`, a browser-fired
/// listener that writes nothing.
#[test]
fn a_listener_the_render_may_dispatch_to_withholds_the_fixes() {
    let page = |module: &str, jsx: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';\nconst [s, setS] = createSignal(false);\nconst h = () => setS(true);\nconst g = h;\nfunction write() {{ setS(true); }}\n{module}\nexport function App() {{\n  if (s()) return <i>yes</i>;\n  return {jsx};\n}}"
        )
    };
    let click = "<b onClick={() => setS(true)}>no</b>";
    for (module, jsx, fixes) in [
        // The module dispatches.
        (
            "",
            "<b ref={(el) => el.click()} onClick={() => setS(true)}>no</b>",
            0,
        ),
        (
            "let el!: HTMLElement;\nqueueMicrotask(() => el.click());",
            click,
            0,
        ),
        (
            "let el!: HTMLElement;\nqueueMicrotask(() => el?.click());",
            click,
            0,
        ),
        (
            "let el!: HTMLElement;\nqueueMicrotask(() => el['click']());",
            click,
            0,
        ),
        (
            "let el!: HTMLElement;\nconst k = 'click' as const;\nqueueMicrotask(() => el[k]());",
            click,
            0,
        ),
        (
            "let el!: HTMLElement;\nqueueMicrotask(() => { const { click } = el; click.call(el); });",
            click,
            0,
        ),
        (
            "let el!: HTMLElement;\nqueueMicrotask(() => HTMLElement.prototype.click.call(el));",
            click,
            0,
        ),
        (
            "let el!: HTMLElement;\nqueueMicrotask(() => el.dispatchEvent(new MouseEvent('click', { bubbles: true })));",
            click,
            0,
        ),
        (
            "declare function fire(el: Element, e: Event): void;\nlet el!: HTMLElement;\nconst E = MouseEvent;\nqueueMicrotask(() => fire(el, new E('click')));",
            click,
            0,
        ),
        (
            "let form!: HTMLFormElement;\nqueueMicrotask(() => form.requestSubmit());",
            "<form onSubmit={() => setS(true)}>no</form>",
            0,
        ),
        (
            "queueMicrotask(() => document.execCommand('paste'));",
            "<b onPaste={() => setS(true)}>no</b>",
            0,
        ),
        // Twins: no dispatch the module may run.
        ("", click, 2),
        (
            "",
            "<input ref={(el) => el.focus()} onClick={() => setS(true)} />",
            2,
        ),
        ("let el!: HTMLElement;\nif (false) el.click();", click, 2),
        (
            "",
            "<b onClick={(e: MouseEvent) => e.button === 0 && setS(true)}>no</b>",
            2,
        ),
        (
            "let el!: { clicked: boolean };\nel.clicked = true;",
            click,
            2,
        ),
        // Events the browser fires on its own, by any name or alias.
        ("", "<iframe onLoad={() => setS(true)} />", 0),
        ("", "<img src='data:,' onError={() => setS(true)} />", 0),
        ("", "<input autofocus onFocus={() => setS(true)} />", 0),
        ("", "<input onFocusIn={() => setS(true)} />", 0),
        (
            "",
            "<details open onToggle={() => setS(true)}>no</details>",
            0,
        ),
        ("", "<input onInput={() => setS(true)} />", 0),
        ("", "<input onChange={() => setS(true)} />", 0),
        ("", "<div onScroll={() => setS(true)}>no</div>", 0),
        ("", "<div onTransitionEnd={() => setS(true)}>no</div>", 0),
        ("", "<div onAnimationStart={() => setS(true)}>no</div>", 0),
        ("", "<div onMouseOver={() => setS(true)}>no</div>", 0),
        ("", "<div onPointerMove={() => setS(true)}>no</div>", 0),
        ("", "<video onLoadedData={() => setS(true)} />", 0),
        ("", "<img on:load={() => setS(true)} />", 0),
        ("", "<input oncapture:focus={() => setS(true)} />", 0),
        ("", "<img onLoad={h} />", 0),
        ("", "<img onLoad={g} />", 0),
        ("", "<img onLoad={() => write()} />", 0),
        ("", "<img onLoad={[h, 1]} />", 0),
        // Twins: a user's event.
        ("", "<b onKeyDown={() => setS(true)}>no</b>", 2),
        ("", "<form onSubmit={() => setS(true)}>no</form>", 2),
        ("", "<b on:click={() => setS(true)}>no</b>", 2),
        ("", "<b onClick={h}>no</b>", 2),
        ("", "<b onClick={g}>no</b>", 2),
        ("", "<b onClick={() => write()}>no</b>", 2),
        (
            "",
            "<b onClick={() => setS(true)}><img onLoad={() => console.log(1)} />no</b>",
            2,
        ),
    ] {
        let source = page(module, jsx);
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert_eq!(diagnostics[0].suggestions.len(), fixes, "{source}");
    }
}

/// #346: a listener counts as running only after the first render settles where no code the
/// module does not see may dispatch to it either (`CheckCx::exposure`): an imported child (any
/// component's tag) in its element's subtree, whose click on its own element bubbles; a child
/// that may be an element made elsewhere (`{props.children}`, a binding, a call); its element
/// held by a component (children, a prop, a render function); and anywhere, an element the
/// module hands on (a `ref` given to a helper, a prop's `ref`, a spread, an element-valued
/// binding passed or stored, a JSX value passed to a call, a local component inside an
/// imported one). Reported, with no fix (the fix check:
/// `solid_fuzz/fixes/components-return-once-foreign-{bubble,handed,children,holder}.tsx`).
/// Twins keep both fixes: the clicking child beside the element (`-sibling`), Solid's own
/// `<Show>`/`<For>` with primitive children, a ref the module only reads or calls methods of,
/// a JSX value bound and inserted, a primitive signal's read, `render`'s callback.
#[test]
fn a_listener_foreign_code_may_dispatch_to_withholds_the_fixes() {
    let page = |module: &str, jsx: &str| {
        format!(
            "import {{ createSignal, Show, For }} from 'solid-js';\nimport {{ Clicker, Presser, clickLater }} from './clicker';\nconst [s, setS] = createSignal(false);\nconst [n, setN] = createSignal(0);\nconst bump = <b onClick={{() => setN(1)}}>{{n()}}</b>;\nexport const shown = () => <p>{{bump}}</p>;\n{module}\nexport function App(props: any) {{\n  if (s()) return <i>yes</i>;\n  return {jsx};\n}}"
        )
    };
    for (module, jsx, fixes) in [
        // Something foreign inside the listener's element.
        ("", "<b onClick={() => setS(true)}>no<Clicker /></b>", 0),
        (
            "",
            "<b onClick={() => setS(true)}><span><Clicker /></span></b>",
            0,
        ),
        (
            "function Local() { return <Clicker />; }",
            "<b onClick={() => setS(true)}><Local /></b>",
            0,
        ),
        ("", "<b onClick={() => setS(true)}>{props.children}</b>", 0),
        ("", "<b onClick={() => setS(true)}>{props.icon}</b>", 0),
        (
            "declare const node: Element;",
            "<b onClick={() => setS(true)}>{node}</b>",
            0,
        ),
        (
            "declare function make(): Element;",
            "<b onClick={() => setS(true)}>{make()}</b>",
            0,
        ),
        (
            "",
            "<b onClick={() => setS(true)}><Show when={n()} fallback={props.f}>x</Show></b>",
            0,
        ),
        (
            "",
            "<b onClick={() => setS(true)}><For each={props.items}>{(item: any) => item}</For></b>",
            0,
        ),
        (
            "",
            "<b onClick={() => setS(true)}><i innerHTML={props.html} /></b>",
            0,
        ),
        // The listener's element held by a component.
        (
            "",
            "<Presser><b onClick={() => setS(true)}>no</b></Presser>",
            0,
        ),
        (
            "",
            "<Presser icon={<b onClick={() => setS(true)}>no</b>} />",
            0,
        ),
        (
            "",
            "<Presser>{() => <b onClick={() => setS(true)}>no</b>}</Presser>",
            0,
        ),
        // An element handed on, anywhere in the module.
        (
            "",
            "<b ref={(el) => clickLater(el)} onClick={() => setS(true)}>no</b>",
            0,
        ),
        (
            "",
            "<b ref={clickLater} onClick={() => setS(true)}>no</b>",
            0,
        ),
        (
            "",
            "<b ref={props.ref} onClick={() => setS(true)}>no</b>",
            0,
        ),
        ("", "<b {...props} onClick={() => setS(true)}>no</b>", 0),
        (
            "let el!: HTMLElement;\nqueueMicrotask(() => clickLater(el));",
            "<b ref={el} onClick={() => setS(true)}>no</b>",
            0,
        ),
        (
            "let el!: HTMLElement;\nlet kept: any;\nconst keep = () => { kept = el.parentElement; };\nexport const all = [keep, () => kept];",
            "<b ref={el} onClick={() => setS(true)}>no</b>",
            0,
        ),
        (
            "let el!: HTMLElement;\nconst box = { el: null as any };\nqueueMicrotask(() => { box.el = el; });\nexport { box };",
            "<b ref={el} onClick={() => setS(true)}>no</b>",
            0,
        ),
        (
            "const node = <b onClick={() => setS(true)}>no</b>;\nclickLater(node as HTMLElement);",
            "<p>p</p>",
            0,
        ),
        (
            "clickLater(<b onClick={() => setS(true)}>no</b> as HTMLElement);",
            "<p>p</p>",
            0,
        ),
        (
            "function Row() { return <b onClick={() => setS(true)}>no</b>; }",
            "<Presser><Row /></Presser>",
            0,
        ),
        (
            "function row() { return <b onClick={() => setS(true)}>no</b>; }",
            "<Presser>{row()}</Presser>",
            0,
        ),
        (
            "function row() { return <b onClick={() => setS(true)}>no</b>; }\nclickLater(row() as HTMLElement);",
            "<p>p</p>",
            0,
        ),
        // Review of #346: a `<label>` whose subtree foreign code may click clicks its control
        // (a descendant, or the element `for` names; a button's `form` submits the form it
        // names); a custom element's class is code the module does not see; a component holds
        // what an element it holds holds; a tagged template hands its substitutions to the tag;
        // an `export` declaration hands its binding out as `export { … }` does.
        (
            "",
            "<label><input type=\"checkbox\" onClick={() => setS(true)} /><Clicker /></label>",
            0,
        ),
        (
            "",
            "<div><input id=\"x\" onClick={() => setS(true)} /><label for=\"x\"><Clicker /></label></div>",
            0,
        ),
        (
            "",
            "<div><input id=\"x\" onClick={() => setS(true)} /><Presser><label for=\"x\">x</label></Presser></div>",
            0,
        ),
        (
            "",
            "<div><form id=\"f\" onSubmit={() => setS(true)} /><button form=\"f\"><Clicker /></button></div>",
            0,
        ),
        ("", "<b onClick={() => setS(true)}><x-clicker /></b>", 0),
        (
            "",
            "<b onClick={() => setS(true)}><span is=\"x-clicker\" /></b>",
            0,
        ),
        ("", "<x-clicker onClick={() => setS(true)} />", 0),
        (
            "",
            "<x-holder><b onClick={() => setS(true)}>no</b></x-holder>",
            0,
        ),
        (
            "const node = <b onClick={() => setS(true)}>no</b>;",
            "<Presser><div>{node}</div></Presser>",
            0,
        ),
        (
            "const node = <b onClick={() => setS(true)}>no</b>;",
            "<Presser><Show when={n()}>{node}</Show></Presser>",
            0,
        ),
        (
            "let el!: HTMLElement;\nfunction tag(_: unknown, e: unknown) { clickLater(e as HTMLElement); }\nqueueMicrotask(() => { tag`${el}`; });",
            "<b ref={el} onClick={() => setS(true)}>no</b>",
            0,
        ),
        (
            "export let el!: HTMLElement;",
            "<b ref={el} onClick={() => setS(true)}>no</b>",
            0,
        ),
        (
            "let el!: HTMLElement;\nexport const get = () => el;",
            "<b ref={el} onClick={() => setS(true)}>no</b>",
            0,
        ),
        (
            "let el!: HTMLElement;\nexport function get() { return el; }",
            "<b ref={el} onClick={() => setS(true)}>no</b>",
            0,
        ),
        (
            "let el!: HTMLElement;\nexport default () => el;",
            "<b ref={el} onClick={() => setS(true)}>no</b>",
            0,
        ),
        (
            "export const node = <b onClick={() => setS(true)}>no</b>;",
            "<p>p</p>",
            0,
        ),
        // Twins: nothing foreign reaches the listener.
        ("", "<b onClick={() => setS(true)}>no</b>", 2),
        // Twins of the review's: a label or custom element beside the listener, a template
        // literal's substitution converted to a string, an exported component (the importer
        // renders it: the premise).
        (
            "",
            "<div><label><input onClick={() => setS(true)} />x</label><Clicker /></div>",
            2,
        ),
        // A custom element beside the listener dispatches nothing to it, but its code runs
        // with the element the fix builds in a computation: F4 counts it against the DOM, and
        // the fixes are withheld for that (#350, `a_built_in_the_module_patches_withholds_the_fixes`).
        (
            "",
            "<div><b onClick={() => setS(true)}>no</b><x-clicker /></div>",
            0,
        ),
        (
            "let el!: HTMLElement;\nqueueMicrotask(() => { console.log(`${el}`); });",
            "<b ref={el} onClick={() => setS(true)}>no</b>",
            2,
        ),
        (
            "export function Row() { return <b onClick={() => setS(true)}>no</b>; }",
            "<p><Row /></p>",
            2,
        ),
        (
            "",
            "<div><b onClick={() => setS(true)}>no</b><Clicker /></div>",
            2,
        ),
        (
            "",
            "<b onClick={() => setS(true)}>{n()}{n() ? 'a' : 'b'}{`${props.x}`}{n() + 1}</b>",
            2,
        ),
        (
            "",
            "<b onClick={() => setS(true)}><Show when={n()} fallback={<i>f</i>}>x</Show></b>",
            2,
        ),
        (
            "",
            "<b onClick={() => setS(true)}><For each={props.items}>{() => <i>x</i>}</For></b>",
            2,
        ),
        (
            "",
            "<b ref={(el) => el.scrollIntoView()} onClick={() => setS(true)}>no</b>",
            2,
        ),
        // Dispatches nothing, but a content sink written on an element the module cannot
        // tell (`textContent`): F4 vouches for no built-in, and the fixes are withheld for
        // that (#350, `a_built_in_the_module_patches_withholds_the_fixes`).
        (
            "let el!: HTMLElement;\nqueueMicrotask(() => { if (el.isConnected) el.textContent = 'x'; });",
            "<b ref={el} onClick={() => setS(true)}>no</b>",
            0,
        ),
        (
            "const node = <b onClick={() => setS(true)}>no</b>;",
            "<div>{node}</div>",
            2,
        ),
        (
            "function Row() { return <b onClick={() => setS(true)}>no</b>; }",
            "<div><Row /></div>",
            2,
        ),
        (
            "function Row() { return <b onClick={() => setS(true)}>no</b>; }",
            "<Show when={n()}><Row /></Show>",
            2,
        ),
    ] {
        let source = page(module, jsx);
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert_eq!(diagnostics[0].suggestions.len(), fixes, "{source}");
    }
    // `render`'s callback inserts what it returns.
    let source = page(
        "import { render } from '@solidjs/web';\nrender(() => <App />, document.body);",
        "<b onClick={() => setS(true)}>no</b>",
    );
    assert_eq!(check(RULE, &source)[0].suggestions.len(), 2, "{source}");
}

/// #350: the fixes build the branch the component returned in a computation (`<Show>`, a
/// fragment's conditional), so the first render runs more of the runtime with no prop
/// changing: a patched `Array.prototype.push` counts other calls (`solid_fuzz/tests/fixes.rs`,
/// `a_patched_built_in_withholds_the_fixes_that_move_creation`). Any F4 group the module
/// touches withholds them; the report stays.
#[test]
fn a_built_in_the_module_patches_withholds_the_fixes() {
    let component =
        "export function C(props) {\n  if (props.x) return <i>a</i>;\n  return <b>b</b>;\n}\n";
    let fixes = |patch: &str| -> Vec<usize> {
        check(RULE, &format!("{patch}{component}"))
            .iter()
            .map(|diagnostic| diagnostic.suggestions.len())
            .collect()
    };
    assert_eq!(fixes(""), [2]);
    for patch in [
        "const push = Array.prototype.push;\nArray.prototype.push = function (...a) { return push.apply(this, a); };\n",
        "const set = Element.prototype.setAttribute;\nElement.prototype.setAttribute = function (n, v) { return set.call(this, n, v); };\n",
        "new MutationObserver(() => {}).observe(document, { childList: true, subtree: true });\n",
    ] {
        assert_eq!(fixes(patch), [0], "{patch}");
    }
}

/// #384 (audit CRO-F1): the moving fixes (the fragment, `<Show>`, `<Switch>`) build each branch
/// inside a computation; a branch that calls code (a component called directly, a render
/// function) would re-run on a signal that code reads, though the condition never changed
/// (`crates/solid_equiv/pairs/audit-cro-call-branch`). The report stays, with no fix; a branch
/// whose parts are values' reads (a prop, a signal's accessor, JSX the renderer builds on its
/// own) keeps its fixes.
#[test]
fn a_called_branch_gets_no_moving_fix() {
    // The pair's own source (Hydrate's shape: `props.when._h(props)`).
    let source = include_str!("../../solid_equiv/pairs/audit-cro-call-branch/a.tsx");
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1, "{source}");
    assert!(
        diagnostics[0].suggestions.is_empty(),
        "{:?}",
        diagnostics[0]
    );
    let declarations = "import { createSignal, createMemo } from 'solid-js';\nimport { render, Comp, ns, o } from './x';\nconst [s] = createSignal(0);\nconst m = createMemo(() => s() + 1);\nlet el;";
    for (body, fixes) in [
        // A call in a branch: no fix, in every shape.
        ("return props.on ? render() : <b />;", 0),
        ("return props.on ? <b /> : props.when._h(props);", 0),
        ("return props.on ? <b /> : Comp(props);", 0),
        ("return props.on && <b onClick={render()} />;", 0),
        ("return props.on || <b onClick={render()} />;", 0),
        ("return props.on ?? <b onClick={render()} />;", 0),
        ("if (props.on) return render();\nreturn <b />;", 0),
        ("if (props.on) return <b />;\nreturn render();", 0),
        ("return props.a ? <b /> : props.b ? render() : <i />;", 0),
        ("return props.a ? <b /> : props.b ? <i /> : render();", 0),
        // Inside the branch's JSX, where the element is made.
        ("return props.on ? <b onClick={render()} /> : <i />;", 0),
        ("return props.on ? <b ref={render()} /> : <i />;", 0),
        (
            "return props.on ? <b onInput={[render(), 1]} /> : <i />;",
            0,
        ),
        ("return props.on ? <Comp {...o} a={1} /> : <i />;", 0),
        ("return props.on ? <b {...o} /> : <i />;", 0),
        ("return props.on ? <ns.div {...o}>x</ns.div> : <i />;", 0),
        ("return props.on ? <b use:tip={1} /> : <i />;", 0),
        (
            "return props.on ? <Comp a={/*@static*/ render()} /> : <i />;",
            0,
        ),
        (
            "return props.on ? <b>{/*@static*/ render()}</b> : <i />;",
            0,
        ),
        ("return props.on ? new Date() : <i />;", 0),
        ("return props.on ? ((o.x = 2), <b />) : <i />;", 0),
        // A nested test that calls code is built with its branch.
        ("return props.a ? (render() ? <b /> : <i />) : <u />;", 0),
        // Values' reads and JSX the renderer builds on its own: the fixes stay.
        ("return props.on ? <b>{render()}</b> : <i />;", 2),
        ("return props.on ? <b title={render()} /> : <i />;", 2),
        (
            "return props.on ? <Comp a={render()}>{render()}</Comp> : <i />;",
            2,
        ),
        // A prop that may be a function: the fragment alone.
        ("return props.on ? props.label : <i />;", 1),
        ("return props.on ? <b title={`${render()}`} /> : <i />;", 2),
        ("return props.on ? <b /> : s() + m();", 2),
        ("return props.on ? <props.icon /> : <i />;", 2),
        (
            "return props.on ? <b ref={el} onClick={() => render()} /> : <i />;",
            2,
        ),
        // `ns` is an import: its `div` may be a getter of that module (review of #384).
        ("return props.on ? <ns.div {...o} /> : <i />;", 0),
        ("return props.on ? <props.ns.div {...o} /> : <i />;", 2),
        // The spread reads what the condition narrows: the fragment alone.
        ("return props.on ? <Comp {...props} /> : <i />;", 1),
        ("return props.on && <b>{props.label}</b>;", 1),
        ("if (props.on) return <b />;\nreturn <i>{render()}</i>;", 2),
        ("return props.on ? [<p />, () => render(), s()] : <i />;", 2),
        ("return props.on ? [<p />, render()] : <i />;", 0),
        ("return props.on ? [...o] : <i />;", 0),
    ] {
        let source = format!("{declarations}\nexport function App(props) {{ {body} }}");
        let diagnostics = check(RULE, &source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert_eq!(
            diagnostics[0].suggestions.len(),
            fixes,
            "{source}: {:?}",
            diagnostics[0]
                .suggestions
                .iter()
                .map(|s| &s.message)
                .collect::<Vec<_>>()
        );
    }
}

/// Review of #384: a branch whose evaluation runs the module's code through a member read of an
/// object other than the props or a store (a getter), a conversion (`toString`, `valueOf`) or a
/// member tag gets no moving fix (`crates/solid_equiv/pairs/review-cro-getter-branch`).
#[test]
fn review_384_user_code_in_reads() {
    // The pair's own source: a module-local getter that calls a component.
    let source = include_str!("../../solid_equiv/pairs/review-cro-getter-branch/a.tsx");
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1, "{source}");
    assert!(
        diagnostics[0].suggestions.is_empty(),
        "{:?}",
        diagnostics[0]
    );
    let declarations = "import { createSignal, createMemo } from 'solid-js';\nimport { render, Comp, ns, o, imp } from './x';\nconst [s] = createSignal(0);\nconst local = { get x() { return render(); }, toString() { return render(); }, valueOf() { return render(); }, get Tag() { render(); return Comp; } };\nclass K { get x() { return render(); } }\nconst k = new K();";
    let mut wrong = Vec::new();
    for (body, fixes) in [
        ("return props.on ? local.x : <i />;", 0),
        ("return props.on ? `${local}` : <i />;", 0),
        ("return props.on ? local + 1 : <i />;", 0),
        ("return props.on ? k.x : <i />;", 0),
        ("return props.on ? imp.x : <i />;", 0),
        ("return props.on ? <local.Tag /> : <i />;", 0),
        ("return props.on ? <imp.Tag /> : <i />;", 0),
        // A lone spread is the props object as it is: its getters run in `Comp`, untracked.
        ("return props.on ? <Comp {...local} /> : <i />;", 2),
        ("return props.on ? local[render()] : <i />;", 0),
        // A signal's value is an object the module made: its members may be getters.
        ("return props.on ? s()[0] : <i />;", 0),
        ("return props.on ? `${props.a}-${s()}` : <i />;", 2),
        ("return props.on ? props.list[props.i] : <i />;", 0),
        ("return props.on ? (local.x, <b />) : <i />;", 0),
        ("return props.on ? <b>{local.x}</b> : <i />;", 2),
        ("return props.on ? props.a.b : <i />;", 1),
        ("if (props.on) return local.x;\nreturn <b />;", 0),
        ("return props.on ? (local.x ? <b /> : <i />) : <u />;", 0),
        ("return props.on ? [local.x] : <i />;", 0),
        ("return props.on ? <b title={local.x} /> : <i />;", 2),
        ("return props.on ? <b ref={local.x} /> : <i />;", 0),
        ("return props.on ? <b onClick={local.x} /> : <i />;", 0),
        ("return props.on ? <b onClick={imp.handler} /> : <i />;", 0),
        // Set where the element is made: `local.toString` runs (the test host attests
        // `effectWrapper`, so a dynamic value is in its own effect).
        ("return props.on ? <b class={local} /> : <i />;", 0),
        (
            "return props.on ? <b style={{ color: local }} /> : <i />;",
            0,
        ),
        (
            "return props.on ? <b style={{ color: \"red\", width: 1 }} /> : <i />;",
            2,
        ),
        (
            "return props.on ? <b class={[\"a\", props.x ? \"b\" : \"\"]} /> : <i />;",
            2,
        ),
    ] {
        let source = format!("{declarations}\nexport function App(props) {{ {body} }}");
        let diagnostics = check(RULE, &source);
        let got = diagnostics.first().map(|d| d.suggestions.len());
        if diagnostics.len() != 1 || got != Some(fixes) {
            wrong.push(format!(
                "{body} => reports {} fixes {got:?} (want {fixes})",
                diagnostics.len()
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Review of #384: with no `effectWrapper` attested (a default is no attestation), a native
/// element's dynamic attribute is set where the element is made (ATTACKS "Client template
/// order"), so a call there runs in the fix's computation: no moving fix. Children are
/// inserted by the runtime's own effect either way.
#[test]
fn review_384_unattested_effect_wrapper() {
    let declarations = "import { render, Comp } from './x';";
    let render = RenderConfig {
        effect_wrapper: solid_semantic::host::Known::Unknown,
        ..dom_render()
    };
    for (body, fixes) in [
        ("return props.on ? <b title={render()} /> : <i />;", 0),
        ("return props.on ? <b title={`${render()}`} /> : <i />;", 0),
        ("return props.on ? <b>{render()}</b> : <i />;", 2),
        ("return props.on ? <Comp a={render()} /> : <i />;", 2),
        ("return props.on ? <b title={props.t} /> : <i />;", 2),
    ] {
        let source = format!("{declarations}\nexport function App(props) {{ {body} }}");
        let diagnostics = check_under(RULE, &source, false, SourceType::tsx(), &render);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert_eq!(diagnostics[0].suggestions.len(), fixes, "{source}");
    }
}

/// #390: a write before the first render settles, and a dispatch to a listener, withhold the
/// fixes unless they never run in every build (`CheckCx::dead_in_every_build`): a fix must
/// never change behaviour. A certain throw that holds only on a premise about the build does
/// not rule them out: a read of `null` or `undefined` (a build whose optimizer is told property
/// reads have no effect deletes it, Rollup's `smallest` preset, Rolldown's
/// `treeshake.propertyReadSideEffects: false`, terser's `pure_getters`), directly or as the
/// only end of a function called, unless the host attests the build keeps it
/// (`RenderConfig::property_reads_kept` known `true`); a member read in a temporal dead zone
/// (terser and SWC delete some, an ES5 target reads `undefined`), whatever the host. Twins: a
/// `throw` statement, a call of a function that throws, under either host, keep both fixes.
#[test]
fn only_a_certain_throw_every_build_keeps_grants_the_fixes_390() {
    let guard = "  if (s()) return <i>yes</i>;\n  return <b onClick={() => setS(true)}>no</b>;";
    let flip = "export const Flip = () => <button onClick={() => setS(true)} />;";
    let unknown = dom_render();
    let kept = RenderConfig {
        property_reads_kept: solid_semantic::host::Known::Known(true),
        ..dom_render()
    };
    // (module code, fixes where the host does not attest kept reads, fixes where it does)
    let rows: Vec<(String, usize, usize)> = vec![
        // Setter writes (`CheckCx::settle_writes_of`).
        (format!("{flip}\nnull.y;\nsetS(true);"), 0, 2),
        (format!("{flip}\nundefined[0];\nsetS(true);"), 0, 2),
        (
            format!("{flip}\nclass A {{ static x = null.y; }}\nsetS(true);"),
            0,
            2,
        ),
        (
            format!("{flip}\nfunction boom() {{ null.y; }}\nboom();\nsetS(true);"),
            0,
            2,
        ),
        (
            format!("{flip}\nfunction w() {{ u.y; setS(true); let u = {{}}; }}\nw();"),
            0,
            0,
        ),
        (format!("{flip}\nu.y;\nsetS(true);\nconst u = null;"), 0, 0),
        // Twins: a `throw`, a call of a function that throws, in every build.
        (format!("{flip}\nthrow 0;\nsetS(true);"), 2, 2),
        (
            format!("{flip}\nfunction boom() {{ throw 0; }}\nboom();\nsetS(true);"),
            2,
            2,
        ),
        // Dispatch sites (`CheckCx::dispatches`).
        (
            "let el!: HTMLElement;\nqueueMicrotask(() => { null.y; el.click(); });".to_owned(),
            0,
            2,
        ),
        (
            "let el!: HTMLElement;\nconst boom = () => { null.y; };\nqueueMicrotask(() => { boom(); el.click(); });".to_owned(),
            0,
            2,
        ),
        (
            "let el!: HTMLElement;\nqueueMicrotask(() => { u.y; el.click(); let u = {}; });"
                .to_owned(),
            0,
            0,
        ),
        // Twins.
        (
            "let el!: HTMLElement;\nqueueMicrotask(() => { throw 0; el.click(); });".to_owned(),
            2,
            2,
        ),
        (
            "let el!: HTMLElement;\nconst boom = () => { throw 0; };\nqueueMicrotask(() => { boom(); el.click(); });".to_owned(),
            2,
            2,
        ),
    ];
    let mut failures = Vec::new();
    for (module, fixes_unknown, fixes_kept) in &rows {
        let source = format!(
            "import {{ createSignal }} from 'solid-js';\nconst [s, setS] = createSignal(false);\n{module}\nexport function App() {{\n{guard}\n}}"
        );
        for (render, fixes) in [(&unknown, fixes_unknown), (&kept, fixes_kept)] {
            let diagnostics = check_under(RULE, &source, false, SourceType::tsx(), render);
            let shown: Vec<usize> = diagnostics.iter().map(|d| d.suggestions.len()).collect();
            if shown != [*fixes] {
                failures.push(format!(
                    "{source}\nunder kept {:?}: fixes {shown:?}, expected [{fixes}]",
                    render.property_reads_kept
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n---\n"));
}

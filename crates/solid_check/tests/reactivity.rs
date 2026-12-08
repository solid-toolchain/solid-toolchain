mod support;
use support::*;

const RULE: &str = "solid/reactivity";

#[test]
fn prop_read_once() {
    let source = "export function Greeting(props) {\n  const name = props.name;\n  return <h1 title={name}>Hello {name}</h1>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["name", "name"]);
    assert!(
        diagnostics[0].message.contains(
            "`name` holds `props.name`, the prop's value when the component ran: this JSX shows it once and never updates. Read `props.name` here, where the compiler tracks it (or name it `initialName` if a snapshot is meant)"
        ),
        "{}",
        diagnostics[0].message
    );
    let fixed = diagnostics
        .iter()
        .rev()
        .fold(source.to_owned(), |code, diagnostic| {
            diagnostic.suggestions[0].apply(&code)
        });
    assert_eq!(
        fixed,
        "export function Greeting(props) {\n  const name = props.name;\n  return <h1 title={props.name}>Hello {props.name}</h1>;\n}"
    );
    assert_none(RULE, &fixed);
}

#[test]
fn signal_and_memo_read_once() {
    let source = "import { createSignal, createMemo } from 'solid-js';\nexport function Counter() {\n  const [count, setCount] = createSignal(0);\n  const double = createMemo(() => count() * 2);\n  const value = count();\n  const twice = double();\n  return <button onClick={() => { setCount(count() + 1); log(value); }}>{value} {twice}</button>;\n}";
    let diagnostics = check(RULE, source);
    // The handler runs later: a stale capture there too.
    assert_eq!(spans(source, &diagnostics), ["value", "value", "twice"]);
    assert!(diagnostics[0].message.contains("the signal's value"));
    // No fix (#241): a handler reads the new value, the button's own handler is no plain read
    // beside its children, `log` is a global the module does not show, and a memo's read runs
    // its function again.
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.suggestions.is_empty())
    );
    // A signal shown in a closed module's native element: fixed.
    let source = "import { createSignal } from 'solid-js';\nexport function Counter() {\n  const [count, setCount] = createSignal(0);\n  const value = count();\n  return <p><button onClick={() => setCount(1)}>+</button><span>{value}</span></p>;\n}";
    let fixed = fixed_all(source);
    assert!(fixed.contains("<span>{count()}</span>"), "{fixed}");
    assert_none(RULE, &fixed);
}

/// #146 (third audit FIX-4): a snapshot written back to its own source (in the arguments of
/// the setter bound beside the read's signal or store, at any depth) is the point there: a
/// reset. `setN(n())` would write the current value back, a no-op. Reported, no fix; other
/// uses keep theirs.
#[test]
fn no_fix_where_the_snapshot_is_written_back_to_its_source() {
    for source in [
        "import { createSignal } from 'solid-js';\nconst [n, setN] = createSignal(0);\nexport function Counter() {\n  const start = n();\n  return <button onClick={() => setN(start)}>reset</button>;\n}",
        "import { createSignal } from 'solid-js';\nconst [n, setN] = createSignal(0);\nexport function Counter() {\n  const start = n();\n  return <button onClick={() => setN(start + 1)}>reset</button>;\n}",
        "import { createStore } from 'solid-js';\nconst [form, setForm] = createStore({ name: 'x' });\nexport function Editor() {\n  const saved = form.name;\n  return <button onClick={() => setForm((f) => { f.name = saved; })}>revert</button>;\n}",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
    // Another signal's setter is no write-back, but the use is in a handler, which would read
    // the current value: no fix there either (#241).
    let source = "import { createSignal } from 'solid-js';\nconst [n, setN] = createSignal(0);\nconst [m, setM] = createSignal(0);\nexport function Copy() {\n  const start = n();\n  return <button onClick={() => { setN(m()); setM(start); }}>copy</button>;\n}";
    assert_eq!(check(RULE, source).len(), 1);
    assert_eq!(fixed_all(source), source);
}

/// #146 (third audit FIX-1 to FIX-3): the fix is the same program but for the read only where
/// nothing else depends on the value read once. Another reference in a test or a comparison,
/// copied into a local, or handed to a component whose element holds the use, may guard it (a
/// `TypeError` once the current value is `undefined`) or narrow its type; a type written on
/// the binding may differ from the read's. TypeScript's wrappers are kept.
#[test]
fn a_fix_keeps_guards_narrowing_and_types() {
    for source in [
        // The guard keeps the old value, the fixed use reads the new one (FIX-3).
        "export function G(props) { const t = props.text; return <b>{t !== undefined && <Child text={t} />}</b>; }",
        "export function G(props) { const t = props.text; return <b>{t ? <Child text={t} /> : null}</b>; }",
        "export function G(props) { const t = props.text; const ok = t !== undefined; return <b>{ok && <Child text={t} />}</b>; }",
        // Narrowed for TypeScript (FIX-2).
        "export function N(props: { text: string | number }) { const text = props.text; if (typeof text !== 'string') return null; return <Child text={text} />; }",
        "export function N(props: { text?: string }) { const text = props.text; assertDefined(text); return <Child text={text} />; }",
        // A type written on the binding.
        "export function T(props: { text: 'a' | 'b' }) { const text: string = props.text; return <Child text={text} />; }",
    ] {
        let diagnostics = check(RULE, source);
        assert!(!diagnostics.is_empty(), "{source}");
        let fixable: Vec<_> = diagnostics
            .iter()
            .filter(|diagnostic| !diagnostic.suggestions.is_empty())
            .map(|diagnostic| &source[diagnostic.span.start as usize..diagnostic.span.end as usize])
            .collect();
        assert!(fixable.is_empty(), "{source}: {fixable:?}");
    }
    // `<Show>` tests the value it is given: the child it renders keeps no fix alone (#146).
    // The test itself is a component's prop, which a live update would hand to the component's
    // code (#241): no fix there either. Both stay reported.
    let source = "import { Show } from 'solid-js';\nexport function G(props) { const t = props.text; return <Show when={t}><Child text={t} /></Show>; }";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["t", "t"]);
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.suggestions.is_empty())
    );
    // TypeScript's wrappers stay on the read (FIX-1).
    let source = "export function W(props: { text?: string }) { const a = props.text!; const b = props.text as string; return <b><i title={a} /><i title={b} /></b>; }";
    assert_eq!(
        fixed_all(source),
        "export function W(props: { text?: string }) { const a = props.text!; const b = props.text as string; return <b><i title={(props.text!)} /><i title={(props.text as string)} /></b>; }"
    );
    // Narrowed before the binding, read in a function: the property read there is not narrowed.
    let source = "export function C(props: { text?: string }) { if (!props.text) return null; const t = props.text; return <button onClick={() => use(t)}>x</button>; }";
    assert!(check(RULE, source)[0].suggestions.is_empty(), "{source}");
    // Not narrowed before, but in a handler, which would read the current value (#241): no
    // fix either.
    let source = "export function C(props: { text?: string }) { const t = props.text; return <button onClick={() => use(t)}>x</button>; }";
    assert_eq!(fixed_all(source), source);
    // Values handed on guard nothing: a native element's attribute, a child.
    let source = "export function H(props) { const t = props.text; return <b title={t}>{t}</b>; }";
    assert_eq!(
        fixed_all(source),
        "export function H(props) { const t = props.text; return <b title={props.text}>{props.text}</b>; }"
    );
}

#[test]
fn component_props_and_shorthand() {
    let source = "export function Card(props) {\n  const color = props.color;\n  return <Box tone={color} style={{ color }} />;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["color", "color"]);
    // A component's props: a live update would run the component's code, which the fix does
    // not see (#241), so no fix; alone either (two props of one component: #146).
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.suggestions.is_empty())
    );
    for source in [
        "export function Card(props) {\n  const color = props.color;\n  return <Box tone={color} />;\n}",
        "export function Card(props) {\n  const color = props.color;\n  return <Box style={{ color }} />;\n}",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
        assert_eq!(fixed_all(source), source);
    }
    // A shorthand in a style object is no inert position, and the style object beside the
    // `title` is no plain read: no fix (#241). The `title` alone is fixed.
    let source = "export function Card(props) {\n  const color = props.color;\n  return <b title={color} style={{ color }} />;\n}";
    assert_eq!(fixed_all(source), source);
    let source = "export function Card(props) {\n  const color = props.color;\n  return <b title={color} />;\n}";
    assert_eq!(
        fixed_all(source),
        "export function Card(props) {\n  const color = props.color;\n  return <b title={props.color} />;\n}"
    );
}

#[test]
fn a_long_read_is_quoted_short_and_fixed_in_full() {
    // Every use's message quotes the read: past 80 bytes, its start and `…` (opus-pr6 F1); the
    // fix writes it in full.
    let key = "aPropWhoseNameIsLongEnoughThatQuotingItInEveryMessageWouldOutgrowTheBoundByFar";
    let source = format!(
        "export function Card(props) {{\n  const value = props.{key};\n  return <p>{{value}}{{value}}</p>;\n}}"
    );
    let diagnostics = check(RULE, &source);
    assert_eq!(spans(&source, &diagnostics), ["value", "value"]);
    let read = format!("props.{key}");
    let quoted = format!("`value` holds `{}…`,", &read[..79]);
    for diagnostic in &diagnostics {
        assert!(
            diagnostic.message.starts_with(&quoted),
            "{}",
            diagnostic.message
        );
        assert!(
            !diagnostic.message.contains(&read),
            "{}",
            diagnostic.message
        );
    }
    let fixed = diagnostics
        .iter()
        .rev()
        .fold(source.clone(), |code, diagnostic| {
            diagnostic.suggestions[0].apply(&code)
        });
    assert!(
        fixed.contains(&format!("<p>{{{read}}}{{{read}}}</p>")),
        "{fixed}"
    );
    assert_none(RULE, &fixed);
}

#[test]
fn shadowed_root_no_fix() {
    let source = "export function A(props) {\n  const label = props.label;\n  return <For each={props.rows}>{(props) => <i>{label}</i>}</For>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn not_reported() {
    for source in [
        // Read where the compiler tracks it.
        "export function A(props) { return <i title={props.title}>{props.label}</i>; }",
        // Snapshots on purpose: the names, `children`.
        "export function A(props) { const initialCount = props.count; return <i>{initialCount}</i>; }",
        "export function A(props) { const start = props.initialCount; return <i>{start}</i>; }",
        "export function A(props) { const staticLabel = props.label; return <i>{staticLabel}</i>; }",
        "export function A(props) { const c = props.children; return <div>{c}</div>; }",
        // A static marker: the author asked for one read.
        "export function A(props) { const label = props.label; return <i>{/*@static*/ label}</i>; }",
        // A ref, a spread (stale captures in handlers and function children: `stale_captures`).
        "export function A(props) { const label = props.label; return <i ref={label} />; }",
        "export function A(props) { const rest = props.rest; return <i {...rest} />; }",
        // Not a read: a call on props, a computed member, a `let` written, a non-props parameter.
        "export function A(props) { const v = props.get(); return <i>{v}</i>; }",
        "export function A(props) { const v = props[key]; return <i>{v}</i>; }",
        "export function A(props) { let v = props.v; v = 1; return <i>{v}</i>; }",
        "export function A({ v: w }) { const v = w.x; return <i>{v}</i>; }",
        "export function A(props, other) { const v = props.v; return <i>{v}</i>; }",
        // A reassigned props parameter.
        "export function A(props) { props = merge(props); const v = props.v; return <i>{v}</i>; }",
        // A call of something not known to be a signal getter, or of a local one.
        "export function A(props) { const v = compute(); return <i>{v}</i>; }",
        "import { createSignal } from './signals';\nexport function A() { const [s] = createSignal(0); const v = s(); return <i>{v}</i>; }",
        // Read through: the captured value may be a store or props object.
        "export function A(props) { const location = props.location; return <a class={location.query.show}>{location.path}</a>; }",
        "export function A(props) { const node = props.node; return <i>{node.kind}{node.items[0]}{node.format()}</i>; }",
        "export function A(props) { const node = props.node; return <i>{node?.kind}{node!.kind}</i>; }",
        // Not in a component, or not at its top level.
        "const v = props.v; const a = <i>{v}</i>;",
        "export function A(props) { if (x) { const v = props.v; return <i>{v}</i>; } return null; }",
    ] {
        assert_none(RULE, source);
    }
}

/// `source` with every fix offered applied (a report without a fix stays): what is left to
/// report has no fix.
fn fixed_all(source: &str) -> String {
    let diagnostics = check(RULE, source);
    let fixed = diagnostics
        .iter()
        .rev()
        .fold(source.to_owned(), |code, diagnostic| {
            diagnostic
                .suggestions
                .first()
                .map_or(code.clone(), |fix| fix.apply(&code))
        });
    for left in check(RULE, &fixed) {
        assert!(left.suggestions.is_empty(), "{fixed}: {}", left.message);
    }
    fixed
}

/// A change to a source is not a change to every value read from it: a member of a value (the
/// object read may stay the same while the prop or the signal is replaced, and its own members
/// are read live), a destructured accessor value, an array pattern (it iterates, which no
/// index read repeats).
#[test]
fn members_of_a_value_not_reported() {
    for source in [
        "export function Greeting(props) { const name = props.user.name; return <h1 title={name}>{name}</h1>; }",
        "export function Root(props) { const location = props.routerState.location; const params = props.routerState.params; return <Outlet params={params} location={location} />; }",
        "import { createMemo, untrack } from 'solid-js';\nexport function Root(props) { const location = props.routerState.location; const data = createMemo(() => props.preload && untrack(() => props.preload({ location }))); return <i>{data()}</i>; }",
        "import { createSignal } from 'solid-js';\nexport function Profile() { const [user, setUser] = createSignal({ name: 'a' }); const name = user().name; return <p title={name} onClick={() => setUser({ name: 'b' })}>{name}</p>; }",
        "import { createSignal } from 'solid-js';\nexport function Profile() { const [user, setUser] = createSignal({ name: 'a' }); const { name, 'e-mail': mail } = user(); return <p title={name} onClick={() => setUser({ name: 'b' })}>{mail}</p>; }",
        "import { createSignal } from 'solid-js';\nexport function List() { const [items, setItems] = createSignal(new Set(['a'])); const [first] = items(); return <p onClick={() => setItems(new Set(['b']))}>{first}</p>; }",
        "import { createSignal, createMemo } from 'solid-js';\nexport function Pair() { const [n, setN] = createSignal(0); const pair = createMemo(() => [n(), 2]); const [left, right] = pair(); return <p onClick={() => setN(1)}>{left}{right}</p>; }",
        "import { createStore } from 'solid-js';\nconst [state, setState] = createStore({ list: ['a'] });\nexport const add = () => setState((d) => { d.list = ['b']; });\nexport function A() { const [first] = state.list; return <i>{first}</i>; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn store_reads() {
    let source = "import { createStore } from 'solid-js';\nconst [state, setState] = createStore({ user: { name: 'a' }, count: 0 });\nexport const bump = () => setState('count', 1);\nexport function Card() {\n  const name = state.user.name;\n  const { count } = state;\n  const user = state.user;\n  return <p title={name}>{count}{user.name}</p>;\n}";
    let diagnostics = check(RULE, source);
    // `user.name` reads through: a store's member stays reactive however reached.
    assert_eq!(spans(source, &diagnostics), ["name", "count"]);
    assert!(diagnostics[0].message.contains("the store's value"));
    // A store's read may run a getter its object holds: no calm source, no fix (#241).
    assert_eq!(fixed_all(source), source);
}

#[test]
fn props_derived_by_solid() {
    let source = "import { merge, omit } from 'solid-js';\nexport const Component = (_props) => {\n  const props = merge({ value: 'default' }, _props);\n  const rest = omit(_props, 'size');\n  const value = props.value;\n  const kind = rest.kind;\n  return <div class={kind}>{value}</div>;\n};";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["kind", "value"]);
    // Read through `merge` or `omit`, not the component's own props: no calm source, no fix
    // (#241).
    assert_eq!(fixed_all(source), source);
    // A key `omit` removes, a key a later argument of `merge` defines: never the prop's value.
    // A `merge` with an argument the facts do not read derives nothing.
    for source in [
        "import { omit } from 'solid-js';\nexport function A(p) { const q = omit(p, 'n'); const hidden = q.n; return <button onClick={() => log(hidden)}>{hidden}</button>; }",
        "import { merge } from 'solid-js';\nexport function A(p) { const q = merge(p, { n: 'FIXED' }); const hidden = q.n; return <button onClick={() => log(hidden)}>{hidden}</button>; }",
        "import { merge } from 'solid-js';\nexport function A(p) { const q = merge(p, { get n() { return 1; } }); const hidden = q.n; return <i>{hidden}</i>; }",
        "import { merge } from 'solid-js';\nexport function A(p) { const q = merge(p, defaults); const v = q.n; return <i>{v}</i>; }",
        "import { merge } from 'solid-js';\nexport function A(p) { const q = merge(p, { ...defaults }); const v = q.n; return <i>{v}</i>; }",
        "import { omit } from 'solid-js';\nexport function A(p) { const q = omit(p, key); const v = q.n; return <i>{v}</i>; }",
        // Solid 1's spellings are not Solid 2.0.4's exports.
        "import { splitProps } from 'solid-js';\nexport function A(p) { const [local] = splitProps(p, ['n']); const v = local.n; return <i>{v}</i>; }",
        "import { mergeProps } from 'solid-js';\nexport function A(p) { const q = mergeProps({ n: 1 }, p); const v = q.n; return <i>{v}</i>; }",
        // A computation that reads only a hidden key is not shown to run again.
        "import { omit, createMemo, untrack } from 'solid-js';\nexport function A(p) { const q = omit(p, 'n'); const id = p.id; const m = createMemo(() => q.n && untrack(() => id)); return <i>{m()}</i>; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn new_sources_not_reported() {
    for source in [
        // Not Solid's primitives, or written.
        "import { createStore } from './store';\nconst [state] = createStore({});\nexport function A() { const v = state.v; return <i>{v}</i>; }",
        "import { createSignal } from 'solid-js';\nexport function A() { let [s] = createSignal(0); s = () => 1; const v = s(); return <i>{v}</i>; }",
        // A store or a props object kept whole and read through.
        "import { createStore } from 'solid-js';\nconst [state] = createStore({ a: { b: 1 } });\nexport function A() { const a = state.a; return <i>{a.b}</i>; }",
        // The props object destructured, or a prop's value: `solid/no-destructure`'s.
        "export function A(props) { const { a } = props; const { b } = props.v; return <i>{a}{b}</i>; }",
        // A default, a nested pattern, a rest: not one read.
        "import { createSignal } from 'solid-js';\nexport function A() { const [u] = createSignal({}); const { a = 1, b: { c }, ...rest } = u(); return <i>{a}{c}{rest}</i>; }",
        // Snapshot names, a call with arguments, an optional chain.
        "import { createSignal } from 'solid-js';\nexport function A() { const [u] = createSignal({}); const { initialA } = u(); const staticB = u().b; return <i>{initialA}{staticB}</i>; }",
        "import { createSignal } from 'solid-js';\nexport function A() { const [u] = createSignal({}); const c = u(1); const d = u()?.d; return <i>{c}{d}</i>; }",
        // Read in handlers, effects, and functions in the JSX.
        "import { createSignal, createEffect } from 'solid-js';\nexport function A() { const [u] = createSignal({}); const { a } = u(); createEffect(() => log(a)); return <button onClick={() => log(a)}>{() => a}</button>; }",
    ] {
        assert_none(RULE, source);
    }
}

/// A computed value is reported, and never inlined: its other leaves and its operators'
/// conversions would run again (review of PR #4, blocker 2).
#[test]
fn computed_once_from_reads() {
    let source = "export const SIZES = { md: 2 };\nexport function Button(props) {\n  const size = props.size ?? 'md';\n  const label = `${props.kind}: ${props.label}`;\n  const scale = SIZES.md * props.zoom;\n  return <button class={size} data-scale={scale} style={{ size }}>{label}</button>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(
        spans(source, &diagnostics),
        ["size", "scale", "size", "label"]
    );
    assert!(
        diagnostics[0].message.contains(
            "`size` holds `props.size ?? 'md'`, computed from the prop's value when the component ran: this JSX shows it once and never updates. Compute it here from the current value, or in a memo (or name it `initialSize` if a snapshot is meant)"
        ),
        "{}",
        diagnostics[0].message
    );
    for diagnostic in &diagnostics {
        assert!(diagnostic.suggestions.is_empty(), "{}", diagnostic.message);
    }
    // A getter, a short-circuit, an imported function, a conversion: none is run again.
    for source in [
        "let sequence = 0;\nconst data = { get next() { return ++sequence; } };\nexport function Probe(p) { const v = p.n + data.next; return <p>{v}:{sequence}</p>; }",
        "const data = { get n() { return 1; } };\nexport function Probe(p) { const v = p.enabled && data.n; return <button onClick={() => log(v)} />; }",
        "import { next } from './hook.jsx';\nexport function Probe(p) { const v = p.n + next(); return <p>{v}</p>; }",
        "export function Probe(p) { const v = `${p.n}`; return <p>{v}</p>; }",
        "export function Probe(p) { const v = -p.n; return <p>{v}</p>; }",
        "export function Probe(p) { const v = !p.n; return <button onClick={() => log(v)} />; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

#[test]
fn computed_not_reported() {
    for source in [
        // A call, a new object or array, a function: inlined, it would not be the same value.
        "export function A(props) { const id = makeId(props.prefix); return <i id={id} />; }",
        "export function A(props) { const style = { color: props.color }; return <i style={style} />; }",
        "export function A(props) { const list = [props.a, props.b]; return <i>{list}</i>; }",
        "export function A(props) { const items = props.items.filter((item) => item.on); return <i>{items}</i>; }",
        "export function A(props) { const key = props.map[props.id]; return <i>{key}</i>; }",
        // A snapshot read, a name written later, nothing reactive read.
        "export function A(props) { const n = props.initialCount + 1; return <i>{n}</i>; }",
        "export function A(props) { let step = 1; step = 2; const n = props.count + step; return <i>{n}</i>; }",
        "export const BASE = 2; export function A(props) { const n = BASE * 2; return <i>{n}</i>; }",
        // The props object or an accessor itself, uncalled.
        "import { createSignal } from 'solid-js';\nexport function A(props) { const [s] = createSignal(0); const t = props || s; return <i>{t}</i>; }",
    ] {
        assert_none(RULE, source);
    }
}

/// A signal nothing can write shows the only value it will ever have: a runtime oracle saw the
/// same DOM with the read inlined.
#[test]
fn a_signal_without_its_setter_not_reported() {
    for source in [
        "import { createSignal } from 'solid-js';\nexport function A() { const [mode] = createSignal('dark'); const m = mode(); return <i>{m}</i>; }",
        "import { createOptimistic } from 'solid-js';\nexport function A() { const [n] = createOptimistic(1); const doubled = n() * 2; return <i>{doubled}</i>; }",
        "import { createSignal } from 'solid-js';\nconst [flag] = createSignal();\nexport function A() { const f = flag(); return <i>{f}</i>; }",
        // A setter bound but never used: nothing writes the signal (`Calls::changes`).
        "import { createSignal } from 'solid-js';\nexport function A(props) { const [mode, setMode] = createSignal(props.initial); const m = mode(); return <i>{m}</i>; }",
        "import { createSignal } from 'solid-js';\nexport function A(props) { const [mode] = createSignal(props.initial); const m = mode(); return <i>{m}</i>; }",
        // A store nothing writes, a memo over nothing that changes.
        "import { createStore } from 'solid-js';\nconst [state] = createStore({ a: 1 });\nexport function A() { const a = state.a; return <i>{a}</i>; }",
        "import { createMemo } from 'solid-js';\nexport function A() { const pair = createMemo(() => [1, 2]); const [first] = pair(); return <i>{first}</i>; }",
    ] {
        assert_none("solid/reactivity", source);
    }
    for source in [
        // A setter, a derived signal (a function), a value that is no literal.
        "import { createSignal } from 'solid-js';\nexport function A() { const [mode, setMode] = createSignal('dark'); const m = mode(); return <i onClick={() => setMode('light')}>{m}</i>; }",
        "import { createSignal } from 'solid-js';\nexport function A(props) { const [mode] = createSignal(() => props.mode); const m = mode(); return <i>{m}</i>; }",
        "import { createMemo } from 'solid-js';\nexport function A(props) { const mode = createMemo(() => props.mode); const m = mode(); return <i>{m}</i>; }",
    ] {
        assert_eq!(check("solid/reactivity", source).len(), 1, "{source}");
    }
}

/// A function shaped like a component but only ever called inside a JSX child the compiler
/// re-evaluates runs again with every change it reads: none of the component rules apply (a
/// runtime oracle saw its captures, destructured props and early returns all update).
#[test]
fn called_in_a_re_evaluated_child_is_not_a_component() {
    let rules = [
        "solid/reactivity",
        "solid/no-destructure",
        "solid/components-return-once",
    ];
    for source in [
        "export {};\nfunction Row(props) { const v = props.v; return <i>{v}</i>; }\nexport function App() { return <ul>{Row({ get v() { return v(); } })}</ul>; }",
        "export {};\nconst Row = ({ v }) => <i>{v}</i>;\nexport function App() { return <ul>{Row({ get v() { return v(); } })}</ul>; }",
        "export {};\nfunction Row(props) { if (!props.on) return null; return <i />; }\nexport function App() { return <ul>{on() && Row({ on: on() })}</ul>; }",
    ] {
        for rule in rules {
            assert_none(rule, source);
        }
    }
    // Rendered as a tag, passed on, exported, called in setup code, in an attribute or in a
    // callback: a component. (Its argument's value not proven constant where nothing else
    // keeps the report: `Row({ v: 1 })` holds a constant, audit 3 FP-3.)
    for source in [
        "export {};\nfunction Row(props) { const v = props.v; return <i>{v}</i>; }\nexport function App() { return <ul>{Row({ v: 1 })}<Row v={v()} /></ul>; }",
        "export {};\nfunction Row(props) { const v = props.v; return <i>{v}</i>; }\nexport function App() { return <ul>{Row({ v: 1 })}{render(Row)}</ul>; }",
        "export function Row(props) { const v = props.v; return <i>{v}</i>; }\nexport function App() { return <ul>{Row({ v: 1 })}</ul>; }",
        "export {};\nfunction Row(props) { const v = props.v; return <i>{v}</i>; }\nexport function App() { const row = Row({ v: v() }); return <ul>{row}</ul>; }",
        "export {};\nfunction Row(props) { const v = props.v; return <i>{v}</i>; }\nexport function App() { return <Box head={Row({ v: v() })} />; }",
        "export {};\nfunction Row(props) { const v = props.v; return <i>{v}</i>; }\nexport function App() { return <ul>{items().map(() => Row({ v: v() }))}</ul>; }",
        "export {};\nfunction Row(props) { const v = props.v; return <i>{v}</i>; }\nexport function App() { return <ul>{/*@static*/ Row({ v: v() })}</ul>; }",
    ] {
        assert_eq!(check("solid/reactivity", source).len(), 1, "{source}");
    }
}

/// Each stale capture reported in `source`, as `(text, the closure's kind)` from the message.
fn stale(source: &str) -> Vec<(String, &'static str)> {
    let diagnostics = check(RULE, source);
    let kinds = [
        ("this event handler runs later", "handler"),
        (
            "this function child re-runs only on what it tracks",
            "inserted",
        ),
        ("this function child runs again later", "inserted again"),
        (
            "this computation re-runs only on what it tracks",
            "computation",
        ),
        ("this computation runs again later", "computation again"),
        ("this effect runs again later", "effect"),
        ("this cleanup runs later", "cleanup"),
        ("this timer callback runs later", "timer"),
        ("this observer callback runs later", "observer"),
        ("this JSX shows it once", "jsx"),
    ];
    let found = diagnostics
        .iter()
        .map(|diagnostic| {
            let text =
                source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned();
            let kind = kinds
                .iter()
                .find(|(phrase, _)| diagnostic.message.contains(phrase))
                .map(|(_, kind)| *kind)
                .unwrap_or_else(|| panic!("{}", diagnostic.message));
            (text, kind)
        })
        .collect();
    fixed_all(source);
    found
}

/// The texts reported in `source` with a fix, and without one.
fn fixable(source: &str) -> (Vec<&str>, Vec<&str>) {
    let (mut with, mut without) = (Vec::new(), Vec::new());
    for diagnostic in check(RULE, source) {
        let text = &source[diagnostic.span.start as usize..diagnostic.span.end as usize];
        if diagnostic.suggestions.is_empty() {
            without.push(text);
        } else {
            with.push(text);
        }
    }
    (with, without)
}

fn pairs(list: &[(&str, &'static str)]) -> Vec<(String, &'static str)> {
    list.iter()
        .map(|(text, kind)| ((*text).to_owned(), *kind))
        .collect()
}

#[test]
fn stale_captures() {
    // A prop read once, used in a handler: fixed to read the prop there.
    let source = "export function A(props) {\n  const id = props.id;\n  return <button onClick={() => select(id)}>x</button>;\n}";
    assert_eq!(stale(source), pairs(&[("id", "handler")]));
    let found = check(RULE, source);
    assert!(
        found[0].message.contains(
            "`id` holds `props.id`, the prop's value when the component ran: this event handler runs later and reads that value, not the current one. Read `props.id` here (or name it `initialId` if a snapshot is meant)"
        ),
        "{}",
        found[0].message
    );
    // A handler would read the current value (#241): no fix.
    assert!(found[0].suggestions.is_empty());

    // Each kind of code that runs later, or re-runs only on what it tracks.
    for (source, want) in [
        (
            "export function A(props) { const id = props.id; const onClick = () => select(id); return <button onClick={onClick} />; }",
            "handler",
        ),
        (
            "export function A(props) { const id = props.id; function onClick() { select(id); } return <button onClick={onClick} />; }",
            "handler",
        ),
        (
            "export function A(props) { const id = props.id; const send = () => post(id); return <button onClick={() => send()} />; }",
            "handler",
        ),
        (
            "export function A(props) { const id = props.id; return <my-element onClick={() => select(id)} />; }",
            "handler",
        ),
        (
            "export function A(props) { const id = props.id; return <p>{() => id}</p>; }",
            "inserted",
        ),
        (
            "import { createMemo } from 'solid-js';\nexport function A(props) { const id = props.id; const label = createMemo(() => `#${id}`); return <i>{label()}</i>; }",
            "computation",
        ),
        (
            "import { createEffect } from 'solid-js';\nexport function A(props) { const id = props.id; createEffect(() => id, (value) => log(value)); return <i />; }",
            "computation",
        ),
        (
            "import { createSignal } from 'solid-js';\nexport function A(props) { const id = props.id; const [draft] = createSignal(() => `#${id}`); return <i>{draft()}</i>; }",
            "computation",
        ),
        (
            "import { createEffect } from 'solid-js';\nexport function A(props) { const id = props.id; createEffect(() => props.page, (page) => load(page, id)); return <i />; }",
            "effect",
        ),
        (
            "import { onCleanup } from 'solid-js';\nexport function A(props) { const id = props.id; onCleanup(() => release(id)); return <i />; }",
            "cleanup",
        ),
        (
            "export function A(props) { const id = props.id; setInterval(() => poll(id), 1000); return <i />; }",
            "timer",
        ),
        (
            "export function A(props) { const id = props.id; const observer = new ResizeObserver(() => resize(id)); return <i />; }",
            "observer",
        ),
        (
            "import { onSettled } from 'solid-js';\nexport function A(props) { const id = props.id; onSettled(() => { const timer = setTimeout(() => poll(id)); }); return <i />; }",
            "timer",
        ),
        (
            "import { createMemo, untrack } from 'solid-js';\nexport function A(props) { const id = props.id; const data = createMemo(() => props.load && untrack(() => props.load(id))); return <i>{data()}</i>; }",
            "computation again",
        ),
        (
            "export function A(props) { const id = props.id; return <p>{() => props.on && (() => id)()}</p>; }",
            "inserted again",
        ),
    ] {
        assert_eq!(stale(source), pairs(&[("id", want)]), "{source}");
    }
}

#[test]
fn stale_capture_sources_and_fixes() {
    // A signal, a store, a computed value, a destructured store member, a shorthand.
    let source = "import { createSignal, createStore } from 'solid-js';\nexport function A() {\n  const [count, setCount] = createSignal(0);\n  const [state, setState] = createStore({ user: { name: '' } });\n  const value = count();\n  const doubled = count() * 2;\n  const name = state.user.name;\n  const { size } = state;\n  return <button onClick={() => { send({ value, doubled, name, size }); setCount(1); setState((draft) => { draft.user.name = 'a'; draft.size = 1; }); }} />;\n}";
    assert_eq!(
        stale(source),
        pairs(&[
            ("value", "handler"),
            ("doubled", "handler"),
            ("name", "handler"),
            ("size", "handler"),
        ])
    );
    // In a handler: no fix (#241).
    assert_eq!(fixed_all(source), source);
    // A memo over a prop changes when the prop does (its function re-runs).
    let source = "import { createMemo } from 'solid-js';\nexport function A(props) { const double = createMemo(() => props.n * 2); const twice = double(); return <button onClick={() => log(twice)} />; }";
    assert_eq!(stale(source), pairs(&[("twice", "handler")]));
    // A root shadowed at the use: reported, no fix.
    let source = "export function A(props) { const id = props.id; return <button onClick={(props) => select(id)} />; }";
    let found = check(RULE, source);
    assert_eq!(spans(source, &found), ["id"]);
    assert!(found[0].suggestions.is_empty());
}

#[test]
fn stale_captures_not_reported() {
    for source in [
        // Read at the use already.
        "export function A(props) { return <button onClick={() => select(props.id)} />; }",
        // Run now, or once as the component settles.
        "import { untrack, onSettled } from 'solid-js';\nexport function A(props) { const id = props.id; untrack(() => log(id)); onSettled(() => log(id)); (() => log(id))(); return <i ref={(el) => el.setAttribute('data-id', id)} />; }",
        // Untracked in a computation that tracks nothing else: it runs once.
        "import { createMemo, untrack } from 'solid-js';\nexport function A(props) { const id = props.id; const data = createMemo(() => untrack(() => load(id))); return <p>{data()}{() => untrack(() => id)}</p>; }",
        // An effect whose compute re-runs on nothing the facts show: it runs once.
        "import { createEffect } from 'solid-js';\nexport function A(props) { const id = props.id; createEffect(() => 0, () => log(id)); createEffect(() => compute(), () => log(id)); return <i />; }",
        // Not known to run later: another function or component, a promise, a microtask, a
        // stored or unused function, an array method.
        "export function A(props) { const id = props.id; helper(() => id); promise.then(() => log(id)); queueMicrotask(() => log(id)); const later = () => id; return <Child onSelect={() => select(id)}>{() => id}</Child>; }",
        "export function A(props) { const id = props.id; return <button onClick={() => props.items.forEach((item) => link(item, id))} />; }",
        "export function A(props) { const id = props.id; return <button onClick={() => helper(() => id)} />; }",
        // A local `setTimeout`.
        "export function A(props) { const id = props.id; const setTimeout = (f) => f(); setTimeout(() => log(id)); return <i />; }",
        // A function called only in the body, a binding written later.
        "export function A(props) { const id = props.id; const read = () => id; const now = read(); let handler = () => log(id); handler = () => {}; return <button onClick={handler}>{now}</button>; }",
        // A handler also called in the body: not only a listener.
        "export function A(props) { const id = props.id; const onClick = () => log(id); onClick(); return <button onClick={onClick} />; }",
        // A cleanup of a root that may be disposed at once.
        "import { createRoot, onCleanup } from 'solid-js';\nexport function A(props) { const id = props.id; createRoot((dispose) => { onCleanup(() => log(id)); dispose(); }); return <i />; }",
        // Read through: a store or props object stays reactive however reached.
        "export function A(props) { const user = props.user; return <button onClick={() => save(user.name, user.get())} />; }",
        // Snapshots on purpose, `children`, a signal nothing can write, a `let` written later.
        "import { createSignal } from 'solid-js';\nexport function A(props) { const initialId = props.id; const c = props.children; const [mode] = createSignal('dark'); const m = mode(); let id = props.id; return <button onClick={() => { log(initialId, c, m, id); id = 1; }} />; }",
        // Not a component.
        "export function useThing(props) { const id = props.id; return () => id; }",
        // A classic script (no `import`, no `export`): the facts decide nothing there.
        "function A(props) { const id = props.id; return <button onClick={() => select(id)}>{id}</button>; }",
    ] {
        assert_none(RULE, source);
    }
    // A universal renderer's element: not the DOM output's handler.
    let source =
        "export function A(props) { const id = props.id; return <box onClick={() => log(id)} />; }";
    assert!(check_with(RULE, source, true).is_empty());
}

/// A fix is offered only where the read is a plain read in every phase the function runs in
/// (review of PR #4, blocker 1): Solid 2.0.4's development build warns on any read of a source
/// in an effect's callback, and throws on a pending one.
#[test]
fn no_fix_where_a_read_is_not_a_plain_read() {
    for (source, with, without) in [
        // An effect's callback.
        (
            "import { createEffect } from 'solid-js';\nexport function A(props) { const id = props.id; createEffect(() => props.page, (page) => load(page, id)); return <i />; }",
            vec![],
            vec!["id"],
        ),
        (
            "import { createRenderEffect } from 'solid-js';\nexport function A(props) { const id = props.id; createRenderEffect(() => props.page, (page) => load(page, id)); return <i />; }",
            vec![],
            vec!["id"],
        ),
        // `untrack` and an IIFE there, a helper it calls.
        (
            "import { createEffect, untrack } from 'solid-js';\nexport function A(props) { const id = props.id; createEffect(() => props.page, () => { untrack(() => log(id)); (() => log(id))(); }); return <i />; }",
            vec![],
            vec!["id", "id"],
        ),
        (
            "import { createEffect } from 'solid-js';\nexport function A(props) { const id = props.id; const send = () => post(id); createEffect(() => props.page, () => send()); return <i />; }",
            vec![],
            vec!["id"],
        ),
        // A helper a handler and an effect both call, in either order; one the setup calls too.
        (
            "import { createEffect } from 'solid-js';\nexport function A(props) { const id = props.id; const send = () => post(id); createEffect(() => props.page, () => send()); return <button onClick={() => send()} />; }",
            vec![],
            vec!["id"],
        ),
        (
            "import { createEffect } from 'solid-js';\nexport function A(props) { const id = props.id; const send = () => post(id); const el = <button onClick={() => send()} />; createEffect(() => props.page, () => send()); return el; }",
            vec![],
            vec!["id"],
        ),
        (
            "export function A(props) { const id = props.id; const send = () => post(id); send(); return <button onClick={() => send()} />; }",
            vec![],
            vec!["id"],
        ),
        // A handler, a timer or a cleanup created in an effect's callback is its own phase,
        // but code that runs later reads the current value (#241): no fix.
        (
            "import { createEffect } from 'solid-js';\nexport function A(props) { const id = props.id; createEffect(() => props.page, () => { setTimeout(() => log(id)); }); return <i />; }",
            vec![],
            vec!["id"],
        ),
        // Plain reads: a handler, its helper, a timer, a cleanup, a native element's function
        // child. Each runs later, or again (#241): no fix.
        (
            "import { onCleanup } from 'solid-js';\nexport function A(props) { const id = props.id; const send = () => post(id); setTimeout(() => log(id)); onCleanup(() => log(id)); return <button onClick={() => send()}>{() => id}</button>; }",
            vec![],
            vec!["id", "id", "id", "id"],
        ),
        // A memo's compute, its `untrack`: the memo, re-run on `props.on`, would hold the
        // current value, and what reads the memo is not followed (#241): no fix.
        (
            "import { createMemo, untrack } from 'solid-js';\nexport function A(props) { const id = props.id; const m = createMemo(() => props.on && untrack(() => id)); return <b>{m()}</b>; }",
            vec![],
            vec!["id"],
        ),
        // A memo's compute re-runs on what it reads, and so does everything that reads the
        // memo, which the fix does not follow (#241): no fix.
        (
            "import { createMemo } from 'solid-js';\nexport function A(props) { const id = props.id; const n = createMemo(() => id); return <b>{n()}</b>; }",
            vec![],
            vec!["id"],
        ),
    ] {
        assert_eq!(fixable(source), (with, without), "{source}");
    }
    let source = "import { createEffect } from 'solid-js';\nexport function A(props) { const id = props.id; createEffect(() => props.page, (page) => load(page, id)); return <i />; }";
    let found = check(RULE, source);
    assert!(
        found[0].message.contains(
            "this effect runs again later and reads that value, not the current one. Read `props.id` where it is tracked (JSX, a memo, an effect's compute function) and pass the value here (or name it `initialId` if a snapshot is meant)"
        ),
        "{}",
        found[0].message
    );
}

/// A use marked static is the author's decision, in JSX and in every function written there
/// (review of PR #4, blocker 4).
#[test]
fn marked_static_not_reported() {
    for source in [
        "export function Probe(p) { const v = p.n; return <p>{() => <i>{/*@static*/ v}</i>}</p>; }",
        "export function Probe(p) { const v = p.n; return <p>{() => <i title={/*@static*/ v} />}</p>; }",
        "export function Probe(p) { const v = p.n; return <p>{/*@static*/ () => v}</p>; }",
        "export function Probe(p) { const v = p.n; return <p title={/*@static*/ v}>{/*@static*/ v}</p>; }",
        "export function Probe(p) { const v = p.n; return <button onClick={() => render(<i>{/*@static*/ v}</i>)} />; }",
        "import { createMemo } from 'solid-js';\nexport function Probe(p) { const v = p.n; const m = createMemo(() => <i>{/*@static*/ v}</i>); return <p>{m()}</p>; }",
        "export function Probe(p) { const v = p.n; return <Box {.../*@static*/ { v }} />; }",
    ] {
        assert_none(RULE, source);
    }
    // The marker covers its own expression only.
    let source = "export function Probe(p) { const v = p.n; return <p>{() => <i title={v}>{/*@static*/ v}</i>}</p>; }";
    assert_eq!(spans(source, &check(RULE, source)), ["v"]);
}

/// A use that no single expression replaces: a tag (two references), a callee, `new`, a
/// template's tag.
#[test]
fn uses_no_read_replaces_not_reported() {
    for source in [
        "export function A(props) { const Icon = props.icon; return <p>{() => <Icon></Icon>}</p>; }",
        "export function A(props) { const Icon = props.icon; return <p>{() => <Icon.Small />}</p>; }",
        "export function A(props) { const make = props.make; return <button onClick={() => new make()} />; }",
        "export function A(props) { const tag = props.tag; return <button onClick={() => tag`x`} />; }",
        "export function A(props) { const run = props.run; return <button onClick={() => (run)()} />; }",
    ] {
        assert_none(RULE, source);
    }
}

/// A value the module does not show changed (review of PR #4, blocker 5): a store's path
/// nothing writes, an object kept while its members change, a memo that re-runs and returns
/// the same value, a read after an `await`.
#[test]
fn unchanged_values_not_reported() {
    for source in [
        "import { createStore } from 'solid-js';\nconst [table, setTable] = createStore({ n: 'OLD', fixed: 'FIXED' });\nexport const write = () => setTable((d) => { d.n = 'NEW'; });\nexport function Probe() { const fixed = table.fixed; return <button onClick={() => log(fixed)}>{fixed}</button>; }",
        "import { createStore } from 'solid-js';\nconst [table, setTable] = createStore({ n: 'OLD', fixed: 'FIXED' });\nexport const write = () => setTable((d) => { d.n = 'NEW'; });\nexport function Probe() { const { fixed } = table; return <button onClick={() => log(fixed)}>{fixed}</button>; }",
        "import { createStore } from 'solid-js';\nconst [table, setTable] = createStore({ user: { name: 'a' } });\nexport const write = () => setTable((d) => { d.user.name = 'b'; });\nexport function Probe() { const user = table.user; return <button onClick={() => log(user)} />; }",
        "import { createStore, createMemo, untrack } from 'solid-js';\nconst [table, setTable] = createStore({ n: 'OLD', fixed: 'FIXED' });\nexport const write = () => setTable((d) => { d.n = 'NEW'; });\nexport function Probe(p) { const id = p.id; const m = createMemo(() => table.fixed && untrack(() => id)); return <i>{m()}</i>; }",
        "import { createSignal, createMemo } from 'solid-js';\nconst [s, setS] = createSignal('OLD');\nexport const write = () => setS('NEW');\nexport function Probe() { const m = createMemo(() => { s(); return 'FIXED'; }); const same = m(); return <button onClick={() => log(same)}>{same}</button>; }",
        "import { createSignal, createStore } from 'solid-js';\nconst [s, setS] = createSignal('OLD');\nexport const write = () => setS('NEW');\nexport function Probe() { const [made] = createStore((d) => { d.n = s(); }, { n: '' }); const n = made.n; const { n: m } = made; return <i>{n}{m}</i>; }",
    ] {
        assert_none(RULE, source);
    }
    // An async memo that reads its source only after its `await` never runs again: `late` is
    // no stale capture. Nothing shows the memo (#246 shape 4: `late` is read once), so the read
    // is not the after-`await` kind's report either.
    let source = "import { createSignal, createMemo } from 'solid-js';\nexport function Probe() { const [s, setS] = createSignal('OLD'); const m = createMemo(async () => { await 0; return s(); }); const late = m(); return <button onClick={() => { setS('NEW'); log(late); }} />; }";
    assert_eq!(after_await(source), Vec::<String>::new());
    assert_eq!(check(RULE, source).len(), 0);
    // The same shapes at a path the module writes.
    for source in [
        "import { createStore } from 'solid-js';\nconst [table, setTable] = createStore({ n: 'OLD', fixed: 'FIXED' });\nexport const write = () => setTable((d) => { d.n = 'NEW'; });\nexport function Probe() { const n = table.n; return <i>{n}</i>; }",
        "import { createStore } from 'solid-js';\nconst [table, setTable] = createStore({ user: { name: 'a' } });\nexport const write = () => setTable((d) => { d.user = { name: 'b' }; });\nexport function Probe() { const name = table.user.name; return <i>{name}</i>; }",
        "import { createSignal, createMemo } from 'solid-js';\nconst [s, setS] = createSignal('OLD');\nexport const write = () => setS('NEW');\nexport function Probe() { const m = createMemo(() => { const text = 'x'; return s() + text; }); const fresh = m(); return <i>{fresh}</i>; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// A cleanup, a computation or an effect whose owner the module does not show to outlive the
/// code that created it never runs later for the facts (review of PR #4, blocker 6).
#[test]
fn owners_disposed_at_once_not_reported() {
    for source in [
        "import { createRoot, onCleanup } from 'solid-js';\nexport function Probe(p) { const v = p.n; function register() { onCleanup(() => log(v)); } createRoot((dispose) => { register(); dispose(); }); return <p />; }",
        "import { createRoot, onCleanup } from 'solid-js';\nexport function Probe(p) { const v = p.n; const register = () => { const inner = () => onCleanup(() => log(v)); inner(); }; createRoot((dispose) => { register(); dispose(); }); return <p />; }",
        "import { createRoot, onCleanup } from 'solid-js';\nexport function Probe(p) { const v = p.n; createRoot((dispose) => { (() => onCleanup(() => log(v)))(); dispose(); }); return <p />; }",
        "import { runWithOwner, onCleanup } from 'solid-js';\nexport function Probe(p) { const v = p.n; runWithOwner(p.owner, () => { onCleanup(() => log(v)); }); return <p />; }",
        "import { createRoot, createMemo, createEffect, untrack } from 'solid-js';\nexport function Probe(p) { const v = p.n; createRoot((dispose) => { createMemo(() => v); createMemo(() => p.on && untrack(() => v)); createEffect(() => p.on, () => log(v)); dispose(); }); return <p />; }",
        "import { createRoot } from 'solid-js';\nexport function Probe(p) { const v = p.n; let el; createRoot((dispose) => { el = <p>{() => v}</p>; dispose(); }); return el; }",
        // Passed on: whoever runs it owns what it registers.
        "import { onCleanup } from 'solid-js';\nexport function Probe(p) { const v = p.n; run(() => onCleanup(() => log(v))); return <p />; }",
    ] {
        assert_none(RULE, source);
    }
    // Under the component's own owner, however reached.
    for source in [
        "import { onCleanup } from 'solid-js';\nexport function Probe(p) { const v = p.n; function register() { onCleanup(() => log(v)); } register(); return <p />; }",
        "import { onCleanup, untrack } from 'solid-js';\nexport function Probe(p) { const v = p.n; untrack(() => onCleanup(() => log(v))); return <p />; }",
        "import { onCleanup, createMemo } from 'solid-js';\nexport function Probe(p) { const v = p.n; const m = createMemo(() => { onCleanup(() => log(v)); return 1; }); return <p>{m()}</p>; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

#[test]
fn stale_captures_not_in_server_code() {
    let source = "\"use server\";\nexport function A(props) { const id = props.id; return <button onClick={() => select(id)} />; }";
    assert_none(RULE, source);
}

/// The expected-function kind's sources: a `.jsx` file TypeScript does not check.
fn unchecked(source: &str) -> Vec<solid_kernel::Diagnostic> {
    check_in(
        RULE,
        &format!("// @ts-nocheck\n{source}"),
        false,
        solid_kernel::SourceType::jsx(),
    )
}

#[test]
fn expected_function_reported_where_solid_calls_a_value() {
    let source = "import { createSignal, createMemo, createDeferred, createEffect, createRenderEffect, untrack, createRoot, latest, mapArray, createProjection } from 'solid-js';\nexport function useThings() {\n  const [count, setCount] = createSignal(0);\n  const a = createMemo(count() * 2);\n  const b = createDeferred(`#${count()}`);\n  createEffect(count() > 1, (v) => console.log(v));\n  createRenderEffect(!count(), (v) => console.log(v));\n  const c = untrack(-count());\n  createRoot({ count: count() });\n  const d = latest(count() + 1);\n  const e = mapArray([count()], (x) => x);\n  const f = createProjection({ a: 1 }, {});\n  return [a, b, c, d, e, f, setCount];\n}";
    let diagnostics = unchecked(source);
    let full = format!("// @ts-nocheck\n{source}");
    assert_eq!(
        spans(&full, &diagnostics),
        [
            "count() * 2",
            "`#${count()}`",
            "count() > 1",
            "!count()",
            "-count()",
            "{ count: count() }",
            "count() + 1",
            "[count()]",
            "{ a: 1 }",
        ]
    );
    assert_eq!(
        diagnostics[0].message,
        "Solid's `createMemo` takes a function as its first argument, and this is not one: it is a value, evaluated once, here, which `createMemo` cannot call. Pass a function that returns it (`() => …`)"
    );
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.suggestions.is_empty())
    );
    // Namespace imports and renamed imports are the same primitive.
    let source = "import * as S from 'solid-js';\nimport { createMemo as memo } from '@solidjs/signals';\nexport const a = S.createMemo(1 + 1);\nexport const b = memo('x');";
    let full = format!("// @ts-nocheck\n{source}");
    assert_eq!(spans(&full, &unchecked(source)), ["1 + 1", "'x'"]);
}

#[test]
fn expected_function_silent() {
    for source in [
        // A value of unknown kind may be a function.
        "import { createSignal, createMemo } from 'solid-js';\nexport function f(props, g) {\n  const [count] = createSignal(0);\n  return [createMemo(count()), createMemo(props.x), createMemo(g), createMemo(g ? 1 : 2), createMemo(g && 1)];\n}",
        // A function, as Solid takes it.
        "import { createMemo, untrack } from 'solid-js';\nexport const a = createMemo(() => 1);\nexport const b = untrack(function () { return 1; });",
        // Positions with a value form, inert ones, or not first.
        "import { createSignal, createStore, onCleanup, onSettled, isPending, createTrackedEffect, action, runWithOwner, createEffect } from 'solid-js';\nexport function f(owner) {\n  createSignal(1); createStore({}); onCleanup(1); onSettled(1); isPending(1); createTrackedEffect(1); action(1); runWithOwner(owner, 1); createEffect(() => 1, 1);\n}",
        // One argument: `solid/no-single-arg-create-effect`'s.
        "import { createEffect } from 'solid-js';\ncreateEffect(1 + 1);",
        // Not Solid's: a local function, a shadowed import, a 1.x path, a spread.
        "function createMemo(v) { return v; }\nexport const a = createMemo(1);",
        "import { createMemo } from 'solid-js';\nexport function f(createMemo) { return createMemo(1); }",
        "import { createMemo } from 'solid-js/dist/solid';\nexport const a = createMemo(1);",
        "import { createMemo } from 'solid-js';\nexport const a = createMemo(...[1]);",
        // `createProjection` skips a falsy derive function: a store holding the seed (opus-pr5 B1).
        "import { createProjection } from 'solid-js';\nexport const a = [createProjection(null, { t: 'dark' }), createProjection(void 0, {}), createProjection(0, {}), createProjection(false, {}), createProjection('', {})];",
        "import { createProjection } from '@solidjs/signals';\nexport const a = createProjection(null, { theme: 'dark' });",
    ] {
        let diagnostics = unchecked(source);
        assert!(diagnostics.is_empty(), "{source}: {diagnostics:?}");
    }
}

/// C9 (#77 items 4 and 5): a chain of `const` aliases read where each holds its value is the
/// primitive, and a spread array literal's elements count; a `let` alias, an alias read from a
/// hoisted function, or a spread first argument stay silent.
#[test]
fn expected_function_through_const_aliases_and_spread_literals() {
    let source = "import { createMemo, createEffect } from 'solid-js';\nconst memo = createMemo;\nconst derive = (memo);\nlet late = createMemo;\nexport const a = memo(1 + 1);\nexport const b = derive('x');\nexport const c = late(2);\ncreateEffect(3, ...[() => {}]);\ncreateEffect(4, ...[]);\nexport const d = createMemo(...[5]);\nexport function e() { return memo(6); }";
    let full = format!("// @ts-nocheck\n{source}");
    assert_eq!(spans(&full, &unchecked(source)), ["1 + 1", "'x'", "3"]);
}

#[test]
fn expected_function_leaves_checked_files_to_typescript() {
    let source = "import { createMemo } from 'solid-js';\nexport const a = createMemo(1 + 1);";
    // A TypeScript dialect, `// @ts-check`, and JavaScript no host places.
    assert!(check(RULE, source).is_empty());
    assert!(
        check_in(
            RULE,
            &format!("// @ts-check\n{source}"),
            false,
            solid_kernel::SourceType::jsx()
        )
        .is_empty()
    );
    assert!(check_in(RULE, source, false, solid_kernel::SourceType::jsx()).is_empty());
    // `// @ts-nocheck` in TypeScript turns it off too.
    assert_eq!(check(RULE, &format!("// @ts-nocheck\n{source}")).len(), 1);
}

/// A bundler alias that may redirect a Solid specifier proves no identity: silent.
#[test]
fn expected_function_not_through_a_redirected_solid() {
    use solid_semantic::host::{Alias, Known, RenderConfig};
    let source = "// @ts-nocheck\nimport { createMemo } from 'solid-js';\nexport const a = createMemo(1 + 1);";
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
        let render = RenderConfig {
            aliases: Known::Known(vec![alias]),
            ..dom_render()
        };
        let diagnostics = check_under(
            RULE,
            source,
            false,
            solid_kernel::SourceType::jsx(),
            &render,
        );
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }
}

#[test]
fn derived_function_called_once() {
    // The body is one prop's read: fixed to call the function where the local is used.
    let source = "export function A(props) {\n  const derived = () => props.value;\n  const oops = derived();\n  return <div onClick={() => send(oops)}>{oops}</div>;\n}";
    assert_eq!(
        stale(source),
        pairs(&[("oops", "handler"), ("oops", "jsx")])
    );
    let found = check(RULE, source);
    assert!(
        found[1].message.contains(
            "`oops` holds `derived()`, the prop's value when the component ran: this JSX shows it once and never updates. Call `derived()` here, where the compiler tracks it (or name it `initialOops` if a snapshot is meant)"
        ),
        "{}",
        found[1].message
    );
    // Read through a derived function: no calm source, no fix (#241).
    assert_eq!(fixable(source), (vec![], vec!["oops", "oops"]));

    // A signal, computed: reported, no fix (calling it again runs its operators again).
    let source = "import { createSignal } from 'solid-js';\nexport function C() {\n  const [count, setCount] = createSignal(0);\n  const doubled = () => count() * 2;\n  const d = doubled();\n  return <p onClick={() => setCount(1)}>{d}</p>;\n}";
    assert_eq!(fixable(source), (vec![], vec!["d"]));
    assert!(check(RULE, source)[0].message.contains(
        "`d` holds `doubled()`, computed from the signal's value when the component ran: this JSX shows it once and never updates. Call `doubled()` here, where the compiler tracks it"
    ));

    // A shorthand, a memo that changes, a store path written, parenthesized and typed.
    let source = "import { createSignal, createMemo, createStore } from 'solid-js';\nexport function C(props) {\n  const [n, setN] = createSignal(0);\n  const m = createMemo(() => n() + 1);\n  const [s, set] = createStore({ a: 1 });\n  const fm = (() => m()) as () => number;\n  const fs = () => s.a;\n  const label = () => props.label;\n  const x = fm();\n  const y = fs();\n  const z = label();\n  return <i onClick={() => { setN(1); set('a', 2); }} title={x}>{y}{fn({ z })}</i>;\n}";
    let (with, without) = fixable(source);
    // Read through a derived function, beside a handler and a call on the element, `fn` a
    // global: no calm source, no fix (#241).
    assert_eq!((with, without), (vec![], vec!["x", "y", "z"]));
}

#[test]
fn derived_function_not_reported() {
    for source in [
        // Called where it is tracked.
        "export function A(props) { const d = () => props.v; return <i>{d()}</i>; }",
        // Not a derived function: a parameter, a block body, async, a declaration, a let.
        "export function A(props) { const d = (k) => props.v; const x = d(); return <i>{x}</i>; }",
        "export function A(props) { const d = () => { return props.v; }; const x = d(); return <i>{x}</i>; }",
        "export function A(props) { const d = async () => props.v; const x = d(); return <i>{x}</i>; }",
        "export function A(props) { function d() { return props.v; } const x = d(); return <i>{x}</i>; }",
        "export function A(props) { let d = () => props.v; const x = d(); return <i>{x}</i>; }",
        // Declared outside the component.
        "const d = () => 1; export function A(props) { const x = d(); return <i>{x}</i>; }",
        // A call with an argument; inside a larger initializer; destructured.
        "export function A(props) { const d = () => props.v; const x = d(1); return <i>{x}</i>; }",
        "export function A(props) { const d = () => props.v; const x = d() + 1; return <i>{x}</i>; }",
        "export function A(props) { const d = () => props.v; const { a } = d(); return <i>{a}</i>; }",
        // A body reading nothing that changes: a constant, a signal nothing writes, a member
        // of a prop's value, a call of something else, another derived function.
        "export function A(props) { const d = () => 1 + 2; const x = d(); return <i>{x}</i>; }",
        "import { createSignal } from 'solid-js';\nexport function A() { const [s] = createSignal(0); const d = () => s(); const x = d(); return <i>{x}</i>; }",
        "export function A(props) { const d = () => props.user.name; const x = d(); return <i>{x}</i>; }",
        "export function A(props) { const d = () => fetchIt(); const x = d(); return <i>{x}</i>; }",
        "export function A(props) { const d = () => props.v; const e = () => d(); const x = e(); return <i>{x}</i>; }",
        // Read only on a branch that may not run.
        "export function A(props) { const d = () => (G ? props.v : 0); const x = d(); return <i>{x}</i>; }",
        "export function A(props) { const d = () => G && props.v; const x = d(); return <i>{x}</i>; }",
        // Named as a snapshot: the local, the function, the prop.
        "export function A(props) { const d = () => props.v; const initialX = d(); return <i>{initialX}</i>; }",
        "export function A(props) { const initialV = () => props.v; const x = initialV(); return <i>{x}</i>; }",
        "export function A(props) { const d = () => props.defaultValue; const x = d(); return <i>{x}</i>; }",
        // Used where nothing re-runs: an initial value, a log.
        "import { createSignal } from 'solid-js';\nexport function A(props) { const d = () => props.v; const x = d(); const [s] = createSignal(x); console.log(x); return <i>{s()}</i>; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn derived_function_no_fix_where_shadowed_or_strict() {
    // `d` means another binding at the use.
    let source = "export function A(props) {\n  const d = () => props.v;\n  const x = d();\n  return <For each={props.rows}>{(d) => <i>{x}</i>}</For>;\n}";
    assert_eq!(fixable(source), (vec![], vec!["x"]));
    // An effect's callback: a read there is not a plain read.
    let source = "import { createEffect } from 'solid-js';\nexport function A(props) {\n  const d = () => props.v;\n  const x = d();\n  createEffect(() => props.w, () => log(x));\n  return <i />;\n}";
    let found = check(RULE, source);
    assert_eq!(found.len(), 1);
    assert!(found[0].suggestions.is_empty());
    assert!(
        found[0].message.contains("Call `d()` where it is tracked"),
        "{}",
        found[0].message
    );
}

/// A function called in place at the top level of a component's body (an IIFE; a `.tsrx` code
/// block in setup lowers to one) runs once, with the body: its own top-level `const`s are read
/// once, like the body's.
#[test]
fn called_in_place_consts_read_once() {
    let source = "export function A(props) {\n  const title = (() => {\n    const label = props.name;\n    return <span>{label}</span>;\n  })();\n  return <h1>{title}</h1>;\n}";
    assert_eq!(stale(source), pairs(&[("label", "jsx")]));
    assert!(check(RULE, source)[0].message.contains(
        "`label` holds `props.name`, the prop's value when the component ran: this JSX shows it once and never updates. Read `props.name` here, where the compiler tracks it"
    ));
    // Not fixed: the `<span>` is held in `title` and inserted where `title` is shown, which
    // the fix does not follow (#241: what a live update there reaches is undecided).
    assert_eq!(fixable(source), (vec![], vec!["label"]));
    // A later use: a handler reads the current value (#241), no fix.
    let source = "export function A(props) {\n  const title = (() => {\n    const label = props.name;\n    return <span onClick={() => send(label)} />;\n  })();\n  return <h1>{title}</h1>;\n}";
    assert_eq!(fixable(source), (vec![], vec!["label"]));

    for (body, expected) in [
        // A `function` called in place; with a parameter and an argument.
        (
            "const t = (function () { const label = props.name; return <b>{label}</b>; })();\n  return <p>{t}</p>;",
            pairs(&[("label", "jsx")]),
        ),
        (
            "const t = ((k) => { const label = props.name; return <b title={k}>{label}</b>; })(1);\n  return <p>{t}</p>;",
            pairs(&[("label", "jsx")]),
        ),
        // A named `function` whose body never refers to its name runs once.
        (
            "const t = (function named() { const label = props.name; return <b>{label}</b>; })();\n  return <p>{t}</p>;",
            pairs(&[("label", "jsx")]),
        ),
        // A block in a block; a statement; the component's `return`; a `let`'s initializer.
        (
            "const t = (() => { const inner = (() => { const label = props.name; return <i>{label}</i>; })(); return <b>{inner}</b>; })();\n  return <p>{t}</p>;",
            pairs(&[("label", "jsx")]),
        ),
        (
            "(() => { const label = props.name; setTimeout(() => log(label), 10); })();\n  return <p />;",
            pairs(&[("label", "timer")]),
        ),
        (
            "const icon = <i />;\n  return (() => { const label = props.name; return <p>{label}{icon}</p>; })();",
            pairs(&[("label", "jsx")]),
        ),
        (
            "let t = (() => { const label = props.name; return <b>{label}</b>; })();\n  return <p>{t}</p>;",
            pairs(&[("label", "jsx")]),
        ),
        // Read later: a handler; a memo's compute.
        (
            "const t = (() => { const label = props.name; return <button onClick={() => select(label)} />; })();\n  return <p>{t}</p>;",
            pairs(&[("label", "handler")]),
        ),
        (
            "const [n, setN] = createSignal(0);\n  const t = (() => { const label = n() * 2; const m = createMemo(() => label + 1); return <b onClick={() => setN(1)}>{m()}</b>; })();\n  return <p>{t}</p>;",
            pairs(&[("label", "computation")]),
        ),
        // A derived function inside the block.
        (
            "const t = (() => { const f = () => props.name; const label = f(); return <b>{label}</b>; })();\n  return <p>{t}</p>;",
            pairs(&[("label", "jsx")]),
        ),
    ] {
        let source = format!(
            "import {{ createSignal, createMemo }} from \"solid-js\";\nexport function A(props) {{\n  {body}\n}}"
        );
        assert_eq!(stale(&source), expected, "{source}");
        fixed_all(&source);
    }
}

/// A `const` holding what `(() => expression)()` returned holds `expression`, read once.
#[test]
fn called_in_place_value_read_once() {
    let source = "export function A(props) {\n  const n = (() => props.n)();\n  return <p onClick={() => send(n)}>{n}</p>;\n}";
    assert_eq!(stale(source), pairs(&[("n", "handler"), ("n", "jsx")]));
    assert!(check(RULE, source)[1].message.contains(
        "`n` holds `props.n`, the prop's value when the component ran: this JSX shows it once"
    ));
    // A handler, and a child beside it on an element with a handler, of a value no plain read
    // of the props gives: no fix (#241).
    assert_eq!(fixable(source), (vec![], vec!["n", "n"]));
    // Computed: reported, no fix.
    let source =
        "export function A(props) {\n  const d = (() => props.n * 2)();\n  return <p>{d}</p>;\n}";
    assert_eq!(fixable(source), (vec![], vec!["d"]));
    assert!(check(RULE, source)[0].message.contains(
        "`d` holds `props.n * 2`, computed from the prop's value when the component ran"
    ));
}

/// Not run once with the body, or not read once: never reported.
#[test]
fn called_in_place_not_reported() {
    for source in [
        // Written in JSX: the compiler re-runs it when its reads change.
        "export function A(props) { return <p>{(() => { const label = props.name; return <b>{label}</b>; })()}</p>; }",
        "export function A(props) { return <p>{(() => props.n)()}</p>; }",
        // Inside a handler, a memo, a conditional, a loop: runs when that does.
        "export function A(props) { return <p onClick={() => (() => { const label = props.name; return <b>{label}</b>; })()} />; }",
        "export function A(props) { const t = cond ? (() => { const label = props.name; return <b>{label}</b>; })() : null; return <p>{t}</p>; }",
        "export function A(props) { if (c) { const t = (() => { const label = props.name; return <b>{label}</b>; })(); } return <p />; }",
        // `async`, a generator, an optional call.
        "export function A(props) { const t = (async () => { const label = props.name; return <b>{label}</b>; })(); return <p />; }",
        "export function A(props) { const t = (function* () { const label = props.name; yield <b>{label}</b>; })(); return <p />; }",
        "export function A(props) { const t = (() => { const label = props.name; return <b>{label}</b>; })?.(); return <p>{t}</p>; }",
        // A value form with a parameter, an argument, a block body.
        "export function A(props) { const n = ((k) => props.n)(); return <p>{n}</p>; }",
        "export function A(props) { const n = (() => props.n)(1); return <p>{n}</p>; }",
        "export function A(props) { const n = (() => { return props.n; })(); return <p>{n}</p>; }",
        // A named `function` expression that calls itself again later (a polling loop): its
        // block runs again, and reads the source again (opus-pr7 B1).
        "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(0);\nexport const bump = () => setS(1);\nexport function A(props) { (function tick(n) { const id = s(); setTimeout(() => { log(id); if (n < 3) tick(n + 1); }, 20); })(0); return <i />; }",
        "export function A(props) { const t = (function again() { const label = props.name; return <b onClick={() => again()}>{label}</b>; })(); return <p>{t}</p>; }",
        // Spelled as a snapshot; a member of a prop's value.
        "export function A(props) { const t = (() => { const initialLabel = props.name; return <b>{initialLabel}</b>; })(); return <p>{t}</p>; }",
        "export function A(props) { const t = (() => { const label = props.user.name; return <b>{label}</b>; })(); return <p>{t}</p>; }",
        // A `merge` inside the block is no props object.
        "import { merge } from 'solid-js';\nexport function A(props) { const t = (() => { const p = merge(props, {}); const label = p.name; return <b>{label}</b>; })(); return <p>{t}</p>; }",
    ] {
        assert_none(RULE, source);
    }
    // The same polling block, not named: run once, so reported.
    let source = "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(0);\nexport const bump = () => setS(1);\nexport function A(props) { (function (n) { const id = s(); setTimeout(() => { log(id); }, 20); })(0); return <i />; }";
    assert_eq!(stale(source), pairs(&[("id", "timer")]));
}

/// A `let` no reference writes holds its initializer's value as a `const` does; an alias of a
/// props object (`const p = props`) is that object, its members the same props.
#[test]
fn unwritten_lets_and_props_aliases_read_once() {
    // A `let` never written: reported and fixed as a `const`.
    let source =
        "export function A(props) {\n  let id = props.id;\n  return <b title={id}>{id}</b>;\n}";
    assert_eq!(stale(source), pairs(&[("id", "jsx"), ("id", "jsx")]));
    assert_eq!(fixable(source), (vec!["id", "id"], vec![]));
    assert_eq!(
        fixed_all(source),
        source
            .replace("title={id}", "title={props.id}")
            .replace("{id}<", "{props.id}<")
    );
    assert_none(RULE, &fixed_all(source));
    // An alias of the props object, and an alias of an alias.
    let source = "export function A(props) {\n  const p = props;\n  let q = p;\n  const label = q.label;\n  return <b title={label} />;\n}";
    assert_eq!(stale(source), pairs(&[("label", "jsx")]));
    assert!(check(RULE, source)[0].message.contains(
        "`label` holds `q.label`, the prop's value when the component ran: this JSX shows it once and never updates"
    ));
    // Read through an alias, not the component's own props parameter: no calm source, no fix
    // (#241).
    assert_eq!(fixable(source), (vec![], vec!["label"]));

    for (body, expected) in [
        // A `let` in a block called in place; a `let` holding a derived function's call.
        (
            "const t = (() => { let label = props.name; return <b onClick={() => send(label)} />; })();\n  return <p>{t}</p>;",
            pairs(&[("label", "handler")]),
        ),
        (
            "const full = () => props.a + props.b;\n  let label = full();\n  return <p>{label}</p>;",
            pairs(&[("label", "jsx")]),
        ),
        // A `let` of a signal and of a store member destructured.
        (
            "const [n, setN] = createSignal(0);\n  let count = n();\n  return <p onClick={() => setN(1)}>{count}</p>;",
            pairs(&[("count", "jsx")]),
        ),
        (
            "const [s, setS] = createStore({ a: 1 });\n  let { a } = s;\n  return <p onClick={() => setS((d) => { d.a = 2; })}>{a}</p>;",
            pairs(&[("a", "jsx")]),
        ),
        // An alias of `merge`'s result keeps its hidden keys; `omit` of an alias.
        (
            "const m = merge({ size: 1 }, props);\n  const p = m;\n  const size = p.size;\n  return <p>{size}</p>;",
            pairs(&[("size", "jsx")]),
        ),
        (
            "const p = props;\n  const rest = omit(p, 'x');\n  const y = rest.y;\n  return <p>{y}</p>;",
            pairs(&[("y", "jsx")]),
        ),
        // A computation reading an alias's member re-runs (the props premise).
        (
            "const p = props;\n  const doubled = createMemo(() => p.n * 2);\n  const d = doubled();\n  return <p>{d}</p>;",
            pairs(&[("d", "jsx")]),
        ),
    ] {
        let source = format!(
            "import {{ createSignal, createMemo, createStore, merge, omit }} from \"solid-js\";\nexport function A(props) {{\n  {body}\n}}"
        );
        assert_eq!(stale(&source), expected, "{source}");
        fixed_all(&source);
    }
}

/// A `let` that is written, and what only looks like an alias: never reported.
#[test]
fn written_lets_and_non_aliases_not_reported() {
    for source in [
        // Written anywhere: assigned, updated, compound-assigned, destructured into, in a loop.
        "export function A(props) { let id = props.id; id = props.other; return <p>{id}</p>; }",
        "export function A(props) { let id = props.id; return <p onClick={() => { id = 1; }}>{id}</p>; }",
        "export function A(props) { let n = props.n; n++; return <p>{n}</p>; }",
        "export function A(props) { let n = props.n; n ||= 1; return <p>{n}</p>; }",
        "export function A(props) { let n = props.n; ({ n } = props); return <p>{n}</p>; }",
        "export function A(props) { let n = props.n; for (n of [1]) {} return <p>{n}</p>; }",
        // One binding of a destructuring `let` written.
        "import { createStore } from 'solid-js';\nexport function A() { const [s, setS] = createStore({ a: 1, b: 2 }); let { a, b } = s; b = 3; setS((d) => { d.a = 2; }); return <p>{a}{b}</p>; }",
        // A `var`, a `let` with no initializer.
        "export function A(props) { var id = props.id; return <p>{id}</p>; }",
        "export function A(props) { let id; return <p>{id}</p>; }",
        // An alias written; the props parameter written; an alias in a nested block.
        "export function A(props) { let p = props; p = other; const v = p.v; return <p>{v}</p>; }",
        "export function A(props) { const p = props; props = other; const v = p.v; return <p>{v}</p>; }",
        "export function A(props) { if (c) { const p = props; const v = p.v; return <p>{v}</p>; } return null; }",
        // Not an alias: a member, a call, a conditional, a logical.
        "export function A(props) { const p = props.inner; const v = p.v; return <p>{v}</p>; }",
        "export function A(props) { const p = id(props); const v = p.v; return <p>{v}</p>; }",
        "export function A(props) { const p = c ? props : other; const v = p.v; return <p>{v}</p>; }",
        "export function A(props) { const p = props || {}; const v = p.v; return <p>{v}</p>; }",
        // A member of an alias's prop, and a hidden key through an alias.
        "export function A(props) { const p = props; const v = p.user.name; return <p>{v}</p>; }",
        "import { omit } from 'solid-js';\nexport function A(props) { const o = omit(props, 'v'); const p = o; const v = p.v; return <p>{v}</p>; }",
        // Destructuring an alias is `solid/no-destructure`'s.
        "export function A(props) { const p = props; const { v } = p; return <p>{v}</p>; }",
        // Spelled as a snapshot.
        "export function A(props) { const p = props; let initialV = p.v; return <p>{initialV}</p>; }",
    ] {
        assert_none(RULE, source);
    }
}

/// A JSX `ref={id}` writes the `let` (the compiler's `id = <element>`, or the component's ref
/// argument; `solid_plan::assigned_ref`), which the scopes see as a read: written, never
/// reported (opus-pr8 B1). A ref the compiler only applies leaves it unwritten.
#[test]
fn lets_a_ref_writes_not_reported() {
    let child = "function Child(p) { return <b ref={p.ref}>c</b>; }\n";
    for body in [
        // A native element, a component, through `!`/`as`, and `satisfies` on a component.
        r#"let id = props.p; return <button ref={id} onClick={() => log("read " + id)}>x</button>;"#,
        r#"let id = props.p; setTimeout(() => log("read " + id), 5); return <Child ref={id} />;"#,
        r#"let id = props.p; return <button ref={id!} onClick={() => log(id)}>x</button>;"#,
        r#"let id = props.p; return <button ref={id as any} onClick={() => log(id)}>x</button>;"#,
        r#"let id = props.p; return <><Child ref={id satisfies any} /><i onClick={() => log(id)} /></>;"#,
        // An alias a component's ref writes, and a memo over its member.
        r#"let q = props; const m = createMemo(() => "m:" + q.p); const id = m(); setTimeout(() => log("read " + id), 5); return <Child ref={q} />;"#,
        r#"let q = props; const id = q.p; return <button ref={q} onClick={() => log(id)}>x</button>;"#,
    ] {
        let source = format!(
            "import {{ createMemo }} from 'solid-js';\n{child}export function A(props) {{ {body} }}"
        );
        assert_none(RULE, &source);
    }
    for (body, expected) in [
        // `satisfies` on a native element is applied, never assigned; a spread's `ref` is only
        // applied: the `let` stays unwritten.
        (
            r#"let id = props.p; return <button ref={id satisfies any} onClick={() => log(id)}>x</button>;"#,
            pairs(&[("id", "handler")]),
        ),
        (
            r#"let id = props.p; return <button {...{ ref: id }} onClick={() => log(id)}>x</button>;"#,
            pairs(&[("id", "handler")]),
        ),
        // A `ref` writing another binding.
        (
            r#"let el; let id = props.p; return <button ref={el} onClick={() => log(id)}>x</button>;"#,
            pairs(&[("id", "handler")]),
        ),
    ] {
        let source = format!("export function A(props) {{ {body} }}");
        assert_eq!(stale(&source), expected, "{source}");
    }
}

/// A direct `eval` may write any binding in scope: the module may be opaque
/// (`solid_semantic::snapshots::may_be_opaque`), so an unwritten-looking `let` is not reported.
#[test]
fn a_let_eval_may_write_not_reported() {
    assert_none(
        RULE,
        r#"export function A(props) { let id = props.id; return <button onClick={() => { eval("id = 1"); log(id); }}>x</button>; }"#,
    );
}

/// The after-`await` kind's reports in `source`: each read's text.
fn after_await(source: &str) -> Vec<String> {
    check(RULE, source)
        .iter()
        .filter(|diagnostic| diagnostic.message.contains("is read after an `await`"))
        .map(|diagnostic| {
            assert!(
                diagnostic.suggestions.is_empty(),
                "no fix: {}",
                diagnostic.message
            );
            source[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
        })
        .collect()
}

const AWAIT_PRELUDE: &str = "import { createSignal, createMemo, createEffect, createRenderEffect, createStore } from 'solid-js';\nconst [s, setS] = createSignal(1);\nconst [k] = createSignal(1);\nconst [st, setSt] = createStore({ v: 1, w: 1 });\nconst mm = createMemo(() => s() + 1);\nexport const write = () => { setS(2); setSt((d) => { d.v = 2; }); };\n";

/// The signal the after-`await` tests read: created by a top-level statement of the
/// component's body (`LOCAL`), written only by a native element's event handler (`WRITER`).
const LOCAL: &str = "const [s, setS] = createSignal(1);";
const WRITER: &str = "<button onClick={() => setS(2)} />";

#[test]
fn reads_after_await_reported() {
    let source = format!(
        "{AWAIT_PRELUDE}export function Data(props) {{
  {LOCAL}
  const data = createMemo(async () => {{
    const response = await null;
    return \"d:\" + s();
  }});
  const more = createMemo(async () => {{
    await null;
    return props.suffix + st.v + props.key + mm();
  }});
  return <p>{WRITER}{{data()}}</p>;
}}
export const App = () => <Data />;"
    );
    // A signal's read only: not a prop's, a store's member, a memo's.
    assert_eq!(after_await(&source), ["s()"]);
    let message = &check(RULE, &source)[0].message;
    assert_eq!(
        message,
        "`s()` is read after an `await`: Solid tracks an async memo's reads only until its first `await`, so this read does not make the memo run again when it changes. Read it before the first `await` (or wrap it in `untrack()` if a one-time value is meant)"
    );
}

/// #246: reported only where the stale value shows (`stale_shows`, `returned_read`): the memo
/// returns the read (whole, joined to a string literal, a template's only substitution), a
/// mounted component shows it (`{m()}` in its returned template) or an effect hands it on, and
/// a click handler on an element of that template, nothing making it inert, writes the signal.
/// Each silent shape (the issue's 2, 4, 5, 6 and 7, and the narrowings around them) beside a
/// reported twin.
#[test]
fn reads_after_await_never_stale() {
    const MEMO: &str = "const m = createMemo(async () => { await null; return s(); });";
    let module = |body: &str, app: &str| {
        format!(
            "{AWAIT_PRELUDE}function Data(props) {{\n  {LOCAL}\n  {body}\n}}\nexport const App = {app};"
        )
    };
    let direct = "() => <Data />";
    let reported = [
        (format!("{MEMO}\n  return <p>{WRITER}{{m()}}</p>;"), direct),
        (format!("{MEMO}\n  return <div><span onClick={{() => setS(2)}}>x</span><b>{{m()}}</b></div>;"), direct),
        ("const m = createMemo(async () => { await null; return 'm:' + s(); });\n  return <p>WRITER{m()}</p>;".replace("WRITER", WRITER), direct),
        ("const m = createMemo(async () => { await null; return `m:${s()}`; });\n  return <p>WRITER{m()}</p>;".replace("WRITER", WRITER), direct),
        (format!("{MEMO}\n  return <p>{WRITER}{{m()}}</p>;"), "function () { return <Data />; }"),
    ];
    for (body, app) in &reported {
        let source = module(body, app);
        assert_eq!(after_await(&source), ["s()"], "{source}");
    }
    let silent = [
        // Shape 2: the writer created, never mounted.
        (format!("{MEMO}\n  const unused = {WRITER};\n  return <p>{{m()}}</p>;"), direct),
        // Shape 4: the memo never read, or read once.
        (format!("{MEMO}\n  return <p>{WRITER}</p>;"), direct),
        (format!("{MEMO}\n  const once = m();\n  return <p>{WRITER}{{once}}</p>;"), direct),
        // An effect that reads the memo: its effect half is not proven to complete (M6 P2: a
        // throw there disposes of the owner), nor to observe anything.
        (format!("{MEMO}\n  createEffect(() => m(), () => {{}});\n  return {WRITER};"), direct),
        (format!("{MEMO}\n  createEffect(() => m(), (v) => {{ console.log('read ' + v); }});\n  return {WRITER};"), direct),
        // An async effect's compute: its effect half is not proven to observe (#246).
        ("createEffect(async () => { await null; return s(); }, (v) => console.log(v));\n  return WRITER;".replace("WRITER", WRITER), direct),
        // Shape 5: the writer disabled, inert, hidden, a submit button, in a form.
        (format!("{MEMO}\n  return <p><button disabled onClick={{() => setS(2)}} />{{m()}}</p>;"), direct),
        (format!("{MEMO}\n  return <p><div inert><button onClick={{() => setS(2)}} /></div>{{m()}}</p>;"), direct),
        (format!("{MEMO}\n  return <p><button hidden onClick={{() => setS(2)}} />{{m()}}</p>;"), direct),
        (format!("{MEMO}\n  return <p><button type=\"submit\" onClick={{() => setS(2)}} />{{m()}}</p>;"), direct),
        (format!("{MEMO}\n  return <form><button onClick={{() => setS(2)}} />{{m()}}</form>;"), direct),
        // Shape 6: a `ref` (a capture listener may stop the click), a spread.
        (format!("{MEMO}\n  return <p ref={{(el) => el.addEventListener('click', (e) => e.stopImmediatePropagation(), true)}}>{WRITER}{{m()}}</p>;"), direct),
        (format!("{MEMO}\n  return <p {{...props}}>{WRITER}{{m()}}</p>;"), direct),
        // Shape 7: the same value both ways, or a value not proven to change with the read.
        ("const m = createMemo(async () => { await null; return s() ? 'x' : 'x'; });\n  return <p>WRITER{m()}</p>;".replace("WRITER", WRITER), direct),
        ("const m = createMemo(async () => { await null; return s() + 1; });\n  return <p>WRITER{m()}</p>;".replace("WRITER", WRITER), direct),
        ("const m = createMemo(async () => { await null; if (true) return s(); return 1; });\n  return <p>WRITER{m()}</p>;".replace("WRITER", WRITER), direct),
        // A write of another type: `1` and `\"1\"` print the same.
        (format!("{MEMO}\n  return <p><button onClick={{() => setS('1')}} />{{m()}}</p>;"), direct),
        // F1's order: the writer after the read (the read's insert is not proven to complete).
        (format!("{MEMO}\n  return <p>{{m()}}{WRITER}</p>;"), direct),
        // The writer or the read in a component's children, or behind a condition.
        (format!("{MEMO}\n  return <p><Show when={{true}}>{WRITER}</Show>{{m()}}</p>;"), direct),
        (format!("{MEMO}\n  return <p>{WRITER}{{props.on && m()}}</p>;"), direct),
        // The component not kept mounted: rendered under a wrapper or a condition, not exported
        // nor rendered as an export's whole JSX, its JSX not returned last.
        (format!("{MEMO}\n  return <p>{WRITER}{{m()}}</p>;"), "() => <main><Data /></main>"),
        (format!("{MEMO}\n  return <p>{WRITER}{{m()}}</p>;"), "() => <Show when={k()}><Data /></Show>"),
        (format!("{MEMO}\n  return <p>{WRITER}{{m()}}</p>;"), "() => <p />; const x = <Data />"),
        (format!("{MEMO}\n  if (props.x) return null;\n  return <p>{WRITER}{{m()}}</p>;"), direct),
    ];
    for (body, app) in &silent {
        let source = format!("import {{ Show }} from 'solid-js';\n{}", module(body, app));
        assert_eq!(after_await(&source), Vec::<String>::new(), "{source}");
    }
}

/// #246 review: a boolean returned whole renders nothing; a click handler reaches the setter
/// only as the call it runs first (no branch, no `try`, no earlier call, no generator, not in
/// another call's arguments); a second `onClick` replaces the first; a read under `hidden` or
/// an inline `style` may show nothing; a statement between the `await` and the `return` may
/// reject; a memo given options may keep its value (`equals`). Runtime twins:
/// `solid_equiv/tests/stale_captures.rs`'s `#246 review` rows.
#[test]
fn reads_after_await_never_stale_review() {
    let module = |initial: &str, ret: &str, options: &str, template: &str| {
        format!(
            "import {{ createSignal, createMemo }} from 'solid-js';\nconst allow = () => true;\nconst guard = (ok) => {{ if (!ok) throw 0; }};\nconst fail = async () => {{ throw 0; }};\nexport function App() {{\n  const [s, setS] = createSignal({initial});\n  const m = createMemo(async () => {{ await null; {ret} }}{options});\n  return {template};\n}}"
        )
    };
    let reported = [
        module(
            "false",
            "return `m:${s()}`;",
            "",
            "<p><button onClick={() => setS(true)} />{m()}</p>",
        ),
        module(
            "false",
            "return 'm:' + s();",
            "",
            "<p><button onClick={() => setS(true)} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={() => { setS(2); allow(); }} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={async () => { setS(2); await null; }} />{m()}</p>",
        ),
        // Review (opus-232): a content property empties the element's children, not the
        // element: the button still shows, and a click on it writes `s`.
        module(
            "1",
            "return s();",
            "",
            "<p><button textContent=\"Go\" onClick={() => setS(2)} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={function () { setS(2); }} />{m()}</p>",
        ),
        module(
            "'a'",
            "return s();",
            "",
            "<p><button onClick={() => (setS('b'))} />{m()}</p>",
        ),
    ];
    for source in &reported {
        assert_eq!(after_await(source), ["s()"], "{source}");
    }
    let silent = [
        module(
            "false",
            "return s();",
            "",
            "<p><button onClick={() => setS(true)} />{m()}</p>",
        ),
        module(
            "true",
            "return (s());",
            "",
            "<p><button onClick={() => setS(false)} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={() => { if (false) setS(2); }} /><button disabled onClick={() => setS(3)} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={() => { if (!allow()) setS(2); }} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={() => allow() && setS(2)} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={() => { try { guard(false); setS(2); } catch {} }} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={() => { guard(false); setS(2); }} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={() => { return; setS(2); }} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={async () => { await null; setS(2); }} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={() => () => setS(2)} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={function* () { setS(2); }} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={() => [0].forEach(() => 0, setS(2))} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={() => setS(2)} onClick={undefined} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button onClick={() => setS(2)} onclick={undefined} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<p><button style={{ display: 'none' }} onClick={() => setS(2)} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<div><button onClick={() => setS(2)} /><span hidden>{m()}</span></div>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<div><button onClick={() => setS(2)} /><span style={{ display: 'none' }}>{m()}</span></div>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<div><button onClick={() => setS(2)} /><span textContent=\"x\">{m()}</span></div>",
        ),
        module(
            "1",
            "return s();",
            "",
            "<div innerHTML=\"x\"><button onClick={() => setS(2)} /><span>{m()}</span></div>",
        ),
        module(
            "1",
            "await fail(); return s();",
            "",
            "<p><button onClick={() => setS(2)} />{m()}</p>",
        ),
        module(
            "1",
            "const x = 1; return s();",
            "",
            "<p><button onClick={() => setS(2)} />{m()}</p>",
        ),
        module(
            "1",
            "return s();",
            ", { equals: () => true }",
            "<p><button onClick={() => setS(2)} />{m()}</p>",
        ),
    ];
    for source in &silent {
        assert_eq!(after_await(source), Vec::<String>::new(), "{source}");
    }
}

/// Main's walk of the code before the `await` stops at 256 nodes (silent past it), which the
/// effects oracle alone would not (round 5: C5's gain, for a later change); under it, code that
/// runs nothing is reported, and a step that may run the module's code silences the computation.
#[test]
fn reads_after_await_past_a_long_prefix() {
    for (count, last, reported) in [
        (400, "", Vec::new()),
        (100, "", vec!["s()"]),
        (100, "mm()", Vec::new()),
    ] {
        let zeros = "0, ".repeat(count);
        let source = format!(
            "{AWAIT_PRELUDE}export function Data(props) {{\n  {LOCAL}\n  const m = createMemo(async () => {{ const a = [{zeros}{last}]; await null; return s(); }});\n  return <p>{WRITER}{{m()}}</p>;\n}}\nexport const App = () => <Data />;"
        );
        assert_eq!(after_await(&source), reported, "{count} {last}");
    }
}

/// Research 2.2: a read after an `await` of an accessor whose source is not shown to change
/// (`Changes::NotShown`: an optimistic signal, a derived one with no setter use) or proven never
/// to (`Changes::Never`: setterless) is silent, as on `main`: the silence is of that read
/// alone, and a changing read beside it is still reported.
#[test]
fn reads_after_await_of_sources_not_shown_to_change() {
    let source = "import { createSignal, createOptimistic, createMemo } from 'solid-js';
export function Data() {
  const [s, setS] = createSignal(1);
  const [never] = createSignal(1);
  const [unused, setUnused] = createSignal(1);
  const [hopeful, setHopeful] = createOptimistic(1);
  const [derived, setDerived] = createSignal(() => 1);
  const data = createMemo(async () => {
    await null;
    return never() + unused() + hopeful() + derived() + s();
  });
  return <p onClick={() => { setS(2); setHopeful(2); setDerived(2); }}>{data()}</p>;
}
export const App = () => <Data />;";
    // #246 shape 7: a sum is not proven to change with `s()` (silent); returned alone, it is.
    assert_eq!(after_await(source), Vec::<String>::new());
    // Returned alone, with nothing F1 does not prove before the memo (an optimistic or a
    // derived signal's creation), and the handler on a `button` beside the read (M6 P1 does not
    // vouch for one on the read's own element): reported.
    let alone = "import { createSignal, createMemo } from 'solid-js';
export function Data() {
  const [s, setS] = createSignal(1);
  const [never] = createSignal(1);
  const data = createMemo(async () => {
    await null;
    return s();
  });
  return <p><button onClick={() => setS(2)} />{data()}</p>;
}
export const App = () => <Data />;";
    assert_eq!(after_await(alone), ["s()"]);
    // #246 review: a statement between the `await` and the `return` other than a local
    // signal's read (`never` has no setter: not one the check reads) may throw: silent.
    let between = alone.replace(
        "await null;\n    return",
        "await null;\n    never();\n    return",
    );
    assert_ne!(between, alone);
    assert_eq!(after_await(&between), Vec::<String>::new());
    let read = alone.replace(
        "await null;\n    return",
        "await null;\n    s();\n    return",
    );
    assert_ne!(read, alone);
    // A local signal's read there cannot throw: the returned read stays reported (alone).
    assert_eq!(after_await(&read), ["s()"]);
    for silent in ["never()", "unused()", "hopeful()", "derived()"] {
        let read = source.replace(
            "return never() + unused() + hopeful() + derived() + s();",
            &format!("return {silent};"),
        );
        assert_eq!(after_await(&read), Vec::<String>::new(), "{silent}");
    }
}

/// Fact M1 (#246 shapes 1 and 3): a read after an `await` of a signal no write of which can
/// change it is silent: the only writer is under a literal `<Show when={false}>` (D1), or after
/// a call of a helper that always throws (D2), so the computation never sees a stale value.
/// Each twin, one token apart, keeps the report. Shapes 4 (a memo never read) and 7 (`l() ?
/// "x" : "x"`) are not M1's (the write runs and changes the signal); `stale_shows` and
/// `returned_read` silence them (`reads_after_await_never_stale`).
#[test]
fn reads_after_await_of_signals_no_write_changes() {
    let memo = "const m = createMemo(async () => { await null; return s(); });";
    for (prefix, body, reported) in [
        (
            "",
            "return <p><Show when={false}>WRITER</Show>{m()}</p>;",
            false,
        ),
        // A component's children (even Solid's `<Show when={true}>`) are not walked (#246).
        (
            "",
            "return <p><Show when={true}>WRITER</Show>{m()}</p>;",
            false,
        ),
        ("", "return <p>WRITER{m()}</p>;", true),
        (
            "function boom() { throw new Error(); }",
            "boom();\n  return <p>WRITER{m()}</p>;",
            false,
        ),
        (
            "function boom() { throw new Error(); }",
            "boom;\n  return <p>WRITER{m()}</p>;",
            true,
        ),
        // Shape 7: the write changes the signal; what the memo computes of it does not.
        (
            "",
            "const n = createMemo(async () => { await null; return s() ? 'x' : 'x'; });\n  return <p>WRITER{n()}</p>;",
            false,
        ),
    ] {
        let body = body.replace("WRITER", WRITER);
        let source = format!(
            "{AWAIT_PRELUDE}import {{ Show }} from 'solid-js';\n{prefix}\nexport function Data(props) {{\n  {LOCAL}\n  {memo}\n  {body}\n}}\nexport const App = () => <Data />;"
        );
        assert_eq!(!after_await(&source).is_empty(), reported, "{source}");
    }
}

/// A computation the module can run again by hand is silent (sol round 2): Solid's `refresh`
/// under another name, a namespace of a Solid module, a boundary's reset passed down as a prop;
/// the same module without them is reported.
#[test]
fn reads_after_await_rerun_by_hand_not_reported() {
    let body = format!(
        "{LOCAL}\n  const m = createMemo(async () => {{ await null; return s(); }});\n  return <p>{WRITER}{{m()}}</p>;"
    );
    for imports in [
        "import { refresh as again } from 'solid-js';",
        "import * as solid from 'solid-js';",
        "import { Errored } from 'solid-js';\nfunction Retry(p) { return <button onClick={() => p.reset()} />; }\nexport const Guard = () => <Errored fallback={(e, reset) => <Retry reset={reset} />}><Data /></Errored>;",
    ] {
        let source = format!(
            "{AWAIT_PRELUDE}{imports}\nexport function Data(props) {{\n  {body}\n}}\nexport const App = () => <Data />;"
        );
        assert_eq!(after_await(&source), Vec::<String>::new(), "{imports}");
    }
    let source = format!(
        "{AWAIT_PRELUDE}export function Data(props) {{\n  {body}\n}}\nexport const App = () => <Data />;"
    );
    assert_eq!(after_await(&source), ["s()"]);
}

#[test]
fn reads_after_await_not_reported() {
    let silent = [
        // Read before the `await` too, by name: tracked there.
        "const m = createMemo(async () => { const a = s(); await null; return a + s(); });",
        "const m = createMemo(async () => { await fetch(props.url); return props.suffix; });",
        "const m = createMemo(async () => { await new Promise((r) => setTimeout(r, s())); return s(); });",
        // Before the `await`, or in the awaited statement.
        "const m = createMemo(async () => { const a = s(); await null; return a; });",
        "const m = createMemo(async () => { const r = await load(s()); return r; });",
        // An `await` not every run evaluates first, or in an expression: not followed.
        "const m = createMemo(async () => { if (props.x) await null; return s(); });",
        "const m = createMemo(async () => { try { await null; } catch {} return s(); });",
        "const m = createMemo(async () => (await null, s()));",
        "const m = createMemo(async () => { const a = await null, b = s(); return b; });",
        // Not the computation's own code: a callback, JSX, a nested function.
        "const m = createMemo(async () => { await null; return [1].map(() => s()); });",
        "const m = createMemo(async () => { await null; return () => props.p; });",
        "const m = createMemo(async () => { await null; return <b>{props.p}</b>; });",
        // Written, not read; a method of the props (a handler); an unchanging source; a store
        // path nothing writes.
        "const m = createMemo(async () => { await null; props.onDone(); return k() + st.w; });",
        "const m = createMemo(async () => { await null; props.p = 1; delete props.q; return 1; });",
        // Not a computation: no tracking to lose.
        "const run = async () => { await null; return s() + props.p; };",
        "createEffect(async () => { await null; return s(); });",
        "const m = createMemo(async function* () { await null; yield s(); });",
        "const r = untrack(async () => { await null; return s(); });",
        // A function given by name: not followed.
        "const f = async () => { await null; return s(); }; const m = createMemo(f);",
        // Read before the `await` under another name (opus-pr12 B1): Solid tracks the source,
        // so the memo runs again. Through a derived function, an alias, a helper, a memo, a
        // props object `merge` derives.
        "const url = () => 'u' + props.p; const m = createMemo(async () => { const r = await Promise.resolve(url()); return r + props.p; });",
        "const q = st; const m = createMemo(async () => { const a = q.v; await null; return a + st.v; });",
        "const q = props; const m = createMemo(async () => { const a = q.p; await null; return a + props.p; });",
        "let q = props; const m = createMemo(async () => { const a = q.p; await null; return a + props.p; });",
        "const q = props, r = q; const m = createMemo(async () => { const a = r.p; await null; return a + props.p; });",
        "const get = s; const m = createMemo(async () => { const a = get(); await null; return a + s(); });",
        "const m = createMemo(async () => { const a = readS(); await null; return a + s(); });",
        "const m = createMemo(async () => { const r = await Promise.resolve(mm()); return r + s(); });",
        "const o = merge(props, { x: 1 }); const m = createMemo(async () => { const a = o.p; await null; return a + props.p; });",
        // Any call of the module's code: a method of a local object, `new` of a local class, a
        // tag, a call inside a callback written before it.
        "const api = { get: () => s() }; const m = createMemo(async () => { await api.get(); return s(); });",
        "class Load { constructor() { this.v = s(); } } const m = createMemo(async () => { await new Load(); return s(); });",
        "const tag = () => s(); const m = createMemo(async () => { await tag`x`; return s(); });",
        "const m = createMemo(async () => { await Promise.resolve().then(() => readS()); return s(); });",
        // A member of a binding the module declares: it may be a getter that reads any source.
        "const o = { get v() { return s(); } }; const m = createMemo(async () => { const a = o.v; await null; return a + s(); });",
        "const m = createMemo(async () => { const a = theme.x; await null; return props.p + st.v + mm(); });",
        // Code the module does not see runs before the `await` (an import's call, a global's
        // member), and the source escaped: what it was handed may read it there (L5).
        "register(() => props.key); const m = createMemo(async () => { const url = await load(); return url + props.key; });",
        "register(s); const m = createMemo(async () => { await load(); return s(); });",
        "register(st); const m = createMemo(async () => { await api.load(); return st.v; });",
        "const url = () => props.key; register(url); const m = createMemo(async () => { await load(); return props.key; });",
        "register(() => readS()); const m = createMemo(async () => { await load(); return s(); });",
        "register({ get v() { return mm(); } }); const m = createMemo(async () => { await load(); return mm(); });",
        "const el = <Child v={s()} />; const m = createMemo(async () => { await load(); return s(); });",
        "const m = createMemo(async () => { await fetch(location.href); return s(); }); register(m, s);",
        "const Child = (p) => { register(() => p.v); return <i />; }; const el = <Child v={s()} />; const m = createMemo(async () => { await load(); return s(); });",
        // A store's member handed out may be a nested proxy (opus-pr12-escaped F1): directly, or
        // through a local component's props that pass it on.
        "register(st.list); const m = createMemo(async () => { await load(); return 'n' + st.v; });",
        "const Pass = (p) => { register(p.list); return <i />; }; const el = <Pass list={st.list} />; const m = createMemo(async () => { await load(); return 'n' + st.v; });",
        // What the effects oracle stops at before the `await` (CheckCx::effects): a step it
        // does not prove runs no code of the module's. A conversion (`+`, a template's
        // substitution, a computed key) may run a `valueOf` the module wrote.
        "const m = createMemo(async () => { await fetch(location.href + location.hash); return s(); });",
        "const m = createMemo(async () => { await fetch(`/api/${k()}`); return s(); });",
        // A store's member, a prop: a store's getter, or the getter a render site wrote, may
        // read any source.
        "const m = createMemo(async () => { const a = st.w; await null; return a + s(); });",
        "const m = createMemo(async () => { await fetch(props.url); return s(); });",
        // A derived or optimistic signal's accessor runs its own function; a memo's.
        "const [d] = createSignal(() => s()); const m = createMemo(async () => { const a = d(); await null; return a + s(); });",
        "const [o] = createOptimistic(() => s()); const m = createMemo(async () => { const a = o(); await null; return a + s(); });",
        // A callee that is no name; JSX; a class; a loop; `try`; a branch the modes do not
        // fold.
        "const m = createMemo(async () => { await (load || api.load)(); return s(); });",
        "const m = createMemo(async () => { const el = <b />; await null; return s(); });",
        "const m = createMemo(async () => { class C {} await null; return s(); });",
        "const m = createMemo(async () => { for (;;) break; await null; return s(); });",
        "const m = createMemo(async () => { try { k(); } finally {} await null; return s(); });",
        "const m = createMemo(async () => { if (props.x) k(); await null; return s(); });",
        // An `await` of a value the module made: resolving it reads its `then` (or a promise's
        // `constructor`), a getter the module may have written; of an accessor's value.
        "const t = { get then() { s(); return undefined; } }; const m = createMemo(async () => { await t; return s(); });",
        "const m = createMemo(async () => { await k(); return s(); });",
        // A hoisted function called before the `await` (declared after it); a parameter
        // list with a default, which runs in the tracked part on some runs only.
        "const m = createMemo(async () => { read(); await null; return s(); function read() { s(); } });",
        "const m = createMemo(async (v = s()) => { await null; return v + s(); });",
        "const m = createMemo(async ({ v }) => { await null; return v + s(); });",
        // A source read before the `await` (an accessor called, or code the module does not
        // see run), and after it a read that may be computed from that source: a memo's, a
        // prop's (its render site's getter), a store's member. The computation tracks that
        // source, so it runs again when the read changes with it (F1, F2, F4).
        "const m = createMemo(async () => { const a = s(); await null; return a + mm(); });",
        "const m = createMemo(async () => { const a = s(); await null; return a + props.p; });",
        "const m = createMemo(async () => { await Promise.resolve(String(s())); return mm(); });",
        "const m = createMemo(async () => { await fetch(String(k())); return `${st.v}`; });",
        "const m = createMemo(async () => { await load(k()); return props.p; });",
        "fetch(props.url); const m = createMemo(async () => { await load(); return props.p; });",
        "const Use = (p) => <i>{'n' + p.list.length}</i>; const el = <Use list={st.list} />; const m = createMemo(async () => { await load(); return 'n' + st.v; });",
        "register(readS); const m = createMemo(async () => { await api.load(readS); return mm(); });",
        // A memo created and read in place before the `await` (the review's blocker): the
        // memo's function reads the signal, and reading the memo tracks it. Through a call's
        // value in any spelling, or handed to code the module does not see.
        "const m = createMemo(async () => { createMemo(() => s())(); await null; return 'm:' + s(); });",
        "const m = createMemo(async () => { createMemo(() => s()).call(); await null; return 'm:' + s(); });",
        "const m = createMemo(async () => { (0, createMemo(() => s()))(); await null; return 'm:' + s(); });",
        "const m = createMemo(async () => { (() => createMemo(() => s())())(); await null; return 'm:' + s(); });",
        "const m = createMemo(async () => { api.peek(createMemo(() => s())); await null; return 'm:' + s(); });",
        "const m = createMemo(async () => { createRoot(() => s()); await null; return 'm:' + s(); });",
        "const m = createMemo(async () => { load()(); await null; return 'm:' + s(); });",
        "const m = createMemo(async () => { createMemo(() => s())?.(); await null; return 'm:' + s(); });",
        "const m = createMemo(async () => { createMemo(() => s())`x`; await null; return 'm:' + s(); });",
        "const m = createMemo(async () => { api.peek?.(createMemo(() => s())); await null; return 'm:' + s(); });",
        // The self-review's aliases: a props alias, a store alias, a memo alias read after a
        // source read before; a read under `untrack` before a prop read.
        "const q = props; const m = createMemo(async () => { const a = s(); await null; return a + q.p; });",
        "const q = st; const m = createMemo(async () => { const a = s(); await null; return a + q.v; });",
        "const al = mm; const m = createMemo(async () => { const a = s(); await null; return a + al(); });",
        "const m = createMemo(async () => { untrack(() => s()); await null; return 'm:' + props.p; });",
        // A memo over the signal that code the module does not see may read (F7): its binding
        // handed out, a memo made in place and handed out, a memo made in a function handed
        // out, a memo a memo reads, a memo a component's props read; through a helper.
        "const m = createMemo(async () => { api.peek(mm); await null; return 'm:' + s(); });",
        "register(mm); const m = createMemo(async () => { await load(); return 'm:' + s(); });",
        "register(createMemo(() => s())); const m = createMemo(async () => { await load(); return 'm:' + s(); });",
        "register(() => createMemo(() => s())()); const m = createMemo(async () => { await load(); return 'm:' + s(); });",
        "const top = createMemo(() => mm() + 1); register(top); const m = createMemo(async () => { await load(); return 'm:' + s(); });",
        "const via = createMemo(() => readS()); register(via); const m = createMemo(async () => { await load(); return 'm:' + s(); });",
        "const Child = (p) => { const c = createMemo(() => p.v); register(c); return <i />; }; const el = <Child v={s()} />; const m = createMemo(async () => { await load(); return 'm:' + s(); });",
        // Anything before the `await` that may read a tracked source silences the computation
        // (sol round 2): a source read there may be written with the one read after it, and
        // code the module does not see may read one. A signal's call, an import's or a
        // global's call, member or awaited value, a read under `runWithOwner`.
        "const m = createMemo(async () => { const a = k(); await null; return a + s(); });",
        "const el = <button onClick={() => log(s())} />; const m = createMemo(async () => { await load(); return s(); });",
        "const el = <p>{() => s()}</p>; const m = createMemo(async () => { await load(); return s(); });",
        "const [t, setT] = createSignal(1); log(t()); setT(2); const m = createMemo(async () => { await load(); return t(); });",
        "const Child = (p) => <i>{p.v}</i>; const el = <Child v={s()} />; const m = createMemo(async () => { await load(); return s(); });",
        "const m = createMemo(async () => { const c = config; await load(c); return s(); });",
        "const m = createMemo(async () => { runWithOwner(null, () => s()); await null; return s(); });",
        "const m = createMemo(async () => { await globalThis.ready; return s(); });",
        "const m = createMemo(async () => { await config?.load?.(); return s(); });",
        // Not reached in the client build: after an unconditional `return`, in a branch the
        // mode facts rule out, in one they do not decide (sol round 2).
        "const m = createMemo(async () => { await null; return 'OLD'; s(); });",
        "const m = createMemo(async () => { await null; if (false) s(); return 'OLD'; });",
        "const m = createMemo(async () => { const a = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]; await null; return 'OLD'; s(); });",
        "const m = createMemo(async () => { await null; if (k()) return s(); return 'OLD'; });",
        // A computation the module can run again by hand (sol round 2): `refresh` imported
        // under any name, an `Errored` boundary (imported, or the compiler's built-in), a Solid
        // namespace; the memo handed out, or kept by no binding.
        "const m = createMemo(async () => { await null; return s(); }); const el = <Errored fallback={(e, reset) => <Retry onRetry={reset} />}><p>{m()}</p></Errored>;",
        "const m = createMemo(async () => { await null; return s(); }); const el = <Errored fallback='x'><p>{m()}</p></Errored>;",
        "const m = createMemo(async () => { await null; return s(); }); register(m);",
        "register(createMemo(async () => { await null; return s(); }));",
        // Not a signal's read (round 4): a memo's, a prop's, a store's member.
        "const m = createMemo(async () => { const q = props; await null; return mm(); });",
        "const m = createMemo(async () => { const q = props; await null; return props.p; });",
        "const m = createMemo(async () => { await null; return st.v; });",
        // Main's walk of the code before the `await` (round 5): a function created there that
        // names the signal, calls the module's code or reads a member of a binding it declares,
        // even uncalled. Each is stale at run time (stale_captures), and reported once the
        // effects oracle alone decides (C5's gains, for a later change).
        "const m = createMemo(async () => { const later = () => s(); await null; return s(); });",
        "const m = createMemo(async () => { function f() { return s(); } await null; return s(); });",
        "const m = createMemo(async () => { const g = () => readS(); await null; return s(); });",
        "const m = createMemo(async () => { const g = () => theme.x; await null; return s(); });",
    ];
    for body in silent {
        let source = format!(
            "{AWAIT_PRELUDE}import {{ untrack, merge, createOptimistic, createRoot }} from 'solid-js';\nimport {{ register, load, api }} from './api';\nconst readS = () => s();\nconst theme = {{ x: 1 }};\nexport function Data(props) {{\n  {LOCAL}\n  {body}\n  return {WRITER};\n}}\nexport const App = () => <Data />;"
        );
        assert_eq!(after_await(&source), Vec::<String>::new(), "{body}");
    }
    // Nothing tracked read before the `await`: reported.
    let reported = [
        (
            "const m = createMemo(async () => { await null; return s(); });",
            "s()",
        ),
        // A binding only named before the `await` (the props).
        (
            "const m = createMemo(async () => { const q = props; await null; return s(); });",
            "s()",
        ),
    ];
    for (body, read) in reported {
        let source = format!(
            "{AWAIT_PRELUDE}import {{ runWithOwner }} from 'solid-js';\nimport {{ load, config }} from './load';\nexport function Data(props) {{\n  {LOCAL}\n  {body}\n  return <p>{WRITER}{{m()}}</p>;\n}}\nexport const App = () => <Data />;"
        );
        assert_eq!(after_await(&source), [read], "{body}");
    }
    // Not Solid's `createMemo`.
    let source = "const createMemo = (f) => f;\nconst [s] = [() => 1];\nexport const m = createMemo(async () => { await null; return s(); });";
    assert_eq!(after_await(source), Vec::<String>::new());
}

/// The writes kind's spans, in a `.jsx` file TypeScript does not check; each has no fix.
fn prop_writes(source: &str) -> Vec<String> {
    let full = format!("// @ts-nocheck\n{source}");
    unchecked(source)
        .iter()
        .filter(|diagnostic| {
            diagnostic
                .message
                .contains("Solid never sees a write to a prop")
        })
        .map(|diagnostic| {
            assert!(
                diagnostic.suggestions.is_empty(),
                "no fix: {}",
                diagnostic.message
            );
            full[diagnostic.span.start as usize..diagnostic.span.end as usize].to_owned()
        })
        .collect()
}

const WRITES_PRELUDE: &str = "import { createSignal, merge, omit, onCleanup } from 'solid-js';\nconst [s, setS] = createSignal('a');\n";

#[test]
fn writes_to_props_reported() {
    let source = format!(
        "{WRITES_PRELUDE}function Child(props) {{
  props.label = 'x';
  props.n++;
  --props.n;
  props.label ??= 'd';
  props['k'] += 1;
  (props as any).zz = 1;
  const m = merge({{ size: 1 }}, props);
  m.size = 2;
  const o = omit(props, 'n');
  o.label = 'y';
  const p = props;
  p.v = 1;
  onCleanup(() => {{ props.done = true; }});
  return <button onClick={{() => {{ props.clicked = s(); }}}}>{{props.label}}</button>;
}}
export const App = () => <Child label={{s()}} n={{1}} />;"
    );
    // `as any` only parses in TypeScript: check it apart.
    let source = source.replace("  (props as any).zz = 1;\n", "");
    assert_eq!(
        prop_writes(&source),
        [
            "props.label",
            "props.n",
            "props.n",
            "props.label",
            "props['k']",
            "m.size",
            "o.label",
            "p.v",
            "props.done",
            "props.clicked",
        ]
    );
    let full = format!("// @ts-nocheck\n{source}");
    let diagnostics = unchecked(&source);
    let first = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.message.contains("never sees a write"))
        .unwrap();
    assert_eq!(
        &full[first.span.start as usize..first.span.end as usize],
        "props.label"
    );
    assert_eq!(
        first.message,
        "`props.label` is written, but Solid never sees a write to a prop: a prop the parent passes as an expression is a getter without a setter, so the write throws a `TypeError` in strict code (every ES module); a `merge`/`omit` result or a spread may ignore it; and where it lands (a literal prop, a prop not passed), nothing that read the prop updates. Keep a value of the component's own in a signal (`createSignal(…)`), or give defaults with `merge`"
    );
    // TypeScript wrappers, in a TypeScript file TypeScript does not check.
    let source = format!(
        "// @ts-nocheck\n{WRITES_PRELUDE}function Child(props: any) {{ (props as any).zz = 1; (props!).y = 2; return <b />; }}\nexport const App = () => <Child />;"
    );
    let spans_of: Vec<_> = check(RULE, &source)
        .iter()
        .map(|d| source[d.span.start as usize..d.span.end as usize].to_owned())
        .collect();
    assert_eq!(spans_of, ["(props as any).zz", "(props!).y"]);
}

#[test]
fn writes_to_props_not_reported() {
    for body in [
        // Not a member of the props object itself; not an assignment or an update.
        "props.api.n = 1; props.items[0] = 2;",
        "delete props.x;",
        "[props.a] = [1]; ({ b: props.b } = { b: 2 });",
        "for (props.k in { a: 1 }) {} for (props.v of [1]) {}",
        // Reads, calls, a method's own writes.
        "props.onPick(1); props.list.push(1); const v = props.label;",
        // Other objects: a local, a copy, a shadowing parameter.
        "const local = {}; local.x = 1; const copy = { ...props }; copy.x = 1;",
        "const f = (props) => { props.x = 1; }; f({});",
    ] {
        let source = format!(
            "{WRITES_PRELUDE}function Child(props) {{\n  {body}\n  return <b>{{props.label}}</b>;\n}}\nexport const App = () => <Child label={{s()}} />;"
        );
        assert_eq!(prop_writes(&source), Vec::<String>::new(), "{body}");
    }
    for source in [
        // Not rendered: a function called with a plain object.
        "function Child(props) { props.x = 1; return <b />; }\nexport const v = Child({});",
        // The parameter reassigned: no longer the props it was given.
        "import { merge } from 'solid-js';\nfunction Child(props) { props = merge({ x: 1 }, props); props.x = 2; return <b />; }\nexport const App = () => <Child />;",
        // A destructured parameter: `no-destructure`'s.
        "function Child({ a }) { const o = { a }; o.a = 2; return <b />; }\nexport const App = () => <Child a={1} />;",
        // Server-only code.
        "\"use server\";\nfunction Child(props) { props.x = 1; return <b />; }\nexport const App = () => <Child />;",
    ] {
        assert_eq!(prop_writes(source), Vec::<String>::new(), "{source}");
    }
}

#[test]
fn writes_to_props_left_to_typescript_where_it_rejects_them() {
    use solid_check::types::{Answer, Ask};
    let source = "function Child(props: { label?: string }) { props.label = 'x'; return <b>{props.label}</b>; }\nexport const App = () => <Child label=\"a\" />;";
    // A checked file without a type layer: silent.
    assert!(check(RULE, source).is_empty());
    // TypeScript rejects it (`readonly`: TS2540): silent; accepts it: reported.
    let codes = |ask: Ask| {
        ask.rejected_codes()
            .is_some_and(|codes| codes.contains(2540))
    };
    let (diagnostics, _) = check_typed(RULE, source, |ask, token| {
        assert!(codes(ask), "{ask:?}");
        assert_eq!(token, "props.label");
        Answer::Yes
    });
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let (diagnostics, _) = check_typed(RULE, source, |_, _| Answer::No);
    assert_eq!(diagnostics.len(), 1);
    let (diagnostics, _) = check_typed(RULE, source, |_, _| Answer::Unknown);
    assert!(diagnostics.is_empty());
}

/// #109 (`solid_semantic::calls::FunctionUse`): a lowercase key rendered as `<rows.item />`, or
/// given to `<Dynamic component>`, is a component whose props may change. Rows and calls keep the
/// shape rule (opus-pr116 B1): a `<For>` row runs once, untracked, so its snapshot of a store
/// item is as stale as a component's.
#[test]
fn rendered_lowercase_keys_and_rows() {
    for source in [
        "const rows = { item: (props) => { const text = props.text; return <li>{text}</li>; } };\nexport function List(props) { return <ul><rows.item text={props.text} /></ul>; }",
        "import { Dynamic } from '@solidjs/web';\nconst icons = { close: (props) => { const size = props.size; return <svg width={size} />; } };\nexport function Button(props) { return <Dynamic component={icons.close} size={props.size} />; }",
        // B1f: a `<For>` row's snapshot.
        "import { For } from 'solid-js';\nconst Row = (item) => { const label = item.label; return <li>{label}</li>; };\nexport function List(props) { return <ul><For each={props.items}>{Row}</For></ul>; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// #146: which uses keep their fix is decided from one walk of the component and one summary
/// per binding: a use costs its depth, not the binding's other references (a snapshot read
/// `n` times, its tests and components among them).
#[test]
fn the_fix_conditions_are_linear_in_the_uses() {
    use solid_kernel::SourceType;
    use support::scaling::assert_linear;
    for (what, guarded, make) in [
        (
            "tested and handed to components",
            true,
            (|n: usize| -> String {
                let uses: String = (0..n).map(|_| "{t && <Box a={t}>{t}</Box>}").collect();
                format!(
                    "export function C(props) {{ const t = props.text; return <b>{uses}</b>; }}"
                )
            }) as fn(usize) -> String,
        ),
        ("shown in native elements", false, |n: usize| {
            let uses: String = (0..n).map(|_| "<i title={t}>{t}</i>").collect();
            format!("export function C(props) {{ const t = props.text; return <b>{uses}</b>; }}")
        }),
    ] {
        assert_linear(
            &format!("reactivity fixes, one snapshot {what}"),
            256,
            |n| (Analyzed::new(make(n), SourceType::tsx(), dom_options()), n),
            |(analyzed, _)| {
                let found = analyzed.run(RULE);
                assert!(!found.is_empty());
                assert_eq!(
                    found
                        .iter()
                        .all(|diagnostic| diagnostic.suggestions.is_empty()),
                    guarded,
                    "{what}"
                );
            },
        );
    }
}

/// #146 follow-up (CI's instruction gate, `check siblings/stale-nested-components@top`):
/// components nested `n` deep, each with a snapshot read later. Each component's fix
/// conditions walk that component only, never the ones written inside it, and a use's checks
/// do not cost the function depth.
#[test]
fn the_fix_conditions_are_linear_in_nested_components() {
    use solid_kernel::SourceType;
    use support::scaling::assert_linear;
    assert_linear(
        "reactivity fixes, nested components",
        12,
        |n| {
            let open: String = (0..n)
                .map(|i| format!("function C{i}(p) {{ const v = s();\n"))
                .collect();
            // Each component renders the one declared in it (one nothing renders never runs).
            let close: String = (0..n)
                .rev()
                .map(|i| {
                    let child = if i + 1 < n {
                        format!("<C{} />", i + 1)
                    } else {
                        String::new()
                    };
                    format!("return <button onClick={{() => v}}>{child}</button>; }}\n")
                })
                .collect();
            let source = format!(
                "import {{ createSignal }} from 'solid-js';\nconst [s, setS] = createSignal(0);\nsetS(1);\nexport {open}{close}"
            );
            (Analyzed::new(source, SourceType::tsx(), dom_options()), n)
        },
        |(analyzed, n)| {
            let found = analyzed.run(RULE);
            assert_eq!(found.len(), *n);
        },
    );
}

/// Audit 3 FP-5 (L6): a write the modes fact proves never runs in either build
/// (`CheckCx::reach`) is not reported; one that may run, or runs in one build, still is.
#[test]
fn dead_writes_to_props_not_reported() {
    let source = format!(
        "{WRITES_PRELUDE}const DEBUG = false;
function Child(props) {{
  if (false) props.a = 1;
  if (DEBUG) props.b = 1;
  if (!DEBUG && DEBUG) props.c++;
  0 && (props.d = 1);
  const f = () => {{ if (DEBUG) props.e = 1; }};
  function never() {{ props.f = 1; }}
  if (s()) {{ return <b />; }}
  return <p onClick={{f}}>{{props.label}}</p>;
  props.g = 1;
}}
export const App = () => <Child label={{s()}} />;"
    );
    assert_eq!(prop_writes(&source), Vec::<String>::new());
    // Each may run: a condition on runtime data, the environment (`isServer`: it runs on the
    // server), a two-valued constant whose values disagree (#149: never folded), a finalizer,
    // a callback.
    let source = format!(
        "import {{ isServer }} from '@solidjs/web';\n{WRITES_PRELUDE}const RANDOM = Math.random() > 2;
function Child(props) {{
  if (s() === 'x') props.a = 1;
  if (RANDOM) props.b = 1;
  if (isServer) props.c = 1;
  const ok = !props.user;
  if (ok) props.d = 1;
  const v = props.k ? 1 : 0;
  if (v) props.e = 1;
  queueMicrotask(() => {{ props.f = 1; }});
  try {{ return <p>{{props.label}}</p>; }} finally {{ props.g = 1; }}
}}
export const App = () => <Child label={{s()}} />;"
    );
    assert_eq!(
        prop_writes(&source),
        [
            "props.a", "props.b", "props.c", "props.d", "props.e", "props.f", "props.g"
        ]
    );
}

/// Round 4: only a signal created by a top-level statement of the same component's body before
/// the computation, the computation itself created by a top-level statement, the signal handed
/// to no one and written only by a native element's event handler with a literal other than its
/// initial value. Every other shape is silent; each reported twin above differs in that alone.
#[test]
fn reads_after_await_of_signals_not_local_not_reported() {
    let memo = "const m = createMemo(async () => { await null; return s(); });";
    // (top-level statements of `Data`'s body, the returned JSX), each silent.
    let silent: Vec<(String, String)> = [
        // A module-level signal, shared by two components (the prelude's `s`).
        ("", memo.to_owned(), "<p>{m()}</p>"),
        // Created after the computation (a TDZ binding when the memo first runs).
        ("", format!("{memo}\n  const [s, setS] = createSignal(1);"), WRITER),
        // `let`, options (a custom `equals`), a value not a primitive literal, a derived signal.
        ("", "let [s, setS] = createSignal(1);\n  const m = createMemo(async () => { await null; return s(); });".to_owned(), WRITER),
        ("", format!("const [s, setS] = createSignal(1, {{ equals: () => true }});\n  {memo}"), WRITER),
        ("", format!("const [s, setS] = createSignal(props.p);\n  {memo}"), WRITER),
        ("", format!("const [s, setS] = createSignal([1]);\n  {memo}"), WRITER),
        // Not a top-level statement: in an IIFE, a callback, another computation, a branch, a
        // JSX container, a nested function's body.
        ("", format!("{LOCAL}\n  (() => {{ {memo} }})();"), WRITER),
        ("", format!("{LOCAL}\n  [1].forEach(() => {{ {memo} }});"), WRITER),
        ("", format!("{LOCAL}\n  createMemo(() => {{ s(); {memo} return 1; }});"), WRITER),
        ("", format!("{LOCAL}\n  if (props.on) {{ {memo} }}"), WRITER),
        ("", LOCAL.to_owned(), "<b>{createMemo(async () => { await null; return s(); })()}<button onClick={() => setS(2)} /></b>"),
        ("", format!("{LOCAL}\n  function inner() {{ {memo} return m; }}\n  inner();"), WRITER),
        // The getter handed out: to an import, put in a context, captured by a function that
        // escapes.
        ("", format!("{LOCAL}\n  register(s);\n  {memo}"), WRITER),
        ("", format!("{LOCAL}\n  {memo}"), "<Ctx value={s}><button onClick={() => setS(2)} /></Ctx>"),
        ("", format!("{LOCAL}\n  register(() => s());\n  {memo}"), WRITER),
        // Passed as a local component's prop, as its value read in one, returned, aliased.
        ("const Child = (p) => <i>{p.v()}</i>;\n", format!("{LOCAL}\n  {memo}"), "<><Child v={s} /><button onClick={() => setS(2)} /></>"),
        ("const Child = (p) => <i>{p.v}</i>;\n", format!("{LOCAL}\n  {memo}"), "<><Child v={s()} /><button onClick={() => setS(2)} /></>"),
        ("", format!("{LOCAL}\n  const t = s;\n  {memo}"), WRITER),
        // The setter: passed up as a callback prop, through an arrow in a component's props,
        // handed to an import, called from a timer, an effect, the body, a nested callback, with
        // a function, a computed value, the initial literal; never called.
        ("const Child = (p) => <button onClick={() => p.onSet(2)} />;\n", format!("{LOCAL}\n  {memo}"), "<Child onSet={setS} />"),
        ("const Child = (p) => <button onClick={() => p.onSet(2)} />;\n", format!("{LOCAL}\n  {memo}"), "<Child onSet={(v) => setS(v)} />"),
        ("", format!("{LOCAL}\n  register(setS);\n  {memo}"), WRITER),
        ("", format!("{LOCAL}\n  {memo}\n  setTimeout(() => setS(2));"), "<p />"),
        ("", format!("{LOCAL}\n  {memo}\n  createEffect(() => 0, () => setS(2));"), "<p />"),
        ("", format!("{LOCAL}\n  {memo}\n  setS(2);"), "<p />"),
        ("", format!("{LOCAL}\n  {memo}"), "<button onClick={() => [1].forEach(() => setS(2))} />"),
        ("", format!("{LOCAL}\n  {memo}"), "<button onClick={() => setS((v) => v + 1)} />"),
        ("", format!("{LOCAL}\n  {memo}"), "<button onClick={() => setS(props.n)} />"),
        ("", format!("{LOCAL}\n  {memo}"), "<button onClick={() => setS(1)} />"),
        ("", format!("{LOCAL}\n  {memo}"), "<button onClick={() => { setS(2); setS(1); }} />"),
        ("", format!("{LOCAL}\n  {memo}"), "<p />"),
        // Its handler also called by the module's own code.
        ("", format!("{LOCAL}\n  const bump = () => setS(2);\n  bump();\n  {memo}"), "<button onClick={bump} />"),
    ]
    .into_iter()
    .map(|(declare, body, jsx)| (declare.to_owned(), format!("{body}\n  return {jsx};")))
    .collect();
    for (declare, body) in &silent {
        let source = format!(
            "{AWAIT_PRELUDE}import {{ register, Ctx }} from './api';\n{declare}export function Data(props) {{\n  {body}\n}}\nexport const Other = () => <i>{{s()}}</i>;\nexport const App = () => <Data />;"
        );
        assert_eq!(after_await(&source), Vec::<String>::new(), "{body}");
    }
    // Reported: the setter called by two handlers, a `function` handler (each shown, #246: the
    // memo in the template after the writer). The getter read in native JSX too
    // (`<p>{s()}…{m()}</p>`) is not an escape, but F1 does not prove its insert completes, so
    // the writer after it is not proven to get its handler (`reads_after_await_never_stale`).
    for (declare, body, jsx) in [
        (
            "",
            format!("{LOCAL}\n  {memo}"),
            "<p><button onClick={() => setS(2)} />{m()}</p>".to_owned(),
        ),
        (
            "",
            format!("{LOCAL}\n  {memo}"),
            "<p><button onClick={() => setS(2)} /><button onClick={() => { setS(3); }} />{m()}</p>"
                .to_owned(),
        ),
        (
            "",
            format!("{LOCAL}\n  {memo}"),
            "<p><button onClick={function () { setS(3); }} />{m()}</p>".to_owned(),
        ),
    ] {
        let source = format!(
            "{AWAIT_PRELUDE}{declare}export function Data(props) {{\n  {body}\n  return {jsx};\n}}\nexport const App = () => <Data />;"
        );
        assert_eq!(after_await(&source), ["s()"], "{body} {jsx}");
    }
}

/// Audit 3 FP-3 and FP-4: a direct call with an object literal of constants, a row callback
/// over a `const` array of such literals, a member tag of a `const` object, a spread of a
/// `const` object of constants: the props never change (`solid_semantic::prop_constancy`).
#[test]
fn constant_props_through_calls_rows_member_tags_and_spreads() {
    for source in [
        "function Card(props) { const title = props.title; return <h1>{title}</h1>; }\nexport default function App() { const node = Card({ title: 'static' }); return <div>{node}</div>; }",
        "const ROWS = [{ label: 'a' }, { label: 'b' }];\nfunction Row(item) { const label = item.label; return <li onClick={() => console.log(label)}>{label}</li>; }\nexport default function App() { return <ul>{ROWS.map(Row)}</ul>; }",
        "const icons = { Close: (p) => { const s = p.size; return <svg width={s} />; } };\nexport default function App() { return <div><icons.Close size={16} /></div>; }",
        "const shared = { t: 's' };\nfunction C(props) { const t = props.t; return <u>{t}</u>; }\nexport default function App() { return <><C {...shared} /><C {...{ t: 'lit' }} /></>; }",
        // An exported object's key: no proven render site renders `icons.Close` (an importer may
        // replace it), and a PascalCase key is no evidence of a component (#109).
        "export const icons = { Close: (p) => { const s = p.size; return <svg width={s} />; } };\nexport default function App() { return <div><icons.Close size={16} /></div>; }",
    ] {
        assert_none(RULE, source);
    }
    // The same with one value not proven, or the literal reachable by other code: reported.
    for source in [
        "import { createSignal } from 'solid-js';\nconst [v] = createSignal('a');\nfunction Card(props) { const title = props.title; return <h1>{title}</h1>; }\nexport default function App() { const node = Card({ title: 'static' }); return <div>{node}<Card title={v()} /></div>; }",
        "const ROWS = [{ label: 'a' }];\nfunction Row(item) { const label = item.label; return <li>{label}</li>; }\nexport default function App(p) { ROWS.push(p.row); return <ul>{ROWS.map(Row)}</ul>; }",
        "const ROWS = [{ label: 'a' }];\nfunction Row(item) { const label = item.label; return <li>{label}</li>; }\nexport default function App(p) { const r = ROWS[0]; r.label = p.x; return <ul>{ROWS.map(Row)}</ul>; }",
        "const icons = { Close: (p) => { const s = p.size; return <svg width={s} />; } };\nexport default function App(p) { return <div><icons.Close size={p.size} /></div>; }",
        "import { Dynamic } from '@solidjs/web';\nconst icons = { Close: (p) => { const s = p.size; return <svg width={s} />; } };\nexport default function App(p) { return <div><icons.Close size={16} /><Dynamic component={icons.Close} size={p.size} /></div>; }",
        "const shared = { t: 's' };\nfunction C(props) { const t = props.t; return <u>{t}</u>; }\nexport default function App(p) { shared.t = p.t; return <C {...shared} />; }",
        "const shared = { t: 's' };\nfunction C(props) { const t = props.t; return <u>{t}</u>; }\nfunction D(props) { props.t = 1; return <b />; }\nexport default function App() { return <><D {...shared} /><C {...shared} /></>; }",
        "export const shared = { t: 's' };\nfunction C(props) { const t = props.t; return <u>{t}</u>; }\nexport default function App() { return <C {...shared} />; }",
    ] {
        assert_eq!(check(RULE, source).len(), 1, "{source}");
    }
}

/// #162, #166 round 4: a snapshot of exactly one read of a plain signal nothing writes
/// (`Calls::never`, `Never::Inert`: its setter used only in a function nothing runs, or only ever given its
/// initial literal) holds the value the signal keeps: silent (runtime: `signal_writes`
/// `lone-snapshot-*`, equal). So does a snapshot every leaf of which never changes (#207,
/// `Slots::never`: literals beside it; it holds a primitive, so a conversion runs no code).
/// Anything that may change read beside it keeps `main`'s answer; so does a derived signal,
/// never narrowed (#166 round 3, 1).
#[test]
fn a_snapshot_of_a_lone_narrowed_read() {
    let render = |guard: &str, read: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\n{guard}\nconst x = {read};\nreturn <p>{{x}}</p>;\n}}"
        )
    };
    for guard in [
        "const [a, setA] = createSignal(0);\nfunction never() { setA(1); }",
        "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(0));",
        "const [a, setA] = createSignal(0);\nfunction C() { setA(1); return null; }",
    ] {
        for read in [
            "a()",
            "(a())",
            "a() as number",
            "a() + 0",
            "a() || 1",
            "`${a()}`",
        ] {
            assert_none(RULE, &render(guard, read));
        }
        for read in ["a() + b()", "b() || a()", "`${a()}${b()}`"] {
            let source = render(
                &format!("{guard}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));"),
                read,
            );
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
    for guard in [
        "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(1));",
        "const [a, setA] = createSignal(0);\nexport function C() { setA(1); return null; }",
        "const [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst [a, setA] = createSignal(() => b() + 1);\nfunction never() { setA(1); }",
    ] {
        let source = render(guard, "a()");
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// Research 2.2: the lone snapshot is silent only on a proof that the signal never changes
/// (`Calls::never`). A signal not shown to change (`Changes::NotShown`: an optimistic one, a
/// derived one with no setter use) is silent as a lone read (`main`'s answer) and silences no
/// signal read beside it that changes.
#[test]
fn only_a_proof_silences_a_lone_snapshot_and_not_shown_silences_no_sibling() {
    let render = |declaration: &str, read: &str| {
        format!(
            "import {{ createSignal, createOptimistic }} from 'solid-js';\nexport function App() {{\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\n{declaration}\nconst x = {read};\nreturn <p>{{x}}</p>;\n}}"
        )
    };
    let shown = "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(1));";
    let inert = "const [a, setA] = createSignal(0);\nfunction never() { setA(1); }";
    let setterless = "const [a] = createSignal(0);";
    let not_shown = [
        "const [a] = createOptimistic(0);",
        "const [a, setA] = createOptimistic(0);",
        "const [a] = createSignal(() => 0);",
    ];
    let source = render(shown, "a()");
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    for declaration in [inert, setterless].into_iter().chain(not_shown) {
        assert_none(RULE, &render(declaration, "a()"));
    }
    for declaration in [shown, inert, setterless].into_iter().chain(not_shown) {
        for read in ["a() + b()", "b() + a()"] {
            let source = render(declaration, read);
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
}

/// #166 B2: a snapshot beside a narrowed signal keeps `main`'s answer: `a() + m()`, where `a`
/// never changes, is reported, the changing memo `m` held (runtime: `solid_equiv`
/// `signal_writes`, `snap-*`, stale). Beside a setterless `a`, the first computed source
/// decides, as on `main` (`m() + a()` reported, `a() + m()` silent). A setterless signal holding a known literal decides the branch
/// it guards (`Calls::held`, #198) only for a prop there (the props premise): a memo there
/// grants nothing (`held-snap-cond`: silent, stale, a follow-up).
#[test]
fn a_snapshot_beside_a_narrowed_signal_keeps_main_s_answer() {
    let module = |guard: &str, read: &str| {
        format!(
            "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App() {{\n{guard}\nconst [b, setB] = createSignal(0);\nconst m = createMemo(() => b() * 2);\nsetTimeout(() => setB(1));\nconst x = {read};\nreturn <p>{{x}}</p>;\n}}"
        )
    };
    for guard in [
        "const [a, setA] = createSignal(0);\nfunction never() { setA(1); }",
        "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(0));",
    ] {
        for read in [
            "a() + m()",
            "m() + a()",
            "`${a()}${m()}`",
            "a() ? 1 : m()",
            "a() || m()",
        ] {
            let source = module(guard, read);
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
    let setterless = "const [a] = createSignal(0);";
    let source = module(setterless, "m() + a()");
    assert_eq!(check(RULE, &source).len(), 1, "{source}");
    // `main`'s policy, kept: the first computed source decides (`a() + m()` silent, stale: lost
    // recall; that `m` changes proves nothing of a value arithmetic may absorb).
    assert_none(RULE, &module(setterless, "a() + m()"));
    // A memo on the branch a held signal selects grants nothing (its change is `main`'s: a
    // write shown, which may run before the read): silent, stale (a follow-up).
    for read in [
        "a() ? m() : 1",
        "a() && m()",
        "a() ?? m()",
        "a() ? 1 : m()",
        "a() || m()",
    ] {
        assert_none(RULE, &module(setterless, read));
    }
}

/// #166 round 3, 3: a snapshot's branch keeps its live sibling read beside a narrowed signal:
/// `main`'s answer (runtime: `signal_writes` `snap-branch-*`, stale). Both setter variants.
#[test]
fn a_snapshot_branch_keeps_its_live_sibling_read() {
    for guard in [
        "const [a, setA] = createSignal(0);\nfunction never() { setA(1); }",
        "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(0));",
    ] {
        for read in ["a() + (hold() ? 0 : b())", "a() + (true && b())"] {
            let source = format!(
                "import {{ createSignal }} from 'solid-js';\nexport function App() {{\n{guard}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst [hold, setHold] = createSignal(0, {{}});\nconst x = {read};\nreturn <p>{{x}}</p>;\n}}"
            );
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
}

/// #166 round 3, 4 and 5: no report beyond `main`'s. A memo that subscribes to a narrowed
/// signal and holds a dead branch never changes (runtime: `signal_writes`
/// `memo-dead-branch-snap-*`, equal). A snapshot over a memo that never changes and one that
/// does keeps `main`'s first-pending answer: `m() + n()` silent (stale: lost recall), `n() +
/// m()` reported; and so `m() * n()` with `m` always `0` stays silent (equal).
#[test]
fn no_snapshot_report_beyond_main() {
    for guard in [
        "const [a, setA] = createSignal(0);\nfunction never() { setA(1); }",
        "const [a, setA] = createSignal(0);\nsetTimeout(() => setA(0));",
    ] {
        let source = format!(
            "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App() {{\n{guard}\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst m = createMemo(() => {{ a(); return false ? b() : 0; }});\nconst x = m();\nreturn <p>{{x}}</p>;\n}}"
        );
        assert_none(RULE, &source);
    }
    let source = "import { createSignal, createMemo } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst m = createMemo(() => 0);\nconst n = createMemo(() => b());\nconst x = m() + n();\nreturn <p>{x}</p>;\n}";
    assert_none(RULE, source);
    let reversed = source.replace("m() + n()", "n() + m()");
    assert_eq!(check(RULE, &reversed).len(), 1, "{reversed}");
    let source = "import { createSignal, createMemo } from 'solid-js';\nexport function App() {\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst m = createMemo(() => { b(); return 0; });\nconst n = createMemo(() => b());\nconst x = m() * n();\nreturn <p>{x}</p>;\n}";
    assert_none(RULE, source);
    assert_none(
        RULE,
        &source.replace("m() * n()", "m() + (n() > 5 ? 1 : 0)"),
    );
}

/// Research 2.9 (#198): a snapshot only because a held signal selects a branch
/// (`Snapshot::folded`, or the granted sources beside `main`'s) rests on a props member alone
/// (the props premise: `signal_writes` `held-snap-*`, stale). A signal's read is no source
/// there, whatever writes it (a timer's write may be cleared, reset, of the same value, or land
/// before the read: opus-29 rounds 2 and 3), and a call the type layer would be asked about
/// declines it (`rm-snap-*`, equal).
#[test]
fn a_snapshot_a_held_signal_folds_rests_on_a_changing_source() {
    let page = |local: &str, read: &str| {
        format!(
            "import {{ createSignal }} from 'solid-js';\nconst api = {{ f: () => 0 }};\nexport function App(props) {{\n{local}\nconst x = {read};\nreturn <p>{{x}}</p>;\n}}"
        )
    };
    for (local, read) in [
        ("const [a] = createSignal(1);", "a() && props.on"),
        ("const [a] = createSignal(false);", "a() || props.on"),
        ("const [a] = createSignal(true);", "a() ? props.on : 0"),
    ] {
        let source = page(local, read);
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
    for (local, read) in [
        // A timer's write: no proof the value read goes stale.
        (
            "const [a] = createSignal(1);\nconst [b, setB] = createSignal(2);\nsetTimeout(() => setB(3));",
            "a() && b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(0.0));",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(\"s\");\nconst [b, setB] = createSignal(\"s\");\nsetTimeout(() => setB('s'));",
            "a() && b()",
        ),
        (
            "const [b] = createSignal(2);\nconst [a, setA] = createSignal(1);\nfunction never() { setA(2); }",
            "b() && a()",
        ),
        (
            "const [a, setA] = createSignal(1);\nfunction never() { setA(2); }",
            "a() && api.f()",
        ),
        ("const [a] = createSignal(1);", "a() && api.f()"),
        // A timer cleared, a callback that writes the first value back.
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nconst t = setTimeout(() => setB(1));\nclearTimeout(t);",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetTimeout(() => { setB(1); setB(0); });",
            "a() || b()",
        ),
        // A write before the read, or in an IIFE: the value read is the last one.
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\nsetB(1);",
            "a() || b()",
        ),
        (
            "const [a] = createSignal(false);\nconst [b, setB] = createSignal(0);\n(() => setB(1))();",
            "a() || b()",
        ),
    ] {
        assert_none(RULE, &page(local, read));
    }
}

/// #166 round 2, 1: a hoisted declaration after `if (ready()) return …` runs from the
/// `return`: its snapshot is a snapshot (`signal_writes` `hoisted-snap`, stale).
#[test]
fn a_snapshot_in_a_hoisted_declaration_after_a_folded_return() {
    // The writer exported, not a timer in the body (the fix gate's first render runs the
    // timers, so a fix that makes the read live would differ there by design).
    let source = "import { createSignal } from 'solid-js';\nconst [n, setN] = createSignal(0);\nexport const bump = () => setN(1);\nexport function App() {\nconst [ready] = createSignal(true);\nif (ready()) return <Inner />;\nfunction Inner() {\nconst x = n();\nreturn <p>{x}</p>;\n}\nreturn null;\n}";
    assert_eq!(check(RULE, source).len(), 1, "{source}");
}

/// #166 round 2, 3: a source no writer is named for decides nothing: `a() ?? b()` stays
/// conditional, as on `main` (`a` holds `0`, `b` never runs: `signal_writes`
/// `snap-setterless-coalesce`, equal).
#[test]
fn a_source_no_writer_is_named_for_decides_no_snapshot_branch() {
    let source = "import { createSignal } from 'solid-js';\nexport function App() {\nconst [a] = createSignal(0, {});\nconst [b, setB] = createSignal(0);\nsetTimeout(() => setB(1));\nconst x = a() ?? b();\nreturn <p>{x}</p>;\n}";
    assert_none(RULE, source);
}

/// #207: a product that is `+0` whatever its sources hold is no snapshot of a changing value
/// (`Calls::range`): one operand always `+0` (a literal, a signal or a memo only ever `0`), the
/// other always a finite number at least `+0` (a signal only ever given such literals, a memo
/// returning one's read). Anything that may make it `NaN` (`0 * Infinity`), `-0` (`0 * -1`) or
/// another value keeps `main`'s report. Runtime: `signal_writes` `absorb-*` (equal), `keep-*`
/// (stale).
#[test]
fn a_product_absorbing_every_change_is_no_snapshot() {
    let page = |declarations: &str, init: &str| {
        format!(
            "import {{ createSignal, createMemo }} from 'solid-js';\nexport function App(props) {{\n{declarations}\nconst x = {init};\nreturn <p>{{x}}</p>;\n}}"
        )
    };
    let written = |values: &str| {
        format!("const [b, setB] = createSignal(1);\nsetTimeout(() => {{ {values} }});")
    };
    for (declarations, init) in [
        (written("setB(2);"), "0 * b()"),
        (written("setB(2);"), "b() * 0"),
        (written("setB(2);"), "(0) * (b() as number)"),
        (written("setB(0); setB(1e300);"), "0 * b()"),
        (written("setB(() => 3);"), "0.0 * b()"),
        (
            format!("{}\nconst [m] = createSignal(0);", written("setB(2);")),
            "b() * m()",
        ),
        (
            format!("{}\nconst [m] = createSignal(0);", written("setB(2);")),
            "m() * b()",
        ),
        (
            format!(
                "{}\nconst m = createMemo(() => 0);\nconst n = createMemo(() => b());",
                written("setB(2);")
            ),
            "n() * m()",
        ),
        (
            format!(
                "{}\nconst m = createMemo(() => 0);\nconst n = createMemo(() => b());",
                written("setB(2);")
            ),
            "m() * n()",
        ),
    ] {
        assert_none(RULE, &page(&declarations, init));
    }
    for (declarations, init) in [
        // A value that may be infinite, `NaN`, negative, not a number, or unknown.
        (written("setB(Infinity);"), "0 * b()"),
        (written("setB(1e999);"), "0 * b()"),
        (written("setB(NaN);"), "0 * b()"),
        (written("setB(-1);"), "0 * b()"),
        (written("setB(-0);"), "0 * b()"),
        (written("setB('3');"), "0 * b()"),
        (written("setB(null);"), "0 * b()"),
        (written("setB(1n);"), "0 * b()"),
        (written("setB(props.v);"), "0 * b()"),
        (written("setB((v) => v + 1);"), "0 * b()"),
        (written("setB();"), "0 * b()"),
        (written("setB(2, 3);"), "0 * b()"),
        (
            format!("{}\nregister(setB);", written("setB(2);")),
            "0 * b()",
        ),
        // Not a product that absorbs: another operator, a factor not always `0`, a sum inside.
        (written("setB(2);"), "0 + b()"),
        (written("setB(2);"), "1 * b()"),
        (written("setB(2);"), "0 / b()"),
        (written("setB(2);"), "0 * (b() + 1)"),
        (written("setB(2);"), "0 * b() + b()"),
        (
            format!(
                "{}\nconst [m, setM] = createSignal(0);\nsetTimeout(() => setM(1));",
                written("setB(2);")
            ),
            "b() * m()",
        ),
        // A memo the module does not know the values of: given options, `async`, a block, a sum.
        (
            format!(
                "{}\nconst m = createMemo(() => 0, {{ name: 'm' }});\nconst n = createMemo(() => b());",
                written("setB(2);")
            ),
            "n() * m()",
        ),
        (
            format!(
                "{}\nconst m = createMemo(() => 0);\nconst n = createMemo(() => b() + 1);",
                written("setB(2);")
            ),
            "n() * m()",
        ),
        (
            format!(
                "{}\nconst m = createMemo(() => {{ return 0; }});\nconst n = createMemo(() => b());",
                written("setB(2);")
            ),
            "n() * m()",
        ),
    ] {
        let source = page(&declarations, init);
        assert_eq!(check(RULE, &source).len(), 1, "{source}");
    }
}

/// #207 (review of #215, round 2): every signal a snapshot reads counts, however many. Three
/// to six signals whose setters only a function nothing calls uses, `const value = a() + b() +
/// c()`: silent (runtime: `signal_writes` `inert-snap-three-dormant`, equal), past the
/// evaluation's inline set too; any one of them written where it runs keeps the report.
#[test]
fn every_never_changing_signal_a_snapshot_reads_counts_however_many() {
    let render = |count: usize, changing: Option<usize>| {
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
            "import {{ createSignal }} from 'solid-js';\nexport function App() {{\n{body}const value = {};\nreturn <p>{{value}}</p>;\n}}",
            sum.join(" + ")
        )
    };
    for count in 3..=6 {
        assert_none(RULE, &render(count, None));
        for changing in [0, count / 2, count - 1] {
            let source = render(count, Some(changing));
            assert_eq!(check(RULE, &source).len(), 1, "{source}");
        }
    }
}

/// #241's module: a signal at module level, a component that snapshots its prop and renders
/// `at` between a button that writes the signal and one that logs, rendered by `site`.
fn panel(prefix: &str, at: &str, site: &str) -> String {
    format!(
        "import {{ createSignal, onSettled }} from 'solid-js';\nconst [s, setS] = createSignal('a');\n{prefix}\nfunction Panel(props) {{\n  const state = props.state;\n  return <div>\n    <button onClick={{() => setS('b')}}>update</button>\n    {at}\n    <button onClick={{() => console.log('read')}}>read</button>\n  </div>;\n}}\nexport const App = () => {site};\n"
    )
}

/// #241: a fix makes its position live, so the update must change only the text of a native
/// element, with nothing in the module able to run because of it or observe it. The fix is
/// kept only on a whitelist (`CheckCx::update_reach`); everything else keeps the report and
/// loses the fix. The review's findings (F1 to F9) and the self-review's rows (S9, S11).
#[test]
fn no_fix_where_a_live_update_reaches_more_than_a_native_element() {
    const SITE: &str = "<Panel state={s()} />";
    const TITLE: &str = "<p title={state}>x</p>";
    let cases: Vec<(&str, String, &str)> = vec![
        // F1: a sibling's code joins the element's effect and runs again; on the element, in
        // the template, a random number.
        ("let n = 0;\nconst next = (k) => { n++; return k; };", "<p title={state} data-n={next(1)}>x</p>".into(), SITE),
        ("let n = 0;\nconst next = (k) => { n++; return k; };", "<span><b data-n={next(1)} /><p title={state}>x</p></span>".into(), SITE),
        ("", "<p title={state} data-n={Math.random()}>x</p>".into(), SITE),
        ("", "<p title={state} onClick={() => setS('c')}>x</p>".into(), SITE),
        ("", "<p title={state}>{state}{s()}</p>".into(), SITE),
        // F2: an observer reached by an alias.
        ("const Mo = window['MutationObs' + 'erver'];\nconst watch = new Mo(() => {});", TITLE.into(), SITE),
        ("const Mo = Reflect.get(globalThis, ['MutationObs', 'erver'].join(''));", TITLE.into(), SITE),
        ("const g = [].constructor.constructor('return this')();", TITLE.into(), SITE),
        ("const k = 'constr' + 'uctor';\nconst g = ({})[k][k]('return this')();", TITLE.into(), SITE),
        ("const m = import('./observe');", TITLE.into(), SITE),
        // F3 and S9: a built-in replaced in the module.
        ("const set = Element.prototype.setAttribute;\nElement.prototype.setAttribute = function (n, v) { return set.call(this, n, v); };", TITLE.into(), SITE),
        ("const d = Object.getOwnPropertyDescriptor(CharacterData.prototype, 'data');", TITLE.into(), SITE),
        ("Math.random = () => 0;", TITLE.into(), SITE),
        ("console.log = () => {};", TITLE.into(), SITE),
        ("delete Math.random;", TITLE.into(), SITE),
        ("String.prototype.trim = () => '';", TITLE.into(), SITE),
        // F4: a document lookup, or an event's element, acts like a `ref`.
        ("const f = () => document.getElementById('p04');", TITLE.into(), SITE),
        ("const f = () => document.querySelector('p');", TITLE.into(), SITE),
        ("", "<p title={state} /><i onClick={(e) => { e.currentTarget.parentElement.title = 'x'; }} />".into(), SITE),
        ("const use = (e) => e;", "<p title={state} /><i onClick={(e) => use(e)} />".into(), SITE),
        ("function h(e) { return e.target.closest('div'); }", "<p title={state} /><i onClick={h} />".into(), SITE),
        ("let h = () => {};\nh = (e) => e.target;", "<p title={state} /><i onClick={h} />".into(), SITE),
        ("", "<p title={state} /><i onClick={[(n, e) => e.target, 1]} />".into(), SITE),
        ("", "<p title={state} /><i on:click={{ handleEvent: (e) => e.target }} />".into(), SITE),
        // F5: a custom element created in the module.
        ("customElements.define('x-y', class {});", TITLE.into(), SITE),
        ("const node = document.createElement('x-y');", TITLE.into(), SITE),
        // F6: a conversion to text runs the module's code.
        ("const a = { toString() { return 'a'; } };", TITLE.into(), SITE),
        ("const a = { valueOf: () => 1 };", TITLE.into(), SITE),
        ("const a = { [Symbol.toPrimitive]: () => 'a' };", TITLE.into(), SITE),
        ("const a = {};\na.toJSON = () => 'a';", TITLE.into(), SITE),
        // F7, F8 and the attributes off the list: a live property, an exclusive accordion, a
        // label's target, a load, a resize, an id another element names.
        ("", "<input type=\"text\" value={state} />".into(), SITE),
        ("", "<details name={state}><summary>s</summary></details>".into(), SITE),
        ("", "<label for={state}>l</label>".into(), SITE),
        ("", "<img src={state} />".into(), SITE),
        ("", "<img width={state} />".into(), SITE),
        ("", "<p id={state}>x</p>".into(), SITE),
        ("", "<p style={state}>x</p>".into(), SITE),
        ("", "<p attr:title={state}>x</p>".into(), SITE),
        ("", "<option title={state}>o</option>".into(), SITE),
        ("", "<canvas title={state} />".into(), SITE),
        ("", "<textarea>{state}</textarea>".into(), SITE),
        ("", "<option>{state}</option>".into(), SITE),
        ("", "<p title={`${state}`}>x</p>".into(), SITE),
        ("", "<p title={state + 1}>x</p>".into(), SITE),
        // F9: a transition or an animation the module shows, a toggle's listener.
        ("", "<p title={state} style={{ transition: 'opacity 1s', opacity: 1 }}>x</p>".into(), SITE),
        ("", "<p class={state} onTransitionEnd={() => setS('c')}>x</p>".into(), SITE),
        ("", "<p title={state}>x</p><details onToggle={() => setS('c')} />".into(), SITE),
        // An event a layout change dispatches: a scroll clamped, a lazy image's load, a hover.
        ("", "<p title={state}>x</p><div onScroll={() => setS('c')} />".into(), SITE),
        ("", "<p>{state}</p><img loading=\"lazy\" src=\"x.png\" onLoad={() => setS('c')} />".into(), SITE),
        ("", "<p>{state}</p><i onMouseOver={() => setS('c')} />".into(), SITE),
        ("", "<p title={state}>x</p><i onclick=\"run()\" />".into(), SITE),
        // Code in a string a click runs, a frame whose script reaches this document.
        ("", "<p title={state}>x</p><a href=\"javascript:void 0\">l</a>".into(), SITE),
        ("", "<p title={state}>x</p><iframe srcdoc=\"<b>x</b>\" />".into(), SITE),
        ("", "<p title={state}>x</p><style>{'p { animation: a 1s }'}</style>".into(), SITE),
        ("", "<p title={state}>x</p><i style=\"transition: all 1s\" />".into(), SITE),
        ("", "<p title={state}>x</p><i style={{ ['trans' + 'ition']: 'all 1s' }} />".into(), SITE),
        ("const st = { transition: 'all 1s' };", "<p title={state}>x</p><i style={st} />".into(), SITE),
        // S11: a `ref`, a directive, a spread, a custom element, a component around the use.
        ("let el;", "<p ref={el} title={state}>x</p>".into(), SITE),
        ("", "<p use:tip title={state}>x</p>".into(), SITE),
        ("const rest = {};", "<p {...rest} title={state}>x</p>".into(), SITE),
        ("", "<x-foo title={state} />".into(), SITE),
        ("", "<p is=\"x-foo\" title={state}>x</p>".into(), SITE),
        ("const Box = (p) => <i>{p.children}</i>;", "<Box><p title={state}>x</p></Box>".into(), SITE),
        ("", "<p title={state}>x</p>{props.children}".into(), SITE),
        ("", "<p title={state}>x</p><i title={this} />".into(), SITE),
        // S11: an observer, however written.
        ("const o = new MutationObserver(() => {});", TITLE.into(), SITE),
        ("const o = typeof ResizeObserver;", TITLE.into(), SITE),
        // S11: the render site runs code again, or calls the component as a function.
        ("let n = 0;\nconst next = (v) => { n++; return v; };", TITLE.into(), "<Panel state={next(s())} />"),
        ("", TITLE.into(), "<Panel state={Math.random()} />"),
        ("let n = 0;\nconst o = { get v() { n++; return s(); } };", TITLE.into(), "<><Panel state={o.v} /><Panel state={s()} /></>"),
        ("", TITLE.into(), "<i><Panel state={s()} />{Panel({ state: s() })}</i>"),
        ("const Alias = Panel;", TITLE.into(), SITE),
        ("const [r, setR] = createSignal({ state: 'a' });\nexport const put = () => setR({ state: 'b' });", TITLE.into(), "<Panel {...r()} />"),
        // A child, or `class`, of a value no primitive is proven for.
        ("const [o, setO] = createSignal({ a: 1 });", "<p>{state}</p>".into(), "<Panel state={o()} />"),
        ("const [o, setO] = createSignal('a');\nexport const put = (v) => setO(v);", "<p class={state}>x</p>".into(), "<Panel state={o()} />"),
        ("const [o, setO] = createSignal(() => 'a');", TITLE.into(), "<Panel state={o()} />"),
        ("const k = 'a';", "<p>{state}</p>".into(), "<><Panel state={k} /><Panel state={s()} /></>"),
        // A `data-*` attribute in a module that reads one.
        ("const read = (el) => el.dataset;", "<p data-x={state}>x</p>".into(), SITE),
        // Not returned as it is: through `&&`, a child expression, a variable, a helper.
        ("", "{s() && <p title={state}>x</p>}".into(), SITE),
        ("", "{[<p title={state}>x</p>]}".into(), SITE),
    ];
    for (prefix, at, site) in cases {
        let source = panel(prefix, &at, site);
        let (with, without) = fixable(&source);
        assert!(with.is_empty(), "{source}: fixed {with:?}");
        assert!(without.contains(&"state"), "{source}: reported {without:?}");
    }
    // S11: a handler reads the local after a write; a computation's own code re-runs.
    for source in [
        panel("", "<p onClick={() => console.log(state)}>x</p>", "<Panel state={s()} />"),
        "import { createMemo } from 'solid-js';\nexport function P(props) { const state = props.state; const m = createMemo(() => state); return <b>{m()}</b>; }".to_owned(),
        "export function P(props) { const state = props.state; return <b>{() => state}</b>; }".to_owned(),
        "export function P(props) { const state = props.state; const el = <b title={state} />; return <div>{el}</div>; }".to_owned(),
        "export function P(props) { const state = props.state; const row = () => <b title={state} />; return <div>{row()}</div>; }".to_owned(),
    ] {
        let (with, without) = fixable(&source);
        assert!(with.is_empty(), "{source}: fixed {with:?}");
        assert!(without.contains(&"state"), "{source}: reported {without:?}");
    }
}

/// #241's controls: a plain read at a whitelisted attribute or text child of a calm native
/// element, in JSX the component returns, in a closed module, of a calm source, keeps its fix.
#[test]
fn a_live_update_of_a_native_element_keeps_its_fix() {
    const SITE: &str = "<Panel state={s()} />";
    for (prefix, at, site, fixed) in [
        (
            "",
            "<p title={state}>{state}</p>",
            SITE,
            "<p title={props.state}>{props.state}</p>",
        ),
        (
            "",
            "<p class={state} aria-label={state} data-x={state} lang={state} dir={state} role={state}>x</p>",
            SITE,
            "<p class={props.state} aria-label={props.state} data-x={props.state} lang={props.state} dir={props.state} role={props.state}>x</p>",
        ),
        ("", "<img alt={state} />", SITE, "<img alt={props.state} />"),
        (
            "",
            "<input placeholder={state} />",
            SITE,
            "<input placeholder={props.state} />",
        ),
        (
            "",
            "<table><tbody><tr><td colspan={state}>c</td></tr></tbody></table>",
            SITE,
            "<table><tbody><tr><td colspan={props.state}>c</td></tr></tbody></table>",
        ),
        (
            "",
            "<>{<span>{state}</span>}</>",
            SITE,
            "<>{<span>{state}</span>}</>",
        ),
        // A literal at the render site; a bound name there for an attribute.
        (
            "",
            "<p>{state}</p>",
            "<><Panel state=\"a\" /><Panel state={s()} /></>",
            "<p>{props.state}</p>",
        ),
        (
            "const k = 'a';",
            "<p title={state}>x</p>",
            "<><Panel state={k} /><Panel state={s()} /></>",
            "<p title={props.state}>x</p>",
        ),
        // An event's `checked` read, written to the signal: no primitive proven, an attribute
        // only.
        (
            "",
            "<input type=\"checkbox\" onInput={(e) => setS(e.target.checked)} /><p title={state}>{state}</p>",
            SITE,
            "<input type=\"checkbox\" onInput={(e) => setS(e.target.checked)} /><p title={props.state}>{state}</p>",
        ),
        // An event's `value` closes the module: an `<output>`'s or a `<select>`'s value is its
        // text (review of #241, round 2).
        (
            "",
            "<output onClick={(e) => console.log(e.currentTarget.value)}><span>{state}</span></output>",
            SITE,
            "<output onClick={(e) => console.log(e.currentTarget.value)}><span>{state}</span></output>",
        ),
    ] {
        let source = panel(prefix, at, site);
        assert_eq!(fixed_all(&source), panel(prefix, fixed, site), "{source}");
    }
    // A component no tag in the module renders: its caller is the premise.
    let source = "export function P(props) { const state = props.state; return <b title={state}>{state}</b>; }";
    assert_eq!(
        fixed_all(source),
        "export function P(props) { const state = props.state; return <b title={props.state}>{props.state}</b>; }"
    );
    // An arrow's expression body is returned as it is; a signal read in place.
    let source =
        "export const P = (props) => { const state = props.state; return <b title={state} />; };";
    assert_eq!(
        fixed_all(source),
        source.replace("title={state}", "title={props.state}")
    );
    let source = "import { createSignal } from 'solid-js';\nconst [s, setS] = createSignal(0);\nexport const bump = () => setS(1);\nexport const P = () => { const v = s(); return <b>{v}</b>; };";
    assert_eq!(
        fixed_all(source),
        source.replace("<b>{v}</b>", "<b>{s()}</b>")
    );
}

/// M11 (W8): a closed module now needs every F4 group intact ([`CheckCx::update_reach`] on
/// `solid_semantic::intrinsics`), in place of a private list of prototype, reflection and
/// observer names and a search of the text for `Observer`. What F4 sees that the list did not
/// loses the fix; what the list refused only by name, and F4 shows inert, keeps it.
#[test]
fn update_reach_asks_f4() {
    const SITE: &str = "<Panel state={s()} />";
    const TITLE: &str = "<p title={state}>x</p>";
    // Code from a string the list did not read: markup whose handler listens to the update.
    for (prefix, at) in [
        (
            "",
            "<p title={state}>x</p><i innerHTML={\"<img src=x onerror=\\\"addEventListener('DOMCharacterDataModified', f)\\\">\"} />",
        ),
        (
            "",
            "<p title={state}>x</p><img src=\"x\" onerror=\"addEventListener('DOMAttrModified', f)\" />",
        ),
        // F4 reads a `text` written on any receiver as a script's (opaque): no fix, though
        // this object is no element.
        ("const n = { text: '' };\nn.text = 'x';", TITLE),
        // Still refused: a prototype written, an observer, reflection.
        ("Object.prototype.title = 'x';", TITLE),
        ("const P = HTMLElement.prototype;", TITLE),
        (
            "const o = { observe: 1 };\nconst k = 'Mutation' + 'Observer';",
            TITLE,
        ),
        ("const g = Reflect.get(Math, 'constructor');", TITLE),
        // An observer imported under another name (review of M11).
        (
            "import { createMutationObserver as watch } from '@solid-primitives/mutation-observer';",
            TITLE,
        ),
    ] {
        let source = panel(prefix, at, SITE);
        let (with, without) = fixable(&source);
        assert!(with.is_empty(), "{source}: fixed {with:?}");
        assert!(without.contains(&"state"), "{source}: reported {without:?}");
    }
    // A component's `text` prop is a key of its props object, not a script's text (M11
    // review): the delta gate's fixture keeps its fix.
    let source = "export function Label(props) {\n  const text = props.text;\n  return <b>{text}</b>;\n}\nexport const App = () => <Label text=\"a\" />;\n";
    let (with, _) = fixable(source);
    assert!(!with.is_empty(), "{source}: no fix");
    // Refused by name only: a class's constructor, a local function's prototype, a fresh
    // literal's `__proto__`, an observer named in a comment.
    for prefix in [
        "class Counter { constructor(n) { Counter.last = n; } }\nexport const c = new Counter(1);",
        "function Point() {}\nPoint.prototype.norm = function () { return 0; };",
        "export const bare = { __proto__: null, a: 1 };",
        "// No MutationObserver here: the fix makes `title` live.",
    ] {
        let source = panel(prefix, TITLE, SITE);
        assert_eq!(
            fixed_all(&source),
            panel(prefix, "<p title={props.state}>x</p>", SITE),
            "{source}"
        );
    }
}

/// The dead forms and their twins, one table with `solid_equiv/tests/reactivity_dead.rs`.
#[path = "support/reactivity_dead.rs"]
mod dead_forms;

/// #259, ruling M: every kind of the rule is silent where the facts prove its site never runs
/// in either build (`CheckCx::dead`), and so never fixed there. Each dead form beside a twin a
/// token apart that runs, reported once; then the known attacks, still reported.
/// `solid_equiv/tests/reactivity_dead.rs` (`dead_forms_never_run`) runs each under Solid 2.0.4.
#[test]
fn code_that_never_runs_is_not_reported() {
    use dead_forms::{DEAD_FORMS, STILL_REPORTED, probe, reported};
    let mut failures = Vec::new();
    let vite = vite_render();
    let mut reports = |kind: char, form: dead_forms::Form, expected: &[&str]| {
        let source = probe(kind, form, false);
        let found = if form.vite {
            check_under(RULE, &source, false, solid_kernel::SourceType::tsx(), &vite)
        } else {
            check(RULE, &source)
        };
        if spans(&source, &found) != expected {
            failures.push(format!(
                "{kind}: {:?}, expected {expected:?}\n{source}",
                spans(&source, &found)
            ));
        }
    };
    for (dead, twin) in DEAD_FORMS {
        for kind in dead.kinds.chars() {
            reports(kind, *dead, &[]);
            reports(kind, *twin, &[reported(kind)]);
        }
    }
    for (form, _) in STILL_REPORTED {
        for kind in form.kinds.chars() {
            reports(kind, *form, &[reported(kind)]);
        }
    }
    // A throw only the development build makes (`import.meta.env.DEV`, which the host does not
    // fold here): the production build runs the site. (The after-`await` kind reports only a
    // read the client build always runs to.)
    for kind in "WSE".chars() {
        let form = dead_forms::Form {
            pre: "if (import.meta.env.DEV) throw new Error(\"x\");",
            ..dead_forms::FORM
        };
        reports(kind, form, &[reported(kind)]);
    }
    // A handler whose event is never delivered (fact M2), under a host that says the client
    // does not hydrate (M2 answers no hydrating client: its markup is the server's); where the
    // host does not say, still reported.
    use solid_semantic::host::{Known, RenderConfig};
    let fresh = RenderConfig {
        hydratable: Known::Known(false),
        ..dom_render()
    };
    for (dead, twin) in dead_forms::UNDELIVERED_FORMS {
        for kind in dead.kinds.chars() {
            for (form, expected, render) in [
                (dead, &[][..], &fresh),
                (twin, &[reported(kind)][..], &fresh),
                (dead, &[reported(kind)][..], &dom_render()),
            ] {
                let source = probe(kind, *form, false);
                let found = check_under(
                    RULE,
                    &source,
                    false,
                    solid_kernel::SourceType::tsx(),
                    render,
                );
                if spans(&source, &found) != expected {
                    failures.push(format!(
                        "{kind}: {:?}, expected {expected:?}\n{source}",
                        spans(&source, &found)
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// #259 review: a component reached only through a TypeScript `import D = C` alias (rendered,
/// rendered by `render`, or exported as `export import`) runs, so its sites stay reported (the
/// `untrack(1)` and the stale `label`); the same component with no alias is dead and silent.
#[test]
fn a_component_behind_an_import_equals_alias_is_reported() {
    const C: &str = "// @ts-nocheck\nimport { createSignal, untrack } from \"solid-js\";\nconst C = (props) => { const label = props.label; untrack(1); props.label = \"b\"; return <div title={label}>{props.label}</div>; };\n";
    for tail in [
        "import D = C;\nexport const App = () => <D label=\"a\" />;\n",
        "import D = C;\nrender(() => <D label=\"a\" />, document.body);\n",
        "export import D = C;\n",
    ] {
        let source = format!("{C}{tail}");
        let found = check(RULE, &source);
        let spans = spans(&source, &found);
        // `untrack(1)` is reported at its argument.
        assert_eq!(spans, ["1", "label"], "{source}");
    }
    let source = format!("{C}export const App = () => <p />;\n");
    assert_none(RULE, &source);
}

/// #259 S4: a write in a handler whose event is never delivered (fact M2,
/// `CheckCx::in_undelivered_handler`) never runs: silent, under a host that says the client does
/// not hydrate. Only a function literal written as the handler's whole value, at any depth in it;
/// a named handler, a bound `[handler, data]`, an event M2 does not claim on a disabled control,
/// a control a `label for` may click (an `id`), a module whose code may reach the element:
/// reported.
/// `solid_equiv/tests/reactivity_dead.rs` runs the forms in `support/reactivity_dead.rs`.
#[test]
fn a_write_in_a_handler_never_delivered_is_not_reported() {
    use solid_semantic::host::{Known, RenderConfig};
    let fresh = RenderConfig {
        hydratable: Known::Known(false),
        ..dom_render()
    };
    let module = |pre: &str, jsx: &str| {
        format!(
            "// @ts-nocheck\nconst C = (props) => {{ {pre} return <div>{jsx}</div>; }};\nexport const App = () => <C label=\"a\" />;\n"
        )
    };
    const WRITE: &str = "props.label = \"b\";";
    let cases: &[(&str, String, bool)] = &[
        (
            "",
            format!("<button disabled onClick={{() => {{ {WRITE} }}}}>x</button>"),
            false,
        ),
        (
            "",
            format!(
                "<button disabled onClick={{(e) => {{ const f = () => {{ {WRITE} }}; f(); }}}}>x</button>"
            ),
            false,
        ),
        (
            "",
            format!("<button onClick={{() => {{ {WRITE} }}}}>x</button>"),
            true,
        ),
        (
            &format!("const h = () => {{ {WRITE} }};"),
            "<button disabled onClick={h}>x</button>".into(),
            true,
        ),
        (
            "",
            format!("<button disabled onClick={{[() => {{ {WRITE} }}, 1]}}>x</button>"),
            true,
        ),
        (
            "",
            format!("<button disabled onMouseDown={{() => {{ {WRITE} }}}}>x</button>"),
            true,
        ),
        (
            "let r;",
            format!("<button ref={{r}} disabled onClick={{() => {{ {WRITE} }}}}>x</button>"),
            true,
        ),
        (
            "",
            format!(
                "<button disabled onClick={{() => {{ {WRITE} }}}}>x</button>{{document.title}}"
            ),
            true,
        ),
        (
            "",
            format!("<button disabled id=\"b\" onClick={{() => {{ {WRITE} }}}}>x</button>"),
            true,
        ),
    ];
    let mut failures = Vec::new();
    for (pre, jsx, reported) in cases {
        let source = module(pre, jsx);
        let found = check_under(
            RULE,
            &source,
            false,
            solid_kernel::SourceType::tsx(),
            &fresh,
        );
        let expected: &[&str] = if *reported { &["props.label"] } else { &[] };
        if spans(&source, &found) != expected {
            failures.push(format!(
                "{:?}, expected {expected:?}\n{source}",
                spans(&source, &found)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// #323: a static marker on a `class` object's property value, where the compiler splits the
/// object and writes that property once (the render facts, in every client build): silent, as
/// `title={/*@static*/ v}` is. Where the compiler keeps the object whole and writes it in an
/// effect (a spread or a computed key in it, a key it cannot split, a component's prop, a
/// universal renderer), or the comment is not the marker: reported. A `style` object too: it
/// splits only under `inlineStyles` (Babel's default), which no host attests (`inlineStyles:
/// false` writes the whole object in an effect, marker or not).
#[test]
fn a_marker_on_a_split_class_value_is_not_reported() {
    let probe = |jsx: &str| {
        format!(
            "export function F(props) {{ const v = props.x; return {jsx}; }}\nexport const App = () => <F x={{1}} />;\n"
        )
    };
    for jsx in [
        "<div class={{ on: /*@static*/ v }} />",
        "<div class={({ on: /*@static*/ v, off: props.w })} />",
        "<div class={{ a: /*@static*/ (v), b: props.b }} />",
    ] {
        let source = probe(jsx);
        assert_eq!(
            spans(&source, &check(RULE, &source)),
            Vec::<&str>::new(),
            "{source}"
        );
    }
    for jsx in [
        "<div class={{ on: /*@static*/ v, ...props.r }} />",
        "<div class={{ [props.k]: /*@static*/ v }} />",
        "<div class={{ on: /*@static*/ v, [props.k]: true }} />",
        "<div class={{ on: /* note */ v }} />",
        "<div prop:className={{ on: /*@static*/ v }} />",
        "<Comp class={{ on: /*@static*/ v }} />",
        "<div class={{ on: /*@static*/ v, off: v }} />",
        "<div class={{ \"a b\": /*@static*/ v }} />",
        "<div style={{ color: /*@static*/ v }} />",
    ] {
        let source = probe(jsx);
        assert_eq!(spans(&source, &check(RULE, &source)), ["v"], "{source}");
    }
    // A universal renderer takes the whole object in an effect.
    let source = probe("<div class={{ on: /*@static*/ v }} />");
    assert_eq!(
        spans(&source, &check_with(RULE, &source, true)),
        ["v"],
        "{source}"
    );
}

/// #385 R2 (audit `GenericHydrate.tsx:360`): a snapshot handed whole to a component of this
/// module that never reads that prop where its code runs (only in the callback of `onMount`,
/// which Solid 2.0.4's `solid-js` does not export) shows nothing new as a getter either. A read
/// once per instance (setup, `onSettled`) is not enough: a receiver created after an update
/// reads the parent's first value from the snapshot (the #385 R2 review). `{READ}` is where the receiver `B` reads `props.id`; `{SITE}` is `B`'s render site
/// beside `<B id={id} />`, `{MORE}` more module code.
fn once_reader(imports: &str, read: &str, more: &str) -> String {
    format!(
        "import {{ createSignal, createMemo, createEffect, onSettled }} from 'solid-js';\nimport * as Solid from 'solid-js';\n{imports}\nfunction B(props: {{ id: string; cb?: () => void }}) {{\n{read}\n}}\nfunction G(props: {{ h?: string }}) {{\n  const id = props.h ? `${{props.h}}-x` : 'x';\n  return <div><B id={{id}} /></div>;\n}}\n{more}\nexport function App() {{\n  const [h, setH] = createSignal('a');\n  return <><G h={{h()}} /><button onClick={{() => setH('b')}} /></>;\n}}\n"
    )
}

#[test]
fn a_snapshot_passed_to_a_local_component_that_never_reads_it_is_not_reported() {
    let silent = [
        // Read only in `Solid.onMount`'s callback, which never runs.
        (
            "",
            "  Solid.onMount(() => console.log('hydrated', props.id));\n  return null;",
            "",
        ),
        (
            "",
            "  Solid.onMount?.(() => console.log('hydrated', props.id));\n  return <i>{String(props.cb)}</i>;",
            "",
        ),
        // Other keys are read anywhere; the method called in setup is inert at every site.
        (
            "",
            "  createEffect(() => props.cb, () => {});\n  return <i>{String(props.cb)}</i>;",
            "",
        ),
        // The corpus shape: `Solid.onMount` is `undefined` under Solid 2.0.4, its callback
        // never runs, so the method call there (a `this` hand-off) never runs either.
        (
            "",
            "  let did = false;\n  Solid.onMount(() => {\n    if (did) return;\n    did = true;\n    props.cb?.();\n    (props.cb as any)(props.id);\n    later(() => props.id);\n  });\n  return null;",
            "declare function later(f: () => unknown): void;",
        ),
        (
            "import { onMount } from 'solid-js';",
            "  onMount(() => { createEffect(() => props.id, () => {}); props.cb!(); });\n  return null;",
            "",
        ),
        // A second render site passing a reactive value: the receiver still never reads it.
        (
            "",
            "  Solid.onMount(() => console.log(props.id));\n  return null;",
            "function K() {\n  const [n] = createSignal('n');\n  return <B id={n()} />;\n}\nexport const k = () => <K />;",
        ),
    ];
    for (imports, read, more) in silent {
        let source = once_reader(imports, read, more);
        assert_none(RULE, &source);
        // Its twin a token away, `B` exported (another module may render it), is reported:
        // the silence is this fact's.
        let twin = source.replace("function B(", "export function B(");
        assert!(spans(&twin, &check(RULE, &twin)).contains(&"id"), "{twin}");
    }
}

#[test]
fn a_snapshot_passed_to_a_component_that_reads_it_is_reported() {
    let reported = [
        // Read once per instance: in setup (at any depth of its own code), in `onSettled`.
        (
            "",
            "  const v = props.id;\n  if (v) console.log(v);\n  return <i>{v}</i>;",
            "",
        ),
        (
            "",
            "  for (const c of 'ab') console.log(c, props.id);\n  return null;",
            "",
        ),
        (
            "",
            "  onSettled(() => console.log('hydrated', props.id));\n  return null;",
            "",
        ),
        // Read in JSX, in a computation, in a handler.
        ("", "  return <i>{props.id}</i>;", ""),
        (
            "",
            "  const m = createMemo(() => props.id);\n  return <i>{m()}</i>;",
            "",
        ),
        (
            "",
            "  createEffect(() => props.id, (v) => console.log(v));\n  return null;",
            "",
        ),
        (
            "",
            "  return <button onClick={() => console.log(props.id)} />;",
            "",
        ),
        // `onSettled` in a branch, a loop or a block: it may run any number of times.
        (
            "",
            "  if (props.cb) onSettled(() => console.log(props.id));\n  return null;",
            "",
        ),
        (
            "",
            "  for (const c of 'ab') onSettled(() => console.log(c, props.id));\n  return null;",
            "",
        ),
        (
            "",
            "  { onSettled(() => console.log(props.id)); }\n  return null;",
            "",
        ),
        // A function inside the callback runs later; so does an `async` callback's rest.
        (
            "",
            "  onSettled(() => { setTimeout(() => console.log(props.id)); });\n  return null;",
            "",
        ),
        (
            "",
            "  onSettled(async () => { await 0; console.log(props.id); });\n  return null;",
            "",
        ),
        // A function written inside setup, even one called there.
        ("", "  (() => console.log(props.id))();\n  return null;", ""),
        // `onSettled` or `onMount` of another module: its callback may run anywhere.
        (
            "import { onSettled as settled, onMount } from 'my-lib';",
            "  settled(() => console.log(props.id));\n  return null;",
            "",
        ),
        (
            "import { onMount } from 'my-lib';",
            "  onMount(() => console.log(props.id));\n  return null;",
            "",
        ),
        // The callback handed to a call in `onMount`'s arguments runs before it throws.
        (
            "declare function wrap<T>(f: T): T;",
            "  Solid.onMount(wrap(() => createEffect(() => props.id, () => {})));\n  return null;",
            "",
        ),
        // The props object handed on: an alias, a spread, an argument, `arguments`.
        (
            "",
            "  const p = props;\n  Solid.onMount(() => console.log(p.id));\n  return null;",
            "",
        ),
        ("", "  return <i {...props} />;", ""),
        (
            "",
            "  Solid.onMount(() => console.log(props.id));\n  return keep(props);",
            "declare function keep(p: unknown): null;",
        ),
        ("", "  props['id'];\n  return <i>{props['id']}</i>;", ""),
        // A write to the props object, in every form.
        (
            "",
            "  (props as any).id = 'y';\n  Solid.onMount(() => console.log(props.id));\n  return null;",
            "",
        ),
        (
            "",
            "  ({ id: (props as any).id } = { id: 'y' });\n  Solid.onMount(() => console.log(props.id));\n  return null;",
            "",
        ),
        (
            "",
            "  for ((props as any).id of ['y']);\n  Solid.onMount(() => console.log(props.id));\n  return null;",
            "",
        ),
        (
            "",
            "  (props as any).id++;\n  Solid.onMount(() => console.log(props.id));\n  return null;",
            "",
        ),
        (
            "",
            "  delete (props as any).id;\n  Solid.onMount(() => console.log(props.id));\n  return null;",
            "",
        ),
        // A class field's initializer runs at each `new`; a getter at each read.
        (
            "",
            "  class R { v = props.id; }\n  setTimeout(() => new R());\n  return null;",
            "",
        ),
        (
            "",
            "  const o = { get v() { return props.id; } };\n  return <i>{o.v}</i>;",
            "",
        ),
        // A method called where it runs, at a key a site passes a value of unknown code.
        (
            "",
            "  props.cb?.();\n  Solid.onMount(() => console.log(props.id));\n  return null;",
            "function W(props: { cb: () => void }) {\n  return <B id='w' cb={props.cb} />;\n}\nexport const w = () => <W cb={function (this: any) { createEffect(() => this.id, () => {}); }} />;",
        ),
    ];
    for (imports, read, more) in reported {
        let source = once_reader(imports, read, more);
        let diagnostics = check(RULE, &source);
        assert!(
            spans(&source, &diagnostics).contains(&"id"),
            "{source}\n{diagnostics:?}"
        );
    }
    // `B` exported, or passed on (another module, or `<Dynamic>`, may render it with a
    // component of its own around it).
    for (b, more) in [
        ("export function B", ""),
        ("function B", "export const all = [B];"),
        (
            "function B",
            "import { Dynamic } from '@solidjs/web';\nexport const d = () => <Dynamic component={B} id='d' />;",
        ),
    ] {
        let source = once_reader(
            "",
            "  Solid.onMount(() => console.log(props.id));\n  return null;",
            more,
        )
        .replace("function B", b);
        let diagnostics = check(RULE, &source);
        assert!(
            spans(&source, &diagnostics).contains(&"id"),
            "{source}\n{diagnostics:?}"
        );
    }
    // A `function` that reads its `arguments`, and a namespace whose member the module writes.
    let source = once_reader(
        "",
        "  Solid.onMount(() => console.log(props.id));\n  console.log(arguments[0]);\n  return null;",
        "",
    );
    assert!(
        spans(&source, &check(RULE, &source)).contains(&"id"),
        "{source}"
    );
    let source = once_reader(
        "",
        "  (Solid as any).onMount = (f: () => void) => createEffect(f, () => {});\n  Solid.onMount(() => console.log(props.id));\n  return null;",
        "",
    );
    assert!(
        spans(&source, &check(RULE, &source)).contains(&"id"),
        "{source}"
    );
}

/// #385 R2 review: a receiver created after an update (under `<Show>`, `&&`, `<For>`) reads, once,
/// the parent's first value from a snapshot and the current one from a getter
/// (`pairs/audit-r2-show-reader`, `pairs/audit-r2-show-settled`): reported, as is a receiver
/// passed on, whose other renderer is unseen.
#[test]
fn a_receiver_created_after_an_update_reads_the_snapshot() {
    let source = |read: &str, site: &str, more: &str| {
        format!(
            "import {{ createSignal, onSettled, Show, For }} from 'solid-js';\nimport * as Solid from 'solid-js';\nimport {{ Dynamic }} from '@solidjs/web';\nfunction B(props: {{ id: string }}) {{\n{read}\n}}\nfunction G(props: {{ h?: string; c?: boolean; l?: string[] }}) {{\n  const id = props.h ? `${{props.h}}-x` : 'x';\n  return <div>{site}</div>;\n}}\n{more}\nexport function App() {{\n  const [h, setH] = createSignal('a');\n  const [c, setC] = createSignal(false);\n  return <><G h={{h()}} c={{c()}} /><button onClick={{() => {{ setH('b'); setC(true); }}}} /></>;\n}}\n"
        )
    };
    let setup = "  const v = props.id;\n  return <i>{v}</i>;";
    let settled = "  onSettled(() => console.log(props.id));\n  return null;";
    let dead = "  Solid.onMount(() => console.log(props.id));\n  return null;";
    for (read, site, more) in [
        (setup, "<Show when={props.c}><B id={id} /></Show>", ""),
        (settled, "<Show when={props.c}><B id={id} /></Show>", ""),
        (setup, "{props.c && <B id={id} />}", ""),
        (setup, "<For each={props.l}>{() => <B id={id} />}</For>", ""),
        (setup, "<B id={id} />", ""),
        // Passed on: never read where the code runs here, but rendered elsewhere too.
        (dead, "<B id={id} /><Dynamic component={B} id={id} />", ""),
        (
            dead,
            "<B id={id} />",
            "declare function hoc(f: unknown): unknown;\nexport const H = hoc(B);",
        ),
        (
            dead,
            "<B id={id} />",
            "export const r = () => B.call(null, { id: 'r' });",
        ),
        (dead, "<B id={id} />", "export default B;"),
        (dead, "<B id={id} />", "export { B as BB };"),
        (dead, "<B id={id} />{B as any}", ""),
    ] {
        let source = source(read, site, more);
        let diagnostics = check(RULE, &source);
        assert!(
            spans(&source, &diagnostics).contains(&"id"),
            "{source}\n{diagnostics:?}"
        );
    }
    // The control: never read, and rendered only here, under `<Show>` too.
    let source = source(dead, "<Show when={props.c}><B id={id} /></Show>", "");
    assert_none(RULE, &source);
}

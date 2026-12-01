mod support;
use support::*;

const RULE: &str = "solid/reactivity";

#[test]
fn prop_read_once() {
    let source = "function Greeting(props) {\n  const name = props.user.name;\n  return <h1 title={name}>Hello {name}</h1>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["name", "name"]);
    assert!(
        diagnostics[0]
            .message
            .contains("`name` holds `props.user.name`")
    );
    let fixed = diagnostics
        .iter()
        .rev()
        .fold(source.to_owned(), |code, diagnostic| {
            diagnostic.suggestions[0].apply(&code)
        });
    assert_eq!(
        fixed,
        "function Greeting(props) {\n  const name = props.user.name;\n  return <h1 title={props.user.name}>Hello {props.user.name}</h1>;\n}"
    );
    assert_none(RULE, &fixed);
}

#[test]
fn signal_and_memo_read_once() {
    let source = "import { createSignal, createMemo } from 'solid-js';\nfunction Counter() {\n  const [count, setCount] = createSignal(0);\n  const double = createMemo(() => count() * 2);\n  const value = count();\n  const twice = double();\n  return <button onClick={() => setCount(value + 1)}>{value} {twice}</button>;\n}";
    let diagnostics = check(RULE, source);
    // The handler's read is not a JSX position the compiler tracks.
    assert_eq!(spans(source, &diagnostics), ["value", "twice"]);
    assert!(diagnostics[0].message.contains("the signal's value"));
    let fixed = diagnostics
        .iter()
        .rev()
        .fold(source.to_owned(), |code, diagnostic| {
            diagnostic.suggestions[0].apply(&code)
        });
    assert!(
        fixed.contains("setCount(value + 1)}>{count()} {double()}</button>"),
        "{fixed}"
    );
    assert_none(RULE, &fixed);
}

#[test]
fn component_props_and_shorthand() {
    let source = "function Card(props) {\n  const color = props.color;\n  return <Box tone={color} style={{ color }} />;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["color", "color"]);
    let fixed = diagnostics
        .iter()
        .rev()
        .fold(source.to_owned(), |code, diagnostic| {
            diagnostic.suggestions[0].apply(&code)
        });
    assert_eq!(
        fixed,
        "function Card(props) {\n  const color = props.color;\n  return <Box tone={props.color} style={{ color: props.color }} />;\n}"
    );
}

#[test]
fn shadowed_root_no_fix() {
    let source = "function A(props) {\n  const label = props.label;\n  return <For each={props.rows}>{(props) => <i>{label}</i>}</For>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(diagnostics.len(), 1);
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn not_reported() {
    for source in [
        // Read where the compiler tracks it.
        "function A(props) { return <i title={props.title}>{props.label}</i>; }",
        // Snapshots on purpose: the names, `children`.
        "function A(props) { const initialCount = props.count; return <i>{initialCount}</i>; }",
        "function A(props) { const start = props.initialCount; return <i>{start}</i>; }",
        "function A(props) { const staticLabel = props.label; return <i>{staticLabel}</i>; }",
        "function A(props) { const c = props.children; return <div>{c}</div>; }",
        // A static marker: the author asked for one read.
        "function A(props) { const label = props.label; return <i>{/*@static*/ label}</i>; }",
        // Inside a function there (read when it runs), handlers, refs, spreads.
        "function A(props) { const label = props.label; return <i onClick={() => log(label)} ref={label}>{() => label}</i>; }",
        "function A(props) { const rest = props.rest; return <i {...rest} />; }",
        // Not a read: a call on props, a computed member, `let`, a non-props parameter.
        "function A(props) { const v = props.get(); return <i>{v}</i>; }",
        "function A(props) { const v = props[key]; return <i>{v}</i>; }",
        "function A(props) { let v = props.v; return <i>{v}</i>; }",
        "function A({ v: w }) { const v = w.x; return <i>{v}</i>; }",
        "function A(props, other) { const v = props.v; return <i>{v}</i>; }",
        // A reassigned props parameter.
        "function A(props) { props = merge(props); const v = props.v; return <i>{v}</i>; }",
        // A call of something not known to be a signal getter, or of a local one.
        "function A(props) { const v = compute(); return <i>{v}</i>; }",
        "import { createSignal } from './signals';\nfunction A() { const [s] = createSignal(0); const v = s(); return <i>{v}</i>; }",
        // Read through: the captured value may be a store or props object.
        "function A(props) { const location = props.location; return <a class={location.query.show}>{location.path}</a>; }",
        "function A(props) { const node = props.node; return <i>{node.kind}{node.items[0]}{node.format()}</i>; }",
        "function A(props) { const node = props.node; return <i>{node?.kind}{node!.kind}</i>; }",
        // Not in a component, or not at its top level.
        "const v = props.v; const a = <i>{v}</i>;",
        "function A(props) { if (x) { const v = props.v; return <i>{v}</i>; } return null; }",
    ] {
        assert_none(RULE, source);
    }
}

fn fixed_all(source: &str) -> String {
    let diagnostics = check(RULE, source);
    let fixed = diagnostics
        .iter()
        .rev()
        .fold(source.to_owned(), |code, diagnostic| {
            diagnostic.suggestions[0].apply(&code)
        });
    assert_none(RULE, &fixed);
    fixed
}

#[test]
fn signal_members_and_destructured_signal_values() {
    let source = "import { createSignal, createMemo } from 'solid-js';\nfunction Profile() {\n  const [user] = createSignal({ name: 'a', tags: [] });\n  const pair = createMemo(() => [1, 2]);\n  const name = user().name;\n  const { tags, 'e-mail': mail } = user();\n  const [left, right] = pair();\n  return <p title={name} data-mail={mail}>{tags.length}{left}{right}{{ left }.left}</p>;\n}";
    let diagnostics = check(RULE, source);
    // `tags.length` reads through `tags`: the value may be reactive itself.
    assert_eq!(
        spans(source, &diagnostics),
        ["name", "mail", "left", "right", "left"]
    );
    assert!(
        diagnostics[0]
            .message
            .contains("`name` holds `user().name`, the signal's value")
    );
    let fixed = fixed_all(source);
    assert!(
        fixed.contains("<p title={user().name} data-mail={user()[\"e-mail\"]}>{tags.length}{pair()[0]}{pair()[1]}{{ left: pair()[0] }.left}</p>"),
        "{fixed}"
    );
}

#[test]
fn store_reads() {
    let source = "import { createStore } from 'solid-js/store';\nconst [state] = createStore({ user: { name: 'a' }, count: 0 });\nfunction Card() {\n  const name = state.user.name;\n  const { count } = state;\n  const user = state.user;\n  return <p title={name}>{count}{user.name}</p>;\n}";
    let diagnostics = check(RULE, source);
    // `user.name` reads through: a store's member stays reactive however reached.
    assert_eq!(spans(source, &diagnostics), ["name", "count"]);
    assert!(diagnostics[0].message.contains("the store's value"));
    assert!(fixed_all(source).contains("<p title={state.user.name}>{state.count}{user.name}</p>"));
}

#[test]
fn props_derived_by_solid() {
    let source = "import { merge, splitProps } from 'solid-js';\nconst Component = (_props) => {\n  const props = merge({ value: 'default' }, _props);\n  const [local] = splitProps(_props, ['size']);\n  const value = props.value;\n  const size = local.size;\n  return <div class={size}>{value}</div>;\n};";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["size", "value"]);
    assert!(fixed_all(source).contains("<div class={local.size}>{props.value}</div>"));
}

#[test]
fn new_sources_not_reported() {
    for source in [
        // Not Solid's primitives, or written.
        "import { createStore } from './store';\nconst [state] = createStore({});\nfunction A() { const v = state.v; return <i>{v}</i>; }",
        "import { createSignal } from 'solid-js';\nfunction A() { let [s] = createSignal(0); s = () => 1; const v = s(); return <i>{v}</i>; }",
        // A store or a props object kept whole and read through.
        "import { createStore } from 'solid-js/store';\nconst [state] = createStore({ a: { b: 1 } });\nfunction A() { const a = state.a; return <i>{a.b}</i>; }",
        // The props object destructured, or a prop's value: `solid/no-destructure`'s.
        "function A(props) { const { a } = props; const { b } = props.v; return <i>{a}{b}</i>; }",
        // A default, a nested pattern, a rest: not one read.
        "import { createSignal } from 'solid-js';\nfunction A() { const [u] = createSignal({}); const { a = 1, b: { c }, ...rest } = u(); return <i>{a}{c}{rest}</i>; }",
        // Snapshot names, a call with arguments, an optional chain.
        "import { createSignal } from 'solid-js';\nfunction A() { const [u] = createSignal({}); const { initialA } = u(); const staticB = u().b; return <i>{initialA}{staticB}</i>; }",
        "import { createSignal } from 'solid-js';\nfunction A() { const [u] = createSignal({}); const c = u(1); const d = u()?.d; return <i>{c}{d}</i>; }",
        // Read in handlers, effects, and functions in the JSX.
        "import { createSignal, createEffect } from 'solid-js';\nfunction A() { const [u] = createSignal({}); const { a } = u(); createEffect(() => log(a)); return <button onClick={() => log(a)}>{() => a}</button>; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn computed_once_from_reads() {
    let source = "const SIZES = { md: 2 };\nfunction Button(props) {\n  const size = props.size ?? 'md';\n  const label = `${props.kind}: ${props.label}`;\n  const scale = SIZES.md * props.zoom;\n  return <button class={size} data-scale={scale} style={{ size }}>{label}</button>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(
        spans(source, &diagnostics),
        ["size", "scale", "size", "label"]
    );
    assert!(
        diagnostics[0]
            .message
            .contains("computed from the prop's value")
    );
    let fixed = fixed_all(source);
    assert!(
        fixed.contains("<button class={(props.size ?? 'md')} data-scale={(SIZES.md * props.zoom)} style={{ size: (props.size ?? 'md') }}>{(`${props.kind}: ${props.label}`)}</button>"),
        "{fixed}"
    );
    // A name the expression reads, shadowed at the use: no fix.
    let source = "const unit = 'px';\nfunction A(props) {\n  const width = props.width + unit;\n  return <For each={props.rows}>{(unit) => <i style={width}>{unit}</i>}</For>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["width"]);
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn computed_not_reported() {
    for source in [
        // A call, a new object or array, a function: inlined, it would not be the same value.
        "function A(props) { const id = makeId(props.prefix); return <i id={id} />; }",
        "function A(props) { const style = { color: props.color }; return <i style={style} />; }",
        "function A(props) { const list = [props.a, props.b]; return <i>{list}</i>; }",
        "function A(props) { const items = props.items.filter((item) => item.on); return <i>{items}</i>; }",
        "function A(props) { const key = props.map[props.id]; return <i>{key}</i>; }",
        // A snapshot read, a name written later, nothing reactive read.
        "function A(props) { const n = props.initialCount + 1; return <i>{n}</i>; }",
        "function A(props) { let step = 1; step = 2; const n = props.count + step; return <i>{n}</i>; }",
        "const BASE = 2; function A(props) { const n = BASE * 2; return <i>{n}</i>; }",
        // The props object or an accessor itself, uncalled.
        "import { createSignal } from 'solid-js';\nfunction A(props) { const [s] = createSignal(0); const t = props || s; return <i>{t}</i>; }",
    ] {
        assert_none(RULE, source);
    }
}

/// A signal nothing can write shows the only value it will ever have: a runtime oracle saw the
/// same DOM with the read inlined.
#[test]
fn a_signal_without_its_setter_not_reported() {
    for source in [
        "import { createSignal } from 'solid-js';\nfunction A() { const [mode] = createSignal('dark'); const m = mode(); return <i>{m}</i>; }",
        "import { createOptimistic } from 'solid-js';\nfunction A() { const [n] = createOptimistic(1); const doubled = n() * 2; return <i>{doubled}</i>; }",
        "import { createSignal } from 'solid-js';\nconst [flag] = createSignal();\nfunction A() { const f = flag(); return <i>{f}</i>; }",
    ] {
        assert_none("solid/reactivity", source);
    }
    for source in [
        // A setter, a derived signal (a function), a value that is no literal.
        "import { createSignal } from 'solid-js';\nfunction A() { const [mode, setMode] = createSignal('dark'); const m = mode(); return <i onClick={() => setMode('light')}>{m}</i>; }",
        "import { createSignal } from 'solid-js';\nfunction A(props) { const [mode] = createSignal(() => props.mode); const m = mode(); return <i>{m}</i>; }",
        "import { createSignal } from 'solid-js';\nfunction A(props) { const [mode] = createSignal(props.initial); const m = mode(); return <i>{m}</i>; }",
        "import { createMemo } from 'solid-js';\nfunction A(props) { const mode = createMemo(() => props.mode); const m = mode(); return <i>{m}</i>; }",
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
        "function Row(props) { const v = props.v; return <i>{v}</i>; }\nfunction App() { return <ul>{Row({ get v() { return v(); } })}</ul>; }",
        "const Row = ({ v }) => <i>{v}</i>;\nfunction App() { return <ul>{Row({ get v() { return v(); } })}</ul>; }",
        "function Row(props) { if (!props.on) return null; return <i />; }\nfunction App() { return <ul>{on() && Row({ on: on() })}</ul>; }",
    ] {
        for rule in rules {
            assert_none(rule, source);
        }
    }
    // Rendered as a tag, passed on, exported, called in setup code, in an attribute or in a
    // callback: a component.
    for source in [
        "function Row(props) { const v = props.v; return <i>{v}</i>; }\nfunction App() { return <ul>{Row({ v: 1 })}<Row v={v()} /></ul>; }",
        "function Row(props) { const v = props.v; return <i>{v}</i>; }\nfunction App() { return <ul>{Row({ v: 1 })}{render(Row)}</ul>; }",
        "export function Row(props) { const v = props.v; return <i>{v}</i>; }\nfunction App() { return <ul>{Row({ v: 1 })}</ul>; }",
        "function Row(props) { const v = props.v; return <i>{v}</i>; }\nfunction App() { const row = Row({ v: 1 }); return <ul>{row}</ul>; }",
        "function Row(props) { const v = props.v; return <i>{v}</i>; }\nfunction App() { return <Box head={Row({ v: 1 })} />; }",
        "function Row(props) { const v = props.v; return <i>{v}</i>; }\nfunction App() { return <ul>{items().map(() => Row({ v: 1 }))}</ul>; }",
        "function Row(props) { const v = props.v; return <i>{v}</i>; }\nfunction App() { return <ul>{/*@static*/ Row({ v: 1 })}</ul>; }",
    ] {
        assert_eq!(check("solid/reactivity", source).len(), 1, "{source}");
    }
}

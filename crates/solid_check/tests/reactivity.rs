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

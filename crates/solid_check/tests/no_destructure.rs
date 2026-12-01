mod support;
use support::*;

const RULE: &str = "solid/no-destructure";

#[test]
fn parameter() {
    let source = "function Greeting({ name }) { return <h1>Hello {name}</h1>; }";
    assert_eq!(spans(source, &check(RULE, source)), ["{ name }"]);
    assert_eq!(
        fixed(RULE, source),
        "function Greeting(props) { return <h1>Hello {props.name}</h1>; }"
    );
}

#[test]
fn arrow_with_types_renamed_and_quoted_keys() {
    let source = r#"const Card = ({ title: heading, "aria-label": label }: Props) => (
  <section aria-label={label}><h2>{heading}</h2></section>
);"#;
    assert_eq!(
        fixed(RULE, source),
        r#"const Card = (props: Props) => (
  <section aria-label={props["aria-label"]}><h2>{props.title}</h2></section>
);"#
    );
}

#[test]
fn shorthand_and_nested_functions() {
    let source = "function Item({ id, label }) {\n  const select = () => send({ id });\n  return <li onClick={select}>{label}</li>;\n}";
    assert_eq!(
        fixed(RULE, source),
        "function Item(props) {\n  const select = () => send({ id: props.id });\n  return <li onClick={select}>{props.label}</li>;\n}"
    );
}

#[test]
fn component_tag() {
    let source = "function Frame({ Icon }) { return <div><Icon size={2}></Icon></div>; }";
    assert_eq!(
        fixed(RULE, source),
        "function Frame(props) { return <div><props.Icon size={2}></props.Icon></div>; }"
    );
}

#[test]
fn reported_without_a_fix() {
    for source in [
        // A default, a rest, a nested pattern.
        "function A({ a = 1 }) { return <i>{a}</i>; }",
        "function A({ a, ...rest }) { return <i {...rest}>{a}</i>; }",
        "function A({ user: { name } }) { return <i>{name}</i>; }",
        // A computed key.
        "function A({ [key]: value }) { return <i>{value}</i>; }",
        // `props` already means something there.
        "function A({ a }) { const props = 1; return <i>{a}{props}</i>; }",
        "const props = {}; function A({ a }) { return <i>{a}{props.b}</i>; }",
        // A write.
        "function A({ a }) { a = 2; return <i>{a}</i>; }",
        // A parameter default.
        "function A({ a } = {}) { return <i>{a}</i>; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(diagnostics[0].suggestions.is_empty(), "{source}");
    }
}

#[test]
fn body() {
    let source = "function Greeting(props) {\n  const { name, title } = props;\n  return <h1>{title} {name}</h1>;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["{ name, title }"]);
    assert!(diagnostics[0].suggestions.is_empty());
}

#[test]
fn not_components() {
    for source in [
        // A callback's data item.
        "function List(props) { return <ul>{props.items.map(({ id }) => <li>{id}</li>)}</ul>; }",
        "const rows = items.map(({ id }) => <li>{id}</li>);",
        // A lowercase helper, a render prop.
        "function renderRow({ id }) { return <li>{id}</li>; }",
        "const row = ({ id }) => <li>{id}</li>;",
        "<Show when={x}>{({ id }) => <i>{id}</i>}</Show>;",
        // No JSX of its own.
        "function Store({ a }) { return () => <i>{a}</i>; }",
        "function format({ a }) { return a; }",
        // Two parameters.
        "function Pair({ a }, ref) { return <i>{a}</i>; }",
        // A destructure of something else in the body.
        "function A(props) { const { a } = store; return <i>{a}</i>; }",
        "function A(props) { const [local, rest] = splitProps(props, ['a']); return <i {...rest}>{local.a}</i>; }",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn hoc_argument_is_a_component() {
    let source = "export default Wrap(({ a }) => <i>{a}</i>);";
    assert_eq!(
        fixed(RULE, source),
        "export default Wrap((props) => <i>{props.a}</i>);"
    );
}

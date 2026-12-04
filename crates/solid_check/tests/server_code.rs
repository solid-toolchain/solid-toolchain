mod support;
use support::*;

/// JSX in a `"use server"` function, or a `"use server"` module, renders once on the server.
/// (`Array.from`: `solid/prefer-for` reports only a receiver proven an array.)
#[test]
fn server_code_is_not_checked() {
    let function = "const get = GET(async () => {\n  \"use server\";\n  const rows = await load();\n  return respond(() => <ul>{Array.from(rows.items).map((row) => <li>{row}</li>)}</ul>);\n});";
    assert_none("solid/prefer-for", function);
    let module = "\"use server\";\nexport function List(props) { const rows = props.rows; return <ul>{rows}</ul>; }";
    assert_none("solid/reactivity", module);
    // The same code outside a server function is reported.
    let client = "function List(props) { return <ul>{Array.from(props.rows).map((row) => <li>{row}</li>)}</ul>; }";
    assert_eq!(check("solid/prefer-for", client).len(), 1);
}

/// A function only server code calls renders on the server too, to a fixed point; one the
/// module exports, or that client code calls, does not.
#[test]
fn functions_only_server_code_calls() {
    let source = "function Comment(props) {\n  const label = props.label;\n  return <li>{label}<ul>{props.replies.map((r) => <Comment comment={r} />)}</ul></li>;\n}\nfunction markup(rows) { return <ul>{Array.from(rows()).map((row) => <li>{row}</li>)}</ul>; }\nfunction page(rows) { return <main>{markup(rows)}<Comment comment={rows()[0]} /></main>; }\nconst get = GET(async () => {\n  \"use server\";\n  return page(load);\n});";
    assert_none("solid/reactivity", source);
    assert_none("solid/prefer-for", source);
    let exported = source.replace("function markup", "export function markup");
    assert_eq!(check("solid/prefer-for", &exported).len(), 1);
    // A module (a file without `import` or `export` may be a classic script, where the facts
    // decide nothing).
    // (The client's tag passes `label` as a getter: a prop no tag passes is `undefined` at every
    // read, and one every tag passes plain keeps its value, which the per-prop constancy fact
    // proves.)
    let client = format!("export {{}};\n{source}\nconst view = <Comment label={{x.label}} />;");
    assert_eq!(check("solid/reactivity", &client).len(), 1);
}

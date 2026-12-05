//! Client dead-code removal counts each use once, and only when the code holding it goes (#206).
//!
//! The client build removes what only the replaced server functions used. A binding still used
//! must stay: dropped, the client throws a `ReferenceError` (`solid_equiv`'s
//! `tests/client_removal.rs` runs these shapes). Each source below declares `a`, which only a
//! server function reads, in a pattern position, with `helper` (imported) in its default, key or
//! initializer, and calls `helper` from client code too.

use solid_compile::{DirectivesOptions, transform_directives};

fn build(source: &str, client: bool) -> String {
    let options = DirectivesOptions {
        filename: Some("/project/src/module.ts"),
        root: Some("/project"),
        client,
        dev: false,
        directive: None,
        source_map: false,
        register: None,
        create: None,
    };
    transform_directives(source, &options)
        .unwrap_or_else(|error| panic!("{}: {source}", error.message))
        .code
}

/// `declaration` declares `a` (and maybe a statement around it), which only the server
/// function names: the client build keeps `helper` and its import, and drops `db`, the
/// server-only module, when the declaration reads it.
fn keeps_the_helper(declaration: &str) -> String {
    let db = if declaration.contains("db.") {
        "import { db } from \"./db.server\";\n"
    } else {
        ""
    };
    let source = format!(
        r#"import {{ helper }} from "./util";
{db}{declaration}
export async function list() {{ "use server"; return a; }}
export function client() {{ return helper(); }}
"#
    );
    let server = build(&source, false);
    assert!(server.contains(db.trim()), "{server}");
    let client = build(&source, true);
    assert!(
        client.contains("import { helper } from \"./util\""),
        "{declaration}\n{client}"
    );
    assert!(!client.contains("./db.server"), "{declaration}\n{client}");
    assert!(!client.contains("db."), "{declaration}\n{client}");
    client
}

/// #206 as filed, and every pattern position a default, a key or a nested pattern can hold
/// `helper` in: the removed element's code is counted once.
#[test]
fn a_removed_pattern_element_counts_its_uses_once() {
    for declaration in [
        // #206.
        "const { a = helper() } = db.find();",
        "const [a = helper()] = db.find();",
        // Nested patterns behind a default, and defaults inside nested patterns.
        "const { x: { a } = helper() } = db.find();",
        "const { x: { a = helper() } = {} } = db.find();",
        "const { x: [a = helper()] = [] } = db.find();",
        "const [[a = helper()] = []] = db.find();",
        "const [[a] = helper()] = db.find();",
        "const [{ a = helper() }] = db.find();",
        // Computed keys, alone and beside a default.
        "const { [helper()]: a } = db.find();",
        "const { [helper()]: a = helper() } = db.find();",
        // Rest elements holding a pattern.
        "const [...[a = helper()]] = db.find();",
        "const [...{ 0: a = helper() }] = db.find();",
        "const [, ...[, a = helper()]] = db.find();",
        // Holes before the element.
        "const [, a = helper()] = db.find();",
        // A nested default whose own default holds the helper too.
        "const { x: { a = helper() } = { a: helper() } } = db.find();",
        // Wherever the declaration sits: a block, a `switch` case, a label, an `if` body, a
        // `for` initializer.
        "{ const { a = helper() } = db.find(); }",
        "switch (0) { case 0: const [a = helper()] = db.find(); }",
        "l: var { a = helper() } = db.find();",
        "if (globalThis) var [a = helper()] = db.find();",
        "for (let [a = helper()] = db.find(); false; ) {}",
        // Several declarators, one emptied, one kept.
        "const { a = helper() } = db.find(), kept = 1;",
    ] {
        keeps_the_helper(declaration);
    }
}

/// The element goes from a pattern whose other bindings stay: its default counted once.
#[test]
fn a_pruned_element_beside_a_kept_one_counts_its_uses_once() {
    let source = r#"import { helper } from "./util";
const { a = helper(), b } = globalThis.source;
const [c = helper(), d] = globalThis.source;
export async function list() { "use server"; return [a, c]; }
export function client() { return [helper(), b, d]; }
"#;
    let client = build(source, true);
    assert!(
        client.contains("import { helper } from \"./util\""),
        "{client}"
    );
    assert!(
        client.contains("const { b } = globalThis.source;"),
        "{client}"
    );
    assert!(
        client.contains("const [, d] = globalThis.source;"),
        "{client}"
    );
}

/// A `for…of` head prunes its pattern element by element (the loop keeps `{}`); a catch
/// parameter, a parameter default and an assignment pattern go only with the code around
/// them.
#[test]
fn every_other_pattern_position_counts_its_uses_once() {
    for declaration in [
        // A loop's pattern: the loop stays, the element the server function's name (a global
        // there) shadows goes.
        "for (const { a = helper() } of [{}]) {}",
        "for (const [a = helper()] of [[]]) {}",
        "for (const { x: [a = helper()] = [] } of [{}]) {}",
        "for (const { a = helper() } in { k: 1 }) {}",
        // A catch parameter's default: never removed.
        "try { JSON.parse(\"\"); } catch ({ a = helper() }) {}",
        // A function only the server function called, with a parameter default.
        "function a({ x = helper() } = {}, [y = helper()] = []) { return [x, y, db.find()]; }",
        // An assignment pattern inside it.
        "function a() { let x; ({ x = helper() } = db.find()); [x = helper()] = [x]; return x; }",
        // An arrow's parameter default, a class field's initializer.
        "const a = ({ x = helper() } = {}) => [x, db.find()];",
        "class a { x = helper(); y = db.find(); }",
    ] {
        keeps_the_helper(declaration);
    }
}

/// A binding the client only writes leaves its pattern for a declarator of its own: the default
/// it leaves behind is counted once.
#[test]
fn a_rebound_binding_counts_its_default_once() {
    for declaration in [
        "let { a = helper() } = db.find();\nexport function reset() { a = 1; }",
        "let [a = helper()] = db.find();\nexport function reset() { a = 1; }",
        "let { x: { a = helper() } = {} } = db.find();\nexport function reset() { a = 1; }",
    ] {
        let client = keeps_the_helper(declaration);
        assert!(client.contains("let a;"), "{declaration}\n{client}");
        assert!(client.contains("a = 1"), "{declaration}\n{client}");
    }
}

/// A server function in a removed element's default is a generated `createServerReference`
/// call: removing it counts that read once, so the generated import stays for the other
/// reference.
#[test]
fn a_server_function_in_a_removed_default_counts_once() {
    for declaration in [
        "const [a = async () => { \"use server\"; return 1; }] = [];",
        "const { a = async () => { \"use server\"; return 1; } } = {};",
        "const { x: [a = async () => { \"use server\"; return 1; }] = [] } = {};",
    ] {
        let source = format!(
            "{declaration}\nexport const read = async () => {{ \"use server\"; return a; }};\n"
        );
        let client = build(&source, true);
        assert!(
            client.contains("import { createServerReference as createServerReference_1 }"),
            "{declaration}\n{client}"
        );
        assert!(
            client.contains("export const read = createServerReference_1("),
            "{declaration}\n{client}"
        );
    }
}

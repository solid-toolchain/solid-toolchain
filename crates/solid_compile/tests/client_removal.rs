//! Client dead-code removal counts each use once, and only when the code holding it goes (#206).
//!
//! The client build removes what only the replaced server functions used. A binding still used
//! must stay: dropped, the client throws a `ReferenceError` (`solid_equiv`'s
//! `tests/client_removal.rs` runs these shapes). Each source below declares `a`, which only a
//! server function reads, in a pattern position, with `helper` (imported) in its default, key or
//! initializer, and calls `helper` from client code too. A value sharing its name with a type
//! goes past the type as if it were not there (#219).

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

/// #219: a value sharing its name with a type (one merged symbol, the type declared first) goes
/// as if the type were not there: the type is erased, and its references are neither reads nor
/// writes. The type stays wherever it is still named.
#[test]
fn a_value_named_like_a_type_goes_past_it() {
    for declaration in [
        // #219 as filed.
        "type a = string;\nconst a = db.find();",
        "type a = string;\nconst { a = helper() } = db.find();",
        "interface a {}\nconst a = db.find();",
        "interface a { x: number }\nconst [a = helper()] = db.find();",
        // Ambient and exported types: `export type` exports the type alone.
        "declare interface a {}\nconst a = db.find();",
        "export type a = string;\nconst a = db.find();",
        "export interface a {}\nlet a = db.find();",
        // The type in the removed value's own annotation.
        "type a = { n: string };\nconst a: a = db.find();",
        "interface a { n: string }\nconst { a = helper() }: { a: a } = db.find();",
        // A class, both a type and a value, merged with an interface.
        "interface a { y: unknown }\nclass a { x = helper(); y = db.find(); }",
        // A function and its overload signature.
        "type a = () => unknown;\nfunction a(): unknown;\nfunction a(x?: unknown) { return [x, db.find()]; }",
        // A `.d.ts`-style ambient value: nothing runs, nothing to keep.
        "interface a {}\ndeclare const a: a;\nexport const n = 1;",
        // The type named by kept client code, and `typeof` the value in a kept type: both
        // erased.
        "type a = { n: unknown };\nconst a = db.find();\nexport const typed: a = { n: 1 };",
        "type a = string;\nconst a = db.find();\nexport type T = typeof a;",
        "interface a {}\nconst a = db.find();\nexport function typed(x: a): a { return x; }",
    ] {
        let client = keeps_the_helper(declaration);
        assert!(!client.contains("const a"), "{declaration}\n{client}");
        assert!(!client.contains("class a"), "{declaration}\n{client}");
        assert!(!client.contains("function a("), "{declaration}\n{client}");
    }
}

/// #219: past the type, a value the client still uses stays, and so does what it reads: a read,
/// `typeof` in a value position, an export of the merged name, a write (the binding stays
/// without its value).
#[test]
fn a_value_named_like_a_type_stays_while_used() {
    for (declaration, kept) in [
        (
            "type a = string;\nconst a = db.find();\nexport const read = () => a;",
            "const a = db.find()",
        ),
        (
            "type a = string;\nconst a = db.find();\nexport const kind = () => typeof a;",
            "const a = db.find()",
        ),
        (
            "interface a {}\nconst a = db.find();\nexport { a };",
            "const a = db.find()",
        ),
        (
            "interface a { y: unknown }\nclass a { y = db.find(); }\nexport const make = () => new a();",
            "class a",
        ),
        (
            "type a = string;\nlet a = db.find();\nexport function reset() { a = \"x\"; }",
            "let a;",
        ),
        (
            "interface a {}\nclass a { y = db.find(); }\nexport function reset() { a = class {}; }",
            "let a;",
        ),
    ] {
        let source = format!(
            "import {{ db }} from \"./db.server\";\n{declaration}\nexport async function list() {{ \"use server\"; return a; }}\n"
        );
        let client = build(&source, true);
        assert!(client.contains(kept), "{declaration}\n{client}");
        if kept == "let a;" {
            assert!(!client.contains("./db.server"), "{declaration}\n{client}");
        } else {
            assert!(client.contains("./db.server"), "{declaration}\n{client}");
        }
    }
}

/// #226: `import x = a.b` compiles to `var x = a.b`, a read of `a` the scoping leaves unresolved
/// when `a` is not a namespace (tsc rejects these): `a` stays in the client, and so does what it
/// reads.
#[test]
fn an_import_equals_keeps_what_it_names() {
    let mut failures = Vec::new();
    for declaration in [
        // #226 as filed, and its other shapes.
        "const a = { b: helper() };\nimport x = a.b;\nexport const use = () => x;",
        "interface a {}\nconst a = { b: helper() };\nimport x = a.b;\nexport const use = () => x;",
        "const a = helper();\nimport x = a;\nexport const use = () => x;",
        "const a = { b: helper() };\nexport import x = a.b;",
        "const a = { b: { c: helper() } };\nimport x = a.b.c;\nexport const use = () => x;",
        "let a = { b: helper() };\nimport x = a.b;\nexport const use = () => x;",
        "function a() { return helper(); }\nimport x = a;\nexport const use = () => x();",
        "class a { static b = helper(); }\nimport x = a.b;\nexport const use = () => x;",
    ] {
        let source = format!(
            "import {{ helper }} from \"./util\";\n{declaration}\nexport async function list() {{ \"use server\"; return a; }}\n"
        );
        let client = build(&source, true);
        let kept = declaration
            .lines()
            .find(|line| !line.starts_with("interface"))
            .unwrap();
        let kept = kept.split(['=', '{', '(']).next().unwrap().trim();
        if !client.contains(kept) || !client.contains("import { helper } from \"./util\"") {
            failures.push(format!("{kept}\n{declaration}\n{client}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// #226: the read goes to the binding the name resolves to from the declaration's
/// own scope.
#[test]
fn an_import_equals_reads_the_binding_its_scope_finds() {
    let cases = [
        // Inner `a` in a namespace: the module's `a` (only the server reads it) still goes.
        (
            "import { db } from \"./db.server\";\nconst a = { b: db.find() };\nnamespace N { const a = { b: 1 }; import x = a.b; export const y = x; }\nexport async function list() { \"use server\"; return a; }\n",
            false,
        ),
        // No inner `a`: the module's `a` is read by the namespace's import-equals and stays.
        (
            "import { db } from \"./db.server\";\nconst a = { b: db.find() };\nnamespace N { import x = a.b; export const y = x; }\nexport async function list() { \"use server\"; return a; }\n",
            true,
        ),
        // A namespace `a` (resolved): unchanged.
        (
            "import { db } from \"./db.server\";\nnamespace a { export const b = db.find(); }\nimport x = a.b;\nexport const use = () => x;\nexport async function list() { \"use server\"; return a; }\n",
            true,
        ),
    ];
    let mut failures = Vec::new();
    for (source, kept) in cases {
        let client = build(source, true);
        if client.contains("./db.server") != kept {
            failures.push(format!("kept={kept}\n{source}\n{client}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// #414: a removed element keeps its hole even at the end of the pattern. A `...rest` after it
/// collects the same items, and an iterator is stepped as often as before (a generator's code
/// between its yields, and when `return()` runs, are observable).
#[test]
fn a_removed_element_keeps_its_hole_at_the_end() {
    for (declarations, client_reads, kept) in [
        // A rest element after the removed one: without the hole, `r` takes `a`'s item.
        (
            "const [k, a, ...r] = globalThis.source;",
            "[k, r]",
            "const [k, , ...r] = globalThis.source;",
        ),
        (
            "const [a, ...r] = globalThis.source;",
            "r",
            "const [, ...r] = globalThis.source;",
        ),
        // The removed element last, over a generator: still two steps.
        (
            "function* items() { yield 1; yield 2; }\nconst [k, a] = items();",
            "k",
            "const [k, ,] = items();",
        ),
        (
            "const [k, , a] = globalThis.source;",
            "k",
            "const [k, , ,] = globalThis.source;",
        ),
        // Nested: the inner pattern keeps its hole too.
        (
            "const [[k, a], z] = globalThis.source;",
            "[k, z]",
            "const [[k, ,], z] = globalThis.source;",
        ),
    ] {
        let source = format!(
            "{declarations}\nexport async function list() {{ \"use server\"; return a; }}\nexport function client() {{ return {client_reads}; }}\n"
        );
        let client = build(&source, true);
        assert!(client.contains(kept), "{source}\n{client}");
    }
}

/// A pattern left with holes alone binds nothing: it goes with its initializer, as before.
#[test]
fn a_pattern_of_holes_alone_goes() {
    let source = "const [, a, ,] = globalThis.source;\nexport async function list() { \"use server\"; return a; }\n";
    let client = build(source, true);
    assert!(!client.contains("globalThis.source"), "{client}");
}

/// #419: a removed rest element stays as `...[]` while the pattern binds something else. A rest
/// drains the iterator and never calls `return()`; without it, destructuring stops after the
/// last element and calls it. A rest whose pattern partly survives keeps what survives.
#[test]
fn a_removed_rest_element_still_drains() {
    for (declarations, client_reads, kept) in [
        (
            "const [k, ...a] = globalThis.source;",
            "k",
            "const [k, ...[]] = globalThis.source;",
        ),
        (
            "const [k, ...[a]] = globalThis.source;",
            "k",
            "const [k, ...[]] = globalThis.source;",
        ),
        (
            "const [k, ...{ length: a }] = globalThis.source;",
            "k",
            "const [k, ...[]] = globalThis.source;",
        ),
        // Both the element and the rest removed: the hole and `...[]`.
        (
            "const [k, a, ...t] = globalThis.source;",
            "k",
            "const [k, , ...[]] = globalThis.source;",
        ),
        // Part of the rest's pattern survives.
        (
            "const [k, ...[a, b]] = globalThis.source;",
            "[k, b]",
            "const [k, ...[, b]] = globalThis.source;",
        ),
        (
            "const [k, ...{ length: a, 0: b }] = globalThis.source;",
            "[k, b]",
            "const [k, ...{ 0: b }] = globalThis.source;",
        ),
        // Nested.
        (
            "const [[k, ...a], z] = globalThis.source;",
            "[k, z]",
            "const [[k, ...[]], z] = globalThis.source;",
        ),
        // A loop's pattern stays even when it binds nothing: its rest still drains.
        (
            "for (const [a, ...t] of globalThis.source) globalThis.step();",
            "1",
            "for (const [, ...[]] of globalThis.source)",
        ),
    ] {
        let source = format!(
            "{declarations}\nexport async function list() {{ \"use server\"; return [a, typeof t]; }}\nexport function client() {{ return {client_reads}; }}\n"
        );
        let client = build(&source, true);
        assert!(client.contains(kept), "{source}\n{client}");
    }
}

/// #419: a pattern left with holes and `...[]` alone binds nothing: it goes with its
/// initializer, as when the rest was dropped.
#[test]
fn a_pattern_of_holes_and_an_emptied_rest_goes() {
    for declaration in [
        "const [a, ...t] = globalThis.source;",
        "const [...a] = globalThis.source;",
        "const [, a, ...[t]] = globalThis.source;",
    ] {
        let source = format!(
            "{declaration}\nexport async function list() {{ \"use server\"; return [a, typeof t]; }}\n"
        );
        let client = build(&source, true);
        assert!(!client.contains("globalThis.source"), "{source}\n{client}");
    }
}

/// #420: a pattern the user wrote binding nothing is not emptied by removal elsewhere in the
/// module: it stays, with its initializer (an iterator stepped, a call, a TypeError on `null`).
/// Nested in a pattern that keeps something, it stays too; nested in one that removal emptied,
/// it goes with it, as removed code.
#[test]
fn a_pattern_written_empty_stays() {
    for (declarations, kept) in [
        (
            "const [,] = globalThis.keep1();",
            "const [,] = globalThis.keep1();",
        ),
        (
            "const {} = globalThis.keep2();",
            "const {} = globalThis.keep2();",
        ),
        (
            "const [] = globalThis.keep3();",
            "const [] = globalThis.keep3();",
        ),
        (
            "let [, ,] = globalThis.keep4();",
            "let [, ,] = globalThis.keep4();",
        ),
        (
            "var {} = globalThis.keep5();",
            "var {} = globalThis.keep5();",
        ),
        (
            "const [...[]] = globalThis.keep6();",
            "const [...[]] = globalThis.keep6();",
        ),
        (
            "for (const {} = globalThis.keep7(); ;) break;",
            "for (const {} = globalThis.keep7();;)",
        ),
        (
            "const x = 1, {} = globalThis.keep8();",
            "{} = globalThis.keep8();",
        ),
        // Nested beside a removed element, in a pattern that keeps a binding.
        (
            "const [k, a, [,]] = globalThis.keep9();\nglobalThis.k = k;",
            "const [k, , [,]] = globalThis.keep9();",
        ),
        (
            "const { a, b: {}, c } = globalThis.keep10();\nglobalThis.c = c;",
            "const { b: {}, c } = globalThis.keep10();",
        ),
    ] {
        let source = format!(
            "const a = 1;\n{declarations}\nexport async function list() {{ \"use server\"; return a; }}\n"
        )
        .replace("const a = 1;\nconst [k, a,", "const [k, a,")
        .replace("const a = 1;\nconst { a,", "const { a,");
        let client = build(&source, true);
        assert!(client.contains(kept), "{source}\n{client}");
    }
    // Nested in a pattern removal emptied: it goes with its initializer, as removed code.
    let source = "const [b, [, ,], a] = globalThis.source;\nexport async function list() { \"use server\"; return [a, b]; }\n";
    let client = build(source, true);
    assert!(!client.contains("globalThis.source"), "{client}");
}

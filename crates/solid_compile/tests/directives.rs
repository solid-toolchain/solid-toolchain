//! `transform_directives` behaviour the differential harness cannot see: what goes to stderr.

#[path = "../../solid_check/tests/support/scaling.rs"]
mod scaling;

use solid_compile::{DirectivesOptions, Severity, transform_directives};

fn options(client: bool, dev: bool) -> DirectivesOptions<'static> {
    DirectivesOptions {
        filename: Some("/project/src/eval.ts"),
        root: Some("/project"),
        client,
        dev,
        directive: None,
        source_map: false,
        register: None,
        create: None,
    }
}

/// An optional call of `eval` is never a direct one (it reads the global scope alone), so the
/// pass compiles the module; client removal cannot tell, and skips.
const EVAL: &str = r#"
import { secret } from "./server-only";
export const run = async () => { "use server"; return secret; };
export const evaluate = (code: string) => eval?.(code);
"#;

/// The legacy pass printed this line with `eprintln!`; the host prints the warning the same way.
#[test]
fn an_optional_eval_call_skips_removal_with_a_warning_in_development() {
    let output = transform_directives(EVAL, &options(true, true)).unwrap();
    let warnings: Vec<_> = output
        .diagnostics
        .iter()
        .map(|d| (d.severity, d.message.as_str()))
        .collect();
    assert_eq!(
        warnings,
        [(
            Severity::Warning,
            "server-functions: skipping dead-code elimination for this module because it contains a direct eval() call"
        )]
    );
    assert!(output.code.contains("./server-only"), "{}", output.code);
}

#[test]
fn production_and_server_builds_do_not_warn() {
    for (client, dev) in [(true, false), (false, true), (false, false)] {
        let output = transform_directives(EVAL, &options(client, dev)).unwrap();
        assert!(output.diagnostics.is_empty(), "client={client} dev={dev}");
    }
}

/// The error of every build of `source` (named `filename`), which the pass rejects.
fn bails(source: &str, filename: &str) -> String {
    let mut messages = [false, true].map(|client| {
        let options = DirectivesOptions {
            filename: Some(filename),
            ..options(client, false)
        };
        match transform_directives(source, &options) {
            Ok(output) => panic!("compiled: {source}\n{}", output.code),
            Err(error) => error.message,
        }
    });
    assert_eq!(messages[0], messages[1], "{source}");
    std::mem::take(&mut messages[0])
}

/// Pass hygiene: a direct `eval` anywhere in a module with a server function could read the
/// bindings the pass adds or assign a declaration it turns into a `const`. The pass bails, in
/// both builds, at the first `eval` call.
#[test]
fn a_direct_eval_in_the_module_bails() {
    for (source, at) in [
        (
            "import { secret } from \"./server-only\";\nexport const run = async () => { \"use server\"; return secret; };\nexport const evaluate = (code: string) => eval(code);\n",
            "3:43",
        ),
        (
            "export const ping = async () => { \"use server\"; };\neval(\"1\");\n",
            "2:1",
        ),
        // Inside the server function itself, at module top level.
        (
            "const x = 41;\nexport const read = async () => { \"use server\"; return eval(\"x\"); };\n",
            "2:56",
        ),
        // A local binding named `eval` still makes a direct call.
        (
            "export const ping = async () => { \"use server\"; };\nexport function f(eval: any) { return eval(\"1\"); }\n",
            "2:39",
        ),
    ] {
        let message = bails(source, "/project/src/eval.ts");
        assert!(
            message.starts_with(&format!("/project/src/eval.ts:{at}: server functions cannot be compiled in a module that refers to `eval`")),
            "{message}"
        );
    }
}

/// An indirect `eval` reads the global scope alone; a module without a server function is
/// not rewritten at all.
#[test]
fn an_indirect_eval_or_no_server_function_compiles() {
    for source in [
        "export const run = async () => { \"use server\"; };\nexport const a = (0, eval)(\"1\") ?? globalThis.eval(\"1\");\n",
        "export const evaluate = (code: string) => eval(code);\nexport const s = \"use server\";\n",
        // Without the directive's text the module's scopes are not even built.
        "export const evaluate = (code: string) => eval(code);\n",
        "function run(n) {\n  if (n) { function helper() {} }\n  with (n) {}\n}\n",
    ] {
        for client in [false, true] {
            transform_directives(source, &options(client, false))
                .unwrap_or_else(|error| panic!("{}: {source}", error.message));
        }
    }
}

/// A module-level directive file adds top-level bindings and moves top-level declarations:
/// a direct `eval` there bails too.
#[test]
fn a_direct_eval_in_a_module_level_file_bails() {
    let source =
        "\"use server\";\nexport async function run(code: string) { return eval(code); }\n";
    let message = bails(source, "/project/src/eval.ts");
    assert!(
        message.contains(
            "2:50: server functions cannot be compiled in a module that refers to `eval`"
        ),
        "{message}"
    );
    let indirect =
        "\"use server\";\nexport async function run(code: string) { return (0, eval)(code); }\n";
    transform_directives(indirect, &options(false, false)).unwrap();
}

/// A `with` statement (sloppy code only) can resolve a name to its object's property.
#[test]
fn a_with_statement_bails() {
    let source = "var o = {};\nwith (o) { var x = 1; }\nasync function save() { \"use server\"; return x; }\n";
    let message = bails(source, "/project/src/module.js");
    assert!(message.starts_with("/project/src/module.js:2:1: server functions cannot be compiled in a module that uses `with`"), "{message}");
}

/// A classic script (no `import`, no `export`) with a server function bails (#197): the output
/// imports the runtime, so it is a module, strict, with a scope of its own. As written, a
/// function declared in a block may also be bound in its function (Annex B), one declared as
/// an `if` body or labelled (a syntax error in a module, and a server function there the pass
/// cannot extract), a sloppy function's `this`, a strict script's global `var`.
#[test]
fn a_classic_script_bails() {
    for (source, at) in [
        (
            "function run(n) {\n  if (n) { function helper() { return 1; } }\n  return typeof helper;\n}\nasync function save() { \"use server\"; }\n",
            "5:1",
        ),
        (
            "function pick(n) {\n  switch (n) {\n    case 1: async function save() { \"use server\"; return 1; }\n  }\n  return typeof save;\n}\n",
            "3:13",
        ),
        (
            "async function save(n) {\n  \"use server\";\n  { function inner() {} }\n  return typeof inner;\n}\n",
            "1:1",
        ),
        (
            "if (true) function helper() { return 1; }\nvar save = async function () { \"use server\"; return helper(); };\n",
            "2:12",
        ),
        ("lbl: function save() { \"use server\"; }\n", "1:6"),
        ("if (x) function save() { \"use server\"; }\n", "1:8"),
        (
            "function who() { return this; }\nasync function save() { \"use server\"; return who(); }\n",
            "2:1",
        ),
        (
            "\"use strict\";\nvar g = 1;\nasync function save() { \"use server\"; return globalThis.g; }\n",
            "3:1",
        ),
    ] {
        let message = bails(source, "/project/src/module.js");
        assert!(
            message.starts_with(&format!("/project/src/module.js:{at}: server functions cannot be compiled in a classic script: this file has no `import` or `export`")),
            "{message}"
        );
    }
    // CommonJS is not an ES module either: the runtime's `import` beside `require` and
    // `module.exports` (and its `if`-body declaration a syntax error).
    let source = "if (x) function helper() {}\nasync function save() { \"use server\"; return helper(); }\nmodule.exports = { save };\n";
    for file in ["/project/src/module.cjs", "/project/src/module.cts"] {
        let message = bails(source, file);
        assert!(
            message.starts_with(&format!(
                "{file}:2:1: server functions cannot be compiled in a classic script"
            )),
            "{message}"
        );
    }
}

/// A module is strict, and a function in a strict function has no Annex B binding either.
#[test]
fn a_strict_function_in_a_block_compiles() {
    for source in [
        "export function run(n) {\n  if (n) { function helper() { return 1; } }\n}\nexport async function save() { \"use server\"; }\n",
        "export {};\nfunction run(n) {\n  \"use strict\";\n  if (n) { function helper() { return 1; } }\n}\nasync function save() { \"use server\"; }\n",
    ] {
        both_builds(source);
    }
}

/// A classic script without a function the pass extracts is not rewritten: no error.
#[test]
fn a_classic_script_without_a_server_function_compiles() {
    for source in [
        "if (x) function helper() {}\nvar s = \"use server\";\n",
        "\"use server\";\nasync function save() {}\n",
    ] {
        for client in [false, true] {
            let options = DirectivesOptions {
                filename: Some("/project/src/module.js"),
                ..options(client, false)
            };
            transform_directives(source, &options)
                .unwrap_or_else(|error| panic!("{}: {source}", error.message));
        }
    }
}

/// The client build of a TypeScript `source`: the server function's helper (its function: a type
/// of its name stays), and its import, go.
fn client_drops_the_helper(source: &str, helper: &str) {
    let options = |client| DirectivesOptions {
        filename: Some("/project/src/module.ts"),
        ..options(client, false)
    };
    let server = transform_directives(source, &options(false)).unwrap().code;
    assert!(server.contains("./db.server"), "{server}");
    assert!(server.contains(&format!("function {helper}(")), "{server}");
    let client = transform_directives(source, &options(true)).unwrap().code;
    assert!(!client.contains("./db.server"), "{client}");
    assert!(!client.contains(&format!("function {helper}")), "{client}");
    assert!(!client.contains("db.run"), "{client}");
}

/// A helper with overload signatures is found by its first declaration, a signature: client
/// removal still drops the implementation, and its server-only import.
#[test]
fn an_overloaded_helper_leaves_the_client_build() {
    client_drops_the_helper(
        r#"import { db } from "./db.server";
function query(sql: string): string[];
function query(sql: string, limit: number): string[];
function query(sql: string, limit?: number) { return db.run(sql, limit); }
export async function list() { "use server"; return query("select *"); }
"#,
        "query",
    );
}

/// A helper whose name an interface declared before it shares (one merged symbol) leaves the
/// client build too: the interface is no declaration to remove.
#[test]
fn a_helper_named_as_an_interface_before_it_leaves_the_client_build() {
    client_drops_the_helper(
        r#"import { db } from "./db.server";
interface query { sql: string }
type Row = string[];
function query(sql: string): Row { return db.run(sql); }
export async function list() { "use server"; return query("select *"); }
"#,
        "query",
    );
}

/// Both builds of a TypeScript `source`, the server's first.
fn both_typescript_builds(source: &str) -> [String; 2] {
    [false, true].map(|client| {
        let options = DirectivesOptions {
            filename: Some("/project/src/module.ts"),
            ..options(client, false)
        };
        transform_directives(source, &options)
            .unwrap_or_else(|error| panic!("{}: {source}", error.message))
            .code
    })
}

/// A type sharing a value's name (one merged symbol, the type first) changes nothing about the
/// value's removal (#219): the client removes it as it removes the same value with no type. A
/// `let` a client function writes keeps its binding (gone, the write throws a ReferenceError),
/// though not its value; a class and a `const` only a server function reads go, whatever their
/// initializers do, as they go with no type. The server build keeps each.
#[test]
fn a_value_named_as_a_type_before_it_goes_as_without_the_type() {
    for (typed, untyped, kept, client_keeps) in [
        (
            r#"import { db } from "./db.server";
type query = () => string;
let query: query = () => db.run();
export async function list() { "use server"; return query(); }
export function reset() { query = () => "client"; }
"#,
            r#"import { db } from "./db.server";
let query: () => string = () => db.run();
export async function list() { "use server"; return query(); }
export function reset() { query = () => "client"; }
"#,
            "let query",
            Some(["let query: query;", "let query: () => string;"]),
        ),
        (
            r#"interface Helper { value: string }
class Helper {
  value = "";
  static { globalThis.dispatchEvent(new Event("ready")); }
}
export async function create() { "use server"; return new Helper(); }
"#,
            r#"class Helper {
  value = "";
  static { globalThis.dispatchEvent(new Event("ready")); }
}
export async function create() { "use server"; return new Helper(); }
"#,
            "class Helper",
            None,
        ),
        (
            r#"type token = number;
const token: token = globalThis.dispatchEvent(new Event("ready")) ? 1 : 0;
export async function fetchToken() { "use server"; return token; }
"#,
            r#"const token: number = globalThis.dispatchEvent(new Event("ready")) ? 1 : 0;
export async function fetchToken() { "use server"; return token; }
"#,
            "const token",
            None,
        ),
    ] {
        let [server, client] = both_typescript_builds(typed);
        let [_, untyped_client] = both_typescript_builds(untyped);
        assert!(server.contains(kept), "{server}");
        match client_keeps {
            // The written `let` keeps its binding, not its server-only value.
            Some([binding, untyped_binding]) => {
                assert!(client.contains(binding), "{client}");
                assert!(untyped_client.contains(untyped_binding), "{untyped_client}");
                assert!(!client.contains("./db.server"), "{client}");
            }
            None => {
                assert!(!client.contains(kept), "{client}");
                assert!(!untyped_client.contains(kept), "{untyped_client}");
            }
        }
        assert!(!client.contains("dispatchEvent"), "{client}");
    }
}

/// A function a namespace merges into is hoisted as itself (no `const` for the namespace to
/// declare twice), so the client build still drops it when only a server function called it,
/// and its server-only import; the namespace stays.
#[test]
fn a_helper_merged_with_a_namespace_leaves_the_client_build() {
    let [server, client] = both_typescript_builds(
        r#"import { db } from "./db.server";
function query(sql: string) {
  return db.run(sql);
}
namespace query {
  export const label = "q";
}
export async function list() { "use server"; return query("s"); }
"#,
    );
    assert!(server.contains("./db.server"), "{server}");
    assert!(server.contains("function query("), "{server}");
    assert!(server.contains("namespace query"), "{server}");
    assert!(!client.contains("./db.server"), "{client}");
    assert!(!client.contains("function query"), "{client}");
    assert!(client.contains("namespace query"), "{client}");
}

/// A block's or a `switch`'s own `query` is another binding than the one the server function
/// read: removal never looks past its type and overload signature for it, and the client write
/// to it keeps its binding (gone, the write throws a ReferenceError; the plain block lost it on
/// main).
#[test]
fn a_written_binding_of_the_helper_name_stays_in_the_client_build() {
    let switch = r#"const query = () => 1;
export async function list() { "use server"; return query(); }
export function reset() {
  switch (0) {
    case 0:
      type query = () => number;
      function query(): number;
      function query() { return 0; }
      (query as () => number) = () => 2;
  }
}
"#;
    let block = r#"const query = () => 1;
export async function list() { "use server"; return query(); }
export function reset() {
  {
    type query = () => number;
    function query(): number;
    function query() { return 0; }
    (query as () => number) = () => 2;
  }
}
"#;
    let plain = r#"const query = () => 1;
export async function list() { "use server"; return query(); }
export function reset() {
  {
    function query() { return 0; }
    query = () => 2;
  }
}
"#;
    let mut lost = Vec::new();
    for (name, source) in [("switch", switch), ("block", block), ("plain", plain)] {
        let [server, client] = both_typescript_builds(source);
        assert!(server.contains("query = () => 1"), "{server}");
        assert!(!client.contains("query = () => 1"), "{client}");
        assert!(client.contains("= () => 2"), "{client}");
        // The function itself, or its binding without it (`let query;` in its block).
        if !client.contains("function query() {") && !client.contains("let query;") {
            lost.push((name, client));
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

/// A lazy initializer reassigns its own binding: that write goes with the initializer, so the
/// binding and its server-only import leave the client build (an arrow, a function expression,
/// a cache binding beside it).
#[test]
fn a_self_reassigning_lazy_initializer_leaves_the_client_build() {
    let arrow = r#"import { connect } from "./db.server";
let getDb = () => { const d = connect(); getDb = () => d; return d; };
export async function list() { "use server"; return getDb().all(); }
"#;
    let function = r#"import { connect } from "./db.server";
let getDb = function () { const d = connect(); getDb = function () { return d; }; return d; };
export async function list() { "use server"; return getDb().all(); }
"#;
    let cache = r#"import { connect } from "./db.server";
let conn;
let getDb = () => { conn = connect(); getDb = () => conn; return conn; };
export async function list() { "use server"; return getDb().all(); }
"#;
    let mut leaked = Vec::new();
    for (name, source) in [("arrow", arrow), ("function", function), ("cache", cache)] {
        let [server, client] = both_typescript_builds(source);
        assert!(server.contains("./db.server"), "{server}");
        if client.contains("./db.server") || client.contains("getDb") || client.contains("conn") {
            leaked.push((name, client));
        }
    }
    assert!(leaked.is_empty(), "{leaked:#?}");
}

/// A binding only a client function writes keeps its binding, not its value, so `reset()`
/// still works and the server-only value and its import go: a `let` or `var` loses its
/// initializer (each of a `var` declared twice), a hoisted function or a class becomes `let`, a pattern's binding a declarator of
/// its own, and a `const` becomes `void 0` (its write still a TypeError).
#[test]
fn a_client_written_binding_loses_its_server_only_value() {
    for (declaration, write, kept) in [
        (
            "let query = () => db.find();",
            "query = () => null",
            "let query;",
        ),
        (
            "var query = () => db.find();",
            "query = () => null",
            "var query;",
        ),
        // A `var` declared twice loses every initializer, not only the first.
        (
            "var query: () => unknown;\nvar query: () => unknown = () => db.find();",
            "query = () => null",
            "var query: () => unknown;\nvar query: () => unknown;",
        ),
        (
            "var query = db.first();\nvar query = db.find();",
            "query = null",
            "var query;\nvar query;",
        ),
        (
            "function query() { return db.find(); }",
            "query = () => null",
            "let query;",
        ),
        (
            "class query { static find() { return db.find(); } }",
            "query = null as any",
            "let query;",
        ),
        (
            "let { query, other } = db.find(), tail = 1;",
            "query = other",
            "let { other } = db.find(), tail = 1, query;",
        ),
        (
            "const query = () => db.find();",
            "(query as any) = () => null",
            "const query = void 0;",
        ),
    ] {
        let source = format!(
            r#"import {{ db }} from "./db.server";
{declaration}
export async function list() {{ "use server"; return query; }}
export function reset() {{ {write}; }}
"#
        );
        let [server, client] = both_typescript_builds(&source);
        assert!(server.contains("./db.server"), "{server}");
        // A pattern's other binding the client reads keeps the initializer.
        if !declaration.contains("other") {
            assert!(!client.contains("./db.server"), "{client}");
            assert!(!client.contains("db.find()"), "{client}");
        }
        assert!(client.contains(kept), "{client}");
        assert!(client.contains(write), "{client}");
    }
}

/// A function a namespace merges into goes even when the client writes it: the namespace keeps
/// the binding (a `let` could not merge with it), as before.
#[test]
fn a_written_helper_merged_with_a_namespace_leaves_the_client_build() {
    let [_, client] = both_typescript_builds(
        r#"import { db } from "./db.server";
function query() { return db.find(); }
namespace query { export const label = "q"; }
export async function list() { "use server"; return query(); }
export function reset() { (query as any) = null; }
"#,
    );
    assert!(!client.contains("./db.server"), "{client}");
    assert!(!client.contains("function query"), "{client}");
    assert!(!client.contains("let query"), "{client}");
    assert!(client.contains("namespace query"), "{client}");
}

#[test]
fn a_filename_is_required() {
    let options = DirectivesOptions {
        filename: None,
        ..options(false, false)
    };
    let error = transform_directives("", &options).err().unwrap();
    assert_eq!(
        error.message,
        "transformDirectives requires a `filename` option (function IDs hash the file path)"
    );
}

/// n exports along one alias chain in a directive file: the export trace answers each name
/// once, so the server build is linear in n (PR #13 r2 B1: each export re-walked its chain).
#[test]
fn an_alias_chain_of_exports_is_linear() {
    scaling::assert_linear(
        "transform_directives alias chain",
        500,
        |n| {
            let mut source =
                String::from("\"use server\";\nexport async function a0() { return 0; }\n");
            for i in 1..=n {
                source.push_str(&format!("const a{i} = a{};\n", i - 1));
            }
            let names: Vec<String> = (1..=n).map(|i| format!("a{i}")).collect();
            source + &format!("export {{ {} }};\n", names.join(", "))
        },
        |source| {
            let output = transform_directives(source, &options(false, false)).unwrap();
            assert!(output.diagnostics.is_empty());
            output.code.len()
        },
    );
}

/// Both builds of `source` (with a `.js` name: no TypeScript), each free of early errors (a
/// name declared twice, a `const` read before it is declared is not one: the runtime half is
/// `solid_equiv`'s `tests/server_bubbling.rs`).
fn both_builds(source: &str) -> [String; 2] {
    [false, true].map(|client| {
        let options = DirectivesOptions {
            filename: Some("/project/src/module.js"),
            ..options(client, false)
        };
        let code = transform_directives(source, &options)
            .unwrap_or_else(|error| panic!("{}: {source}", error.message))
            .code;
        let allocator = oxc_allocator::Allocator::default();
        let parsed =
            oxc_parser::Parser::new(&allocator, &code, oxc_span::SourceType::mjs()).parse();
        assert!(
            parsed.diagnostics.is_empty(),
            "{:?}\n{code}",
            parsed.diagnostics
        );
        let checked = oxc_semantic::SemanticBuilder::new()
            .with_check_syntax_error(true)
            .build(&parsed.program);
        assert!(
            checked.diagnostics.is_empty(),
            "{:?}\n{code}",
            checked.diagnostics
        );
        code
    })
}

/// #74: a function declared in a `switch` case belongs to the whole `switch` block: another
/// case may call it. Bubbled into a `const` at the top of its own case, a call from another
/// case met it uninitialized. It stays a declaration.
#[test]
fn a_function_declared_in_a_case_stays_a_declaration() {
    let source = "export function run(n) {\n  switch (n) { case 0: return f(); case 1: function f() { return 1; } }\n}\nexport const s = async () => { \"use server\"; return 1; };\n";
    for code in both_builds(source) {
        assert!(!code.contains("const f ="), "{code}");
        assert!(code.contains("case 1: function f() {"), "{code}");
    }
}

/// A server function declared in a case is extracted, and its reference (module bindings
/// only) is hoisted into a block around the `switch`, where every case reads it.
#[test]
fn a_server_function_declared_in_a_case_is_hoisted_above_the_switch() {
    let source = "export function pick(n) {\n  switch (n) {\n    case 0: return save;\n    case 1: async function save() { \"use server\"; return 1; }\n    default: return save;\n  }\n}\n";
    for code in both_builds(source) {
        let reference = code
            .find("let save = createServerReference_1(")
            .expect(&code);
        let switch = code.find("switch (n)").expect(&code);
        assert!(reference < switch, "{code}");
        assert!(!code.contains("\"use server\""), "{code}");
    }
}

/// A case's function binding is writable: the server function's reference is hoisted as a
/// `let`, so a case that assigns the name before its declaration's case runs keeps working.
#[test]
fn a_case_binding_hoisted_above_the_switch_stays_writable() {
    let source = "export function run(n) {\n  switch (n) {\n    case 0: save = () => 2; return save();\n    case 1: async function save() { \"use server\"; return 1; }\n    default: return save;\n  }\n}\n";
    for code in both_builds(source) {
        assert!(
            code.contains("let save = createServerReference_1("),
            "{code}"
        );
        assert!(!code.contains("const save"), "{code}");
    }
}

/// A discriminant that refers to `eval` may read the scope around the `switch` by a name no
/// identifier spells: a `let` hoisted above the `switch` (`eval("save")`), or a binding
/// generated for the discriminant (`eval("typeof discriminant_1")`, `"undefined"` as written; a
/// TDZ error, or `"number"` from a case, with one); so may a direct `eval` in a case beside a
/// discriminant that names a hoisted function. Plain bubbling (a `const` at the top of its own
/// case) is no better: a sibling case meets it uninitialized. The pass bails.
#[test]
fn a_switch_beside_an_eval_bails() {
    for source in [
        "const save = 0;\nexport function run() {\n  switch (eval(\"save\")) {\n    case 0: return \"outer\";\n    default: async function save() { \"use server\"; } return \"inner\";\n  }\n}\n",
        "export function run() {\n  switch (eval(\"typeof discriminant_1\")) {\n    case \"undefined\": return \"outer\";\n    default: async function save() { \"use server\"; }\n  }\n}\n",
        "export function run() {\n  switch ((0, eval)(\"0\")) {\n    case 0: return eval(\"typeof discriminant_1\");\n    default: async function save() { \"use server\"; }\n  }\n}\n",
        "const save = 0;\nexport function run() {\n  switch (save) {\n    case 0: return eval(\"typeof discriminant_1\");\n    default: async function save() { \"use server\"; }\n  }\n}\n",
        // No direct call: a reference to `eval` alone, which the `switch`'s plan does not prove.
        "export function run(e) {\n  switch (e === eval) {\n    case true: return save;\n    default: async function save() { \"use server\"; }\n  }\n}\n",
    ] {
        let message = bails(source, "/project/src/module.js");
        assert!(
            message
                .contains("server functions cannot be compiled in a module that refers to `eval`"),
            "{message}"
        );
    }
}

/// #177: sloppy code may declare a name twice in a `switch` block; the last declaration is its
/// binding. Hoisting a server function above the `switch` (a `let`) left the other declaration
/// shadowing it (the call dispatched to the other function), and bubbling each case as a block
/// (a `const` at the top of each case) failed at load (a duplicate `const`). The pass bails:
/// with the directive on the last declaration, the first, or both, and beside a direct `eval`
/// or a `with` (the first answer is reported). Declaring a name twice in a `switch` is sloppy
/// code, so a classic script's (#197): that answers first.
#[test]
fn a_server_function_named_twice_in_the_cases_bails() {
    let case = |first: &str, second: &str| {
        format!(
            "function run() {{\n  switch (0) {{\n    case 0: return save();\n    case 1: function save() {{ {first}return 1; }}\n    case 2: function save() {{ {second}return 2; }}\n  }}\n}}\n"
        )
    };
    let directive = "\"use server\"; ";
    for (source, at) in [
        (case("", directive), "5:13"),
        (case(directive, ""), "4:13"),
        (case(directive, directive), "4:13"),
    ] {
        let message = bails(&source, "/project/src/module.js");
        assert!(
            message.starts_with(&format!(
                "/project/src/module.js:{at}: server functions cannot be compiled in a classic script"
            )),
            "{message}"
        );
    }
    let eval = case("", directive).replace("return save();", "return eval(\"save\")();");
    assert!(
        bails(&eval, "/project/src/module.js").contains(
            "3:20: server functions cannot be compiled in a module that refers to `eval`"
        )
    );
    let with = format!("with ({{}}) {{}}\n{}", case("", directive));
    assert!(
        bails(&with, "/project/src/module.js")
            .contains("1:1: server functions cannot be compiled in a module that uses `with`")
    );
}

/// A discriminant that reads a name hoisted above the `switch` reads the outer binding, as
/// written: it is evaluated first, outside the block that declares the hoisted one.
#[test]
fn a_discriminant_keeps_reading_the_outer_binding() {
    let source = "const save = 5;\nexport function pick(n) {\n  switch (save + n) {\n    case 6: async function save() { \"use server\"; return 1; }\n    default: return save;\n  }\n}\n";
    for code in both_builds(source) {
        let discriminant = code.find("const discriminant_1 = save + n;").expect(&code);
        let reference = code
            .find("let save = createServerReference_1(")
            .expect(&code);
        assert!(discriminant < reference, "{code}");
        assert!(code.contains("switch (discriminant_1)"), "{code}");
    }
}

/// #89 N3: a function declaration whose name a `var`, a parameter or another declaration of
/// its function also binds stays a declaration (a `const` beside them is a syntax error).
#[test]
fn a_name_bound_twice_keeps_its_declarations() {
    let source = "export function outer() {\n  var f = 1;\n  function f() { return 2; }\n  return f;\n}\nexport function last() {\n  function act() { return 2; }\n  function act() { return 3; }\n  return act;\n}\nexport const s = async () => { \"use server\"; };\n";
    for code in both_builds(source) {
        assert!(!code.contains("const f ="), "{code}");
        assert!(!code.contains("const act ="), "{code}");
    }
}

/// A server function whose name a parameter, a `var` or another function declaration of its
/// function binds: extracting it moves one declaration of the name, so the pass bails.
#[test]
fn a_server_function_bound_twice_bails() {
    for (source, name) in [
        (
            "export function param(save) {\n  async function save() { \"use server\"; return 1; }\n  return save;\n}\n",
            "save",
        ),
        (
            "export function last() {\n  function act() { return 2; }\n  async function act() { \"use server\"; return 3; }\n  return act;\n}\n",
            "act",
        ),
        (
            "export function overridden() {\n  async function act() { \"use server\"; return 1; }\n  function act() { return 2; }\n  return act;\n}\n",
            "act",
        ),
        (
            "export function late() {\n  var g = typeof h;\n  async function h() { \"use server\"; return 4; }\n  { var h = 5; }\n  return [g, h];\n}\n",
            "h",
        ),
    ] {
        let message = bails(source, "/project/src/module.js");
        assert!(
            message.contains(&format!("`{name}` is also bound there")),
            "{message}"
        );
    }
}

/// #89 N2: TypeScript erases an ambient declaration and a type, so neither is an export of a
/// module-level directive file: nothing registers them, and they are no error.
#[test]
fn erased_exports_are_not_registered() {
    let source = "\"use server\";\nexport declare const x = 1;\nexport declare function g(): void;\ninterface Shape { n: number }\ntype Alias = Shape;\nexport { Shape, type Alias as A };\nexport default interface Props {}\nexport async function real() { return 1; }\n";
    for client in [false, true] {
        let output = transform_directives(source, &options(client, false))
            .unwrap_or_else(|error| panic!("{}", error.message));
        assert!(!output.code.contains("\"x-"), "{}", output.code);
        assert!(output.code.contains("\"real-"), "{}", output.code);
    }
    // A merged class and interface export the class: still an error, as a class export is.
    let class = "\"use server\";\ninterface C { n: number }\nclass C {}\nexport { C };\n";
    assert!(transform_directives(class, &options(false, false)).is_err());
    // A type-only specifier is erased even where the name is a value: nothing registers it.
    let specifier = "\"use server\";\nconst n = 1;\nexport { type n };\nexport async function real() { return 1; }\n";
    for client in [false, true] {
        let output = transform_directives(specifier, &options(client, false))
            .unwrap_or_else(|error| panic!("{}", error.message));
        assert!(!output.code.contains("\"n-"), "{}", output.code);
        assert!(output.code.contains("\"real-"), "{}", output.code);
    }
    // An ambient value exported by name is a value TypeScript keeps: no binding to register.
    let ambient = "\"use server\";\ndeclare const y: () => void;\nexport { y };\n";
    assert!(transform_directives(ambient, &options(false, false)).is_err());
}

/// A type merged with a module-scoped `var` declared in a nested statement exports the `var`
/// (TypeScript keeps the export), which the trace cannot reach: still the unsupported-binding
/// error, never an export dropped from the client build.
#[test]
fn a_type_merged_with_a_nested_var_is_still_an_error() {
    for merged in [
        "\"use server\";\ntype run = number;\nif (true) { var run = async () => 7; }\nexport { run };\n",
        "\"use server\";\ninterface run { n: number }\nfor (var run of [async () => 7]) {}\nexport { run };\n",
        "\"use server\";\nimport type { run } from \"./types\";\ntry { var run = async () => 7; } finally {}\nexport { run };\n",
    ] {
        for client in [false, true] {
            let error = transform_directives(merged, &options(client, false))
                .err()
                .unwrap_or_else(|| panic!("accepted: {merged}"));
            assert!(error.message.contains("run"), "{}", error.message);
        }
    }
}

/// sol-pr13 P2, kept for #89: a JSX compile with the checks leaves a method's directive to the
/// server-function pass. A compile host attests nothing about that pass: a bare `transform`
/// defaults `serverDirective` without running `transformDirectives` (the directive does
/// nothing there, and the module runs as written), and where the pass runs (the Vite plugin)
/// it rejects the module before the JSX compile sees it.
#[test]
fn a_transform_with_checks_leaves_a_method_directive_to_the_pass() {
    use solid_compile::{DomOptions, Generate, TransformOptions, check::RuleSetting};
    let built_ins = solid_compile::default_built_ins();
    let options = TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some("input.jsx"),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins: &built_ins,
        lower_show: true,
        generate: Generate::Dom(DomOptions {
            module_name: "@solidjs/web",
            hydratable: false,
            context_to_custom_elements: true,
            omit_quotes: true,
            omit_attribute_spacing: true,
            inline_styles: true,
            omit_nested_closing_tags: false,
            omit_last_closing_tag: true,
            validate: true,
            wrap_conditionals: true,
            effect_wrapper: Some("effect"),
            dev: false,
            delegate_events: true,
            delegated_events: &[],
            memo_wrapper: Some("memo"),
            binding_names: false,
            location_base: None,
            component_names: false,
        }),
        passes: Default::default(),
    };
    let rules = [RuleSetting::new(
        solid_compile::check::rule("solid/valid-use-server").expect("the rule"),
        Severity::Warning,
    )];
    let source =
        "export const api = {\n  async read() {\n    \"use server\";\n    return 42;\n  },\n};\n";
    let output = solid_compile::transform_with_checks(source, &options, None, &rules).unwrap();
    let codes: Vec<_> = output.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.is_empty(), "{codes:?}");
}

/// n functions declared in `switch` cases (half of them server functions, hoisted above the
/// `switch`) and n names bound twice in one function body (a `var` in a nested block and a
/// declaration each), beside n server functions: each list is planned once and each var
/// scope's statements read once, so both builds are linear in n.
#[test]
fn switch_cases_and_names_bound_twice_are_linear() {
    let build = |n: usize| {
        let mut cases = String::new();
        let mut body = String::new();
        for i in 0..n {
            let directive = if i % 2 == 0 { "\"use server\"; " } else { "" };
            cases.push_str(&format!(
                "case {i}: async function c{i}() {{ {directive}return {i}; }}\n"
            ));
            body.push_str(&format!(
                "if (n) {{ var b{i} = {i}; }}\nasync function b{i}() {{ return {i}; }}\nasync function s{i}() {{ {directive}return {i}; }}\n"
            ));
        }
        format!(
            "export function pick(n) {{\nswitch (n) {{\n{cases}}}\n}}\nexport function bound(n) {{\n{body}return n;\n}}\n"
        )
    };
    for client in [false, true] {
        scaling::assert_linear(
            "transform_directives switch cases and names bound twice",
            200,
            build,
            |source| {
                let output = transform_directives(source, &options(client, false)).unwrap();
                output.code.len()
            },
        );
    }
}

/// The names a module writes are found in one walk: n server functions, each written, beside n
/// helpers, compile in both builds linearly in n (each server function's binding a `let`, each
/// helper a declaration).
#[test]
fn written_server_functions_are_found_once() {
    let build = |n: usize| {
        let mut source = String::from("export {};\n");
        for i in 0..n {
            source.push_str(&format!(
                "function h{i}() {{ return {i}; }}\nasync function s{i}() {{ \"use server\"; return h{i}(); }}\nexport function w{i}() {{ s{i} = null; h{i} = null; }}\n"
            ));
        }
        source
    };
    for client in [false, true] {
        scaling::assert_linear("transform_directives written names", 200, build, |source| {
            let output = transform_directives(source, &options(client, false)).unwrap();
            assert!(output.code.contains("let s0 ="), "{}", output.code);
            output.code.len()
        });
    }
}

/// #204: an anonymous default export's server function is extracted as the expression it then
/// is, named `anonymous` (as `export default async () => {}` is): the client build holds the
/// reference alone, without the body or what only it used; the server build registers it.
/// Development builds pass no devtools name for it.
#[test]
fn an_anonymous_default_export_is_extracted() {
    for (source, registered) in [
        (
            "import { db } from \"./db.server\";\nexport default async function () { \"use server\"; return db.secret(); }\n",
            "registerServerReference_1(\"anonymous-",
        ),
        (
            "import { db } from \"./db.server\";\nexport default async function* () { \"use server\"; yield db.secret(); }\n",
            "async function* () {",
        ),
        // Beside other server functions: ids in source order, the default's first.
        (
            "import { db } from \"./db.server\";\nexport default async function () { \"use server\"; return db.secret(); }\nexport const other = async () => { \"use server\"; return db.secret(); };\n",
            "export const other = createServerReference_1(serverFunction_2);",
        ),
    ] {
        for dev in [false, true] {
            let [server, client] = [false, true].map(|client| {
                transform_directives(source, &options(client, dev))
                    .unwrap_or_else(|error| panic!("{}: {source}", error.message))
                    .code
            });
            assert!(server.contains(registered), "{server}");
            assert!(
                server.contains("export default createServerReference_1(serverFunction_1);"),
                "{server}"
            );
            assert!(
                !server.contains("\"anonymous\")"),
                "no devtools name: {server}"
            );
            assert!(
                client.contains("export default createServerReference_1(\"anonymous-"),
                "{client}"
            );
            for leaked in ["db.server", "secret", "async"] {
                assert!(!client.contains(leaked), "{leaked}: {client}");
            }
        }
    }
}

/// The overload signatures of an extracted anonymous default export go with it (left in place,
/// each would be a second default export), so what the server function read leaves the client
/// build even where a signature read it too.
#[test]
fn an_anonymous_default_export_drops_its_signatures() {
    let source = "import { db } from \"./db.server\";\nexport default function (a?: number): Promise<void>;\nexport default function (a = db): Promise<void>;\nexport default async function (a: any) { \"use server\"; return db.run(a); }\n";
    let [server, client] = both_typescript_builds(source);
    for code in [&server, &client] {
        assert_eq!(code.matches("export default").count(), 1, "{code}");
    }
    assert!(!client.contains("db.server"), "{client}");
}

/// #205: a module-level directive file that exports through CommonJS (`module.exports`,
/// `exports`, TypeScript's `export =`) registered nothing while its client build exported
/// nothing. Both builds are an error, at the first such export.
#[test]
fn a_commonjs_export_of_a_module_level_file_bails() {
    for (source, file, at, name) in [
        (
            "\"use server\";\nasync function save() {}\nmodule.exports = { save };\n",
            "/project/src/module.cjs",
            "3:1",
            "module.exports",
        ),
        (
            "\"use server\";\nexports.save = async function () {};\nmodule.exports.other = 1;\n",
            "/project/src/module.cjs",
            "2:1",
            "exports",
        ),
        // A script: no `import`, no `export`.
        (
            "\"use server\";\nasync function save() {}\nObject.assign(module[\"exports\"], { save });\n",
            "/project/src/module.js",
            "3:15",
            "module.exports",
        ),
        (
            "\"use server\";\nasync function save(): Promise<void> {}\nexport = { save };\n",
            "/project/src/module.cts",
            "3:1",
            "export =",
        ),
        (
            "\"use server\";\nasync function save(): Promise<void> {}\nexport = { save };\n",
            "/project/src/module.ts",
            "3:1",
            "export =",
        ),
        // An ambient declaration is how TypeScript types CommonJS's own `module` and `exports`.
        (
            "\"use server\";\ndeclare const module: any;\nasync function save(): Promise<void> {}\nmodule.exports = { save };\n",
            "/project/src/module.cts",
            "4:1",
            "module.exports",
        ),
        (
            "\"use server\";\ndeclare var exports: any;\nexports.save = async function (): Promise<void> {};\n",
            "/project/src/module.cts",
            "3:1",
            "exports",
        ),
        // A UMD guard's `typeof` is no export; the write after it is.
        (
            "\"use server\";\nasync function save() {}\nif (typeof exports === \"object\") module.exports = { save };\n",
            "/project/src/module.js",
            "3:34",
            "module.exports",
        ),
        (
            "\"use server\";\nasync function save() {}\nexports = { save };\n",
            "/project/src/module.cjs",
            "3:1",
            "exports",
        ),
        (
            "\"use server\";\nasync function save() {}\nObject.defineProperty(exports, \"save\", { value: save });\n",
            "/project/src/module.cjs",
            "3:23",
            "exports",
        ),
    ] {
        let message = bails(source, file);
        assert!(
            message.starts_with(&format!(
                "{file}:{at}: a \"use server\" module must export its server functions as an ES module, and this file exports through CommonJS (`{name}`)"
            )),
            "{message}"
        );
    }
}

/// Neither name is CommonJS's in a file with ES module syntax (its ES exports register), nor
/// where the file binds it (a parameter, a `catch` parameter, a local, an import, `import x =
/// require()`), nor as a property, a key or text, nor in a `typeof` test alone; a script that
/// exports nothing registers nothing and is left a script (its client build empty).
#[test]
fn other_mentions_of_exports_compile() {
    for (source, file) in [
        // The review's: a `.cts` (not an ES module to the parser) with ES exports.
        (
            "\"use server\";\nfunction keys(exports: object) { return Object.keys(exports); }\nexport async function save(n: number) { return keys({ n }); }\n",
            "/project/src/module.cts",
        ),
        (
            "\"use server\";\nimport { module } from \"./m\";\nexport async function save() { return module.exports; }\n",
            "/project/src/module.cts",
        ),
        // ES exports beside a global `exports` (a runtime error as written, not a lost export).
        (
            "\"use server\";\nexport async function save() { return 1; }\nexports.x = 1;\n",
            "/project/src/module.cts",
        ),
        (
            "\"use server\";\nexport async function save() { return 1; }\nmodule.exports.x = 1;\n",
            "/project/src/module.mts",
        ),
        (
            "\"use server\";\nexport async function save() { return 1; }\nexports.x = 1;\n",
            "/project/src/module.js",
        ),
        // Bound by the file, in a script.
        (
            "\"use server\";\nfunction f(exports) { exports.x = 1; }\nasync function save() {}\n",
            "/project/src/module.cjs",
        ),
        (
            "\"use server\";\ntry { f(); } catch (exports) { exports.x = 1; }\n",
            "/project/src/module.cjs",
        ),
        (
            "\"use server\";\n{ const module = { exports: {} }; module.exports.x = 1; }\n",
            "/project/src/module.js",
        ),
        (
            "\"use server\";\nfunction g() { var exports = {}; exports.x = 1; return exports; }\n",
            "/project/src/module.js",
        ),
        (
            "\"use server\";\nimport exports = require(\"./x\");\nexports.run();\n",
            "/project/src/module.cts",
        ),
        // A feature test alone.
        (
            "\"use server\";\nconst cjs = typeof exports === \"object\" && typeof module.exports;\n",
            "/project/src/module.cjs",
        ),
        (
            "\"use server\";\nconst exports = { n: 1 };\nexport async function save() { return exports.n; }\n",
            "/project/src/module.js",
        ),
        (
            "\"use server\";\nconst o = { exports: 1, module: 2 };\nasync function save() { return o.exports + \"exports\"; }\n",
            "/project/src/module.js",
        ),
        (
            "\"use server\";\nasync function save() {}\n",
            "/project/src/module.cjs",
        ),
    ] {
        for client in [false, true] {
            let options = DirectivesOptions {
                filename: Some(file),
                ..options(client, false)
            };
            transform_directives(source, &options)
                .unwrap_or_else(|error| panic!("{}: {source}", error.message));
        }
    }
}

mod support;
use support::*;

const RULE: &str = "solid/no-invalid-server-capture";

/// eslint-plugin-solid 0.20.1's `no-invalid-server-capture` suite (MIT): every valid case
/// silent, every invalid one reported at the plugin's name.
#[test]
fn eslint_plugin_solid_suite() {
    let valid = [
        "import { db } from \"./db\";\nconst TABLE = \"users\";\nexport async function getUser(id) {\n  \"use server\";\n  const key = TABLE + \":\" + id;\n  const cached = await cache.get(key);\n  return cached || db.get(TABLE, id);\n}",
        "function Component(props) {\n  const [count, setCount] = createSignal(0);\n  const increment = () => setCount(count() + 1);\n  return increment;\n}",
        "export const fact = async function self(n) {\n  \"use server\";\n  return n <= 1 ? 1 : n * (await self(n - 1));\n};",
        "\"use server\";\nexport function makeCounter() {\n  let count = 0;\n  return async () => ++count;\n}",
        "function Component() {\n  const secret = 1;\n  const api = {\n    async leak() {\n      \"use server\";\n      return secret;\n    },\n  };\n  return api;\n}",
        "export async function outer(id) {\n  \"use server\";\n  const rows = await db.get(id);\n  const pick = async () => {\n    \"use server\";\n    return rows[0];\n  };\n  return pick();\n}",
        "function makeApi() {\n  interface User {\n    name: string;\n  }\n  return async (raw: unknown) => {\n    \"use server\";\n    return raw as User;\n  };\n}",
    ];
    for source in valid {
        assert_none(RULE, source);
    }
    let invalid = [
        (
            "function Component() {\n  const [count, setCount] = createSignal(0);\n  const save = async () => {\n    \"use server\";\n    return db.save(count());\n  };\n  return save;\n}",
            "count",
            "function",
        ),
        (
            "function makeGetter(table) {\n  return async (id) => {\n    \"use server\";\n    return db.get(table, id);\n  };\n}",
            "table",
            "function",
        ),
        (
            "if (DEV) {\n  const label = \"dev\";\n  window.save = async () => {\n    \"use server\";\n    return db.save(label);\n  };\n}",
            "label",
            "block",
        ),
        (
            "function Component(props) {\n  const upload = async (files) => {\n    \"use server\";\n    return Promise.all(files.map((file) => db.store(props.bucket, file)));\n  };\n  return upload;\n}",
            "props",
            "function",
        ),
    ];
    for (source, name, kind) in invalid {
        let diagnostics = check(RULE, source);
        assert_eq!(spans(source, &diagnostics), [name], "{source}");
        assert!(
            diagnostics[0].message.starts_with(&format!(
                "Server functions cannot capture '{name}' from an enclosing {kind}: "
            )),
            "{}",
            diagnostics[0].message
        );
    }
}

#[test]
fn every_capture_in_server_code() {
    // The function body is server-only code: reported there all the same.
    let source = r#"function make(table) {
  const local = 1;
  return async (id) => {
    "use server";
    return db.get(table, local, table);
  };
}"#;
    assert_eq!(
        spans(source, &check(RULE, source)),
        ["table", "local", "table"]
    );
}

#[test]
fn this_and_arguments() {
    let source =
        r#"function f() { return async () => { "use server"; return this.x + arguments[0]; }; }"#;
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["this", "arguments"]);
    assert!(
        diagnostics[0]
            .message
            .contains("Pass the value in as a parameter")
    );
    assert!(diagnostics[1].message.contains("Declare a rest parameter"));
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.suggestions.is_empty())
    );
}

#[test]
fn not_reported() {
    for source in [
        // A `function` binds its own `this`/`arguments`; so does one inside the arrow.
        r#"function f() { return async function () { "use server"; return this.x + arguments[0]; }; }"#,
        r#"function f() { return async () => { "use server"; return function () { return this; }; }; }"#,
        // A method's directive is `solid/valid-use-server`'s (the pass's other error).
        r#"function C() { const s = 1; return { async leak() { "use server"; return s; } }; }"#,
        // A nested arrow's own locals.
        r#"export async function f() { "use server"; return [1].map((x) => { const y = x; return y; }); }"#,
        // The directive's text is not a directive.
        r#"function f(a) { return async () => { const s = "use server"; return a; }; }"#,
        // The directive is its literal text: an escaped spelling is no directive, whatever
        // else the file holds (the pass neither extracts nor validates it).
        r#"export function make(x) { return async () => { "use\x20server"; return x; }; }"#,
        "// use server\nexport function make(x) { return async () => { \"use\\x20server\"; return x; }; }",
    ] {
        assert_none(RULE, source);
    }
}

/// The reviews' inputs (PR #29): what the pass now accepts is silent, what it now rejects is
/// reported, each at its token, as the pass's validator decides (the rule only exposes it).
#[test]
fn the_pass_s_decisions() {
    for source in [
        // A bubbled declaration's own recursive calls name the extracted function itself.
        "export function make() {\n  async function fib(n) {\n    \"use server\";\n    return n < 2 ? n : (await fib(n - 1)) + (await fib(n - 2));\n  }\n  return fib;\n}",
        // A reference that provably never runs.
        "export function dead(x) {\n  return async () => { \"use server\"; return false && x; };\n}",
        "export function dead(x) {\n  return async () => { \"use server\"; return 1; console.log(x); };\n}",
        // An arrow outside every function and class takes the module's `this` in place too.
        "export const top = () => async () => { \"use server\"; return this; };",
        "export const top = async () => { \"use server\"; return this; };",
    ] {
        assert_none(RULE, source);
    }
    for (source, reported) in [
        // A class's heritage, computed keys and decorators run with the enclosing `this`.
        (
            "export function o() { return async () => { \"use server\"; class X extends this.B {} return X; }; }",
            "this",
        ),
        (
            "export function make() {\n  return async () => {\n    \"use server\";\n    class Item { [this.key]() {} }\n    return Item;\n  };\n}",
            "this",
        ),
        // `new.target` and `super` do not parse where the function is extracted to.
        (
            "export function make() {\n  return async () => { \"use server\"; return new.target?.name; };\n}",
            "new.target",
        ),
        (
            "class A extends B { m() { return async () => { \"use server\"; return super.x; }; } }",
            "super",
        ),
        // A private name of a class around it.
        (
            "class Counter {\n  #count = 1;\n  make() {\n    return async (obj) => { \"use server\"; return obj.#count; };\n  }\n}",
            "#count",
        ),
        // `arguments` read by an arrow outside every function exists nowhere.
        (
            "export const top = async () => { \"use server\"; return arguments[0]; };",
            "arguments",
        ),
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(spans(source, &diagnostics), [reported], "{source}");
    }
    // The messages say where the value went missing.
    let at_module_level = check(
        RULE,
        "export const top = async () => { \"use server\"; return arguments[0]; };",
    );
    assert!(
        at_module_level[0].message.contains("outside a function"),
        "{}",
        at_module_level[0].message
    );
    let private = check(
        RULE,
        "class C { #n = 1; m() { return async (o) => { \"use server\"; return o.#n; }; } }",
    );
    assert!(
        private[0].message.contains("`#n`"),
        "{}",
        private[0].message
    );
}

/// An enclosing function's untyped `this` under `noImplicitThis` is TypeScript's TS2683 at the
/// same token: the rule asks the type layer (`Ask::Rejected` with TS2683) and stays silent where
/// TypeScript rejects that `this`. A typed receiver, an unchecked file and a run without a type
/// layer keep the report. `arguments` (no TypeScript error) is never asked.
/// A `.jsx` file with no `import` or `export`: the rule's constants fold it as the module the
/// compile makes of it (`solid_semantic::Values::compiled`), the pass's do not (it finds a
/// possible classic script opaque). Its dead-code proof is the pass's: `on` folds only once
/// the file says it is a module.
#[test]
fn a_classic_script_s_dead_code_is_the_pass_s() {
    let jsx = solid_kernel::SourceType::from_path("probe.jsx").unwrap();
    let body = "const on = false;\nconst v = <p />;\nfunction make(local) {\n  return async () => { \"use server\"; return on && local; };\n}\n";
    assert_eq!(
        spans(body, &check_in(RULE, body, false, jsx)),
        ["local"],
        "{body}"
    );
    // The same function exported: a module by its text, where the pass folds `on`.
    let module = body.replace("function make", "export function make");
    assert!(check_in(RULE, &module, false, jsx).is_empty(), "{module}");
}

#[test]
fn this_typescript_rejects_is_typescript_s() {
    use solid_check::types::{Answer, Ask};
    let source =
        r#"function f() { return async () => { "use server"; return this.x + arguments[0]; }; }"#;
    for (answer, reported) in [
        (Answer::No, vec!["this", "arguments"]),
        (Answer::Unknown, vec!["this", "arguments"]),
        (Answer::Yes, vec!["arguments"]),
    ] {
        let (diagnostics, pending) = check_typed(RULE, source, |ask, token| {
            assert_eq!((ask, token), (Ask::rejected(&[2683]).unwrap(), "this"));
            answer
        });
        assert_eq!(spans(source, &diagnostics), reported, "{answer:?}");
        assert_eq!(pending.len(), 1);
    }
    // Without a type layer: the report, as before.
    assert_eq!(spans(source, &check(RULE, source)), ["this", "arguments"]);
}

/// `arguments` in a class field initializer or static block and `super` outside the members
/// that bind it are JavaScript early errors, not captures (TypeScript's TS2662 and TS2660 at
/// the same token): the module does not parse (`solid/parse`), so the rule never sees it.
#[test]
fn early_errors_are_parse_errors_not_captures() {
    for (source, message) in [
        (
            "export class C { f = async () => { \"use server\"; return arguments.length; }; }",
            "'arguments' is not allowed in class field initializer",
        ),
        (
            "export class C { static { const f = async () => { \"use server\"; return arguments.length; }; } }",
            "'arguments' is not allowed in static initialization block",
        ),
        (
            "export const f = async () => { \"use server\"; return super.x; };",
            "'super' can only be referenced in members of derived classes or object literal expressions.",
        ),
    ] {
        let allocator = oxc_allocator::Allocator::default();
        let error = solid_syntax::parse_source(&allocator, source, oxc_span::SourceType::tsx())
            .err()
            .unwrap_or_else(|| panic!("parses: {source}"));
        assert_eq!(
            (error.code, error.message.as_str()),
            ("solid/parse", message)
        );
    }
}

/// `super` a marked arrow takes is its enclosing method's or class member's: the message says
/// so, not "an enclosing function".
#[test]
fn super_is_the_enclosing_member_s() {
    for source in [
        "class A extends B { m() { return async () => { \"use server\"; return super.x; }; } }",
        "class A extends B { f = async () => { \"use server\"; return super.x; }; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(spans(source, &diagnostics), ["super"], "{source}");
        assert!(
            diagnostics[0]
                .message
                .starts_with("Server functions cannot capture `super` from the enclosing method or class member: "),
            "{}",
            diagnostics[0].message
        );
    }
}

/// `arguments` read by an arrow outside every function is TypeScript's TS2304 (Cannot find
/// name) in a checked file, at the same token: the rule asks the type layer
/// (`Ask::Rejected` with TS2304) and stays silent where TypeScript rejects it. An unchecked file
/// and a run without a type layer keep the report.
#[test]
fn module_level_arguments_typescript_rejects_is_typescript_s() {
    use solid_check::types::{Answer, Ask};
    let source = "export const top = async () => { \"use server\"; return arguments[0]; };";
    for (answer, reported) in [
        (Answer::No, vec!["arguments"]),
        (Answer::Unknown, vec!["arguments"]),
        (Answer::Yes, vec![]),
    ] {
        let (diagnostics, pending) = check_typed(RULE, source, |ask, token| {
            assert_eq!((ask, token), (Ask::rejected(&[2304]).unwrap(), "arguments"));
            answer
        });
        assert_eq!(spans(source, &diagnostics), reported, "{answer:?}");
        assert_eq!(pending.len(), 1);
    }
    // An enclosing function's `arguments` is no TypeScript error: never asked.
    let source = r#"function f() { return async () => { "use server"; return arguments[0]; }; }"#;
    let (diagnostics, pending) = check_typed(RULE, source, |ask, _| panic!("asked {ask:?}"));
    assert_eq!(spans(source, &diagnostics), ["arguments"]);
    assert!(pending.is_empty());
}

/// A direct `eval` in a server function nested in a function, class or block is the pass's
/// capture error (the code it runs may name what extraction leaves behind): reported at the
/// call. At module level it is not.
#[test]
fn a_nested_direct_eval_is_reported() {
    let source =
        "export function make(x) { return async () => { \"use server\"; return eval(\"x\"); }; }";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["eval(\"x\")"]);
    assert!(
        diagnostics[0]
            .message
            .contains("cannot call `eval` directly"),
        "{}",
        diagnostics[0].message
    );
    assert_none(
        RULE,
        "const x = 1; export const read = async () => { \"use server\"; return eval(\"x\"); };",
    );
}

/// The gate review's false positives (B1) are silent, as the pass now accepts them: references
/// that provably never run, from literal constants (a template's cooked value included) and a
/// nested declaration nothing references. A template line continuation is the empty string,
/// so `|| x` reads `x` (C1): reported.
#[test]
fn the_gate_review_s_cases() {
    for body in [
        "while (false) { console.log(x) } return 42",
        "if (true) return 42; return x",
        "return /x/ ? 42 : x",
        "return `\\\n` && x",
        "function unused() { return x } return 42",
    ] {
        assert_none(
            RULE,
            &format!(
                "export function make(x) {{ return async () => {{ \"use server\"; {body} }}; }}"
            ),
        );
    }
    let source =
        "export function make(x) { return async () => { \"use server\"; return `\\\n` || x; }; }";
    assert_eq!(spans(source, &check(RULE, source)), ["x"]);
}

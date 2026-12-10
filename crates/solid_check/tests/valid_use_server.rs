//! `solid/valid-use-server`: eslint-plugin-solid 0.20.1's suite (MIT), narrowed to what the
//! server-function pass's facts decide, then the cases sol-pr13 found and their neighbours.

mod support;
use oxc_allocator::Allocator;
use solid_kernel::{Diagnostic, Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, RenderConfig};
use solid_semantic::server::ServerOptions;
use support::*;

const RULE: &str = "solid/valid-use-server";

/// The rule under `render`, with `directive` the analysis options' and `compiles` the host's.
fn check_host(
    source: &str,
    render: &RenderConfig,
    directive: &str,
    compiles: bool,
) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx())
        .unwrap_or_else(|error| panic!("{}: {source}", error.message));
    let options = AnalysisOptions {
        server: ServerOptions {
            directive,
            ..ServerOptions::default()
        },
        host: Host {
            render,
            compiles,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("a rule");
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
}

/// eslint-plugin-solid's valid cases, and its invalid ones this rule leaves alone (a near miss,
/// a template, a client wrapper: intent or identity is not a fact): none is reported.
#[test]
fn plugin_valid_and_uncovered() {
    for source in [
        "export const getUser = async (id) => {\n  \"use server\";\n  return db.get(id);\n};",
        "export async function getUser(id) {\n  \"use server\";\n  return db.get(id);\n}",
        "async function getUser(id) {\n  \"use strict\";\n  \"use server\";\n  return db.get(id);\n}",
        "const api = {\n  getUser: async function (id) {\n    \"use server\";\n    return db.get(id);\n  },\n};",
        "const mode = \"use server\";\nfunction describe() {\n  return \"use server\";\n}",
        "\"use server\";\nexport async function getUser(id) {\n  return db.get(id);\n}\nexport const listUsers = async () => db.all();",
        "import { query } from \"@solidjs/router\";\nexport const getUser = query(async (id) => {\n  \"use server\";\n  return db.get(id);\n}, \"user\");",
        "\"use server\";\nimport { query } from \"@solidjs/router\";\nexport async function setup() {\n  return query(async (id) => db.get(id), \"user\");\n}",
        // The pass rejects a re-export (`solid/server-function`): its error, not this rule's.
        "\"use server\";\nexport { helper } from \"./helpers\";",
        "\"use server\";\nexport { helper } from \"./helpers\";\nexport const n = 1;",
        "export async function outer() {\n  \"use server\";\n  const helpers = {\n    inner() {\n      \"use server\";\n      return 1;\n    },\n  };\n  return helpers.inner();\n}",
        // Uncovered (the plugin reports them).
        "async function getUser(id) {\n  `use server`;\n  return db.get(id);\n}",
        "async function getUser(id) {\n  \"use-server\";\n  return db.get(id);\n}",
        "\"use server\";\nimport { query } from \"@solidjs/router\";\nexport const getUser = query(async (id) => db.get(id), \"user\");",
        // sol-pr13 P1: Solid Core's `action` returns its function on the server.
        "\"use server\";\nimport { action } from \"solid-js\";\nexport const answer = action(async function* () { yield 42; });",
    ] {
        assert_none(RULE, source);
    }
}

#[test]
fn after_another_statement() {
    let source = "async function getUser(id) {\n  const table = \"users\";\n  \"use server\";\n  return db.get(table, id);\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["\"use server\";"]);
    assert!(diagnostics[0].suggestions.is_empty());
    let source = "async function getUser(id) {\n  log();\n  'use server'\n  return db.get(id);\n}";
    assert_eq!(spans(source, &check(RULE, source)), ["'use server'"]);
}

/// sol-pr13 P1 (ASI): reported, with no edit (deleting the line would join its neighbours).
#[test]
fn asi_neighbours_reported_without_edit() {
    let source = "function seed() { return (_callback?: () => void) => 2; }\nexport async function calc() {\n  const n = seed()\n  \"use server\";\n  (() => {})\n  return typeof n;\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["\"use server\";"]);
    assert!(diagnostics[0].suggestions.is_empty());
}

/// A module-level string after an import or a statement: reported, never moved (sol-pr13 P1:
/// the module's own statements run on the client).
#[test]
fn module_directive_after_statements() {
    for source in [
        "import { db } from \"./db\";\n\"use server\";\nexport async function getUser(id) {\n  return db.get(id);\n}",
        "globalThis.console.log(\"client setup\");\n\"use server\";\nexport async function answer() { return 42; }",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(spans(source, &diagnostics), ["\"use server\";"], "{source}");
        assert!(diagnostics[0].suggestions.is_empty());
    }
}

/// What is not the directive's text as a statement past a prologue: silent.
#[test]
fn not_misplaced() {
    for source in [
        // sol-pr13 P1: parenthesized, kept inert on purpose.
        "export function renderDocs() {\n  (\"use server\"); // inert\n  return \"docs\";\n}",
        // Without its semicolon the string is called: no statement of its own.
        "export async function calc() {\n  const n = seed()\n  \"use server\"\n  (() => {})\n  return typeof n;\n}",
        // An expression-bodied arrow returns the string.
        "export const f = () => \"use server\";\nexport const g = async (a = () => {}) => \"use server\";",
        // Escaped, another text, an operand.
        "function f() {\n  g();\n  \"use\\x20server\";\n}",
        "function f() {\n  g();\n  \"use server \";\n  \"use client\";\n  \"use server\" + x;\n}",
        // In server-only code it changes nothing.
        "export async function f() {\n  \"use server\";\n  g();\n  \"use server\";\n}",
        "\"use server\";\nimport { db } from \"./db\";\n\"use server\";\nexport async function f() {}",
    ] {
        assert_none(RULE, source);
    }
}

/// #89 N2: what TypeScript erases is no export, so the pass registers none of it: an ambient
/// declaration (`declare` drops its initializer's value too) or a type.
#[test]
fn erased_exports_are_not_registered() {
    for source in [
        "\"use server\";\nexport declare const x = 1;\nexport async function f() {}",
        "\"use server\";\nexport declare let flags: number[];\nexport async function f() {}",
        "\"use server\";\ninterface Shape { n: number }\nexport { Shape };\nexport async function f() {}",
        "\"use server\";\nexport default interface Props {}\nexport async function f() {}",
        // A type-only specifier of a value: erased, whatever the name binds.
        "\"use server\";\nconst n = 1;\nexport { type n };\nexport async function f() {}",
    ] {
        assert_none(RULE, source);
    }
}

/// The pass's own method error, under its message.
#[test]
fn methods_are_the_pass_error() {
    for (source, at) in [
        (
            "const api = {\n  async getUser(id) {\n    \"use server\";\n    return db.get(id);\n  },\n};",
            "async getUser(id) {\n    \"use server\";\n    return db.get(id);\n  }",
        ),
        (
            "class Api {\n  async getUser(id) {\n    \"use server\";\n    return db.get(id);\n  }\n}",
            "async getUser(id) {\n    \"use server\";\n    return db.get(id);\n  }",
        ),
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(spans(source, &diagnostics), [at], "{source}");
        assert_eq!(
            diagnostics[0].message,
            "A \"use server\" directive has no effect on a method: `getUser` is not extracted, so its body would still run wherever it is called, including in the browser. Assign a function to a property instead."
        );
    }
}

/// sol-pr13 P2: one owner. A compile leaves the method error to the server-function pass; the
/// other reports stay (no compile reports them). No compile host attests that the pass runs: a
/// bare `transform` defaults its directive without running `transformDirectives`, where the
/// directive does nothing, and the Vite plugin's pass rejects the module before the JSX compile.
#[test]
fn a_compile_leaves_the_method_error_to_the_pass() {
    let render = dom_render();
    let method =
        "const api = {\n  async getUser(id) {\n    \"use server\";\n    return 1;\n  },\n};";
    assert_eq!(check_host(method, &render, "use server", false).len(), 1);
    assert!(check_host(method, &render, "use server", true).is_empty());
    let export = "\"use server\";\nexport const LIMIT = 10;";
    assert_eq!(check_host(export, &render, "use server", true).len(), 1);
    let misplaced = "function f() {\n  g();\n  \"use server\";\n}";
    assert_eq!(check_host(misplaced, &render, "use server", true).len(), 1);
}

#[test]
fn non_function_exports() {
    let source = "\"use server\";\nexport const LIMIT = 10;\nexport async function getUsers() {\n  return db.all();\n}";
    let diagnostics = check(RULE, source);
    assert_eq!(spans(source, &diagnostics), ["10"]);
    assert!(diagnostics[0].suggestions.is_empty());
    let source = "\"use server\";\nexport default { version: 1 };";
    assert_eq!(spans(source, &check(RULE, source)), ["{ version: 1 }"]);
    // Traced through a local, as the pass traces it; one report per binding.
    let source = "\"use server\";\nconst names = [\"a\"];\nconst size = 1 + 1;\nexport { names, size as SIZE, size as S2 };\nexport const note = `x` as const;\nexport const neg = -1, flag = !0, n = null, re = /a/;";
    assert_eq!(
        spans(source, &check(RULE, source)),
        ["[\"a\"]", "1 + 1", "`x`", "-1", "!0", "null", "/a/"]
    );
}

/// What may be a function: silent.
#[test]
fn exports_that_may_be_functions() {
    for source in [
        "\"use server\";\nexport const a = make();\nexport const b = new Map();\nexport const c = x ? f : g;\nexport const d = f || g;\nexport const e = class {};\nexport const g2 = tag`x`;",
        "\"use server\";\nimport { f } from \"./f\";\nexport { f };",
        "\"use server\";\nexport type T = number;\nexport interface I {}",
    ] {
        assert_none(RULE, source);
    }
}

/// The host's directive: another text, and none where the host runs no pass or does not say.
#[test]
fn host_directive() {
    let custom = RenderConfig {
        server_directive: Known::Known(Some("use remote".to_owned())),
        ..dom_render()
    };
    let source =
        "\"use remote\";\nexport const n = 1;\nfunction f() {\n  g();\n  \"use remote\";\n}";
    assert_eq!(check_host(source, &custom, "use remote", false).len(), 1);
    let source = "function f() {\n  g();\n  \"use remote\";\n  \"use server\";\n}";
    assert_eq!(
        spans(source, &check_host(source, &custom, "use remote", false)),
        ["\"use remote\";"]
    );
    // A one-byte directive (sol-pr13 P2's `mentions`).
    let one = RenderConfig {
        server_directive: Known::Known(Some("s".to_owned())),
        ..dom_render()
    };
    let source = "function f() {\n  g();\n  \"s\";\n}";
    assert_eq!(check_host(source, &one, "s", false).len(), 1);
    let source =
        "\"use server\";\nexport const n = 1;\nfunction f() {\n  g();\n  \"use server\";\n}";
    for directive in [Known::Known(None), Known::Unknown] {
        let render = RenderConfig {
            server_directive: directive,
            ..dom_render()
        };
        assert!(check_host(source, &render, "use server", false).is_empty());
    }
}

/// Linear in the exports of a directive file and in misplaced statements (the pass's export
/// trace kept a list per export; sol-pr13 P2).
#[test]
fn linear() {
    support::scaling::assert_linear(
        "valid-use-server exports",
        500,
        |n| {
            let mut source = String::from("\"use server\";\n");
            for i in 0..n {
                source.push_str(&format!(
                    "export const v{i} = {i};\nexport {{ v{i} as w{i} }};\n"
                ));
            }
            source
        },
        |source| {
            assert_eq!(
                check(RULE, source).len(),
                source.matches("export const").count()
            )
        },
    );
    // n exports along one alias chain: each export's trace is answered once per name, not
    // re-walked from its start (PR #13 r2 B1).
    support::scaling::assert_linear("valid-use-server alias chain", 500, alias_chain, |source| {
        assert!(check(RULE, source).is_empty())
    });
    support::scaling::assert_linear(
        "valid-use-server misplaced",
        500,
        |n| {
            let mut source = String::from("export async function f() {\n  g();\n");
            for _ in 0..n {
                source.push_str("  \"use server\";\n");
            }
            source + "}\n"
        },
        |source| check(RULE, source).len(),
    );
}

/// A directive file whose n exports are one alias chain to a function.
fn alias_chain(n: usize) -> String {
    let mut source = String::from("\"use server\";\nexport async function a0() { return 0; }\n");
    for i in 1..=n {
        source.push_str(&format!("const a{i} = a{};\n", i - 1));
    }
    let names: Vec<String> = (1..=n).map(|i| format!("a{i}")).collect();
    source + &format!("export {{ {} }};\n", names.join(", "))
}

/// The directive's text in a nested block (eslint-plugin-solid's invalid #1; lane A, proven
/// with the official `transformDirectives`: nothing is extracted, the block's code stays in the
/// client bundle): a block has no prologue, so the string is never a directive.
#[test]
fn in_a_nested_block() {
    for source in [
        "async function getUser(id) {\n  if (id) {\n    \"use server\";\n    return db.get(id);\n  }\n}",
        "async function f() {\n  {\n    \"use server\";\n  }\n}",
        "async function f(xs) {\n  for (const x of xs) {\n    'use server';\n  }\n}",
        "async function f(k) {\n  switch (k) {\n    case 1:\n      \"use server\";\n  }\n}",
        "class A { static { \"use server\"; } }",
        "if (x) {\n  \"use server\";\n}",
        "try {\n  \"use server\";\n} catch {}",
        // The whole body of an `if`, a loop, a label (twin use-server-twin.mjs `single`).
        "export const Single = async () => {\n  if (true) \"use server\";\n};",
        "async function f(x) {\n  if (x) g(); else \"use server\";\n}",
        "async function f(xs) {\n  for (const x of xs) \"use server\";\n}",
        "async function f() {\n  while (0) 'use server';\n}",
        "async function f() {\n  l: \"use server\";\n}",
    ] {
        let diagnostics = check(RULE, source);
        assert_eq!(diagnostics.len(), 1, "{source}");
        assert!(
            diagnostics[0].message.contains("a nested block holds none"),
            "{}",
            diagnostics[0].message
        );
    }
    for source in [
        // The prologue of a function inside the block is one.
        "if (x) {\n  async function f() {\n    \"use server\";\n  }\n}",
        "{\n  const f = async () => {\n    \"use server\";\n  };\n}",
        // Parenthesized, a template, another text.
        "async function f() {\n  if (x) (\"use server\");\n}",
        "if (x) {\n  (\"use server\");\n  `use server`;\n  \"use client\";\n}",
        // In server-only code it changes nothing.
        "export async function f() {\n  \"use server\";\n  if (x) {\n    \"use server\";\n  }\n}",
    ] {
        assert_none(RULE, source);
    }
}

/// The rule in unchecked JavaScript (`source_type`), its pending cases resolved by `missing`
/// (the runtime link fact's answer to `Ask::MissingExport`).
fn imports_run(
    source: &str,
    source_type: SourceType,
    missing: solid_check::types::Answer,
    render: &RenderConfig,
) -> Vec<Diagnostic> {
    use solid_check::types::{Answer, Ask, TypeScope};
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, source_type).unwrap();
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unchecked,
            render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule(RULE).expect("a rule");
    let checked = solid_check::run_typed(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
        &solid_check::Shared::default(),
    );
    let mut diagnostics = checked.diagnostics;
    for case in &checked.pending {
        diagnostics.extend(
            case.resolve(|question| match question.ask {
                Ask::MissingExport => missing,
                _ => Answer::Unknown,
            })
            .iter()
            .cloned(),
        );
    }
    diagnostics
}

/// A server-function helper imported from `@solidjs/web` (eslint-plugin-solid's invalid #10;
/// lane A, proven: both compilers' builds fail with "No matching export", Node with a
/// `SyntaxError`): reported where the runtime link fact says the import does not link, the
/// module keeps a use, and TypeScript does not check the file (TS2305 there).
#[test]
fn a_server_function_helper_from_web() {
    use solid_check::types::Answer;
    let render = RenderConfig {
        server_directive: Known::Known(Some("use server".to_owned())),
        ..RenderConfig::UNKNOWN
    };
    let source = "\"use server\";\nimport { GET } from \"@solidjs/web\";\nexport const listUsers = GET(async () => db.all());";
    let reported = imports_run(source, SourceType::jsx(), Answer::Yes, &render);
    assert_eq!(spans(source, &reported), ["GET"]);
    assert!(
        reported[0]
            .message
            .contains("@solidjs/web/server-functions")
    );
    // Without the directive too: the import fails wherever it is written.
    let source = "import { createServerReference as ref } from \"@solidjs/web\";\nexport const f = ref(\"id\");";
    assert_eq!(
        spans(
            source,
            &imports_run(
                source,
                SourceType::jsx(),
                Answer::Yes,
                &RenderConfig::UNKNOWN
            )
        ),
        ["createServerReference as ref"]
    );
    for (source, source_type, missing) in [
        // The import links (an installed copy exports it): silent.
        (
            "import { GET } from \"@solidjs/web\";\nexport const f = GET(async () => 1);",
            SourceType::jsx(),
            Answer::No,
        ),
        (
            "import { GET } from \"@solidjs/web\";\nexport const f = GET(async () => 1);",
            SourceType::jsx(),
            Answer::Unknown,
        ),
        // The right module, another name, a type-only import, an unused one.
        (
            "import { GET } from \"@solidjs/web/server-functions\";\nexport const f = GET(async () => 1);",
            SourceType::jsx(),
            Answer::Yes,
        ),
        (
            "import { render } from \"@solidjs/web\";\nrender(() => 1, document.body);",
            SourceType::jsx(),
            Answer::Yes,
        ),
        (
            "import { GET } from \"@solidjs/web\";",
            SourceType::jsx(),
            Answer::Yes,
        ),
        // TypeScript checks the file: TS2305.
        (
            "import { GET } from \"@solidjs/web\";\nexport const f = GET(async () => 1);",
            SourceType::tsx(),
            Answer::Yes,
        ),
    ] {
        assert!(
            imports_run(source, source_type, missing, &render).is_empty(),
            "{source}"
        );
    }
    // Review lane-a F6: a namespace import links whatever it holds; calling a helper through
    // it calls `undefined` (the bundle replaces the member with `void 0`; loading the module
    // throws `(void 0) is not a function`).
    for (source, expected) in [
        (
            "import * as web from \"@solidjs/web\";\nexport const a = web.createServerReference();",
            "createServerReference",
        ),
        (
            "import * as web from \"@solidjs/web\";\nexport function f() { return new web.GET(); }",
            "GET",
        ),
    ] {
        let reported = imports_run(source, SourceType::jsx(), Answer::Yes, &render);
        assert_eq!(spans(source, &reported), [expected], "{source}");
        // What Solid 2 lacks, not when a throw comes (review 6 B10).
        assert!(
            reported[0].message.contains("no function to call"),
            "{source}"
        );
    }
    for (source, source_type, missing) in [
        // Optional, read without a call, another name, the right module, a link the resolver
        // does not deny, dead in every build, TypeScript (TS2339).
        (
            "import * as web from \"@solidjs/web\";\nexport const a = web.GET?.();",
            SourceType::jsx(),
            Answer::Yes,
        ),
        (
            "import * as web from \"@solidjs/web\";\nexport const a = typeof web.GET;",
            SourceType::jsx(),
            Answer::Yes,
        ),
        (
            "import * as web from \"@solidjs/web\";\nexport const a = web.render(() => 1, document.body);",
            SourceType::jsx(),
            Answer::Yes,
        ),
        (
            "import * as sf from \"@solidjs/web/server-functions\";\nexport const a = sf.GET(async () => 1);",
            SourceType::jsx(),
            Answer::Yes,
        ),
        (
            "import * as web from \"@solidjs/web\";\nexport const a = web.GET(async () => 1);",
            SourceType::jsx(),
            Answer::Unknown,
        ),
        (
            "import * as web from \"@solidjs/web\";\nif (false) web.GET(async () => 1);",
            SourceType::jsx(),
            Answer::Yes,
        ),
        (
            "import * as web from \"@solidjs/web\";\nexport const a = web.GET(async () => 1);",
            SourceType::tsx(),
            Answer::Yes,
        ),
    ] {
        assert!(
            imports_run(source, source_type, missing, &render).is_empty(),
            "{source}"
        );
    }
    // A value re-export is the same link, used or not (twin lint/reexport.jsx).
    for (source, expected) in [
        (
            "export { createServerReference } from \"@solidjs/web\";",
            "createServerReference",
        ),
        (
            "export { GET as get, render } from \"@solidjs/web\";",
            "GET as get",
        ),
    ] {
        let reported = imports_run(source, SourceType::jsx(), Answer::Yes, &render);
        assert_eq!(spans(source, &reported), [expected], "{source}");
    }
    for (source, missing) in [
        ("export { GET } from \"@solidjs/web\";", Answer::Unknown),
        (
            "export { GET } from \"@solidjs/web/server-functions\";",
            Answer::Yes,
        ),
        ("export { render } from \"@solidjs/web\";", Answer::Yes),
        ("export * from \"@solidjs/web\";", Answer::Yes),
    ] {
        assert!(
            imports_run(source, SourceType::jsx(), missing, &render).is_empty(),
            "{source}"
        );
    }
    // A type re-export is erased; TypeScript checks a .tsx file.
    for (source, source_type) in [
        (
            "export type { GET } from \"@solidjs/web\";",
            SourceType::tsx(),
        ),
        ("export { GET } from \"@solidjs/web\";", SourceType::tsx()),
    ] {
        assert!(
            imports_run(source, source_type, Answer::Yes, &render).is_empty(),
            "{source}"
        );
    }
    // An alias of Solid's specifiers: not the build's resolution.
    let aliased = RenderConfig {
        aliases: Known::Known(vec![solid_semantic::host::Alias::Text {
            find: "@solidjs/web".to_owned(),
            replacement: "./web".to_owned(),
        }]),
        ..render.clone()
    };
    let source = "import { GET } from \"@solidjs/web\";\nexport const f = GET(async () => 1);";
    assert!(imports_run(source, SourceType::jsx(), Answer::Yes, &aliased).is_empty());
}

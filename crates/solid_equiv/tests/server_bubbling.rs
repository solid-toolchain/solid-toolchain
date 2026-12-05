//! The server-function pass's rewrite of function declarations against Node and Solid 2.0.4's
//! runtime (`runner/server_modules.cjs`, no bundler): each module is loaded as written (its
//! directives do nothing in place), as `transformDirectives` builds it for the server and for
//! the client, and probed.
//!
//! - The server build behaves as the module as written: the same results, its server functions
//!   called through their references (in process).
//! - The client build loads, and its references carry the server build's ids.
//!
//! The shapes are #74's and #89's: a function declared in a `switch` case (a `const` at the top
//! of its own case was uninitialized for a call from another case), a server function there, a
//! discriminant reading a hoisted name, function declarations whose name a `var`, a parameter
//! or another declaration also binds (a `const` beside them is a syntax error), and the exports
//! TypeScript erases from a module-level directive file (registered, they threw at load), a
//! type-only specifier of a value among them. And the pre-PR review's: a discriminant that
//! reads a hoisted name through a direct `eval`, and a case that assigns a case's server
//! function (a `const` above the `switch` threw). And the second review's: an `eval` that could
//! read the discriminant's generated binding (in the discriminant, direct or indirect, or in a
//! case beside a discriminant naming a hoisted function), where the `switch` is now bubbled as
//! the reference transform does.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use solid_equiv::runner_dir;
use solidjs_compiler::{TransformDirectivesOptions, transform_directives};

struct Case {
    key: &'static str,
    source: &'static str,
    typescript: bool,
    /// What the module does, as written and in the server build.
    behavior: &'static str,
    /// The references' ids, in the server and the client build.
    ids: &'static str,
}

const CASES: &[Case] = &[
    Case {
        key: "case-call",
        source: "export function run(n) {\n  switch (n) { case 0: return f(); case 1: function f() { return 1; } }\n}\nexport const ping = async () => { \"use server\"; return \"pong\"; };\n",
        typescript: false,
        behavior: "async (m) => [m.run(0), m.run(1) ?? null, await m.ping()]",
        ids: "async (m) => [m.ping.id]",
    },
    Case {
        key: "case-server-function",
        source: "export function pick(n) {\n  switch (n) {\n    case 0: return save;\n    case 1: async function save() { \"use server\"; return 1; }\n    default: return save;\n  }\n}\n",
        typescript: false,
        behavior: "async (m) => [await m.pick(0)(), await m.pick(2)()]",
        ids: "async (m) => [m.pick(0).id, m.pick(2).id]",
    },
    Case {
        key: "discriminant",
        source: "const save = 5;\nexport function pick(n) {\n  label: switch (save + n) {\n    case 5: break label;\n    case 6: async function save() { \"use server\"; return 1; }\n    default: return save;\n  }\n  return 0;\n}\n",
        typescript: false,
        behavior: "async (m) => [m.pick(0), await m.pick(1)(), await m.pick(7)()]",
        ids: "async (m) => [m.pick(1).id]",
    },
    Case {
        key: "discriminant-eval",
        source: "const save = 0;\nexport function run(n) {\n  switch (eval(\"save\") + n) {\n    case 0: return \"outer\";\n    default: async function save() { \"use server\"; return 1; }\n    return save;\n  }\n}\n",
        typescript: false,
        behavior: "async (m) => [m.run(0), await m.run(1)()]",
        ids: "async (m) => [m.run(1).id]",
    },
    Case {
        key: "discriminant-eval-binding",
        source: "export function run() {\n  switch (eval(\"typeof discriminant_1\")) {\n    case \"undefined\": return \"outer\";\n    default: async function save() { \"use server\"; }\n  }\n}\n",
        typescript: false,
        behavior: "async (m) => [m.run()]",
        ids: "async (m) => [Object.keys(m)]",
    },
    Case {
        key: "indirect-eval-discriminant",
        source: "export function run() {\n  switch ((0, eval)(\"0\")) {\n    case 0: return eval(\"typeof discriminant_1\");\n    default: async function save() { \"use server\"; }\n  }\n}\n",
        typescript: false,
        behavior: "async (m) => [m.run()]",
        ids: "async (m) => [Object.keys(m)]",
    },
    Case {
        key: "case-eval-binding",
        source: "const save = 0;\nexport function run() {\n  switch (save) {\n    case 0: return eval(\"typeof discriminant_1\");\n    default: async function save() { \"use server\"; }\n  }\n}\n",
        typescript: false,
        behavior: "async (m) => [m.run()]",
        ids: "async (m) => [Object.keys(m)]",
    },
    Case {
        key: "case-assign",
        source: "export function run(n) {\n  switch (n) {\n    case 0: save = () => 2; return save();\n    case 1: async function save() { \"use server\"; return 1; }\n    default: return save;\n  }\n}\n",
        typescript: false,
        behavior: "async (m) => [m.run(0), await m.run(2)()]",
        ids: "async (m) => [m.run(2).id]",
    },
    Case {
        key: "bound-twice",
        source: "export function outer() { var f = 1; function f() { return 2; } return f; }\nexport function param(save) { async function save() { \"use server\"; return 1; } return save; }\nexport function last() { function act() { return 2; } async function act() { \"use server\"; return 3; } return act; }\nexport function overridden() { async function act() { \"use server\"; return 1; } function act() { return 2; } return act; }\nexport function late() { var g = typeof h; async function h() { \"use server\"; return 4; } var h = 5; return [g, h]; }\n",
        typescript: false,
        behavior: "async (m) => [m.outer(), await m.param(0)(), await m.last()(), m.overridden()(), m.late()]",
        ids: "async (m) => [m.param(0).id, m.last().id]",
    },
    Case {
        key: "erased-exports",
        source: "\"use server\";\nexport declare const limit = 10;\nexport declare function legacy(): void;\ninterface Shape { n: number }\ntype Alias = Shape;\nexport { Shape, type Alias as A };\nexport default interface Props {}\nexport async function area(s: Shape) { return s.n * 2; }\n",
        typescript: true,
        behavior: "async (m) => [Object.keys(m).sort(), await m.area({ n: 2 })]",
        ids: "async (m) => [Object.keys(m).sort(), m.area.id]",
    },
    Case {
        key: "type-only-specifier",
        source: "\"use server\";\nconst n = 1;\nexport { type n };\nexport async function f() { return n; }\n",
        typescript: true,
        behavior: "async (m) => [Object.keys(m).sort(), await m.f()]",
        ids: "async (m) => [Object.keys(m).sort(), m.f.id]",
    },
];

fn compile(case: &Case, client: bool) -> String {
    let extension = if case.typescript { "ts" } else { "js" };
    let options = TransformDirectivesOptions {
        filename: Some(format!("/app/src/{}.{extension}", case.key)),
        root: Some("/app".into()),
        mode: Some(if client { "client" } else { "server" }.into()),
        ..Default::default()
    };
    transform_directives(case.source.to_owned(), Some(options))
        .unwrap_or_else(|error| panic!("{}: {}", case.key, error.reason))
        .code
}

fn run(modules: &[serde_json::Value]) -> Vec<String> {
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("server_modules.cjs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(serde_json::to_string(modules).unwrap().as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let results: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    results
        .iter()
        .map(|result| result["result"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_server_build_behaves_as_written_and_the_client_build_agrees_on_ids() {
    let mut modules = Vec::new();
    for case in CASES {
        let server = compile(case, false);
        let client = compile(case, true);
        let module = |code: &str, build: &str, probe: &str| {
            serde_json::json!({
                "key": case.key,
                "code": code,
                "build": build,
                "typescript": case.typescript,
                "probe": probe,
            })
        };
        modules.push(module(case.source, "server", case.behavior));
        modules.push(module(&server, "server", case.behavior));
        modules.push(module(&server, "server", case.ids));
        modules.push(module(&client, "client", case.ids));
    }
    let results = run(&modules);
    let mut failures = Vec::new();
    for (case, results) in CASES.iter().zip(results.chunks(4)) {
        let [written, server, server_ids, client_ids] = results else {
            unreachable!("four runs a case");
        };
        if !written.starts_with("ok ") || server != written {
            failures.push(format!(
                "{}: as written {written}, server build {server}",
                case.key
            ));
        }
        if !server_ids.starts_with("ok [") || client_ids != server_ids {
            failures.push(format!(
                "{}: server ids {server_ids}, client ids {client_ids}",
                case.key
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

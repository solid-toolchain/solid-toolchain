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
//! discriminant reading a hoisted name, a function declaration whose name a `var` also binds (a
//! `const` beside it is a syntax error), and the exports TypeScript erases from a module-level
//! directive file (registered, they threw at load), a type-only specifier of a value among them.
//! And the pre-PR review's: a case that assigns a case's server function (a `const` above the
//! `switch` threw). And #193's: a function declaration the pass does not extract, which a
//! module of an import cycle calls before this one runs, or which the module assigns (as a
//! `const` it was uninitialized then, or threw), or a TypeScript namespace merges into; a
//! server function the module assigns.
//!
//! Where a binding the pass adds or a declaration it moves could be observed (pass hygiene:
//! `solid_semantic::server::hygiene`), the pass bails: both builds are the error, and the
//! module as written is probed only to show that it is valid code. Those shapes are #177's (a
//! sloppy `switch` declaring a server function's name twice, which loaded with a duplicate
//! `const` or dispatched to the other declaration), a direct `eval` (in a discriminant reading a
//! hoisted name or the discriminant's generated binding, in a case, or anywhere in the module),
//! a `with`, a classic script (#197: the output imports the runtime, so it is a module; a
//! function declared in a block, as an `if` body or labelled, `this`, a strict script's
//! globals), and a server function whose name a parameter, a `var`, another declaration of its
//! function or a TypeScript namespace binds.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use solid_equiv::runner_dir;
use solidjs_compiler::{TransformDirectivesOptions, transform_directives};

struct Case {
    key: &'static str,
    source: &'static str,
    typescript: bool,
    /// Untouched modules written beside it (`main.mjs`), by file name: an import cycle.
    siblings: &'static [(&'static str, &'static str)],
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
        siblings: &[],
        behavior: "async (m) => [m.run(0), m.run(1) ?? null, await m.ping()]",
        ids: "async (m) => [m.ping.id]",
    },
    Case {
        key: "case-server-function",
        source: "export function pick(n) {\n  switch (n) {\n    case 0: return save;\n    case 1: async function save() { \"use server\"; return 1; }\n    default: return save;\n  }\n}\n",
        typescript: false,
        siblings: &[],
        behavior: "async (m) => [await m.pick(0)(), await m.pick(2)()]",
        ids: "async (m) => [m.pick(0).id, m.pick(2).id]",
    },
    Case {
        key: "discriminant",
        source: "const save = 5;\nexport function pick(n) {\n  label: switch (save + n) {\n    case 5: break label;\n    case 6: async function save() { \"use server\"; return 1; }\n    default: return save;\n  }\n  return 0;\n}\n",
        typescript: false,
        siblings: &[],
        behavior: "async (m) => [m.pick(0), await m.pick(1)(), await m.pick(7)()]",
        ids: "async (m) => [m.pick(1).id]",
    },
    Case {
        key: "case-assign",
        source: "export function run(n) {\n  switch (n) {\n    case 0: save = () => 2; return save();\n    case 1: async function save() { \"use server\"; return 1; }\n    default: return save;\n  }\n}\n",
        typescript: false,
        siblings: &[],
        behavior: "async (m) => [m.run(0), await m.run(2)()]",
        ids: "async (m) => [m.run(2).id]",
    },
    Case {
        key: "bound-twice",
        source: "export function outer() { var f = 1; function f() { return 2; } return f; }\nexport const ping = async () => { \"use server\"; return \"pong\"; };\n",
        typescript: false,
        siblings: &[],
        behavior: "async (m) => [m.outer(), await m.ping()]",
        ids: "async (m) => [m.ping.id]",
    },
    // An indirect `eval` (optional calls included) reads the global scope alone: no bail.
    Case {
        key: "indirect-eval",
        source: "const secret = 1;\nexport const read = async () => { \"use server\"; return secret; };\nexport const global = () => [(0, eval)(\"typeof secret\"), eval?.(\"typeof read\")];\n",
        typescript: false,
        siblings: &[],
        behavior: "async (m) => [await m.read(), m.global()]",
        ids: "async (m) => [m.read.id]",
    },
    Case {
        key: "erased-exports",
        source: "\"use server\";\nexport declare const limit = 10;\nexport declare function legacy(): void;\ninterface Shape { n: number }\ntype Alias = Shape;\nexport { Shape, type Alias as A };\nexport default interface Props {}\nexport async function area(s: Shape) { return s.n * 2; }\n",
        typescript: true,
        siblings: &[],
        behavior: "async (m) => [Object.keys(m).sort(), await m.area({ n: 2 })]",
        ids: "async (m) => [Object.keys(m).sort(), m.area.id]",
    },
    Case {
        key: "type-only-specifier",
        source: "\"use server\";\nconst n = 1;\nexport { type n };\nexport async function f() { return n; }\n",
        typescript: true,
        siblings: &[],
        behavior: "async (m) => [Object.keys(m).sort(), await m.f()]",
        ids: "async (m) => [Object.keys(m).sort(), m.f.id]",
    },
    // #193: a function declaration the pass does not extract stays one, hoisted. A module of
    // an import cycle calls it while this one has not run yet (a `const` was uninitialized
    // then: a ReferenceError at load), a default export included.
    Case {
        key: "cycle",
        source: "import { fromB } from \"./b.mjs\";\nfunction helper() { return \"helper\"; }\nexport function api() { return helper(); }\nexport default function named() { return \"default\"; }\nexport async function save() { \"use server\"; return api(); }\nexport const seen = fromB;\n",
        typescript: false,
        siblings: &[(
            "b.mjs",
            "import named, { api } from \"./main.mjs\";\nexport const fromB = [api(), named()];\n",
        )],
        behavior: "async (m) => [m.seen, await m.save()]",
        ids: "async (m) => [m.save.id]",
    },
    // #193: a write to a function declaration's binding (a `const` threw a TypeError), and to a
    // server function's (its binding is a `let`).
    Case {
        key: "assign",
        source: "export function helper() { return 1; }\nexport async function save() { \"use server\"; return helper(); }\nexport function patch() { helper = () => 2; return helper(); }\n",
        typescript: false,
        siblings: &[],
        behavior: "async (m) => [await m.save(), m.patch(), await m.save(), m.helper()]",
        ids: "async (m) => [m.save.id]",
    },
    Case {
        key: "assign-server-function",
        source: "export async function save() { \"use server\"; return 1; }\nexport function swap() { save = async () => 2; }\n",
        typescript: false,
        siblings: &[],
        behavior: "async (m) => [await m.save(), m.swap(), await m.save()]",
        ids: "async (m) => [m.save.id]",
    },
    // A TypeScript namespace merged into a function declaration: TypeScript assigns the
    // function's binding (esbuild rejected the `const` beside it: "already been declared").
    Case {
        key: "namespace-helper",
        source: "export function helper() { return 1; }\nexport namespace helper { export const x = 2; }\nexport async function save() { \"use server\"; return helper() + helper.x; }\n",
        typescript: true,
        siblings: &[],
        behavior: "async (m) => [await m.save(), m.helper.x]",
        ids: "async (m) => [m.save.id]",
    },
];

/// A module the pass bails on: both builds are the error.
struct Bail {
    key: &'static str,
    source: &'static str,
    /// A classic (sloppy) script: no `import`, no `export`, loaded as one.
    script: bool,
    typescript: bool,
    /// What the module does as written.
    behavior: &'static str,
    /// What the error says.
    error: &'static str,
}

const ISSUE_177: &str = "function run() {\n  switch (0) {\n    case 0: return save();\n    case 1: function save() { return 1; }\n    case 2: function save() { \"use server\"; return 2; }\n  }\n}\n";

const BAILS: &[Bail] = &[
    // #177 and its variants: the directive on the last declaration, the first, both; beside
    // a direct `eval`, beside a `with`. Declaring a name twice in a `switch` is sloppy code, so
    // a classic script's (#197).
    Bail {
        key: "177",
        source: ISSUE_177,
        script: true,
        typescript: false,
        behavior: "async (m) => [m.run()]",
        error: "in a classic script",
    },
    Bail {
        key: "177-first",
        source: "function run() {\n  switch (0) {\n    case 0: return save();\n    case 1: function save() { \"use server\"; return 1; }\n    case 2: function save() { return 2; }\n  }\n}\n",
        script: true,
        typescript: false,
        behavior: "async (m) => [m.run()]",
        error: "in a classic script",
    },
    Bail {
        key: "177-both",
        source: "function run() {\n  switch (0) {\n    case 0: return save();\n    case 1: function save() { \"use server\"; return 1; }\n    case 2: function save() { \"use server\"; return 2; }\n  }\n}\n",
        script: true,
        typescript: false,
        behavior: "async (m) => [m.run()]",
        error: "in a classic script",
    },
    Bail {
        key: "177-eval",
        source: "function run() {\n  switch (0) {\n    case 0: return eval(\"save\")();\n    case 1: function save() { return 1; }\n    case 2: function save() { \"use server\"; return 2; }\n  }\n}\n",
        script: true,
        typescript: false,
        behavior: "async (m) => [m.run()]",
        error: "refers to `eval`",
    },
    Bail {
        key: "177-with",
        source: "function run(o) {\n  with (o) {\n    switch (0) {\n      case 0: return save();\n      case 1: function save() { return 1; }\n      case 2: function save() { \"use server\"; return 2; }\n    }\n  }\n}\n",
        script: true,
        typescript: false,
        behavior: "async (m) => [m.run({}), m.run({ save: () => 3 })]",
        error: "uses `with`",
    },
    // A classic script (#197): the output imports the runtime, so it is a module. A sloppy
    // script's function declared in a block is also bound in its function (Annex B).
    Bail {
        key: "annex-b",
        source: "function run(n) {\n  if (n) { function helper() { return 1; } }\n  return [typeof helper, save];\n}\nasync function save() { \"use server\"; return 2; }\n",
        script: true,
        typescript: false,
        behavior: "async (m) => [m.run(0)[0], m.run(1)[0]]",
        error: "in a classic script",
    },
    Bail {
        key: "annex-b-case",
        source: "function pick(n) {\n  switch (n) {\n    case 1: async function save() { \"use server\"; return 1; }\n  }\n  return typeof save;\n}\n",
        script: true,
        typescript: false,
        behavior: "async (m) => [m.pick(0), m.pick(1)]",
        error: "in a classic script",
    },
    // A direct `eval`: around a `switch` (a hoisted name, the discriminant's binding), or
    // anywhere in the module (a function declaration turned into a `const`).
    Bail {
        key: "discriminant-eval",
        source: "const save = 0;\nexport function run(n) {\n  switch (eval(\"save\") + n) {\n    case 0: return \"outer\";\n    default: async function save() { \"use server\"; return 1; }\n    return save;\n  }\n}\n",
        script: false,
        typescript: false,
        behavior: "async (m) => [m.run(0), typeof m.run(1)]",
        error: "refers to `eval`",
    },
    Bail {
        key: "discriminant-eval-binding",
        source: "export function run() {\n  switch (eval(\"typeof discriminant_1\")) {\n    case \"undefined\": return \"outer\";\n    default: async function save() { \"use server\"; }\n  }\n}\n",
        script: false,
        typescript: false,
        behavior: "async (m) => [m.run()]",
        error: "refers to `eval`",
    },
    Bail {
        key: "case-eval-binding",
        source: "const save = 0;\nexport function run() {\n  switch (save) {\n    case 0: return eval(\"typeof discriminant_1\");\n    default: async function save() { \"use server\"; }\n  }\n}\n",
        script: false,
        typescript: false,
        behavior: "async (m) => [m.run()]",
        error: "refers to `eval`",
    },
    Bail {
        key: "module-eval",
        source: "export async function save() { \"use server\"; return 1; }\nexport function helper() { return 2; }\nexport function patch(code) { return eval(code); }\n",
        script: false,
        typescript: false,
        behavior: "async (m) => [m.patch(\"helper = () => 3; helper()\"), m.helper()]",
        error: "refers to `eval`",
    },
    // A server function whose name a parameter, a `var` or another function declaration of its
    // function binds.
    Bail {
        key: "param-twice",
        source: "export function param(save) { async function save() { \"use server\"; return 1; } return save; }\n",
        script: false,
        typescript: false,
        behavior: "async (m) => [await m.param(0)()]",
        error: "`save` is also bound there",
    },
    Bail {
        key: "declared-twice-last",
        source: "export function last() { function act() { return 2; } async function act() { \"use server\"; return 3; } return act; }\n",
        script: false,
        typescript: false,
        behavior: "async (m) => [await m.last()()]",
        error: "`act` is also bound there",
    },
    Bail {
        key: "declared-twice-overridden",
        source: "export function overridden() { async function act() { \"use server\"; return 1; } function act() { return 2; } return act; }\n",
        script: false,
        typescript: false,
        behavior: "async (m) => [m.overridden()()]",
        error: "`act` is also bound there",
    },
    Bail {
        key: "var-twice",
        source: "export function late() { var g = typeof h; async function h() { \"use server\"; return 4; } var h = 5; return [g, h]; }\n",
        script: false,
        typescript: false,
        behavior: "async (m) => [m.late()]",
        error: "`h` is also bound there",
    },
    // #197: declared as an `if` body or labelled (a syntax error in the module the output is),
    // a helper or a server function (which the pass could not extract: its body stayed, in
    // both builds); `this` in a sloppy function, a strict script's global `var`.
    Bail {
        key: "script-if-helper",
        source: "if (true) function helper() { return 1; }\nvar save = async function () { \"use server\"; return helper(); };\n",
        script: true,
        typescript: false,
        behavior: "async (m) => [await m.save()]",
        error: "in a classic script",
    },
    Bail {
        key: "script-label-helper",
        source: "lbl: function helper() { return 1; }\nvar save = async function () { \"use server\"; return helper(); };\n",
        script: true,
        typescript: false,
        behavior: "async (m) => [await m.save()]",
        error: "in a classic script",
    },
    Bail {
        key: "script-if-site",
        source: "if (true) function save() { \"use server\"; return \"secret\"; }\n",
        script: true,
        typescript: false,
        behavior: "async (m) => [m.save()]",
        error: "in a classic script",
    },
    Bail {
        key: "script-label-site",
        source: "lbl: function save() { \"use server\"; return \"secret\"; }\n",
        script: true,
        typescript: false,
        behavior: "async (m) => [m.save()]",
        error: "in a classic script",
    },
    Bail {
        key: "script-this",
        source: "function who() { return this === undefined ? \"strict\" : \"sloppy\"; }\nasync function save() { \"use server\"; return who(); }\n",
        script: true,
        typescript: false,
        behavior: "async (m) => [await m.save()]",
        error: "in a classic script",
    },
    Bail {
        key: "script-strict-global",
        source: "\"use strict\";\nvar g = 1;\nasync function save() { \"use server\"; return typeof globalThis.g; }\n",
        script: true,
        typescript: false,
        behavior: "async (m) => [await m.save()]",
        error: "in a classic script",
    },
    // A TypeScript namespace merged into a server function: TypeScript assigns its binding,
    // which holds the reference now.
    Bail {
        key: "namespace-server-function",
        source: "export async function save() { \"use server\"; return 1; }\nexport namespace save { export const x = 2; }\n",
        script: false,
        typescript: true,
        behavior: "async (m) => [await m.save(), m.save.x]",
        error: "`save` is also bound there",
    },
];

fn compile(key: &str, source: &str, typescript: bool, client: bool) -> Result<String, String> {
    let extension = if typescript { "ts" } else { "js" };
    let options = TransformDirectivesOptions {
        filename: Some(format!("/app/src/{key}.{extension}")),
        root: Some("/app".into()),
        mode: Some(if client { "client" } else { "server" }.into()),
        ..Default::default()
    };
    transform_directives(source.to_owned(), Some(options))
        .map(|output| output.code)
        .map_err(|error| error.reason)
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

fn module(key: &str, code: &str, build: &str, typescript: bool, probe: &str) -> serde_json::Value {
    serde_json::json!({
        "key": key,
        "code": code,
        "build": build,
        "typescript": typescript,
        "script": false,
        "probe": probe,
    })
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_server_build_behaves_as_written_and_the_client_build_agrees_on_ids() {
    let mut modules = Vec::new();
    for case in CASES {
        let build = |client| {
            compile(case.key, case.source, case.typescript, client)
                .unwrap_or_else(|error| panic!("{}: {error}", case.key))
        };
        let (server, client) = (build(false), build(true));
        let module = |code: &str, build: &str, probe: &str| {
            let mut module = module(case.key, code, build, case.typescript, probe);
            if !case.siblings.is_empty() {
                let siblings = case
                    .siblings
                    .iter()
                    .map(|&(name, code)| (name.to_owned(), code.into()));
                module["siblings"] = serde_json::Map::from_iter(siblings).into();
            }
            module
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

/// Each bailed module runs as written (it is valid code whose behavior the pass would have
/// changed), and both builds are the error.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn observable_rewrites_bail_in_both_builds() {
    let mut failures = Vec::new();
    let mut modules = Vec::new();
    for bail in BAILS {
        for client in [false, true] {
            match compile(bail.key, bail.source, bail.typescript, client) {
                Ok(code) => {
                    failures.push(format!("{} (client {client}): compiled\n{code}", bail.key))
                }
                Err(error) if !error.contains(bail.error) => {
                    failures.push(format!("{} (client {client}): {error}", bail.key));
                }
                Err(_) => {}
            }
        }
        let mut written = module(
            bail.key,
            bail.source,
            "server",
            bail.typescript,
            bail.behavior,
        );
        written["script"] = bail.script.into();
        modules.push(written);
    }
    for (bail, written) in BAILS.iter().zip(run(&modules)) {
        if !written.starts_with("ok ") {
            failures.push(format!("{}: as written {written}", bail.key));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #177 as the issue ran it: as written, `run()` is the last declaration's.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn issue_177_runs_as_written() {
    let mut written = module("177", ISSUE_177, "server", false, "async (m) => [m.run()]");
    written["script"] = true.into();
    assert_eq!(run(&[written]), ["ok [2]"]);
}

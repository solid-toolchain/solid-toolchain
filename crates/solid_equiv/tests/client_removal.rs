//! Client dead-code removal against Node and Solid 2.0.4's runtime (`runner/server_modules.cjs`,
//! no bundler): #206 and every pattern position a use can sit in. Each module declares `a`, which
//! only a server function reads, in a pattern position, with `helper` (from `./util.mjs`) in its
//! default, key or initializer, and calls `helper` from client code too. Before #206's fix the
//! removed element's default was counted twice, `helper` reached zero, and its import went: the
//! client build threw a `ReferenceError`. Beside them, #219: a value sharing its name with a
//! TypeScript type, which the client kept (and the server-only module with it).
//!
//! Every module is built for the client and the server, in production and development, as
//! JavaScript and as TypeScript, and run:
//!
//! - as written (its directives do nothing in place), its client function and its server
//!   function called;
//! - each server build, which behaves the same;
//! - each client build, whose client function gives the same result, beside a `./db.server.mjs`
//!   that throws when loaded: the server-only module, and the code reading it, is still gone
//!   from the client (its text is checked too).
//!
//! A TypeScript-only module (#219's) runs as written with its types stripped, and in the four
//! TypeScript builds: the JavaScript ones cannot parse it.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use solid_equiv::runner_dir;
use solidjs_compiler::{TransformDirectivesOptions, transform_directives};

/// The declarations of `a` (with what surrounds it), each a module of its own.
const SHAPES: &[&str] = &[
    // #206 as filed.
    "const { a = helper() } = db.find();",
    "const [a = helper()] = db.find();",
    // Nested patterns behind a default, and defaults inside nested patterns.
    "const { x: { a } = helper() } = db.find();",
    "const { y: { a } = helperObject() } = db.find();",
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
    // Beside a kept declarator, and beside a kept element.
    "const { a = helper() } = db.find(), kept = 1;",
    "const { a = helper(), z } = { z: \"z\" };\nexport const zz = z;",
    // A loop's pattern (the element the server function's name, a global there, shadows goes;
    // the loop stays), a catch parameter (never removed).
    "for (const { a = helper() } of [{}]) {}",
    "for (const [a = helper()] of [[]]) {}",
    "for (const { x: [a = helper()] = [] } of [{}]) {}",
    "for (const { a = helper() } in { k: 1 }) {}",
    "try { JSON.parse(\"\"); } catch ({ a = helper() }) {}",
    // Parameter defaults, assignment patterns and a class field, in code that goes whole.
    "function a({ x = helper() } = {}, [y = helper()] = []) { return [x, y, db.find()]; }",
    "function a() { let x; ({ x = helper() } = db.find()); [x = helper()] = [x]; return x; }",
    "const a = ({ x = helper() } = {}) => [x, db.find()];",
    "class a { x = helper(); y = db.find(); }",
    // A binding the client writes leaves its pattern for a declarator of its own.
    "let { a = helper() } = db.find();\nexport function reset() { a = 1; }",
    "let [a = helper()] = db.find();\nexport function reset() { a = 1; }",
    "let { x: { a = helper() } = {} } = db.find();\nexport function reset() { a = 1; }",
];

/// #219: a value sharing its name with a type (one merged symbol, the type first) goes as if
/// the type were not there. TypeScript only: run as written with its types stripped, and in the
/// four TypeScript builds.
const TYPED: &[&str] = &[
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
    // A `.d.ts`-style ambient value: nothing runs.
    "interface a {}\ndeclare const a: a;\nexport const n = 1;",
    // The type named by kept client code, and `typeof` the value in a kept type: erased.
    "type a = { n: unknown };\nconst a = db.find();\nexport const typed: a = { n: helper() };",
    "type a = string;\nconst a = db.find();\nexport type T = typeof a;",
    "interface a {}\nconst a = db.find();\nexport function typed(x: a): a { return x; }",
    // A binding the client writes keeps it, without its value.
    "type a = string;\nlet a = db.find();\nexport function reset() { a = \"x\"; }",
    "interface a {}\nclass a { y = db.find(); }\nexport function reset() { a = class {}; }",
];

/// #226: `import x = a.b` compiles to `var x = a.b`, a read of `a` the scoping leaves unresolved
/// when `a` is not a namespace (tsc rejects these, esbuild and oxc compile them): the client
/// build keeps `a`. TypeScript only, like [`TYPED`].
const IMPORT_EQUALS: &[&str] = &[
    "const a = { b: helper() };\nimport x = a.b;\nexport const use = () => x;",
    "interface a {}\nconst a = { b: helper() };\nimport x = a.b;\nexport const use = () => x;",
    "const a = helper();\nimport x = a;\nexport const use = () => x;",
    "const a = { b: helper() };\nexport import x = a.b;",
    "const a = { b: { c: helper() } };\nimport x = a.b.c;\nexport const use = () => x;",
    "let a = { b: helper() };\nimport x = a.b;\nexport const use = () => x;",
    "function a() { return helper(); }\nimport x = a;\nexport const use = () => x();",
    "class a { static b = helper(); }\nimport x = a.b;\nexport const use = () => x;",
];

/// Server functions in a removed element's default: the generated `createServerReference`
/// call goes with it, and the generated import stays for `read`.
const GENERATED: &[&str] = &[
    "const [a = async () => { \"use server\"; return 1; }] = [];",
    "const { a = async () => { \"use server\"; return 1; } } = {};",
    "const { x: [a = async () => { \"use server\"; return 1; }] = [] } = {};",
];

/// #414: `a` (only the server function reads it) is an array pattern element before a rest
/// element or at the end of the pattern. Its hole stays: the rest element collects the same
/// items, and an iterator is stepped, and closed, as when written (`log`).
const HOLES: &[&str] = &[
    "const [k, a, ...r] = items();",
    "const [a, ...r] = items();",
    "const [k, a] = items();",
    "const [k, , a] = items();",
    "const [k, a, ...r] = [\"k\", \"a\", \"r\"];",
    "const [[k, a], ...r] = [items(), \"r\"];",
    "let [k, a] = items();\nexport function reset() { a = 1; }",
];

/// #419: `a` and `t` (only the server function reads them) are an array pattern's rest element,
/// or in it, beside a kept `k`. The rest stays as `...[]`: the iterator is still drained and not
/// closed early (`log`).
const RESTS: &[&str] = &[
    "const [k, ...t] = items();",
    "const [k, ...[a]] = items();",
    "const [k, ...{ length: a }] = items();",
    "const [k, a, ...t] = items();",
    "const [k, ...[a, b]] = items();\nexport const bb = b;",
    "const [[k, ...t], z] = [items(), \"z\"];\nexport const zz = z;",
    "for (const [, ...t] of [items()]) log.push(\"body\");\nconst k = \"k\";",
];

/// #420: patterns the user wrote binding nothing, in a module where `a` (only the server function
/// reads it) is removed: they stay, with their initializer (`items()` stepped and closed,
/// `keep()` called, a TypeError on `null` caught by the probe).
const EMPTY: &[&str] = &[
    "const a = 1;\nconst [,] = items();\nconst {} = keep();",
    "const a = 1;\nlet [, ,] = items();\nvar {} = keep();",
    "const a = 1;\nconst [] = items();\nconst [...[]] = keep([]);",
    "const a = 1;\nfor (const {} = keep(); ;) break;\nfor (let [,] = items(); ;) break;",
    "const a = 1, {} = keep(), [,] = items();",
    "const [k, a, [,]] = [\"k\", \"a\", items()];",
    "const { a, b: {}, c: k } = { a: 1, get b() { return keep(); }, c: \"k\" };",
    "const a = 1;\nexport let caught = null;\ntry { const {} = null; } catch (error) { caught = error.name; }",
];

/// #422: `t` (and `a`; only the server function reads them) is an object pattern's rest, beside
/// a kept `k`. The rest stays under a fresh name: the remaining own enumerable properties are
/// still copied, so the Proxy's `ownKeys`, `getOwnPropertyDescriptor` and `get` traps and the
/// getter run as written (`log`).
const OBJECT_RESTS: &[&str] = &[
    "const { k, ...t } = watched();",
    "const { k, a, ...t } = watched();",
    "let { k, ...t } = getters();",
    "var { k, ...t } = getters();",
    "const { x: { k, ...t } } = { x: watched() };",
    "const [{ k, ...t }] = [watched()];",
    "const z = \"z\", { k, ...t } = watched();\nexport const zz = z;",
    "const t_1 = \"t1\";\nconst { k, ...t } = watched();\nexport const zz = t_1;",
    "let { k, ...t } = watched();\nexport function reset() { t = 1; }",
    "for (const { ...t } of [watched()]) log.push(\"body\");\nconst k = \"k\";",
    // A removed property beside a kept rest: the rest still skips its key.
    "const { a = keep(), ...k } = watched();",
    "const { [(log.push(\"key\"), \"a\")]: a, ...k } = watched();",
    "const { a: { b: a }, ...k } = { a: keep({ b: 1 }), r: \"r\" };",
    "let { a, ...k } = getters();\nexport function reset() { a = 1; }",
];

const UTIL: &str = "export function helper() { return \"helper\"; }\nexport function helperObject() { return { a: \"object\" }; }\n";
/// Both array-like and object-like, so each shape destructures it.
const DB: &str = "export const db = { find: () => Object.assign([[\"n\"], \"e\"], { helper: \"k\", x: Object.assign([\"xa\"], { a: \"xa\" }), z: \"z\" }) };\n";
const DB_IN_CLIENT: &str = "throw new Error(\"the server-only module reached the client\");\n";

fn source(shape: &str) -> String {
    let db = if shape.contains("db.") {
        "import { db } from \"./db.server.mjs\";\n"
    } else {
        ""
    };
    format!(
        "import {{ helper, helperObject }} from \"./util.mjs\";\n{db}{shape}\nexport async function list() {{ \"use server\"; return typeof a; }}\nexport function client() {{ return [helper(), helperObject()]; }}\n"
    )
}

fn compile(source: &str, typescript: bool, client: bool, env: &str) -> String {
    let extension = if typescript { "ts" } else { "js" };
    let options = TransformDirectivesOptions {
        filename: Some(format!("/app/src/module.{extension}")),
        root: Some("/app".into()),
        mode: Some(if client { "client" } else { "server" }.into()),
        env: Some(env.into()),
        ..Default::default()
    };
    transform_directives(source.to_owned(), Some(options))
        .unwrap_or_else(|error| panic!("{}:\n{source}", error.reason))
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

fn module(code: &str, build: &str, typescript: bool, probe: &str) -> serde_json::Value {
    let db = if build == "client" { DB_IN_CLIENT } else { DB };
    serde_json::json!({
        "key": "client-removal",
        "code": code,
        "build": build,
        "typescript": typescript,
        "script": false,
        "probe": probe,
        "siblings": { "util.mjs": UTIL, "db.server.mjs": db },
    })
}

const BUILDS: [(bool, bool, &str); 8] = [
    (false, false, "production"),
    (false, false, "development"),
    (false, true, "production"),
    (false, true, "development"),
    (true, false, "production"),
    (true, false, "development"),
    (true, true, "production"),
    (true, true, "development"),
];

/// Runs each source as written and in every build (the TypeScript ones alone, its types
/// stripped as written, for `typed` sources); `client_probe` reads what the client build can
/// (its client functions), `server_probe` that and the server functions.
fn check(sources: &[String], typed: bool, client_probe: &str, server_probe: &str) {
    let builds: Vec<_> = BUILDS
        .into_iter()
        .filter(|(typescript, _, _)| *typescript || !typed)
        .collect();
    let mut modules = Vec::new();
    let mut failures = Vec::new();
    for source in sources {
        modules.push(module(source, "server", typed, client_probe));
        modules.push(module(source, "server", typed, server_probe));
        for &(typescript, client, env) in &builds {
            let code = compile(source, typescript, client, env);
            if client && (code.contains("db.server") || code.contains("db.")) {
                failures.push(format!("server-only code in the client build:\n{code}"));
            }
            let (build, probe) = if client {
                ("client", client_probe)
            } else {
                ("server", server_probe)
            };
            modules.push(module(&code, build, typescript, probe));
        }
    }
    let results = run(&modules);
    for (source, results) in sources.iter().zip(results.chunks(2 + builds.len())) {
        let [written_client, written_server, results @ ..] = results else {
            unreachable!("two runs as written a source");
        };
        if !written_client.starts_with("ok ") || !written_server.starts_with("ok ") {
            failures.push(format!(
                "as written: {written_client} / {written_server}\n{source}"
            ));
        }
        for ((typescript, client, env), result) in builds.iter().zip(results) {
            let expected = if *client {
                written_client
            } else {
                written_server
            };
            if result != expected {
                failures.push(format!(
                    "client {client}, typescript {typescript}, {env}: {result}, as written {expected}\n{source}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_removed_pattern_element_keeps_what_the_client_still_uses() {
    let sources: Vec<String> = SHAPES.iter().map(|shape| source(shape)).collect();
    check(
        &sources,
        false,
        "async (m) => [m.client(), m.reset?.() ?? null, m.zz ?? null]",
        "async (m) => [m.client(), m.reset?.() ?? null, m.zz ?? null, await m.list()]",
    );
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_removed_default_keeps_the_generated_import() {
    let sources: Vec<String> = GENERATED
        .iter()
        .map(|shape| {
            format!("{shape}\nexport const read = async () => {{ \"use server\"; return a; }};\n")
        })
        .collect();
    check(
        &sources,
        false,
        "async (m) => [typeof m.read]",
        "async (m) => [typeof m.read, typeof (await m.read())]",
    );
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_value_named_like_a_type_goes_past_it() {
    let sources: Vec<String> = TYPED.iter().map(|shape| source(shape)).collect();
    check(
        &sources,
        true,
        "async (m) => [m.client(), m.reset?.() ?? null, typeof m.typed, m.n ?? null]",
        "async (m) => [m.client(), m.reset?.() ?? null, typeof m.typed, m.n ?? null, await m.list()]",
    );
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn an_import_equals_keeps_what_it_names() {
    let sources: Vec<String> = IMPORT_EQUALS.iter().map(|shape| source(shape)).collect();
    check(
        &sources,
        true,
        "async (m) => [m.client(), String(m.use?.() ?? m.x)]",
        "async (m) => [m.client(), String(m.use?.() ?? m.x), await m.list()]",
    );
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_removed_element_keeps_its_hole_at_the_end() {
    let sources: Vec<String> = HOLES
        .iter()
        .map(|shape| {
            format!(
                "const log = [];\nfunction* items() {{ try {{ for (const item of [\"k\", \"a\", \"r1\", \"r2\"]) {{ log.push(item); yield item; }} }} finally {{ log.push(\"return\"); }} }}\n{shape}\nexport async function list() {{ \"use server\"; return a; }}\nexport function client() {{ return [typeof k === \"undefined\" ? null : k, typeof r === \"undefined\" ? null : r, log]; }}\n"
            )
        })
        .collect();
    check(
        &sources,
        false,
        "async (m) => [m.client(), m.reset?.() ?? null]",
        "async (m) => [m.client(), m.reset?.() ?? null, await m.list()]",
    );
}

/// The generator `items()` logs each step and its `return()`; `keep(value)` logs its call.
const LOGGED: &str = "const log = [];\nfunction* items() { try { for (const item of [\"k\", \"a\", \"r1\", \"r2\"]) { log.push(item); yield item; } } finally { log.push(\"return\"); } }\nfunction keep(value = {}) { log.push(\"keep\"); return value; }\n";

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_removed_rest_element_still_drains() {
    let sources: Vec<String> = RESTS
        .iter()
        .map(|shape| {
            format!(
                "{LOGGED}{shape}\nexport async function list() {{ \"use server\"; return [typeof a === \"undefined\" ? null : a, typeof t === \"undefined\" ? null : t]; }}\nexport function client() {{ return [k, log]; }}\n"
            )
        })
        .collect();
    check(
        &sources,
        false,
        "async (m) => [m.client(), m.bb ?? null, m.zz ?? null]",
        "async (m) => [m.client(), m.bb ?? null, m.zz ?? null, await m.list()]",
    );
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_pattern_written_empty_stays() {
    let sources: Vec<String> = EMPTY
        .iter()
        .map(|shape| {
            format!(
                "{LOGGED}{shape}\nexport async function list() {{ \"use server\"; return a; }}\nexport function client() {{ return [typeof k === \"undefined\" ? null : k, log]; }}\n"
            )
        })
        .collect();
    check(
        &sources,
        false,
        "async (m) => [m.client(), m.caught ?? null]",
        "async (m) => [m.client(), m.caught ?? null, await m.list()]",
    );
}

/// `watched()` is a Proxy logging its `ownKeys`, `getOwnPropertyDescriptor` and `get` traps;
/// `getters()` an object whose getter logs its call.
const WATCHED: &str = "function watched() { return new Proxy({ k: \"k\", a: \"a\", r: \"r\" }, { ownKeys(o) { log.push(\"ownKeys\"); return Reflect.ownKeys(o); }, getOwnPropertyDescriptor(o, p) { log.push(`gopd ${String(p)}`); return Reflect.getOwnPropertyDescriptor(o, p); }, get(o, p, r) { log.push(`get ${String(p)}`); return Reflect.get(o, p, r); } }); }\nfunction getters() { return { k: \"k\", a: \"a\", get r() { log.push(\"getter r\"); return \"r\"; } }; }\n";

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_removed_object_rest_still_copies() {
    let sources: Vec<String> = OBJECT_RESTS
        .iter()
        .map(|shape| {
            format!(
                "{LOGGED}{WATCHED}{shape}\nexport async function list() {{ \"use server\"; return [typeof a === \"undefined\" ? null : a, typeof t === \"undefined\" ? null : t]; }}\nexport function client() {{ return [k, log]; }}\n"
            )
        })
        .collect();
    check(
        &sources,
        false,
        "async (m) => [m.client(), m.zz ?? null, m.reset?.() ?? null]",
        "async (m) => [m.client(), m.zz ?? null, m.reset?.() ?? null, await m.list()]",
    );
}

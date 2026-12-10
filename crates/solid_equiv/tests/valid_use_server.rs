//! `solid/valid-use-server` against Solid 2.0.4's runtime (`runner/use_server.cjs`): each module
//! compiled by `transformDirectives` (server mode) and loaded by the server build, in production
//! and in development.
//!
//! - A module-level directive file: the rule reports an export exactly when loading the module
//!   throws `registerServerReference`'s error (a value that is never a function), and is silent
//!   where it loads (a value that may be a function: a call, Solid Core's `action`).
//! - A misplaced directive: the rule reports it, and the function is not extracted (it runs in
//!   place, returning its own value); a silent neighbour (in a server function, parenthesized,
//!   an expression body) is extracted or stays a plain function as written.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::runner_dir;
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};
use solidjs_compiler::{TransformDirectivesOptions, transform_directives};

/// `(source, reported)`: module-level directive files.
const EXPORTS: &[(&str, bool)] = &[
    (
        "\"use server\";\nexport const LIMIT = 10;\nexport async function f() { return 1; }",
        true,
    ),
    (
        "\"use server\";\nconst o = { toString() { return \"x\"; } };\nexport const t = `${o}`;",
        true,
    ),
    (
        "\"use server\";\nconst a = { valueOf() { return () => 1; } };\nexport const s = (a as any) + 1;",
        true,
    ),
    (
        "\"use server\";\nexport const n = 1 as unknown as () => number;",
        true,
    ),
    ("\"use server\";\nexport { v };\nvar v = 1;", true),
    (
        "\"use server\";\nexport default { get f() { return () => 1; } };",
        true,
    ),
    ("\"use server\";\nexport const list = [() => 1];", true),
    ("\"use server\";\nexport const flag = !0;", true),
    (
        "\"use server\";\nconst make = () => async () => 1;\nexport const made = make();",
        false,
    ),
    (
        "\"use server\";\nimport { action } from \"solid-js\";\nexport const answer = action(async function* () { yield 42; });",
        false,
    ),
    (
        "\"use server\";\nexport const pick = Math.random() > 2 ? 1 : async () => 1;",
        false,
    ),
    (
        "\"use server\";\nexport async function f() { return 1; }",
        false,
    ),
];

/// `(source, reported)`: function-level directives. Each exports `f`, called after loading.
const PLACEMENT: &[(&str, bool)] = &[
    (
        "export async function f() { const t = \"users\"; \"use server\"; return t; }",
        true,
    ),
    (
        "import \"solid-js\";\n\"use server\";\nexport async function f() { return 42; }",
        true,
    ),
    (
        "function seed() { return (_callback?: () => void) => 2; }\nexport async function f() {\n  const n = seed()\n  \"use server\";\n  (() => {})\n  return typeof n;\n}",
        true,
    ),
    (
        "export function f() { (\"use server\"); return \"docs\"; }",
        false,
    ),
    ("export const f = () => \"use server\";", false),
    (
        "export async function f() { \"use server\"; g(); \"use server\"; return 1; }\nfunction g() {}",
        false,
    ),
];

fn reported(source: &str) -> usize {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::ts()).expect("parses");
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Ssr),
        server_directive: Known::Known(Some("use server".to_owned())),
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            render: &render,
            ..Host::default()
        },
        ..AnalysisOptions::default()
    };
    let facts = solid_semantic::analyze(&module, solid_check::NEEDS, &options);
    let check = solid_check::rule("solid/valid-use-server").expect("the rule");
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
    .len()
}

fn compile(source: &str, env: &str) -> String {
    let options = TransformDirectivesOptions {
        filename: Some("/app/src/module.ts".into()),
        root: Some("/app".into()),
        mode: Some("server".into()),
        env: Some(env.into()),
        ..Default::default()
    };
    transform_directives(source.to_owned(), Some(options))
        .map(|out| out.code)
        .unwrap_or_else(|error| panic!("{source}: {}", error.reason))
}

fn run(cases: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("use_server.cjs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(serde_json::to_string(cases).unwrap().as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reports_match_the_runtime() {
    let mut cases = Vec::new();
    for env in ["production", "development"] {
        for (source, _) in EXPORTS.iter().chain(PLACEMENT) {
            let code = compile(source, env);
            cases.push(serde_json::json!({ "key": source, "env": env, "code": code }));
        }
    }
    let results = run(&cases);
    let mut failures = Vec::new();
    for result in &results {
        let key = result["key"].as_str().unwrap();
        let load = result["load"].as_str().unwrap();
        let calls: Vec<&str> = result["calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|call| call.as_str().unwrap())
            .collect();
        let count = reported(key);
        if let Some(&(_, expected)) = EXPORTS.iter().find(|(source, _)| *source == key) {
            let throws = load.contains("is not a function: a module-level");
            if (count > 0) != expected || throws != expected {
                failures.push(format!("{key}\n  reports {count}, load: {load}"));
            }
        } else {
            let &(_, expected) = PLACEMENT.iter().find(|(source, _)| *source == key).unwrap();
            // Reported: not extracted, so `f` runs in place and returns its own value.
            let in_place = load == "ok" && calls.iter().any(|call| call.starts_with("f: ok"));
            if (count > 0) != expected || (expected && !in_place) {
                failures.push(format!(
                    "{key}\n  reports {count}, load: {load}, calls: {calls:?}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// eslint-plugin-solid's invalid #10 in a module-level directive file (the parent's 2026-12-10
/// scoreboard, recorded cause "missing-export-used"): the server build runs the module as
/// written after `transformDirectives`, and its import of `GET` from `@solidjs/web` (a helper of
/// `@solidjs/web/server-functions`) fails to link against Solid 2.0.4, in production and in
/// development; from `@solidjs/web/server-functions` it links. The report itself rests on the
/// project host's link fact (`solid_check_cli`'s `a_server_function_helper_in_a_directive_file`).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_helper_from_web_fails_the_server_build() {
    let broken = "\"use server\";\nimport { GET } from \"@solidjs/web\";\nexport const listUsers = GET(async () => 1);";
    let fixed = "\"use server\";\nimport { GET } from \"@solidjs/web/server-functions\";\nexport const listUsers = GET(async () => 1);";
    let mut cases = Vec::new();
    for env in ["production", "development"] {
        for source in [broken, fixed] {
            let code = compile(source, env);
            cases.push(serde_json::json!({ "key": source, "env": env, "code": code }));
        }
    }
    for result in run(&cases) {
        let load = result["load"].as_str().unwrap();
        if result["key"] == broken {
            assert!(
                load.contains("No matching export") && load.contains("GET"),
                "{}: {load}",
                result["env"]
            );
        } else {
            // It links (what `GET` then does with its argument is its own matter).
            assert!(
                !load.contains("No matching export"),
                "{}: {load}",
                result["env"]
            );
        }
    }
}

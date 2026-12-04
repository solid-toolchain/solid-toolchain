//! `solid/no-browser-globals-in-server-function` against Solid 2.0.4's server-function runtime
//! (`runner/captures.cjs`, the capture check's runner): each probe is a module exporting one
//! server function, compiled by `transformDirectives` in server mode, bundled for Node, looked
//! up in Solid's registry (`@solidjs/web/server-functions`) and called with no argument, in
//! production and in development, with the realm's built-ins intact and replaced.
//!
//! Every probe the rule reports must throw `ReferenceError: document is not defined` in every
//! run; every probe it leaves alone that the review (sol-pr21 P1) found reported must run
//! without that error. Probes are unchecked (`// @ts-nocheck`): TypeScript is the gate's
//! (`solid_check`'s tests).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::runner_dir;
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};
use solidjs_compiler::{TransformDirectivesOptions, transform_directives};

const RULE: &str = "solid/no-browser-globals-in-server-function";

/// Probes the rule reports: each must throw where it runs.
const REPORTED: &[&str] = &[
    r#"export async function f() { "use server"; return document.title; }"#,
    r#"export const f = async () => { "use server"; return document?.title; };"#,
    r#"export async function f() { "use server"; document.cookie = "a=1"; return 1; }"#,
    r#"export async function f() { "use server"; await 0; return document.body; }"#,
    r#"import { isServer } from "@solidjs/web";
export async function f() { "use server"; if (!isServer) return 1; return document.title; }"#,
    r#"export async function f() { "use server"; if (false) return 1; return document.title; }"#,
    r#"export async function f() { "use server"; return null ?? document.title; }"#,
    r#"export async function f(x) { "use server"; switch (x) { case document.title: return 1; } return 2; }"#,
    r#"const OFF = false;
export async function f() { "use server"; if (OFF) return 1; return document.title; }"#,
];

/// Probes the rule leaves alone that run without the error (the review's reproducers and the
/// guards).
const SILENT: &[&str] = &[
    r#"export async function f(flag) { "use server"; if (flag && typeof document !== "undefined") return document.title; return "server"; }"#,
    r#"export async function f() { "use server"; return false ?? document.title; }"#,
    r#"export async function f() { "use server"; const read = () => document.title; return typeof read === "function"; }"#,
    r#"export async function f() { "use server"; try { return 1; } catch { return document.title; } }"#,
    r#"export async function f(input) { "use server"; switch (input) { case input: return 1; case document.title: return 2; } return 3; }"#,
    r#"export async function f() { "use server"; if (typeof document === "undefined") return 1; return document.title; }"#,
    r#"import { isServer } from "@solidjs/web";
export async function f() { "use server"; if (isServer) return 1; return document.title; }"#,
    r#"export async function f() { "use server"; return typeof document; }"#,
    r#"export async function f() { "use server"; const document = { title: 1 }; return document.title; }"#,
    r#"export async function f() { "use server"; try { return document.title; } catch { return 1; } }"#,
    r#"export async function f(a = 1) { "use server"; if (a) return 1; return document.title; }"#,
    // opus-pr21-r2 B1: the module installs the global itself (the runner removes it before
    // each probe).
    r#"Object.assign(global, { document: { title: "t" } });
export async function f() { "use server"; return document.title; }"#,
    r#"Object.defineProperty(global, "document", { value: { title: "t" }, configurable: true, writable: true });
export async function f() { "use server"; return document.title; }"#,
    r#"Object.defineProperties(global, { document: { value: { title: "t" }, configurable: true, writable: true } });
export async function f() { "use server"; return document.title; }"#,
    r#"Reflect.set(global, "document", { title: "t" });
export async function f() { "use server"; return document.title; }"#,
    r#"global["document"] = { title: "t" };
export async function f() { "use server"; return document.title; }"#,
    r#"(global as any).document = { title: "t" };
export async function f() { "use server"; return document.title; }"#,
    r#"(global).document = { title: "t" };
export async function f() { "use server"; return document.title; }"#,
    r#"const g = global; g["document"] = { title: "t" };
export async function f() { "use server"; return document.title; }"#,
    r#"function install(o) { o.document = { title: "t" }; } install(global);
export async function f() { "use server"; return document.title; }"#,
    r#"export async function f() { "use server"; Object.defineProperty(global, "document", { value: { title: "t" }, configurable: true, writable: true }); return document.title; }"#,
];

/// The rule on `source`, unchecked, under a DOM compile with the default directive.
fn reported(source: &str) -> bool {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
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
    let check = solid_check::rule(RULE).unwrap();
    let found = solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    );
    assert!(found.len() <= 1, "{found:#?}");
    found.len() == 1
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
        .arg(runner_dir().join("captures.cjs"))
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
fn the_rule_agrees_with_the_runtime() {
    let mut cases = Vec::new();
    let mut failures = Vec::new();
    for (probes, reports) in [(REPORTED, true), (SILENT, false)] {
        for probe in probes {
            let source = format!("// @ts-nocheck\n{probe}");
            if reported(&source) != reports {
                failures.push(format!("rule: expected reported={reports}: {probe}"));
            }
            for env in ["production", "development"] {
                cases.push(serde_json::json!({
                    "key": probe, "env": env, "reports": reports, "code": compile(&source, env)
                }));
            }
        }
    }
    let results = run(&cases);
    assert_eq!(results.len(), cases.len());
    for (case, result) in cases.iter().zip(&results) {
        let key = result["key"].as_str().unwrap();
        let env = result["env"].as_str().unwrap();
        let outcomes: Vec<&str> = result["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|outcome| outcome.as_str().unwrap())
            .collect();
        let throws = |outcome: &&str| *outcome == "ReferenceError: document is not defined";
        let ok = if case["reports"].as_bool().unwrap() {
            outcomes.len() == 2 && outcomes.iter().all(throws)
        } else {
            outcomes.len() == 2 && outcomes.iter().all(|outcome| *outcome == "ok")
        };
        if !ok {
            failures.push(format!("{key} [{env}]: {outcomes:?}"));
        }
        println!("{env}\t{outcomes:?}\t{key}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

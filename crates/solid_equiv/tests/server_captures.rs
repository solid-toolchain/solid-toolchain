//! The server-function capture check's dead-code proof against Solid 2.0.4's runtime
//! (`runner/captures.cjs`): every server function the check accepts although its text names a
//! variable of the function around it is extracted by `transformDirectives`, registered and
//! called on the server, in production and in development, with the realm's built-ins intact
//! and replaced. None may read the variable (a `ReferenceError` where it runs). The same
//! bodies are `solid_diff`'s `tests/server_captures.rs` fixtures, which state what compiles;
//! this runs what does.
//!
//! Each rejected body of [`LIVE`] is the control: compiled with the check's verdict ignored
//! (the capture renamed to a global the probe never defines), it does read it.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use solid_equiv::runner_dir;
use solidjs_compiler::{TransformDirectivesOptions, transform_directives};

/// Bodies of a server function nested in `make(x)`: the check accepts each (`x` never read).
const DEAD: &[&str] = &[
    "return false && x;",
    "return 0 || null || (\"\" && x);",
    "return 1 || x;",
    "return \"a\" ?? x;",
    "return (void 0) ? x : 1;",
    "if (false) { return x; } return 1;",
    "if (1) { return 1; } else { return x; }",
    "return 1; console.log(x);",
    "for (;;) { break; x; } return 1;",
    "while (false) { console.log(x); } return 42;",
    "for (; 0; x++) { console.log(x); } return 42;",
    "if (true) return 42; return x;",
    "if (0) {} else return 1; return x;",
    "return /x/ ? 42 : x;",
    "return [] || x;",
    "return ({}) ? 42 : x;",
    "const off = false; return off && x;",
    "const on = 1 + 1 === 2; if (on) return 1; return x;",
    "{ return 1; } return x;",
    "if (Math.random()) return 1; else return 2; return x;",
    "switch (0) { case 0: return 1; case 1: return x; }",
    "switch (0) { case 0: break; default: return 1; case 2: return x; }",
    "while (true) { try { break; } finally { return 1; } } return x;",
    "try { return 1; } finally {} return x;",
    "function unused() { return x; } return 42;",
    "{ function unused() { return x; } } return 42;",
    "if (!isServer) return x; return 1;",
    "return isServer || x;",
    "if (isServer) return 1; return x;",
];

/// Bodies the check rejects (sol-pr76 §1, §2, §3, §6 and their siblings): `x` is read.
const LIVE: &[&str] = &[
    "switch (0) { case (x, 1): break; }",
    "switch (0) { case 0: return f(); case 1: function f() { return x; } }",
    "if (String(\"\")) return x;",
    "if (\" \".trim()) return x;",
    "if ([].join(\"\")) return x;",
    "if ([0].filter(Boolean).length) return x;",
    "const EMPTY = String(\"\"); const VIA = EMPTY + \"\"; return VIA && x;",
    "out: { try { return 1; } finally { break out; } } return x;",
    "while (true) { try { continue; } finally { break; } } return x;",
    "return x;",
];

fn module(body: &str, captured: &str) -> String {
    format!(
        "import {{ isServer }} from \"@solidjs/web\";\nexport function make(x) {{ return async () => {{ \"use server\"; {} }}; }}",
        body.replace('x', captured)
    )
}

fn compile(source: &str, env: &str) -> Result<String, String> {
    let options = TransformDirectivesOptions {
        filename: Some("/app/src/module.ts".into()),
        root: Some("/app".into()),
        mode: Some("server".into()),
        env: Some(env.into()),
        ..Default::default()
    };
    transform_directives(source.to_owned(), Some(options))
        .map(|out| out.code)
        .map_err(|error| error.reason)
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
fn accepted_server_functions_never_read_the_capture() {
    let mut cases = Vec::new();
    for env in ["production", "development"] {
        for body in DEAD {
            let code = compile(&module(body, "x"), env)
                .unwrap_or_else(|error| panic!("{body}: rejected: {error}"));
            cases.push(serde_json::json!({ "key": body, "env": env, "code": code }));
        }
        for body in LIVE {
            let rejected = compile(&module(body, "x"), env).expect_err(body);
            assert!(
                rejected.contains("`x` is declared in an enclosing function"),
                "{rejected}"
            );
            // The control: the same body reading a global nothing defines, which the check
            // has nothing to say about.
            let code = compile(&module(body, "notDefinedAnywhere"), env).expect(body);
            cases.push(
                serde_json::json!({ "key": format!("live: {body}"), "env": env, "code": code }),
            );
        }
    }
    let results = run(&cases);
    assert_eq!(results.len(), cases.len());
    let mut failures = Vec::new();
    for result in &results {
        let key = result["key"].as_str().unwrap();
        let env = result["env"].as_str().unwrap();
        let outcomes: Vec<&str> = result["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|outcome| outcome.as_str().unwrap())
            .collect();
        let reads = |outcome: &&str| outcome.contains("ReferenceError");
        if key.starts_with("live: ") {
            // Read with the built-ins intact or replaced (§3 only once they are), or the
            // emitted code fails before it (§2: the pass moves the declaration).
            if !outcomes.iter().any(|outcome| *outcome != "ok") {
                failures.push(format!(
                    "{key} [{env}]: the control read nothing: {outcomes:?}"
                ));
            }
        } else if outcomes.len() != 2
            || outcomes.iter().any(reads)
            || outcomes.iter().any(|o| o.starts_with("load"))
        {
            failures.push(format!("{key} [{env}]: {outcomes:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

//! The runners' bundles (`runner/bundle.cjs`, #360): a probe is bundled with Solid's runtime
//! left out and joined to a runtime bundled once, evaluated afresh with each evaluation of the
//! probe. Nothing of one probe's runtime is seen by the next, and every probe here runs as it
//! does bundled in full (`SOLID_EQUIV_FULL_BUNDLES=1`): live bindings, an entry's namespace, an
//! unused entry never evaluated, a missing export's build error, a probe that bundles a file of
//! the runtime itself.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use serde_json::{Value, json};
use solid_equiv::runner_dir;

/// `runner` on `input`, bundling in full or not: its results, and the bundle counts it printed.
fn node(runner: &str, input: &Value, full: bool) -> (Value, Value) {
    let mut command = std::process::Command::new("node");
    command
        .arg(runner_dir().join(runner))
        .env("SOLID_EQUIV_BUNDLE_CACHE", "off")
        .env("SOLID_EQUIV_BUNDLE_STATS", "1")
        .env_remove("SOLID_EQUIV_FULL_BUNDLES")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    if full {
        command.env("SOLID_EQUIV_FULL_BUNDLES", "1");
    }
    let mut child = command.spawn().expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.to_string().as_bytes()).unwrap();
    }
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let stats = stderr
        .lines()
        .find_map(|line| line.strip_prefix("solid-equiv bundles: "))
        .unwrap_or_else(|| panic!("no bundle counts: {stderr}"));
    (
        serde_json::from_slice(&output.stdout).unwrap(),
        serde_json::from_str(stats).unwrap(),
    )
}

/// `modes.cjs` cases running `code` in every build, in both environments, as a script and as an
/// ES module.
fn modes_cases(cases: &[(&str, &str)]) -> Value {
    let mut out = Vec::new();
    for esm in [false, true] {
        for env in ["production", "development"] {
            for (key, code) in cases {
                // An ES module's probe says when it is done (`modes.cjs`).
                let code = if esm {
                    format!("{code}\nawait 0;\nglobalThis.done = Promise.resolve();\n")
                } else {
                    (*code).to_owned()
                };
                out.push(json!({
                    "key": format!("{key} {env}{}", if esm { " esm" } else { "" }),
                    "env": env,
                    "esm": esm,
                    "client": code,
                    "hydrate": code,
                    "server": code,
                }));
            }
        }
    }
    Value::Array(out)
}

/// The first probe writes a signal into the runtime's module state (`sharedConfig`, which
/// every entry shares) and the second reads it: each runs against a runtime of its own, in the
/// client builds (a fresh window each) and in the server build (this process's realm, where a
/// runtime kept between probes would show).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn no_probe_sees_another_probes_runtime() {
    const WRITE: &str = r#"
import { sharedConfig } from "solid-js/internal";
import { createSignal } from "solid-js";
m("before " + typeof sharedConfig.leaked);
const [read, write] = createSignal("first");
write("second");
sharedConfig.leaked = read;
m("wrote");
"#;
    const READ: &str = r#"
import { sharedConfig } from "solid-js/internal";
m("read " + (typeof sharedConfig.leaked === "function" ? sharedConfig.leaked() : "nothing"));
"#;
    let input = modes_cases(&[("write", WRITE), ("read", READ), ("again", WRITE)]);
    let (results, stats) = node("modes.cjs", &input, false);
    // The probes ran with the runtime shared, not bundled in full.
    assert_eq!(stats["full"], 0, "{stats}");
    assert!(stats["shared"].as_u64().unwrap() >= 36, "{stats}");
    for result in results.as_array().unwrap() {
        let key = result["key"].as_str().unwrap();
        assert_eq!(result["errors"], json!([]), "{key}");
        let expected = if key.starts_with("read") {
            json!(["read nothing"])
        } else {
            json!(["before undefined", "wrote"])
        };
        for build in ["client", "hydrate", "server"] {
            assert_eq!(result[build], expected, "{key} {build}");
        }
    }

    // The same in a browser runner's store probe (`store_writes.cjs`).
    let probe = r#"
import { sharedConfig } from "solid-js/internal";
export const App = () => null;
const seen = typeof sharedConfig.leaked;
sharedConfig.leaked = 1;
export const result = () => seen;
"#;
    let cases: Vec<Value> = (0..3)
        .map(|i| json!({ "key": format!("store {i}"), "probe": probe, "dev": i == 1 }))
        .collect();
    let (results, stats) = node("store_writes.cjs", &Value::Array(cases), false);
    assert_eq!(stats["full"], 0, "{stats}");
    for result in results.as_array().unwrap() {
        assert_eq!(result["value"], json!("\"undefined\""), "{result}");
        assert_eq!(result["errors"], json!([]), "{result}");
    }
}

/// What a probe sees of the runtime is the same shared as bundled in full.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_shared_runtime_runs_as_a_full_bundle() {
    let state = r#"Symbol.for("solid.container-trace-state")"#;
    let cases = [
        // A live binding: hydration swaps `createSignal` (a copy would keep the old one).
        (
            "live",
            r#"
import { createSignal, enableHydration } from "solid-js";
const before = createSignal;
enableHydration();
m("same " + (before === createSignal));
"#
            .to_owned(),
        ),
        // An entry's namespace: its exports, nothing else.
        (
            "namespace",
            r#"
import * as Solid from "solid-js";
import * as Internal from "solid-js/internal";
m(Object.keys(Solid).join(","));
m(Object.keys(Internal).length + " " + ("default" in Solid) + " " + ("__esModule" in Solid));
m(String(Object.getPrototypeOf(Solid) === Object.prototype));
"#
            .to_owned(),
        ),
        // An entry imported and never used is not evaluated (`sideEffects: false`); the server
        // entry of `@solidjs/web` sets a global when it is.
        (
            "unused",
            format!(
                r#"
import {{ renderToString }} from "@solidjs/web";
m("state " + ({state} in globalThis));
delete globalThis[{state}];
"#
            ),
        ),
        (
            "used",
            format!(
                r#"
import {{ renderToString }} from "@solidjs/web";
m(typeof renderToString + " " + ({state} in globalThis));
delete globalThis[{state}];
"#
            ),
        ),
        // A name the entry does not export fails the build, with the same message.
        (
            "missing",
            r#"
import { createResource } from "solid-js";
m(typeof createResource());
"#
            .to_owned(),
        ),
        // A probe bundling a file the runtime holds too (the server's `seroval`): one copy.
        (
            "overlap",
            r#"
import { Feature } from "seroval";
import { renderToString } from "@solidjs/web";
m(typeof Feature + " " + typeof renderToString);
"#
            .to_owned(),
        ),
    ];
    let cases: Vec<(&str, &str)> = cases.iter().map(|(k, c)| (*k, c.as_str())).collect();
    let input = modes_cases(&cases);
    let (full, full_stats) = node("modes.cjs", &input, true);
    let (shared, stats) = node("modes.cjs", &input, false);
    assert_eq!(full_stats["shared"], 0, "{full_stats}");
    assert!(stats["shared"].as_u64().unwrap() > 0, "{stats}");
    // The missing export and the overlap are bundled in full.
    assert!(stats["fallback"].as_u64().unwrap() > 0, "{stats}");
    for (full, shared) in full
        .as_array()
        .unwrap()
        .iter()
        .zip(shared.as_array().unwrap())
    {
        assert_eq!(full, shared);
    }
    // The probes see what they test for.
    let by_key = |key: &str| {
        full.as_array()
            .unwrap()
            .iter()
            .find(|result| result["key"] == key)
            .unwrap()
            .clone()
    };
    assert_eq!(by_key("live production")["client"], json!(["same false"]));
    assert_eq!(
        by_key("unused production")["server"],
        json!(["state false"])
    );
    assert_eq!(
        by_key("used production")["server"],
        json!(["function true"])
    );
    assert!(
        by_key("missing production")["errors"][0]
            .as_str()
            .unwrap()
            .contains("No matching export")
    );
}

/// A bundle on disk is served only while every file it read is unchanged, the installed packages'
/// files included (an edited `node_modules/solid-js`, a package patched in place): the cache
/// never serves the bundle of a file as it was. A package of its own, under the repository's
/// `node_modules` (where the installed packages live), found through `nodePaths`.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn an_edited_installed_file_is_bundled_again() {
    let repo = runner_dir().join("../../..").canonicalize().unwrap();
    let modules = repo
        .join("node_modules")
        .join(format!(".solid-equiv-bundles-test-{}", std::process::id()));
    let package = modules.join("equiv-cache-probe");
    std::fs::create_dir_all(&package).unwrap();
    struct Remove(std::path::PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(modules.clone());
    let cache = modules.join("cache");
    std::fs::write(
        package.join("package.json"),
        r#"{ "name": "equiv-cache-probe", "main": "index.js" }"#,
    )
    .unwrap();
    // Each build in a process of its own: the disk cache, not the process's memory.
    let bundle = || {
        let script = format!(
            r#"require({runner}).build({{
  stdin: {{ contents: 'import {{ v }} from "equiv-cache-probe"; console.log(v);', resolveDir: {dir}, loader: "js" }},
  bundle: true, format: "cjs", platform: "node", write: false, logLevel: "silent", nodePaths: [{dir}]
}}).then((text) => process.stdout.write(text));"#,
            runner = json!(runner_dir().join("bundle.cjs")),
            dir = json!(modules),
        );
        let output = std::process::Command::new("node")
            .arg("-e")
            .arg(script)
            .env("SOLID_EQUIV_BUNDLE_CACHE", &cache)
            .env("SOLID_EQUIV_BUNDLE_STATS", "1")
            .output()
            .expect("node");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        (
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    };
    std::fs::write(package.join("index.js"), "export const v = 'first';\n").unwrap();
    let (first, _) = bundle();
    assert!(
        first.contains("'first'") || first.contains("\"first\""),
        "{first}"
    );
    let (again, stats) = bundle();
    assert_eq!(again, first);
    assert!(stats.contains(r#""disk":1"#), "the cache is used: {stats}");
    std::fs::write(package.join("index.js"), "export const v = 'second';\n").unwrap();
    let (edited, _) = bundle();
    assert!(edited.contains("second"), "a stale bundle: {edited}");
}

/// A probe whose options the runtime's bundle would not share (`drop`, `external`, `alias`,
/// `inject`, ...: each changes what the runtime's own code is) is bundled in full, never joined to
/// a runtime built without them.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn options_the_runtime_does_not_share_bundle_in_full() {
    let script = format!(
        r#"const {{ build }} = require({runner});
const options = (extra) => ({{
  stdin: {{ contents: 'import {{ flush }} from "solid-js"; console.log(typeof flush);', resolveDir: {dir}, loader: "js" }},
  bundle: true, format: "cjs", platform: "node", logLevel: "silent", ...extra
}});
(async () => {{
  await build(options({{}}), {{ shared: true }});
  await build(options({{ drop: ["console"] }}), {{ shared: true }});
  await build(options({{ external: ["seroval"] }}), {{ shared: true }});
}})();"#,
        runner = json!(runner_dir().join("bundle.cjs")),
        dir = json!(runner_dir().join("../../../packages/compiler")),
    );
    let output = std::process::Command::new("node")
        .arg("-e")
        .arg(script)
        .env("SOLID_EQUIV_BUNDLE_CACHE", "off")
        .env("SOLID_EQUIV_BUNDLE_STATS", "1")
        .env_remove("SOLID_EQUIV_FULL_BUNDLES")
        .output()
        .expect("node");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let stats: Value = serde_json::from_str(
        stderr
            .lines()
            .find_map(|line| line.strip_prefix("solid-equiv bundles: "))
            .unwrap_or_else(|| panic!("no bundle counts: {stderr}")),
    )
    .unwrap();
    assert_eq!(stats["shared"], 1, "{stats}");
    assert_eq!(stats["full"], 2, "{stats}");
}

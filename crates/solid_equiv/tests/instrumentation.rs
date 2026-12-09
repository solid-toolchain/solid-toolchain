//! The per-premise instrumentation fact (`solid_semantic::host::Uninstrumented`, lane B part 6)
//! against Solid 2.0.4's development build: each premise's twin under every prelude a
//! development server may load first (`runner/dev_server.cjs`).
//!
//! - **Write** (`solid/no-write-in-pure-computation`): a module-level memo's compute runs at
//!   once and `setSignal`'s guard throws `REACTIVE_WRITE_IN_OWNED_SCOPE` at the write
//!   (`runner/dev_writes.cjs`). What `@solidjs/vite-plugin` 3.0.1's development server injects
//!   (`vite-dev`: the performance tracks, the diagnostics bridge with a capture session open;
//!   `vite-dev-agent`: the attribution engine at its most) leaves it exactly as with nothing
//!   loaded; a throwing records listener too (Solid catches it). A throwing diagnostics listener
//!   throws at the write too (its own error, from `emitDiagnostic` after the guard), a write hook
//!   throws at the write (before the guard), and an external source never runs the compute: the
//!   premise is broken there, and the host fact refuses each (`instrumentation::program`).
//! - **Warn** (`solid/no-store-mutation-outside-setter`): two module-body store writes outside
//!   the setter each warn `STORE_WRITE_OUTSIDE_SETTER` and complete (`runner/store_writes.cjs`).
//!   The development server's preludes leave both warnings; a throwing diagnostics listener
//!   stops the module at the first (no warning is printed, nothing after it runs).
//! - Each again compiled with the refresh pass (`refresh=vite`, what `@solidjs/vite-plugin`'s
//!   development server compiles with): the module's own code runs as written.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use solid_equiv::{Backend, Mode, runner_dir};

const PRELUDES: &[&str] = &[
    "none",
    "vite-dev",
    "vite-dev-agent",
    "throwing-diagnostics",
    "throwing-records",
    "attribution-hook",
    "global-alias-console",
    "eval-console",
    "external-source",
    "write-hook",
];

/// The Write premise's twin: a module-level memo's compute writes a signal; `__w`/`__ok`
/// mark the write about to run and run.
const WRITE: &str = r#"import { createRoot, createSignal, createMemo } from "solid-js";
const [n, setN] = createSignal(0);
const m = createMemo(() => { __w("ma"), setN(n() + 1), __ok("ma"); return n(); });
const App = () => null;
let disposeRoot;
try {
  createRoot((d) => {
    disposeRoot = d;
    return <App />;
  });
} catch (error) {
  console.error("render: " + (error && error.message || String(error)));
}
// What the memo holds: its compute's error, read back (the guard's, or a prelude's).
try {
  m();
} catch (error) {
  console.error("memo: " + (error && error.message || String(error)));
}
export const dispose = () => disposeRoot();
"#;

/// The Warn premise's twin: two module-body writes outside the setter.
const WARN: &str = r#"import { createStore } from "solid-js";
const [store] = createStore({ a: 0, b: 0 });
store.a = 1;
store.b = 2;
export const App = () => <p />;
export const result = () => [store.a, store.b];"#;

fn node(runner: &str, input: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join(runner))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(serde_json::to_string(input).unwrap().as_bytes())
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

/// `__w("k")` / `__ok("k")` as module flags the runner reads back (`pure_writes.rs`' scheme).
fn flagged(source: &str) -> String {
    let body = source
        .replace("__w(\"ma\")", "__w_ma = 1")
        .replace("__ok(\"ma\")", "__ok_ma = 1");
    format!(
        "let __w_ma = 0, __ok_ma = 0;\n{body}\nexport function __marks() {{ const hits = [], oks = []; if (__w_ma) hits.push(\"ma\"); if (__ok_ma) oks.push(\"ma\"); return {{ hits, oks }}; }}\n"
    )
}

fn strings(value: &serde_json::Value, field: &str) -> Vec<String> {
    value[field]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether an error is the prelude's own (`[PRELUDE] …`) or Solid's owned-scope guard.
fn kinds(errors: &[String]) -> Vec<&'static str> {
    errors
        .iter()
        .map(|error| {
            if error.contains("[PRELUDE]") {
                "prelude"
            } else if error.contains("REACTIVE_WRITE_IN_OWNED_SCOPE")
                || error.contains("owned scope")
            {
                "guard"
            } else {
                "other"
            }
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn premises_under_every_prelude() {
    let mut lines = Vec::new();
    for backend_name in ["ours+dev=true", "ours+dev=true+refresh=vite"] {
        let backend = Backend::parse(backend_name).unwrap();
        let write = backend
            .compile("write", "probe.tsx", &flagged(WRITE), Mode::Dom)
            .unwrap();
        let warn = backend
            .compile("warn", "probe.jsx", WARN, Mode::Dom)
            .unwrap();
        let writes: Vec<serde_json::Value> = PRELUDES
            .iter()
            .map(
                |prelude| serde_json::json!({ "key": prelude, "probe": write, "prelude": prelude }),
            )
            .collect();
        let warns: Vec<serde_json::Value> = PRELUDES
            .iter()
            .map(|prelude| {
                serde_json::json!({ "key": prelude, "probe": warn, "dev": true, "prelude": prelude })
            })
            .collect();
        for (prelude, ran) in PRELUDES.iter().zip(node("dev_writes.cjs", &writes)) {
            lines.push(format!(
                "{backend_name} write {prelude}: hits {:?} oks {:?} errors {:?} devServer {}",
                strings(&ran, "hits"),
                strings(&ran, "oks"),
                kinds(&strings(&ran, "errors")),
                ran["devServer"]
            ));
        }
        for (prelude, ran) in PRELUDES.iter().zip(node("store_writes.cjs", &warns)) {
            lines.push(format!(
                "{backend_name} warn {prelude}: warnings {} value {} errors {:?} devServer {}",
                strings(&ran, "warnings").len(),
                ran["value"],
                kinds(&strings(&ran, "errors")),
                ran["devServer"]
            ));
        }
    }
    eprintln!("{}", lines.join("\n"));
    let expected = include_str!("instrumentation.expected");
    assert_eq!(lines.join("\n").trim(), expected.trim());
}

/// Review 5 of lane B (R5-B1, R5-B2): each prelude that breaks a premise above, read as a
/// module of the program, is refused by the routes fact (`solid_semantic::instrumentation
/// ::routes`: a hook route, code it cannot follow, or a built-in changed); the inert ones are
/// not (what the development server injects is the project host's model, not this scan).
#[test]
fn the_routes_fact_refuses_each_breaking_prelude() {
    let runner = std::fs::read_to_string(runner_dir().join("dev_server.cjs")).unwrap();
    let prelude = |name: &str| -> String {
        let open = format!("\"{name}\": `");
        let start = runner.find(&open).unwrap_or_else(|| panic!("{name}")) + open.len();
        let end = runner[start..].find('`').unwrap() + start;
        runner[start..end].to_owned()
    };
    let refused = |code: &str| {
        let allocator = oxc_allocator::Allocator::default();
        let module = solid_syntax::parse_source(
            &allocator,
            allocator.alloc_str(code),
            oxc_span::SourceType::mjs(),
        )
        .expect("parses");
        let scoping = oxc_semantic::SemanticBuilder::new()
            .build(&module.program)
            .semantic
            .into_scoping();
        let routes = solid_semantic::instrumentation::routes(&module.program, &scoping, code);
        !routes.hook.is_empty() || routes.dynamic.is_some() || routes.pollutes.is_some()
    };
    for name in [
        "throwing-diagnostics",
        "attribution-hook",
        "global-alias-console",
        "eval-console",
        "external-source",
        "write-hook",
    ] {
        assert!(refused(&prelude(name)), "{name}");
    }
}

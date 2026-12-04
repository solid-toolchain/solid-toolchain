//! `solid/no-module-scope-reactive-primitive` against Solid 2.0.4's server build: every probe is
//! compiled by this compiler in SSR mode, its module evaluated once, and two requests rendered
//! one after the other (`runner/requests.cjs`), in production and in development. A probe
//! *leaks* when request B's HTML differs from what a fresh evaluation renders for B alone.
//!
//! Each probe declares whether it leaks and whether the rule reports it (under an SSR compile's
//! host: the server build of a server render). Every report must be a leak (soundness); the
//! silent leaks are the rule's documented misses (an updater, a store's draft function, a
//! constant, an exported writer, a component between the export and the writer, a flow's
//! children). A store's value write is no probe: Solid
//! 2.0.4's server setter throws on it (`fn is not a function`).
//! Each probe renders a `Reader` before the writer, so what request A left is printed in B.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Build, Host, Known, RenderConfig};

const RULE: &str = "solid/no-module-scope-reactive-primitive";

const HEAD: &str = "import { createSignal, createStore, createEffect, Show } from \"solid-js\";\nimport { isServer } from \"@solidjs/web\";\n";

/// `(name, state, writer's body, app, leaks, reported)`: the module is `HEAD`, the state, a
/// `Reader` printing it, `Child` (its body the writer's), then the app.
type Probe = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    bool,
    bool,
);

const SIGNAL: &str = "const [a, setA] = createSignal(\"none\");\nconst read = () => a();";
const STORE: &str =
    "const [s, setS] = createStore({ name: \"none\" });\nconst read = () => s.name;";
const APP: &str =
    "export function App(props) { return <div><Reader /><Child v={props.v} /></div>; }";

const PROBES: &[Probe] = &[
    // Reported: each leaks.
    (
        "signal, from props",
        SIGNAL,
        "setA(props.v);",
        APP,
        true,
        true,
    ),
    (
        "signal, in JSX",
        SIGNAL,
        "return <p>{setA(props.v)}</p>;",
        APP,
        true,
        true,
    ),
    // Checklist B4, C3: an optional call, a `try` block.
    ("optional call", SIGNAL, "setA?.(props.v);", APP, true, true),
    (
        "try block",
        SIGNAL,
        "try { setA(props.v); } catch {}",
        APP,
        true,
        true,
    ),
    // Silent, no leak: the client alone writes, or nothing on the server does.
    (
        "isServer guard",
        SIGNAL,
        "if (!isServer) setA(props.v);",
        APP,
        false,
        false,
    ),
    (
        "early return on the server",
        SIGNAL,
        "if (isServer) return <p />;\n  setA(props.v);",
        APP,
        false,
        false,
    ),
    (
        "handler",
        SIGNAL,
        "return <button onClick={() => setA(props.v)} />;",
        APP,
        false,
        false,
    ),
    (
        "effect half",
        SIGNAL,
        "createEffect(() => props.v, (v) => setA(v));",
        APP,
        false,
        false,
    ),
    (
        "per render",
        "const read = () => \"none\";",
        "const [a, setA] = createSignal(\"none\"); setA(props.v);",
        APP,
        false,
        false,
    ),
    (
        "after a return in a switch",
        SIGNAL,
        "switch (0) { case 0: return <p />; }\n  setA(props.v);",
        APP,
        false,
        false,
    ),
    (
        "typeof window guard",
        SIGNAL,
        "if (typeof window !== \"undefined\") setA(props.v);",
        APP,
        false,
        false,
    ),
    (
        "short-circuit on data",
        SIGNAL,
        "props.never && setA(props.v);",
        APP,
        false,
        false,
    ),
    // sol-pr11's reproducers: silent, no leak. 1: a writer under a component no chain proves
    // runs (a dead branch).
    (
        "under a dead branch, two levels",
        SIGNAL,
        "setA(props.v);",
        "function Parent(props) { return <Child v={props.v} />; }\nexport function App(props) { return <div><Reader />{false && <Parent v={props.v} />}</div>; }",
        false,
        false,
    ),
    // 2: written back in the same render.
    (
        "restored in finally",
        SIGNAL,
        "try { setA(props.v); return <p>{a()}</p>; } finally { setA(\"none\"); }",
        APP,
        false,
        false,
    ),
    (
        "reset at the start of every render",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { setA(\"none\"); return <div><Reader /><Child v={props.v} /></div>; }",
        false,
        false,
    ),
    // 3: a value not proven to change it.
    (
        "identity updater bound to a name",
        "const [a, setA] = createSignal(\"none\");\nconst read = () => a();\nconst keep = (x) => x;",
        "setA(keep);",
        APP,
        false,
        false,
    ),
    ("the current value", SIGNAL, "setA(a());", APP, false, false),
    // Silent, and leaking: the documented misses.
    (
        "updater (not followed)",
        SIGNAL,
        "setA((c) => c + props.v);",
        APP,
        true,
        false,
    ),
    (
        "store, a draft function (not followed)",
        STORE,
        "setS((d) => { d.name = props.v; });",
        APP,
        true,
        false,
    ),
    (
        "after a switch on data (M: data)",
        SIGNAL,
        "switch (props.v) { case \"x\": break; }\n  setA(props.v);",
        APP,
        true,
        false,
    ),
    (
        "constant (not followed)",
        SIGNAL,
        "setA(\"seen\");",
        APP,
        true,
        false,
    ),
    (
        "exported writer (not followed)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader />{Child(props)}</div>; }\nexport { Child };",
        true,
        false,
    ),
    (
        "two levels (sol-pr11 1: the component between is not proven to run)",
        SIGNAL,
        "setA(props.v);",
        "function Middle(props) { return <section><Child v={props.v} /></section>; }\nexport default function Root(props) { return <div><Reader /><Middle v={props.v} /></div>; }\nexport const App = Root;",
        true,
        false,
    ),
    (
        "a flow's children (M: data)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><Show when={true}><Child v={props.v} /></Show></div>; }",
        true,
        false,
    ),
    // A constant prop still leaks (PR #121 review, B1): the first request reads the initial
    // value, every later one what an earlier request wrote. Per-prop constancy proves one value
    // per render, not that nothing is written: this rule never asks it.
    (
        "a constant prop at the one site",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><Child v=\"seen\" /></div>; }",
        true,
        true,
    ),
    (
        "a prop no tag passes (undefined)",
        SIGNAL,
        "setA(props.w);",
        APP,
        true,
        true,
    ),
    (
        "two sites, two constants",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><Child v=\"a\" /><Child v=\"b\" /></div>; }",
        true,
        true,
    ),
];

fn source(probe: &Probe) -> String {
    let (_, state, body, app, ..) = probe;
    format!(
        "{HEAD}{state}\nfunction Reader() {{ return <i>{{read()}}</i>; }}\nfunction Child(props) {{\n  {body}\n  return <p />;\n}}\n{app}\n"
    )
}

/// The rule under an SSR compile's host.
fn reported(source: &str) -> bool {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx()).unwrap();
    let render = RenderConfig {
        build: Ok(Build::Server),
        server_render: Known::Known(true),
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

const ENVIRONMENTS: [(&str, &str); 2] = [("production", "ours"), ("development", "ours+dev=true")];

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reports_are_leaks_across_two_requests() {
    let mut failures = Vec::new();
    let mut input = Vec::new();
    for probe in PROBES {
        let (name, .., leaks, reports) = probe;
        let source = source(probe);
        let found = reported(&source);
        if found != *reports {
            failures.push(format!("{name}: reported {found}, declared {reports}"));
        }
        if found && !leaks {
            failures.push(format!("{name}: reported, declared no leak"));
        }
        for (env, side) in ENVIRONMENTS {
            let backend = Backend::parse(side).unwrap();
            let server = backend
                .compile(name, "probe.jsx", &source, Mode::Ssr)
                .unwrap_or_else(|error| panic!("{name}: compile: {error}"));
            input.push(serde_json::json!({ "key": name, "env": env, "server": server }));
        }
    }
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("requests.cjs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(serde_json::to_string(&input).unwrap().as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let results: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(results.len(), PROBES.len() * ENVIRONMENTS.len());
    for (result, probe) in results
        .iter()
        .zip(PROBES.iter().flat_map(|probe| [probe; ENVIRONMENTS.len()]))
    {
        let (name, .., leaks, reports) = probe;
        let errors = result["errors"].as_array().unwrap();
        if !errors.is_empty() {
            failures.push(format!("{name} ({}): {errors:?}", result["env"]));
            continue;
        }
        let leaked = result["leaked"].as_bool().unwrap();
        if leaked != *leaks {
            failures.push(format!(
                "{name} ({}): leaked {leaked}, declared {leaks}: shared {} / fresh {}",
                result["env"], result["shared"], result["fresh"]
            ));
        }
        if *reports && !leaked {
            failures.push(format!("{name} ({}): reported, no leak", result["env"]));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

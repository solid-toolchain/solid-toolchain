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
//! Each request renders a `Reader` before the writer, so what request A left is printed in B:
//! the runner renders the module's exported `Reader`, then `App` (a probe whose app renders
//! `<Reader />` itself keeps it unexported, and the runner renders `App` alone). `App`'s own
//! code, which the rule judges up to the writer's tag (#276), then holds no `Reader`: a
//! sibling reading a signal is no component the completion list proves returns.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Build, Host, Known, RenderConfig};

const RULE: &str = "solid/no-module-scope-reactive-primitive";

const HEAD: &str = "import { createSignal, createStore, createEffect, Show, merge } from \"solid-js\";\nimport { isServer } from \"@solidjs/web\";\n";

/// `(name, state, writer's body, app, leaks, reported)`: the module is `HEAD`, the state, a
/// `Reader` printing it (exported unless the app renders it), `Child` (its body the writer's),
/// then the app.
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
const CONST_SIGNAL: &str =
    "const [a, setA] = createSignal(\"none\");\nconst read = () => a();\nconst K = \"seen\";";
const OBJECT_SIGNAL: &str = "const [a, setA] = createSignal(\"none\");\nconst read = () => (typeof a() === \"object\" ? \"object\" : a());";
const APP: &str = "export function App(props) { return <div><Child v={props.v} /></div>; }";
const SIBLINGS: &str = "const [a, setA] = createSignal(\"none\");\nconst read = () => a();\nfunction Boom() { throw new Error(\"boom\"); }\nfunction Pass() { return <i />; }";
const HELPERS: &str = "const [a, setA] = createSignal(\"none\");\nconst read = () => a();\nfunction fail() { throw new Error(\"x\"); }\nfunction pass() { return 1; }";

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
        "function Parent(props) { return <Child v={props.v} />; }\nexport function App(props) { return <div>{false && <Parent v={props.v} />}</div>; }",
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
        "export function App(props) { return <div>{Child(props)}</div>; }\nexport { Child };",
        true,
        false,
    ),
    (
        "two levels (sol-pr11 1: the component between is not proven to run)",
        SIGNAL,
        "setA(props.v);",
        "function Middle(props) { return <section><Child v={props.v} /></section>; }\nexport default function Root(props) { return <div><Middle v={props.v} /></div>; }\nexport const App = Root;",
        true,
        false,
    ),
    (
        "a flow's children (M: data)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Show when={true}><Child v={props.v} /></Show></div>; }",
        true,
        false,
    ),
    (
        "constant at three sites (not followed)",
        CONST_SIGNAL,
        "setA(\"seen\");",
        "export function App(props) { return <div><Child v=\"seen\" /><Child v={\"seen\"} /><Child v={K} /></div>; }",
        true,
        false,
    ),
    (
        "constant undefined (not followed)",
        SIGNAL,
        "setA(undefined);",
        APP,
        true,
        false,
    ),
    // Research C1: a prop every render site this module shows passes as one primitive the
    // constants know (absent: `undefined`) is that constant at every read of every request, so
    // the write is `setA("seen")`'s: the state moves from its initial value once, and no
    // request's data reaches another (PR #121 review, B1, the premise #81 names). Silent by the
    // same design; each renders exactly what its literal twin renders (`TWINS`).
    (
        "a constant prop at the one site",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Child v=\"seen\" /></div>; }",
        true,
        false,
    ),
    (
        "one constant at three sites (a string, a literal, a const)",
        CONST_SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Child v=\"seen\" /><Child v={\"seen\"} /><Child v={K} /></div>; }",
        true,
        false,
    ),
    (
        "a prop no tag passes (undefined)",
        SIGNAL,
        "setA(props.w);",
        APP,
        true,
        false,
    ),
    (
        "a key Object.prototype holds, passed at the site",
        SIGNAL,
        "setA(props.toString);",
        "export function App(props) { return <div><Child toString=\"seen\" /></div>; }",
        true,
        false,
    ),
    // Still reported: the sites do not prove one primitive, and each leaks.
    (
        "two sites, two constants",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Child v=\"a\" /><Child v=\"b\" /></div>; }",
        true,
        true,
    ),
    (
        "a constant and a request's value",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Child v=\"seen\" /><Child v={props.v} /></div>; }",
        true,
        true,
    ),
    (
        "a constant before the caller's props spread",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Child v=\"seen\" {...props} /></div>; }",
        true,
        true,
    ),
    (
        "an object literal: a new object each render",
        OBJECT_SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Child v={{ n: 1 }} /></div>; }",
        true,
        true,
    ),
    // Exported too: another module's tags may pass a request's value (`Unproven::Sites`).
    (
        "a constant prop, the component exported too (sites unseen)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Child v=\"seen\" /></div>; }\nexport { Child };",
        true,
        true,
    ),
    // A constant prop read through an operator or a `merge`: not `props.v` itself, reported as
    // before (a miss of C1's, never a report added).
    (
        "a constant prop plus one",
        SIGNAL,
        "setA(props.v + 1);",
        "export function App(props) { return <div><Child v=\"seen\" /></div>; }",
        true,
        true,
    ),
    // Silent since research F1 (#267): `merge(…)` before the write is a call the shared
    // completion list does not prove returns, so the write is not proven to run. A recall loss:
    // it leaks.
    (
        "a constant prop through a merged default",
        SIGNAL,
        "const p = merge({ v: \"default\" }, props); setA(p.v);",
        "export function App(props) { return <div><Child v=\"seen\" /></div>; }",
        true,
        false,
    ),
    (
        "a value isServer chooses (not folded)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Child v={isServer ? \"seen\" : \"client\"} /></div>; }",
        true,
        true,
    ),
    // Research F1, section S (#267): each dead form's write never runs (no leak) and is
    // silent; its live twin leaks and is reported. S2 is `executes`' (M proves each write runs
    // whenever the body does); the other rows M or the call graph already decided.
    (
        "S1 if (false)",
        SIGNAL,
        "if (false) setA(props.v);",
        APP,
        false,
        false,
    ),
    (
        "S1 after a return",
        SIGNAL,
        "return <p />;\n  setA(props.v);",
        APP,
        false,
        false,
    ),
    (
        "S1 a dead else if",
        SIGNAL,
        "if (true) {} else if (props.v) setA(props.v);",
        APP,
        false,
        false,
    ),
    (
        "S1 a live else (twin)",
        SIGNAL,
        "if (false) {} else setA(props.v);",
        APP,
        true,
        true,
    ),
    (
        "S2 a throwing helper",
        HELPERS,
        "try { fail(); setA(props.v); } catch {}",
        APP,
        false,
        false,
    ),
    (
        "S2 a returning helper (twin)",
        HELPERS,
        "try { pass(); setA(props.v); } catch {}",
        APP,
        true,
        true,
    ),
    (
        "S2 a throwing IIFE (#267)",
        SIGNAL,
        "try { (() => { throw 0; })(); setA(props.v); } catch {}",
        APP,
        false,
        false,
    ),
    (
        "S2 a returning IIFE (#267's twin)",
        SIGNAL,
        "try { (() => {})(); setA(props.v); } catch {}",
        APP,
        true,
        true,
    ),
    (
        "S2 null.x",
        SIGNAL,
        "try { null.x; setA(props.v); } catch {}",
        APP,
        false,
        false,
    ),
    (
        "S2 a bare null (twin)",
        SIGNAL,
        "try { null; setA(props.v); } catch {}",
        APP,
        true,
        true,
    ),
    (
        "S2 a temporal dead zone",
        SIGNAL,
        "try { late; setA(props.v); } catch {}\n  const late = 1;",
        APP,
        false,
        false,
    ),
    (
        "S2 initialized (twin)",
        SIGNAL,
        "const late = 1;\n  try { late; setA(props.v); } catch {}",
        APP,
        true,
        true,
    ),
    (
        "S3 a function never called",
        SIGNAL,
        "function never() { setA(props.v); }",
        APP,
        false,
        false,
    ),
    (
        "S3 a generator never iterated",
        SIGNAL,
        "function* rows() { setA(props.v); }\n  rows();",
        APP,
        false,
        false,
    ),
    (
        "S3 forEach on []",
        SIGNAL,
        "[].forEach(() => setA(props.v));",
        APP,
        false,
        false,
    ),
    (
        "S3 under <Show when={false}>",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Show when={false}><Child v={props.v} /></Show></div>; }",
        false,
        false,
    ),
    (
        "S3 a wrapper that drops its children",
        SIGNAL,
        "setA(props.v);",
        "function Wrap() { return <i />; }\nexport function App(props) { return <div><Wrap><Child v={props.v} /></Wrap></div>; }",
        false,
        false,
    ),
    // Not a dead form in the server build: the component's output is printed inside the
    // `<template>`, and its write runs (it leaks), reported.
    (
        "S3 in a <template>",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><template><Child v={props.v} /></template></div>; }",
        true,
        true,
    ),
    (
        "S8 an alias (not followed)",
        SIGNAL,
        "setA(props.v);",
        "const Alias = Child;\nexport function App(props) { return <div><Alias v={props.v} /></div>; }",
        true,
        false,
    ),
    // Issue #276: a step the export's own code evaluates before the writer's tag stops it
    // first, and the write never runs (no leak): silent. Each live twin leaks and is reported.
    (
        "#276 E1 a throwing IIFE before the tag",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { let x; try { (() => { throw 0; })(); x = <Child v={props.v} />; } catch {} return <div>{x}</div>; }",
        false,
        false,
    ),
    (
        "#276 E1 a returning IIFE (twin)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { let x; try { (() => {})(); x = <Child v={props.v} />; } catch {} return <div>{x}</div>; }",
        true,
        true,
    ),
    (
        "#276 E2 a sibling that throws",
        SIBLINGS,
        "setA(props.v);",
        "export function App(props) { let x; try { x = <div><Boom /><Child v={props.v} /></div>; } catch {} return <div>{x}</div>; }",
        false,
        false,
    ),
    (
        "#276 E2 a sibling that returns (twin)",
        SIBLINGS,
        "setA(props.v);",
        "export function App(props) { let x; try { x = <div><Pass /><Child v={props.v} /></div>; } catch {} return <div>{x}</div>; }",
        true,
        true,
    ),
    (
        "#276 E3 a throwing helper before the tag",
        HELPERS,
        "setA(props.v);",
        "export function App(props) { let x; try { fail(); x = <Child v={props.v} />; } catch {} return <div>{x}</div>; }",
        false,
        false,
    ),
    (
        "#276 E3 a returning helper (twin)",
        HELPERS,
        "setA(props.v);",
        "export function App(props) { let x; try { pass(); x = <Child v={props.v} />; } catch {} return <div>{x}</div>; }",
        true,
        true,
    ),
    (
        "#276 E4 null.x before the tag",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { let x; try { null.x; x = <Child v={props.v} />; } catch {} return <div>{x}</div>; }",
        false,
        false,
    ),
    (
        "#276 E4 a bare null (twin)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { let x; try { null; x = <Child v={props.v} />; } catch {} return <div>{x}</div>; }",
        true,
        true,
    ),
    (
        "#276 E5 a temporal dead zone before the tag",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { let x; try { late; x = <Child v={props.v} />; } catch {} const late = 1; return <div>{x}</div>; }",
        false,
        false,
    ),
    (
        "#276 E5 initialized (twin)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { const late = 1; let x; try { late; x = <Child v={props.v} />; } catch {} return <div>{x}</div>; }",
        true,
        true,
    ),
    (
        "#276 E7 a prop getter that throws",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { let x; try { x = <Child v={null.x} />; } catch {} return <div>{x}</div>; }",
        false,
        false,
    ),
    (
        "#276 E7 the export's prop (twin)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { let x; try { x = <Child v={props.v} />; } catch {} return <div>{x}</div>; }",
        true,
        true,
    ),
    (
        "#276 E8 a spread that throws",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { let x; try { x = <Child {...null.x} v={props.v} />; } catch {} return <div>{x}</div>; }",
        false,
        false,
    ),
    (
        "#276 E8 a spread of the export's props (twin)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { let x; try { x = <Child {...props} v={props.v} />; } catch {} return <div>{x}</div>; }",
        true,
        true,
    ),
    // A sibling that reads a signal before the writer: it returns, and the write leaks, but
    // the completion list has no entry for an accessor's call, so its body is not proven to
    // return (#276's recall loss).
    (
        "#276 a sibling reading a signal (not proven)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><Child v={props.v} /></div>; }",
        true,
        false,
    ),
];

/// Each props probe the rule leaves silent by research C1, with the literal write it stands
/// for: both render the same two requests and the same fresh one, in every environment.
const TWINS: &[(&str, &str)] = &[
    ("a constant prop at the one site", "constant (not followed)"),
    (
        "one constant at three sites (a string, a literal, a const)",
        "constant at three sites (not followed)",
    ),
    (
        "a prop no tag passes (undefined)",
        "constant undefined (not followed)",
    ),
    (
        "a key Object.prototype holds, passed at the site",
        "constant (not followed)",
    ),
];

fn source(probe: &Probe) -> String {
    let (_, state, body, app, ..) = probe;
    // The runner renders an exported `Reader` before `App` (`runner/requests.cjs`).
    let export = if app.contains("<Reader />") {
        ""
    } else {
        "export "
    };
    format!(
        "{HEAD}{state}\n{export}function Reader() {{ return <i>{{read()}}</i>; }}\nfunction Child(props) {{\n  {body}\n  return <p />;\n}}\n{app}\n"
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
    // Each silent props probe renders what its literal twin renders: the same constant written,
    // the same two requests, the same fresh one.
    let rendered = |name: &str, env: &str| {
        results
            .iter()
            .find(|result| result["key"] == name && result["env"] == env)
            .map(|result| (result["shared"].clone(), result["fresh"].clone()))
            .unwrap_or_else(|| panic!("{name} ({env}): no result"))
    };
    for (props, literal) in TWINS {
        for (env, _) in ENVIRONMENTS {
            let (ours, twin) = (rendered(props, env), rendered(literal, env));
            if ours != twin {
                failures.push(format!(
                    "{props} ({env}): renders {ours:?}, its literal twin {literal} {twin:?}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// ---- the build fact: a Vite SSR app's server build, as `solid-check` loads it -----------

/// The rule's reports in `src/probe.jsx` (the probe's module, `source`, whose `App` the server
/// entry renders) of a Solid 2 app Vite renders on the server, checked by the project host with
/// no configuration (no `render.serverRender`: the build is the graph's,
/// `solid_project::builds`), through the resolver `solid-check` uses; `server` is the server
/// entry's text.
fn ssr_reports(tag: &str, source: &str, server: &str) -> usize {
    use solid_project::{Checks, Project};
    use solid_resolve::{NodeResolver, ResolveOptions};
    let files: [(&str, String); 5] = [
        (
            "package.json",
            r#"{ "type": "module", "scripts": { "build": "vite build" }, "dependencies": { "solid-js": "2.0.4", "@solidjs/web": "2.0.4" } }"#
                .to_owned(),
        ),
        (
            "vite.config.ts",
            "import { defineConfig } from 'vite';\nimport solid from 'vite-plugin-solid';\nexport default defineConfig({ plugins: [solid({ ssr: true })], build: { ssr: 'src/entry-server.jsx' } });\n".to_owned(),
        ),
        ("index.html", "<!doctype html><html><body></body></html>\n".to_owned()),
        ("src/entry-server.jsx", server.to_owned()),
        ("src/probe.jsx", format!("// @ts-nocheck\n{source}")),
    ];
    let dir = std::env::temp_dir().join(format!("solid-equiv-scope-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    let dir = std::fs::canonicalize(dir).unwrap();
    for (path, text) in &files {
        let at = dir.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, text).unwrap();
    }
    let options = ResolveOptions {
        lazy: true,
        ..ResolveOptions::default()
    };
    let defaults = Checks::default();
    let checks = Checks {
        rules: vec![solid_check::RuleSetting::new(
            solid_check::rule(RULE).unwrap(),
            Severity::Warning,
        )],
        project_rules: Vec::new(),
        ..defaults
    }
    .resolved_with(options.platform, options.conditions.as_deref());
    let resolver = NodeResolver::new(options).with_workspace(vec![dir.clone()]);
    let mut project = Project::with_checks(resolver, checks);
    let texts: Vec<(String, String)> = files
        .iter()
        .filter(|(path, _)| !path.ends_with(".json") && !path.ends_with(".html"))
        .map(|(path, text)| (dir.join(path).display().to_string(), text.clone()))
        .collect();
    project.update_many(
        texts
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let probe = dir.join("src/probe.jsx").display().to_string();
    let file = project.graph().file(&probe).unwrap();
    let count = project
        .diagnostics(file)
        .iter()
        .filter(|diagnostic| diagnostic.code == RULE)
        .count();
    let _ = std::fs::remove_dir_all(&dir);
    count
}

/// The server entry, rendering the probe's `App` per request with `@solidjs/web`'s
/// `renderToString` (`renderer`: another package's).
fn server_entry(package: &str) -> String {
    format!(
        "// @ts-nocheck\nimport {{ renderToString }} from '{package}';\nimport {{ App }} from './probe.jsx';\nexport function render(v) {{ return renderToString(() => <App v={{v}} />); }}\n"
    )
}

/// The build fact under the rule: in a Vite SSR app checked with no configuration, a module the
/// server entry (`build.ssr`, rendering with `@solidjs/web`) keeps is loaded by a server build
/// that renders, so the project host reports exactly what the SSR compile's host reports (each
/// report a leak across two requests: `reports_are_leaks_across_two_requests`, on the same
/// sources). A server entry that renders with no Solid 2 renderer (`solid-js/web`, Solid 1's)
/// leaves every probe silent. No Node needed.
#[test]
fn a_vite_ssr_app_s_server_build_reports_as_an_ssr_compile() {
    let mut failures = Vec::new();
    for (index, probe) in PROBES.iter().enumerate() {
        let (name, .., reports) = probe;
        let source = source(probe);
        let found = ssr_reports(&index.to_string(), &source, &server_entry("@solidjs/web"));
        if (found == 1) != *reports {
            failures.push(format!("{name}: reported {found}, declared {reports}"));
        }
        let other = ssr_reports(
            &format!("{index}-other"),
            &source,
            &server_entry("solid-js/web"),
        );
        if other != 0 {
            failures.push(format!(
                "{name}: reported under a server entry that renders no Solid 2"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

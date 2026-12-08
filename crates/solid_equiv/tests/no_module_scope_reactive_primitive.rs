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
//! Each probe exports `peek`, the state read outside a render: the runner reads it between
//! request A and B, and before B in a fresh evaluation (what B starts from). Each renders a
//! props-blind `Reader` before the writer: a sibling component tag `executes` proves completes
//! (fact M6, P3a), as #276 requires of every step before the writer's tag. A probe whose export
//! writes the state back before it renders `Reader` (`HTML_ONLY`) prints the state there
//! instead, and is observed by its HTML.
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
/// props-blind `Reader`, `peek` reading it, `Child` (its body the writer's), then the app.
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
const APP: &str =
    "export function App(props) { return <div><Reader /><Child v={props.v} /></div>; }";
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
    (
        "constant at three sites (not followed)",
        CONST_SIGNAL,
        "setA(\"seen\");",
        "export function App(props) { return <div><Reader /><Child v=\"seen\" /><Child v={\"seen\"} /><Child v={K} /></div>; }",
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
        "export function App(props) { return <div><Reader /><Child v=\"seen\" /></div>; }",
        true,
        false,
    ),
    (
        "one constant at three sites (a string, a literal, a const)",
        CONST_SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><Child v=\"seen\" /><Child v={\"seen\"} /><Child v={K} /></div>; }",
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
        "export function App(props) { return <div><Reader /><Child toString=\"seen\" /></div>; }",
        true,
        false,
    ),
    // Still reported: the sites do not prove one primitive, and each leaks.
    (
        "two sites, two constants",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><Child v=\"a\" /><Child v=\"b\" /></div>; }",
        true,
        true,
    ),
    (
        "a constant and a request's value",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><Child v=\"seen\" /><Child v={props.v} /></div>; }",
        true,
        true,
    ),
    (
        "a constant before the caller's props spread (#276: a spread, not followed)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><Child v=\"seen\" {...props} /></div>; }",
        true,
        false,
    ),
    (
        "an object literal: a new object each render",
        OBJECT_SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><Child v={{ n: 1 }} /></div>; }",
        true,
        true,
    ),
    // Exported too: another module's tags may pass a request's value (`Unproven::Sites`).
    (
        "a constant prop, the component exported too (sites unseen)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><Child v=\"seen\" /></div>; }\nexport { Child };",
        true,
        true,
    ),
    // A constant prop read through an operator or a `merge`: not `props.v` itself, reported as
    // before (a miss of C1's, never a report added).
    (
        "a constant prop plus one",
        SIGNAL,
        "setA(props.v + 1);",
        "export function App(props) { return <div><Reader /><Child v=\"seen\" /></div>; }",
        true,
        true,
    ),
    // Silent from research F1 (#267) until M14-P2: `merge(…)` of an object literal and the
    // props a render hands the component now completes, so the write is proven to run, and it
    // leaks: reported again.
    (
        "a constant prop through a merged default",
        SIGNAL,
        "const p = merge({ v: \"default\" }, props); setA(p.v);",
        "export function App(props) { return <div><Reader /><Child v=\"seen\" /></div>; }",
        true,
        true,
    ),
    (
        "a value isServer chooses (not folded)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><Child v={isServer ? \"seen\" : \"client\"} /></div>; }",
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
        "export function App(props) { return <div><Reader /><Show when={false}><Child v={props.v} /></Show></div>; }",
        false,
        false,
    ),
    (
        "S3 a wrapper that drops its children",
        SIGNAL,
        "setA(props.v);",
        "function Wrap() { return <i />; }\nexport function App(props) { return <div><Reader /><Wrap><Child v={props.v} /></Wrap></div>; }",
        false,
        false,
    ),
    // Not a dead form in the server build: the component's output is printed inside the
    // `<template>`, and its write runs (it leaks), reported.
    (
        "S3 in a <template>",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><template><Child v={props.v} /></template></div>; }",
        true,
        true,
    ),
    // #276: the export stops before the writer's tag (a throw in it, a sibling component that
    // throws, caught there), or the read of the prop runs a getter or a spread that throws
    // (caught in the writer): nothing is written, silent. Each twin completes: it leaks, and
    // is reported.
    (
        "#276 E1 a throwing IIFE before the tag",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { let x; try { (() => { throw 0; })(); x = <Child v={props.v} />; } catch {} return <div><Reader />{x}</div>; }",
        false,
        false,
    ),
    (
        "#276 E1 a returning IIFE (twin)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { let x; try { (() => 0)(); x = <Child v={props.v} />; } catch {} return <div><Reader />{x}</div>; }",
        true,
        true,
    ),
    (
        "#276 E2 a sibling component that throws",
        SIGNAL,
        "setA(props.v);",
        "function Boom() { throw new Error(\"b\"); }\nexport function App(props) { try { return <div><Reader /><Boom /><Child v={props.v} /></div>; } catch { return <div><Reader /></div>; } }",
        false,
        false,
    ),
    (
        "#276 E2 a props-blind sibling that returns (twin)",
        SIGNAL,
        "setA(props.v);",
        "function Fine() { return <b />; }\nexport function App(props) { try { return <div><Reader /><Fine /><Child v={props.v} /></div>; } catch { return <div><Reader /></div>; } }",
        true,
        true,
    ),
    (
        "#276 E3 a throwing helper before the tag",
        HELPERS,
        "setA(props.v);",
        "export function App(props) { let x; try { fail(); x = <Child v={props.v} />; } catch {} return <div><Reader />{x}</div>; }",
        false,
        false,
    ),
    (
        "#276 E3 a returning helper (twin)",
        HELPERS,
        "setA(props.v);",
        "export function App(props) { let x; try { pass(); x = <Child v={props.v} />; } catch {} return <div><Reader />{x}</div>; }",
        true,
        true,
    ),
    (
        "#276 E4 null.x before the tag",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { let x; try { null.x; x = <Child v={props.v} />; } catch {} return <div><Reader />{x}</div>; }",
        false,
        false,
    ),
    (
        "#276 E7 a getter that throws",
        SIGNAL,
        "try { setA(props.v); } catch {}",
        "export function App(props) { return <div><Reader /><Child v={null.x} /></div>; }",
        false,
        false,
    ),
    (
        "#276 E7 a getter of a call that throws",
        HELPERS,
        "try { setA(props.v); } catch {}",
        "export function App(props) { return <div><Reader /><Child v={fail()} /></div>; }",
        false,
        false,
    ),
    (
        "#276 E7 the props' getter (twin)",
        SIGNAL,
        "try { setA(props.v); } catch {}",
        "export function App(props) { return <div><Reader /><Child v={props.on ? null : props.v} /></div>; }",
        true,
        true,
    ),
    (
        "#276 E7 another key's getter throws (twin)",
        SIGNAL,
        "try { setA(props.v); } catch {}",
        "export function App(props) { return <div><Reader /><Child v={props.v} w={null.x} /></div>; }",
        true,
        true,
    ),
    (
        "#276 E8 a spread that throws",
        SIGNAL,
        "try { setA(props.v); } catch {}",
        "export function App(props) { try { return <div><Reader /><Child {...null.x} v={props.v} /></div>; } catch { return <div><Reader /></div>; } }",
        false,
        false,
    ),
    (
        "#276 a read past a null prop throws",
        SIGNAL,
        "try { setA(props.v.n); } catch {}",
        "export function App(props) { return <div><Reader /><Child v={null} /></div>; }",
        false,
        false,
    ),
    (
        "#276 a read past an absent prop throws",
        SIGNAL,
        "try { setA(props.v.n); } catch {}",
        "export function App(props) { return <div><Reader /><Child /></div>; }",
        false,
        false,
    ),
    (
        "#276 a read past an object of the props (twin)",
        SIGNAL,
        "try { setA(props.v.n); } catch {}",
        "export function App(props) { return <div><Reader /><Child v={{ n: props.v }} /></div>; }",
        true,
        true,
    ),
    // Recall lost: a spread of the props is copied when the tag builds its props, a step
    // `executes` does not prove; it leaks.
    (
        "#276 a spread of the props (not followed)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><Child {...props} /></div>; }",
        true,
        false,
    ),
    // #355: a native element's `ref` beside a spread. The server build drops one that calls
    // nothing with its JSX (`Child` never runs: no leak); one that calls is `ssrElement`'s last
    // argument, run after the spread's attributes. Official 2.0.3 under 2.0.4's server build
    // renders the same: no leak, a leak, a leak, and none where `props.f` is absent (a throw
    // before `Child`, caught: the report the rule withholds would be false).
    (
        "#355 a ref beside a spread calling nothing (the server drops it)",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><div {...props} ref={<Child v={props.v} />} /></div>; }",
        false,
        false,
    ),
    (
        "#355 a ref beside a spread that calls (not followed: the spread)",
        HELPERS,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><div {...props} ref={(pass(), <Child v={props.v} />)} /></div>; }",
        true,
        false,
    ),
    (
        "#355 a ref that calls, no spread (twin)",
        HELPERS,
        "setA(props.v);",
        "export function App(props) { return <div><Reader /><div ref={(pass(), <Child v={props.v} />)} /></div>; }",
        true,
        true,
    ),
    (
        "#355 a ref beside a spread calling an absent prop throws",
        SIGNAL,
        "setA(props.v);",
        "export function App(props) { try { return <div><Reader /><div {...props} ref={(props.f(), <Child v={props.v} />)} /></div>; } catch { return <div><Reader /></div>; } }",
        false,
        false,
    ),
    (
        "S8 an alias (not followed)",
        SIGNAL,
        "setA(props.v);",
        "const Alias = Child;\nexport function App(props) { return <div><Reader /><Alias v={props.v} /></div>; }",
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

/// The probes observed by their HTML alone: the export itself writes the state back before
/// `Reader` (what A left is never read by B), so `Reader` prints the state and no `peek` is
/// exported (the rule is silent on them either way).
const HTML_ONLY: &[&str] = &["reset at the start of every render"];

fn source(probe: &Probe) -> String {
    let (name, state, body, app, ..) = probe;
    let reader = if HTML_ONLY.contains(name) {
        "function Reader() { return <i>{read()}</i>; }"
    } else {
        "function Reader() { return <i />; }\nexport const peek = () => read();"
    };
    format!(
        "{HEAD}{state}\n{reader}\nfunction Child(props) {{\n  {body}\n  return <p />;\n}}\n{app}\n"
    )
}

/// The rule under an SSR compile's host (its `generate: "ssr"` attested).
fn reported(source: &str) -> bool {
    reported_with(source, true)
}

/// The rule under a host that renders on the server, `generate` attested or not (a project
/// host with no configuration attests none: no component tag is proven to complete there, so
/// a sibling before the writer's tag leaves it silent, #276).
fn reported_with(source: &str, generate: bool) -> bool {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx()).unwrap();
    let render = RenderConfig {
        build: Ok(Build::Server),
        server_render: Known::Known(true),
        generate: if generate {
            Known::Known(solid_semantic::host::OutputMode::Ssr)
        } else {
            Known::Unknown
        },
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
        // Unattested, a subset: what proves less reports less.
        if reported_with(&source, false) && !found {
            failures.push(format!(
                "{name}: reported where `generate` is not attested only"
            ));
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
                "{name} ({}): leaked {leaked}, declared {leaks}: shared {} / fresh {} / seen {}",
                result["env"], result["shared"], result["fresh"], result["seen"]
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
            .map(|result| {
                (
                    result["shared"].clone(),
                    result["fresh"].clone(),
                    result["seen"].clone(),
                )
            })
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
/// leaves every probe silent. No Node needed. The project host attests no `generate` (no
/// configuration): it reports what an SSR compile's host does with `generate` unattested
/// (`reported_with`), where a component tag before the writer's (the probes' `Reader`) is not
/// proven to complete (#276). The sources are the probes' without `Reader`'s tag (`peek`
/// observes them; the tag would leave all but a few silent on both sides, a comparison that
/// shows little), and most of them must be reported, so the comparison is not vacuous.
#[test]
fn a_vite_ssr_app_s_server_build_reports_as_an_ssr_compile() {
    let mut failures = Vec::new();
    let mut reported_count = 0;
    for (index, probe) in PROBES.iter().enumerate() {
        let name = probe.0;
        let source = source(probe).replace("<Reader />", "");
        let reports = &reported_with(&source, false);
        let found = ssr_reports(&index.to_string(), &source, &server_entry("@solidjs/web"));
        if (found == 1) != *reports {
            failures.push(format!("{name}: reported {found}, declared {reports}"));
        }
        reported_count += usize::from(found == 1);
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
    assert!(
        reported_count >= 20,
        "only {reported_count} probes reported by the project host"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

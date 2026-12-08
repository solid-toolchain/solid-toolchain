//! `solid/no-single-arg-create-effect` against Solid 2.0.4: every shape the rule reports, and the
//! important ones it leaves alone, run by this compiler in both builds and both environments.
//!
//! Each probe exports `App` and writes the one-argument call with a hole, `/*fill*/`, right
//! after its argument. Two runs hold the rule to the runtime:
//!
//! - **The builds, production and development** (`runner/modes.cjs`, as `modes.rs` runs it):
//!   the probe rendered under `createRoot` and flushed, compiled for the DOM and run in jsdom
//!   against Solid's browser entries (`client`), compiled hydratable and run there too
//!   (`hydrate`), and compiled for SSR and run in Node against the server entries (`server`),
//!   each under the `production` and the `development` condition. Whether each build's runs
//!   threw (or logged an error) is the probe's [`Throws`], which must be what the probe
//!   declares.
//! - **Hydration, production** (the harness's own scenarios, `run`): the probe as side A and the
//!   probe with the hole filled with an effect function (`, () => {}`) as side B, rendered by
//!   the fresh client, rendered by the server and hydrated by the client. A probe that throws in
//!   the client build differs from its filled twin in the client scenarios (`client`,
//!   `hydrate …`); one that does not, in none of them; and the same for the server's (`ssr`,
//!   `ssr-hydratable`).
//!
//! The rule runs on each probe under three hosts: the client build (a DOM compile), the server
//! build (an SSR compile, or a project on Node with no server render) and an unknown build (the
//! command line with no `render.serverRender`). Its verdict under each must be the probe's
//! declared [`Reports`], and a report in a build must be a throw in it: a report under an
//! unknown build, a throw in both. Probes are written as unchecked JavaScript
//! (`// @ts-nocheck`): TypeScript is the coverage fact's (`solid_check`'s tests).
//!
//! The reviews' reproducers are here: gate-pr23 A (the server's helper, the namespace and
//! aliased guards, the early return, the browser `!isServer` the old markers missed, a constant
//! test), sol-pr23 P1 (the server-only render), and the `@solidjs/signals` export that throws in
//! Node too.
//!
//! The project host's premises are held to the runtime too (opus-pr23-r2), over the installed
//! packages, as `solid-check` loads a project (`runner/entries.cjs`):
//!
//! - **The build** (`the_project_s_build_is_the_entry_tools_load`, B2): for each platform and
//!   list of conditions, the entry of `solid-js` that Node, Bun (when installed) and esbuild
//!   (for the browser, for Node, and with exactly the conditions listed) load, and whether the
//!   one-function call throws there, against `Build::of_resolution` and the rule's verdict.
//! - **The identity** (`a_redirected_solid_is_not_reported`, B1): a `tsconfig.json` `paths`
//!   alias to a compatibility module whose `createEffect` takes one function, and its
//!   siblings (an extended config, `baseUrl`, a linked directory, a package installed under
//!   the name, a `browser` field), bundled as a browser build does.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, Mode, run, runner_dir};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Build, Host, Platform, RenderConfig, TypeScope, Unbuilt};

const RULE: &str = "solid/no-single-arg-create-effect";

/// The hole after the one argument.
const HOLE: &str = "/*fill*/";

/// Whether the probe throws in each build (both environments, every run of the build).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Throws {
    client: bool,
    server: bool,
}

/// Whether the rule reports the probe under each host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reports {
    client: bool,
    server: bool,
    unknown: bool,
}

const CLIENT: Throws = Throws {
    client: true,
    server: false,
};
const BOTH: Throws = Throws {
    client: true,
    server: true,
};
const SERVER: Throws = Throws {
    client: false,
    server: true,
};
const NONE: Throws = Throws {
    client: false,
    server: false,
};

const IN_CLIENT: Reports = Reports {
    client: true,
    server: false,
    unknown: false,
};
const EVERYWHERE: Reports = Reports {
    client: true,
    server: true,
    unknown: true,
};
const SILENT: Reports = Reports {
    client: false,
    server: false,
    unknown: false,
};

/// (name, source, the runtime, the rule).
const PROBES: &[(&str, &str, Throws, Reports)] = &[
    // Fact F1-Q: a timer's or a microtask's callback is entered from the event loop in the
    // client build, where the one-function call throws.
    (
        "effect in a timer's callback (F1-Q)",
        r#"import { createEffect } from "solid-js";
export function App() {
  setTimeout(() => { createEffect(() => 1/*fill*/); });
  return <p />;
}"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "effect in a microtask's callback (F1-Q)",
        r#"import { createEffect } from "solid-js";
export function App() {
  queueMicrotask(() => { createEffect(() => 1/*fill*/); });
  return <p />;
}"#,
        CLIENT,
        IN_CLIENT,
    ),
    // An async compute function, alone, in a component.
    (
        "async effect in a component",
        r#"import { createEffect, createSignal } from "solid-js";
export function App() {
  const [output, setOutput] = createSignal({});
  createEffect(async () => {
    const result = await Promise.resolve(true);
    setOutput(prev => ({ ...prev, result }));
  }/*fill*/);
  return <main><span>{JSON.stringify(output())}</span></main>;
}"#,
        CLIENT,
        IN_CLIENT,
    ),
    // Reported in the client build: `solid-js` throws there, not on the server.
    (
        "effect in a component",
        r#"import { createEffect, createSignal } from "solid-js";
export const App = () => {
  const [n, setN] = createSignal(1);
  createEffect(() => n()/*fill*/);
  return <p>{n()}</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    // `executes` (research F1-P): a one-element pattern of a proven primitive's tuple completes
    // (an array literal's built-in iterator, which the module leaves intact).
    (
        "effect in a component, after a one-element signal pattern",
        r#"import { createEffect, createSignal } from "solid-js";
export const App = () => {
  const [n] = createSignal(1);
  createEffect(() => n()/*fill*/);
  return <p>{n()}</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    // Its twin: the module may replace the array iterator (F4), so the pattern may run its code.
    (
        "effect in a component, after a one-element signal pattern, the iterator written",
        r#"import { createEffect, createSignal } from "solid-js";
Array.prototype[Symbol.iterator] = Array.prototype[Symbol.iterator];
export const App = () => {
  const [n] = createSignal(1);
  createEffect(() => n()/*fill*/);
  return <p>{n()}</p>;
};"#,
        CLIENT,
        SILENT,
    ),
    (
        "render effect in a component",
        r#"import { createRenderEffect, createSignal } from "solid-js";
export const App = () => {
  const [n, setN] = createSignal(1);
  createRenderEffect(() => n()/*fill*/);
  return <p>{n()}</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "aliased import",
        r#"import { createEffect as effect } from "solid-js";
export const App = () => {
  effect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "namespace member, parenthesized and optional calls",
        r#"import * as S from "solid-js";
export const App = () => {
  (S.createEffect)?.(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "sol-pr23 P1 / gate-pr23 A: a helper the render calls",
        r#"import { createEffect, createRenderEffect } from "solid-js";
export function compute() {
  let count = 0;
  createEffect(() => ++count/*fill*/);
  return count;
}
export const App = () => <p>{String(compute())}</p>;"#,
        // A missed report: `executes` follows no direct call of a module function yet, and
        // no native element's expression container.
        CLIENT,
        SILENT,
    ),
    (
        "gate-pr23 A: the browser !isServer branch",
        r#"import { createEffect } from "solid-js";
import { isServer } from "@solidjs/web";
export const App = () => {
  if (!isServer) createEffect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "after a server-only return",
        r#"import { createEffect } from "solid-js";
import { isServer } from "@solidjs/web";
function setup() {
  if (isServer) return;
  createEffect(() => 1/*fill*/);
}
export const App = () => { setup(); return <p>x</p>; };"#,
        // Reported: `executes` follows the direct call of a module function (F1-D, M7).
        CLIENT,
        IN_CLIENT,
    ),
    // Silent: the client build never runs it.
    (
        "gate-pr23 A: the named isServer guard",
        r#"import { createEffect } from "solid-js";
import { isServer } from "@solidjs/web";
export const App = () => {
  if (isServer) createEffect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "gate-pr23 A: an aliased named guard",
        r#"import { createEffect } from "solid-js";
import { isServer as ssr } from "@solidjs/web";
export const App = () => {
  ssr ? createEffect(() => 1/*fill*/) : null;
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "gate-pr23 A: an early client return",
        r#"import { createEffect, createRenderEffect } from "solid-js";
import { isServer } from "@solidjs/web";
function serverOnly() {
  if (!isServer) return;
  createRenderEffect(() => 1/*fill*/);
}
export const App = () => { serverOnly(); return <p>x</p>; };"#,
        NONE,
        SILENT,
    ),
    (
        "gate-pr23 A: the namespace guard (not folded)",
        r#"import { createEffect } from "solid-js";
import * as web from "@solidjs/web";
export const App = () => {
  if (web.isServer) createEffect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "gate-pr23: a constant test",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  if (false) createEffect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "a function nothing runs",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  const later = () => createEffect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    // C9 (#77 items 4 and 5): a spread array literal's elements, a chain of `const` aliases
    // read where each holds its value.
    (
        "a spread of one function",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  createEffect(...[() => 1]/*fill*/);
  return <p>x</p>;
};"#,
        // A missed report: a spread runs the array's iterator, a built-in the module may
        // replace (`executes`: the operand may not complete).
        CLIENT,
        SILENT,
    ),
    (
        "a spread of a spread literal and an empty one",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  createEffect(...[...[() => 1]], ...[]/*fill*/);
  return <p>x</p>;
};"#,
        // A missed report, as above.
        CLIENT,
        SILENT,
    ),
    (
        "a const alias",
        r#"import { createEffect } from "solid-js";
const effect = createEffect;
export const App = () => {
  effect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "a chain of const aliases",
        r#"import { createRenderEffect } from "solid-js";
const a = createRenderEffect;
const effect = (a);
export const App = () => {
  effect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "a signals const alias",
        r#"import { createEffect } from "@solidjs/signals";
const effect = createEffect;
export const App = () => {
  effect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        BOTH,
        EVERYWHERE,
    ),
    // The false negatives the facts leave (documented): each throws in the client build.
    (
        "a const alias read from a function declaration",
        r#"import { createEffect } from "solid-js";
const effect = createEffect;
export function App() {
  effect(() => 1/*fill*/);
  return <p>x</p>;
}"#,
        CLIENT,
        SILENT,
    ),
    (
        "a let alias",
        r#"import { createEffect } from "solid-js";
let effect = createEffect;
export const App = () => {
  effect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        CLIENT,
        SILENT,
    ),
    (
        "a spread literal and an unknown spread",
        r#"import { createEffect } from "solid-js";
const rest = [];
export const App = () => {
  createEffect(...[() => 1], ...rest/*fill*/);
  return <p>x</p>;
};"#,
        CLIENT,
        SILENT,
    ),
    (
        "a spread of a call's array",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  createEffect(...[, () => 1].slice(1)/*fill*/);
  return <p>x</p>;
};"#,
        CLIENT,
        SILENT,
    ),
    // `@solidjs/signals`: one implementation, which throws in either build.
    (
        "signals effect",
        r#"import { createEffect } from "@solidjs/signals";
export const App = () => {
  createEffect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        BOTH,
        EVERYWHERE,
    ),
    (
        "signals render effect",
        r#"import { createRenderEffect } from "@solidjs/signals";
import { flush } from "@solidjs/signals";
export const App = () => {
  createRenderEffect(() => 1/*fill*/);
  flush();
  return <p>x</p>;
};"#,
        BOTH,
        EVERYWHERE,
    ),
    (
        "signals render effect, flushed by its scheduler",
        r#"import { createRenderEffect } from "@solidjs/signals";
export const App = () => {
  createRenderEffect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        BOTH,
        EVERYWHERE,
    ),
    (
        "signals effect in the client branch",
        r#"import { createEffect } from "@solidjs/signals";
import { isServer } from "@solidjs/web";
export const App = () => {
  if (!isServer) createEffect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "signals effect in the server branch",
        r#"import { createEffect } from "@solidjs/signals";
import { isServer } from "@solidjs/web";
export const App = () => {
  if (isServer) createEffect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        // A missed report: the rule filters on the client build's `executes`, which never
        // runs it.
        SERVER,
        SILENT,
    ),
    // ---- The call never runs (research F1, `executes`; #253, the review bank's S2, S3, S8
    // and S9 shapes): silent, and nothing throws; beside each, the same carrier with the call
    // running, which throws (reported where `executes` follows the carrier).
    (
        "#253: after a caught IIFE that throws",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  try { (() => { throw 0; })(); createEffect(() => 1/*fill*/); } catch {}
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "#253's twin: after an IIFE that returns",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  try { (() => {})(); createEffect(() => 1/*fill*/); } catch (e) { throw e; }
  return <p>x</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "S2: after a caught throw",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  try { throw 0; createEffect(() => 1/*fill*/); } catch {}
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "S2: after a break",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  bank: { break bank; createEffect(() => 1/*fill*/); }
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "S2: after a break's twin",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  bank: { createEffect(() => 1/*fill*/); }
  return <p>x</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "S2: after a helper that throws, caught",
        r#"import { createEffect } from "solid-js";
function invariant() { throw 0; }
export const App = () => {
  try { invariant(); createEffect(() => 1/*fill*/); } catch {}
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "S2: after a helper that returns",
        r#"import { createEffect } from "solid-js";
function invariant() {}
export const App = () => {
  invariant();
  createEffect(() => 1/*fill*/);
  return <p>x</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "S2: an argument that throws, caught",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  try { createEffect((() => { throw 0; })()/*fill*/); } catch {}
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "S2: an undeclared argument, caught",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  try { createEffect(compute/*fill*/); } catch {}
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "S3: in an arrow never called",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  const never = () => { createEffect(() => 1/*fill*/); };
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "S3: in an arrow called (F1-D: the direct call runs it)",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  const never = () => { createEffect(() => 1/*fill*/); };
  never();
  return <p>x</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "S3: in a callback of an empty array",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  [].forEach(() => { createEffect(() => 1/*fill*/); });
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "S3: in a callback of a one-element array (a missed report)",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  [0].forEach(() => { createEffect(() => 1/*fill*/); });
  return <p>x</p>;
};"#,
        CLIENT,
        SILENT,
    ),
    (
        "S3: a component under <Show when={false}>",
        r#"import { createEffect, Show } from "solid-js";
const Inner = () => { createEffect(() => 1/*fill*/); return null; };
export const App = () => <Show when={false}><Inner /></Show>;"#,
        NONE,
        SILENT,
    ),
    (
        "S3: a component a native element holds",
        r#"import { createEffect } from "solid-js";
const Inner = () => { createEffect(() => 1/*fill*/); return null; };
export const App = () => <div><Inner /></div>;"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "S3: a component in a <template>",
        r#"import { createEffect } from "solid-js";
const Inner = () => { createEffect(() => 1/*fill*/); return null; };
export const App = () => <template><Inner /></template>;"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "S3: a component's JSX value never mounted",
        r#"import { createEffect } from "solid-js";
const Inner = () => { createEffect(() => 1/*fill*/); return null; };
export const App = () => { const unused = <Inner />; return <p>x</p>; };"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "S8: a function value replaced before the call",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  let f = () => { createEffect(() => 1/*fill*/); };
  f = () => {};
  f();
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "S8: a function value called (F1-D: the direct call runs it)",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  let f = () => { createEffect(() => 1/*fill*/); };
  f();
  return <p>x</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "S8: a local component replaced before it renders",
        r#"import { createEffect } from "solid-js";
let Inner = () => { createEffect(() => 1/*fill*/); return null; };
Inner = () => null;
export const App = () => <div><Inner /></div>;"#,
        NONE,
        SILENT,
    ),
    (
        "S9: an array whose forEach an own property replaces",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  const xs = [0];
  xs.forEach = () => {};
  xs.forEach(() => { createEffect(() => 1/*fill*/); });
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "S9: a function whose call an own property replaces",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  const g = () => { createEffect(() => 1/*fill*/); };
  g.call = () => {};
  g.call(null);
  return <p>x</p>;
};"#,
        NONE,
        SILENT,
    ),
    (
        "S9: a function called through call (a missed report)",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  const g = () => { createEffect(() => 1/*fill*/); };
  g.call(null);
  return <p>x</p>;
};"#,
        CLIENT,
        SILENT,
    ),
];

/// The rule on `source` under a host whose build is `build`, the file unchecked.
fn reported(source: &str, build: Result<Build, Unbuilt>) -> bool {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx()).unwrap();
    let render = RenderConfig {
        build,
        ..RenderConfig::UNKNOWN
    };
    let options = AnalysisOptions {
        host: Host {
            programs: TypeScope::Unchecked,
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

/// The environments every probe runs in (`modes.rs`'s).
const ENVIRONMENTS: [(&str, &str); 2] = [("production", "ours"), ("development", "ours+dev=true")];

/// Renders `App` under a root and flushes, in either build.
const FOOTER: &str = "\nimport { createRoot as __root, flush as __flush } from \"solid-js\";\n__root(() => App());\n__flush();\n";

/// Per probe and environment, the errors each build's runs recorded: `(client, server)`, the
/// client's being the fresh client's and the hydratable output's.
fn run_builds(probes: &[(String, String)]) -> Vec<Vec<(Vec<String>, Vec<String>)>> {
    let mut input: Vec<serde_json::Value> = Vec::new();
    for (key, source) in probes {
        let source = format!("{source}{FOOTER}");
        for (env, side) in ENVIRONMENTS {
            let backend = Backend::parse(side).unwrap();
            let compile = |mode: Mode| match backend.compile(key, "probe.jsx", &source, mode) {
                Ok(code) => code,
                Err(error) => panic!("{key}: compile: {error}"),
            };
            input.push(serde_json::json!({
                "key": key,
                "env": env,
                "client": compile(Mode::Dom),
                "hydrate": compile(Mode::DomHydratable),
                "server": compile(Mode::Ssr),
            }));
        }
    }
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("modes.cjs"))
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
    results
        .chunks(ENVIRONMENTS.len())
        .map(|runs| {
            runs.iter()
                .map(|result| {
                    let errors: Vec<String> = result["errors"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|error| error.as_str().unwrap().to_owned())
                        .collect();
                    let (server, client): (Vec<String>, Vec<String>) = errors
                        .into_iter()
                        .partition(|error| error.starts_with("server"));
                    (client, server)
                })
                .collect()
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_rule_agrees_with_the_runtime() {
    let mut failures = Vec::new();
    // The rule, and the soundness of what it declares.
    for (name, source, throws, reports) in PROBES {
        assert_eq!(source.matches(HOLE).count(), 1, "{name}");
        let found = Reports {
            client: reported(source, Ok(Build::Client)),
            server: reported(source, Ok(Build::Server)),
            unknown: reported(source, Err(Unbuilt::Unstated)),
        };
        if found != *reports {
            failures.push(format!("{name}: reports {found:?}, declared {reports:?}"));
        }
        let sound = (!found.client || throws.client)
            && (!found.server || throws.server)
            && (!found.unknown || (throws.client && throws.server));
        if !sound {
            failures.push(format!(
                "{name}: reports {found:?} where it throws {throws:?}"
            ));
        }
    }
    // The builds, both environments.
    let probes: Vec<(String, String)> = PROBES
        .iter()
        .map(|(name, source, ..)| ((*name).to_owned(), (*source).to_owned()))
        .collect();
    let filled: Vec<(String, String)> = PROBES
        .iter()
        .map(|(name, source, ..)| {
            (
                format!("{name} (filled)"),
                source.replace(HOLE, ", () => {}"),
            )
        })
        .collect();
    let mut checked = 0;
    for ((name, _, throws, _), (runs, filled)) in PROBES
        .iter()
        .zip(run_builds(&probes).into_iter().zip(run_builds(&filled)))
    {
        for (index, ((client, server), (filled_client, filled_server))) in
            runs.iter().zip(&filled).enumerate()
        {
            let env = ENVIRONMENTS[index].0;
            // The filled twin runs clean: the probe's only error is the missing effect.
            if !filled_client.is_empty() || !filled_server.is_empty() {
                failures.push(format!(
                    "{name} [{env}] filled: {filled_client:?} {filled_server:?}"
                ));
            }
            let ran = Throws {
                client: !client.is_empty(),
                server: !server.is_empty(),
            };
            if ran == *throws {
                checked += 1;
            } else {
                failures.push(format!(
                    "{name} [{env}]: throws {ran:?}, declared {throws:?}: {client:?} {server:?}"
                ));
            }
            // A client probe throws in both the fresh and the hydratable output.
            if throws.client {
                for label in ["client", "hydrate"] {
                    if !client.iter().any(|error| error.starts_with(label)) {
                        failures.push(format!("{name} [{env}]: no error in {label}: {client:?}"));
                    }
                }
            }
        }
    }
    // Hydration, production: the probe against its filled twin.
    let side = Backend::parse("ours").unwrap();
    let config = Config {
        a: &side,
        b: &side,
        threads: 4,
        save_a: None,
        normalize_keys: false,
        fix_check: None,
        dump: false,
        progress: false,
    };
    let cases: Vec<CaseInput> = PROBES
        .iter()
        .enumerate()
        .map(|(index, (_, source, ..))| {
            let input = |source: String| Input {
                path: format!("no-single-arg-create-effect/{index}.jsx").into(),
                filename: format!("probe{index}.jsx"),
                source,
                kind: InputKind::Jsx,
            };
            let mut case = CaseInput::single(input((*source).to_owned()));
            case.variants = Some([
                [None, None],
                [Some(input(source.replace(HOLE, ", () => {}"))), None],
            ]);
            case
        })
        .collect();
    for ((name, _, throws, _), result) in PROBES.iter().zip(run(&cases, &config)) {
        if let Some(crash) = &result.crash {
            failures.push(format!("{name} (hydration): crashed: {crash}"));
            continue;
        }
        // What the filled twin's effect function logs when it runs (`order`) is no throw: an
        // error or a console error is.
        let thrown = |client_side: bool| {
            result.differences.iter().any(|difference| {
                difference.scenario.starts_with("ssr") != client_side
                    && matches!(difference.category.as_str(), "error" | "console")
            })
        };
        let (client, server) = (thrown(true), thrown(false));
        let hydration = result.differences.iter().any(|difference| {
            difference.scenario.starts_with("hydrate")
                && matches!(difference.category.as_str(), "error" | "console")
        });
        if client != throws.client || server != throws.server {
            failures.push(format!(
                "{name} (hydration): differs client {client}, server {server}; declared {throws:?}: {:#?}",
                result.differences
            ));
        } else if throws.client && !throws.server && !hydration {
            failures.push(format!(
                "{name} (hydration): the client's hydration of the server's HTML does not throw: {:#?}",
                result.differences
            ));
        } else {
            checked += 1;
        }
    }
    eprintln!("no-single-arg-create-effect: {checked} runs held");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// ---- the project host's premises (opus-pr23-r2 B1, B2) ----------------------------------

use std::path::{Path, PathBuf};

use solid_project::{Checks, Project};
use solid_resolve::{NodeResolver, ResolveOptions};

/// The installed package `name` (`pnpm install`'s store).
fn package(name: &str) -> PathBuf {
    let store = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../node_modules/.pnpm");
    let prefix = format!("{}@2.0.4", name.replace('/', "+"));
    let entry = std::fs::read_dir(&store)
        .expect("pnpm install")
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .unwrap_or_else(|| panic!("{prefix} in {}", store.display()));
    std::fs::canonicalize(entry.path().join("node_modules").join(name)).unwrap()
}

/// A repository of its own under the temporary directory, with `files` (a text starting with
/// `@link ` is a symbolic link to the rest; `@solid <name>` one to the installed package).
fn repository(tag: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("solid-equiv-effect-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    let dir = std::fs::canonicalize(dir).unwrap();
    for (path, text) in files {
        let at = dir.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        if let Some(name) = text.strip_prefix("@solid ") {
            std::os::unix::fs::symlink(package(name), &at).unwrap();
        } else if let Some(target) = text.strip_prefix("@link ") {
            std::os::unix::fs::symlink(target, &at).unwrap();
        } else {
            std::fs::write(&at, text).unwrap();
        }
    }
    dir
}

/// Solid's packages as installed, under `prefix`.
fn solid(prefix: &str) -> Vec<(String, &'static str)> {
    ["solid-js", "@solidjs/signals", "@solidjs/web"]
        .iter()
        .map(|name| {
            let link: &'static str = Box::leak(format!("@solid {name}").into_boxed_str());
            (format!("{prefix}node_modules/{name}"), link)
        })
        .collect()
}

/// The one-function call at the module's top level: it runs when the module is loaded, in
/// whichever build loads it (not under a `createRoot`: `executes`, research F1, follows no
/// callback of it). Unchecked by its own pragma.
const ENTRY: &str = "// @ts-nocheck
import { createEffect, flush } from \"solid-js\";
createEffect(() => 1);
flush();
globalThis.__ran = true;
";

/// How many times the rule reports the file at `path`, checked by the project host (as
/// `solid-check` loads it) with no server render, resolving for `platform` and `conditions`.
fn project_reports(
    root: &Path,
    path: &Path,
    platform: Platform,
    conditions: Option<&[&str]>,
) -> usize {
    let options = ResolveOptions {
        platform,
        conditions: conditions.map(|list| list.iter().map(|name| (*name).to_owned()).collect()),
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
        render: RenderConfig {
            server_render: solid_semantic::host::Known::Known(false),
            ..defaults.render.clone()
        },
        ..defaults
    }
    .resolved_with(options.platform, options.conditions.as_deref());
    let resolver = NodeResolver::new(options).with_workspace(vec![root.to_owned()]);
    let mut project = Project::with_checks(resolver, checks);
    let path = path.display().to_string();
    let text = std::fs::read_to_string(&path).unwrap();
    project.update_many([(path.as_str(), text.as_str())]);
    let file = project.graph().file(&path).unwrap();
    project
        .diagnostics(file)
        .iter()
        .filter(|diagnostic| diagnostic.code == RULE)
        .count()
}

/// What a project resolves for (a platform, the conditions it lists) and the build that follows.
type Row = (
    Platform,
    Option<&'static [&'static str]>,
    Result<Build, Unbuilt>,
);

/// A redirect's name, its files beside the entry, and whether a browser bundle of it throws.
type Redirect = (&'static str, Vec<(&'static str, &'static str)>, bool);

/// One run of `runner/entries.cjs`.
#[derive(Debug)]
struct Ran {
    key: String,
    how: String,
    skipped: bool,
    threw: bool,
    solid: Option<String>,
    error: Option<String>,
}

fn run_entries(runs: &[serde_json::Value]) -> Vec<Ran> {
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("entries.cjs"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    {
        use std::io::Write as _;
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(serde_json::to_string(runs).unwrap().as_bytes())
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
        .map(|result| Ran {
            key: result["key"].as_str().unwrap().to_owned(),
            how: result["how"].as_str().unwrap().to_owned(),
            skipped: result["skipped"].as_bool().unwrap(),
            threw: result["threw"].as_bool().unwrap_or(false),
            solid: result["solid"].as_str().map(str::to_owned),
            error: result["error"].as_str().map(str::to_owned),
        })
        .collect()
}

/// opus-pr23-r2 B2 and its siblings: `Build::of_resolution` for a platform and a list of
/// conditions is the entry of `solid-js` the tools that resolve so load, and the rule reports
/// the project's module exactly where every one of them throws.
///
/// - `Platform::Node`: Node itself with `--conditions`, Bun when it is installed, and esbuild
///   for Node. They agree on every row (`node` holds whatever is listed).
/// - `Platform::Browser`: esbuild for the browser (it adds `browser`) and esbuild with exactly
///   the listed conditions (what this resolver and Vite's `resolve.conditions` do). Where the
///   fact is known they agree; where it is `Unbuilt::Conditions` they are shown to disagree,
///   or the runtime the condition names (Node for `node`, Bun for `bun`) loads another entry
///   than the browser bundle.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_project_s_build_is_the_entry_tools_load() {
    use Platform::{Browser, Node};
    let mut files = solid("");
    files.push(("package.json".to_owned(), "{ \"type\": \"module\" }\n"));
    files.push(("src/main.js".to_owned(), ENTRY));
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, text)| (path.as_str(), *text))
        .collect();
    let root = repository("build", &files);
    let entry = root.join("src/main.js");
    let unknown = Err(Unbuilt::Conditions);
    let rows: &[Row] = &[
        (Browser, None, Ok(Build::Client)),
        (Browser, Some(&["development"]), Ok(Build::Client)),
        (Browser, Some(&["react-native"]), Ok(Build::Client)),
        (Browser, Some(&["browser", "node"]), Ok(Build::Client)),
        (Browser, Some(&["node", "browser"]), Ok(Build::Client)),
        (Browser, Some(&["browser", "deno"]), Ok(Build::Client)),
        (Browser, Some(&["worker", "browser"]), Ok(Build::Server)),
        (Browser, Some(&["worker"]), Ok(Build::Server)),
        (Browser, Some(&["node"]), unknown),
        (Browser, Some(&["deno"]), unknown),
        (Browser, Some(&["bun"]), unknown),
        (Node, None, Ok(Build::Server)),
        // B2's reproducer.
        (Node, Some(&["development"]), Ok(Build::Server)),
        (Node, Some(&["production"]), Ok(Build::Server)),
        (Node, Some(&["deno"]), Ok(Build::Server)),
        (Node, Some(&["bun"]), Ok(Build::Server)),
        (Node, Some(&["worker"]), Ok(Build::Server)),
        (Node, Some(&["browser", "worker"]), Ok(Build::Server)),
        (Node, Some(&["browser"]), Ok(Build::Client)),
        (Node, Some(&["browser", "development"]), Ok(Build::Client)),
    ];
    let mut runs = Vec::new();
    for (index, (platform, conditions, _)) in rows.iter().enumerate() {
        let listed: Vec<&str> = conditions.map(<[&str]>::to_vec).unwrap_or_default();
        let hows: &[&str] = match (platform, conditions) {
            (Node, _) => &["node", "bun", "esbuild-node"],
            // The defaults: a browser bundle (this resolver's own default set names `browser`).
            (Browser, None) => &["esbuild-browser"],
            // The runtimes the condition may name, beside the two bundles.
            (Browser, Some(_)) => &["esbuild-browser", "esbuild-neutral", "node", "bun"],
        };
        for how in hows {
            runs.push(serde_json::json!({
                "key": index.to_string(),
                "entry": entry,
                "how": how,
                "conditions": listed,
            }));
        }
    }
    let ran = run_entries(&runs);
    let mut failures = Vec::new();
    let mut executed = 0;
    for (index, (platform, conditions, expected)) in rows.iter().enumerate() {
        let row = format!("{platform:?} {conditions:?}");
        assert_eq!(
            Build::of_resolution(*platform, *conditions),
            *expected,
            "{row}"
        );
        let of_row: Vec<&Ran> = ran
            .iter()
            .filter(|run| run.key == index.to_string() && !run.skipped)
            .collect();
        executed += of_row.len();
        // An entry of `solid-js`'s own in every run; the client's throws, the server's not.
        for run in &of_row {
            let client = match run.solid.as_deref() {
                Some(file) if file.starts_with("solid.") => true,
                Some(file) if file.starts_with("server.") => false,
                other => {
                    failures.push(format!("{row} [{}]: loaded {other:?}", run.how));
                    continue;
                }
            };
            if run.threw != client {
                failures.push(format!(
                    "{row} [{}]: {:?} threw {} ({:?})",
                    run.how, run.solid, run.threw, run.error
                ));
            }
        }
        // The tools that resolve as the row says: the two bundles for a browser platform, every
        // one for Node.
        let resolves_so = |run: &&&Ran| *platform == Node || run.how.starts_with("esbuild-");
        let threw: Vec<bool> = of_row
            .iter()
            .filter(resolves_so)
            .map(|run| run.threw)
            .collect();
        match expected {
            Ok(build) => {
                let client = *build == Build::Client;
                if threw.iter().any(|threw| *threw != client) {
                    failures.push(format!("{row}: {build:?}, but {of_row:#?}"));
                }
            }
            Err(_) => {
                // Not known: some tool that could be meant loads the other entry.
                let all: Vec<bool> = of_row.iter().map(|run| run.threw).collect();
                if all.iter().all(|threw| *threw == all[0]) {
                    failures.push(format!(
                        "{row}: unknown, but every tool agrees: {of_row:#?}"
                    ));
                }
            }
        }
        // The rule: reported exactly on a proven client build, where every such tool throws.
        let reports = project_reports(&root, &entry, *platform, *conditions);
        let should = *expected == Ok(Build::Client);
        if (reports == 1) != should {
            failures.push(format!("{row}: {reports} reports, {expected:?}"));
        }
        if reports > 0 && threw.iter().any(|threw| !threw) {
            failures.push(format!(
                "{row}: reported where a tool does not throw: {of_row:#?}"
            ));
        }
    }
    let _ = std::fs::remove_dir_all(&root);
    eprintln!("no-single-arg-create-effect: {executed} entry runs held");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A compatibility module under Solid's name: its `createEffect` takes one function (Solid's
/// own `createTrackedEffect`), so the one-function call does not throw.
const COMPAT: &str =
    "export { createRoot, createTrackedEffect as createEffect, flush } from \"solid-real\";\n";

/// opus-pr23-r2 B1 and its siblings: a project whose own resolution sends `solid-js` to
/// another module is not reported (`Resolver::solid_redirects`), and a browser bundle of it,
/// which follows the same redirect, does not throw. The control, with the package as
/// installed, throws and is reported.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_redirected_solid_is_not_reported() {
    let cases: Vec<Redirect> = vec![
        ("control: as installed", vec![], true),
        (
            "control: an alias of the project's own sources",
            vec![(
                "tsconfig.json",
                r#"{ "compilerOptions": { "allowJs": true, "baseUrl": ".", "paths": { "@/*": ["./src/*"] } } }"#,
            )],
            true,
        ),
        (
            "B1: tsconfig paths",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "checkJs": false, "baseUrl": ".", "paths": { "solid-js": ["./compat.js"] } } }"#,
                ),
                ("compat.js", COMPAT),
            ],
            false,
        ),
        (
            "tsconfig paths, no allowJs",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "paths": { "solid-js": ["./compat.js"] } } }"#,
                ),
                ("compat.js", COMPAT),
            ],
            false,
        ),
        (
            "an extended config's paths",
            vec![
                ("tsconfig.json", r#"{ "extends": "./config/base.json" }"#),
                (
                    "config/base.json",
                    r#"{ "compilerOptions": { "allowJs": true, "paths": { "solid-js": ["../compat.js"] } } }"#,
                ),
                ("compat.js", COMPAT),
            ],
            false,
        ),
        (
            "a wildcard",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "paths": { "solid-*": ["./shims/solid-*.js"] } } }"#,
                ),
                ("shims/solid-js.js", COMPAT),
                (
                    "shims/solid-real.js",
                    "export * from \"../node_modules/solid-real/dist/solid.js\";\n",
                ),
            ],
            false,
        ),
        (
            "baseUrl",
            vec![
                (
                    "tsconfig.json",
                    r#"{ "compilerOptions": { "allowJs": true, "baseUrl": "./shims" } }"#,
                ),
                ("shims/solid-js.js", COMPAT),
            ],
            false,
        ),
        (
            "a linked directory",
            vec![
                ("node_modules/solid-js", "@link ../my-solid"),
                (
                    "my-solid/package.json",
                    r#"{ "name": "solid-js", "type": "module", "exports": { ".": "./index.js" } }"#,
                ),
                ("my-solid/index.js", COMPAT),
            ],
            false,
        ),
        (
            "another package installed under the name",
            vec![
                (
                    "node_modules/solid-js/package.json",
                    r#"{ "name": "solid-compat", "version": "1.0.0", "type": "module", "exports": { ".": "./index.js" } }"#,
                ),
                ("node_modules/solid-js/index.js", COMPAT),
            ],
            false,
        ),
        (
            "a browser field",
            vec![
                (
                    "package.json",
                    r#"{ "type": "module", "browser": { "solid-js": "./compat.js" } }"#,
                ),
                ("compat.js", COMPAT),
            ],
            false,
        ),
    ];
    let mut roots = Vec::new();
    let mut runs = Vec::new();
    for (index, (_, extra, _)) in cases.iter().enumerate() {
        let mut files: Vec<(String, &str)> = vec![
            ("node_modules/solid-real".to_owned(), "@solid solid-js"),
            (
                "node_modules/@solidjs/signals".to_owned(),
                "@solid @solidjs/signals",
            ),
            (
                "node_modules/@solidjs/web".to_owned(),
                "@solid @solidjs/web",
            ),
            ("src/main.js".to_owned(), ENTRY),
        ];
        if !extra
            .iter()
            .any(|(path, _)| path.starts_with("node_modules/solid-js"))
        {
            files.push(("node_modules/solid-js".to_owned(), "@solid solid-js"));
        }
        if !extra.iter().any(|(path, _)| *path == "package.json") {
            files.push(("package.json".to_owned(), "{ \"type\": \"module\" }\n"));
        }
        files.extend(extra.iter().map(|(path, text)| ((*path).to_owned(), *text)));
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), *text))
            .collect();
        let root = repository(&format!("alias{index}"), &files);
        runs.push(serde_json::json!({
            "key": index.to_string(),
            "entry": root.join("src/main.js"),
            "how": "esbuild-browser",
            "conditions": [],
        }));
        roots.push(root);
    }
    let ran = run_entries(&runs);
    let mut failures = Vec::new();
    for (((name, _, throws), root), run) in cases.iter().zip(&roots).zip(&ran) {
        if run.threw != *throws {
            failures.push(format!(
                "{name}: threw {}, declared {throws}: {run:?}",
                run.threw
            ));
        }
        let reports = project_reports(root, &root.join("src/main.js"), Platform::Browser, None);
        // Reported exactly where the bundle throws: silent on every redirect, and the controls
        // are still reported (the fact does not silence a project that only aliases its own).
        if (reports == 1) != *throws {
            failures.push(format!("{name}: {reports} reports, throws {throws}"));
        }
    }
    for root in &roots {
        let _ = std::fs::remove_dir_all(root);
    }
    eprintln!(
        "no-single-arg-create-effect: {} redirect runs held",
        ran.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// ---- the build fact: a Vite SSR app's builds, as `solid-check` loads it ----------------

/// A Solid 2 app Vite renders on the server, around `app` (the module both entries render, its
/// `App` export): its `package.json`, a Vite config naming the server entry (`build.ssr`), the
/// `index.html` loading the client entry, the client entry (hydrating `App`), the server entry
/// (rendering it with `@solidjs/web`'s `renderToString`, and importing `server.jsx`, a helper
/// only it loads, holding `helper`).
fn vite_ssr_app(app: &str, helper: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "package.json",
            r#"{ "type": "module", "scripts": { "build": "vite build" }, "dependencies": { "solid-js": "2.0.4", "@solidjs/web": "2.0.4" } }"#
                .to_owned(),
        ),
        (
            "vite.config.ts",
            "import { defineConfig } from 'vite';\nimport solid from 'vite-plugin-solid';\nexport default defineConfig({ plugins: [solid({ ssr: true })], build: { ssr: 'src/entry-server.jsx' } });\n".to_owned(),
        ),
        (
            "index.html",
            "<!doctype html><html><body><div id=\"app\"></div><script type=\"module\" src=\"/src/entry-client.jsx\"></script></body></html>\n".to_owned(),
        ),
        (
            "src/entry-client.jsx",
            "// @ts-nocheck\nimport { hydrate } from '@solidjs/web';\nimport { App } from './app.jsx';\nhydrate(() => <App />, document.getElementById('app'));\n".to_owned(),
        ),
        (
            "src/entry-server.jsx",
            "// @ts-nocheck\nimport { renderToString } from '@solidjs/web';\nimport { App } from './app.jsx';\nimport { helper } from './lib/server.jsx';\nexport function render() { helper(); return renderToString(() => <App />); }\n".to_owned(),
        ),
        ("src/lib/server.jsx", helper.to_owned()),
        ("src/app.jsx", app.to_owned()),
    ]
}

/// The rule's reports in each module file of a Vite SSR app (`vite_ssr_app`), checked by the
/// project host with no configuration (no `render.serverRender`: the build is the graph's),
/// through the resolver `solid-check` uses.
fn ssr_reports(tag: &str, app: &str, helper: &str) -> std::collections::BTreeMap<String, usize> {
    let files = vite_ssr_app(app, helper);
    let dir = std::env::temp_dir().join(format!("solid-equiv-ssr-{}-{tag}", std::process::id()));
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
    let reports = texts
        .iter()
        .map(|(path, _)| {
            let file = project.graph().file(path).unwrap();
            let count = project
                .diagnostics(file)
                .iter()
                .filter(|diagnostic| diagnostic.code == RULE)
                .count();
            (
                path.strip_prefix(&format!("{}/", dir.display()))
                    .unwrap()
                    .to_owned(),
                count,
            )
        })
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    reports
}

/// The build fact (`solid_project::builds`) under the rule: in a Vite SSR app checked with no
/// configuration, both builds load the app both entries render (the server's renders), so every
/// probe the rule reports in either build (each one throws there:
/// `the_rule_agrees_with_the_runtime`) is reported in it, and nothing else is; a helper only the
/// server entry loads is never reported by `solid-js`'s client premise (gate-pr23 A). No Node
/// needed: the runtime half is `the_rule_agrees_with_the_runtime`'s, on the same sources.
#[test]
fn a_vite_ssr_app_s_module_is_the_client_build_s() {
    let mut failures = Vec::new();
    for (index, (name, source, throws, reports)) in PROBES.iter().enumerate() {
        let app = format!("// @ts-nocheck\n{}\n", source.replace(HOLE, ""));
        let helper = format!(
            "// @ts-nocheck\n{}\nexport function helper() {{ return App(); }}\n",
            source.replace(HOLE, "")
        );
        let found = ssr_reports(&index.to_string(), &app, &helper);
        let reported = found["src/app.jsx"] == 1;
        let expected = reports.client || reports.server;
        if reported != expected {
            failures.push(format!(
                "{name}: in the app, reported {reported}, expected {expected} ({reports:?})"
            ));
        }
        if reported && !(throws.client || throws.server) {
            failures.push(format!(
                "{name}: reported in the app, no throw in either build"
            ));
        }
        // The server's helper: reported only where the server build throws (`@solidjs/signals`
        // in a branch the server runs), never for `solid-js` (gate-pr23 A).
        let helper = found["src/lib/server.jsx"] == 1;
        let expected = reports.server || (reports.unknown && throws.server);
        if helper != expected {
            failures.push(format!(
                "{name}: in the server's helper, reported {helper}, expected {expected}"
            ));
        }
        if helper && !throws.server {
            failures.push(format!(
                "{name}: reported in the server's helper, no throw there"
            ));
        }
        for file in ["src/entry-client.jsx", "src/entry-server.jsx"] {
            if found[file] != 0 {
                failures.push(format!("{name}: reported in {file}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

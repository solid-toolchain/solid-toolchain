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
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_diff::{Input, InputKind};
use solid_equiv::{Backend, CaseInput, Config, Mode, run, runner_dir};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Build, Host, Known, RenderConfig, TypeScope};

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
const IN_SERVER: Reports = Reports {
    client: false,
    server: true,
    unknown: false,
};
const SILENT: Reports = Reports {
    client: false,
    server: false,
    unknown: false,
};

/// (name, source, the runtime, the rule).
const PROBES: &[(&str, &str, Throws, Reports)] = &[
    // Reported in the client build: `solid-js` throws there, not on the server.
    (
        "effect in a component",
        r#"import { createEffect, createSignal } from "solid-js";
export const App = () => {
  const [n] = createSignal(1);
  createEffect(() => n()/*fill*/);
  return <p>{n()}</p>;
};"#,
        CLIENT,
        IN_CLIENT,
    ),
    (
        "render effect in a component",
        r#"import { createRenderEffect, createSignal } from "solid-js";
export const App = () => {
  const [n] = createSignal(1);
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
        CLIENT,
        IN_CLIENT,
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
    // The false negatives the facts leave (documented): each throws in the client build.
    (
        "a spread of one function",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  createEffect(...[() => 1]/*fill*/);
  return <p>x</p>;
};"#,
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
        SERVER,
        IN_SERVER,
    ),
];

/// The rule on `source` under a host whose build is `build`, the file unchecked.
fn reported(source: &str, build: Known<Build>) -> bool {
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
            client: reported(source, Known::Known(Build::Client)),
            server: reported(source, Known::Known(Build::Server)),
            unknown: reported(source, Known::Unknown),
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
        threads: 8,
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

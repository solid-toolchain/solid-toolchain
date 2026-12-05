//! `solid/reactivity`'s expected-function kind against Solid 2.0.4, for the calls fact C9 adds
//! (#77 items 4 and 5): a chain of `const` aliases of the primitive's import, read where each
//! holds its value (`PrimitiveCall::aliased`), and a spread array literal's elements
//! (`PrimitiveCall::arity`).
//!
//! Each probe is a pair: a call the rule already reports (the import binding itself, every
//! argument written) and its twin written through an alias or a spread literal. The rule must
//! report both, once each, in an unchecked `.jsx` file; and both must run the same in every
//! build (`runner/modes.cjs`, as `no_single_arg_create_effect.rs` runs it: the fresh client, the
//! hydratable client and the server, in production and in development), failing in the client
//! build: the twin is the call the rule reports, whatever its spelling.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, RenderConfig, TypeScope};

const RULE: &str = "solid/reactivity";

/// The expected-function message's opening.
const MESSAGE: &str = "takes a function as its first argument";

/// (name, the call the rule reports, its twin).
const PAIRS: &[(&str, &str, &str)] = &[
    (
        "a const alias of createMemo",
        r#"import { createMemo } from "solid-js";
export const App = () => {
  const m = createMemo(5);
  return <p>{String(m())}</p>;
};"#,
        r#"import { createMemo } from "solid-js";
const memo = createMemo;
export const App = () => {
  const m = memo(5);
  return <p>{String(m())}</p>;
};"#,
    ),
    (
        "a chain of const aliases of untrack",
        r#"import { untrack } from "solid-js";
export const App = () => {
  const v = untrack(1);
  return <p>{String(v)}</p>;
};"#,
        r#"import { untrack } from "solid-js";
const a = untrack;
const read = (a);
export const App = () => {
  const v = read(1);
  return <p>{String(v)}</p>;
};"#,
    ),
    (
        "a const alias of createEffect",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  createEffect(5, () => {});
  return <p>x</p>;
};"#,
        r#"import { createEffect } from "solid-js";
const effect = createEffect;
export const App = () => {
  effect(5, () => {});
  return <p>x</p>;
};"#,
    ),
    (
        "createEffect given its effect function in a spread literal",
        r#"import { createEffect } from "solid-js";
export const App = () => {
  createEffect(5, () => {});
  return <p>x</p>;
};"#,
        r#"import { createEffect } from "solid-js";
export const App = () => {
  createEffect(5, ...[() => {}]);
  return <p>x</p>;
};"#,
    ),
];

/// The expected-function reports on `source`, an unchecked `.jsx` module.
fn reports(source: &str) -> usize {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::jsx()).unwrap();
    let render = RenderConfig::UNKNOWN;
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
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
    .iter()
    .filter(|diagnostic| diagnostic.message.contains(MESSAGE))
    .count()
}

/// The environments every probe runs in (`modes.rs`'s).
const ENVIRONMENTS: [(&str, &str); 2] = [("production", "ours"), ("development", "ours+dev=true")];

/// Renders `App` under a root and flushes, in either build.
const FOOTER: &str = "\nimport { createRoot as __root, flush as __flush } from \"solid-js\";\n__root(() => App());\n__flush();\n";

/// Per probe, per environment, the errors each build's runs recorded, in order.
fn errors(probes: &[(String, &str)]) -> Vec<Vec<Vec<String>>> {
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
                    result["errors"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|error| error.as_str().unwrap().to_owned())
                        .collect()
                })
                .collect()
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn aliases_and_spread_literals_are_the_call_the_rule_reports() {
    let mut failures = Vec::new();
    let mut probes = Vec::new();
    for (name, direct, twin) in PAIRS {
        let found = (reports(direct), reports(twin));
        if found != (1, 1) {
            failures.push(format!("{name}: reports {found:?}, expected (1, 1)"));
        }
        probes.push((format!("{name} (direct)"), *direct));
        probes.push((format!("{name} (twin)"), *twin));
    }
    let ran = errors(&probes);
    for ((name, ..), pair) in PAIRS.iter().zip(ran.chunks(2)) {
        let [direct, twin] = pair else { unreachable!() };
        for (index, (direct, twin)) in direct.iter().zip(twin).enumerate() {
            let env = ENVIRONMENTS[index].0;
            if direct != twin {
                failures.push(format!("{name} [{env}]: {direct:?} but {twin:?}"));
            }
            for label in ["client", "hydrate"] {
                if !twin.iter().any(|error| error.starts_with(label)) {
                    failures.push(format!("{name} [{env}]: no error in {label}: {twin:?}"));
                }
            }
        }
    }
    eprintln!(
        "expected function: {} pairs, each reported and run alike",
        PAIRS.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

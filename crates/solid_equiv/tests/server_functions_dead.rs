//! `solid/require-async-server-function` (#265) and `solid/no-browser-globals-in-server-function`
//! (#266) on server functions created in code that never runs (ruling M, research
//! gaps-server-rules), against Solid 2.0.4's server-function runtime (`runner/server_results.cjs`).
//!
//! Each probe is a module whose exported `run()` writes `v = String(get())`, `get` a server
//! function declared at the site, under a shape that kills the site (the review bank's rows S1–S3,
//! S8, S9) or a twin a token apart that keeps it. The module is compiled by `transformDirectives`
//! for each build, and `run()` called on the server (in a request event, as SSR code calls it) and
//! on the client (its reference's `fetch` is the server's own handler), in production and in
//! development. `run()` returns `"none"` unless the site ran: then the server returns `"1"` (#265)
//! or throws `document is not defined` (#266, the body runs in process), and the client
//! `"[object Promise]"` (its reference fetched; for #266 the server's body throws there).
//!
//! - Every dead form: neither build runs the site, and both rules are silent.
//! - Every twin: the builds the shape says run it do, and both rules report.
//! - `if (isServer)`: the client never creates the reference (#265 silent), SSR calls it (#266
//!   reported). `if (!isServer)`: the client fetches (#265 reported), and the server runs the body
//!   on that fetch (#266 reported: `CheckCx::reach` reads the body's server answer as the join of
//!   its creation in both builds; the read's throw is run below).
//! - A server function in a helper only server code calls (#287 P-2): the client never runs the
//!   helper, so #265 is silent.
//! - The closed world on function values (M10, rows S3, S8, S9): a generator whose result is
//!   discarded never runs its body, a function value replaced before its call and a function a
//!   replaced `forEach`/`call` is handed never run: both rules are silent, each beside a twin
//!   that runs (iterated, not replaced).
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::runner_dir;
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};
use solidjs_compiler::{TransformDirectivesOptions, transform_directives};

const RASF: &str = "solid/require-async-server-function";
const NBG: &str = "solid/no-browser-globals-in-server-function";

const RUN: &str = "// @ts-nocheck\n@IMPORTS@export function run() {\n  let v = \"none\";\n  @SITE@\n  return v;\n}\n@AFTER@";
const SITE_RASF: &str = r#"{ function get() { "use server"; return 1; } v = String(get()); }"#;
const SITE_NBG: &str =
    r#"{ function get() { "use server"; return document.title; } v = String(get()); }"#;
const IS_SERVER: &str = "import { isServer } from \"@solidjs/web\";\n";
const BOOM: &str = "function boom() { throw 1; }\n";

/// Which builds run the site.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Runs {
    Neither,
    Both,
    Server,
    Client,
}

struct Shape {
    id: &'static str,
    imports: &'static str,
    after: &'static str,
    wrap: &'static str,
    runs: Runs,
    /// A condition the mode facts do not decide: #266, which asks that its read provably runs
    /// in the server build, is silent (grant tier).
    undecided: bool,
}

const fn shape(id: &'static str, wrap: &'static str, runs: Runs) -> Shape {
    Shape {
        id,
        imports: "",
        after: "",
        wrap,
        runs,
        undecided: false,
    }
}

const SHAPES: &[Shape] = &[
    // Twins: the site runs in both builds.
    shape("live", "@SLOT@", Runs::Both),
    shape(
        "called-arrow",
        "const once = () => { @SLOT@ }; once();",
        Runs::Both,
    ),
    shape("foreach-one", "[0].forEach(() => { @SLOT@ });", Runs::Both),
    shape(
        "try-rethrow",
        "try { @SLOT@ } catch (e) { throw e; }",
        Runs::Both,
    ),
    shape("after-call", "String(1); @SLOT@", Runs::Both),
    Shape {
        undecided: true,
        ..shape("if-data", "if (Math.random() < 2) { @SLOT@ }", Runs::Both)
    },
    shape("if-true", "if (true) { @SLOT@ }", Runs::Both),
    shape(
        "after-silent-iife",
        "try { (() => {})(); @SLOT@ } catch (e) { throw e; }",
        Runs::Both,
    ),
    // S1: a condition the build folds.
    shape("if-false", "if (false) { @SLOT@ }", Runs::Neither),
    shape("while-false", "while (false) { @SLOT@ }", Runs::Neither),
    shape("and-false", "false && (() => { @SLOT@ })();", Runs::Neither),
    shape(
        "ternary-false",
        "false ? (() => { @SLOT@ })() : 0;",
        Runs::Neither,
    ),
    // S2: an abrupt predecessor.
    shape("after-return", "return v; @SLOT@", Runs::Neither),
    shape("after-break", "out: { break out; @SLOT@ }", Runs::Neither),
    shape(
        "after-throw",
        "try { throw 0; @SLOT@ } catch {}",
        Runs::Neither,
    ),
    shape(
        "after-throwing-iife",
        "try { (() => { throw 0; })(); @SLOT@ } catch {}",
        Runs::Neither,
    ),
    Shape {
        after: BOOM,
        ..shape(
            "after-throwing-helper",
            "try { boom(); @SLOT@ } catch {}",
            Runs::Neither,
        )
    },
    // S3: never invoked.
    shape(
        "uncalled-arrow",
        "const never = () => { @SLOT@ };",
        Runs::Neither,
    ),
    shape(
        "uncalled-function",
        "function never() { @SLOT@ }",
        Runs::Neither,
    ),
    shape(
        "empty-foreach",
        "[].forEach(() => { @SLOT@ });",
        Runs::Neither,
    ),
    shape(
        "arrow-called-only-dead",
        "const later = () => { @SLOT@ }; if (false) later();",
        Runs::Neither,
    ),
    // Builds.
    Shape {
        imports: IS_SERVER,
        ..shape("is-server", "if (isServer) { @SLOT@ }", Runs::Server)
    },
    Shape {
        imports: IS_SERVER,
        ..shape("not-is-server", "if (!isServer) { @SLOT@ }", Runs::Client)
    },
    // The closed world on function values (M10): S3, a generator whose result is dropped; S8, a
    // value replaced before its call; S9, a method replaced by one that ignores its arguments.
    shape(
        "generator-never-iterated",
        "function* gen() { @SLOT@ } gen();",
        Runs::Neither,
    ),
    shape(
        "generator-iterated",
        "function* gen() { @SLOT@ } [...gen()];",
        Runs::Both,
    ),
    shape(
        "reassigned-before-call",
        "let f = () => { @SLOT@ }; f = () => {}; f();",
        Runs::Neither,
    ),
    shape(
        "not-reassigned",
        "let f = () => { @SLOT@ }; f();",
        Runs::Both,
    ),
    shape(
        "own-foreach",
        "const xs = [0]; xs.forEach = () => {}; xs.forEach(() => { @SLOT@ });",
        Runs::Neither,
    ),
    shape(
        "own-foreach-kept",
        "const xs = [0]; xs.forEach(() => { @SLOT@ });",
        Runs::Both,
    ),
    shape(
        "own-call",
        "const g = () => { @SLOT@ }; g.call = () => {}; g.call(null);",
        Runs::Neither,
    ),
    shape(
        "own-call-kept",
        "const g = () => { @SLOT@ }; g.call(null);",
        Runs::Both,
    ),
];

/// #287 P-2: a server function written in a helper only server code calls, beside a twin whose
/// helper `run` calls too (in both builds).
const HELPERS: &[(&str, &str, bool)] = &[
    (
        "server-only-helper",
        "// @ts-nocheck\nfunction helper() { function inner() { \"use server\"; return 1; } return inner(); }\nexport async function outer() { \"use server\"; return helper(); }\nexport function run() { return \"none\"; }\n",
        false,
    ),
    (
        "shared-helper",
        "// @ts-nocheck\nfunction helper() { function inner() { \"use server\"; return 1; } return inner(); }\nexport async function outer() { \"use server\"; return helper(); }\nexport function run() { return String(helper()); }\n",
        true,
    ),
];

fn reported(rule: &str, source: &str) -> bool {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::ts()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        server_directive: Known::Known(Some("use server".to_owned())),
        server_installs_dom: Known::Known(false),
        effect_wrapper: Known::Known(true),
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
    let check = solid_check::rule(rule).expect("the rule");
    !solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
    .is_empty()
}

fn compile(source: &str, mode: &str, env: &str) -> String {
    let options = TransformDirectivesOptions {
        filename: Some("/app/src/module.ts".into()),
        root: Some("/app".into()),
        mode: Some(mode.into()),
        env: Some(env.into()),
        ..Default::default()
    };
    transform_directives(source.to_owned(), Some(options))
        .unwrap_or_else(|error| panic!("{source}: {}", error.reason))
        .code
}

fn run(cases: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("server_results.cjs"))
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

/// Every probe: (key, rule, source, which builds run the site, what the rule says).
fn probes() -> Vec<(String, &'static str, String, Runs, bool)> {
    let mut out = Vec::new();
    for (rule, site) in [(RASF, SITE_RASF), (NBG, SITE_NBG)] {
        for shape in SHAPES {
            let source = RUN
                .replace("@IMPORTS@", shape.imports)
                .replace("@AFTER@", shape.after)
                .replace("@SITE@", &shape.wrap.replace("@SLOT@", site));
            out.push((
                format!("{rule} {}", shape.id),
                rule,
                source,
                shape.runs,
                expected(rule, shape),
            ));
        }
    }
    out
}

/// What the rule should say: #265 reports where the client calls its reference, #266 where the
/// server build provably runs the read: wherever a build provably creates the function (the
/// server runs its body on a call from either build).
fn expected(rule: &str, shape: &Shape) -> bool {
    match rule {
        RASF => matches!(shape.runs, Runs::Both | Runs::Client),
        _ => shape.runs != Runs::Neither && !shape.undecided,
    }
}

#[test]
fn the_rules_are_silent_on_server_functions_created_in_dead_code() {
    let mut failures = Vec::new();
    for (key, rule, source, _, expected) in probes() {
        let found = reported(rule, &source);
        if found != expected {
            failures.push(format!("{key}: reported {found}\n{source}"));
        }
    }
    for (key, source, client_calls) in HELPERS {
        if reported(RASF, source) != *client_calls {
            failures.push(format!("{RASF} {key}: reported {}", !client_calls));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn dead_forms_never_run_and_their_twins_do() {
    let mut cases = Vec::new();
    let mut expect = Vec::new();
    for (key, rule, source, runs, ..) in probes() {
        for env in ["production", "development"] {
            cases.push(serde_json::json!({
                "key": format!("{key} ({env})"),
                "server": compile(&source, "server", env),
                "client": compile(&source, "client", env),
                "call": "run",
                "args": [],
                "env": env,
            }));
            expect.push((rule, runs));
        }
    }
    for (key, source, client_calls) in HELPERS {
        for env in ["production", "development"] {
            cases.push(serde_json::json!({
                "key": format!("{RASF} {key} ({env})"),
                "server": compile(source, "server", env),
                "client": compile(source, "client", env),
                "call": "run",
                "args": [],
                "env": env,
            }));
            expect.push((
                RASF,
                if *client_calls {
                    Runs::Both
                } else {
                    Runs::Neither
                },
            ));
        }
    }
    let results = run(&cases);
    assert_eq!(results.len(), cases.len());
    let mut failures = Vec::new();
    for (result, (rule, runs)) in results.iter().zip(expect) {
        let key = result["key"].as_str().unwrap_or("");
        assert!(result["error"].is_null(), "{key}: {}", result["error"]);
        let field = |name: &str| result[name].as_str().unwrap_or("").to_owned();
        let (server, client) = (field("reference"), field("client"));
        let none = "value:\"none\"";
        let server_ran = match rule {
            RASF => "value:\"1\"",
            _ => "throws:document is not defined",
        };
        let ok_server = if matches!(runs, Runs::Both | Runs::Server) {
            server == server_ran
        } else {
            server == none
        };
        let ok_client = if matches!(runs, Runs::Both | Runs::Client) {
            client == "value:\"[object Promise]\""
        } else {
            client == none
        };
        println!("{key}: server {server}, client {client}");
        if !ok_server || !ok_client {
            failures.push(format!(
                "{key}: expected {runs:?}, server {server}, client {client}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// `CheckCx::dead` in a server function's body (the review's probe, `solid_check`'s `dead`
/// rows): created by the client alone (`if (!isServer)`), the server still runs the body, on the
/// client's fetch; created in neither build, only the registry's own call (what a request with
/// its id runs: ruling R) does. `count()` on the server: the runner's registry call, then each
/// fetch.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_body_the_client_alone_creates_runs_on_the_server() {
    let module = |condition: &str| {
        format!(
            "// @ts-nocheck\nimport {{ isServer }} from \"@solidjs/web\";\nlet hits = 0;\nexport async function run() {{ if ({condition}) {{ const f = async () => {{ \"use server\"; hits++; return 1; }}; await f(); }} return \"done\"; }}\nexport function count() {{ return hits; }}\n"
        )
    };
    let probes = [("!isServer", "value:2"), ("false", "value:1")];
    let mut cases = Vec::new();
    for (condition, _) in probes {
        for env in ["production", "development"] {
            let source = module(condition);
            cases.push(serde_json::json!({
                "key": format!("{condition} ({env})"),
                "server": compile(&source, "server", env),
                "client": compile(&source, "client", env),
                "call": "run",
                "args": [],
                "caller": "count",
                "env": env,
            }));
        }
    }
    let results = run(&cases);
    let mut failures = Vec::new();
    for (result, (_, expected)) in results
        .iter()
        .zip(probes.iter().flat_map(|probe| [probe, probe]))
    {
        let key = result["key"].as_str().unwrap_or("");
        assert!(result["error"].is_null(), "{key}: {}", result["error"]);
        let hits = result["serverCaller"].as_str().unwrap_or("");
        println!("{key}: server count {hits}, client {}", result["client"]);
        if hits != *expected {
            failures.push(format!("{key}: server count {hits}, expected {expected}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Fact C in `CheckCx::reach` (#266): a `document` read in a body the client alone creates
/// (`if (!isServer)`) throws on the server when the client calls it, so #266 reports it; under
/// `false` no build creates it and nothing runs (silent); where the body's own `isServer` guard
/// returns first on the server, nothing throws (silent). `run()` awaits the call: the server
/// calls it in process where it creates it, the client fetches it. A production server answers
/// the client's call with `Internal Server Error` (a development one with the error's message);
/// the registered body, called in process (`registry`: what a request with its id runs),
/// shows the throw is the read's.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn a_document_read_the_client_alone_creates_throws_on_the_server() {
    let module = |condition: &str, guard: &str| {
        format!(
            "// @ts-nocheck\nimport {{ isServer }} from \"@solidjs/web\";\nexport async function run() {{ if ({condition}) {{ const f = async () => {{ \"use server\"; {guard}return document.title; }}; return await f(); }} return \"none\"; }}\n"
        )
    };
    const THROWS: &str = "rejected:document is not defined";
    const NONE: &str = "promise:\"none\"";
    // (condition, the body's own guard, reported, the server's own call, the client's).
    let probes = [
        ("!isServer", "", true, NONE, THROWS),
        ("!isServer", "if (!isServer) return 1; ", true, NONE, THROWS),
        ("true", "", true, THROWS, THROWS),
        ("isServer", "", true, THROWS, NONE),
        ("false", "", false, NONE, NONE),
        (
            "!isServer",
            "if (isServer) return 1; ",
            false,
            NONE,
            "promise:1",
        ),
    ];
    let mut cases = Vec::new();
    let mut expect = Vec::new();
    let mut failures = Vec::new();
    for (condition, guard, reported_expected, server, client) in probes {
        let source = module(condition, guard);
        if reported(NBG, &source) != reported_expected {
            failures.push(format!("{source}: reported {}", !reported_expected));
        }
        for env in ["production", "development"] {
            cases.push(serde_json::json!({
                "key": format!("{condition} {guard}({env})"),
                "server": compile(&source, "server", env),
                "client": compile(&source, "client", env),
                "call": "run",
                "args": [],
                "env": env,
            }));
            let client = if client == THROWS && env == "production" {
                "rejected:Internal Server Error"
            } else {
                client
            };
            expect.push((reported_expected, server, client));
        }
    }
    let results = run(&cases);
    assert_eq!(results.len(), cases.len());
    for (result, (reported, server, client)) in results.iter().zip(expect) {
        let key = result["key"].as_str().unwrap_or("");
        assert!(result["error"].is_null(), "{key}: {}", result["error"]);
        let field = |name: &str| result[name].as_str().unwrap_or("").to_owned();
        let found = (field("reference"), field("client"), field("registry"));
        println!(
            "{key}: server {}, client {}, registry {}",
            found.0, found.1, found.2
        );
        if found.0 != server || found.1 != client || (reported && found.2 != THROWS) {
            failures.push(format!(
                "{key}: found {found:?}, expected {server}, {client}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

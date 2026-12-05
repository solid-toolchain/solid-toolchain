//! `solid/require-async-server-function` against Solid 2.0.4's server-function runtime
//! (`runner/server_results.cjs`): each probe is compiled by `transformDirectives` for the server
//! and for the client, and its function called three ways, as an app calls it: the server
//! build's exported reference, in process in a request event (what SSR code calls); the
//! registered function (`getServerFunction(id)`, what the HTTP handler runs); and the client
//! build's reference, whose `fetch` is the server's own handler.
//!
//! Every probe the rule reports returns a non-Promise value from the server's reference and a
//! Promise from the client's (the message: the client gets a Promise of the value); the reported
//! caller (`getCount(n).toFixed(1)`) works on the server and throws on the client. Every probe
//! it leaves alone that returns a Promise does so on both sides. The configured runtimes show
//! why the message names the default runtime and the client only: `transformDirectResult` makes
//! the server's call a Promise, a client `responseHandler.intercept` answers synchronously, and
//! a `then` on `Number.prototype` (sol-pr15 P1's replaced prototype) leaves the client's call a
//! Promise.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_equiv::runner_dir;
use solid_kernel::{Severity, SourceType};
use solid_semantic::AnalysisOptions;
use solid_semantic::host::{Host, Known, OutputMode, RenderConfig};
use solidjs_compiler::{TransformDirectivesOptions, transform_directives};

const RULE: &str = "solid/require-async-server-function";

struct Probe {
    key: &'static str,
    source: &'static str,
    call: &'static str,
    caller: Option<&'static str>,
    server_config: Option<&'static str>,
    client_config: Option<&'static str>,
    reported: bool,
}

const fn probe(key: &'static str, source: &'static str, reported: bool) -> Probe {
    Probe {
        key,
        source,
        call: "f",
        caller: None,
        server_config: None,
        client_config: None,
        reported,
    }
}

const SYNC: &str = "export function f(n: number) { \"use server\"; return n + 1; }";

fn probes() -> Vec<Probe> {
    vec![
        Probe {
            caller: Some("caller"),
            ..probe(
                "a value, and a caller that uses it",
                "export function f(n: number) { \"use server\"; return n + 1; }\nexport function caller(n: number) { return f(n).toFixed(1); }",
                true,
            )
        },
        probe(
            "a template or null",
            "export const f = (n: number) => { \"use server\"; return n > 1 ? `${n}` : null; };",
            true,
        ),
        probe(
            "an object literal",
            "export function f(n: number) { \"use server\"; return { id: n, name: \"a\" }; }",
            true,
        ),
        probe(
            "an array literal",
            "export const f = function (n: number) { \"use server\"; return [n, 2]; };",
            true,
        ),
        probe(
            "undefined, through finally",
            "export function f(n: number) { \"use server\"; try { if (n) return undefined; return !n; } finally { n++; } }",
            true,
        ),
        // #204: an anonymous default export, extracted.
        Probe {
            call: "default",
            ..probe(
                "an anonymous default export",
                "export default function (n: number) { \"use server\"; return n + 1; }",
                true,
            )
        },
        // Silent: a Promise on both sides.
        probe(
            "async",
            "export async function f(n: number) { \"use server\"; return n + 1; }",
            false,
        ),
        probe(
            "a Promise returned",
            "export function f(n: number) { \"use server\"; return Promise.resolve(n + 1); }",
            false,
        ),
        probe(
            "isServer branch (sol-pr15 P1)",
            "import { isServer } from \"@solidjs/web\";\nexport function f(n: number) { \"use server\"; if (!isServer) return 0; return Promise.resolve(n); }",
            false,
        ),
        probe(
            "an erased void callback (sol-pr15 P1)",
            "const work: () => void = async () => {};\nexport function f(n: number) { \"use server\"; return work(); }",
            false,
        ),
        // Silent: a thenable the runtime treats as a Promise on the server.
        probe(
            "a thenable",
            "export function f(n: number) { \"use server\"; return { then(resolve: (v: number) => void) { resolve(n); } }; }",
            false,
        ),
        // The configured runtimes (the message's "default").
        Probe {
            server_config: Some("{ transformDirectResult: (value) => Promise.resolve(value) }"),
            ..probe("transformDirectResult", SYNC, true)
        },
        Probe {
            client_config: Some("{ responseHandler: { intercept: () => 7 } }"),
            ..probe("a client intercept", SYNC, true)
        },
        // Last: it replaces `Number.prototype.then` for the rest of the realm.
        probe(
            "Number.prototype.then replaced (sol-pr15 P1)",
            "Object.defineProperty(Number.prototype, \"then\", { configurable: true, value(resolve?: (n: number) => unknown) { return Promise.resolve(typeof resolve === \"function\" ? resolve(42) : 42); } });\nexport function f(n: number) { \"use server\"; return n + 1; }",
            true,
        ),
    ]
}

fn compile(source: &str, mode: &str) -> String {
    let options = TransformDirectivesOptions {
        filename: Some("/app/src/module.ts".into()),
        root: Some("/app".into()),
        mode: Some(mode.into()),
        env: Some("production".into()),
        ..Default::default()
    };
    transform_directives(source.to_owned(), Some(options))
        .unwrap_or_else(|error| panic!("{source}: {}", error.reason))
        .code
}

/// Whether the rule reports `source` (a `.ts` module, a DOM compile's host with the default
/// directive).
fn reported(source: &str) -> bool {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::ts()).unwrap();
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        server_directive: Known::Known(Some("use server".to_owned())),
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
    let check = solid_check::rule(RULE).expect("the rule");
    !solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[solid_check::RuleSetting::new(check, Severity::Warning)],
    )
    .is_empty()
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

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn reported_server_functions_return_a_value_on_the_server_and_a_promise_on_the_client() {
    let probes = probes();
    let cases: Vec<serde_json::Value> = probes
        .iter()
        .map(|probe| {
            serde_json::json!({
                "key": probe.key,
                "server": compile(probe.source, "server"),
                "client": compile(probe.source, "client"),
                "call": probe.call,
                "args": [1],
                "caller": probe.caller,
                "serverConfig": probe.server_config,
                "clientConfig": probe.client_config,
            })
        })
        .collect();
    let results = run(&cases);
    assert_eq!(results.len(), probes.len());
    let mut failures = Vec::new();
    for (probe, result) in probes.iter().zip(&results) {
        let field = |name: &str| result[name].as_str().unwrap_or("").to_owned();
        assert!(
            result["error"].is_null(),
            "{}: {}",
            probe.key,
            result["error"]
        );
        if reported(probe.source) != probe.reported {
            failures.push(format!(
                "{}: the rule's verdict is not {}",
                probe.key, probe.reported
            ));
        }
        let (reference, registry, client) =
            (field("reference"), field("registry"), field("client"));
        let mut expect = |ok: bool, what: &str| {
            if !ok {
                failures.push(format!(
                    "{}: {what} (reference {reference}, registry {registry}, client {client})",
                    probe.key
                ));
            }
        };
        match probe.key {
            "transformDirectResult" => {
                expect(
                    reference.starts_with("promise:"),
                    "the server's call is a Promise",
                );
                expect(
                    client.starts_with("promise:"),
                    "the client's call is a Promise",
                );
            }
            "a client intercept" => {
                expect(
                    reference.starts_with("value:"),
                    "the server's call is the value",
                );
                expect(
                    client == "value:7",
                    "the client's call is answered synchronously",
                );
            }
            "Number.prototype.then replaced (sol-pr15 P1)" => {
                expect(
                    client.starts_with("promise:"),
                    "the client's call is a Promise",
                );
            }
            "a thenable" => {
                expect(
                    client.starts_with("promise:"),
                    "the client's call is a Promise",
                );
            }
            _ if probe.reported => {
                expect(
                    reference.starts_with("value:"),
                    "the server's reference returns the value",
                );
                expect(
                    registry.starts_with("value:"),
                    "the registered function returns the value",
                );
                expect(
                    client.starts_with("promise:"),
                    "the client's call is a Promise",
                );
                expect(
                    client["promise:".len()..] == reference["value:".len()..],
                    "the client's Promise resolves to the server's value",
                );
            }
            _ => {
                expect(
                    reference.starts_with("promise:"),
                    "the server's call is a Promise",
                );
                expect(
                    client.starts_with("promise:"),
                    "the client's call is a Promise",
                );
            }
        }
        if probe.caller.is_some() {
            let (server, client) = (field("serverCaller"), field("clientCaller"));
            if server != "value:\"2.0\"" || !client.starts_with("throws:") {
                failures.push(format!(
                    "{}: the caller should work on the server and throw on the client (server {server}, client {client})",
                    probe.key
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

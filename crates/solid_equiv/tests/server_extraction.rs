//! Which functions the server-function pass extracts, against Solid 2.0.4's server-function
//! runtime (`runner/server_results.cjs`), in every build an app makes: `transformDirectives`
//! for the client then the JSX transform (`dom`, `dom` + `hydratable`), for the server then the
//! JSX transform (`ssr`, `ssr` + `hydratable`), each in production and in development.
//!
//! #204: `export default async function () { "use server" }` was never extracted, so its body
//! shipped to the client. It and the other default-export shapes are extracted now: in every
//! build the client's output holds no server body (nor the server-only helper it called), the
//! server registers the function under the id the client's reference carries, and a call of
//! the client's default export goes over the wire to the registered function and answers what
//! the server's own reference answers in process.
//!
//! The shapes the pass cannot extract are errors in both builds, so nothing is emitted: a
//! default-exported class's or object's method (#204), and a module-level directive file that
//! exports through CommonJS (#205: `module.exports`, `exports.x`, TypeScript's `export =`),
//! which registered nothing while its client build exported nothing.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use solid_equiv::runner_dir;
use solidjs_compiler::{
    TransformDirectivesOptions, TransformOptions, transform, transform_directives,
};

/// What only the server may hold: the helper's text and name.
const SERVER_ONLY: [&str; 2] = ["server-only:", "secret"];

const HELPER: &str = "function secret(n: number) { return \"server-only:\" + n; }\n";

/// A component beside the server function, so each mode's JSX transform has work to do.
const VIEW: &str = "export const View = () => <p>view</p>;\n";

struct Extracted {
    key: &'static str,
    /// After [`HELPER`], before [`VIEW`].
    source: &'static str,
    /// The id's name part.
    name: &'static str,
}

const EXTRACTED: &[Extracted] = &[
    Extracted {
        key: "anonymous-function",
        source: "export default async function (n: number) { \"use server\"; return secret(n); }\n",
        name: "anonymous",
    },
    Extracted {
        key: "anonymous-function-overloads",
        source: "export default function (n: number): Promise<string>;\nexport default function (n: string): Promise<string>;\nexport default async function (n: any) { \"use server\"; return secret(n); }\n",
        name: "anonymous",
    },
    Extracted {
        key: "anonymous-function-beside-named",
        source: "export default async function (n: number) { \"use server\"; return secret(n); }\nexport const other = async (n: number) => { \"use server\"; return secret(n + 1); };\n",
        name: "anonymous",
    },
    Extracted {
        key: "anonymous-arrow",
        source: "export default async (n: number) => { \"use server\"; return secret(n); };\n",
        name: "anonymous",
    },
    Extracted {
        key: "parenthesized-function",
        source: "export default (async function (n: number) { \"use server\"; return secret(n); });\n",
        name: "anonymous",
    },
    // The review's (opus-204-205): a nested directive, a `typeof` in a signature, a `declare`,
    // a named function exported as the default.
    Extracted {
        key: "anonymous-nested-directive",
        source: "export default async function (n: number) { \"use server\"; async function inner() { \"use server\"; return secret(n); } return inner(); }\n",
        name: "anonymous",
    },
    Extracted {
        key: "typeof-in-signature",
        source: "const box = { n: 1 };\nexport default function (n: typeof box.n): Promise<string>;\nexport default async function (n: any) { \"use server\"; return secret(n); }\n",
        name: "anonymous",
    },
    Extracted {
        key: "declare-beside",
        source: "declare const injected: number;\nexport default async function (n: number) { \"use server\"; return secret(n); }\n",
        name: "anonymous",
    },
    Extracted {
        key: "export-as-default",
        source: "async function f(n: number) { \"use server\"; return secret(n); }\nexport { f as default };\n",
        name: "f",
    },
    Extracted {
        key: "default-declared-later",
        source: "export default f;\nasync function f(n: number) { \"use server\"; return secret(n); }\n",
        name: "f",
    },
    Extracted {
        key: "named-function",
        source: "export default async function save(n: number) { \"use server\"; return secret(n); }\n",
        name: "save",
    },
];

struct Rejected {
    key: &'static str,
    extension: &'static str,
    source: &'static str,
    error: &'static str,
}

const METHOD: &str = "has no effect on a method";
const COMMONJS: &str = "this file exports through CommonJS";

const REJECTED: &[Rejected] = &[
    Rejected {
        key: "default-class-method",
        extension: "tsx",
        source: "export default class { async save(n: number) { \"use server\"; return \"server-only:\" + n; } }\n",
        error: METHOD,
    },
    Rejected {
        key: "default-class-static-method",
        extension: "tsx",
        source: "export default class Api { static async save(n: number) { \"use server\"; return \"server-only:\" + n; } }\n",
        error: METHOD,
    },
    Rejected {
        key: "default-object-method",
        extension: "tsx",
        source: "export default { async save(n: number) { \"use server\"; return \"server-only:\" + n; } };\n",
        error: METHOD,
    },
    Rejected {
        key: "module-exports",
        extension: "cjs",
        source: "\"use server\";\nasync function save(n) { return \"server-only:\" + n; }\nmodule.exports = { save };\n",
        error: COMMONJS,
    },
    Rejected {
        key: "exports-property",
        extension: "cjs",
        source: "\"use server\";\nexports.save = async function (n) { return \"server-only:\" + n; };\n",
        error: COMMONJS,
    },
    Rejected {
        key: "module-exports-script",
        extension: "js",
        source: "\"use server\";\nasync function save(n) { return \"server-only:\" + n; }\nmodule.exports.save = save;\n",
        error: COMMONJS,
    },
    Rejected {
        key: "export-assignment",
        extension: "cts",
        source: "\"use server\";\nasync function save(n: number) { return \"server-only:\" + n; }\nexport = { save };\n",
        error: COMMONJS,
    },
];

const ENVS: [&str; 2] = ["production", "development"];

fn directives(
    key: &str,
    extension: &str,
    source: &str,
    client: bool,
    env: &str,
) -> Result<String, String> {
    let options = TransformDirectivesOptions {
        filename: Some(format!("/app/src/{key}.{extension}")),
        root: Some("/app".into()),
        mode: Some(if client { "client" } else { "server" }.into()),
        env: Some(env.into()),
        ..Default::default()
    };
    transform_directives(source.to_owned(), Some(options))
        .map(|output| output.code)
        .map_err(|error| error.reason)
}

/// The JSX transform after the server-function pass, as the Vite plugin orders them.
fn jsx(key: &str, code: &str, ssr: bool, hydratable: bool, env: &str) -> String {
    let options = TransformOptions {
        filename: Some(format!("/app/src/{key}.tsx")),
        generate: ssr.then(|| "ssr".into()),
        hydratable: Some(hydratable),
        dev: Some(env == "development"),
        ..Default::default()
    };
    transform(code.to_owned(), Some(options))
        .unwrap_or_else(|error| panic!("{key}: {}\n{code}", error.reason))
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

/// The ids the code registers (`registerServerReference_1("id", …)`) or references
/// (`createServerReference_1("id")`).
fn ids(code: &str, call: &str) -> Vec<String> {
    code.match_indices(&format!("{call}(\""))
        .map(|(at, matched)| {
            let rest = &code[at + matched.len()..];
            rest[..rest.find('"').unwrap()].to_owned()
        })
        .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn default_exported_server_functions_are_extracted_in_every_build() {
    let mut failures = Vec::new();
    let mut cases = Vec::new();
    let mut labels = Vec::new();
    for case in EXTRACTED {
        let source = format!("{HELPER}{}{VIEW}", case.source);
        for env in ENVS {
            let build = |client| {
                directives(case.key, "tsx", &source, client, env)
                    .unwrap_or_else(|error| panic!("{}: {error}", case.key))
            };
            let (server, client) = (build(false), build(true));
            for hydratable in [false, true] {
                let label = format!("{} ({env}, hydratable {hydratable})", case.key);
                let server = jsx(case.key, &server, true, hydratable, env);
                let client = jsx(case.key, &client, false, hydratable, env);
                for leaked in SERVER_ONLY.iter().filter(|text| client.contains(*text)) {
                    failures.push(format!("{label}: the client holds `{leaked}`\n{client}"));
                }
                let registered = ids(&server, "registerServerReference_1");
                let referenced = ids(&client, "createServerReference_1");
                if registered.is_empty() || registered != referenced {
                    failures.push(format!(
                        "{label}: registered {registered:?}, referenced {referenced:?}"
                    ));
                }
                if !registered
                    .first()
                    .is_some_and(|id| id.starts_with(&format!("{}-", case.name)))
                {
                    failures.push(format!(
                        "{label}: the default's id is not `{}-…`: {registered:?}",
                        case.name
                    ));
                }
                cases.push(serde_json::json!({
                    "key": label,
                    "server": server,
                    "client": client,
                    "call": "default",
                    "args": [1],
                    "env": env,
                }));
                labels.push(label);
            }
        }
    }
    let results = run(&cases);
    assert_eq!(results.len(), labels.len());
    for (label, result) in labels.iter().zip(&results) {
        let field = |name: &str| result[name].as_str().unwrap_or("").to_owned();
        if !result["error"].is_null() {
            failures.push(format!("{label}: {}", result["error"]));
            continue;
        }
        // The server's reference called in process, the registered function, and the client's
        // reference over the wire: one answer, the server body's.
        let answer = "promise:\"server-only:1\"";
        let (reference, registry, client) =
            (field("reference"), field("registry"), field("client"));
        if reference != answer || registry != answer || client != answer {
            failures.push(format!(
                "{label}: reference {reference}, registry {registry}, client {client}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// What the pass cannot extract is an error in both builds, in every env: no output, so
/// nothing ships.
#[test]
fn unextractable_shapes_are_errors_in_both_builds() {
    let mut failures = Vec::new();
    for case in REJECTED {
        for env in ENVS {
            for client in [false, true] {
                match directives(case.key, case.extension, case.source, client, env) {
                    Ok(code) => failures.push(format!(
                        "{} ({env}, client {client}): compiled\n{code}",
                        case.key
                    )),
                    Err(error) if !error.contains(case.error) => {
                        failures.push(format!("{} ({env}, client {client}): {error}", case.key));
                    }
                    Err(_) => {}
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #205 review: a module-level directive `.cts` file that exports through ES module syntax
/// compiled on main; an unrelated `exports` identifier must not turn it into an error.
#[test]
fn an_es_module_cts_binding_its_own_exports_name_compiles() {
    let sources = [
        "\"use server\";\nfunction keys(exports: object) { return Object.keys(exports); }\nexport async function save(n: number) { return \"server-only:\" + keys({ n }); }\n",
        "\"use server\";\nimport { module } from \"./m\";\nexport async function save() { return module.exports; }\n",
    ];
    let mut failures = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        for client in [false, true] {
            if let Err(error) =
                directives(&format!("cts-{index}"), "cts", source, client, "production")
            {
                failures.push(format!("{index} (client {client}): {error}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

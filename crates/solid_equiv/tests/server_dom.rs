//! The three facts `solid/no-browser-globals-in-server-function` (#266) needs, against Solid
//! 2.0.4's server build on Node, where no DOM is installed (research gaps-server-rules D, E, F;
//! rulings U and T). Each probe has a twin that differs by one token.
//!
//! - **F4's DOM globals** (`Intrinsics::dom_global_intact`): a module exporting a server
//!   function that reads `document.title`, compiled by `transformDirectives` in server mode,
//!   bundled for Node, the registered function called (`runner/captures.cjs`, production and
//!   development, the built-ins intact and replaced). Intact ⇒ every call throws
//!   `ReferenceError: document is not defined` (the module installed none). Each route's twin
//!   installs it and the call succeeds.
//! - **Caught locally** (`Caught::at`, at the read): caught ⇒ every call succeeds; not caught,
//!   with the read directly in the server function's body ⇒ every call throws.
//! - **`typeof document` under the premise** (`CheckCx::reach_without_document`, the host
//!   attesting no DOM on the server): each `m(name)` of a module compiled in SSR mode and run on
//!   Node (`runner/modes.cjs`): `Runs` in the server build ⇒ it ran there, `Never` ⇒ it did not.
//!   The twin that installs `document` must lose the premise (`Unknown`, no claim), and its run
//!   shows why: the guarded branch runs.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Document, Severity, SourceType, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::caught::Caught;
use solid_semantic::host::{Host, Known, RenderConfig};
use solid_semantic::intrinsics::Intrinsics;
use solid_semantic::modes::Run;
use solidjs_compiler::{TransformDirectivesOptions, transform_directives};

/// The server function each F4 probe ends with.
const READ: &str = r#"export async function f() { "use server"; return document.title; }"#;

/// F4's probes: the module's setup before [`READ`] (`{global}` is the path of a module that
/// exports the global object, `{merge}` of one that exports `merge-descriptors`' copier),
/// whether F4 says `document` is intact, and whether the setup installs it at runtime. Twins
/// differ by one token.
const INSTALLS: &[(&str, bool, bool)] = &[
    // A member written on the global object.
    ("globalThis.document = { title: \"t\" };", false, true),
    ("globalThis.documen = { title: \"t\" };", true, false),
    ("globalThis[\"document\"] = { title: \"t\" };", false, true),
    ("globalThis[\"documen\"] = { title: \"t\" };", true, false),
    (
        "const k = \"documen\"; globalThis[k] = { title: \"t\" };",
        true,
        false,
    ),
    (
        "const g = globalThis; g.document = { title: \"t\" };",
        false,
        true,
    ),
    (
        "const g = globalThis; g.documen = { title: \"t\" };",
        true,
        false,
    ),
    // An imported global object.
    (
        "import g from \"{global}\"; g.document = { title: \"t\" };",
        false,
        true,
    ),
    (
        "import g from \"{global}\"; g.documen = { title: \"t\" };",
        true,
        false,
    ),
    // `defineProperty` and `Reflect.set` on the global object, `Object.assign` with a source
    // that is no literal: every name. `Object.assign` with literal sources writes their keys
    // (A1).
    (
        "Object.defineProperty(globalThis, \"document\", { value: { title: \"t\" }, configurable: true, writable: true });",
        false,
        true,
    ),
    (
        "Object.defineProperty(globalThis, \"documen\", { value: { title: \"t\" }, configurable: true, writable: true });",
        false,
        false,
    ),
    (
        "Object.assign(globalThis, { document: { title: \"t\" } });",
        false,
        true,
    ),
    (
        "Object.assign(globalThis, { documen: { title: \"t\" } });",
        true,
        false,
    ),
    (
        "const p = { document: { title: \"t\" } }; Object.assign(globalThis, p);",
        false,
        true,
    ),
    (
        "const p = { documen: { title: \"t\" } }; Object.assign(globalThis, p);",
        false,
        false,
    ),
    (
        "Reflect.set(globalThis, \"document\", { title: \"t\" });",
        false,
        true,
    ),
    // A local helper given the global object.
    (
        "function install(o) { o.document = { title: \"t\" }; } install(globalThis);",
        false,
        true,
    ),
    (
        "function install(o) { o.documen = { title: \"t\" }; } install(globalThis);",
        true,
        false,
    ),
    // Code from a string, evaluated by an import or by `eval`.
    (
        "import vm from \"node:vm\"; vm.runInThisContext(\"globalThis.document = { title: 't' }\");",
        false,
        true,
    ),
    (
        "import vm from \"node:vm\"; vm.runInThisContext(\"globalThis.documen = { title: 't' }\");",
        true,
        false,
    ),
    (
        "(0, eval)(\"globalThis.document = { title: 't' }\");",
        false,
        true,
    ),
    // Review of #266's facts, B1: `Object` and `Reflect` reached through the global object,
    // with a key the module does not spell (the twins install nothing).
    (
        "globalThis.Reflect.set(globalThis, [\"docu\", \"ment\"].join(\"\"), { title: \"t\" });",
        false,
        true,
    ),
    (
        "globalThis.Reflect.set(globalThis, [\"docu\", \"men\"].join(\"\"), { title: \"t\" });",
        false,
        false,
    ),
    (
        "globalThis.Object.defineProperty(globalThis, \"docu\" + \"ment\", { value: { title: \"t\" }, configurable: true, writable: true });",
        false,
        true,
    ),
    (
        "const { Object: O } = globalThis; O.assign(globalThis, { [\"docu\" + \"ment\"]: { title: \"t\" } });",
        false,
        true,
    ),
    (
        "const { Object: O } = globalThis; O.assign(globalThis, { [\"docu\" + \"men\"]: { title: \"t\" } });",
        false,
        false,
    ),
    // B3: an object literal's method, getter and setter, copied by an unseen copier (a
    // getter's value), and their `documen` twins.
    (
        "import util from \"node:util\"; util._extend(globalThis, { document() { return 1; } });",
        false,
        true,
    ),
    (
        "import util from \"node:util\"; util._extend(globalThis, { documen() { return 1; } });",
        true,
        false,
    ),
    (
        "import util from \"node:util\"; util._extend(globalThis, { get document() { return { title: \"t\" }; } });",
        false,
        true,
    ),
    (
        "import util from \"node:util\"; util._extend(globalThis, { get documen() { return { title: \"t\" }; } });",
        true,
        false,
    ),
    (
        "import util from \"node:util\"; util._extend(globalThis, { get [[\"docu\", \"ment\"].join(\"\")]() { return { title: \"t\" }; } });",
        false,
        true,
    ),
    // A setter is copied as its (undefined) value: `document` defined, its `title` read throws
    // a `TypeError`, not the `ReferenceError` (not an install row; F4 is wide).
    // `Reflect` reached by reflection with a spelled key; its twin spells another key.
    (
        "Reflect.get(globalThis, \"Reflect\").set(globalThis, [\"docu\", \"ment\"].join(\"\"), { title: \"t\" });",
        false,
        true,
    ),
    (
        "Reflect.get(globalThis, \"Reflect\").set(globalThis, [\"docu\", \"men\"].join(\"\"), { title: \"t\" });",
        false,
        false,
    ),
    // B4: a class's static accessor and method, copied by a descriptor copier (non-enumerable
    // too), and their `documen` twins.
    (
        "import merge from \"{merge}\"; class A { static get document() { return { title: \"t\" }; } } merge(globalThis, A);",
        false,
        true,
    ),
    (
        "import merge from \"{merge}\"; class A { static get documen() { return { title: \"t\" }; } } merge(globalThis, A);",
        true,
        false,
    ),
    (
        "import merge from \"{merge}\"; class A { get document() { return { title: \"t\" }; } } merge(globalThis, A.prototype);",
        false,
        true,
    ),
    // B2: a class field's key, and a computed key the module does not spell, copied by an
    // unseen copier.
    (
        "import util from \"node:util\"; util._extend(globalThis, new (class { document = { title: \"t\" }; })());",
        false,
        true,
    ),
    (
        "import util from \"node:util\"; util._extend(globalThis, new (class { documen = { title: \"t\" }; })());",
        true,
        false,
    ),
    (
        "import util from \"node:util\"; util._extend(globalThis, { [\"docu\" + \"ment\"]: { title: \"t\" } });",
        false,
        true,
    ),
    // Reaching the global object installs nothing.
    ("const g = globalThis; g.x = 1;", true, false),
    ("const { document: d } = globalThis; void d;", true, false),
    (
        "function keep(o) { return o; } keep(globalThis).x = 1;",
        true,
        false,
    ),
];

/// F4's probes whose write is in the server function's own body, before the read.
const INSTALLS_IN_BODY: &[(&str, bool, bool)] = &[
    (
        r#"export async function f() { "use server"; globalThis.document = { title: "t" }; return document.title; }"#,
        false,
        true,
    ),
    (
        r#"export async function f() { "use server"; globalThis.documen = { title: "t" }; return document.title; }"#,
        true,
        false,
    ),
];

/// Caught locally: the server function's body, whether the read is caught by a `try` of its
/// own function, and whether the read is directly in that body (no function boundary).
const CAUGHT: &[(&str, bool, bool)] = &[
    (
        "try { return document.title; } catch { return 1; }",
        true,
        true,
    ),
    (
        "try { return document.title; } catch (e) { throw e; }",
        false,
        true,
    ),
    (
        "try { return document.title; } catch (e) { if (globalThis.never) throw e; return 1; }",
        true,
        true,
    ),
    (
        "try { return document.title; } catch (e) { void e; throw e; }",
        false,
        true,
    ),
    (
        "try { return document.title; } finally { void 0; }",
        false,
        true,
    ),
    (
        "try { return document.title; } finally { return 1; }",
        true,
        true,
    ),
    (
        "try { try { return document.title; } catch (e) { throw e; } } catch { return 1; }",
        true,
        true,
    ),
    (
        "try { try { return document.title; } finally { void 0; } } catch { return 1; }",
        true,
        true,
    ),
    (
        "try { await 0; return document.title; } catch { return 1; }",
        true,
        true,
    ),
    (
        "l: try { return document.title; } finally { break l; } return 2;",
        true,
        true,
    ),
    (
        "try { class A { static { globalThis.t = document.title; } } return 1; } catch { return 2; }",
        true,
        true,
    ),
    (
        "try { class A { static t = document.title; } return 1; } catch { return 2; }",
        true,
        true,
    ),
    ("return document.title;", false, true),
    (
        "try {} catch { return 1; } return document.title;",
        false,
        true,
    ),
    // C1: a `finally` that jumps discards the handler's throw too; its twin does not jump.
    (
        "try { throw 0; } catch { return document.title; } finally { return 1; }",
        true,
        true,
    ),
    (
        "try { throw 0; } catch { return document.title; } finally { void 1; }",
        false,
        true,
    ),
    // A function boundary: the throw is the callee's (here its caller catches it).
    (
        "try { return (() => document.title)(); } catch { return 1; }",
        false,
        false,
    ),
    (
        "try { class A { t = document.title; } return new A().t; } catch { return 2; }",
        false,
        false,
    ),
];

/// The `typeof document` probes: a module of marks, run in the server build. `{setup}` is
/// replaced by each twin's setup.
const GUARDS: &str = r#"import { flush } from "solid-js";
declare function m(name: string): void;
{setup}
if (typeof document === "undefined") m("undefined");
if (typeof document !== "undefined") m("defined");
if (typeof document == "object") m("object");
const SSR = typeof document === "undefined";
if (SSR) m("ssr const");
if (!SSR) m("client const");
function onlyDom() { m("only dom"); }
if (typeof document !== "undefined") onlyDom();
export function view() { return typeof document === "undefined" ? m("ternary server") : m("ternary dom"); }
view();
typeof document !== "undefined" && m("and dom");
typeof document === "undefined" || m("or dom");
switch (typeof document) { case "undefined": m("case undefined"); break; default: m("case default"); }
flush();
export {};
"#;

/// Each twin's setup for [`GUARDS`], and whether the premise must hold (`false`: the module
/// installs `document`). A `try` keeps jsdom's own `document` (an accessor) from failing the
/// client builds.
const GUARD_SETUPS: &[(&str, bool)] = &[
    ("", true),
    // Review of #266's facts, B1.
    (
        "try { globalThis.Reflect.set(globalThis, [\"docu\", \"ment\"].join(\"\"), { title: \"t\" }); } catch {}",
        false,
    ),
    // B3: a getter copied by an unseen copier (`getBuiltinModule`: the browser bundles cannot
    // resolve `node:util`).
    (
        "try { process.getBuiltinModule(\"node:util\")._extend(globalThis, { get document() { return { title: \"t\" }; } }); } catch {}",
        false,
    ),
    (
        "try { process.getBuiltinModule(\"node:util\")._extend(globalThis, { get documen() { return { title: \"t\" }; } }); } catch {}",
        true,
    ),
    (
        "try { globalThis.document = { title: \"t\" }; } catch {}",
        false,
    ),
    (
        "try { globalThis.documen = { title: \"t\" }; } catch {}",
        true,
    ),
    (
        "try { Object.assign(globalThis, { document: { title: \"t\" } }); } catch {}",
        false,
    ),
    ("const g = globalThis; void g;", true),
];

fn compile_server_function(source: &str, env: &str) -> String {
    let options = TransformDirectivesOptions {
        filename: Some("/app/src/module.ts".into()),
        root: Some("/app".into()),
        mode: Some("server".into()),
        env: Some(env.into()),
        ..Default::default()
    };
    transform_directives(source.to_owned(), Some(options))
        .map(|out| out.code)
        .unwrap_or_else(|error| panic!("{source}: {}", error.reason))
}

fn node(runner: &str, input: &serde_json::Value) -> Vec<serde_json::Value> {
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

/// Each module run by `captures.cjs` in both environments: its outcomes, by key.
fn call_server_functions(
    modules: &[String],
) -> std::collections::HashMap<(String, String), Vec<String>> {
    let mut cases = Vec::new();
    for source in modules {
        for env in ["production", "development"] {
            cases.push(serde_json::json!({
                "key": source, "env": env, "code": compile_server_function(source, env)
            }));
        }
    }
    let results = node("captures.cjs", &serde_json::Value::Array(cases));
    results
        .iter()
        .map(|result| {
            let outcomes = result["results"]
                .as_array()
                .unwrap()
                .iter()
                .map(|outcome| outcome.as_str().unwrap().to_owned())
                .collect();
            (
                (
                    result["key"].as_str().unwrap().to_owned(),
                    result["env"].as_str().unwrap().to_owned(),
                ),
                outcomes,
            )
        })
        .collect()
}

const THROWS: &str = "ReferenceError: document is not defined";

fn parse<R>(source: &str, with: impl FnOnce(&solid_syntax::Module<'_>) -> R) -> R {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    with(&module)
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn dom_globals_agree_with_node() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("server_dom");
    std::fs::create_dir_all(&dir).unwrap();
    let global = dir.join("global.mjs");
    std::fs::write(&global, "export default globalThis;\n").unwrap();
    // `merge-descriptors`' algorithm: every own property, enumerable or not.
    let merge = dir.join("merge.mjs");
    std::fs::write(
        &merge,
        "export default function merge(dest, src) {\n  for (const name of Object.getOwnPropertyNames(src)) {\n    if (Object.hasOwn(dest, name)) continue;\n    Object.defineProperty(dest, name, Object.getOwnPropertyDescriptor(src, name));\n  }\n  return dest;\n}\n",
    )
    .unwrap();
    let rows: Vec<(String, bool, bool)> = INSTALLS
        .iter()
        .map(|(setup, intact, installs)| {
            let setup = setup
                .replace("{global}", global.to_str().unwrap())
                .replace("{merge}", merge.to_str().unwrap());
            (
                format!("// @ts-nocheck\n{setup}\n{READ}"),
                *intact,
                *installs,
            )
        })
        .chain(INSTALLS_IN_BODY.iter().map(|(source, intact, installs)| {
            (format!("// @ts-nocheck\n{source}"), *intact, *installs)
        }))
        .collect();
    let modules: Vec<String> = rows.iter().map(|(source, ..)| source.clone()).collect();
    let ran = call_server_functions(&modules);
    let mut failures = Vec::new();
    for (source, intact, installs) in &rows {
        let found = parse(source, |module| {
            let scoping = solid_semantic::build_scoping(module);
            Intrinsics::find(&module.program, &scoping).dom_global_intact("document")
        });
        if found != *intact {
            failures.push(format!("F4: intact={found}, expected {intact}: {source}"));
        }
        for env in ["production", "development"] {
            let outcomes = &ran[&(source.clone(), env.to_owned())];
            println!("{env}\tintact={found}\t{outcomes:?}\t{source}");
            let throws = outcomes.len() == 2 && outcomes.iter().all(|outcome| outcome == THROWS);
            let ok = outcomes.len() == 2 && outcomes.iter().all(|outcome| outcome == "ok");
            // The claim: intact ⇒ the read throws.
            if found && !throws {
                failures.push(format!(
                    "runtime [{env}]: intact, but {outcomes:?}: {source}"
                ));
            }
            // The probe: its setup installs `document`, or does not.
            if (*installs && !ok) || (!*installs && !throws) {
                failures.push(format!(
                    "probe [{env}]: installs={installs}, {outcomes:?}: {source}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn caught_locally_agrees_with_node() {
    let rows: Vec<(String, bool, bool)> = CAUGHT
        .iter()
        .map(|(body, caught, direct)| {
            (
                format!("// @ts-nocheck\nexport async function f() {{ \"use server\"; {body} }}"),
                *caught,
                *direct,
            )
        })
        .collect();
    let modules: Vec<String> = rows.iter().map(|(source, ..)| source.clone()).collect();
    let ran = call_server_functions(&modules);
    let mut failures = Vec::new();
    for (source, caught, direct) in &rows {
        let read = source.find("document.title").unwrap() as u32;
        let found = parse(source, |module| Caught::find(&module.program).at(read));
        if found != *caught {
            failures.push(format!("caught={found}, expected {caught}: {source}"));
        }
        for env in ["production", "development"] {
            let outcomes = &ran[&(source.clone(), env.to_owned())];
            println!("{env}\tcaught={found}\t{outcomes:?}\t{source}");
            let throws = outcomes.len() == 2 && outcomes.iter().all(|outcome| outcome == THROWS);
            let ok = outcomes.len() == 2 && outcomes.iter().all(|outcome| outcome == "ok");
            if found && !ok {
                failures.push(format!("[{env}]: caught, but {outcomes:?}: {source}"));
            }
            if !found && *direct && !throws {
                failures.push(format!("[{env}]: not caught, but {outcomes:?}: {source}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Reports each `m("name")` as `name <letter>`: the server build's answer under the premise
/// (`R`, `N`, `?`), then `dom Absent|Unknown`.
struct Marks;

impl Check for Marks {
    fn rule(&self) -> &'static str {
        "test/server-dom-marks"
    }
    fn description(&self) -> &'static str {
        "the premised server answer at each mark"
    }
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let source = cx.source();
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(offset) = source[at..].find("m(\"") {
            let start = at + offset;
            let end = source[start + 3..].find('"').unwrap() + start + 3;
            let letter = match cx
                .reach_without_document(Span::new(start as u32, end as u32 + 2))
                .server
            {
                Run::Runs => 'R',
                Run::Never => 'N',
                Run::Unknown(_) => '?',
            };
            found.push(format!("{}\t{letter}", &source[start + 3..end]));
            at = end;
        }
        found.push(format!("dom\t{:?}", cx.server_dom()));
        for message in found {
            cx.report(Span::new(0, 0), message, Vec::new());
        }
    }
}

fn premised_marks(source: &str) -> Vec<(String, String)> {
    let allocator = Allocator::default();
    let module = solid_syntax::parse_source(&allocator, source, SourceType::tsx()).unwrap();
    let render = RenderConfig {
        server_installs_dom: Known::Known(false),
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
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(&Marks, Severity::Warning)],
    )
    .into_iter()
    .map(|diagnostic| {
        let (name, answer) = diagnostic.message.split_once('\t').unwrap();
        (name.to_owned(), answer.to_owned())
    })
    .collect()
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn typeof_document_agrees_with_node() {
    let environments = [("production", "ours"), ("development", "ours+dev=true")];
    let mut input = Vec::new();
    let modules: Vec<String> = GUARD_SETUPS
        .iter()
        .map(|(setup, _)| GUARDS.replace("{setup}", setup))
        .collect();
    for source in &modules {
        for (env, side) in environments {
            let backend = Backend::parse(side).unwrap();
            let compile = |mode: Mode| match backend.compile(source, "probe.tsx", source, mode) {
                Ok(code) => code,
                Err(error) => format!("throw new Error({:?});", format!("compile: {error}")),
            };
            input.push(serde_json::json!({
                "key": source,
                "env": env,
                "client": compile(Mode::Dom),
                "hydrate": compile(Mode::DomHydratable),
                "server": compile(Mode::Ssr),
            }));
        }
    }
    let results = node("modes.cjs", &serde_json::Value::Array(input));
    let mut failures = Vec::new();
    let (mut runs, mut never) = (0, 0);
    for (index, ((setup, premise), source)) in GUARD_SETUPS.iter().zip(&modules).enumerate() {
        let answers = premised_marks(source);
        let dom = &answers.last().unwrap().1;
        if (dom == "Absent") != *premise {
            failures.push(format!("{setup:?}: premise {dom}, expected {premise}"));
        }
        for (offset, (env, _)) in environments.iter().enumerate() {
            let result = &results[index * environments.len() + offset];
            let errors = result["errors"].as_array().unwrap();
            if !errors.is_empty() {
                failures.push(format!("{setup:?} [{env}]: errors {errors:?}"));
                continue;
            }
            let ran: Vec<&str> = result["server"]
                .as_array()
                .unwrap()
                .iter()
                .map(|mark| mark.as_str().unwrap())
                .collect();
            println!("{env}\t{setup:?}\tdom={dom}\tserver ran {ran:?}");
            for (name, answer) in &answers[..answers.len() - 1] {
                let happened = ran.contains(&name.as_str());
                match answer.as_str() {
                    "R" => {
                        runs += 1;
                        if !happened {
                            failures.push(format!("{setup:?} [{env}]: `{name}` Runs, did not run"));
                        }
                    }
                    "N" => {
                        never += 1;
                        if happened {
                            failures.push(format!("{setup:?} [{env}]: `{name}` Never, ran"));
                        }
                    }
                    _ => {}
                }
            }
            // The twin that installs `document`: the guarded branch runs on the server, so the
            // fold it lost would have been wrong.
            if !premise && !ran.contains(&"defined") {
                failures.push(format!(
                    "{setup:?} [{env}]: installs, but `defined` did not run"
                ));
            }
        }
    }
    eprintln!("typeof document: {runs} Runs and {never} Never checked");
    assert!(runs > 0 && never > 0);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

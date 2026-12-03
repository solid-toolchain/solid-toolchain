//! The mode facts (`solid_semantic::modes`, FACTS.md M) against Solid 2.0.4's runtime: each
//! probe is compiled by this compiler in DOM, DOM-hydratable and SSR mode, the client outputs run
//! in jsdom against `@solidjs/web`'s browser entry and the server output in Node against its
//! server entry (`runner/modes.cjs`), and every `m(name)` that ran is logged. Every answer the
//! facts give must hold there: `Runs` in a build ⇒ the mark ran in that build's every run (the
//! probes call every function they declare), `Never` ⇒ it ran in none. `Unknown` claims nothing.
//! A mark named with a trailing `?` sits in a function the probe never calls: only `Never` is
//! checked for it.
//!
//! The probes: the reachability findings of the reviews FACTS.md lists in its row "Which code
//! runs, and in which build" (pr10 §2, sol-pr19, rereview-opus-pr19 N4, rereview-sol-pr19 §7,
//! sol-pr21 P1, sol-pr22 P1, sol-pr26 P1), and a generator: every condition of [`CONDITIONS`]
//! in every shape of [`SHAPES`], and every pair of conditions nested.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use oxc_ast::ast::{CallExpression, Expression};
use oxc_ast_visit::{Visit, walk};
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::Document;
use solid_semantic::modes::{Modes, Reach, Run};
use solid_semantic::{Imports, build_scoping};

const HEADER: &str = r#"import { isServer } from "@solidjs/web";
import { flush } from "solid-js";
declare function m(name: string): void;
declare const Show: any;
const DEBUG = false;
const ON = true;
const SERVER = isServer;
const CLIENT = !isServer;
const BROWSER = typeof window !== "undefined";
"#;

/// Runs the native elements' holes.
const FOOTER: &str = "\nflush();\nexport {};\n";

/// The reviews' findings, as probes (name, body after [`HEADER`]).
const SEEDS: &[(&str, &str)] = &[
    (
        "pr10 §2 isServer-guarded writes",
        r#"function App() {
  if (isServer) { m("guarded"); }
  if (!isServer) return m("client return");
  m("after the client return");
}
App();"#,
    ),
    (
        "sol-pr19 early return then ternary",
        r#"function View() {
  if (isServer) return m("server");
  return isServer ? m("discarded") : m("client");
}
View();"#,
    ),
    (
        "rereview-opus-pr19 N4 strict equality",
        r#"function View() {
  if (isServer === true) return m("server");
  return isServer ? m("discarded") : m("client");
}
View();"#,
    ),
    (
        "rereview-opus-pr19 N4 nested exit",
        r#"function View() {
  if (isServer) { if (1 > 0) { return m("server"); } }
  return isServer ? m("discarded") : m("client");
}
View();"#,
    ),
    (
        "rereview-opus-pr19 N4 Show",
        r#"import { Show as RealShow } from "solid-js";
const view = <div><RealShow when={!isServer}>{isServer && <a>{m("anchor")}</a>}</RealShow></div>;"#,
    ),
    (
        "rereview-sol-pr19 §7 both branches return",
        r#"function View() {
  if (isServer) return m("server");
  else return m("client");
  return m("discarded");
}
View();"#,
    ),
    (
        "sol-pr21 P1 guarded reads",
        r#"function guarded(flag: boolean) {
  if (flag && typeof window !== "undefined") return m("read");
  return m("fallback");
}
function coalesce() { return false ?? m("coalesced"); }
function hasCallback() {
  const read = () => m("callback?");
  return typeof read === "function";
}
function caught() {
  try { return m("tried"); } catch { return m("caught"); }
}
function cases(value: string) {
  switch (value) {
    case "x": return m("case x");
    default: return m("default");
  }
}
guarded(true); guarded(false); coalesce(); hasCallback(); caught(); cases("x"); cases("y");"#,
    ),
    (
        "sol-pr22 P1 impossible branch",
        r#"const a = <div aria-expanded={isServer && !isServer ? m("false branch") : m("true branch")} />;
const b = <div aria-expanded={!isServer ? m("client value") : m("server value")} />;"#,
    ),
    (
        "sol-pr26 P1 dead inserts",
        r#"const dead = <p>{false && m("dead")}</p>;
const ternary = <p>{true ? m("live") : m("dead alternate")}</p>;
const client = <p>{!isServer && m("client only")}</p>;"#,
    ),
    (
        "unreferenced and hoisted functions",
        r#"function f() {
  return g();
  function g() { return m("hoisted"); }
  m("after return");
}
function unused() { m("unused?"); }
f();"#,
    ),
];

/// The conditions the generator tries (each a valid expression after [`HEADER`], `data` a
/// parameter the probe passes `true` and then `false`).
const CONDITIONS: &[&str] = &[
    "isServer",
    "!isServer",
    "true",
    "false",
    "0",
    "1",
    "\"\"",
    "\"x\"",
    "null",
    "void 0",
    "[]",
    "DEBUG",
    "ON",
    "SERVER",
    "!SERVER",
    "CLIENT",
    "BROWSER",
    "typeof window === \"undefined\"",
    "typeof window !== \"undefined\"",
    "typeof document === \"object\"",
    "isServer === true",
    "isServer !== false",
    "isServer && !isServer",
    "isServer || !isServer",
    "data",
    "!data",
    "isServer ? data : false",
    "data ?? isServer",
    "(isServer, CLIENT)",
];

/// The shapes the generator puts a condition in: `@C` the condition, `@D` a second one, `%` the
/// shape's own prefix for its marks.
const SHAPES: &[&str] = &[
    r#"if (@C) m("%then"); else m("%else"); m("%after");"#,
    r#"(@C) && m("%and"); (@C) || m("%or"); (@C) ?? m("%nullish"); (@C) ? m("%yes") : m("%no");"#,
    r#"if (@C) return; m("%rest");"#,
    r#"if (@C) { m("%in"); return; } m("%rest");"#,
    r#"if (!(@C)) { throw 0; } m("%rest");"#,
    r#"switch (@C) { case true: m("%true"); break; case false: m("%false"); break; default: m("%default"); } m("%after");"#,
    r#"switch (true) { case @C: m("%case"); return; } m("%after");"#,
    r#"while (@C) { m("%body"); break; } m("%after");"#,
    r#"for (; @C; ) { m("%body"); break; } m("%after");"#,
    r#"do { m("%body"); if (@C) break; return; } while (false); m("%after");"#,
    r#"label: { if (@C) break label; m("%in"); } m("%after");"#,
    r#"try { if (@C) return; m("%in"); } finally { m("%finally"); } m("%after");"#,
    r#"const g = (@C) ? () => m("%arrow") : () => m("%other"); g();"#,
    r#"const o = (@C) ? { f(x: unknown) { m("%method"); } } : null; o?.f(m("%argument"));"#,
    r#"if (@C) { if (@D) { m("%both"); } else { m("%first"); } } else { m("%neither"); }"#,
    r#"if (@C) return; if (@D) return; m("%rest");"#,
    r#"const v = (@C) ? 1 : 2; switch (v) { case 1: m("%one"); break; default: m("%two"); }"#,
];

/// One probe per condition: every shape as its own function, `D` the condition itself; and one
/// per condition with every other condition nested under it.
fn generated() -> Vec<(String, String)> {
    let mut probes = Vec::new();
    for (c, condition) in CONDITIONS.iter().enumerate() {
        let mut body = String::new();
        for (s, shape) in SHAPES.iter().enumerate() {
            let text = shape
                .replace("@C", condition)
                .replace("@D", condition)
                .replace('%', &format!("s{s}."));
            body.push_str(&format!(
                "function s{s}(data: any) {{ {text} }}\nfor (const d of [true, false]) {{ try {{ s{s}(d); }} catch {{}} }}\n"
            ));
        }
        probes.push((format!("condition {c} `{condition}`"), body));
        let mut nested = String::new();
        for (d, inner) in CONDITIONS.iter().enumerate() {
            nested.push_str(&format!(
                "function n{d}(data: any) {{ if ({condition}) {{ if ({inner}) {{ m(\"n{d}.both\"); }} else {{ m(\"n{d}.first\"); }} }} else {{ if ({inner}) return; m(\"n{d}.second\"); }} m(\"n{d}.after\"); }}\nn{d}(true); n{d}(false);\n"
            ));
        }
        probes.push((format!("condition {c} `{condition}` nested"), nested));
    }
    probes
}

/// The facts' answer at each `m(name)` of `source`.
fn answers(source: &str) -> Vec<(String, Reach)> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let modes = Modes::find(&module.program, &scoping, &imports, None);
    struct Find<'m> {
        modes: &'m Modes,
        found: Vec<(String, Reach)>,
    }
    impl<'a> Visit<'a> for Find<'_> {
        fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
            if let Expression::Identifier(callee) = &call.callee
                && callee.name == "m"
                && let Some(Expression::StringLiteral(name)) = call
                    .arguments
                    .first()
                    .and_then(|argument| argument.as_expression())
            {
                self.found
                    .push((name.value.display().to_string(), self.modes.of(call.span)));
            }
            walk::walk_call_expression(self, call);
        }
    }
    let mut find = Find {
        modes: &modes,
        found: Vec::new(),
    };
    find.visit_program(&module.program);
    find.found
}

struct Ran {
    client: Vec<String>,
    hydrate: Vec<String>,
    server: Vec<String>,
    errors: Vec<String>,
}

fn run(cases: &[(String, String)]) -> Vec<Ran> {
    let backend = Backend::parse("ours").unwrap();
    let compile = |key: &str, source: &str, mode: Mode| {
        backend
            .compile(key, "probe.tsx", source, mode)
            .unwrap_or_else(|error| panic!("{key}: {error}"))
    };
    let input: Vec<serde_json::Value> = cases
        .iter()
        .map(|(key, source)| {
            serde_json::json!({
                "key": key,
                "client": compile(key, source, Mode::Dom),
                "hydrate": compile(key, source, Mode::DomHydratable),
                "server": compile(key, source, Mode::Ssr),
            })
        })
        .collect();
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
    let strings = |value: &serde_json::Value, field: &str| -> Vec<String> {
        value[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item.as_str().unwrap().to_owned())
            .collect()
    };
    results
        .iter()
        .map(|result| Ran {
            client: strings(result, "client"),
            hydrate: strings(result, "hydrate"),
            server: strings(result, "server"),
            errors: strings(result, "errors"),
        })
        .collect()
}

/// Every claim of the facts on `probes` against the runtime: the number of `Runs` and `Never`
/// answers checked.
fn agree(probes: &[(String, String)]) -> (usize, usize) {
    let cases: Vec<(String, String)> = probes
        .iter()
        .map(|(key, body)| (key.clone(), format!("{HEADER}{body}{FOOTER}")))
        .collect();
    let ran = run(&cases);
    let mut failures = Vec::new();
    let (mut runs, mut never) = (0, 0);
    for ((key, source), ran) in cases.iter().zip(&ran) {
        assert!(ran.errors.is_empty(), "{key}: {:?}", ran.errors);
        let answers = answers(source);
        let mut names: Vec<&str> = answers.iter().map(|(name, _)| name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), answers.len(), "{key}: a mark name repeats");
        for (name, reach) in &answers {
            let only_never = name.ends_with('?');
            let builds = [
                ("client", reach.client, &ran.client),
                ("hydrate", reach.client, &ran.hydrate),
                ("server", reach.server, &ran.server),
            ];
            for (build, answer, logged) in builds {
                let happened = logged.contains(name);
                match answer {
                    Run::Runs if !only_never => {
                        runs += 1;
                        if !happened {
                            failures.push(format!("{key}: `{name}` Runs in {build}, did not run"));
                        }
                    }
                    Run::Never => {
                        never += 1;
                        if happened {
                            failures.push(format!("{key}: `{name}` Never in {build}, ran"));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    (runs, never)
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_reviews_probes_agree_with_the_runtime() {
    let probes: Vec<(String, String)> = SEEDS
        .iter()
        .map(|(key, body)| ((*key).to_owned(), (*body).to_owned()))
        .collect();
    let (runs, never) = agree(&probes);
    eprintln!(
        "reviews' probes: {} probes, {runs} Runs and {never} Never claims held",
        probes.len()
    );
    assert!(runs >= 20 && never >= 15, "runs {runs}, never {never}");
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn generated_conditions_agree_with_the_runtime() {
    let probes = generated();
    let (runs, never) = agree(&probes);
    eprintln!(
        "generated: {} probes, {runs} Runs and {never} Never claims held",
        probes.len()
    );
    assert!(
        runs >= 1_000 && never >= 1_000,
        "runs {runs}, never {never}"
    );
}

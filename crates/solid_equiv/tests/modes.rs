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
use solid_semantic::called::Called;
use solid_semantic::calls::{Calls, Host};
use solid_semantic::host::Known;
use solid_semantic::modes::{MetaEnv, Modes, Reach, Run, ServerDom};
use solid_semantic::values::{Outside, Value};
use solid_semantic::{Import, Imports, build_scoping};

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
        "#282 void elements' children",
        r#"const root = <br>{m("root br child")}</br>;
const nested = <div><br>{m("br child")}</br><input>{m("input child")}</input><img><b>{m("img grandchild")}</b></img><span>{m("sibling")}</span></div>;
const holed = <div><hr>{m("hr child")}</hr>{m("after hr")}</div>;"#,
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
    // C3 (a): reach through the call graph.
    (
        "C3 helpers called on one side",
        r#"function server() { m("server helper"); }
const client = () => { m("client helper"); };
function both() { m("both helper"); }
function chain() { m("chain"); leaf(); }
function leaf() { m("leaf"); }
function nested() { const inner = () => m("inner"); inner(); }
function recursive(n: number) { m("recursive?"); if (n) recursive(n - 1); }
const unused = () => { m("unused helper?"); };
if (isServer) { server(); chain(); nested(); recursive(1); } else client();
both();"#,
    ),
    (
        "C3 a component rendered on the server only",
        r#"function Row() { m("row"); return <i />; }
function Cell() { m("cell"); return <b />; }
const view = <div>{isServer ? <Row /> : <Cell />}</div>;"#,
    ),
    (
        "C3 a site behind an early return",
        r#"function helper() { m("after the return"); }
function main() { if (!isServer) return; helper(); }
main();"#,
    ),
    // C3 (b): `isServer` through `@solidjs/web`'s namespace.
    (
        "C3 namespace isServer",
        r#"import * as web from "@solidjs/web";
function f() {
  if (web.isServer) m("ns server"); else m("ns client");
  const s = web.isServer;
  if (!s) m("ns const client");
}
f();"#,
    ),
    // sol-pr76 and the shapes that share its findings' causes.
    (
        "sol-pr76 §1 a case test runs though nothing matches it",
        r#"function f(x: any) {
  switch (0) { case (m("test"), 1): m("body"); break; }
  switch (0) { case 0: break; case (m("test after the match"), 1): break; }
  switch (1) { case 0: m("no"); default: m("default"); case (m("late test"), 2): m("fall"); }
  switch (0) { case 1: m("skipped"); case (m("matching test"), 0): m("entered"); }
  switch (x) { case (m("data test"), 1): m("data body?"); }
}
f(0);"#,
    ),
    (
        "sol-pr76 §3 built-ins a program replaces",
        r#"const realString = String, realTrim = realString.prototype.trim, realJoin = Array.prototype.join;
const realFilter = Array.prototype.filter, realToString = Array.prototype.toString;
(globalThis as any).String = () => "truthy";
realString.prototype.trim = () => "truthy";
Array.prototype.join = () => "truthy";
Array.prototype.filter = (() => [1]) as any;
Array.prototype.toString = () => "truthy";
const EMPTY = String("");
const VIA = EMPTY + "";
try {
  if (String("")) m("string");
  if (" ".trim()) m("trim");
  if ([].join("")) m("join");
  if ([0].filter(Boolean).length) m("filter");
  if (([] as any) + "") m("array plus");
  if (`${[]}`) m("array template");
  if (([0] as any) == 0) m("array loose"); else m("array loose else");
  if (EMPTY) m("const");
  if (VIA) m("const chain");
  if (!EMPTY) m("negated"); else m("negated else");
  EMPTY && m("and");
  switch (String(1)) { case "2": m("case"); break; default: m("case default"); }
  if ([]) m("array truthy");
  if (![]) m("array falsy");
  if ([1, 2].length === 3) m("array length");
  if ("ab".length === 3) m("string length");
} finally {
  (globalThis as any).String = realString;
  realString.prototype.trim = realTrim;
  Array.prototype.join = realJoin;
  Array.prototype.filter = realFilter;
  Array.prototype.toString = realToString;
}"#,
    ),
    (
        "sol-pr76 §6 jumps through a finalizer",
        r#"function a() { while (true) { try { break; } finally { if (isServer) return; } } m("break"); }
function b() { out: { try { break out; } finally { if (isServer) return; } } m("labelled"); }
function c() {
  do { try { continue; } finally { if (isServer) break; } } while (m("do test"), false);
  m("continue");
}
function d() { while (true) { try { break; } finally { return; } } m("finalizer returns"); }
function e() {
  while (true) { try { try { break; } finally { m("inner finalizer"); } } finally { if (isServer) return; } }
  m("nested");
}
function f() { while (true) { try { throw 0; } catch { break; } finally { if (isServer) return; } } m("handler"); }
function g() { while (true) { try { return; } finally { break; } } m("overridden return"); }
function h(data: any) { try { m("tried"); } finally { if (data) return; } m("data finalizer?"); }
function i(data: any) { while (true) { try { break; } finally { if (data) return; } } m("data break?"); }
function j() { while (true) { try { break; } finally { m("plain finalizer"); } } m("plain break"); }
function k() { try { return m("try value"); } finally { return m("finally value"); } m("after both return"); }
function l() { out: while (true) { try { continue out; } finally { break; } } m("continue overridden"); }
function n() {
  try { while (true) { try { break; } finally { throw 0; } } m("thrown past"); } catch { return m("outer catch"); }
  m("after outer catch");
}
function o() { while (true) { try { break; } finally { if (!isServer) return; } } m("client finalizer"); }
for (const run of [a, b, c, d, e, f, g, j, k, l, n, o]) run();
h(true); h(false); i(true); i(false);"#,
    ),
    (
        "sol-pr76 loops over items that leave",
        r#"function a() { for (const x of [1]) return; m("after a return?"); }
function b(data: any) { for (const x of data) { if (x) break; } m("after a break"); }
function c(data: any) { for (const x in data) { if (x) continue; } m("after a continue"); }
function d(data: any) { out: for (const x of data) { for (const y of x) { break out; } m("inner?"); } m("outer"); }
function e(data: any) { for (const x of data) { throw x; } m("after a throw?"); }
a(); b([0, 1]); c({ k: 1 }); d([[1]]); try { e([1]); } catch {}"#,
    ),
    (
        "sol-pr76 hoisting scopes",
        r#"function blocks() {
  early();
  { inBlock(); function inBlock() { m("block function"); } }
  return;
  function early() { m("after return, hoisted"); }
  { function dead() { m("dead block function?"); } dead(); }
}
function heads() {
  for (let i = (m("for init"), 0); i < 1; i++) { headFn(); function headFn() { m("for body function"); } }
  try { throw 0; } catch (error) { caught(); function caught() { m("catch function"); } }
}
function tdz() {
  try { if (LATE) m("late true"); else m("late false"); } catch { m("temporal dead zone?"); }
}
tdz();
const LATE = false;
blocks(); heads(); tdz();
var flag = false;
function reads() { if (flag) m("var written later"); }
flag = true;
reads();"#,
    ),
    (
        "sol-pr76 direct eval and unreferenced declarations",
        r#"function sees() {
  function hidden() { m("called by eval"); }
  return eval("hidden()");
}
function blind() {
  { function sibling() { m("no eval sees it?"); } }
  (function () { eval("0"); })();
}
sees(); blind();"#,
    ),
    (
        "sol-pr76 related control flow",
        r#"function loops(data: any) {
  outer: for (const x of [1, 2]) {
    switch (x) { case 1: continue outer; case 2: break; default: m("no such item"); }
    m("second item");
  }
  m("after labelled continue");
  let n = 0;
  do { n++; if (n < 2) continue; break; } while (true);
  m("after do");
  a: b: while (true) { while (true) { break a; } m("after inner?"); }
  m("after double label");
  for (;;) { try { if (data) break; return; } finally { m("loop finalizer"); } }
  m("after for break?");
}
function tries() {
  try { try { throw 0; } finally { m("inner finally"); } m("skipped by throw"); } catch { m("outer handler"); }
  m("after tries");
  try { return; } catch { m("unreached handler?"); } finally { m("return finalizer"); }
  m("after try return");
}
function* gen() { try { yield 1; m("after yield?"); } finally { m("generator finalizer"); } m("after generator try?"); }
class K {
  static { if (isServer) { m("static server"); } else { m("static client"); } }
  field = isServer ? m("field server") : m("field client");
  get value() { if (!isServer) return m("getter client"); return m("getter server"); }
  method() { return; m("after method return"); }
}
function defaults(a = m("default a"), { b = m("default b?") } = {} as any) {
  let c: any = null; c ??= m("nullish assign"); c ||= m("or assign?"); c &&= m("and assign");
  null?.[m("optional index")]; (void 0)?.f(m("optional call")); ({ f() {} }).f?.(m("live optional call"));
  return isServer ? (m("comma server"), 1) : (m("comma client"), 2);
}
loops(true); loops(false); tries();
const it = gen(); it.next(); it.return(0);
const k = new K(); k.value; k.method(); defaults();
while (false) { m("while false"); }
for (; 0; ) { m("for zero"); }
if (isServer) { label: { if (isServer) break label; m("server after own break"); } m("server after label"); }"#,
    ),
    (
        "sol-pr76 awaited completion",
        r#"async function later() {
  await new Promise((resolve) => setTimeout(resolve, 20));
  if (isServer) return m("server after await");
  m("client after await");
}
(globalThis as any).done = later();"#,
    ),
];

/// Probes run by the engine as written (`runner/native.cjs`): strict JavaScript with no import,
/// for the shapes esbuild rewrites. Every function is called.
const NATIVE: &[(&str, &str)] = &[
    (
        "sol-pr76 §2 a function declared in a case",
        r#"function f() {
  switch (0) {
    case 0: return g();
    case 1: function g() { m("hoisted in a case"); } m("case 1");
  }
}
function h(x) {
  switch (x) { case 1: function unused() { m("unused in a case"); } }
  return;
  switch (x) { case 1: function late() { m("after return"); } late(); }
}
function i(x) {
  switch (x) {
    case 0: function first() { m("first case function"); }
    default: return second();
    case 2: function second() { m("later case function"); first(); }
  }
}
f(); h(1); i(5);"#,
    ),
    (
        "sol-pr76 a case test and its function",
        r#"function f() {
  switch (0) { case (m("test"), g(), 1): m("body"); break; case 2: function g() { m("called by a test"); } }
}
f();"#,
    ),
    (
        "sol-pr76 block functions",
        r#"function blocks() {
  early();
  { inBlock(); function inBlock() { m("block function"); } }
  if (true) { function inIf() { m("if function"); } inIf(); }
  return;
  function early() { m("after return, hoisted"); }
  { function dead() { m("dead block function"); } dead(); }
}
blocks();"#,
    ),
];

/// The review's own matrix (sol-pr76, "Probes run"): 402 whole modules, `[key, source]`.
/// JSON, but not named `.json`: the repository's own configs are searched for by that name
/// (`solid_resolve::programs`), and a large one that is no config leaves its coverage unknown.
const REVIEW_MATRIX: &str = include_str!("modes-review-pr76.matrix");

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

/// A project host's answer for the review matrix's re-exporting module
/// (`modes-review-bridge.ts`: `export { isServer } from "@solidjs/web"`): its `isServer` is the
/// import itself (`Outside::reexports_is_server`, what `solid_project`'s query proves of a
/// chain of named re-exports).
struct Bridge;

impl Outside for Bridge {
    fn import(&self, _: &Import) -> Option<Value> {
        None
    }

    fn reexports_is_server(&self, import: &Import) -> bool {
        import.source.ends_with("/modes-review-bridge.ts") && import.imported == "isServer"
    }
}

/// The facts' answer at each `m(name)` of `source`: the mode facts (with [`Bridge`]), and
/// `Never` in a build where the function holding it is never run (`solid_semantic::called`,
/// C3 (a)), as `CheckCx::reach` composes them.
fn answers(source: &str) -> Vec<(String, Reach)> {
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let modes = Modes::find_with(
        &module.program,
        &scoping,
        &imports,
        None,
        Some(&Bridge),
        MetaEnv::default(),
        ServerDom::Unknown,
    );
    let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
    // No server-function pass runs on the harness's bundles.
    let called = Called::find(&module.program, &modes, &calls, Known::Known(None));
    struct Find<'m> {
        modes: &'m Modes,
        calls: &'m Calls,
        called: Option<&'m Called>,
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
                let reach = self.modes.of(call.span);
                let reach = match self.called {
                    Some(called) => called.reach(self.modes, self.calls, call.span.start, reach),
                    None => reach,
                };
                self.found.push((name.value.display().to_string(), reach));
            }
            walk::walk_call_expression(self, call);
        }
    }
    let mut find = Find {
        modes: &modes,
        calls: &calls,
        called: called.as_ref(),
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

/// The environments every probe runs in: the package condition and `NODE_ENV` it is bundled
/// under, and this compiler's `dev` option with it.
const ENVIRONMENTS: [(&str, &str); 2] = [("production", "ours"), ("development", "ours+dev=true")];

/// Each case in each of [`ENVIRONMENTS`], in order (a case's runs are adjacent).
fn run(cases: &[(String, String)]) -> Vec<Ran> {
    let mut input: Vec<serde_json::Value> = Vec::new();
    for (key, source) in cases {
        for (env, side) in ENVIRONMENTS {
            let backend = Backend::parse(side).unwrap();
            let compile = |mode: Mode| match backend.compile(key, "probe.tsx", source, mode) {
                Ok(code) => code,
                // The runner reports it as the case's error.
                Err(error) => format!("throw new Error({:?});", format!("compile: {error}")),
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
    let outcome = agree_modules(&cases);
    assert!(outcome.errored.is_empty(), "{:?}", outcome.errored);
    assert_eq!(outcome.repeated, 0, "a mark name repeats");
    assert!(
        outcome.failures.is_empty(),
        "{}",
        outcome.failures.join("\n")
    );
    (outcome.runs, outcome.never)
}

#[derive(Default)]
struct Outcome {
    /// The claims checked.
    runs: usize,
    never: usize,
    /// The claims that did not hold.
    failures: Vec<String>,
    /// The mark names written more than once in a module: not checked.
    repeated: usize,
    /// The runs that recorded an error (`key [env]: errors`): nothing is checked on them.
    errored: Vec<String>,
}

/// Every claim of the facts on the whole modules `cases` against the runtime, in every
/// environment.
fn agree_modules(cases: &[(String, String)]) -> Outcome {
    let ran = run(cases);
    let mut outcome = Outcome::default();
    let mut failures = Vec::new();
    let (mut runs, mut never) = (0, 0);
    let each = cases
        .iter()
        .flat_map(|case| ENVIRONMENTS.iter().map(move |(env, _)| (case, *env)));
    for (((key, source), env), ran) in each.zip(&ran) {
        let key = &format!("{key} [{env}]");
        if !ran.errors.is_empty() {
            outcome.errored.push(format!("{key}: {:?}", ran.errors));
            continue;
        }
        let answers = answers(source);
        // A name written twice answers for neither mark (the log does not tell them apart).
        let mut count: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for (name, _) in &answers {
            *count.entry(name.as_str()).or_default() += 1;
        }
        outcome.repeated += count.values().filter(|count| **count > 1).count();
        for (name, reach) in &answers {
            if count[name.as_str()] > 1 {
                continue;
            }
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
    outcome.runs = runs;
    outcome.never = never;
    outcome.failures = failures;
    outcome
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

/// The review's matrix (sol-pr76): every `Never` must hold in every run that completes, in
/// both environments. Its `Runs` answers are checked too, but for the modules that call a
/// function in one build only (the facts claim nothing of whether a function is called).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn the_review_matrix_agrees_with_the_runtime() {
    // Its helper modules are beside this file.
    let tests = concat!(env!("CARGO_MANIFEST_DIR"), "/tests");
    let cases: Vec<(String, String)> = serde_json::from_str::<Vec<(String, String)>>(REVIEW_MATRIX)
        .unwrap()
        .into_iter()
        .map(|(key, source)| (key, source.replace("@TESTS@", tests)))
        .collect();
    let outcome = agree_modules(&cases);
    eprintln!(
        "review matrix: {} modules, {} Runs and {} Never claims checked, {} repeated names skipped, {} runs with errors",
        cases.len(),
        outcome.runs,
        outcome.never,
        outcome.repeated,
        outcome.errored.len()
    );
    // The runs that cannot complete, whatever the facts say: the bundler rejects a write to an
    // import and a name `solid-js` does not export, esbuild turns a function declared in a
    // `switch` case into a `let` of that case (the native controls cover the shape), and jsdom
    // does not let `window` be redefined.
    const CANNOT_RUN: &[&str] = &[
        "shadow-and-write/4.",
        "switch/1.",
        "switch/nonmatching-hoisted-min",
        "switch/ext6.",
        "non-web-import/core-named-negative",
        "host-mutation/ext1.",
    ];
    let unexpected: Vec<&String> = outcome
        .errored
        .iter()
        .filter(|line| !CANNOT_RUN.iter().any(|prefix| line.starts_with(prefix)))
        .collect();
    assert!(unexpected.is_empty(), "{unexpected:#?}");
    assert_eq!(outcome.errored.len(), 28, "{:#?}", outcome.errored);
    // `Runs` claims nothing of whether a function is called, or of an expression a build's
    // output drops: these modules call a function in one build only (`switch/ext7.*`), or
    // write a native event handler, which the server output leaves out (`jsx/3.2`).
    const NOT_CALLED: &[&str] = &["switch/ext7.", "jsx/3.2"];
    let failures: Vec<&String> = outcome
        .failures
        .iter()
        .filter(|line| {
            line.contains("Never in") || !NOT_CALLED.iter().any(|prefix| line.starts_with(prefix))
        })
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
    assert!(
        outcome.runs >= 1_300 && outcome.never >= 1_000,
        "runs {}, never {}",
        outcome.runs,
        outcome.never
    );
}

/// The native controls: the facts' claims against the engine itself, for the shapes the
/// bundler of the other probes rewrites. A module evaluates the same in both builds here.
#[test]
#[ignore = "needs Node"]
fn native_controls_agree_with_the_engine() {
    let input: Vec<serde_json::Value> = NATIVE
        .iter()
        .map(|(key, source)| serde_json::json!({ "key": key, "source": source }))
        .collect();
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("native.cjs"))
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
    let (mut runs, mut never) = (0, 0);
    for ((key, source), result) in NATIVE.iter().zip(&results) {
        assert_eq!(result["errors"], serde_json::json!([]), "{key}");
        let ran: Vec<&str> = result["marks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|mark| mark.as_str().unwrap())
            .collect();
        // A module, as the facts read it.
        for (name, reach) in answers(&format!("{source}\nexport {{}};\n")) {
            for answer in [reach.client, reach.server] {
                match answer {
                    Run::Runs => {
                        runs += 1;
                        assert!(
                            ran.contains(&name.as_str()),
                            "{key}: `{name}` Runs, did not"
                        );
                    }
                    Run::Never => {
                        never += 1;
                        assert!(!ran.contains(&name.as_str()), "{key}: `{name}` Never, ran");
                    }
                    Run::Unknown(_) => {}
                }
            }
        }
    }
    eprintln!("native controls: {runs} Runs and {never} Never claims held");
    assert!(runs >= 10 && never >= 6, "runs {runs}, never {never}");
}

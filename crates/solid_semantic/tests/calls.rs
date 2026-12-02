//! The call graph, primitive calls and component use sites (`solid_semantic::calls`), on the
//! reproducers of the #9, #10 and #18 reviews and on adversarial cost inputs.

use std::time::{Duration, Instant};

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::calls::{
    Calls, Escape, FnId, Host, Reach, Rendered, Role, SolidPrimitive, UseKind,
};
use solid_semantic::{Imports, Scoping, build_scoping};

struct Facts {
    source: String,
    scoping: Scoping,
    calls: Calls,
}

/// The facts of `source`, an ES module, in a Solid 2.0.4 project ([`Host::SOLID`]).
fn facts(source: &str) -> Facts {
    facts_in(source, Host::SOLID)
}

/// `source` as an ES module (an empty `export {}` appended: a snippet without imports or exports
/// would parse as a script).
fn facts_in(source: &str, host: Host) -> Facts {
    facts_at(&format!("{source}\nexport {{}};"), "test.tsx", host)
}

fn facts_at(source: &str, path: &str, host: Host) -> Facts {
    let allocator = Allocator::default();
    let document = Document::new(source, path);
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports, host);
    Facts {
        source: source.to_owned(),
        scoping,
        calls,
    }
}

impl Facts {
    /// The innermost function holding the first occurrence of `marker`.
    fn at(&self, marker: &str) -> FnId {
        let offset = self
            .source
            .find(marker)
            .unwrap_or_else(|| panic!("no {marker}"));
        self.calls.enclosing(offset as u32)
    }

    fn symbol(&self, name: &str) -> oxc_syntax::symbol::SymbolId {
        self.scoping
            .symbol_ids()
            .find(|&symbol| self.scoping.symbol_name(symbol) == name)
            .unwrap_or_else(|| panic!("no binding {name}"))
    }

    /// The function the binding `name` holds.
    fn bound(&self, name: &str) -> FnId {
        self.calls
            .bound(self.symbol(name))
            .unwrap_or_else(|| panic!("{name} holds no function"))
    }

    /// The functions Solid runs in one of `roles`.
    fn callbacks(&self, roles: &[Role]) -> Vec<FnId> {
        self.calls
            .callbacks()
            .filter(|(_, role, _)| roles.contains(role))
            .map(|(function, ..)| function)
            .collect()
    }

    /// Whether the code at `marker` can run inside a callback of one of `roles`.
    fn reach(&self, roles: &[Role], marker: &str) -> Reach {
        self.calls
            .region(self.callbacks(roles))
            .get(self.at(marker))
    }

    fn primitives(&self) -> Vec<SolidPrimitive> {
        let mut found: Vec<_> = self
            .calls
            .primitive_calls()
            .map(|(_, call)| (call.span.start, call.primitive))
            .collect();
        found.sort_by_key(|(start, _)| *start);
        found.into_iter().map(|(_, primitive)| primitive).collect()
    }
}

const SETTER: &[Role] = &[Role::Setter];

// ---- Primitive calls -------------------------------------------------------------------------

#[test]
fn primitives_by_import_alias_and_namespace() {
    let f = facts(
        r#"import { createSignal as cs, createMemo, untrack } from "solid-js";
import * as S from "solid-js";
import { createStore } from "@solidjs/signals";
import { untrack as u2, createSignal as webSignal } from "@solidjs/web";
const alias = createMemo;
cs(0); S.createEffect(() => 1, () => 2); createStore({}); alias(() => 1); u2(() => 1);
webSignal(0);
untrack(() => 1);"#,
    );
    use SolidPrimitive::*;
    assert_eq!(
        f.primitives(),
        [
            CreateSignal,
            CreateEffect,
            CreateStore,
            CreateMemo,
            Untrack,
            Untrack
        ]
    );
}

#[test]
fn not_solid_primitives() {
    let f = facts(
        r#"import { createSignal } from "./solid";
import { createStore } from "solid-js/store";
import { createMemo } from "solid-js";
function local(createMemo) { createMemo(() => 1); }
createSignal(0); createStore({});
const notSolid = { createMemo }; notSolid.createMemo(() => 1);
new createMemo(() => 1);
globalThis.createEffect(() => 1);"#,
    );
    assert!(f.primitives().is_empty(), "{:?}", f.primitives());
}

#[test]
fn primitive_bindings_and_arguments() {
    let f = facts(
        r#"import { createSignal, createMemo, createStore, createEffect } from "solid-js";
const [count, setCount] = createSignal(0);
const [state] = createStore({ n: 1 });
let [mutable, setMutable] = createSignal(0); setMutable = null;
const total = createMemo(() => count() + 1);
createEffect(() => count());"#,
    );
    let mut calls: Vec<_> = f.calls.primitive_calls().map(|(_, call)| call).collect();
    calls.sort_by_key(|call| call.span.start);
    assert_eq!(calls[0].getter, Some(f.symbol("count")));
    assert_eq!(calls[0].setter, Some(f.symbol("setCount")));
    assert_eq!(calls[1].getter, Some(f.symbol("state")));
    assert_eq!(calls[1].setter, None);
    assert_eq!(calls[2].getter, Some(f.symbol("mutable")));
    assert_eq!(
        calls[2].setter, None,
        "a reassigned setter is not the tuple's"
    );
    assert_eq!(calls[3].result, Some(f.symbol("total")));
    assert_eq!(calls[3].callbacks.len(), 1);
    assert_eq!(calls[4].arguments, 1, "#23: a one-argument createEffect");
    assert_eq!(calls[4].callbacks, [(0, f.at("count());"))]);
}

// ---- #9: functions reached inside a setter callback (pr9 H1/H2) -----------------------------

#[test]
fn setter_callback_reaches_direct_calls_through_aliases_in_any_order() {
    let f = facts(
        r#"import { createStore } from "solid-js";
function early() { setState(() => { inc(); "W0"; }); }
const [state, setState] = createStore({ count: 0 });
const up = setState;
const i = inc;
up(() => i());
function inc() { state.count++; "W1"; }
function never() { state.count++; "W2"; }
never();"#,
    );
    assert_eq!(f.reach(SETTER, "W0"), Reach::Yes);
    assert_eq!(f.reach(SETTER, "W1"), Reach::Yes);
    assert_eq!(f.reach(SETTER, "W2"), Reach::No);
    assert_eq!(f.calls.sites(f.bound("inc")).len(), 2);
}

#[test]
fn pr9_h1_indirect_calls_are_unknown() {
    let f = facts(
        r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
class Counter { inc() { state.count++; "W1"; } }
const c = new Counter(); setState(() => c.inc());
function makeInc() { return () => { state.count++; "W2"; }; }
const inc = makeInc(); setState(() => inc());
let handler; handler = () => { state.count++; "W3"; };
setState(() => handler());
const actions = { inc() { state.count++; "W4"; } };
const { inc: inc2 } = actions; setState(() => inc2());
const registry = []; registry.push(() => { state.count++; "W5"; });
setState(() => registry.forEach(f => f()));"#,
    );
    for marker in ["W1", "W2", "W3", "W4", "W5"] {
        assert_eq!(f.reach(SETTER, marker), Reach::Unknown, "{marker}");
    }
}

#[test]
fn pr9_h2_setter_escapes() {
    let f = facts(
        r#"import { createStore } from "solid-js";
const [state, setState] = createStore({ count: 0 });
const api = { set: setState };
setState.call(null, () => { state.count = 3; "W1"; });
function Child(props) { return <button onClick={() => props.update(() => { state.count++; "W2"; })} />; }
function App() { return <Child update={setState} />; }
function early() { helper(setState); }
function helper(set) { set(() => { state.count = 2; "W3"; }); }"#,
    );
    let setter = f.symbol("setState");
    let kinds: Vec<UseKind> = f.calls.uses(setter).iter().map(|(_, u)| u.kind).collect();
    assert!(kinds.contains(&UseKind::Other), "{kinds:?}"); // `{ set: setState }`
    assert!(kinds.contains(&UseKind::MethodCall));
    assert!(kinds.contains(&UseKind::JsxAttribute { dynamic: false }));
    assert!(
        !f.calls
            .closed(setter, |u| matches!(u.kind, UseKind::Call { .. }))
    );
    // The callbacks given through the escaped setter are not proven setter callbacks.
    for marker in ["W1", "W2", "W3"] {
        assert_eq!(f.reach(SETTER, marker), Reach::Unknown, "{marker}");
    }
}

/// Later sites run from the scheduler, which any code may drain (`flush()` through any route:
/// `flush.call`, a computed namespace member, `untrack(flush)`, a helper module, a renderer):
/// never `No` (review §2).
#[test]
fn effect_halves_are_unknown_whatever_drains_the_scheduler() {
    let source = r#"import { createStore, createEffect, onSettled, flush } from "solid-js";
const [state, setState] = createStore({ count: 0 });
createEffect(() => state.count, () => { state.count++; "W1"; });
onSettled(() => { helper(); });
function helper() { state.count++; "W2"; }
createEffect(() => { "W3"; return state.count; }, () => {});
setState(() => { "FLUSH"; });"#;
    for drain in [
        r#""FLUSH";"#,
        "flush();",
        "flush.call(null);",
        "untrack(flush);",
        "drain();",
        "render(() => null, document.body);",
    ] {
        let f = facts(&source.replace(r#""FLUSH";"#, drain));
        for marker in ["W1", "W2", "W3"] {
            assert_eq!(f.reach(SETTER, marker), Reach::Unknown, "{drain} {marker}");
        }
    }
}

/// Review §2: a render effect's apply half may run before `createRenderEffect` returns.
#[test]
fn render_effect_apply_half_is_not_later() {
    let f = facts(
        r#"import { createRenderEffect, createRoot, createEffect, onSettled, flush } from "solid-js";
import * as S from "solid-js";
function H() { "H"; }
function ctx() { createRoot(() => createRenderEffect(() => 1, H)); }
function E() { "E"; }
function ctx2() { createRoot(() => { createEffect(() => 1, E); S["flush"](); }); }
function O() { "O"; }
function ctx3() { createRoot(() => { onSettled(O); flush.call(null); }); }"#,
    );
    assert_eq!(
        f.calls.runs_in(f.bound("H"), f.bound("ctx")),
        Reach::Unknown
    );
    assert_eq!(
        f.calls.runs_in(f.bound("E"), f.bound("ctx2")),
        Reach::Unknown
    );
    assert_eq!(
        f.calls.runs_in(f.bound("O"), f.bound("ctx3")),
        Reach::Unknown
    );
    assert!(f.callbacks(&[Role::RenderEffect]).contains(&f.bound("H")));
}

#[test]
fn sync_primitives_run_inside() {
    let f = facts(
        r#"import { createStore, untrack, createRoot, runWithOwner, getOwner } from "solid-js";
const [state, setState] = createStore({ n: 0 });
setState(() => {
  untrack(() => { "W1"; });
  createRoot(() => { "W2"; });
  runWithOwner(null, () => { "W3"; });
  queueMicrotask(() => { "W4"; });
});"#,
    );
    assert_eq!(f.reach(SETTER, "W1"), Reach::Yes);
    assert_eq!(f.reach(SETTER, "W2"), Reach::Yes);
    assert_eq!(f.reach(SETTER, "W3"), Reach::Yes);
    assert_eq!(f.reach(SETTER, "W4"), Reach::Unknown);
}

#[test]
fn member_calls_bind_call_apply_escape() {
    let f = facts(
        r#"function a() {} function b() {} function c() {} function d() {} function e() {}
a.call(null); b.apply(null, []); const bb = c.bind(null); d.displayName = "x"; typeof e; e();"#,
    );
    for name in ["a", "b", "c", "d"] {
        assert_eq!(
            f.calls.get(f.bound(name)).escape,
            Some(Escape::Member),
            "{name}"
        );
    }
    assert_eq!(f.calls.get(f.bound("e")).escape, None);
}

#[test]
fn each_reference_is_one_use() {
    let f = facts("const o = {}; o.m(); o.x = 1; o.y; f(o); typeof o;");
    let kinds: Vec<UseKind> = f
        .calls
        .uses(f.symbol("o"))
        .iter()
        .map(|(_, u)| u.kind)
        .collect();
    assert_eq!(kinds.len(), 5, "{kinds:?}");
    assert_eq!(kinds[0], UseKind::MethodCall);
    assert_eq!(kinds[1], UseKind::Member { write: true });
    assert_eq!(kinds[2], UseKind::Member { write: false });
    assert!(matches!(kinds[3], UseKind::Argument { index: 0, .. }));
    assert_eq!(kinds[4], UseKind::Typeof);
}

#[test]
fn eval_and_with_make_everything_escape() {
    for source in [
        "function a() {} a(); eval('a()');",
        "function a() {} a(); with (obj) { x; }",
    ] {
        let f = facts(source);
        assert_eq!(
            f.calls.get(f.bound("a")).escape,
            Some(Escape::Eval),
            "{source}"
        );
    }
    // Whatever binds `eval`, a call of it may be direct eval (review §2: a parameter holding
    // the intrinsic).
    for source in [
        "function eval() {} function a() {} a(); eval();",
        "function H() { 'H'; } function ctx() { (function (eval) { eval('H()'); })(eval); }",
    ] {
        let f = facts(source);
        assert!(f.calls.opaque(), "{source}");
    }
    let f =
        facts("function H() { 'H'; } function ctx() { (function (eval) { eval('H()'); })(eval); }");
    assert_eq!(
        f.calls.runs_in(f.bound("H"), f.bound("ctx")),
        Reach::Unknown
    );
}

#[test]
fn reassigned_bindings_and_exports_escape() {
    let f = facts(
        r#"function a() {} a = null;
let b = () => {}; b();
let c = () => { 'C'; }; c = () => {};
export function d() {}
function e() {} export { e };
const g = () => {}; export default g;
export const h = () => {};"#,
    );
    assert_eq!(
        f.calls.get(f.bound_or_at("a")).escape,
        Some(Escape::Reassigned)
    );
    assert_eq!(f.calls.get(f.bound("b")).escape, None);
    assert_eq!(f.calls.get(f.at("'C'")).escape, Some(Escape::Reassigned));
    for name in ["d", "e", "g", "h"] {
        assert_eq!(
            f.calls.get(f.bound(name)).escape,
            Some(Escape::Exported),
            "{name}"
        );
    }
}

impl Facts {
    /// The function declared as `name` (`function name`), bound or not.
    fn bound_or_at(&self, name: &str) -> FnId {
        self.at(&format!("function {name}"))
    }
}

#[test]
fn type_only_references_are_not_uses() {
    let f = facts(
        r#"function Toast(msg: string) { return <div>{msg}</div>; }
type T = ReturnType<typeof Toast>;
const x = Toast("x") as ReturnType<typeof Toast>;
export function App() { return <button onClick={() => Toast("x")}>x</button>; }"#,
    );
    let toast = f.bound("Toast");
    assert_eq!(f.calls.get(toast).escape, None);
    assert_eq!(f.calls.rendered(toast), Rendered::No);
}

#[test]
fn recursion_and_mutual_recursion() {
    let f = facts(
        r#"import { createStore } from "solid-js";
const [s, set] = createStore({});
function a(n) { if (n) b(n - 1); "A"; }
function b(n) { a(n); "B"; }
set(() => a(3));
function c() { c(); "C"; }"#,
    );
    assert_eq!(f.reach(SETTER, "\"A\""), Reach::Yes);
    // `b` runs only under `if (n)`.
    assert_eq!(f.reach(SETTER, "\"B\""), Reach::Unknown);
    assert_eq!(f.reach(SETTER, "\"C\""), Reach::No);
}

// ---- #10: compute functions and component setup (pr10 §1, cases) ----------------------------

#[test]
fn compute_region() {
    let f = facts(
        r#"import { createSignal, createMemo, createEffect } from "solid-js";
const [n, setN] = createSignal(0);
function write() { setN(1); "W2"; }
const m = createMemo(() => { setN(1); "W1"; write(); return <button onClick={() => { "W3"; }} />; });
createEffect(() => n(), () => { "W4"; });"#,
    );
    let compute = &[Role::Compute];
    assert_eq!(f.reach(compute, "W1"), Reach::Yes);
    assert_eq!(f.reach(compute, "W2"), Reach::Yes);
    assert_eq!(f.reach(compute, "W3"), Reach::Unknown);
    // An effect half runs whenever the scheduler drains.
    assert_eq!(f.reach(compute, "W4"), Reach::Unknown);
}

#[test]
fn pr10_component_shaped_but_not_rendered() {
    // a_typeof: called only directly, a type-only reference.
    let f = facts(
        r#"import { createSignal } from "solid-js";
const [toasts, setToasts] = createSignal<string[]>([]);
function Toast(msg: string) { setToasts([...toasts(), msg]); return <div>{msg}</div>; }
type T = ReturnType<typeof Toast>;
export function App() { return <button onClick={() => Toast("x")}>x</button>; }"#,
    );
    assert_eq!(f.calls.rendered(f.bound("Toast")), Rendered::No);
    // b_objprop, f_returned, g_new, h_ternary, r: anonymous functions that escape.
    for (source, marker) in [
        (
            "const actions = { show: () => { 'M'; return <div />; } };\nexport function App() { return <button onClick={() => actions.show()} />; }",
            "'M'",
        ),
        (
            "export function useOpener() { return [o, () => { 'M'; return <div />; }] as const; }",
            "'M'",
        ),
        (
            "class Btn { constructor(public f: () => unknown) {} }\nconst b = new Btn(() => { 'M'; return <div />; });",
            "'M'",
        ),
        (
            "const handler = n() > 0 ? () => { 'M'; return <span />; } : () => null;\nhandler();",
            "'M'",
        ),
        (
            "const routes = [{ path: '/', component: () => { 'M'; return <div />; } }];",
            "'M'",
        ),
    ] {
        let f = facts(source);
        assert_eq!(
            f.calls.rendered(f.at(marker)),
            Rendered::Unknown,
            "{source}"
        );
    }
}

#[test]
fn rendered_components() {
    let f = facts(
        r#"import { Dynamic } from "@solidjs/web";
import { createComponent } from "solid-js";
function Tag() { return <i />; }
function ViaDynamic() { return <i />; }
function ViaCreate() { return <i />; }
function Called() { return <i />; }
function Unused() { return <i />; }
export function Exported() { return <i />; }
const Alias = Tag;
function Row() { return <li />; }
const hoc = HOC(() => <div />);
export default function App() {
  return <ul><Alias /><Dynamic component={ViaDynamic} />{createComponent(ViaCreate, {})}{Called()}{Row()}</ul>;
}"#,
    );
    assert_eq!(f.calls.rendered(f.bound("Tag")), Rendered::Written);
    assert_eq!(f.calls.rendered(f.bound("ViaDynamic")), Rendered::Written);
    assert_eq!(f.calls.rendered(f.bound("ViaCreate")), Rendered::Written);
    assert_eq!(f.calls.rendered(f.bound("Called")), Rendered::No);
    assert_eq!(f.calls.rendered(f.bound("Row")), Rendered::No);
    assert_eq!(f.calls.rendered(f.bound("Unused")), Rendered::Unused);
    assert_eq!(f.calls.rendered(f.bound("Exported")), Rendered::Unknown);
    assert_eq!(f.calls.rendered(f.bound("App")), Rendered::Unknown);
    assert_eq!(f.calls.rendered(f.at("() => <div />")), Rendered::Unknown);
    let rendered = f
        .calls
        .functions()
        .iter()
        .filter(|function| function.rendered == Rendered::Written)
        .count();
    assert_eq!(rendered, 3);
}

#[test]
fn a_dynamic_that_is_not_solids_does_not_render() {
    let f = facts(
        r#"import { Dynamic } from "./mine";
function A() { return <i />; }
<Dynamic component={A} />;"#,
    );
    assert_eq!(f.calls.rendered(f.bound("A")), Rendered::Unknown);
    assert_eq!(f.calls.get(f.bound("A")).escape, Some(Escape::Jsx));
}

// ---- #18: closed getters and stores (pr18 H1, gate-pr18 §2) ---------------------------------

#[test]
fn closed_bindings_through_aliases() {
    let f = facts(
        r#"import { createStore } from "solid-js";
const [state] = createStore({ n: 1 });
const [, setOther] = createStore(state);
const [kept] = createStore({ n: 1 });
const view = kept;
view.n; kept.n;
const [child] = createStore({ c: { n: 1 } });
createStore(child.c);"#,
    );
    let member_read =
        |u: &solid_semantic::calls::Use| matches!(u.kind, UseKind::Member { write: false });
    assert!(!f.calls.closed(f.symbol("state"), member_read));
    assert!(f.calls.closed(f.symbol("kept"), member_read));
    // `child.c` is passed on: the member's value escapes (review §5).
    assert!(!f.calls.closed(f.symbol("child"), member_read));
}

// ---- Locations ---------------------------------------------------------------------------------

#[test]
fn enclosing_functions_and_classes() {
    let f = facts(
        "const a = 1; function f() { 'F'; const g = () => { 'G'; }; 'F2'; } class C { x = 'X'; m() { 'M'; } }",
    );
    assert_eq!(f.at("const a"), FnId::MODULE);
    assert_eq!(f.at("'F'"), f.bound("f"));
    assert_eq!(f.at("'G'"), f.bound("g"));
    assert_eq!(f.at("'F2'"), f.bound("f"));
    assert!(f.calls.escapes(f.at("'X'")));
    assert!(f.calls.escapes(f.at("'M'")));
    assert_ne!(f.at("'X'"), f.at("'M'"));
}

// ---- Cost --------------------------------------------------------------------------------------

fn timed(source: &str) -> (Facts, Duration) {
    let start = Instant::now();
    let f = facts(source);
    (f, start.elapsed())
}

#[test]
fn deep_call_chain_is_linear() {
    let count = 20_000;
    let mut source = String::from(
        "import { createStore } from 'solid-js';\nconst [s, set] = createStore({});\nset(() => f0());\n",
    );
    for index in 0..count {
        source.push_str(&format!("function f{index}() {{ f{}(); }}\n", index + 1));
    }
    source.push_str(&format!("function f{count}() {{ 'END'; }}\n"));
    let (f, elapsed) = timed(&source);
    let start = Instant::now();
    assert_eq!(f.reach(SETTER, "'END'"), Reach::Yes);
    let region = start.elapsed();
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    assert!(region < Duration::from_secs(1), "{region:?}");
}

#[test]
fn many_functions_and_aliases_are_linear() {
    let count = 20_000;
    let mut source = String::from("function a0() {}\n");
    for index in 1..count {
        source.push_str(&format!("const a{index} = a{};\n", index - 1));
    }
    source.push_str(&format!("a{}();\n", count - 1));
    for index in 0..count {
        source.push_str(&format!("const g{index} = () => g{index}();\n"));
    }
    let (f, elapsed) = timed(&source);
    assert_eq!(f.calls.sites(f.bound("a0")).len(), 1);
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    let start = Instant::now();
    let all: Vec<FnId> = (0..f.calls.functions().len())
        .map(|index| f.calls.enclosing(f.calls.functions()[index].span.start))
        .collect();
    assert_eq!(all.len(), f.calls.functions().len());
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn deeply_nested_functions() {
    let depth = 100; // the parser itself overflows a debug test thread near 150
    let mut source = String::new();
    for _ in 0..depth {
        source.push_str("(() => {");
    }
    source.push_str("'IN';");
    for _ in 0..depth {
        source.push_str("})();");
    }
    let (f, elapsed) = timed(&source);
    // Every level is an IIFE of the one above: run synchronously from the module.
    assert_eq!(f.calls.runs_in(f.at("'IN'"), FnId::MODULE), Reach::Yes);
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
}

// ---- Soundness probes --------------------------------------------------------------------------

#[test]
fn async_and_generator_bodies_are_unknown_inside() {
    let f = facts(
        r#"import { createStore } from "solid-js";
const [s, set] = createStore({});
async function load() { await 0; "A"; helper(); }
function* gen() { yield 1; "G"; }
function helper() { "H"; }
set(() => { load(); gen().next(); });
set(async () => { await 0; "CB"; });"#,
    );
    assert_eq!(f.reach(SETTER, "\"A\""), Reach::Unknown);
    assert_eq!(f.reach(SETTER, "\"G\""), Reach::Unknown);
    assert_eq!(f.reach(SETTER, "\"H\""), Reach::Unknown);
    assert_eq!(f.reach(SETTER, "\"CB\""), Reach::Unknown);
}

#[test]
fn redeclared_bindings_are_not_proven() {
    let f = facts(
        r#"var f = () => { "A"; }; var f = g; function g() { "B"; }
f();
function h(): void;
function h(a?: number) { "H"; }
h();"#,
    );
    assert_eq!(f.calls.get(f.at("\"A\"")).escape, Some(Escape::Reassigned));
    assert!(f.calls.escapes(f.at("\"B\"")));
    // An overload signature does not make the implementation's binding ambiguous.
    assert_eq!(f.calls.get(f.at("\"H\"")).escape, None);
    assert_eq!(f.calls.sites(f.at("\"H\"")).len(), 1);
}

#[test]
fn every_other_use_escapes() {
    for source in [
        "function f() { 'F'; } const o = { f };",
        "function f() { 'F'; } [f];",
        "function f() { 'F'; } g(...[f]);",
        "function f() { 'F'; } (0, f)();",
        "function f() { 'F'; } export { f as default };",
        "function f() { 'F'; } setTimeout(f);",
        "function f() { 'F'; } <div>{f}</div>;",
        "function f() { 'F'; } <div onClick={f} />;",
        "function f() { 'F'; } <div {...f} />;",
        "function f() { 'F'; } function g() { return f; }",
        "function f() { 'F'; } @f class C {}",
        "function f() { 'F'; } Object.defineProperty(o, 'x', { get: f });",
        "const o = { get x() { 'F'; return 1; } };",
        "function f() { 'F'; } f.displayName;",
        "function f() { 'F'; } export = f;",
        "function f() { 'F'; } let g; g = f; g();",
    ] {
        let f = facts(source);
        assert!(f.calls.escapes(f.at("'F'")), "{source}");
        assert_eq!(
            f.calls.runs_in(f.at("'F'"), FnId::MODULE),
            Reach::Unknown,
            "{source}"
        );
    }
}

#[test]
fn proven_uses_do_not_escape() {
    for source in [
        "function f() { 'F'; } f();",
        "function f() { 'F'; } f``;",
        "const f = () => { 'F'; }; const g = f; const h = g; h();",
        "(() => { 'F'; })();",
        "(function () { 'F'; })();",
        "g(); function g() { f(); } function f() { 'F'; }",
    ] {
        let f = facts(source);
        assert!(!f.calls.escapes(f.at("'F'")), "{source}");
        assert_eq!(
            f.calls.runs_in(f.at("'F'"), FnId::MODULE),
            Reach::Yes,
            "{source}"
        );
    }
}

/// Sites under a condition, an optional chain or `new` are proven sites, but not certain ones.
#[test]
fn uncertain_uses_do_not_escape() {
    for source in [
        "function f() { 'F'; } f?.();",
        "function f() { 'F'; } new f();",
        "function f() { 'F'; } typeof f === 'function' && f();",
    ] {
        let f = facts(source);
        assert!(!f.calls.escapes(f.at("'F'")), "{source}");
        assert_eq!(
            f.calls.runs_in(f.at("'F'"), FnId::MODULE),
            Reach::Unknown,
            "{source}"
        );
    }
}

// ---- PR #36 review round 2 ---------------------------------------------------------------------

/// Review §1: a binding redeclared by any declarator (destructuring, a plain initializer) is not
/// an alias of the primitive, nor of a function.
#[test]
fn redeclared_aliases_are_not_primitives() {
    for source in [
        r#"import { createSignal } from "solid-js";
var f = createSignal;
var { replacement: f } = { replacement: () => "local" };
f();"#,
        r#"import { createSignal } from "solid-js";
var f = createSignal;
var f = 42;
f();"#,
        r#"import { createSignal } from "solid-js";
var f = createSignal;
var [f] = [() => 1];
f();"#,
        r#"import { createSignal } from "solid-js";
function g(f) { var f = createSignal; arguments[0] = () => 1; f(); }"#,
    ] {
        let f = facts(source);
        assert!(f.primitives().is_empty(), "{source}");
    }
    let f = facts(
        r#"import { createSignal } from "solid-js";
const f = createSignal; let g = f; f(); g();"#,
    );
    assert_eq!(
        f.primitives(),
        [SolidPrimitive::CreateSignal, SolidPrimitive::CreateSignal]
    );
}

/// Review §1: the spelled specifier is a candidate identity until the host attests it; an
/// unattested primitive's callbacks are passed to an unknown function.
#[test]
fn unattested_imports_are_candidates() {
    let source = r#"import { createSignal, untrack, createStore } from "solid-js";
import { Dynamic, createComponent } from "@solidjs/web";
createSignal(3);
untrack(() => { "U"; });
const [s, set] = createStore({});
set(() => { "S"; });
function A() { return 1; }
function B() { return 1; }
<Dynamic component={A} />;
createComponent(B, {});"#;
    let f = facts_in(source, Host::UNKNOWN);
    let calls: Vec<_> = f.calls.primitive_calls().map(|(_, call)| call).collect();
    assert_eq!(calls.len(), 4);
    assert!(
        calls
            .iter()
            .all(|call| !call.proven && call.callbacks.is_empty())
    );
    assert_eq!(f.calls.callbacks().count(), 0);
    for marker in ["\"U\"", "\"S\""] {
        assert_eq!(
            f.calls.runs_in(f.at(marker), FnId::MODULE),
            Reach::Unknown,
            "{marker}"
        );
    }
    assert_eq!(f.calls.rendered(f.bound("A")), Rendered::Unknown);
    assert_eq!(f.calls.rendered(f.bound("B")), Rendered::Unknown);
    let f = facts(source);
    assert!(f.calls.primitive_calls().all(|(_, call)| call.proven));
    assert_eq!(f.calls.runs_in(f.at("\"U\""), FnId::MODULE), Reach::Yes);
    assert_eq!(f.calls.runs_in(f.at("\"S\""), FnId::MODULE), Reach::Yes);
    assert_eq!(f.calls.rendered(f.bound("A")), Rendered::Written);
    assert_eq!(f.calls.rendered(f.bound("B")), Rendered::Written);
}

/// Review §3: a synchronous-looking edge is `Yes` only when the site certainly runs with its
/// function: not dead, not conditional, not before initialization, not a `new` of an arrow, not
/// a parameter default, not a compiler-deferred JSX expression.
#[test]
fn impossible_executions_are_not_yes() {
    for body in [
        "exit: { break exit; H(); }",
        "if (false) H();",
        "return; H();",
        "alias(); const alias = H;",
        "f?.(); var f = H;",
        "(function (a = H()) {})(1);",
        "return <Ignore value={H()} />;",
        "try { x(); } catch { H(); }",
        "for (;;) { H(); break; }",
        "switch (x) { case 1: H(); }",
        "x || H();",
        "x ? H() : 0;",
        "throw H; H();",
        "const g = () => f(); g(); const f = H;",
        "function g() { f(); } g(); const f = H;",
    ] {
        let source = format!(
            "function H() {{ 'H'; }}\nfunction Ignore() {{ return 1; }}\nfunction ctx() {{ {body} }}\nctx();"
        );
        let f = facts(&source);
        assert_ne!(
            f.calls.runs_in(f.bound("H"), f.bound("ctx")),
            Reach::Yes,
            "{body}"
        );
    }
    // `new` of an arrow throws.
    let f = facts("const H = () => { 'H'; };\nfunction ctx() { new H(); }");
    assert_ne!(f.calls.runs_in(f.at("'H'"), f.bound("ctx")), Reach::Yes);
    // A var redeclared outside the context, called through a helper.
    let f = facts(
        "function H() { 'H'; }\nvar f = H; var f = null;\nfunction helper() { f?.(); }\nfunction ctx() { helper(); }",
    );
    assert_ne!(f.calls.runs_in(f.bound("H"), f.bound("ctx")), Reach::Yes);
    // Positive controls: hoisted declarations, initialized aliases, closures created after.
    for body in [
        "H();",
        "const alias = H; alias();",
        "const f = H; const g = () => f(); g();",
        "const f = H; (() => f())();",
        "H(); return; x();",
        "{ H(); }",
        "try { H(); } finally {}",
    ] {
        let source = format!("function ctx() {{ {body} }}\nfunction H() {{ 'H'; }}");
        let f = facts(&source);
        assert_eq!(
            f.calls.runs_in(f.bound("H"), f.bound("ctx")),
            Reach::Yes,
            "{body}"
        );
    }
}

/// Review §3: `eval` and `with` make the module opaque; a sloppy function's mapped `arguments`
/// can replace a parameter redeclared as an alias.
#[test]
fn eval_with_and_mapped_arguments_invalidate_yes() {
    for source in [
        "function H() { 'H'; }\nlet f = H;\nfunction ctx() { eval('f = () => {}'); f(); }",
        "function H() { 'H'; }\nfunction ctx() { with ({ H() {} }) { H(); } }",
        "function H() { 'H'; }\nfunction ctx(x) { var x = H; arguments[0] = () => {}; x(); }",
    ] {
        let f = facts(source);
        assert_ne!(
            f.calls.runs_in(f.bound("H"), f.bound("ctx")),
            Reach::Yes,
            "{source}"
        );
    }
}

/// Review §3: after a spread argument, run-time positions are unknown.
#[test]
fn spread_arguments_shift_callbacks() {
    let f = facts(
        r#"import { runWithOwner, untrack, createSignal } from "solid-js";
function H() { "H"; }
function G() { "G"; }
function ctx() { runWithOwner(...[null, () => {}], H); untrack(...[G]); }
const [n, set] = createSignal(0);
function ctx2() { set(...[() => 1], () => { "S"; }); }"#,
    );
    assert_eq!(
        f.calls.runs_in(f.bound("H"), f.bound("ctx")),
        Reach::Unknown
    );
    assert_eq!(
        f.calls.runs_in(f.bound("G"), f.bound("ctx")),
        Reach::Unknown
    );
    assert_eq!(
        f.calls.runs_in(f.at("\"S\""), f.bound("ctx2")),
        Reach::Unknown
    );
    let mut calls: Vec<_> = f.calls.primitive_calls().map(|(_, call)| call).collect();
    calls.sort_by_key(|call| call.span.start);
    assert_eq!(calls[0].arguments, 2);
    assert_eq!(calls[0].arity, None);
    assert!(calls[0].callbacks.is_empty());
    assert_eq!(calls[2].arity, Some(1));
}

/// Review §3: an optimistic setter runs its updater on the client and not on the server.
#[test]
fn optimistic_setters_are_not_proven_setters() {
    for primitive in ["createOptimistic", "createOptimisticStore"] {
        let source = format!(
            "import {{ {primitive} }} from \"solid-js\";\nfunction H() {{ 'H'; }}\nfunction ctx() {{ const [, set] = {primitive}(0); set(H); }}"
        );
        let f = facts(&source);
        assert_eq!(
            f.calls.runs_in(f.bound("H"), f.bound("ctx")),
            Reach::Unknown,
            "{primitive}"
        );
    }
    let f = facts(
        "import { createStore } from \"solid-js\";\nfunction H() { 'H'; }\nfunction ctx() { const [, set] = createStore({}); set(H); }",
    );
    assert_eq!(f.calls.runs_in(f.bound("H"), f.bound("ctx")), Reach::Yes);
}

/// Review §4: `<Dynamic>` renders its `component` only when nothing can replace it, and only
/// `@solidjs/web`'s; a tag is a render site only under Solid's JSX.
#[test]
fn rendered_needs_the_effective_component_and_solid_jsx() {
    for source in [
        r#"import { Dynamic } from "@solidjs/web";
function H() { return "h"; } function Other() { return "o"; }
<Dynamic component={H} {...{ component: Other }} />;"#,
        r#"import { Dynamic } from "@solidjs/web";
function H() { return "h"; } function Other() { return "o"; }
<Dynamic component={H} component={Other} />;"#,
        r#"import { Dynamic } from "solid-js";
function H() { return "h"; }
<Dynamic component={H} />;"#,
        r#"/** @jsxImportSource react */
function H() { return "h"; }
console.log(<H />);"#,
    ] {
        let f = facts(source);
        assert_eq!(
            f.calls.rendered(f.bound("H")),
            Rendered::Unknown,
            "{source}"
        );
    }
    let f = facts_in("function H() { return 'h'; }\n<H />;", Host::UNKNOWN);
    assert_eq!(f.calls.rendered(f.bound("H")), Rendered::Unknown);
    // `Written` is syntactic: a dead tag is written, and never `Yes` in a region.
    let f = facts("function H() { 'H'; return 'h'; }\nif (false) console.log(<H />);");
    assert_eq!(f.calls.rendered(f.bound("H")), Rendered::Written);
    assert_ne!(f.calls.runs_in(f.bound("H"), FnId::MODULE), Reach::Yes);
}

/// Review §5: `eval` reaches any binding; a member chain's value passed on is not a read.
#[test]
fn closed_fails_on_eval_and_escaping_members() {
    let f = facts(
        r#"import { createSignal, flush } from "solid-js";
const [read, set] = createSignal(0);
eval("set(1)");
flush();"#,
    );
    assert!(!f.calls.closed(f.symbol("set"), |_| false));
    assert!(!f.calls.closed(f.symbol("read"), |_| true));

    let kinds = |source: &str| -> Vec<UseKind> {
        let f = facts(source);
        f.calls
            .uses(f.symbol("s"))
            .iter()
            .map(|(_, u)| u.kind)
            .collect()
    };
    let read = UseKind::Member { write: false };
    for (source, expected) in [
        ("const s = {}; createStore(s.child);", UseKind::MemberEscape),
        ("const s = {}; s.child.push(1);", UseKind::MethodCall),
        ("const s = {}; s.a.b.c();", UseKind::MethodCall),
        ("const s = {}; s['a']();", UseKind::MethodCall),
        ("const s = {}; const c = s.child;", UseKind::MemberEscape),
        ("const s = {}; f(x ? s.b : 1);", UseKind::MemberEscape),
        (
            "const s = {}; function g() { return s.child; }",
            UseKind::MemberEscape,
        ),
        ("const s = {}; [s.child];", UseKind::MemberEscape),
        ("const s = {}; <div>{s.child}</div>;", UseKind::MemberEscape),
        ("const s = {}; <s.C />;", UseKind::MemberEscape),
        ("const s = {}; s.child.n;", read),
        ("const s = {}; if (s.a.b === 1) {}", read),
        ("const s = {}; `${s.a}`;", UseKind::MemberEscape),
        ("const s = {}; tag`${s.a}`;", UseKind::MemberEscape),
        ("const s = {}; x && !s.a;", read),
        ("const s = {}; x[s.k];", UseKind::MemberEscape),
        ("const s = {}; s.a.b = 1;", UseKind::Member { write: true }),
        (
            "const s = {}; delete s.a.b;",
            UseKind::Member { write: true },
        ),
    ] {
        let found = kinds(source);
        assert_eq!(found.len(), 1, "{source}: {found:?}");
        assert_eq!(found[0], expected, "{source}");
    }
    // A mutable alias is not followed: a rule that allows only calls rejects it.
    let f = facts(
        r#"import { createSignal } from "solid-js";
const [n, set] = createSignal(0);
var g = set; var g = () => {}; g(1);"#,
    );
    assert!(
        !f.calls
            .closed(f.symbol("set"), |u| matches!(u.kind, UseKind::Call { .. }))
    );
}

/// Review §7: an alias chain whose first canonicalization walks it whole, then a canonical
/// query for every symbol: linear.
#[test]
fn long_alias_chains_are_linear() {
    let count = 32_000;
    let mut source = format!("function use() {{ a{count}(); }}\nfunction a0() {{}}\n");
    for index in 1..=count {
        source.push_str(&format!("const a{index} = a{};\n", index - 1));
    }
    let (f, elapsed) = timed(&source);
    let start = Instant::now();
    let mut found = 0;
    for symbol in f.scoping.symbol_ids() {
        if f.calls.canonical(symbol) == f.symbol("a0") {
            found += 1;
        }
    }
    let queries = start.elapsed();
    assert_eq!(found, count + 1);
    assert_eq!(f.calls.sites(f.bound("a0")).len(), 1);
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    assert!(queries < Duration::from_secs(1), "{queries:?}");
}

/// In a script, top-level bindings other than `const` live on the global object, which any
/// other script can replace (`window.H = …`).
#[test]
fn script_globals_are_not_plain() {
    let source = "'use strict';\nfunction H() { 'H'; }\nvar G = () => { 'G'; };\nconst K = () => { 'K'; };\nconst ctx = () => { H(); G(); K(); };";
    let f = facts_at(source, "test.js", Host::SOLID);
    let ctx = f.calls.enclosing(source.find("H(); G()").unwrap() as u32);
    assert_ne!(f.calls.runs_in(f.at("'H'"), ctx), Reach::Yes);
    assert_ne!(f.calls.runs_in(f.at("'G'"), ctx), Reach::Yes);
    assert_eq!(f.calls.runs_in(f.at("'K'"), ctx), Reach::Yes);
    let f = facts(source);
    assert_eq!(f.calls.runs_in(f.at("'H'"), f.bound("ctx")), Reach::Yes);
    assert_eq!(f.calls.runs_in(f.at("'G'"), f.bound("ctx")), Reach::Yes);
}

/// A sloppy script can reach functions through `arguments.callee` and `f.caller`: opaque.
#[test]
fn sloppy_scripts_are_opaque() {
    let source = "const K = () => { 'K'; };\nconst ctx = () => { K(); };";
    let f = facts_at(source, "test.js", Host::SOLID);
    assert!(f.calls.opaque());
    assert_eq!(f.calls.runs_in(f.at("'K'"), f.at("K();")), Reach::Unknown);
    assert!(
        !facts_at(&format!("'use strict';\n{source}"), "test.js", Host::SOLID)
            .calls
            .opaque()
    );
    assert!(!facts(source).calls.opaque());
}

/// The checker's premise (Solid 1.x is out of scope): `Host::SOLID` proves every specifier, and
/// an alias that matches none of them (Vite 7's rule) leaves it so.
#[test]
fn aliases_redirect_only_what_they_match() {
    assert!(Host::SOLID.resolves("solid-js") && Host::SOLID.resolves("@solidjs/web"));
    assert!(!Host::SOLID.resolves("solid-js/web") && !Host::UNKNOWN.resolves("solid-js"));
    assert!(
        Host::SOLID
            .aliased(["solid", "solid-js/web", "~"])
            .redirected
            .is_empty()
    );
    assert!(!Host::SOLID.aliased(["~", "@solidjs"]).redirected.is_empty());
}

/// An aliased `solid-js` is not Solid's, and neither is anything else of Solid's (its packages
/// import each other): every primitive is a candidate and its callbacks unknown; `<Dynamic>`,
/// `createComponent` and the JSX transform's tags are unproven.
#[test]
fn aliased_specifiers_are_unknown() {
    let source = r#"import { createSignal, untrack } from "solid-js";
import * as S from "solid-js";
import { createMemo } from "@solidjs/signals";
import { Dynamic, createComponent } from "@solidjs/web";
createSignal(3);
untrack(() => { "U"; });
S.untrack(() => { "N"; });
createMemo(() => { "M"; });
function A() { return 1; }
function B() { return 1; }
function C() { return 1; }
<Dynamic component={A} />;
createComponent(B, {});
<C />;"#;
    let f = facts(source);
    assert!(f.calls.primitive_calls().all(|(_, call)| call.proven));
    assert_eq!(f.calls.runs_in(f.at("\"U\""), FnId::MODULE), Reach::Yes);
    for name in ["A", "B", "C"] {
        assert_eq!(f.calls.rendered(f.bound(name)), Rendered::Written, "{name}");
    }
    for find in ["solid-js", "@solidjs/signals", "@solidjs/web"] {
        let f = facts_in(source, Host::SOLID.aliased([find]));
        assert!(
            f.calls.primitive_calls().all(|(_, call)| !call.proven),
            "{find}"
        );
        for marker in ["\"U\"", "\"N\""] {
            assert_eq!(
                f.calls.runs_in(f.at(marker), FnId::MODULE),
                Reach::Unknown,
                "{find} {marker}"
            );
        }
        assert_ne!(f.calls.runs_in(f.at("\"M\""), FnId::MODULE), Reach::No);
        for name in ["A", "B", "C"] {
            assert_eq!(
                f.calls.rendered(f.bound(name)),
                Rendered::Unknown,
                "{find} {name}"
            );
        }
    }
}

// ---- Review round 4 ----------------------------------------------------------------------------

/// Round 4 §2.1: a derived signal's setter (`createSignal(fn)`) never runs its updater on the
/// server (2.0.4): a setter's callback is a proven [`Role::Setter`] only when the first argument
/// is provably not a function.
#[test]
fn derived_signal_setters_are_not_proven_setters() {
    for argument in [
        "() => 1",
        "function () { return 1; }",
        "p.init",
        "...a",
        "init",
        "x ? 1 : () => 1",
        "(0, () => 1)",
        "f()",
    ] {
        let source = format!(
            "import {{ createSignal }} from \"solid-js\";\nconst p = {{}}, a = [], init = () => 1, x = 1, f = () => 1;\nfunction H() {{ 'H'; }}\nfunction ctx() {{ const [, set] = createSignal({argument}); set(H); }}"
        );
        let f = facts(&source);
        assert_eq!(
            f.calls.runs_in(f.bound("H"), f.bound("ctx")),
            Reach::Unknown,
            "{argument}"
        );
    }
    // Provably not a function: the updater runs, on the client and the server.
    for argument in [
        "", "0", "'s'", "`t${1}`", "null", "true", "1n", "{}", "[]", "-1", "!x", "1 + 2", "/r/",
    ] {
        let source = format!(
            "import {{ createSignal }} from \"solid-js\";\nconst x = 1;\nfunction H() {{ 'H'; }}\nfunction ctx() {{ const [, set] = createSignal({argument}); set(H); }}"
        );
        let f = facts(&source);
        assert_eq!(
            f.calls.runs_in(f.bound("H"), f.bound("ctx")),
            Reach::Yes,
            "{argument}"
        );
    }
    // A derived store runs its updater in every mode.
    let f = facts(
        "import { createStore } from \"solid-js\";\nfunction H() { 'H'; }\nfunction ctx() { const [, set] = createStore(() => ({}), {}); set(H); }",
    );
    assert_eq!(f.calls.runs_in(f.bound("H"), f.bound("ctx")), Reach::Yes);
}

/// Round 4 §2.2 and §2.3: a `var` alias captures its target's value when its declarator runs;
/// read before the target's initializer (or after a `try` whose earlier statement may throw),
/// it holds `undefined`.
#[test]
fn var_reads_before_initialization_are_not_yes() {
    for body in [
        "var g = f; var f = H; g();",
        "var g = f; var f = function () { 'H'; }; g();",
        "var g = f; var f = H; untrack(g);",
        "var h = g; var g = f; var f = H; h();",
        "try { JSON.parse('x'); var f = H; } catch {} f();",
        "try { JSON.parse('x'); var f = H; } finally { f(); }",
        "try { JSON.parse('x'); var f = H; } catch {} var g = f; g();",
        "try { try { JSON.parse('x'); } finally { var f = H; } } catch {} f();",
        "while (true) {} H();",
        "do {} while (true); H();",
        "for (;;) {} H();",
        "while (1) {} H();",
    ] {
        let source = format!(
            "import {{ untrack }} from \"solid-js\";\nfunction H() {{ 'H'; }}\nfunction ctx() {{ {body} }}\nctx();"
        );
        let f = facts(&source);
        assert_ne!(
            f.calls.runs_in(f.at("'H'"), f.bound("ctx")),
            Reach::Yes,
            "{body}"
        );
    }
    // Module level.
    let f = facts("function H() { 'H'; }\nvar g = f; var f = H; g();");
    assert_ne!(f.calls.runs_in(f.bound("H"), FnId::MODULE), Reach::Yes);
    // Controls: initialized before the alias, a call inside the `try` (runs up to it), a call
    // after a loop that may end.
    for body in [
        "var f = H; var g = f; g();",
        "try { JSON.parse('x'); const f = H; f(); } catch {}",
        "let g = H; while (x) {} g();",
        "var f = H; try { x(); } catch {} f();",
    ] {
        let source =
            format!("const x = 0;\nfunction H() {{ 'H'; }}\nfunction ctx() {{ {body} }}\nctx();");
        let f = facts(&source);
        assert_eq!(
            f.calls.runs_in(f.bound("H"), f.bound("ctx")),
            Reach::Yes,
            "{body}"
        );
    }
}

/// Round 4 §2.4: `instanceof` calls the right operand's `@@hasInstance` with the left operand,
/// and conversions call the value's own `valueOf`/`toString`/`@@toPrimitive`: the value is
/// passed on, not only read.
#[test]
fn conversions_and_instanceof_pass_the_value_on() {
    let kinds = |source: &str| -> Vec<UseKind> {
        let f = facts(source);
        f.calls
            .uses(f.symbol("s"))
            .iter()
            .map(|(_, u)| u.kind)
            .collect()
    };
    let read = UseKind::Member { write: false };
    for (source, expected) in [
        ("const s = {}; s.child instanceof K;", UseKind::MemberEscape),
        ("const s = {}; x instanceof s.K;", UseKind::MethodCall),
        ("const s = {}; x instanceof s;", UseKind::MethodCall),
        ("const s = {}; s.child + 1;", UseKind::MemberEscape),
        ("const s = {}; s.a.b > 1;", UseKind::MemberEscape),
        ("const s = {}; if (s.a.b > 1) {}", UseKind::MemberEscape),
        ("const s = {}; s.a == 1;", UseKind::MemberEscape),
        ("const s = {}; `${s.a}`;", UseKind::MemberEscape),
        ("const s = {}; x[s.k];", UseKind::MemberEscape),
        ("const s = {}; s.k in x;", UseKind::MemberEscape),
        ("const s = {}; -s.a;", UseKind::MemberEscape),
        ("const s = {}; +s.a;", UseKind::MemberEscape),
        ("const s = {}; ~s.a;", UseKind::MemberEscape),
        ("const s = {}; ({ [s.k]: 1 });", UseKind::MemberEscape),
        ("const s = {}; s.a === 1;", read),
        ("const s = {}; s.a !== x;", read),
        ("const s = {}; s.a == null;", read),
        ("const s = {}; !s.a;", read),
        ("const s = {}; typeof s.a;", read),
        ("const s = {}; void s.a;", read),
        ("const s = {}; if (s.a) {}", read),
        ("const s = {}; s.a ? 1 : 2;", read),
        ("const s = {}; s.child.n;", read),
    ] {
        let found = kinds(source);
        assert_eq!(found.len(), 1, "{source}: {found:?}");
        assert_eq!(found[0], expected, "{source}");
    }
}

/// Round 4 §2.5: Vite 7's string `find` matches the whole specifier or a prefix followed by
/// `/` (a `find` ending in `/` is that prefix as is). Solid's packages import each other, so an
/// alias that matches any of them makes every Solid identity unknown; so does a regex `find`.
#[test]
fn any_solid_alias_unproves_every_solid_identity() {
    for find in [
        "solid-js",
        "@solidjs/signals",
        "@solidjs/web",
        "@solidjs",
        "@solidjs/",
    ] {
        let host = Host::SOLID.aliased([find]);
        for specifier in solid_semantic::Redirected::SPECIFIERS {
            assert!(!host.resolves(specifier), "{find} {specifier}");
        }
    }
    for find in [
        "solid",
        "solid-js/",
        "solid-js/web",
        "",
        "~",
        "@solidjs/web/x",
    ] {
        let host = Host::SOLID.aliased([find]);
        for specifier in solid_semantic::Redirected::SPECIFIERS {
            assert!(host.resolves(specifier), "{find} {specifier}");
        }
    }
    let host = Host::SOLID.regex_aliased();
    for specifier in solid_semantic::Redirected::SPECIFIERS {
        assert!(!host.resolves(specifier), "regex {specifier}");
    }
    // `@solidjs/signals` aliased: `solid-js`'s `untrack` is the alias's, and so is the web's.
    let source = r#"import { untrack, createSignal } from "solid-js";
import { untrack as u2 } from "@solidjs/web";
function H() { "H"; }
function G() { "G"; }
function K() { "K"; }
function ctx() { untrack(H); u2(G); const [, set] = createSignal(0); set(K); }
function C() { return 1; }
<C />;"#;
    let f = facts_in(source, Host::SOLID.aliased(["@solidjs/signals"]));
    for name in ["H", "G", "K"] {
        assert_eq!(
            f.calls.runs_in(f.bound(name), f.bound("ctx")),
            Reach::Unknown,
            "{name}"
        );
    }
    assert!(f.calls.primitive_calls().all(|(_, call)| !call.proven));
    assert_eq!(f.calls.rendered(f.bound("C")), Rendered::Unknown);
}

/// Round 4 §2.6: Solid's compiler emits a tag whose first character is not an ASCII capital,
/// `_` or `$` as an element (`<π />`); other JSX transforms may still render it.
#[test]
fn non_ascii_tags_are_not_render_sites() {
    for tag in ["π", "Écran"] {
        let source =
            format!("function {tag}() {{ return 1; }}\nfunction ctx() {{ return <{tag} />; }}");
        let f = facts(&source);
        assert_eq!(f.calls.rendered(f.bound(tag)), Rendered::Unknown, "{tag}");
        assert!(f.calls.sites(f.bound(tag)).is_empty(), "{tag}");
    }
    for tag in ["_h", "$h", "Row"] {
        let source =
            format!("function {tag}() {{ return 1; }}\nfunction ctx() {{ return <{tag} />; }}");
        let f = facts(&source);
        assert_eq!(f.calls.rendered(f.bound(tag)), Rendered::Written, "{tag}");
    }
}

/// Runs `test` on a thread with a stack deep enough for a parser and visitor recursing
/// thousands of levels.
fn deep(test: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(test)
        .unwrap()
        .join()
        .unwrap();
}

/// A nest of `depth` functions, each calling an alias declared in the module (whether it is
/// initialized there is a question about the whole chain of enclosing functions).
fn deep_nest(depth: usize) -> String {
    let mut source = String::from("function H() { 'H'; }\nconst a = H;\n");
    for index in 0..depth {
        source.push_str(&format!("function f{index}() {{ a(); "));
    }
    for _ in 0..depth {
        source.push('}');
    }
    source.push_str("\nexport {};");
    source
}

/// Round 4 §3: building the facts and an `enclosing` query per function stay linear in nesting
/// depth (they were quadratic: each alias call walked the parent chain). Only [`Calls::find`]
/// is timed: building the scoping is itself quadratic in depth.
#[test]
fn deep_nesting_is_linear() {
    deep(|| {
        let mut times = Vec::new();
        for depth in [8_000, 16_000] {
            let source = deep_nest(depth);
            let allocator = Allocator::default();
            let document = Document::new(&source, "test.tsx");
            let module = solid_syntax::parse(&allocator, &document).unwrap();
            let scoping = build_scoping(&module);
            let imports = Imports::find(&module.program);
            let start = Instant::now();
            let calls = Calls::find(&module.program, &scoping, &imports, Host::SOLID);
            let built = start.elapsed();
            let start = Instant::now();
            let mut innermost = FnId::MODULE;
            for function in calls.functions() {
                innermost = innermost.max(calls.enclosing(function.span.end - 1));
            }
            let queries = start.elapsed();
            assert_eq!(innermost.index(), depth + 1);
            let h = calls.enclosing(source.find("'H'").unwrap() as u32);
            assert_eq!(calls.sites(h).len(), depth);
            times.push((built, queries));
        }
        let (small, large) = (times[0], times[1]);
        // Doubling the depth roughly doubles the time; quadratic work quadruples it.
        let slack = Duration::from_millis(20);
        assert!(large.0 < small.0 * 3 + slack, "{times:?}");
        assert!(large.1 < small.1 * 3 + slack, "{times:?}");
    });
}

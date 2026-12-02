//! The call graph, primitive calls and component use sites (`solid_semantic::calls`), on the
//! reproducers of the #9, #10 and #18 reviews and on adversarial cost inputs.

use std::time::{Duration, Instant};

use oxc_allocator::Allocator;
use solid_kernel::Document;
use solid_semantic::calls::{Calls, Escape, FnId, Reach, Rendered, Role, SolidPrimitive, UseKind};
use solid_semantic::{Imports, Scoping, build_scoping};

struct Facts {
    source: String,
    scoping: Scoping,
    calls: Calls,
}

fn facts(source: &str) -> Facts {
    let allocator = Allocator::default();
    let document = Document::new(source, "test.tsx");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = build_scoping(&module);
    let imports = Imports::find(&module.program);
    let calls = Calls::find(&module.program, &scoping, &imports);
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

#[test]
fn effect_halves_run_later_unless_flushed_inside() {
    let source = r#"import { createStore, createEffect, onSettled, flush } from "solid-js";
const [state, setState] = createStore({ count: 0 });
createEffect(() => state.count, () => { state.count++; "W1"; });
onSettled(() => { helper(); });
function helper() { state.count++; "W2"; }
createEffect(() => { "W3"; return state.count; }, () => {});
setState(() => { "FLUSH"; });"#;
    let f = facts(source);
    assert_eq!(f.reach(SETTER, "W1"), Reach::No);
    assert_eq!(f.reach(SETTER, "W2"), Reach::No);
    // A compute half runs whenever something reads it.
    assert_eq!(f.reach(SETTER, "W3"), Reach::Unknown);
    let flushed = facts(&source.replace(r#""FLUSH";"#, "flush();"));
    assert_eq!(flushed.reach(SETTER, "W1"), Reach::Unknown);
    assert_eq!(flushed.reach(SETTER, "W2"), Reach::Unknown);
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
    // A local `eval` is a binding like any other.
    let f = facts("function eval() {} function a() {} a(); eval();");
    assert_eq!(f.calls.get(f.bound("a")).escape, None);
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
    assert_eq!(f.reach(SETTER, "\"B\""), Reach::Yes);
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
    assert_eq!(f.reach(compute, "W4"), Reach::No);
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
    assert_eq!(f.calls.rendered(f.bound("Tag")), Rendered::Yes);
    assert_eq!(f.calls.rendered(f.bound("ViaDynamic")), Rendered::Yes);
    assert_eq!(f.calls.rendered(f.bound("ViaCreate")), Rendered::Yes);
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
        .filter(|function| function.rendered == Rendered::Yes)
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
    // `child.c` reads a member; whether that member is passed on is the rule's question.
    assert!(f.calls.closed(f.symbol("child"), member_read));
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
        "function f() { 'F'; } f?.();",
        "function f() { 'F'; } new f();",
        "function f() { 'F'; } f``;",
        "function f() { 'F'; } typeof f === 'function' && f();",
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

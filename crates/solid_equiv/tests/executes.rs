//! Executes and its completion half (research F1) against Solid 2.0.4.
//!
//! - **`completes`** (`solid_semantic::effects::Oracle::completes`): each construct its list
//!   accepts, placed in the module's own code before a marker, in the form that throws when its
//!   failure mode applies (a temporal dead zone, a getter, a throwing compute function, a
//!   recursive helper, `createStore(null)`, a server effect...), and in a form that completes.
//!   Wherever the fact says `Completes` in a build, the marker must run in that build's every
//!   run; an `Abrupt` answer is never wrong (a missed answer at most).
//! - **`executes`** (`CheckCx::executes`): the checklist's section S rows S1 (dead paths), S2 (an
//!   abrupt predecessor) and S3 (a function never invoked), and controls that hold. Wherever the
//!   fact says `Proven` in a build, the marker must run there.
//! - **anchors** ([`ANCHORS`]): a destructuring pattern runs after the value it destructures
//!   (a declarator's initializer, a parameter's default), a local component's getter props and
//!   children run when it reads them, not before its tag's step, and a function is created where
//!   its expression or declaration runs (`CheckCx::created`), and (ruling L) an exported
//!   component runs past the module's top-level steps that run only another module's code
//!   (`foreign-stub.ts`), not past a visible local hazard. Each probe has twins a token or
//!   two apart, and each marker's runtime is declared too: the six client runs (DOM, DOM
//!   hydratable, and a real hydration of the SSR hydratable build's markup, in production and
//!   development) and the four server runs (SSR, SSR hydratable). A key may be asked at a range
//!   `/*<key*/ … /*>*/` (`executes`) or `/*{key*/ … /*}*/` (`created`) instead of its marker,
//!   whose running then witnesses the node's.
//!
//! A marker `S(key)` is `(__s_<key> = 1)`, an assignment to a `let` the module declares first
//! (the list proves it completes). The probe is compiled by this compiler; after it, outside the
//! source the facts read, the harness renders an `App` the probe defines (an exported component
//! is rendered by an importer, after the module ran: the lifetime premise), flushes, and logs
//! each marker that ran once one more task has run. `runner/modes.cjs` runs it compiled for the
//! DOM (`client`), DOM hydratable (`hydrate`) and SSR (`server`, Node), under the `production`
//! and the `development` condition. The facts judge the client build by the first two, the
//! server build by the third.
//!
//! Needs Node and `pnpm install`, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use solid_check::{Check, CheckCx, RuleSetting};
use solid_equiv::{Backend, Mode, runner_dir};
use solid_kernel::{Document, Severity, Span};
use solid_semantic::AnalysisOptions;
use solid_semantic::calls::FnId;
use solid_semantic::effects::{Completes, Upto};
use solid_semantic::executes::Exec;
use solid_semantic::host::{Build, Host, Known, OutputMode, RenderConfig};

const HEADER: &str = "import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createRoot, Show, For } from \"solid-js\";\nimport * as solid from \"solid-js\";\nimport { isServer } from \"@solidjs/web\";\n";

/// After the compiled probe: render `App` when the probe defines one, flush, log the markers
/// (`@MARKS@`) once one more task has run.
const FOOTER: &str = "\nimport { createComponent as __cc, createRoot as __cr, flush as __fl } from \"solid-js\";\ntry { if (typeof App === \"function\") { __cr(() => __cc(App, {})); __fl(); } } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// [`FOOTER`] for the SSR hydratable build: `App` rendered to a string (`html:` and the
/// markup, `modes.cjs`'s real hydration), which the DOM hydratable build then hydrates.
const SSR_FOOTER: &str = "\nimport { createComponent as __cc } from \"solid-js\";\nimport { renderToString as __rts } from \"@solidjs/web\";\ntry { if (typeof App === \"function\") m(\"html:\" + __rts(() => __cc(App, {}))); } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// [`FOOTER`] for the hydration of [`SSR_FOOTER`]'s markup in `#root`.
const REHYDRATE_FOOTER: &str = "\nimport { createComponent as __cc, flush as __fl } from \"solid-js\";\nimport { hydrate as __hy } from \"@solidjs/web\";\ntry { if (typeof App === \"function\") { __hy(() => __cc(App, {}), document.getElementById(\"root\")); __fl(); } } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// The question a probe asks at its markers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fact {
    /// `completes` over the module's own code up to the marker.
    Completes,
    /// `executes` at the marker.
    Executes,
    /// [`Fact::Executes`], or `created` at a key's `/*{key*/ … /*}*/` range.
    Anchors,
}

/// (name, body after [`HEADER`] with `S(key)` markers, the answers each key must have:
/// `key client server`, `P` for `Completes`/`Proven`, `U` otherwise).
type Probe = (&'static str, &'static str, &'static [&'static str]);

/// `completes`: each accepted construct, in its failure mode where it has one.
const COMPLETES: &[Probe] = &[
    ("literals", "1; \"x\"; `t`; null; /r/; S(a);", &["a P P"]),
    (
        "a function literal that throws, created",
        "(() => { throw 0; }); (function () { throw 0; }); S(a);",
        &["a P P"],
    ),
    (
        "operators that run no code",
        "!0; typeof undeclaredName; void 0; 1 === 2; 1 !== 2; 0 && 1; 0 || 1; null ?? 1; 0 ? 1 : 2; (1, 2); S(a);",
        &["a P P"],
    ),
    (
        "typeof of a binding in its temporal dead zone throws",
        "typeof late; S(a);\nlet late = 1;",
        &["a U U"],
    ),
    (
        "array and object literals: a getter is only defined",
        "[1, 2]; ({ a: 1, get b() { throw 0; }, c() { throw 0; } }); S(a);",
        &["a P P"],
    ),
    (
        "an object literal's computed key converts",
        "const key = { toString() { throw 0; } };\n({ [key]: 1 }); S(a);",
        &["a U U"],
    ),
    ("a spread iterates", "[...null]; S(a);", &["a U U"]),
    (
        "var, function and catch bindings",
        "var v; v; f; function f() {} try {} catch (e) { e; } S(a);",
        &["a P P"],
    ),
    (
        "an import of Solid's, and a member of its namespace",
        "createSignal; solid.createMemo; S(a);",
        &["a P P"],
    ),
    (
        "undefined, NaN, Infinity, globalThis",
        "undefined; NaN; Infinity; globalThis; S(a);",
        &["a P P"],
    ),
    (
        "window, which the server lacks",
        "window; S(a);",
        &["a U U"],
    ),
    (
        "a let read after its declaration, assigned",
        "let x = 1; x; x = 2; x ||= 3; S(a);",
        &["a P P"],
    ),
    (
        "a let read before its declaration",
        "y; S(a);\nlet y = 1;",
        &["a U U"],
    ),
    (
        "a let assigned before its declaration",
        "z = 1; S(a);\nlet z;",
        &["a U U"],
    ),
    // (A `const` assigned is `Abrupt` too; esbuild rejects the probe before it runs.)
    (
        "a lexical binding of another switch case",
        "switch (1) { case 0: let j = 1; case 1: j; }\nS(a);",
        &["a U U"],
    ),
    (
        "a native element with literal attributes and a handler that throws",
        "const el = <div class=\"a\" onClick={() => { throw 0; }}>text<span /></div>; S(a);",
        &["a P P"],
    ),
    (
        "a native element's ref that throws",
        "const boom = () => { throw 0; };\nconst el = <div ref={boom} />; S(a);",
        &["a U U"],
    ),
    (
        "a native element's dynamic child that throws",
        "const boom = () => { throw 0; };\nconst el = <div>{boom()}</div>; S(a);",
        &["a U U"],
    ),
    (
        "a component element",
        "function Boom() { throw 0; }\nconst el = <Boom />; S(a);",
        &["a U U"],
    ),
    (
        "a signal's tuple",
        "const [read, write] = createSignal(0); S(a);",
        &["a P P"],
    ),
    (
        "a tuple of anything else iterates",
        "const [x] = (() => null)(); S(a);",
        &["a U U"],
    ),
    (
        "createSignal with an options argument",
        "const [s] = createSignal(0, { get equals() { throw 0; } }); S(a);",
        &["a U U"],
    ),
    (
        "createStore over literals",
        "const [s1, set1] = createStore([1]); const [s2, set2] = createStore({ a: 1 }); S(a);",
        &["a P P"],
    ),
    (
        "createStore(null)",
        "const [s] = createStore(null); S(a);",
        &["a U U"],
    ),
    (
        "a tuple pattern of a proven primitive: fewer elements, a hole, a rest element, more",
        "const [r] = createSignal(0); const [, w, ...rest] = createSignal(1); const [s] = createStore({ a: 1 }); const [x, y, z] = createStore([1]); S(a);",
        &["a P P"],
    ),
    (
        "a typed tuple pattern without its setter",
        "const [s]: [{ a: number }, unknown] = createStore({ a: 1 }); S(a);",
        &["a P P"],
    ),
    (
        "a tuple pattern's default past the tuple throws",
        "const [r, w, x = (() => { throw 0; })()] = createSignal(0); S(a);",
        &["a U U"],
    ),
    (
        "a tuple pattern's nested pattern over the setter iterates a function",
        "const [r, [w]] = createSignal(0); S(a);",
        &["a U U"],
    ),
    (
        "a tuple pattern where the module may replace the array iterator (F4)",
        "Array.prototype[Symbol.iterator] = Array.prototype[Symbol.iterator];\nconst [r] = createSignal(0); S(a);",
        &["a U U"],
    ),
    (
        "derived, optioned, optimistic and projection stores: the client build catches the derive",
        "import { createOptimisticStore, createProjection } from \"solid-js\";\nconst [d] = createStore(() => { throw new Error(\"d\"); }, { a: 1 }); createStore({ a: 1 }, { shallow: true }); createStore({ a: 1 }, {}); createStore((s) => {}, [1], { key: () => { throw 0; } }); createOptimisticStore({ a: 1 }); createOptimisticStore({ a: 1 }, { shallow: false }); createOptimisticStore(async () => { throw new Error(\"o\"); }, { a: 1 }, { key: \"id\", seedLoadingValue: true }); createProjection(function (d) { throw new Error(\"p\"); }, { a: 1 }); S(a);",
        &["a P U"],
    ),
    (
        "a shallow store over a value a deep store already wraps: development throws (review of F1-P)",
        "const inner = { id: 1 };\nconst [deep, setDeep] = createStore({ inner });\ncreateMemo(() => deep.inner.id);\nconst [a] = createStore({ inner, n: 0 }, { shallow: true }); S(a);",
        &["a U U"],
    ),
    (
        "the same, optimistic, derived or projected, any truthy shallow",
        "import { createOptimisticStore, createProjection } from \"solid-js\";\nconst inner = { id: 1 };\nconst [deep] = createStore({ inner });\ncreateMemo(() => deep.inner.id);\ncreateOptimisticStore({ inner }, { shallow: true }); S(a); createStore((d) => {}, [inner], { shallow: 1 }); S(b); createProjection((d) => {}, { inner }, { shallow: true }); S(c);",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "its twins: shallow false, no shallow, or a seed of fresh literals under shallow",
        "import { createOptimisticStore, createProjection } from \"solid-js\";\nconst inner = { id: 1 };\nconst [deep] = createStore({ inner });\ncreateMemo(() => deep.inner.id);\ncreateStore({ inner }, { shallow: false }); createOptimisticStore({ inner }, { key: \"id\" }); createStore({ n: 0, s: \"x\", t: `t`, o: { inner }, l: [inner], z: null }, { shallow: true }); createProjection((d) => {}, [1, , \"s\", [inner]], { shallow: true }); S(a);",
        &["a P U"],
    ),
    (
        "a store's development name option",
        "createStore({ a: 1 }, { name: \"s\" }); S(a);",
        &["a U U"],
    ),
    (
        "a store's options with a getter",
        "createStore({ a: 1 }, { get shallow() { throw 0; } }); S(a);",
        &["a U U"],
    ),
    (
        "a derived store whose derive is a generator, or not a literal, or without a seed",
        "const g = () => {};\ncreateStore(function* () {}, { a: 1 }); createStore(g, { a: 1 }); createStore(() => {}); S(a);",
        &["a U U"],
    ),
    (
        "a projection over null",
        "import { createProjection } from \"solid-js\";\ncreateProjection(() => {}, null); S(a);",
        &["a U U"],
    ),
    (
        "createStore over a seed with a __proto__",
        "const [s] = createStore({ __proto__: null }); S(a);",
        &["a U U"],
    ),
    (
        "createMemo whose compute throws: caught at creation, in both builds",
        "createMemo(() => { throw new Error(\"memo\"); }); S(a);",
        &["a P P"],
    ),
    (
        "createMemo with options",
        "createMemo(() => 1, { get lazy() { throw 0; } }); S(a);",
        &["a U U"],
    ),
    (
        "createEffect whose compute throws: caught by the client, rethrown by the server",
        "createEffect(() => { throw new Error(\"effect\"); }, () => {}); S(a);",
        &["a P U"],
    ),
    (
        "createEffect whose effect half throws: later in the client, at once on the server",
        "createEffect(() => 1, () => { throw new Error(\"effect half\"); }); S(a);",
        &["a P U"],
    ),
    (
        "createEffect whose halves return",
        "createEffect(() => 1, () => {}); S(a);",
        &["a P P"],
    ),
    (
        "createRenderEffect whose halves return",
        "createRenderEffect(() => 1, () => {}); S(a);",
        &["a P P"],
    ),
    (
        "createRenderEffect whose compute throws",
        "createRenderEffect(() => { throw new Error(\"render effect\"); }, () => {}); S(a);",
        &["a U U"],
    ),
    (
        "a module function that returns, and an IIFE",
        "function ok() { return 1; }\nok(); (() => 2)(); S(a);",
        &["a P P"],
    ),
    (
        "a module function that throws",
        "function bad() { throw new Error(\"bad\"); }\nbad(); S(a);",
        &["a U U"],
    ),
    (
        "a module function that throws through another",
        "function inner() { throw new Error(\"inner\"); }\nfunction outer() { inner(); }\nouter(); S(a);",
        &["a U U"],
    ),
    (
        "a recursive module function (it returns: a missed answer)",
        "function count(n) { return n ? count(n - 1) : 0; }\ncount(3); S(a);",
        &["a U U"],
    ),
    (
        "a module function reading a binding of the module declared after its call",
        "function read() { return later; }\nread(); S(a);\nconst later = 1;",
        &["a U U"],
    ),
    (
        "a chain of sixteen calls returns, seventeen is not proven",
        "function f16() { return 1; }\nfunction f15() { return f16(); }\nfunction f14() { return f15(); }\nfunction f13() { return f14(); }\nfunction f12() { return f13(); }\nfunction f11() { return f12(); }\nfunction f10() { return f11(); }\nfunction f9() { return f10(); }\nfunction f8() { return f9(); }\nfunction f7() { return f8(); }\nfunction f6() { return f7(); }\nfunction f5() { return f6(); }\nfunction f4() { return f5(); }\nfunction f3() { return f4(); }\nfunction f2() { return f3(); }\nfunction f1() { return f2(); }\nfunction f0() { return f1(); }\nfunction g() { return f0(); }\nf0(); S(a); g(); S(b);",
        &["a P P", "b U U"],
    ),
    (
        "an async function and a generator, called",
        "async function load() { await 0; }\nfunction* rows() { throw 0; }\nload(); S(a); rows(); S(b);",
        &["a U U", "b U U"],
    ),
    (
        "a call the build never runs",
        "function bad() { throw new Error(\"bad\"); }\nif (false) bad(); S(a);",
        &["a P P"],
    ),
    (
        "a throw under isServer",
        "if (isServer) { throw new Error(\"server\"); } S(a);",
        &["a P U"],
    ),
    // Review of #F1: a `var` holds its function only once its declarator ran; a handler value
    // the runtime rejects.
    (
        "a var function called before its assignment",
        "const r = f(); S(a);\nvar f = function () { return 1; };",
        &["a U U"],
    ),
    (
        "a var component rendered before its assignment",
        "const el = <Row />; S(a);\nvar Row = () => null;",
        &["a U U"],
    ),
    (
        "a var function called after its assignment",
        "var f = () => 1;\nf(); S(a);",
        &["a P P"],
    ),
    (
        "a function declaration called before it is written",
        "const r = g(); S(a);\nfunction g() { return 1; }",
        &["a P P"],
    ),
    // A string or a number in an `on…` attribute is an inline handler in the markup: F4 calls
    // the module opaque (code from a string), so it vouches for no DOM the client build's
    // template relies on (`Hazard::Client`): a missed answer there.
    (
        "a non-delegated handler that is a number",
        "const el = <div onScroll={1} />; S(a);",
        &["a U P"],
    ),
    (
        "a non-delegated handler that is a string",
        "const el = <div onScroll={\"x\"} />; S(a);",
        &["a U P"],
    ),
    (
        "a non-delegated handler bound to a number",
        "const h = 1;\nconst el = <div onScroll={h} />; S(a);",
        &["a U U"],
    ),
    (
        "a delegated handler that is a number",
        "const el = <div onClick={1} />; S(a);",
        &["a U P"],
    ),
    (
        "an attribute named on-something",
        "const el = <div onion={1} />; S(a);",
        &["a U P"],
    ),
    (
        "a non-delegated handler that is true",
        "const el = <div onScroll={true} />; S(a);",
        &["a U U"],
    ),
    (
        "handlers that are other primitives (not a function, an object, null, undefined or a literal the compilers inline)",
        "const el = <div onScroll={\"x\" + \"\"} />; S(a); const e2 = <div onScroll={0 || 1} />; S(b); const e3 = <div onScroll={(1, 2)} />; S(c); const e4 = <div onScroll={`x`} />; S(d);",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "a handler a function's parameter holds",
        "function make(n) { return <div onScroll={n} />; }\nmake(1); S(a);",
        &["a U U"],
    ),
    (
        "handlers that are functions, null or undefined",
        "function onScroll() {}\nconst h = () => {};\nconst el = <div onScroll={() => {}} onWheel={function () {}} onBlur={h} onFocus={onScroll} onPaste={null} onCopy={undefined} />; S(a);",
        &["a P P"],
    ),
];

/// `executes`: section S rows S1–S3, and controls.
const EXECUTES: &[Probe] = &[
    ("the module body", "S(a);", &["a P P"]),
    (
        "an exported component",
        "export function App() { S(a); return <p />; }",
        &["a P P"],
    ),
    (
        "a local component the exported one renders",
        "function Row() { S(a); return <i />; }\nexport function App() { return <div><Row /></div>; }",
        &["a P P"],
    ),
    (
        "a local component rendered from the module's own code",
        "function Row() { S(a); return <i />; }\nconst view = <Row />;",
        &["a P P"],
    ),
    // A component given children: its closing tag is part of the element (one
    // `createComponent`), not a use that hands it on; twins a token apart never render it.
    (
        "a local component given children",
        "function Row(props) { S(a); return <i>{props.children}</i>; }\nexport function App() { return <div><Row>x</Row></div>; }",
        &["a P P"],
    ),
    // The outer `Row` runs before its children (a getter, F1 G): `a` proven by the outer
    // tag. A render site in the props of a component other than Solid's own is still a recall
    // limit of F1 (`b`: `Other` is rendered only inside the getter).
    (
        "a local component given children, nested in itself",
        "function Row(props) { S(a); return <i>{props.children}</i>; }\nexport function App() { return <div><Row><Row>x</Row></Row></div>; }",
        &["a P P"],
    ),
    (
        "a local component given children under a shadowing parameter",
        "function Row(props) { S(a); return <i>{props.children}</i>; }\nfunction Other(props) { S(b); return <b>{props.children}</b>; }\nexport function App() { return <div><Row>{((Row) => <Row>x</Row>)(Other)}</Row></div>; }",
        &["a P P", "b U U"],
    ),
    (
        "a local component given children that call a function",
        "function Row(props) { S(a); return <i>{props.children}</i>; }\nexport function App() { return <div><Row>{((n) => n)(1)}</Row></div>; }",
        &["a P P"],
    ),
    (
        "S3 a local component given children under <Show when={false}>",
        "function Row(props) { S(a); return <i>{props.children}</i>; }\nexport function App() { return <Show when={false}><Row>x</Row></Show>; }",
        &["a U U"],
    ),
    (
        "S3 a local component given children in a .map over []",
        "function Row(props) { S(a); return <i>{props.children}</i>; }\nexport function App() { return <div>{[].map(() => <Row>x</Row>)}</div>; }",
        &["a U U"],
    ),
    (
        "a memo's and an effect's compute functions (the server proves the effect before `c` only where both halves return: its marker writes the module's binding, which a called function's proof does not vouch for)",
        "export function App() { createMemo(() => { S(a); return 1; }); createEffect(() => { S(b); }, () => {}); createRenderEffect(() => { S(c); }, () => {}); return <p />; }",
        &["a P P", "b P P", "c P U"],
    ),
    (
        "isServer decides",
        "export function App() { if (isServer) { S(s); } if (!isServer) { S(c); } return <p />; }",
        &["s U P", "c P U"],
    ),
    (
        "an exported component reads a module binding declared after it",
        "export function App() { late; S(a); return <p />; }\nconst late = 1;",
        &["a P P"],
    ),
    (
        "S1 if (false)",
        "export function App() { if (false) { S(a); } return <p />; }",
        &["a U U"],
    ),
    (
        "S1 after an unconditional return",
        "export function App() { return <p />; S(a); }",
        &["a U U"],
    ),
    (
        "S1 a dead else if",
        "export function App(props) { if (true) {} else if (props.x) { S(a); } return <p />; }",
        &["a U U"],
    ),
    (
        "S1 after a return under a data condition",
        "export function App(props) { if (props.x === undefined) return <p />; S(a); return <p />; }",
        &["a U U"],
    ),
    (
        "S1 a hoisted function after a return, never called",
        "export function App() { return <p />; function Helper() { S(a); } }",
        &["a U U"],
    ),
    (
        "S1 a hoisted component after a return, rendered by it",
        "export function App() { return <div><Helper /></div>; function Helper() { S(a); return null; } }",
        &["a P P"],
    ),
    (
        "S2 a module helper that throws",
        "function assertServer() { throw new Error(\"server only\"); }\nexport function App() { assertServer(); S(a); return <p />; }",
        &["a U U"],
    ),
    (
        "S2 a temporal dead zone read on a module-level render",
        "function Row() { late; S(a); return null; }\nconst view = <Row />;\nconst late = 1;",
        &["a U U"],
    ),
    (
        "S2 createStore(null)",
        "export function App() { const [s] = createStore(null); S(a); return <p />; }",
        &["a U U"],
    ),
    (
        "S2 a lazy memo",
        "export function App() { createMemo(() => { S(a); return 1; }, { lazy: true }); return <p />; }",
        &["a U U"],
    ),
    (
        "S2 a throwing effect compute before it",
        "export function App() { createEffect(() => { throw new Error(\"effect\"); }, () => {}); S(a); return <p />; }",
        &["a P U"],
    ),
    (
        "S2 an await that never settles",
        "export async function App() { await new Promise(() => {}); S(a); return <p />; }",
        &["a U U"],
    ),
    (
        "S3 a function never called",
        "function f() { S(a); }",
        &["a U U"],
    ),
    (
        "S3 a generator, called",
        "function* rows() { S(a); }\nexport function App() { rows(); return <p />; }",
        &["a U U"],
    ),
    (
        "S3 a local component never rendered",
        "function Row() { S(a); return <i />; }\nexport function App() { return <p />; }",
        &["a U U"],
    ),
    (
        "S3 a local component under <Show when={false}>",
        "function Row() { S(a); return <i />; }\nexport function App() { return <Show when={false}><Row /></Show>; }",
        &["a U U"],
    ),
    (
        "S3 <For each={[]}>",
        "function Row() { S(a); return <i />; }\nexport function App() { return <For each={[]}>{() => <Row />}</For>; }",
        &["a U U"],
    ),
    (
        "S3 a handler in a JSX value never mounted",
        "export function App() { const view = <button onClick={() => { S(a); }} />; return <p />; }",
        &["a U U"],
    ),
    (
        "S3 a component in a JSX value never mounted (createComponent runs it)",
        "function Row() { S(a); return <i />; }\nexport function App() { const view = <Row />; return <p />; }",
        &["a P P"],
    ),
    (
        "S3 a component inside <template>",
        "function Row() { S(a); return <i />; }\nexport function App() { return <template><Row /></template>; }",
        &["a P P"],
    ),
    (
        "a component reassigned before render",
        "let Row = () => { S(a); return null; };\nRow = () => null;\nexport function App() { return <div><Row /></div>; }",
        &["a U U"],
    ),
    (
        "a switch that falls through",
        "export function App() { switch (0) { case 0: case 1: S(a); } return <p />; }",
        &["a P P"],
    ),
    (
        "try { site } catch {}",
        "export function App() { try { S(a); } catch {} return <p />; }",
        &["a P P"],
    ),
    (
        "try { throw } finally { site }",
        "export function App() { try { throw 0; } finally { S(a); } }",
        &["a U U"],
    ),
    (
        "a component cycle an entry reaches",
        "let depth = 0;\nfunction A() { S(a); return depth++ ? null : <B />; }\nfunction B() { S(b); return <A />; }\nexport function App() { return <div><A /></div>; }",
        &["a P P", "b U U"],
    ),
    (
        "S3 a render site in a .map over []",
        "function Row() { S(a); return <i />; }\nexport function App() { return <div>{[].map(() => <Row />)}</div>; }",
        &["a U U"],
    ),
    (
        "queueMicrotask's callback",
        "export function App() { queueMicrotask(() => { S(a); }); return <p />; }",
        &["a U U"],
    ),
    (
        "createRoot with an immediately disposed root",
        "export function App() { createRoot((dispose) => { dispose(); S(a); }); return <p />; }",
        &["a U U"],
    ),
    (
        "a switch case never taken",
        "export function App() { switch (2) { case 0: S(a); } return <p />; }",
        &["a U U"],
    ),
    (
        "a labelled break before it",
        "export function App(props) { out: { break out; S(a); } inner: { if (props.x === undefined) break inner; S(b); } return <p />; }",
        &["a U U", "b U U"],
    ),
    (
        "an exported component reassigned (importers render the new value)",
        "export let App = () => { S(a); return <p />; };\nApp = () => null;",
        &["a U U"],
    ),
    // Re-review of #F1 (B1): a step that runs before a later operand.
    (
        "q1 a template substitution converted before the next one",
        "export function App() { `${{ toString() { throw 0; } }}${S(a)}`; return <p />; }",
        &["a U U"],
    ),
    (
        "primitive literal substitutions convert without running anything",
        "export function App() { `${1}${null}${\"x\"}${S(a)}`; return <p />; }",
        &["a P P"],
    ),
    (
        "q2 a computed key converted before the value",
        "export function App() { ({ [{ toString() { throw 0; } }]: S(a) }); return <p />; }",
        &["a U U"],
    ),
    (
        "q5 a template substitution, a module binding converted before the next one",
        "const o = { toString() { throw 0; } };\nexport function App() { `${o}${S(a)}`; return <p />; }",
        &["a U U"],
    ),
    (
        "q6 a member assignment's key converted after the right-hand side",
        "const o = { toString() { throw 0; } };\nexport function App() { const b = {}; b[o] = S(a); return <p />; }",
        &["a P P"],
    ),
    (
        "r1 a compound assignment reads a getter first",
        "const o = { get b() { throw 0; } };\nexport function App() { o.b += S(a); return <p />; }",
        &["a U U"],
    ),
    (
        "r2 a compound assignment reads a binding in its temporal dead zone first",
        "export function App() { x += S(a); let x = 1; return <p />; }",
        &["a U U"],
    ),
    (
        "a plain assignment writes after the right-hand side",
        "export function App() { try { y = S(a); } catch {} let y = 1; return <p />; }",
        &["a P P"],
    ),
    (
        "a destructuring pattern runs after the value written after it",
        "const t = () => { throw 0; };\nlet x;\nexport function App() { try { const { [S(a)]: y } = t(); } catch {} try { ({ [S(b)]: x } = t()); } catch {} return <p />; }",
        &["a U U", "b U U"],
    ),
    (
        "a tagged template calls its tag after the substitutions",
        "const tag = () => { throw 0; };\nexport function App() { try { tag`${S(a)}`; } catch {} return <p />; }",
        &["a P P"],
    ),
    // Review of #F1: the marker `(__s_key = 1)` starts at a parenthesis no node holds; a
    // short-circuited operand is asked over its own span.
    (
        "parenthesized short-circuited operands",
        "export function App(props) { props ?? S(a); !props && S(c); props ? 0 : S(d); undefined?.(S(e)); props || (S(f)); return <p />; }",
        &["a U U", "c U U", "d U U", "e U U", "f U U"],
    ),
    (
        "a var function called before its assignment, module body",
        "f(); S(a);\nvar f = function () { return 1; };",
        &["a U U"],
    ),
    (
        "a var function called before its assignment, then a memo compute",
        "f(); createMemo(() => { S(a); return 1; });\nvar f = () => 1;",
        &["a U U"],
    ),
    (
        "a var function called before its assignment, then a local render",
        "function Row() { S(a); return null; }\nf(); const view = <Row />;\nvar f = () => 1;",
        &["a U U"],
    ),
    (
        "a var function called before its assignment, in a component",
        "export function App() { f(); S(a); var f = () => 1; return <p />; }",
        &["a U U"],
    ),
    (
        "a var function called after its assignment, in a component",
        "export function App() { var f = () => 1; f(); S(a); return <p />; }",
        &["a P P"],
    ),
    (
        "a var component rendered before its assignment",
        "const view = <Row />;\nvar Row = () => { S(a); return null; };",
        &["a U U"],
    ),
    (
        "a default parameter that throws",
        "function Row(props, x = props.missing.deep) { S(a); return null; }\nexport function App() { return <div><Row /></div>; }",
        &["a U U"],
    ),
    (
        "a switch on data",
        "export function App(props) { switch (props.k) { case 1: S(a); break; default: S(b); } S(c); return <p />; }",
        &["a U U", "b U U", "c U U"],
    ),
    (
        "a generator component",
        "function* Row() { S(a); }\nexport function App() { return <div><Row /></div>; }",
        &["a U U"],
    ),
    (
        "a sibling that throws after <Row />",
        "function Row() { S(a); return null; }\nfunction Bad() { throw new Error(\"x\"); }\nexport function App() { return <div><Row /><Bad /></div>; }",
        &["a P P"],
    ),
];

/// (name, body after [`HEADER`], each key's answers `key client server` and runtime `client
/// server`: `R` ran in every run of that side, `-` in none, `~` in some).
type Anchored = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// What throws when called.
const T: &str = "const t = () => { throw new Error(\"t\"); };\n";

/// The anchors ([module documentation](self)), each beside its twins: O1, a declarator's
/// pattern after its initializer; O2, a parameter's pattern when its function is invoked; G,
/// a local component's getter props and children; the creation anchor.
const ANCHORS: &[Anchored] = &[
    (
        "F1-P stores created in a rendered component, hydrated too",
        "import { createOptimisticStore, createProjection } from \"solid-js\";\nexport function App() { const [d] = createStore((x) => { x.a = 2; }, { a: 1 }); createOptimisticStore((x) => {}, { a: 1 }); createProjection((x) => { x.a = 3; }, { a: 1 }, { key: \"id\" }); const [s] = createStore({ a: 1 }, { shallow: true }); S(a); return <p />; }",
        &[("a P U", "R R")],
    ),
    (
        "F1-P stores whose derive throws, created under an Errored boundary (the server's throw renders its fallback, which the client hydrates)",
        "import { Errored, createProjection } from \"solid-js\";\nfunction Inner() { createStore(() => { throw new Error(\"d\"); }, { a: 1 }); createProjection(() => { throw new Error(\"p\"); }, { a: 1 }); S(a); return <p />; }\nexport function App() { return <Errored fallback={() => \"e\"}><Inner /></Errored>; }",
        &[("a U U", "R -")],
    ),
    (
        "O1 a marker in the initializer runs before the pattern throws",
        "export function App() { try { const { label } = (S(a), undefined); } catch (e) {} return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "O1 a marker in the initializer runs before the array pattern throws",
        "export function App() { try { const [first] = (S(a), null); } catch (e) {} return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "O1 twin: a marker after the pattern waits for it",
        "export function App() { try { const { label } = undefined, x = S(a); } catch (e) {} try { const [first] = null, y = S(b); } catch (e) {} return <p />; }",
        &[("a U U", "- -"), ("b U U", "- -")],
    ),
    (
        "O2 a parameter's pattern runs when the component is invoked",
        "const mark = () => (S(a), 1);\nfunction Row(/*<a*/{ label }/*>*/) { return null; }\nexport function App() { return <div><Row label={mark()} /></div>; }",
        &[("a P P", "R R")],
    ),
    (
        "O2 twin: a parameter's pattern in a component never rendered",
        "const mark = () => (S(a), 1);\nfunction Row(/*<a*/{ label }/*>*/) { return null; }\nexport function App() { return <div>{false && <Row label={mark()} />}</div>; }",
        &[("a U U", "- -")],
    ),
    (
        "O2 twin: a parameter's pattern after a default that throws",
        "const mark = () => (S(a), 1);\nfunction Row(props, x = t(), /*<a*/{ label }/*>*/ = props) { return null; }\nexport function App() { return <div><Row label={mark()} /></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "O2 control: the same, the default not throwing",
        "const mark = () => (S(a), 1);\nfunction Row(props, x = 1, /*<a*/{ label }/*>*/ = props) { return null; }\nexport function App() { return <div><Row label={mark()} /></div>; }",
        &[("a P P", "R R")],
    ),
    (
        "G a local component runs before its getter props",
        "function Row(props) { S(a); return null; }\nexport function App() { return <div><Row label={t()} item={t().x} /></div>; }",
        &[("a P P", "R R")],
    ),
    // Review of F1 G (B1): the SSR compiler's `hoistProps` passes the bindings a getter closes
    // over to a module-level constructor, read at the tag: one in its temporal dead zone throws
    // before the component runs there. The DOM builds keep the getter lazy.
    (
        "G hoisted props: a getter's capture in its temporal dead zone, called",
        "function Row(props) { S(a); return null; }\nexport function App() { const v = <Inner />; let late = () => 1; function Inner() { return <Row label={late()} />; } return <div>{v}</div>; }",
        &[("a P U", "R -")],
    ),
    (
        "G hoisted props: a getter's capture in its temporal dead zone, a member",
        "function Row(props) { S(a); return null; }\nexport function App() { const v = <Inner />; const late = { x: 1 }; function Inner() { return <Row label={late.x} />; } return <div>{v}</div>; }",
        &[("a P U", "R -")],
    ),
    (
        "G hoisted props control: the capture initialized before the tag",
        "function Row(props) { S(a); return null; }\nexport function App() { let late = () => 1; const v = <Inner />; function Inner() { return <Row label={late()} />; } return <div>{v}</div>; }",
        &[("a P P", "R R")],
    ),
    (
        "G hoisted props: a getter child's capture in its temporal dead zone",
        "function Row(props) { S(a); return null; }\nexport function App() { const v = <Inner />; let late = () => 1; function Inner() { return <Row>{late()}</Row>; } return <div>{v}</div>; }",
        &[("a P U", "R -")],
    ),
    // Re-review of F1 G (B2): `hoistProps` collects the captures of the functions nested in a
    // getter too.
    (
        "G hoisted props: a capture of a function nested in a getter, in its temporal dead zone",
        "function Row(props) { S(a); return null; }\nexport function App() { const v = <Inner />; const late = 1; function Inner() { return <Row label={[0].map(() => late)} />; } return <div>{v}</div>; }",
        &[("a P U", "R -")],
    ),
    (
        "G hoisted props: a capture of a function passed through a call, in its temporal dead zone",
        "function id(f) { return f; }\nfunction Row(props) { S(a); return null; }\nexport function App() { const v = <Inner />; let late = 1; function Inner() { return <Row label={id(() => late)} />; } return <div>{v}</div>; }",
        &[("a P U", "R -")],
    ),
    (
        // Conservative: the compiler evaluates a ref in the component's setup and the method
        // reads its temp, so the arrow's capture stays inside it; the fact counts a `ref`'s
        // nested captures all the same.
        "G hoisted props: a capture of a function nested in a `ref`, in its temporal dead zone",
        "function id(f) { return f; }\nfunction Row(props) { S(a); return null; }\nexport function App() { const v = <Inner />; let late = 1; function Inner() { return <Row ref={(el) => late} label={id(1)} />; } return <div>{v}</div>; }",
        &[("a P U", "R R")],
    ),
    // Re-review of F1 G (B3): an element or fragment prop value is a getter too. The element
    // value's client U is the native element's own step (a dynamic child), not the capture's.
    (
        "G hoisted props: a capture of a function nested in a fragment prop, in its temporal dead zone",
        "function id(f) { return f; }\nfunction Row(props) { S(a); return null; }\nexport function App() { const v = <Inner />; const late = 1; function Inner() { return <Row label=<>{id(() => late)}</> />; } return <div>{v}</div>; }",
        &[("a P U", "R -")],
    ),
    (
        "G hoisted props: a capture of a function nested in an element prop, in its temporal dead zone",
        "function id(f) { return f; }\nfunction Row(props) { S(a); return null; }\nexport function App() { const v = <Inner />; let late = 1; function Inner() { return <Row label=<b>{id(() => late)}</b> />; } return <div>{v}</div>; }",
        &[("a U U", "R -")],
    ),
    (
        "G hoisted props control: a fragment prop's nested capture initialized before the tag",
        "function id(f) { return f; }\nfunction Row(props) { S(a); return null; }\nexport function App() { const late = 1; const v = <Inner />; function Inner() { return <Row label=<>{id(() => late)}</> />; } return <div>{v}</div>; }",
        &[("a P P", "R R")],
    ),
    (
        "G hoisted props control: an element prop's nested capture initialized before the tag",
        "function id(f) { return f; }\nfunction Row(props) { S(a); return null; }\nexport function App() { let late = 1; const v = <Inner />; function Inner() { return <Row label=<b>{id(() => late)}</b> />; } return <div>{v}</div>; }",
        &[("a U U", "R R")],
    ),
    (
        "G hoisted props: a capture of a handler in an element prop (dropped on the server)",
        "function Row(props) { S(a); return null; }\nexport function App() { const v = <Inner />; let late = 1; function Inner() { return <Row label=<b onClick={() => late} /> />; } return <div>{v}</div>; }",
        &[("a P U", "R R")],
    ),
    (
        "G hoisted props control: a nested function's capture initialized before the tag",
        "function id(f) { return f; }\nfunction Row(props) { S(a); return null; }\nexport function App() { let late = 1; const v = <Inner />; function Inner() { return <Row label={id(() => late)} />; } return <div>{v}</div>; }",
        &[("a P P", "R R")],
    ),
    (
        "G hoisted props control: a nested function's module-level capture is not hoisted",
        "function id(f) { return f; }\nfunction Row(props) { S(a); return null; }\nexport function App() { const v = <Inner />; function Inner() { return <Row label={id(() => late)} />; } return <div>{v}</div>; }\nlet late = 1;",
        &[("a P P", "R R")],
    ),
    // Since #296 (a closing tag is part of its element) a local component given children is
    // reached: a module-level capture of its child, initialized before the component renders,
    // is read in no build before it runs.
    (
        "G a local component given a child reading a module binding declared after it",
        "function E(props) { S(a); return null; }\nexport function App() { return <div><E>{late}</E></div>; }\nlet late = 1;",
        &[("a P P", "R R")],
    ),
    (
        "G twin: ref is evaluated with the tag",
        "function Row(props) { S(a); return null; }\nexport function App() { return <div><Row ref={t()} /></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "G twin: a static marker passes the value as it is",
        "function Row(props) { S(a); return null; }\nexport function App() { return <div><Row label={/*@static*/ t()} /></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "G twin: a conversion is evaluated with the tag",
        "const o = { valueOf() { throw new Error(\"o\"); } };\nfunction Row(props) { S(a); return null; }\nexport function App() { return <div><Row label={1 + o} /></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "G a local component's tag runs before its getter children",
        "function Kid(props) { S(a); return null; }\nexport function App() { const v = /*<a*/<Kid>{t()}</Kid>/*>*/; return <div>{v}</div>; }",
        &[("a P P", "R R")],
    ),
    (
        "G a local component's tag runs before its getter element child",
        "function Kid(props) { S(a); return null; }\nexport function App() { const v = /*<a*/<Kid><p class={t()} /></Kid>/*>*/; return <div>{v}</div>; }",
        &[("a P P", "R R")],
    ),
    (
        "G a local component's tag runs before its several children",
        "function Kid(props) { S(a); return null; }\nexport function App() { const v = /*<a*/<Kid>text{undeclared}</Kid>/*>*/; return <div>{v}</div>; }",
        &[("a P P", "R R")],
    ),
    (
        "G twin: a static child is evaluated with the tag",
        "function Kid(props) { S(a); return null; }\nexport function App() { const v = /*<a*/<Kid>{/*@static*/ t()}</Kid>/*>*/; return <div>{v}</div>; }",
        &[("a U U", "- -")],
    ),
    // Ruling L: an importer rendering the export implies the module loaded, so the module's
    // top-level steps that run only another module's code (`foreign-stub.ts`) do not stop the
    // export; a visible local hazard does, and the module never loads (nothing renders).
    (
        "L an export beside a foreign route factory's call, called",
        "import { createX } from \"@TESTS@/foreign-stub.ts\";\nexport function App() { S(a); return <p />; }\nexport const R = createX(\"/r\")({ component: App, loader: async () => { throw new Error(\"later\"); } });",
        &[("a P P", "R R")],
    ),
    (
        "L twin: null.x at the top level",
        "import { createX } from \"@TESTS@/foreign-stub.ts\";\nexport function App() { S(a); return <p />; }\nexport const R = createX(\"/r\")({ component: App });\nconst n: any = null;\nn.x;",
        &[("a U U", "- -")],
    ),
    (
        "L an import's value read, its members and a conversion of a call",
        "import { theme, rgb } from \"@TESTS@/foreign-stub.ts\";\nimport * as stub from \"@TESTS@/foreign-stub.ts\";\nconst gray = theme.colors.gray[600];\nconst css = `color: ${stub.rgb(rgb(gray))}`;\nconst factory = stub.createX;\nexport function App() { S(a); return <p title={css} />; }",
        &[("a P P", "R R")],
    ),
    (
        "L a chain of calls, a method of the result, new, patterns, a const holding a call's result",
        "import { createX, Thing, pair } from \"@TESTS@/foreign-stub.ts\";\nconst next = createX(\"/r\")({ k: [1] }).next(() => 1);\nconst thing = new Thing({ k: 1 });\nconst [first] = pair();\nconst { path, options } = createX()({});\nconst meta = createX(\"/m\");\nconst story = meta({ render: () => 1 }).next();\nexport function App() { S(a); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "L twin: an argument calling a local function that throws",
        "import { createX } from \"@TESTS@/foreign-stub.ts\";\nexport function App() { S(a); return <p />; }\nexport const R = createX(\"/r\")({ component: App, value: t() });",
        &[("a U U", "- -")],
    ),
    // The harness's bundler turns the module's `const` into a `var` (as Vite's and esbuild's
    // builds may), so the read does not throw there: a missed answer, never a wrong one.
    (
        "L twin: an argument read in its temporal dead zone",
        "import { createX } from \"@TESTS@/foreign-stub.ts\";\nexport function App() { S(a); return <p />; }\nexport const R = createX(\"/r\")({ component: App, value: late });\nconst late = 1;",
        &[("a U U", "R R")],
    ),
    (
        "L twin: Solid's own call is not foreign (useContext with no owner throws)",
        "import { createContext, useContext } from \"solid-js\";\nconst Ctx = createContext();\nexport function App() { S(a); return <p />; }\nuseContext(Ctx);",
        &[("a U U", "- -")],
    ),
    // F4 premises (`effects::completes`' `premise`, `TUPLE`, `RENDERS`, `Hazard::Client`): a
    // built-in the module replaces (here through another module's call of a local function,
    // ruling L, so the module's own top-level steps do not stop the export) throws once, at
    // its first use after the module loaded, in the client builds only (the server builds run
    // in the runner's own realm); each claim's twin only touches another group.
    // `solid_semantic`'s `tests/premises.rs` isolates each group (a prototype held is every
    // group at once: these exports are not entered at all).
    (
        "F4 the array iterator replaced: a signal's tuple",
        "import { run } from \"@TESTS@/foreign-stub.ts\";\nrun(() => { if (typeof window === \"undefined\") return; let k = 1; const it = [][Symbol.iterator]; Array.prototype[Symbol.iterator] = function (this: any) { if (k) { k = 0; throw new Error(\"iterator\"); } return it.call(this); }; });\nexport function App() { S(z); const [r, w] = createSignal(0); S(a); return <p />; }",
        &[("z U U", "R R"), ("a U U", "- R")],
    ),
    (
        "F4 the array iterator replaced: a memo's compute (the client entry spreads)",
        "import { run } from \"@TESTS@/foreign-stub.ts\";\nrun(() => { if (typeof window === \"undefined\") return; let k = 1; const it = [][Symbol.iterator]; Array.prototype[Symbol.iterator] = function (this: any) { if (k) { k = 0; throw new Error(\"iterator\"); } return it.call(this); }; });\nexport function App() { S(z); createMemo(() => { S(a); return 1; }); return <p />; }",
        &[("z U U", "R R"), ("a U U", "- R")],
    ),
    (
        "F4 bind replaced: createComponent binds under an owner",
        "import { run } from \"@TESTS@/foreign-stub.ts\";\nrun(() => { if (typeof window === \"undefined\") return; let k = 1; const b = Function.prototype.bind; Function.prototype.bind = function (this: any, ...x: any[]) { if (k) { k = 0; throw new Error(\"bind\"); } return b.apply(this, x); }; });\nexport function App() { S(a); return <p />; }",
        &[("a U U", "- R")],
    ),
    (
        "F4 cloneNode replaced: a native element in the client build",
        "import { run } from \"@TESTS@/foreign-stub.ts\";\nrun(() => { if (typeof window === \"undefined\") return; let k = 1; const c = Node.prototype.cloneNode; Node.prototype.cloneNode = function (this: any, d?: boolean) { if (k) { k = 0; throw new Error(\"clone\"); } return c.call(this, d); }; });\nexport function App() { S(z); const el = <div />; S(a); return <p />; }",
        &[("z U U", "R R"), ("a U U", "- R")],
    ),
    (
        "F4 twin: only the timers touched (a tuple, a store, an element keep their answer; a memo's compute does not)",
        "import { run } from \"@TESTS@/foreign-stub.ts\";\nrun(() => { queueMicrotask = queueMicrotask; });\nexport function App() { const [r, w] = createSignal(0); const [s] = createStore({ a: 1 }); const el = <div />; S(a); createMemo(() => { S(b); return 1; }); return <p />; }",
        &[("a P P", "R R"), ("b U U", "R R")],
    ),
    (
        "F4 twin: only the listeners touched (an element with a handler loses its answer in the client)",
        "import { run } from \"@TESTS@/foreign-stub.ts\";\nrun(() => { const o: any = {}; o.handleEvent = 0; });\nexport function App() { const el = <div />; S(a); const on = <div onScroll={() => {}} />; S(b); return <p />; }",
        &[("a P P", "R R"), ("b U P", "R R")],
    ),
    (
        "created where an expression creates it",
        "const save = (S(b), /*{b*/async () => 1/*}*/);\nexport function App() { const f = (S(a), /*{a*/() => 1/*}*/); return <p />; }",
        &[("b P P", "R R"), ("a P P", "R R")],
    ),
    (
        "created twin: after a throw",
        "export function App() { const f = (t(), S(a), /*{a*/() => 1/*}*/); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "created where a declaration is written",
        "export function App() { S(a); /*{a*/function get() { return 1; }/*}*/ return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "created twin: a declaration after a return",
        "export function App() { return <p />; S(a); /*{a*/function get() { return 1; }/*}*/ }",
        &[("a U U", "- -")],
    ),
];

/// Runs [`ANCHORS`]: every declared answer and runtime holds, and every `P` ran in every run of
/// its side.
fn check_anchors() {
    // `foreign-stub.ts` is beside this file.
    let tests = concat!(env!("CARGO_MANIFEST_DIR"), "/tests");
    let prepared: Vec<(String, String, Vec<String>)> = ANCHORS
        .iter()
        .map(|(name, body, _)| {
            let (source, keys) = source(&format!("{T}{body}").replace("@TESTS@", tests));
            ((*name).to_owned(), source, keys)
        })
        .collect();
    let ran = run_with(&prepared, true);
    let mut failures = Vec::new();
    let mut table = Vec::new();
    for (index, ((name, _, declared), (_, source, keys))) in
        ANCHORS.iter().zip(&prepared).enumerate()
    {
        let runs = &ran[index * ENVIRONMENTS.len()..(index + 1) * ENVIRONMENTS.len()];
        for run in runs {
            if run
                .errors
                .iter()
                .any(|error| error.starts_with("bundle") || error.contains("compile:"))
            {
                failures.push(format!("{name}: {:?}", run.errors));
            }
        }
        let found = answers(source, Fact::Anchors);
        let facts: Vec<&str> = declared.iter().map(|(fact, _)| *fact).collect();
        if found != facts {
            failures.push(format!(
                "{name}: the fact says {found:?}, declared {facts:?}"
            ));
        }
        for ((key, answer), (_, runtime)) in keys.iter().zip(&found).zip(declared.iter()) {
            let mark = format!("s:{key}");
            let side = |marks: &dyn Fn(&Ran) -> Vec<&Vec<String>>| {
                let hits: Vec<bool> = runs
                    .iter()
                    .flat_map(|run| marks(run).into_iter().map(|list| list.contains(&mark)))
                    .collect();
                if hits.iter().all(|hit| *hit) {
                    "R"
                } else if hits.iter().any(|hit| *hit) {
                    "~"
                } else {
                    "-"
                }
            };
            // A real hydration only of markup the server rendered: none where its render threw.
            let client = side(&|run| {
                let mut lists = vec![&run.client, &run.hydrate];
                if run.ssr.iter().any(|mark| mark.starts_with("html:")) {
                    lists.push(&run.rehydrate);
                }
                lists
            });
            let server = side(&|run| vec![&run.server, &run.ssr]);
            let fields: Vec<&str> = answer.split(' ').collect();
            if (fields[1] == "P" && client != "R") || (fields[2] == "P" && server != "R") {
                failures.push(format!(
                    "{name} `{key}`: proven ({answer}) where it did not run everywhere: client {client} server {server}: {runs:?}"
                ));
            }
            let observed = format!("{client} {server}");
            if observed != *runtime {
                failures.push(format!(
                    "{name} `{key}`: ran {observed}, declared {runtime}: {runs:?}"
                ));
            }
            table.push(format!(
                "{name} `{key}` | fact client {} server {} | runtime client {client} server {server}",
                fields[1], fields[2]
            ));
        }
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The probe's source the facts read: [`HEADER`], the markers' flags, the body.
fn source(body: &str) -> (String, Vec<String>) {
    let mut body = body.to_owned();
    let mut keys: Vec<String> = Vec::new();
    let mut at = 0;
    while let Some(offset) = body[at..].find("S(") {
        let start = at + offset;
        let end = body[start..].find(')').unwrap() + start;
        let key = body[start + 2..end].to_owned();
        let marker = format!("(__s_{key} = 1)");
        body.replace_range(start..=end, &marker);
        at = start + marker.len();
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let flags: String = keys
        .iter()
        .map(|key| format!("let __s_{key} = 0;\n"))
        .collect();
    (format!("{HEADER}{flags}{body}"), keys)
}

/// The facts' answers at each marker of `source`, `key client server`.
fn answers(source: &str, fact: Fact) -> Vec<String> {
    struct Ask(Fact);
    impl Check for Ask {
        fn rule(&self) -> &'static str {
            "test/executes-runtime"
        }
        fn description(&self) -> &'static str {
            "the fact at each marker"
        }
        fn run(&self, cx: &mut CheckCx<'_, '_>) {
            let source = cx.source();
            let mut found = Vec::new();
            let mut at = 0;
            while let Some(offset) = source[at..].find("(__s_") {
                let start = at + offset;
                let end = source[start..].find(')').unwrap() + start + 1;
                let key = &source[start + 5..source[start..].find(' ').unwrap() + start];
                let span = Span::new(start as u32, end as u32);
                // A range asked instead of the marker: `/*<key*/ … /*>*/`, `/*{key*/ … /*}*/`.
                let range = |open: &str, close: &str| {
                    let open = format!("/*{open}{key}*/");
                    let from = source.find(&open)? + open.len();
                    let to = source[from..].find(close)? + from;
                    Some(Span::new(from as u32, to as u32))
                };
                let answer = |build: Build| -> &'static str {
                    let proven = match self.0 {
                        Fact::Executes => cx.executes(span, build) == Exec::Proven,
                        Fact::Anchors => match (range("<", "/*>*/"), range("{", "/*}*/")) {
                            (Some(range), _) => cx.executes(range, build) == Exec::Proven,
                            (None, Some(range)) => cx.created(range, build) == Exec::Proven,
                            (None, None) => cx.executes(span, build) == Exec::Proven,
                        },
                        Fact::Completes => cx.completion().is_some_and(|completion| {
                            cx.completes_oracle(build, |oracle, ask| {
                                oracle.completes(
                                    completion,
                                    Upto {
                                        function: FnId::MODULE,
                                        start: span.start,
                                        end: span.end,
                                    },
                                    &|_| None,
                                    ask,
                                ) == Completes::Completes
                            })
                        }),
                    };
                    if proven { "P" } else { "U" }
                };
                found.push(format!(
                    "{key} {} {}",
                    answer(Build::Client),
                    answer(Build::Server)
                ));
                at = end;
            }
            for message in found {
                cx.report(Span::new(0, 0), message, Vec::new());
            }
        }
    }
    let allocator = Allocator::default();
    let document = Document::new(source, "probe.tsx");
    let module = solid_syntax::parse(&allocator, &document).expect("a probe parses");
    let render = RenderConfig {
        generate: Known::Known(OutputMode::Dom),
        // A compile's own options: the marker and built-ins are attested (M4).
        static_marker: Known::Known(AnalysisOptions::default().static_marker.to_owned()),
        built_ins: Known::Known(AnalysisOptions::default().built_ins.to_vec()),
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
    static COMPLETES: Ask = Ask(Fact::Completes);
    static EXECUTES: Ask = Ask(Fact::Executes);
    static ANCHORED: Ask = Ask(Fact::Anchors);
    let probe: &'static Ask = match fact {
        Fact::Completes => &COMPLETES,
        Fact::Executes => &EXECUTES,
        Fact::Anchors => &ANCHORED,
    };
    solid_check::run(
        &module,
        &facts,
        None,
        &options,
        &[RuleSetting::new(probe, Severity::Warning)],
    )
    .into_iter()
    .map(|diagnostic| diagnostic.message)
    .collect()
}

const ENVIRONMENTS: [(&str, &str); 2] = [("production", "ours"), ("development", "ours+dev=true")];

/// Each build's markers that ran, per environment.
#[derive(Debug, Default)]
struct Ran {
    client: Vec<String>,
    hydrate: Vec<String>,
    server: Vec<String>,
    /// The SSR hydratable build's, and the DOM hydratable build's hydrating its markup (with
    /// `rehydrate` only).
    ssr: Vec<String>,
    rehydrate: Vec<String>,
    errors: Vec<String>,
}

fn run(probes: &[(String, String, Vec<String>)]) -> Vec<Ran> {
    run_with(probes, false)
}

/// The footers a run appends to each build: the client builds', the server build's, and with
/// a real hydration the SSR hydratable build's and its hydration's.
struct Footers {
    client: &'static str,
    server: &'static str,
    ssr: &'static str,
    rehydrate: &'static str,
}

const FOOTERS: Footers = Footers {
    client: FOOTER,
    server: FOOTER,
    ssr: SSR_FOOTER,
    rehydrate: REHYDRATE_FOOTER,
};

/// [`run`], with `rehydrate` a real hydration too: the SSR hydratable build renders `App` to a
/// string, and the DOM hydratable build hydrates it.
fn run_with(probes: &[(String, String, Vec<String>)], rehydrate: bool) -> Vec<Ran> {
    run_footers(probes, rehydrate, &FOOTERS)
}

/// [`run_with`], each build given its footer from `footers` (`@RESET@` clears the markers).
fn run_footers(
    probes: &[(String, String, Vec<String>)],
    rehydrate: bool,
    footers: &Footers,
) -> Vec<Ran> {
    let mut input: Vec<serde_json::Value> = Vec::new();
    for (name, source, keys) in probes {
        let marks: String = keys
            .iter()
            .map(|key| format!("if (__s_{key}) m(\"s:{key}\"); "))
            .collect();
        let reset: String = keys.iter().map(|key| format!("__s_{key} = 0; ")).collect();
        let fill = |footer: &str| footer.replace("@MARKS@", &marks).replace("@RESET@", &reset);
        for (env, side) in ENVIRONMENTS {
            let backend = Backend::parse(side).unwrap();
            let compile_with =
                |mode: Mode, footer: &str| match backend.compile(name, "probe.tsx", source, mode) {
                    Ok(code) => format!("{code}{}", fill(footer)),
                    Err(error) => panic!("{name}: compile: {error}"),
                };
            let mut case = serde_json::json!({
                "key": name,
                "env": env,
                "client": compile_with(Mode::Dom, footers.client),
                "hydrate": compile_with(Mode::DomHydratable, footers.client),
                "server": compile_with(Mode::Ssr, footers.server),
            });
            if rehydrate {
                case["ssr"] = compile_with(Mode::SsrHydratable, footers.ssr).into();
                case["rehydrate"] = compile_with(Mode::DomHydratable, footers.rehydrate).into();
            }
            input.push(case);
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
            ssr: strings(result, "ssr"),
            rehydrate: strings(result, "rehydrate"),
            errors: strings(result, "errors"),
        })
        .collect()
}

/// Runs `probes` under `fact`: every declared answer holds, and every `P` ran in its build.
fn check(probes: &[Probe], fact: Fact) {
    let prepared: Vec<(String, String, Vec<String>)> = probes
        .iter()
        .map(|(name, body, _)| {
            let (source, keys) = source(body);
            ((*name).to_owned(), source, keys)
        })
        .collect();
    let ran = run(&prepared);
    let mut failures = Vec::new();
    let mut table = Vec::new();
    let mut proven = 0;
    for (index, ((name, _, declared), (_, source, keys))) in
        probes.iter().zip(&prepared).enumerate()
    {
        let runs = &ran[index * ENVIRONMENTS.len()..(index + 1) * ENVIRONMENTS.len()];
        for run in runs {
            if run
                .errors
                .iter()
                .any(|error| error.starts_with("bundle") || error.contains("compile:"))
            {
                failures.push(format!("{name}: {:?}", run.errors));
            }
        }
        let found = answers(source, fact);
        if found != *declared {
            failures.push(format!(
                "{name}: the fact says {found:?}, declared {declared:?}"
            ));
        }
        for (key, answer) in keys.iter().zip(&found) {
            let mark = format!("s:{key}");
            let hit = |marks: &[String]| marks.contains(&mark);
            let client = runs.iter().all(|run| hit(&run.client) && hit(&run.hydrate));
            let server = runs.iter().all(|run| hit(&run.server));
            let fields: Vec<&str> = answer.split(' ').collect();
            let (client_fact, server_fact) = (fields[1] == "P", fields[2] == "P");
            proven += usize::from(client_fact) + usize::from(server_fact);
            if client_fact && !client {
                failures.push(format!(
                    "{name} `{key}`: proven in the client build, which did not run it: {:?}",
                    runs.iter()
                        .map(|run| (&run.client, &run.hydrate, &run.errors))
                        .collect::<Vec<_>>()
                ));
            }
            if server_fact && !server {
                failures.push(format!(
                    "{name} `{key}`: proven in the server build, which did not run it: {:?}",
                    runs.iter()
                        .map(|run| (&run.server, &run.errors))
                        .collect::<Vec<_>>()
                ));
            }
            table.push(format!(
                "{name} `{key}` | client {} server {} | runtime client {} server {}",
                fields[1],
                fields[2],
                if client { "ran" } else { "-" },
                if server { "ran" } else { "-" },
            ));
        }
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(proven >= 10, "{proven} proven answers");
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn completes_holds_at_runtime() {
    check(COMPLETES, Fact::Completes);
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn executes_holds_at_runtime() {
    check(EXECUTES, Fact::Executes);
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn anchors_hold_at_runtime() {
    check_anchors();
}

// ---- Fact M6, piece P3a: a props-blind local component's tag completes --------------------

/// What a P3a probe's `Child` does at runtime, in every build (client, hydratable, a real
/// hydration of the SSR hydratable build's markup, the server's two requests; production and
/// development).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tag {
    /// Runs in every build, at each render: the fact must prove it.
    Live,
    /// Runs in none: the earlier tag (or its props) throws. The fact must not prove it (the
    /// decline's twin witness).
    Dead,
    /// The fact declines; the runtime is not claimed (it may run: a recall loss).
    Any,
    /// Proven in the client builds only (`a P U`): runs there at each render; the server's is
    /// not claimed (fact M6, P3b: an effect's compute the server runs, which throws there; a
    /// getter's closure over a binding `hoistProps` may pass at the tag, which this compiler
    /// keeps out when declared after the tag).
    Client,
}

/// The renders of a P3a probe: `App` twice in each build (the server's two requests, each a
/// `renderToString`), the markers logged per render; a real hydration once.
const TAG_CLIENT: &str = "\nimport { createComponent as __cc, createRoot as __cr, flush as __fl } from \"solid-js\";\ntry { for (let __i = 0; __i < 2; __i++) { @RESET@ try { __cr(() => __cc(App, {})); __fl(); } catch (__e) {} @MARKS@ } } finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)); }\n";
const TAG_SERVER: &str = "\nimport { createComponent as __cc } from \"solid-js\";\nimport { renderToString as __rts } from \"@solidjs/web\";\ntry { for (let __i = 0; __i < 2; __i++) { @RESET@ try { __rts(() => __cc(App, {})); } catch (__e) {} @MARKS@ } } finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)); }\n";
const TAG_SSR: &str = "\nimport { createComponent as __cc } from \"solid-js\";\nimport { renderToString as __rts } from \"@solidjs/web\";\nlet __html = \"\";\ntry { __html = __rts(() => __cc(App, {})); } catch (__e) {}\nm(\"html:\" + __html); @MARKS@\n";
const TAG_REHYDRATE: &str = "\nimport { createComponent as __cc, flush as __fl } from \"solid-js\";\nimport { hydrate as __hy } from \"@solidjs/web\";\ntry { __hy(() => __cc(App, {}), document.getElementById(\"root\")); __fl(); } catch (__e) {} @MARKS@\n";

/// The probes' shared head: a props-blind `Ok`, the marked `Child`, and throwing helpers.
const TAG_HEAD: &str = "function Ok() { return <i />; }\nfunction Child() { S(a); return null; }\nfunction boom() { throw new Error(\"boom\"); }\nfunction Boom() { throw new Error(\"Boom\"); }\n";

/// (name, `App` and its helpers, what `Child` does): the design's twin probes beside the
/// positive controls.
const TAGS: &[(&str, &str, Tag)] = &[
    (
        "<Boom/><Child/>",
        "export function App() { return <div><Boom /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "<Ok/><Child/>",
        "export function App() { return <div><Ok /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "a fragment",
        "export function App() { return <><Ok /><Child /></>; }",
        Tag::Live,
    ),
    (
        "a fragment after a throwing one",
        "export function App() { return <><Boom /><Ok /><Child /></>; }",
        Tag::Dead,
    ),
    (
        "an array",
        "export function App() { return [<Ok />, <Child />]; }",
        Tag::Live,
    ),
    (
        "its getters never run",
        "export function App() { return <div><Ok x={null.x}>{null.y}</Ok><Child /></div>; }",
        Tag::Live,
    ),
    (
        "an unread parameter",
        "function Quiet(props) { return null; }\nexport function App() { return <div><Quiet x={boom()} /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "reading the throwing prop",
        "function Reads(props) { return props.x; }\nexport function App() { return <div><Reads x={null.x} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "a destructured parameter's getter throws",
        "function Reads({ x }) { return null; }\nexport function App() { return <div><Reads x={null.x} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "reading a throwing child",
        "function Reads(props) { return props.children; }\nexport function App() { return <div><Reads>{null.x}</Reads><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "reading arguments",
        "function Reads() { return arguments[0].x.y; }\nexport function App() { return <div><Reads x={null} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "a static-marked prop throws at the tag",
        "export function App() { return <div><Ok x={/*@static*/ boom()} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "a spread of a throwing member (read lazily)",
        "export function App() { return <div><Ok {...null.x} /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "an empty spread",
        "export function App() { return <div><Ok {...{}} /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "a reassigned binding",
        "let C = Ok;\nC = Boom;\nexport function App() { return <div><C /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "an async component",
        "async function Later() { return null; }\nexport function App() { return <div><Later /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "a generator component",
        "function* Gen() { yield null.x; }\nexport function App() { return <div><Gen /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "returning a function the insert calls",
        "function Fn() { return () => null.x; }\nexport function App() { return <div><Fn /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "returning an object escape converts",
        "function Obj() { return { toString() { throw new Error(\"s\"); } }; }\nexport function App() { return <div><Obj /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "frozen (development's createComponent assigns to it)",
        "Object.freeze(Ok);\nexport function App() { return <div><Ok /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "an exported component",
        "export function Shown() { return <i />; }\nexport function App() { return <div><Shown /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "returning a proven component",
        "function Outer() { return <Ok />; }\nexport function App() { return <div><Outer /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "returning a throwing component",
        "function Outer() { return <Boom />; }\nexport function App() { return <div><Outer /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "a primitive and literal markup",
        "function Label() { return \"t\"; }\nfunction Static() { return <b title=\"t\">x</b>; }\nexport function App() { return <div><Label /><Static /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "a later native part (every build runs the tags first)",
        "export function App() { return <section><Ok /><Child /><b title={null.x} /></section>; }",
        Tag::Live,
    ),
    // ---- Fact M6, piece P3b: a component reading its props (`R` reads `props.x`) ----
    (
        "P3b: a static prop, read",
        "function R(props) { props.x; return null; }\nexport function App() { return <div><R x={1} /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: an absent prop, read",
        "function R(props) { props.x; return null; }\nexport function App() { return <div><R /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: a getter calling a proven function, read",
        "function one() { return 1; }\nfunction R(props) { props.x; return null; }\nexport function App() { return <div><R x={one()} /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: a throwing getter never read, beside a read one",
        "function R(props) { props.x; return null; }\nexport function App() { return <div><R x={1} y={null.x} /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: a string and a boolean, read",
        "function Str(props) { props.x; props.y; return null; }\nexport function App() { return <div><Str x=\"s\" y /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: a destructured parameter's getters, at entry",
        "function one() { return 1; }\nfunction D({ x, y }) { return null; }\nexport function App() { return <div><D x={one()} /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: a read in a memo (it catches)",
        "function M(props) { createMemo(() => props.x); return null; }\nexport function App() { return <div><M x={null.x} /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: a read in a nested function never called",
        "function N(props) { const later = () => props.x; return null; }\nexport function App() { return <div><N x={null.x} /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: a read after a return (dead code)",
        "function L(props) { return null; props.x; }\nexport function App() { return <div><L x={null.x} /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: two tags of one component",
        "function one() { return 1; }\nfunction R(props) { props.x; return null; }\nexport function App() { return <div><R x={one()} /><R /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: children read where the tag has none",
        "function K(props) { props.children; return null; }\nexport function App() { return <div><K /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: a getter calling a throwing function, read",
        "function R(props) { props.x; return null; }\nexport function App() { return <div><R x={boom()} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: a getter reading a binding in its temporal dead zone",
        "function R(props) { props.x; return null; }\nexport function App() { const view = <div><R x={late.y} /><Child /></div>; let late = {}; return view; }",
        Tag::Dead,
    ),
    (
        "P3b: a static-marked prop throws at the tag",
        "function R(props) { return null; }\nexport function App() { return <div><R x={/*@static*/ boom()} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: the second of two tags throws",
        "function R(props) { props.x; return null; }\nexport function App() { return <div><R x={1} /><R x={boom()} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: a getter's closure over a later binding (the server's declined: hoistProps may pass it)",
        "function take(f) { return 1; }\nfunction R(props) { props.x; return null; }\nexport function App() { const view = <div><R x={take(() => late)} /><Child /></div>; let late = 1; return view; }",
        Tag::Client,
    ),
    (
        "P3b: a read in an effect's compute (the server runs it)",
        "function E(props) { createEffect(() => props.x, () => {}); return null; }\nexport function App() { return <div><E x={null.x} /><Child /></div>; }",
        Tag::Client,
    ),
    (
        "P3b: a read in a nested function called",
        "function N(props) { const now = () => props.x; now(); return null; }\nexport function App() { return <div><N x={null.x} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: a read after a conditional return",
        "function one() { return 1; }\nfunction L(props) { if (one()) return null; props.x; return null; }\nexport function App() { return <div><L x={null.x} /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "P3b: children read where the tag throws in them",
        "function K(props) { props.children; return null; }\nexport function App() { return <div><K>{null.x}</K><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: a ref read (the method the compiler writes)",
        "function F(props) { props.ref; return null; }\nexport function App() { return <div><F ref={() => {}} /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: a key passed twice, the last throwing",
        "function R(props) { props.x; return null; }\nexport function App() { return <div><R x={1} x={null.x} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: a namespaced attribute beside a read one",
        "function R(props) { props.x; return null; }\nexport function App() { return <div><R a:b=\"1\" x={1} /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: a __proto__ attribute (this compiler writes it as a computed key: an own prop)",
        "function R(props) { props.x; return null; }\nexport function App() { return <div><R __proto__={{ get x() { throw new Error(\"p\"); } }} /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "P3b: a spread whose getter is read (mergeProps)",
        "function R(props) { props.x; return null; }\nexport function App() { return <div><R {...{ get x() { throw new Error(\"s\"); } }} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: a default in a destructured parameter runs",
        "function D({ x = boom() }) { return null; }\nexport function App() { return <div><D /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: a destructured parameter's default never runs",
        "function D({ x } = boom()) { return null; }\nexport function App() { return <div><D x={1} /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "P3b: a rest property copies every getter",
        "function D({ x, ...rest }) { return null; }\nexport function App() { return <div><D x={1} y={null.x} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: props reassigned, then read",
        "function W(props) { props = { get x() { throw new Error(\"w\"); } }; props.x; return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: a getter-only prop written (the harness evaluates sloppy code)",
        "function one() { return 1; }\nfunction W(props) { props.x = 2; return null; }\nexport function App() { return <div><W x={one()} /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "P3b: a prop deleted",
        "function W(props) { props.x; delete props.y; return null; }\nexport function App() { return <div><W x={1} y={2} /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "P3b: props enumerated",
        "function W(props) { props.x; Object.keys(props); return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "P3b: props aliased, then read",
        "function W(props) { const p = props; p.x; return null; }\nexport function App() { return <div><W x={null.x} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: props passed on to a reader",
        "function pass(p) { p.x; return null; }\nfunction W(props) { pass(props); return null; }\nexport function App() { return <div><W x={null.x} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: an optional read",
        "function W(props) { props?.x; return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        Tag::Any,
    ),
    (
        "P3b: arguments read",
        "function W(props) { arguments[0].x; return null; }\nexport function App() { return <div><W x={null.x} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: a second parameter read",
        "function W(props, other) { other.x; return null; }\nexport function App() { return <div><W x={1} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: a forwarded prop (the holder's own props, read in the getter)",
        "function R(props) { props.x; return null; }\nfunction Outer(props) { return <R x={props.y} />; }\nexport function App() { return <div><Outer y={null.x} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: a nested component reading its parent's props",
        "function Outer(props) { function Inner(p) { p.y; props.x; return null; } return <Inner />; }\nexport function App() { return <div><Outer x={null.x} /><Child /></div>; }",
        Tag::Dead,
    ),
    (
        "P3b: a key passed twice, both safe",
        "function R(props) { props.x; return null; }\nexport function App() { return <div><R x={1} x={2} /><Child /></div>; }",
        Tag::Live,
    ),
    (
        "P3b: returning a prop",
        "function V(props) { return props.x; }\nexport function App() { return <div><V x={1} /><Child /></div>; }",
        Tag::Any,
    ),
];

/// Fact M6, piece P3a (`Hazard::Component`): wherever `executes` proves `Child` runs past an
/// earlier sibling tag, it runs in every build at each render; each declined twin that throws
/// never runs it (the decline is needed).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn component_tags_hold_at_runtime() {
    let prepared: Vec<(String, String, Vec<String>)> = TAGS
        .iter()
        .map(|(name, app, _)| {
            let (source, keys) = source(&format!("{TAG_HEAD}{app}"));
            ((*name).to_owned(), source, keys)
        })
        .collect();
    let footers = Footers {
        client: TAG_CLIENT,
        server: TAG_SERVER,
        ssr: TAG_SSR,
        rehydrate: TAG_REHYDRATE,
    };
    let ran = run_footers(&prepared, true, &footers);
    let mut failures = Vec::new();
    let mut table = Vec::new();
    let mut seen = [0usize; 4];
    for (index, ((name, _, tag), (_, source, _))) in TAGS.iter().zip(&prepared).enumerate() {
        let runs = &ran[index * ENVIRONMENTS.len()..(index + 1) * ENVIRONMENTS.len()];
        let count = |marks: &[String]| marks.iter().filter(|mark| *mark == "s:a").count();
        // Two renders each in the client builds and on the server, one in the hydration.
        let mut counts = Vec::new();
        for run in runs {
            if run
                .errors
                .iter()
                .any(|error| error.starts_with("bundle") || error.contains("compile:"))
            {
                failures.push(format!("{name}: {:?}", run.errors));
            }
            counts.push([
                count(&run.client),
                count(&run.hydrate),
                count(&run.server),
                count(&run.rehydrate),
            ]);
        }
        let all = counts
            .iter()
            .all(|[c, h, s, r]| *c == 2 && *h == 2 && *s == 2 && *r == 1);
        let none = counts
            .iter()
            .all(|counts| counts.iter().all(|count| *count == 0));
        let found = answers(source, Fact::Executes);
        let proven = found == ["a P P"];
        match tag {
            Tag::Live if !proven => failures.push(format!("{name}: live, the fact says {found:?}")),
            Tag::Dead | Tag::Any if found != ["a U U"] => {
                failures.push(format!("{name}: the fact says {found:?}, declared {tag:?}"));
            }
            Tag::Client if found != ["a P U"] => {
                failures.push(format!(
                    "{name}: the fact says {found:?}, declared client only"
                ));
            }
            _ => {}
        }
        // Proven in the client builds alone: run there at each render.
        if found == ["a P U"] && !counts.iter().all(|[c, h, _, _]| *c == 2 && *h == 2) {
            failures.push(format!(
                "{name}: proven in the client only, ran {counts:?}: {:?}",
                runs.iter().map(|run| &run.errors).collect::<Vec<_>>()
            ));
        }
        if proven && !all {
            failures.push(format!(
                "{name}: proven, ran {counts:?}: {:?}",
                runs.iter().map(|run| &run.errors).collect::<Vec<_>>()
            ));
        }
        if *tag == Tag::Dead && !none {
            failures.push(format!("{name}: declared dead, ran {counts:?}"));
        }
        seen[*tag as usize] += 1;
        table.push(format!(
            "{name} | {tag:?} | {found:?} | client, hydrate, server, rehydrate per env {counts:?}"
        ));
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(seen, [22, 26, 16, 2], "{seen:?}");
}

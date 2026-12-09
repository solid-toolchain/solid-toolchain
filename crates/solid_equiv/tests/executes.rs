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
use solid_semantic::executes::{Entries, Exec};
use solid_semantic::host::{Build, Host, Known, OutputMode, RenderConfig};

const HEADER: &str = "import { createSignal, createStore, createMemo, createEffect, createRenderEffect, createRoot, onSettled, Show, For } from \"solid-js\";\nimport * as solid from \"solid-js\";\nimport { isServer } from \"@solidjs/web\";\n";

/// After the compiled probe: render `App` when the probe defines one, flush, log the markers
/// (`@MARKS@`) once one more task has run.
const FOOTER: &str = "\nimport { createComponent as __cc, createRoot as __cr, flush as __fl } from \"solid-js\";\ntry { if (typeof App === \"function\") { __cr(() => __cc(App, {})); __fl(); } } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// [`FOOTER`] for the SSR hydratable build: `App` rendered to a string (`html:` and the
/// markup, `modes.cjs`'s real hydration), which the DOM hydratable build then hydrates.
const SSR_FOOTER: &str = "\nimport { createComponent as __cc } from \"solid-js\";\nimport { renderToString as __rts } from \"@solidjs/web\";\ntry { if (typeof App === \"function\") m(\"html:\" + __rts(() => __cc(App, {}))); } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// [`FOOTER`] for the hydration of [`SSR_FOOTER`]'s markup in `#root`.
const REHYDRATE_FOOTER: &str = "\nimport { createComponent as __cc, flush as __fl } from \"solid-js\";\nimport { hydrate as __hy } from \"@solidjs/web\";\ntry { if (typeof App === \"function\") { __hy(() => __cc(App, {}), document.getElementById(\"root\")); __fl(); } } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// Ruling Mount: [`FOOTER`] for the client builds, reading `App`'s value as an importer that
/// renders it does (`render` into the body: `insert` reads it).
const READ_FOOTER: &str = "\nimport { createComponent as __cc, flush as __fl } from \"solid-js\";\nimport { render as __rd } from \"@solidjs/web\";\ntry { if (typeof App === \"function\") { __rd(() => __cc(App, {}), document.body); __fl(); } } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// Ruling Mount: [`FOOTER`] for the server build, rendering `App` to a string
/// (`resolveSSRNode` reads its value).
const READ_SERVER_FOOTER: &str = "\nimport { createComponent as __cc } from \"solid-js\";\nimport { renderToString as __rts } from \"@solidjs/web\";\ntry { if (typeof App === \"function\") __rts(() => __cc(App, {})); } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// Ruling Mount's residual, every build: a parent that reads `App`'s element from its
/// `children` and drops it.
const PEEK_FOOTER: &str = "\nimport { createComponent as __cc, createRoot as __cr, flush as __fl } from \"solid-js\";\ntry { if (typeof App === \"function\") { __cr(() => __cc((p) => { p.children; return null; }, { get children() { return __cc(App, {}); } })); __fl(); } } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// Ruling Mount's residual, the client builds: `App` rendered under `Errored` beside a later
/// sibling that throws (the array is never read).
const ERRORED_FOOTER: &str = "\nimport { createComponent as __cc, flush as __fl, Errored as __Er } from \"solid-js\";\nimport { render as __rd } from \"@solidjs/web\";\ntry { if (typeof App === \"function\") { __rd(() => __cc(__Er, { fallback: \"e\", get children() { return [__cc(App, {}), __cc(() => { throw new Error(\"b\"); }, {})]; } }), document.body); __fl(); } } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// [`ERRORED_FOOTER`] for the server build.
const ERRORED_SERVER_FOOTER: &str = "\nimport { createComponent as __cc, Errored as __Er } from \"solid-js\";\nimport { renderToString as __rts } from \"@solidjs/web\";\ntry { if (typeof App === \"function\") __rts(() => __cc(__Er, { fallback: \"e\", get children() { return [__cc(App, {}), __cc(() => { throw new Error(\"b\"); }, {})]; } })); } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// Ruling Mount, the client builds: `App` behind an importer's `lazy`, rendered by `render`;
/// the marks read after the module resolves and one more flush.
const LAZY_FOOTER: &str = "\nimport { createComponent as __cc, flush as __fl, lazy as __lz } from \"solid-js\";\nimport { render as __rd } from \"@solidjs/web\";\ntry { if (typeof App === \"function\") { const __L = __lz(() => Promise.resolve({ default: App })); __rd(() => __cc(__L, {}), document.body); __fl(); } } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { __fl(); return new Promise((resolve) => setTimeout(resolve, 0)); }).then(() => { @MARKS@ }); }\n";

/// How a run renders `App`: the client builds' footer, the server build's, and whether the SSR
/// hydratable build's markup is hydrated too (which reads `App`'s value), with that SSR
/// build's footer and its hydration's (`@RESET@` clears the markers).
#[derive(Clone, Copy)]
struct Footers {
    client: &'static str,
    server: &'static str,
    ssr: &'static str,
    rehydrate: &'static str,
    hydrates: bool,
    /// Ruling L+: the host attests Vite (`RenderConfig::vite_env`), and each build is bundled
    /// as an ES module (top-level `await` allowed) run as an `async` function's body.
    vite: bool,
    /// Each build bundled as an ES module run as an `async` function's body (a top-level
    /// `await`), marking `loaded` once the module's body completed.
    esm: bool,
}

/// `App` created in a root and its value dropped, as ever.
const DROP: Footers = Footers {
    client: FOOTER,
    server: FOOTER,
    ssr: SSR_FOOTER,
    rehydrate: REHYDRATE_FOOTER,
    hydrates: false,
    vite: false,
    esm: false,
};

/// [`DROP`], and a real hydration ([`check_anchored`]).
const DROP_REHYDRATE: Footers = Footers {
    hydrates: true,
    ..DROP
};

/// `App` rendered by `render`, `renderToString` and a real hydration: its value read.
const READ: Footers = Footers {
    client: READ_FOOTER,
    server: READ_SERVER_FOOTER,
    hydrates: true,
    ..DROP
};

/// The question a probe asks at its markers.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fact {
    /// `completes` over the module's own code up to the marker.
    Completes,
    /// `executes` at the marker.
    Executes,
    /// [`Fact::Executes`], or `created` at a key's `/*{key*/ … /*}*/` range.
    Anchors,
    /// `executes` at the marker with ruling Mount opted in (`Entries::mount`).
    Mounted,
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
    // S1: a seed that is no function (the global `undefined` too) and `{ ownedWrite }` options
    // of a primitive literal: Solid 2.0.4 stores what it reads of them, and the server build
    // reads none for such a seed.
    (
        "S1 createSignal(undefined | literal, { ownedWrite }), createSignal(), createSignal(undefined)",
        "const [a1, b1] = createSignal<number>(undefined, { ownedWrite: true }); createSignal<string>(); createSignal(0, { ownedWrite: true }); createSignal(undefined); createSignal(\"x\", { \"ownedWrite\": false }); createSignal(null, {}); createSignal(1, { ownedWrite: 0 } as const); S(a);",
        &["a P P"],
    ),
    (
        "S1 twin: an ownedWrite getter",
        "createSignal(undefined, { get ownedWrite() { throw new Error(\"g\"); } }); S(a);",
        &["a U U"],
    ),
    (
        "S1 twin: options spread from an object with a getter",
        "const o = { get ownedWrite() { throw new Error(\"g\"); } };\ncreateSignal(undefined, { ...o }); S(a);",
        &["a U U"],
    ),
    // (One probe per key where a later step throws: the harness logs a module's markers only
    // once the module completes.)
    (
        "S1 twin: options from a binding",
        "const opts = { get equals() { throw new Error(\"g\"); } };\ncreateSignal(undefined, opts); S(a);",
        &["a U U"],
    ),
    (
        "S1 twin: ownedWrite from a binding (completes at runtime: refused, values are literals only)",
        "const w = true;\ncreateSignal(undefined, { ownedWrite: w }); S(a);",
        &["a U U"],
    ),
    (
        "S1 twin: options whose __proto__ holds a getter",
        "createSignal(0, { __proto__: { get equals() { throw new Error(\"g\"); } }, ownedWrite: true }); S(a);",
        &["a U U"],
    ),
    (
        "S1 twin: another option (equals, name)",
        "createSignal(0, { ownedWrite: true, equals: false }); S(a); createSignal(0, { name: \"n\" }); S(b);",
        &["a U U", "b U U"],
    ),
    (
        "S1 twin: a shadowed undefined",
        "(() => { var undefined = () => 1; createSignal(undefined, { ownedWrite: true }); })(); S(a);",
        &["a U U"],
    ),
    (
        "S1 twin: a shadowed createSignal",
        "((createSignal) => { createSignal(undefined, { ownedWrite: true }); })(() => { throw new Error(\"c\"); }); S(a);",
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
        "one-argument createEffect: the client throws (MISSING_EFFECT_FN), the server runs it",
        "createEffect(() => 1); S(a);",
        &["a U P"],
    ),
    (
        "one-argument createEffect whose compute throws: rethrown by the server",
        "createEffect(() => { throw new Error(\"effect\"); }); S(a);",
        &["a U U"],
    ),
    (
        "one-argument createEffect whose default parameter throws: the server calls fn(undefined)",
        "createEffect((x = null.y) => 1); S(a);",
        &["a U U"],
    ),
    (
        "one-argument createEffect whose destructured parameter throws on undefined",
        "createEffect(({ b }) => 1); S(a);",
        &["a U U"],
    ),
    (
        "one-argument createEffect given a binding, a generator or a spread",
        "const f = () => 1;\ncreateEffect(f); createEffect(function* () {}); createEffect(...[() => 1]); S(a);",
        &["a U U"],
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
    // The client runs a render effect's apply half at creation as an effect callback:
    // development throws on a cleanup that is neither `undefined` nor a function, and on a
    // primitive created there. The server build runs it as a plain call.
    (
        "createRenderEffect whose apply half returns a number",
        "createRenderEffect(() => 1, () => 1); S(a);",
        &["a U P"],
    ),
    (
        "createRenderEffect whose apply half creates a memo",
        "createRenderEffect(() => 1, () => { createMemo(() => 1); }); S(a);",
        &["a U P"],
    ),
    (
        "createRenderEffect whose apply half returns a function",
        "createRenderEffect(() => 1, () => () => {}); S(a);",
        &["a P P"],
    ),
    // M14 P3: `onSettled(fn)`, `fn` a function literal in place and nothing else.
    (
        "onSettled(fn) completes",
        "onSettled(() => {}); S(a);",
        &["a P P"],
    ),
    (
        "onSettled given a binding, or a second argument",
        "const cb = () => {}; onSettled(cb); S(a); onSettled(() => {}, 1); S(b);",
        &["a U U", "b U U"],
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
        "queueMicrotask's callback (F1-Q: entered from the event loop, client build)",
        "export function App() { queueMicrotask(() => { S(a); }); return <p />; }",
        &["a P U"],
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
    // F1-D: a direct call or an IIFE of a plain module function, from a site that runs, invokes
    // it (and what it calls so, transitively). Each beside a twin a token or two apart where the
    // call is not proven to run, or is no direct call.
    (
        "F1-D a helper a component calls",
        "function helper() { S(a); }\nexport function App() { helper(); return <p />; }",
        &["a P P"],
    ),
    (
        "F1-D twin: a helper called under a data condition",
        "function helper() { S(a); }\nexport function App(props) { if (props.x) helper(); return <p />; }",
        &["a U U"],
    ),
    (
        "F1-D a const arrow helper, declared after the component",
        "export function App() { helper(); return <p />; }\nconst helper = () => { S(a); };",
        &["a P P"],
    ),
    (
        "F1-D an IIFE in a component",
        "export function App() { (function () { S(a); })(); return <p />; }",
        &["a P P"],
    ),
    // The module's IIFE writes a module binding, which a called function's proof does not
    // vouch for: the module's load, and so the exported component's render, is not proven.
    (
        "F1-D an IIFE in the module body",
        "(() => { S(m); })();\nexport function App() { S(a); return <p />; }",
        &["m P P", "a U U"],
    ),
    (
        "F1-D twin: an IIFE short-circuited",
        "export function App(props) { props.x && (() => { S(a); })(); return <p />; }",
        &["a U U"],
    ),
    (
        "F1-D transitively, from the module body",
        "function inner() { S(b); }\nfunction outer() { S(a); inner(); }\nouter();",
        &["b P P", "a P P"],
    ),
    (
        "F1-D twin: transitively, from a function never called",
        "function inner() { S(b); }\nfunction outer() { S(a); inner(); }\nfunction never() { outer(); }",
        &["b U U", "a U U"],
    ),
    (
        "F1-D a call after a call that returns",
        "function ok() { return 1; }\nfunction h() { S(a); }\nexport function App() { try { ok(); h(); } catch {} return <p />; }",
        &["a P P"],
    ),
    (
        "F1-D twin: a call after a call that throws",
        "function bad() { throw new Error(\"bad\"); }\nfunction h() { S(a); }\nexport function App() { try { bad(); h(); } catch {} return <p />; }",
        &["a U U"],
    ),
    (
        "F1-D the callee runs even where it throws after the marker",
        "function h() { S(a); throw new Error(\"h\"); }\nexport function App() { try { h(); } catch {} return <p />; }",
        &["a P P"],
    ),
    (
        "F1-D twin: an argument that throws before the call",
        "function bad() { throw new Error(\"bad\"); }\nfunction h(x) { S(a); }\nexport function App() { try { h(bad()); } catch {} return <p />; }",
        &["a U U"],
    ),
    (
        "F1-D a const helper called after its declarator in a component",
        "export function App() { const h = () => { S(a); }; h(); return <p />; }",
        &["a P P"],
    ),
    (
        "F1-D twin: a const helper called in its temporal dead zone",
        "export function App() { try { h(); } catch {} const h = () => { S(a); }; return <p />; }",
        &["a U U"],
    ),
    (
        "F1-D twin: a var helper called before its declarator",
        "export function App() { try { h(); } catch {} var h = () => { S(a); }; return <p />; }",
        &["a U U"],
    ),
    (
        "F1-D twin: a helper reassigned before the call",
        "let h = () => { S(a); };\nh = () => {};\nexport function App() { h(); return <p />; }",
        &["a U U"],
    ),
    (
        "F1-D twin: a shadowing local called instead",
        "function h() { S(a); }\nexport function App() { const h = () => {}; h(); return <p />; }",
        &["a U U"],
    ),
    (
        "F1-D twins: optional call, new, a tagged template, call (no claim: not direct calls)",
        "function h() { S(a); }\nfunction n() { S(b); }\nfunction t() { S(c); }\nfunction k() { S(d); }\nexport function App() { h?.(); new n(); t`x`; k.call(null); return <p />; }",
        &["a U U", "b U U", "c U U", "d U U"],
    ),
    (
        "F1-D twin: an async helper runs only up to its first await",
        "async function h() { await 0; S(a); }\nexport function App() { h(); return <p />; }",
        &["a U U"],
    ),
    (
        "F1-D twin: a generator helper, called, runs nothing",
        "function* h() { S(a); }\nexport function App() { h(); return <p />; }",
        &["a U U"],
    ),
    (
        "F1-D recursion ends",
        "let n = 0;\nfunction r() { S(a); if (n++ < 2) r(); }\nexport function App() { r(); return <p />; }",
        &["a P P"],
    ),
    (
        "F1-D from a memo's compute function",
        "function h() { S(a); }\nexport function App() { createMemo(() => { h(); return 1; }); return <p />; }",
        &["a P P"],
    ),
    (
        "F1-D under isServer",
        "function s() { S(s); }\nfunction c() { S(c); }\nexport function App() { if (isServer) s(); else c(); return <p />; }",
        &["s U P", "c P U"],
    ),
    (
        "F1-D twin: from an event handler never fired",
        "function h() { S(a); }\nexport function App() { return <button onClick={() => h()} />; }",
        &["a U U"],
    ),
    (
        "F1-D twin: from an exported function nobody calls",
        "function h() { S(a); }\nexport function util() { h(); }\nexport function App() { return <p />; }",
        &["a U U"],
    ),
    (
        "F1-D a component-shaped function called directly",
        "function Row() { S(a); return <i />; }\nexport function App() { Row(); return <p />; }",
        &["a U U"],
    ),
    (
        "S1 past createSignal(undefined, { ownedWrite: true }) in a component",
        "export function App() { const [value, setValue] = createSignal<string>(undefined, { ownedWrite: true }); S(a); return <p>{value()}</p>; }",
        &["a P P"],
    ),
    (
        "S1 twin: past createSignal(undefined, options) with options a parameter",
        "function Field(props) { const [value] = createSignal(undefined, props.options); S(a); return <p />; }\nexport function App() { return <Field options={{ get ownedWrite() { throw new Error(\"g\"); } }} />; }",
        &["a U U"],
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
        "a loop's first iteration: a `for … of` over an array literal",
        "export function App() { for (const x of [1]) { S(a); } return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "a loop's first iteration: a counted `for`",
        "export function App() { for (let i = 0; i < 2; i++) { S(a); } return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "a loop's first iteration: a truthy test",
        "export function App() { while (true) { S(a); break; } return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "a loop's first iteration: `do … while`",
        "export function App() { do { S(a); } while (false); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "a loop's first iteration twin: may run zero times",
        "export function App() { for (const x of []) { S(a); } for (let i = 0; i < 0; i++) { S(b); } return <p />; }",
        &[("a U U", "- -"), ("b U U", "- -")],
    ),
    (
        "store writes in the module body complete in the client build (the trap returns `true`, development warning first); `ownedWrite` in a plain store's options is never read",
        "const [s] = createStore({ a: 0, b: 1 });\ns.a = 1;\ndelete s.b;\ns[\"a\"] = 2;\nconst [u, setU] = createStore({ a: 0 }, { ownedWrite: true });\nS(a);\nexport function App() { return <p />; }",
        &[("a P U", "R R")],
    ),
    (
        "store writes twin: deleting an array store's `length` throws (the proxy's invariant)",
        "const [l] = createStore([1]);\ntry { delete l.length; S(b); } catch (e) {}\nS(a);\nexport function App() { return <p />; }",
        &[("b U U", "- R"), ("a U U", "R R")],
    ),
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
        "F4 Object.prototype given a throwing option: a signal's options read it (S1)",
        "import { run } from \"@TESTS@/foreign-stub.ts\";\nrun(() => { if (typeof window === \"undefined\") return; Object.defineProperty(Object.prototype, \"unobserved\", { get(this: any) { if (Object.prototype.hasOwnProperty.call(this, \"ownedWrite\")) throw new Error(\"u\"); }, configurable: true }); });\nexport function App() { S(z); const [v] = createSignal<number>(undefined, { ownedWrite: true }); S(a); return <p />; }",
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
    // #328: the same replacement as string code reached through a key the module cannot tell
    // (`Function` by `constructor`, the global object by `defaultView`): opaque, so nothing is
    // proven; the twin's key folds to a name that reaches nothing and keeps its answer.
    (
        "F4 #328 Function through a key the module cannot tell: the array iterator replaced",
        "import { run } from \"@TESTS@/foreign-stub.ts\";\nrun(() => { if (typeof window === \"undefined\") return; const k = [\"constr\", \"uctor\"].join(\"\"); (() => {})[k](\"let n = 1; const it = [][Symbol.iterator]; Array.prototype[Symbol.iterator] = function () { if (n) { n = 0; throw new Error('iterator'); } return it.call(this); };\")(); });\nexport function App() { S(z); const [r, w] = createSignal(0); S(a); return <p />; }",
        &[("z U U", "R R"), ("a U U", "- R")],
    ),
    (
        "F4 #328 Function through a key the module folds: the array iterator replaced",
        "import { run } from \"@TESTS@/foreign-stub.ts\";\nrun(() => { if (typeof window === \"undefined\") return; (() => {})[\"constr\" + \"uctor\"](\"let n = 1; const it = [][Symbol.iterator]; Array.prototype[Symbol.iterator] = function () { if (n) { n = 0; throw new Error('iterator'); } return it.call(this); };\")(); });\nexport function App() { S(z); const [r, w] = createSignal(0); S(a); return <p />; }",
        &[("z U U", "R R"), ("a U U", "- R")],
    ),
    (
        "F4 #328 the global object through Reflect.get: bind replaced",
        "import { run } from \"@TESTS@/foreign-stub.ts\";\nrun(() => { if (typeof window === \"undefined\") return; const w = Reflect.get(document, \"default\" + \"View\"); const F = Reflect.get(w, \"Func\" + \"tion\"); F(\"let n = 1; const b = Function.prototype.bind; Function.prototype.bind = function (...x) { if (n) { n = 0; throw new Error('bind'); } return b.apply(this, x); };\")(); });\nexport function App() { S(a); return <p />; }",
        &[("a U U", "- R")],
    ),
    (
        "F4 #328 twin: keys that name nothing (a counter, a symbol, a folded name)",
        "import { run } from \"@TESTS@/foreign-stub.ts\";\nrun(() => { const xs = [1, 2]; for (let i = 0; i < xs.length; i++) xs[i]; const it = xs[Symbol.iterator]; const n = (() => {})[\"na\" + \"me\"]; });\nexport function App() { S(z); const [r, w] = createSignal(0); S(a); return <p />; }",
        &[("z P P", "R R"), ("a P P", "R R")],
    ),
    // M14 P0: `createContext(d[, o])` imported from `solid-js` completes (Solid 2.0.4, every
    // build: `Symbol(o && o.name || "")` and two writes on a fresh function; development reads
    // `arguments.length`), where F4 vouches for `Symbol`: a module defining a context at its
    // top level is loaded, so its exported component is an entry (ruling L).
    (
        "P0 a context at the top level: the export is an entry",
        "import { createContext } from \"solid-js\";\nconst C = createContext(1);\nexport function App() { S(a); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "P0 no default, a named one, an alias, a default that completes",
        "import { createContext, createContext as cc } from \"solid-js\";\ncreateContext();\nconst N = createContext(null, { name: \"x\" });\nconst D = cc({ a: [1, \"b\"] }, { name: `ctx`, other: 1 });\nexport function App() { S(a); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "P0 twin: a getter in the options throws at load",
        "import { createContext } from \"solid-js\";\nconst C = createContext(1, { get name(): string { throw new Error(\"name\"); } });\nexport function App() { S(a); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "P0 twin: a symbol as the name throws at load (Symbol converts it)",
        "import { createContext } from \"solid-js\";\nconst C = createContext(1, { name: Symbol(\"n\") as any });\nexport function App() { S(a); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "P0 twin: options not a literal",
        "import { createContext } from \"solid-js\";\nconst o = { name: \"x\" };\nconst C = createContext(1, o);\nexport function App() { S(a); return <p />; }",
        &[("a U U", "R R")],
    ),
    (
        "P0 twin: a spread argument",
        "import { createContext } from \"solid-js\";\nconst xs: [number] = [1];\nconst C = createContext(...xs);\nexport function App() { S(a); return <p />; }",
        &[("a U U", "R R")],
    ),
    (
        "P0 twin: a default that throws",
        "import { createContext } from \"solid-js\";\nconst C = createContext((null as any).x);\nexport function App() { S(a); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "P0 twin: a local createContext shadows Solid's",
        "function createContext(d?: unknown): unknown { throw new Error(\"local\"); }\nconst C = createContext(1);\nexport function App() { S(a); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "P0 twin: Symbol replaced (F4), the client build throws at load",
        "import { createContext } from \"solid-js\";\nimport { run } from \"@TESTS@/foreign-stub.ts\";\nrun(() => { if (typeof window === \"undefined\") return; let k = 1; const s = Symbol; (Symbol as any) = function (d?: string) { if (k) { k = 0; throw new Error(\"symbol\"); } return s(d); }; });\nconst C = createContext(1);\nexport function App() { S(a); return <p />; }",
        &[("a U U", "- R")],
    ),
    (
        "P0 twin: a throw before the context (D2/L)",
        "import { createContext } from \"solid-js\";\n(null as any).x;\nconst C = createContext(1);\nexport function App() { S(a); return <p />; }",
        &[("a U U", "- -")],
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
    ), // F1-S: an effect's apply half (the client's first flush; a render effect's at creation)
    // and an `onSettled` callback, each beside twins where the compute half throws, pends or
    // may not return, the owner may be disposed of, or the flush may halt first.
    (
        "F1-S an effect's apply half at the client's first flush",
        "export function App() { createEffect(() => { S(a); }, () => { S(b); }); return <p />; }",
        &[("a P P", "R R"), ("b P U", "R -")],
    ),
    (
        "F1-S a render effect's apply half at creation, in the client",
        "export function App() { createRenderEffect(() => { S(a); }, () => { S(b); }); return <p />; }",
        &[("a P P", "R R"), ("b P U", "R R")],
    ),
    (
        "F1-S a compute half returning a primitive",
        "export function App() { createEffect(() => 1, () => { S(a); }); return <p />; }",
        &[("a P U", "R -")],
    ),
    (
        "F1-S a compute half returning either of two primitives",
        "export function App() { createEffect(() => { if (isServer) return \"s\"; return null; }, () => { S(a); }); return <p />; }",
        &[("a P U", "R -")],
    ),
    (
        "F1-S a compute half returning a function",
        "export function App() { createEffect(() => () => {}, () => { S(a); }); return <p />; }",
        &[("a P U", "R -")],
    ),
    (
        "F1-S twin: two apply halves not proven to complete (either may halt the flush first)",
        "export function App() { createEffect(() => 1, () => { S(a); go(); }); createEffect(() => 1, () => { S(b); go(); }); return <p />; }",
        &[("a U U", "R -"), ("b U U", "- -")],
    ),
    (
        "F1-S twins: compute halves returning an object, a promise never settled, a thenable, an async compute",
        "export function App() { createEffect(() => ({}), () => { S(a); }); createEffect(() => new Promise(() => {}), () => { S(b); }); createEffect(() => ({ then() {} }), () => { S(c); }); createEffect(async () => { await new Promise(() => {}); }, () => { S(d); }); return <p />; }",
        &[
            ("a U U", "R -"),
            ("b U U", "- -"),
            ("c U U", "- -"),
            ("d U U", "- -"),
        ],
    ),
    (
        "F1-S twin: a compute half that throws",
        "export function App() { createEffect(() => { throw new Error(\"c\"); }, () => { S(a); }); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "F1-S twin: an options argument deferring the first run",
        "export function App() { createEffect(() => 1, () => { S(a); }, { defer: true }); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "F1-S twin: an owner an Errored boundary disposes of (its component throws after the registration)",
        "import { Errored } from \"solid-js\";\nfunction Inner() { createEffect(() => 1, () => { S(a); }); throw new Error(\"after\"); }\nexport function App() { return <Errored fallback={<p />}><Inner /></Errored>; }",
        &[("a U U", "- -")],
    ),
    (
        "F1-S twin: the component throws after the registration (no boundary)",
        "export function App() { createEffect(() => 1, () => { S(a); }); throw new Error(\"after\"); }",
        &[("a U U", "R -")],
    ),
    (
        "F1-S twin: an earlier apply half that throws halts the flush",
        "export function App() { createEffect(() => 1, () => { throw new Error(\"x\"); }); createEffect(() => 1, () => { S(a); }); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "F1-S twin: an earlier apply half returning a number (development throws, halting)",
        "let n = 0;\nexport function App() { createEffect(() => 1, () => n = 1); createEffect(() => 1, () => { S(a); }); return <p />; }",
        &[("a U U", "~ -")],
    ),
    (
        "F1-S twin: a later onSettled callback that throws",
        "export function App() { createEffect(() => 1, () => { S(a); }); onSettled(() => { throw new Error(\"s\"); }); return <p />; }",
        &[("a U U", "R -")],
    ),
    (
        "F1-S twin: a module-level effect whose apply half throws",
        "createEffect(() => 1, () => { throw new Error(\"m\"); });\nexport function App() { createEffect(() => 1, () => { S(a); }); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "F1-S a helper the component calls directly, and the module body's own",
        "function helper() { createEffect(() => 1, () => { S(a); }); }\ncreateEffect(() => 1, () => { S(m); });\nexport function App() { helper(); return <p />; }",
        &[("a P U", "R -"), ("m P U", "R -")],
    ),
    (
        "F1-S twins: in a local component, a memo's compute, a root",
        "function Child() { createEffect(() => 1, () => { S(a); }); return null; }\nexport function App() { createMemo(() => { createEffect(() => 1, () => { S(b); }); return 1; }); createRoot(() => { createEffect(() => 1, () => { S(c); }); }); return <Child />; }",
        &[("a U U", "R -"), ("b U U", "R -"), ("c U U", "R -")],
    ),
    (
        "F1-S twin: an exported function no one calls",
        "export function start() { createEffect(() => 1, () => { S(a); }); }",
        &[("a U U", "- -")],
    ),
    (
        "F1-S an apply half calls a helper directly",
        "function log() { S(b); }\nexport function App() { createEffect(() => 1, () => { S(a); log(); }); return <p />; }",
        &[("b P U", "R -"), ("a P U", "R -")],
    ),
    (
        "F1-S an apply half creating a primitive (development throws there): its own code before",
        "export function App() { createEffect(() => 1, () => { S(a); createMemo(() => { S(c); return 1; }); }); return <p />; }",
        &[("a P U", "R -"), ("c U U", "~ -")],
    ),
    (
        "F1-S an onSettled callback, and the call completing (M14 P3)",
        "export function App() { onSettled(() => { S(b); }); S(a); return <p />; }",
        &[("b P U", "R -"), ("a P P", "R R")],
    ),
    (
        "F1-S twins: onSettled given a binding, or a second argument",
        "export function App(props) { const cb = () => { S(b); }; onSettled(cb); S(a); onSettled(() => { S(d); }, props.x); S(c); return <p />; }",
        &[
            ("b U U", "R -"),
            ("a U U", "R R"),
            ("d U U", "R -"),
            ("c U U", "R R"),
        ],
    ),
    (
        "F1-S an onSettled callback in the module body (unowned)",
        "onSettled(() => { S(a); });",
        &[("a P U", "R -")],
    ),
];

/// M14 P1: `useContext(C)` of `solid-js` completes for a closed module context with a
/// default (not `undefined`), on a chain that gives the call an owner; each twin a token or two
/// apart, its runtime declared (real hydration too). Each guard has a twin it is not vacuous on:
/// without it the fact would say `P` where the marker does not run everywhere.
const CONTEXTS: &[Anchored] = &[
    (
        "P1 useContext of a closed context with a default, in an exported component",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(1);\nexport function App() { useContext(C); S(a); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "P1 defaults null, 0, the empty string, false, an object, an array, a function, a template (type assertions aside)",
        "import { createContext, useContext } from \"solid-js\";\nconst N = createContext(null);\nconst Z = createContext(0 as number);\nconst E = createContext(\"\");\nconst F = createContext<boolean>(false);\nconst O = createContext({ get a(): number { throw new Error(\"g\"); } }, { name: \"o\" });\nconst A = createContext([] as number[]);\nconst G = createContext(() => 1);\nconst T = createContext(`t`);\nexport function App() { useContext(N); useContext(Z); useContext(E); useContext(F); useContext(O); useContext(A); useContext(G); useContext(T); S(a); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "P1 a compute function, a helper it calls (owners kept); the call of the helper is not proven (a function's proof has no chain)",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(1);\nfunction use(): number { const v = useContext(C); S(c); return v; }\nexport function App() { createMemo(() => { useContext(C); S(b); }); use(); S(d); return <p />; }",
        &[("c P P", "R R"), ("b P P", "R R"), ("d U U", "R R")],
    ),
    (
        "P1 a local component a tag renders (its owner the renderer's)",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(1);\nfunction Row() { useContext(C); S(a); return null; }\nexport function App() { return <div><Row /></div>; }",
        &[("a P P", "R R")],
    ),
    (
        "P1 an effect's compute function",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(1);\nexport function App() { createEffect(() => { useContext(C); S(a); }, () => {}); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "P1 a render effect's compute function",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(1);\nexport function App() { createRenderEffect(() => { useContext(C); S(a); }, () => {}); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "P1 a compute function at the top level makes its own owner",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(1);\ncreateMemo(() => { useContext(C); S(a); });\nexport function App() { return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "P1 a provider tag reads the context closed; its children are lazy (K-Provider, not claimed)",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(1);\nfunction Kid() { useContext(C); S(b); return null; }\nexport function App() { useContext(C); S(a); return <C value={undefined}><Kid /></C>; }",
        &[("b U U", "~ ~"), ("a P P", "R R")],
    ),
    (
        "P1 twin: no default, an undefined default, void 0 (ContextNotFoundError)",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext();\nconst U = createContext(undefined);\nconst V = createContext(void 0);\nexport function App() { try { useContext(C); S(a); } catch (e) {} try { useContext(U); S(b); } catch (e) {} try { useContext(V); S(c); } catch (e) {} return <p />; }",
        &[("a U U", "- -"), ("b U U", "- -"), ("c U U", "- -")],
    ),
    (
        "P1 twin: at the top level (development and the server throw NoOwnerError)",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(1);\ntry { useContext(C); S(a); } catch (e) {}\nexport function App() { return <p />; }",
        &[("a U U", "~ -")],
    ),
    (
        "P1 twin: a component rendered at the top level has no owner on the server",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(1);\nfunction Row() { useContext(C); S(a); return null; }\nconst view = <Row />;\nexport function App() { return <p />; }",
        &[("a U U", "R -")],
    ),
    (
        "P1 twin: a context imported (another module's, no default; its read in a component is not proven ready either)",
        "import { createContext, useContext } from \"solid-js\";\nimport { Imported } from \"@TESTS@/foreign-stub.ts\";\nexport function App() { try { useContext(Imported); S(a); } catch (e) {} return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "P1 twin: the default written (the module's own write is a step that already stops it)",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(1);\n(C as any).defaultValue = undefined;\nexport function App() { try { useContext(C); S(a); } catch (e) {} return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "P1 twin: a getter defined for the default (a step that already stops it)",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(1);\nObject.defineProperty(C, \"defaultValue\", { get() { throw new Error(\"d\"); } });\nexport function App() { try { useContext(C); S(a); } catch (e) {} return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "P1 twin: the context handed to another module, which unsets its default",
        "import { createContext, useContext } from \"solid-js\";\nimport { unset } from \"@TESTS@/foreign-stub.ts\";\nconst C = createContext(1);\nunset(C);\nexport function App() { try { useContext(C); S(a); } catch (e) {} return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "P1 twin: the context exported (an importer may write it), in each form",
        "import { createContext, useContext } from \"solid-js\";\nexport const C = createContext(1);\nconst D = createContext(1);\nexport { D as E };\nconst F = createContext(1);\nexport default F;\nexport function App() { useContext(C); S(a); useContext(D); S(b); useContext(F); S(c); return <p />; }",
        &[("a U U", "R R"), ("b U U", "R R"), ("c U U", "R R")],
    ),
    (
        "P1 twin: a context let, held by another binding, read by typeof",
        "import { createContext, useContext } from \"solid-js\";\nlet C = createContext(1);\nconst D = createContext(1);\nconst held = D;\nconst E = createContext(1);\nconst kind = typeof E;\nexport function App() { useContext(C); S(a); useContext(D); S(b); useContext(E); S(c); return <p />; }",
        &[("a U U", "R R"), ("b U U", "R R"), ("c U U", "R R")],
    ),
    (
        "P1 twin: in an effect's apply half, in createRoot, in an exported function (E)",
        "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(1);\nexport function useIt() { useContext(C); S(c); }\nexport function App() { createEffect(() => 1, () => { try { useContext(C); S(a); } catch (e) {} }); createRoot(() => { useContext(C); S(b); }); return <p />; }",
        &[("c U U", "- -"), ("a U U", "~ -"), ("b U U", "R R")],
    ),
    (
        "P1 twin: a namespace member, a local useContext, a spread",
        "import { createContext } from \"solid-js\";\nconst C = createContext(1);\nfunction useContext(c: unknown): never { throw new Error(\"local\"); }\nconst xs: [typeof C] = [C];\nexport function App() { solid.useContext(C); S(a); try { useContext(C); S(b); } catch (e) {} solid.useContext(...xs); S(c); return <p />; }",
        &[("a U U", "R R"), ("b U U", "- -"), ("c U U", "R R")],
    ),
    (
        "P1 twin: a prototype written (every group: P0's Symbol too), the default stored by its setter",
        "import { createContext, useContext } from \"solid-js\";\nObject.defineProperty(Function.prototype, \"defaultValue\", { set(v) {}, get() { return undefined; }, configurable: true });\nconst C = createContext(1);\nexport function App() { try { useContext(C); S(a); } catch (e) {} return <p />; }",
        &[("a U U", "- -")],
    ),
];

/// M14-P2: `merge` and `omit` of `solid-js` complete given falsy, object or array literal
/// sources, `const`s only such calls read holding one, or the props a render hands the function
/// holding the call; each twin a token or two apart, its runtime declared (real hydration
/// too). Each guard has a twin it is not vacuous on: without it the fact would say `P` where
/// the marker never runs.
const VIEWS: &[Anchored] = &[
    (
        "P2 merge and omit of literals, a module const and the props of an exported component (a getter that throws is not read)",
        "import { merge, omit } from \"solid-js\";\nconst DEFAULTS = { a: 1 };\nexport function App(props) { const p = merge({ get a() { throw new Error(\"g\"); } }, DEFAULTS, props, null, [1]); const q = omit(props, \"a\"); const r = omit({ get b() { throw new Error(\"g\"); } }, \"a\"); S(a); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "P2 merge of a local component's props, a tag with no spread rendering it",
        "import { merge } from \"solid-js\";\nfunction Row(props) { const p = merge({ a: 1 }, props); S(a); return null; }\nexport function App() { return <div><Row x={1} /></div>; }",
        &[("a P P", "R R")],
    ),
    (
        "P2 twin: a truthy primitive source, an omit of undefined",
        "import { merge, omit } from \"solid-js\";\nexport function App(props) { try { merge(5, props); S(a); } catch (e) {} try { omit(undefined, \"a\"); S(b); } catch (e) {} return <p />; }",
        &[("a U U", "- -"), ("b U U", "- -")],
    ),
    (
        "P2 twin: a function source, spread arguments, a computed key array (they complete; not claimed)",
        "import { merge, omit } from \"solid-js\";\nconst xs = [{}, null];\nconst KEYS = [\"a\"];\nexport function App(props) { merge(props, () => ({ b: 1 })); S(a); merge(...xs); S(b); omit(props, ...KEYS); S(c); return <p />; }",
        &[("a U U", "R R"), ("b U U", "R R"), ("c U U", "R R")],
    ),
    (
        "P2 twin: the function also called directly (F1-D), with a number for props",
        "import { merge } from \"solid-js\";\nfunction row(props) { merge({ a: 1 }, props); S(a); return 1; }\nexport function App() { row(5); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "P2 twin: unseen code gives a module const a prototype whose has trap throws",
        "import { merge } from \"solid-js\";\nimport { poison } from \"@TESTS@/foreign-stub.ts\";\nconst O = { a: 1 };\npoison(O);\nexport function App(props) { merge(O, props); S(a); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "P2 twin: a __proto__ key installs such a prototype",
        "import { merge } from \"solid-js\";\nimport { trap } from \"@TESTS@/foreign-stub.ts\";\nconst T = trap;\nexport function App(props) { merge({ __proto__: T }, props); S(a); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "P2 twin: merge shadowed, merge of another module",
        "import { merge as other } from \"@TESTS@/foreign-stub.ts\";\nfunction merge(a, b) { throw new Error(\"m\"); }\nexport function App(props) { try { merge({}, props); S(a); } catch (e) {} try { other({}, props); S(b); } catch (e) {} return <p />; }",
        &[("a U U", "- -"), ("b U U", "- -")],
    ),
    (
        "P2 twin: Proxy replaced (F4), put back after",
        "import { merge } from \"solid-js\";\nexport function App(props) { const saved = Proxy; Proxy = function () { throw new Error(\"p\"); } as any; try { merge({}, props); S(a); } catch (e) {} Proxy = saved; return <p />; }",
        &[("a U U", "- -")],
    ),
    // F1-T: a timer's or a microtask's registration returns (the client build: workerd, a
    // server runtime, throws on one at global scope); the code after it runs. Each twin
    // throws at the registration itself, where the fact proves nothing.
    (
        "T timers and microtasks registered at module level return (client build: F1-T)",
        "setTimeout(() => {}); S(a); setInterval(() => {}, 1000); S(b); queueMicrotask(() => {}); S(c); Promise.resolve().then(() => {}); S(d); setTimeout(() => {}, 0, 1, \"x\"); S(e);",
        &[
            ("a P U", "R R"),
            ("b P U", "R R"),
            ("c P U", "R R"),
            ("d P U", "R R"),
            ("e P U", "R R"),
        ],
    ),
    (
        "T L1: timers in an exported component, then the code after them",
        "function tick() {}\nconst later = () => {};\nexport function App() { setTimeout(() => {}); S(a); setTimeout(tick, 10); S(b); queueMicrotask(later); S(c); setInterval(() => {}, 1000); S(d); return <p />; }",
        &[
            ("a P U", "R R"),
            ("b P U", "R R"),
            ("c P U", "R R"),
            ("d P U", "R R"),
        ],
    ),
    (
        "T an exported component after a module-level microtask",
        "queueMicrotask(() => {});\nexport function App() { S(a); return <p />; }",
        &[("a P U", "R R")],
    ),
    (
        "T twin: an object delay throws in its conversion",
        "const o = { valueOf() { throw new Error(\"o\"); } };\nexport function App() { try { setTimeout(() => {}, o); S(a); } catch {} return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "T twin: a microtask given no function throws",
        "var v;\nexport function App() { try { queueMicrotask(v); S(a); } catch {} return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "T a missed answer: `Promise.resolve(x)` reads `x.then` at once, and rejects (never throws) where it throws",
        "const o = { get then() { throw new Error(\"then\"); } };\nexport function App() { try { Promise.resolve(o).then(() => {}); S(a); } catch {} return <p />; }",
        &[("a U U", "R R")],
    ),
    (
        "T twin: a shadowed timer that throws",
        "export function App() { const setTimeout = (f: any) => { throw new Error(\"shadow\"); }; try { setTimeout(() => {}); S(a); } catch {} return <p />; }",
        &[("a U U", "- -")],
    ),
    // F1-Q: a timer's or a microtask's callback is an entry, entered from the event loop once
    // its registration runs and returns (the client build). Each observed within the one
    // task the harness waits (a delay of 0, a microtask).
    (
        "Q timers' and microtasks' callbacks are entered from the event loop (client build: F1-Q)",
        "setTimeout(() => { S(a); });\nqueueMicrotask(() => { S(b); });\nPromise.resolve().then(() => { S(c); });\nsetInterval(() => { S(d); });\nsetTimeout(() => { S(e); }, 0, 1, \"x\");",
        &[
            ("a P U", "R R"),
            ("b P U", "R R"),
            ("c P U", "R R"),
            ("d P U", "R R"),
            ("e P U", "R R"),
        ],
    ),
    (
        "Q in an exported component, by name, and a direct call out of the callback",
        "function h() { S(b); }\nconst later = () => { S(c); h(); };\nexport function App() { setTimeout(() => { S(a); }); queueMicrotask(later); return <p />; }",
        &[("b P U", "R R"), ("c P U", "R R"), ("a P U", "R R")],
    ),
    (
        "Q nested: a microtask registered by an entered timer's callback",
        "setTimeout(() => { queueMicrotask(() => { S(a); }); });\nqueueMicrotask(() => { Promise.resolve().then(() => { S(b); }); });",
        &[("a P U", "R R"), ("b P U", "R R")],
    ),
    (
        "Q a callback that throws before the node",
        "setTimeout(() => { S(a); try { null.x; S(b); } catch {} });",
        &[("a P U", "R R"), ("b U U", "- -")],
    ),
    (
        "Q twin: cleared by name",
        "const id = setTimeout(() => { S(a); });\nclearTimeout(id);",
        &[("a U U", "- -")],
    ),
    (
        "Q twin: a shadowed Promise",
        "export function App() { const Promise = { resolve: () => ({ then() {} }) }; Promise.resolve().then(() => { S(a); }); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "Q a missed answer: a canceller's name in a string (F4 declines the module)",
        "setTimeout(() => { S(a); });\nexport const name = \"clearTimeout\";",
        &[("a U U", "R R")],
    ),
    // F1-Q × #329: each callback vouched on its own window (fact Starvation, never the
    // module-wide answer). Outside every window, an endless loop silences nothing (each `P`
    // below would be `U` if the vouch fell back to the module): the runtime runs every marker.
    (
        "Q329 an endless loop in a function never run is in no window",
        "setTimeout(() => { S(a); });\nqueueMicrotask(() => { S(b); });\nPromise.resolve().then(() => { S(c); });\nfunction spin() { while (Date.now() > 0) {} }",
        &[("a P U", "R R"), ("b P U", "R R"), ("c P U", "R R")],
    ),
    (
        "Q329 an endless loop in a user's listener never dispatched is in no window",
        "export function App() { setTimeout(() => { S(a); }); queueMicrotask(() => { S(b); }); return <button onClick={() => { while (Date.now() > 0) {} }}>x</button>; }",
        &[("a P U", "R R"), ("b P U", "R R")],
    ),
    (
        "Q329 per callback: a timer's own loop after its node, in the other timer's window (a missed answer there)",
        "setTimeout(() => { S(a); let k = 0; while (k < 3) k++; });\nsetTimeout(() => { S(b); });",
        &[("a P U", "R R"), ("b U U", "R R")],
    ),
    // A microtask waits for the current task and the jobs ahead of it. Each loop here ends,
    // so the runtime runs the marker even though the starvation fact could not prove that.
    (
        "Q329 microtask twin: a loop in the rest of the registering task",
        "queueMicrotask(() => { S(a); });\nPromise.resolve().then(() => { S(b); });\nlet k = 0;\nwhile (k < 3) k++;",
        &[("a U U", "R R"), ("b U U", "R R")],
    ),
    (
        "Q329 microtask twin: a loop in a microtask queued before it",
        "queueMicrotask(() => { let k = 0; while (k < 3) k++; });\nqueueMicrotask(() => { S(a); });",
        &[("a U U", "R R")],
    ),
    (
        "Q329 microtask twin: queued by a timer's callback whose code after it loops",
        "setTimeout(() => { S(a); queueMicrotask(() => { S(b); }); let k = 0; while (k < 3) k++; });",
        &[("a P U", "R R"), ("b U U", "R R")],
    ),
];

/// M14 W-a: a local component reading its props' `children` runs, at that read, the children its
/// tag's getter evaluates directly (each twin a token or two apart, its runtime declared, real
/// hydration too). A calibration row is a missed answer: the code runs, the fact does not claim
/// it. Each guard has a twin it is not vacuous on (breaking the guard alone changes that twin's
/// answer), but two: the spread guard, which the spread step's own hazard backs (no spread is
/// proven to complete), and the escape guard, which the render site's own (`to.escape`) backs.
/// Their twins (a spread whose proxy throws, an exported wrapper) hold each pair.
const WAKES: &[Anchored] = &[
    (
        "W-a a wrapper returning props.children runs its child",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.children; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a P P", "R R")],
    ),
    (
        "W-a twin: the wrapper never reads its children",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return null; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-a twin: read under a condition, false",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.on && props.children; }\nexport function App() { return <div><Wrap on={false}><Kid /></Wrap></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-a calibration: read under a condition, true (not decided by the facts)",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.on && props.children; }\nexport function App() { return <div><Wrap on={true}><Kid /></Wrap></div>; }",
        &[("a U U", "R R")],
    ),
    (
        "W-a twin: read in a function never called",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { const f = () => props.children; return null; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-a destructured children in the parameters",
        "function Kid() { S(a); return null; }\nfunction Wrap({ children }) { return null; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a P P", "R R")],
    ),
    (
        "W-a destructured children in the body",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { const { children } = props; return null; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a P P", "R R")],
    ),
    (
        "W-a twin: another key destructured first, its getter throwing",
        "function Kid() { S(a); return null; }\nfunction Wrap({ x, children }) { return null; }\nexport function App() { return <div><Wrap x={t()}><Kid /></Wrap></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-a twin: a step before the read throws",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { t(); return props.children; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-a twin: delete runs no getter",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { delete props.children; return null; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-a twin: the props parameter written first",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { props = { children: 1 }; return props.children; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-a calibration: through merge (the getter is forwarded; not claimed)",
        "function Kid() { S(a); return null; }\nimport { merge } from \"solid-js\";\nfunction Wrap(props) { const p = merge({}, props); return p.children; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a U U", "R R")],
    ),
    (
        "W-a calibration: also called directly (not claimed)",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.children; }\nexport function App() { Wrap({ children: 5 }); return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a U U", "R R")],
    ),
    (
        "W-a twin: a spread whose proxy throws",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.children; }\nconst p = new Proxy({}, { has() { throw new Error(\"h\"); }, get() { throw new Error(\"g\"); }, ownKeys() { throw new Error(\"o\"); }, getOwnPropertyDescriptor() { throw new Error(\"d\"); } });\nexport function App() { return <div><Wrap {...p}><Kid /></Wrap></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-a calibration: a children attribute beside the JSX children",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.children; }\nexport function App() { return <div><Wrap children={1}><Kid /></Wrap></div>; }",
        &[("a U U", "R R")],
    ),
    (
        "W-a calibration: function children returned (the renderer calls them; not claimed)",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.children; }\nexport function App() { return <div><Wrap>{(v) => <Kid />}</Wrap></div>; }",
        &[("a U U", "R R")],
    ),
    (
        "W-a twin: function children read, never called",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { props.children; return null; }\nexport function App() { return <div><Wrap>{(v) => <Kid />}</Wrap></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-a a dynamic expression child runs at the read",
        "function mark() { S(b); return 1; }\nfunction Wrap(props) { return props.children; }\nexport function App() { return <div><Wrap>{mark()}</Wrap></div>; }",
        &[("b P P", "R R")],
    ),
    (
        "W-a calibration: a condition child (its test runs in a memo called in place; not claimed)",
        "function mark() { S(b); return 1; }\nfunction Wrap(props) { return props.children; }\nexport function App() { return <div><Wrap>{mark() ? 1 : 2}</Wrap></div>; }",
        &[("b U U", "R R")],
    ),
    (
        "W-a calibration: also called directly, in a function never called (not claimed)",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.children; }\nfunction never() { Wrap({ children: 5 }); }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a U U", "R R")],
    ),
    (
        "W-a: read in a `do … while`, whose body runs once",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { do { props.children; } while (false); return null; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a P P", "R R")],
    ),
    (
        "W-a calibration: an exported wrapper (an importer may render it with anything; not claimed)",
        "function Kid() { S(a); return null; }\nexport function Wrap(props) { return props.children; }\nexport function App() { return <div><Wrap><Kid /></Wrap></div>; }",
        &[("a U U", "R R")],
    ),
    (
        "W-a several children: an element after text runs",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.children; }\nexport function App() { return <div><Wrap>text<Kid /></Wrap></div>; }",
        &[("a P P", "R R")],
    ),
    (
        "W-a nested wrappers wake in turn",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.children; }\nfunction Wrap2(props) { const c = props.children; return c; }\nexport function App() { return <div><Wrap><Wrap2><Kid /></Wrap2></Wrap></div>; }",
        &[("a P P", "R R")],
    ),
    (
        "W-a twin: nested, the inner wrapper never reads",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.children; }\nfunction Wrap2(props) { return null; }\nexport function App() { return <div><Wrap><Wrap2><Kid /></Wrap2></Wrap></div>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-a hoisted props: a capture in its temporal dead zone throws at the server's tag",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.children; }\nexport function App() { const v = <Inner />; let late = 1; function Inner() { return <Wrap><Kid f={() => late} /></Wrap>; } return <div>{v}</div>; }",
        &[("a P U", "R -")],
    ),
    (
        "W-a hoisted props control: the capture initialized first",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.children; }\nexport function App() { let late = 1; const v = <Inner />; function Inner() { return <Wrap><Kid f={() => late} /></Wrap>; } return <div>{v}</div>; }",
        &[("a P P", "R R")],
    ),
];

/// M14 W-b: a local component whose `props.children` read is a child insert of a template of its
/// own code runs its tag's children there in the client build (the insert's render effect
/// computes at creation), once every other part of the template is proven (fact M6, P1): each
/// twin a token or two apart, its runtime declared in both builds, real hydration too. Nothing is
/// claimed in the server build, where `ssr()` evaluates the holes as its arguments, in order (a
/// calibration there). A calibration row is a missed answer: the code runs, the fact does not
/// claim it.
const INSERTS: &[Anchored] = &[
    (
        "W-b a wrapper inserting props.children in its template runs its child",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return <div>{props.children}</div>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a P U", "R R")],
    ),
    (
        "W-b the hole deeper in the template, after a static element",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return <section><p class=\"x\">t</p><span>{props.children}</span></section>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a P U", "R R")],
    ),
    (
        "W-b the template created and dropped (no Mount needed)",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { const v = <div>{props.children}</div>; return null; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a P U", "R R")],
    ),
    (
        "W-b the hole among text and an element",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return <div>a<b />{props.children}c</div>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a P U", "R R")],
    ),
    (
        "W-b inside a wrapper reading its children (W-a)",
        "function Kid() { S(a); return null; }\nfunction Outer(props) { return props.children; }\nfunction Wrap(props) { return <div>{props.children}</div>; }\nexport function App() { return <Outer><Wrap><Kid /></Wrap></Outer>; }",
        &[("a P U", "R R")],
    ),
    (
        "W-b a props-blind component before the hole (P3a)",
        "function Kid() { S(a); return null; }\nfunction Ok() { return <i />; }\nfunction Wrap(props) { return <div><Ok />{props.children}</div>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a P U", "R R")],
    ),
    (
        "W-b twin: a fragment's component written against the template's root throws",
        "function Kid() { S(a); return null; }\nfunction Th() { throw new Error(\"th\"); }\nfunction Wrap(props) { return <><Th /><div>{props.children}</div></>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-b a fragment's element written against the template's root",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return <><p /><div>{props.children}</div></>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a P U", "R R")],
    ),
    (
        "W-b twin: an insert before the hole throws",
        "function Kid() { S(a); return null; }\nfunction boom() { throw new Error(\"boom\"); }\nfunction Wrap(props) { return <div>{boom()}{props.children}</div>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-b twin: a component before the hole throws reading its props",
        "function Kid() { S(a); return null; }\nfunction Reads(props) { return props.x; }\nfunction Wrap(props) { return <div><Reads x={null.x} />{props.children}</div>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-b calibration: an insert after the hole throws (the order is not relied on)",
        "function Kid() { S(a); return null; }\nfunction boom() { throw new Error(\"boom\"); }\nfunction Wrap(props) { return <div>{props.children}{boom()}</div>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a U U", "R R")],
    ),
    (
        "W-b calibration: an attribute throws (the client computes it after the inserts, the server before)",
        "function Kid() { S(a); return null; }\nfunction boom() { throw new Error(\"boom\"); }\nfunction Wrap(props) { return <div class={boom()}>{props.children}</div>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a U U", "R -")],
    ),
    (
        "W-b twin: the template under a condition, false",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.on && <div>{props.children}</div>; }\nexport function App() { return <Wrap on={false}><Kid /></Wrap>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-b twin: the template in a component's children never read",
        "function Kid() { S(a); return null; }\nfunction Box(props) { return null; }\nfunction Wrap(props) { return <Box><div>{props.children}</div></Box>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-b twin: a step before the template throws",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { null.x; return <div>{props.children}</div>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-b twin: the template in a thunk never called",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { const f = () => <div>{props.children}</div>; return null; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a U U", "- -")],
    ),
    (
        "W-b calibration: a returned thunk (only a reader of the value calls it: Mount's, not claimed; the harness's discarded root never does)",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return () => <div>{props.children}</div>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a U U", "~ ~")],
    ),
    (
        "W-b calibration: a ref on the template (not claimed)",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { let r; return <div ref={r}>{props.children}</div>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a U U", "R R")],
    ),
    (
        "W-b calibration: an expression around the read (not claimed)",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return <div>{props.children ?? null}</div>; }\nexport function App() { return <Wrap><Kid /></Wrap>; }",
        &[("a U U", "R R")],
    ),
    (
        "W-b twin: a children attribute beside the JSX children",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return <div>{props.children}</div>; }\nexport function App() { return <Wrap children={1}><Kid /></Wrap>; }",
        &[("a U U", "R R")],
    ),
];

/// M14 K-Show: a `<Show>` of solid-js whose only `when` is a truthy literal runs its children at
/// its tag, and calls a function child whose `length` is not 0 (each twin a token or two apart,
/// its runtime declared, real hydration too; the production runs compile the lowered ternary).
/// A calibration row is a missed answer: the code runs, the fact does not claim it.
const SHOWS: &[Anchored] = &[
    (
        "K-Show a truthy literal when runs its child",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={true}><Kid /></Show>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show when={1}",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={1}><Kid /></Show>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show a non-empty string when",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when=\"x\"><Kid /></Show>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show a when with no value",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when><Kid /></Show>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show when={!false}",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={!false}><Kid /></Show>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show at the module's top level (no owner)",
        "function Kid() { S(a); return null; }\nconst shown = <Show when={true}><Kid /></Show>;",
        &[("a P P", "R R")],
    ),
    (
        "K-Show in a local component",
        "function Kid() { S(a); return null; }\nfunction Local() { return <Show when={1}><Kid /></Show>; }\nexport function App() { return <Local />; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show inside a native element",
        "function Kid() { S(a); return null; }\nexport function App() { return <div><Show when={true}><Kid /></Show></div>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show an element after text",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={true}>text<Kid /></Show>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show calibration: a dynamic expression child (code a condition could hide in; not claimed)",
        "function mark() { S(b); return 1; }\nexport function App() { return <Show when={true}>{mark()}</Show>; }",
        &[("b U U", "R R")],
    ),
    (
        "K-Show inside a wrapper reading its children (W-a)",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return props.children; }\nexport function App() { return <Wrap><Show when={true}><Kid /></Show></Wrap>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show a function child is called",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={true}>{(v) => <Kid />}</Show>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show a keyed function child is called",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={1} keyed>{(v) => <Kid />}</Show>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show calibration: a function expression child, a block body (not claimed)",
        "export function App() { return <Show when={true} keyed={false}>{function (v) { S(a); return null; }}</Show>; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Show twin: when={0}",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={0}><Kid /></Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: when={\"\"}",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={\"\"}><Kid /></Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: when={NaN}",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={NaN}><Kid /></Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: when={!1}",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={!1}><Kid /></Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show calibration: a signal's when (not a literal; not claimed)",
        "function Kid() { S(a); return null; }\nexport function App() { const [on] = createSignal(true); return <Show when={on()}><Kid /></Show>; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Show twin: a 0-length function child is returned, not called",
        "function Kid() { S(a); return null; }\nexport function App() { const v = <Show when={true}>{() => <Kid />}</Show>; return null; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: a defaulted parameter has length 0",
        "function Kid() { S(a); return null; }\nexport function App() { const v = <Show when={true}>{(x = 1) => <Kid />}</Show>; return null; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: a rest parameter has length 0",
        "function Kid() { S(a); return null; }\nexport function App() { const v = <Show when={true}>{(...x) => <Kid />}</Show>; return null; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: an async function child stops at its await",
        "export function App() { return <Show when={true}>{async (v) => { await new Promise(() => {}); S(a); }}</Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show calibration: a spread (not claimed)",
        "function Kid() { S(a); return null; }\nexport function App() { const p = {}; return <Show when={true} {...p}><Kid /></Show>; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Show twin: a later when wins",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={true} when={false}><Kid /></Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show calibration: a children attribute (not claimed)",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={true} children={<Kid />} />; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Show calibration: a fallback (a lowered ternary may be memoized; not claimed)",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={true} fallback={1}><Kid /></Show>; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Show twin: a fallback never runs under a truthy when",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={true} fallback={<Kid />}><b /></Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show calibration: a dynamic child before it throws in its own memo (not claimed)",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={true}>{null.x}<Kid /></Show>; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Show twin: a step before the tag throws",
        "function Kid() { S(a); return null; }\nexport function App() { null.x; return <Show when={true}><Kid /></Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: under a false condition",
        "function Kid() { S(a); return null; }\nexport function App() { const on = false; const v = on ? <Show when={true}><Kid /></Show> : null; return v; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show calibration: a local alias of Show (not proven Solid's; not claimed)",
        "function Kid() { S(a); return null; }\nconst When = Show;\nexport function App() { return <When when={true}><Kid /></When>; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Show twin: a function child, a step before the tag throws",
        "function Kid() { S(a); return null; }\nexport function App() { null.x; return <Show when={true}>{(v) => <Kid />}</Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: a function child in a function never called",
        "function Kid() { S(a); return null; }\nfunction never() { return <Show when={true}>{(v) => <Kid />}</Show>; }\nexport function App() { return null; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: a data condition inside its child (it ranks below the tag's)",
        "function Kid() { S(a); return null; }\nfunction f(x) { return x; }\nexport function App() { const [on] = createSignal(false); return <Show when={true}>{f(on() && <Kid />)}</Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: a data condition inside a wrapper inside it",
        "function Kid() { S(a); return null; }\nfunction f(x) { return x; }\nfunction Wrap(props) { return props.children; }\nexport function App() { const [on] = createSignal(false); return <Show when={true}><Wrap>{f(on() && <Kid />)}</Wrap></Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: inside a wrapper that never reads its children",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return null; }\nexport function App() { return <Wrap><Show when={true}><Kid /></Show></Wrap>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: in a local component's prop it never reads",
        "function Kid() { S(a); return null; }\nfunction Wrap(props) { return null; }\nexport function App() { return <Wrap x={<Show when={true}><Kid /></Show>} />; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: an array pattern parameter destructures the accessor (a function: it throws)",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={true}>{([x]) => <Kid />}</Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show a nested Show runs its child",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={1}><Show when={true}><Kid /></Show></Show>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show twin: a nested Show with a falsy when",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={1}><Show when={0}><Kid /></Show></Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show a function child calls a local component",
        "function Kid() { S(a); return null; }\nfunction Local() { return <Show when={true}>{(v) => <Kid />}</Show>; }\nexport function App() { return <Local />; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show twin: a fallback at the top level (production's lowered ternary is a memo with no owner)",
        "function Kid() { S(a); return null; }\nfunction mark() { return 1; }\nconst shown = <Show when={true} fallback={mark()}><Kid /></Show>;",
        &[("a U U", "~ ~")],
    ),
    (
        "K-Show twin: a spread whose proxy throws",
        "function Kid() { S(a); return null; }\nconst p = new Proxy({}, { has() { throw new Error(\"h\"); }, get() { throw new Error(\"g\"); }, ownKeys() { throw new Error(\"o\"); }, getOwnPropertyDescriptor() { throw new Error(\"d\"); } });\nexport function App() { return <Show when={true} {...p}><Kid /></Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: a keyed getter that throws",
        "function Kid() { S(a); return null; }\nfunction boom() { throw new Error(\"k\"); }\nexport function App() { return <Show when={true} keyed={boom()}>{(v) => <Kid />}</Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: a data condition in the function child's body",
        "function Kid() { S(a); return null; }\nexport function App() { const [on] = createSignal(false); return <Show when={true}>{(v) => on() && <Kid />}</Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show a fragment body runs its children",
        "function Kid() { S(a); return null; }\nexport function App() { return <Show when={true}>{(v) => <><Kid /></>}</Show>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Show twin: a condition on a local inside its expression child (the tag's data would hide it)",
        "function Kid() { S(a); return null; }\nfunction f(x) { return x; }\nexport function App() { let on = 0; return <Show when={true}>{f(on && <Kid />)}</Show>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Show twin: a condition on a local inside a wrapper's expression child",
        "function Kid() { S(a); return null; }\nfunction f(x) { return x; }\nfunction Wrap(props) { return props.children; }\nexport function App() { let on = 0; return <Show when={true}><Wrap>{f(on && <Kid />)}</Wrap></Show>; }",
        &[("a U U", "- -")],
    ),
];

/// M14 K-Dynamic: `<Dynamic component={C}>` of `@solidjs/web`, `C` a plain function of the module
/// the module hands to nothing but tags and such `component` values, calls `C` at its tag (each
/// twin a token or two apart, its runtime declared, real hydration too).
const DYNAMICS: &[Anchored] = &[
    (
        "K-Dynamic a function component runs at the tag",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nexport function App() { return <Dynamic component={Kid} />; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Dynamic an arrow const, other props and children",
        "import { Dynamic } from \"@solidjs/web\";\nconst Kid = (props) => { S(a); return null; };\nexport function App() { return <Dynamic component={Kid} x={1}><b /></Dynamic>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Dynamic inside a native element, in a local component",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nfunction Local() { return <div><Dynamic component={Kid} /></div>; }\nexport function App() { return <Local />; }",
        &[("a P P", "R R")],
    ),
    (
        "K-Dynamic calibration: also rendered by its own tag (the tag enters first, not claimed)",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nexport function App() { return <><Kid /><Dynamic component={Kid} /></>; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Dynamic at the top level",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nconst shown = <Dynamic component={Kid} />;",
        &[("a P P", "R R")],
    ),
    (
        "K-Dynamic calibration: a conditional component (not claimed)",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nfunction Other() { return null; }\nexport function App() { const on = true; return <Dynamic component={on ? Kid : Other} />; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Dynamic calibration: a string component (not claimed)",
        "import { Dynamic } from \"@solidjs/web\";\nexport function App() { const v = <Dynamic component=\"div\"><b>{S(a)}</b></Dynamic>; return null; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Dynamic twin: a let reassigned",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nfunction Other() { return null; }\nlet K = Kid;\nK = Other;\nexport function App() { return <Dynamic component={K} />; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Dynamic twin: the component binding set",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nfunction Boom() { return null; }\nKid[Symbol.for(\"solid.component-binding\")] = { component: Boom, address: 0 };\nexport function App() { return <Dynamic component={Kid} />; }",
        &[("a U U", "- R")],
    ),
    (
        "K-Dynamic twin: a then on the function (a thenable component)",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nKid.then = () => {};\nexport function App() { return <Dynamic component={Kid} />; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Dynamic calibration: the function handed elsewhere (not claimed)",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nconst all = [Kid];\nexport function App() { return <Dynamic component={Kid} />; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Dynamic twin: an async component",
        "import { Dynamic } from \"@solidjs/web\";\nasync function Kid() { await new Promise(() => {}); S(a); return null; }\nexport function App() { return <Dynamic component={Kid} />; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Dynamic calibration: a spread (not claimed)",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nconst p = {};\nexport function App() { return <Dynamic component={Kid} {...p} />; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Dynamic twin: a later component wins",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nfunction Other() { return null; }\nexport function App() { return <Dynamic component={Kid} component={Other} />; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Dynamic twin: a step before the tag throws",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nexport function App() { null.x; return <Dynamic component={Kid} />; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Dynamic calibration: a throwing prop is a lazy getter (not claimed)",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nfunction boom() { throw new Error(\"b\"); }\nexport function App() { return <Dynamic x={boom()} component={Kid} />; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Dynamic twin: in a function never called",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nfunction never() { return <Dynamic component={Kid} />; }\nexport function App() { return null; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Dynamic twin: an alias rebinds the binding",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nfunction Boom() { return null; }\nconst K = Kid;\nK[Symbol.for(\"solid.component-binding\")] = { component: Boom, address: 0 };\nexport function App() { return <Dynamic component={Kid} />; }",
        &[("a U U", "- R")],
    ),
    (
        "K-Dynamic twin: exported, another module may rebind it",
        "import { Dynamic } from \"@solidjs/web\";\nexport function Kid() { S(a); return null; }\nKid.then = () => {};\nexport function App() { return <Dynamic component={Kid} />; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Dynamic calibration: an export list (not claimed)",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nexport { Kid };\nexport function App() { return <Dynamic component={Kid} />; }",
        &[("a U U", "R R")],
    ),
    (
        "K-Dynamic twin: a spread overrides the component",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nfunction Other() { return null; }\nexport function App() { return <Dynamic component={Kid} {...{ component: Other }} />; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Dynamic twin: a sibling rendered first makes it thenable",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nfunction Setup() { Kid.then = () => {}; return null; }\nexport function App() { return <><Setup /><Dynamic component={Kid} /></>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Dynamic twin: a sibling rendered first sets its binding",
        "import { Dynamic } from \"@solidjs/web\";\nfunction Kid() { S(a); return null; }\nfunction Boom() { return null; }\nfunction Setup() { Kid[Symbol.for(\"solid.component-binding\")] = { component: Boom, address: 0 }; return null; }\nexport function App() { return <><Setup /><Dynamic component={Kid} /></>; }",
        &[("a U U", "- R")],
    ),
    (
        "K-Dynamic twin: a var read before its declarator holds undefined (nothing renders)",
        "import { Dynamic } from \"@solidjs/web\";\nconst shown = <Dynamic component={Kid} />;\nvar Kid = function () { S(a); return null; };",
        &[("a U U", "- -")],
    ),
    (
        "K-Dynamic twin: a var in the component read before its declarator",
        "import { Dynamic } from \"@solidjs/web\";\nexport function App() { const v = <Dynamic component={K} />; var K = () => { S(a); return null; }; return v; }",
        &[("a U U", "- -")],
    ),
    (
        "K-Dynamic calibration: a var read after its declarator (not claimed)",
        "import { Dynamic } from \"@solidjs/web\";\nvar Kid = function () { S(a); return null; };\nexport function App() { return <Dynamic component={Kid} />; }",
        &[("a U U", "R R")],
    ),
];

/// Ruling Mount and the consumed fact (`Entries::mount`): what a read of an exported
/// component's returned value runs, `App` rendered by `render`, `renderToString` and a real
/// hydration ([`READ`]), so its value is read. Each key's answer is the one with Mount opted in.
const MOUNT_READS: &[Anchored] = &[
    (
        "Mount a thunk in a returned array is called, a component it renders runs",
        "function Kid() { S(a); return null; }\nexport function App() { return [<p />, () => { S(b); return <Kid />; }]; }",
        &[("a P P", "R R"), ("b P P", "R R")],
    ),
    (
        "Mount what a thunk returns is read: a thunk, a function expression",
        "export function App() { return [<p />, () => () => { S(a); return 1; }, function () { S(b); return 1; }]; }",
        &[("a P P", "R R"), ("b P P", "R R")],
    ),
    (
        "Mount an arrow's expression body, in a fragment of text",
        "export const App = () => [<>x<p /></>, () => { S(a); return 1; }];",
        &[("a P P", "R R")],
    ),
    (
        "Mount twin: a thunk with a parameter (the client skips it, the server calls it)",
        "export function App() { return [<p />, (x) => { S(a); return 1; }]; }",
        &[("a U U", "- R")],
    ),
    (
        "Mount twin: a generator thunk runs none of its body",
        "export function App() { return [<p />, function* () { S(a); }]; }",
        &[("a U U", "- -")],
    ),
    (
        "Mount twin: an earlier thunk throws, the read stops",
        "export function App() { return [<p />, () => t(), () => { S(a); return 1; }]; }",
        &[("a U U", "- -")],
    ),
    (
        "Mount an earlier thunk that completes",
        "export function App() { return [<p />, () => 1, () => { S(a); return 1; }]; }",
        &[("a P P", "R R")],
    ),
    (
        "Mount calibration: an earlier binding read (it may hold a throwing thunk: not claimed)",
        "const x = 1;\nexport function App() { return [<p />, x, () => { S(a); return 1; }]; }",
        &[("a U U", "R R")],
    ),
    (
        "Mount twin: an earlier binding read holds a throwing thunk, the read stops",
        "const f = () => t();\nexport function App() { return [<p />, f, () => { S(a); return 1; }]; }",
        &[("a U U", "- -")],
    ),
    (
        "Mount twin: the return does not complete (a later component throws)",
        "function Boom() { t(); return null; }\nexport function App() { return [() => { S(a); return 1; }, <Boom />]; }",
        &[("a U U", "- -")],
    ),
    (
        "Mount twin: a step before the return throws",
        "export function App() { t(); return [<p />, () => { S(a); return 1; }]; }",
        &[("a U U", "- -")],
    ),
    (
        "Mount twin: a finally block replaces the returned value",
        "export function App() { try { return [<p />, () => { S(a); return 1; }]; } finally { return null; } }",
        &[("a U U", "- -")],
    ),
    (
        "Mount twin: a local component's value dropped (no root)",
        "function Inner() { return [<p />, () => { S(a); return 1; }]; }\nexport function App() { const v = <Inner />; return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "Mount twin: an exported function that is not a component (ruling E)",
        "export function helper() { return [() => { S(a); return 1; }]; }\nexport function App() { return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "K-For a returned For runs its rows",
        "function Kid() { S(b); return null; }\nexport function App() { return <For each={[1, 2]}>{(item) => { S(a); return <Kid />; }}</For>; }",
        &[("b P P", "R R"), ("a P P", "R R")],
    ),
    (
        "K-For keyed false, a function callback, in a fragment",
        "export function App() { return <><p /><For each={[\"x\"]} keyed={false}>{function (item, index) { S(a); return null; }}</For></>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-For a row's value is read: a For, a thunk",
        "export function App() { return <For each={[1]}>{(i) => <For each={[2]}>{(j) => () => { S(a); return 1; }}</For>}</For>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-For twin: a pattern parameter over a null item",
        "export function App() { return <For each={[null]}>{({ x }) => { S(a); return null; }}</For>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-For twin: an each element that throws",
        "export function App() { return <For each={[t()]}>{(i) => { S(a); return null; }}</For>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-For calibration: a keyed function that throws (rows run, is their value read?)",
        "export function App() { return [<For each={[1]} keyed={(x) => t()}>{(i) => 1}</For>, () => { S(a); return 1; }]; }",
        &[("a U U", "R R")],
    ),
    (
        "K-For twin: a spread that empties each",
        "export function App() { return <For each={[...[]]}>{(i) => { S(a); return null; }}</For>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-For holes count, a fallback is never read",
        "export function App() { return <For each={[, ]} fallback={<b />}>{(i) => { S(a); return null; }}</For>; }",
        &[("a P P", "R R")],
    ),
    (
        "K-For twin: a generator row runs none of its body",
        "export function App() { return <For each={[1]}>{function* (i) { S(a); }}</For>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-For calibration: an async row runs up to its first await (not claimed)",
        "export function App() { return <For each={[1]}>{async (i) => { S(a); return null; }}</For>; }",
        &[("a U U", "R R")],
    ),
    (
        "K-For twin: an empty each",
        "export function App() { return <For each={[]}>{(i) => { S(a); return null; }}</For>; }",
        &[("a U U", "- -")],
    ),
    (
        "K-For calibration: an each not a literal list (not claimed)",
        "const list = [1];\nexport function App() { return <For each={list}>{(i) => { S(a); return null; }}</For>; }",
        &[("a U U", "R R")],
    ),
    (
        "K-For twin: a row throws, the read stops",
        "export function App() { return [<For each={[1]}>{(i) => { t(); return 1; }}</For>, () => { S(a); return 1; }]; }",
        &[("a U U", "- -")],
    ),
    (
        "K-For rows that complete, the read goes on",
        "export function App() { return [<For each={[1]}>{(i) => 1}</For>, () => { S(a); return 1; }]; }",
        &[("a P P", "R R")],
    ),
    (
        "K-For calibration: a keyed function (it runs per item: not claimed)",
        "export function App() { return <For each={[1]} keyed={(x) => t()}>{(i) => { S(a); return null; }}</For>; }",
        &[("a U U", "R R")],
    ),
];

/// M14 K-For: a `<For>` tag completes in every build, its rows throwing or not (the shared
/// answer, no premise; `App`'s value dropped, as ever, and a real hydration).
const FOR_TAGS: &[Anchored] = &[
    (
        "K-For the tag completes, its rows throwing",
        "export function App() { const v = <For each={[1]}>{() => t()}</For>; S(a); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "K-For the tag completes at the top level",
        "const v = <For each={[1, 2]} keyed>{(i) => t()}</For>;\nS(a);",
        &[("a P P", "R R")],
    ),
    (
        "K-For twin: a keyed value that throws at the tag",
        "export function App() { const v = <For each={[1]} keyed={t()}>{() => null}</For>; S(a); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "K-For a fallback (never read: its list is not empty)",
        "export function App() { const v = <For each={[1]} fallback={null}>{() => t()}</For>; S(a); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "K-For twin: a non-literal each in a later binding's dead zone",
        "export function App() { const v = <For each={late}>{() => null}</For>; S(a); const late = [1]; return <p />; }",
        &[("a U U", "- -")],
    ),
];

/// M14 K-Provider: the contexts the [`PROVIDER_READS`] probes share (after [`T`]): `C` with a
/// default, `D` with none; `Kid` marked, `Uses` reading `C`, `Boom` throwing.
const PROVIDER_HEAD: &str = "import { createContext, useContext } from \"solid-js\";\nconst C = createContext(0);\nconst D = createContext();\nfunction Kid() { S(k); return null; }\nfunction Boom() { return t(); }\n";

/// M14 K-Provider under ruling Mount (`App` rendered by `render`, `renderToString` and a real
/// hydration: its value read), each beside its twins.
const PROVIDER_READS: &[Anchored] = &[
    (
        "K-Provider a provider returned runs its children, under its owner (P1 past useContext)",
        "function Uses() { S(a); useContext(C); S(b); return null; }\nexport function App() { return <C value={1}><Uses /></C>; }",
        &[("k U U", "- -"), ("a P P", "R R"), ("b P P", "R R")],
    ),
    (
        "K-Provider no default, no value; text, a native element holding the tag",
        "export function App() { return <D>text<div><Kid /></div></D>; }",
        &[("k P P", "R R")],
    ),
    (
        "K-Provider the children an exported wrapper is given",
        "export function App(props) { return <C value={2}>{(S(a), props.children)}</C>; }",
        &[("k U U", "- -"), ("a P P", "R R")],
    ),
    (
        "K-Provider nested providers, useContext of both",
        "const E = createContext(5);\nfunction Uses() { useContext(C); useContext(E); S(a); return null; }\nexport function App() { return <C value={1}><E value={2}><Uses /></E></C>; }",
        &[("k U U", "- -"), ("a P P", "R R")],
    ),
    (
        "K-Provider a thunk child is called by the read",
        "export function App() { return <C value={1}>{() => { S(a); return <Kid />; }}</C>; }",
        &[("k P P", "R R"), ("a P P", "R R")],
    ),
    (
        "K-Provider the read completes, the part after it is read",
        "export function App() { return [<C value={1}><p /></C>, () => { S(a); return 1; }]; }",
        &[("k U U", "- -"), ("a P P", "R R")],
    ),
    (
        "K-Provider twin: a component child may throw, the part after it is not read",
        "export function App() { return [<C value={1}><Kid /></C>, () => { S(a); return 1; }]; }",
        &[("k P P", "R R"), ("a U U", "R R")],
    ),
    (
        "K-Provider twin: a value that throws",
        "export function App() { return <C value={t()}><Kid /></C>; }",
        &[("k U U", "- -")],
    ),
    (
        "K-Provider twin: a child that throws before the tag",
        "export function App() { return <C value={1}><Boom /><Kid /></C>; }",
        &[("k U U", "- -")],
    ),
    (
        "K-Provider twin: a child that throws before a nested provider",
        "export function App() { return <C value={1}><Boom /><D><Kid /></D></C>; }",
        &[("k U U", "- -")],
    ),
    (
        "K-Provider twin: a provider under a condition",
        "const flag = Math.random() > 2;\nexport function App() { return flag ? <C value={1}><Kid /></C> : null; }",
        &[("k U U", "- -")],
    ),
    (
        "K-Provider twin: returned under a condition",
        "const flag = Math.random() > 2;\nexport function App() { if (flag) return <C value={1}><Kid /></C>; return null; }",
        &[("k U U", "- -")],
    ),
    (
        "K-Provider calibration: inside a For's row (not read)",
        "export function App() { return <For each={[1]}>{() => <C value={1}><Kid /></C>}</For>; }",
        &[("k U U", "R R")],
    ),
    (
        "K-Provider calibration: a spread",
        "export function App() { return <C {...{ value: 1 }}><Kid /></C>; }",
        &[("k U U", "R R")],
    ),
    (
        "K-Provider calibration: a second prop",
        "export function App() { return <C value={1} other={2}><Kid /></C>; }",
        &[("k U U", "R R")],
    ),
    (
        "K-Provider calibration: a children attribute",
        "export function App() { return <C value={1} children={<Kid />} />; }",
        &[("k U U", "R R")],
    ),
    (
        "K-Provider twin: Ctx.Provider (no such member in 2.0)",
        "export function App() { return <C.Provider value={1}><Kid /></C.Provider>; }",
        &[("k U U", "- -")],
    ),
    (
        "K-Provider twin: a createContext not Solid's",
        "import { createContext as foreign } from \"@TESTS@/foreign-stub.ts\";\nconst X = foreign(0);\nexport function App() { return <X value={1}><Kid /></X>; }",
        &[("k U U", "- -")],
    ),
    (
        "K-Provider calibration: an exported context",
        "export const X = createContext(0);\nexport function App() { return <X value={1}><Kid /></X>; }",
        &[("k U U", "R R")],
    ),
    (
        "K-Provider calibration: a context referenced otherwise",
        "const X = createContext(0);\nexport const alias = X;\nexport function App() { return <X value={1}><Kid /></X>; }",
        &[("k U U", "R R")],
    ),
    (
        "K-Provider calibration: a context created in the component",
        "export function App() { const X = createContext(0); return <X value={1}><Kid /></X>; }",
        &[("k U U", "R R")],
    ),
    (
        "K-Provider twin: a const named like a context, not one",
        "const ThemeContext = Object.assign((p) => null, {});\nexport function App() { return <ThemeContext value={1}><Kid /></ThemeContext>; }",
        &[("k U U", "- -")],
    ),
];

/// M14 K-Provider: a provider's tag completes in every build (the shared answer, no premise;
/// `App`'s value dropped, as ever, and a real hydration): its children never run there.
const PROVIDER_TAGS: &[Anchored] = &[
    (
        "K-Provider the tag completes; its children, dropped, never run",
        "export function App() { const v = <C value={1}><Boom /><Kid /></C>; S(a); return <p />; }",
        &[("k U U", "- -"), ("a P P", "R R")],
    ),
    (
        "K-Provider the tag completes at the top level",
        "const v = <C value={1}><Kid /></C>;\nS(a);",
        &[("k U U", "- -"), ("a P P", "R R")],
    ),
    (
        "K-Provider twin: a value that throws at the tag",
        "export function App() { const v = <C value={t()}><Kid /></C>; S(a); return <p />; }",
        &[("k U U", "- -"), ("a U U", "- -")],
    ),
    (
        "K-Provider twin: a value in a later binding's dead zone (read at the tag)",
        "export function App() { const v = <C value={late} />; S(a); let late = 1; return <p />; }",
        &[("k U U", "- -"), ("a U U", "- -")],
    ),
];

/// Ruling Mount's residual: an importer that drops the value. Each key's answers (the shared
/// one every rule and fact F2 read, then the one with Mount opted in) and runtime.
type Dropped = (
    &'static str,
    &'static str,
    Footers,
    &'static [(&'static str, &'static str, &'static str)],
);

/// What Mount grants where the value is dropped: never observed (vacuous), never in the shared
/// answer.
const DROPS: &[Dropped] = &[
    (
        "Mount dropped: created in a root",
        "export function App() { return [<p />, () => { S(a); return 1; }, <For each={[1]}>{(i) => { S(b); return null; }}</For>]; }",
        DROP,
        &[("a U U", "a P P", "- -"), ("b U U", "b P P", "- R")],
    ),
    (
        "Mount dropped: a parent reads its children and drops them",
        "export function App() { return [<p />, () => { S(a); return 1; }, <For each={[1]}>{(i) => { S(b); return null; }}</For>]; }",
        Footers {
            client: PEEK_FOOTER,
            server: PEEK_FOOTER,
            hydrates: false,
            ..DROP
        },
        &[("a U U", "a P P", "- -"), ("b U U", "b P P", "- R")],
    ),
    (
        "Mount dropped: a later sibling throws under Errored",
        "export function App() { return [<p />, () => { S(a); return 1; }, <For each={[1]}>{(i) => { S(b); return null; }}</For>]; }",
        Footers {
            client: ERRORED_FOOTER,
            server: ERRORED_SERVER_FOOTER,
            hydrates: false,
            ..DROP
        },
        &[("a U U", "a P P", "- -"), ("b U U", "b P P", "- R")],
    ),
    (
        "Mount behind an importer's lazy: read in a later flush",
        "export function App() { return [<p />, () => { S(a); return 1; }, <For each={[1]}>{(i) => { S(b); return null; }}</For>]; }",
        Footers {
            client: LAZY_FOOTER,
            server: READ_SERVER_FOOTER,
            hydrates: false,
            ..DROP
        },
        &[("a U U", "a P P", "R R"), ("b U U", "b P P", "R R")],
    ),
    (
        "K-Provider calibration (follows P0, not claimed): an element child, a function child of length 0 or 1",
        "import { createContext } from \"solid-js\";\nconst Ctx = createContext(0);\nfunction Kid() { S(a); return null; }\nfunction Fn() { S(b); return null; }\nfunction Arg() { S(c); return null; }\nexport function App() { return [<Ctx value={1}><Kid /></Ctx>, <Ctx value={2}>{() => <Fn />}</Ctx>, <Ctx value={3}>{(x) => <Arg />}</Ctx>]; }",
        READ,
        &[
            ("a U U", "a P P", "R R"),
            ("b U U", "b U U", "R R"),
            ("c U U", "c U U", "- R"),
        ],
    ),
    (
        "K-Provider calibration: dropped, its children never run (lazy in every build)",
        "import { createContext } from \"solid-js\";\nconst Ctx = createContext(0);\nfunction Kid() { S(a); return null; }\nexport function App() { const v = <Ctx value={1}><Kid /></Ctx>; return <p />; }",
        READ,
        &[("a U U", "a U U", "- -")],
    ),
];

/// Runs [`DROPS`]: the shared answer is `U` wherever the marker did not run everywhere, and
/// both answers and the runtime are as declared.
fn check_dropped(probes: &[Dropped]) {
    let mut failures = Vec::new();
    let mut table = Vec::new();
    for (name, body, footers, declared) in probes {
        let (source, keys) = source(&format!("{T}{body}"));
        let prepared = vec![((*name).to_owned(), source.clone(), keys.clone())];
        let runs = run_with(&prepared, *footers);
        let shared = answers(&source, Fact::Executes);
        let mounted = answers(&source, Fact::Mounted);
        for (index, key) in keys.iter().enumerate() {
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
            let client = side(&|run| vec![&run.client, &run.hydrate]);
            let server = side(&|run| vec![&run.server]);
            let observed = format!("{client} {server}");
            let (want_shared, want_mounted, want_runtime) = declared[index];
            let fields: Vec<&str> = shared[index].split(' ').collect();
            if (fields[1] == "P" && client != "R") || (fields[2] == "P" && server != "R") {
                failures.push(format!("{name} `{key}`: the shared answer {} where it did not run everywhere ({observed})", shared[index]));
            }
            if shared[index] != want_shared
                || mounted[index] != want_mounted
                || observed != want_runtime
            {
                failures.push(format!(
                    "{name} `{key}`: shared {} mount {} ran {observed}, declared {want_shared} / {want_mounted} / {want_runtime}: {runs:?}",
                    shared[index], mounted[index]
                ));
            }
            table.push(format!(
                "{name} `{key}` | shared {} | mount {} | runtime {observed}",
                shared[index], mounted[index]
            ));
        }
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Runs [`ANCHORS`]: every declared answer and runtime holds, and every `P` ran in every run of
/// its side.
fn check_anchors() {
    check_anchored(ANCHORS);
}

/// Runs `probes` as [`ANCHORS`] are run.
fn check_anchored(probes: &[Anchored]) {
    check_anchored_with(probes, Fact::Anchors, DROP_REHYDRATE);
}

/// [`check_anchored`], asking `fact`, `App` rendered by `footers`.
fn check_anchored_with(probes: &[Anchored], fact: Fact, footers: Footers) {
    // `foreign-stub.ts` is beside this file.
    let tests = concat!(env!("CARGO_MANIFEST_DIR"), "/tests");
    let prepared: Vec<(String, String, Vec<String>)> = probes
        .iter()
        .map(|(name, body, _)| {
            let (source, keys) = source(&format!("{T}{body}").replace("@TESTS@", tests));
            ((*name).to_owned(), source, keys)
        })
        .collect();
    let ran = run_with(&prepared, footers);
    let mut failures = Vec::new();
    let mut table = Vec::new();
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
    answers_with(source, fact, Known::Unknown)
}

/// [`answers`] where the host attests `hydratable` (S2: `Known(false)`, output that never
/// hydrates).
fn answers_with(source: &str, fact: Fact, hydratable: Known<bool>) -> Vec<String> {
    answers_hosted(source, fact, hydratable, false)
}

/// [`answers_with`], with `vite` the host attesting Vite (`RenderConfig::vite_env`: ruling L+'s
/// loader, which rethrows a module's failed evaluation).
fn answers_hosted(source: &str, fact: Fact, hydratable: Known<bool>, vite: bool) -> Vec<String> {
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
                        Fact::Mounted => {
                            cx.executes_entries(
                                span,
                                build,
                                Entries {
                                    mount: true,
                                    ..Entries::default()
                                },
                            )
                            .0 == Exec::Proven
                        }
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
        hydratable,
        // A compile's own options: the marker and built-ins are attested (M4).
        static_marker: Known::Known(AnalysisOptions::default().static_marker.to_owned()),
        built_ins: Known::Known(AnalysisOptions::default().built_ins.to_vec()),
        vite_env: if vite {
            Known::Known(true)
        } else {
            Known::Unknown
        },
        // The twin's program is the module and Solid 2.0.4: no instrumentation hook beyond what
        // the module itself reaches (`uninstrumented`, second re-review of B).
        uninstrumented: solid_semantic::host::Uninstrumented::PROVEN,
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
    static MOUNTED: Ask = Ask(Fact::Mounted);
    let probe: &'static Ask = match fact {
        Fact::Completes => &COMPLETES,
        Fact::Executes => &EXECUTES,
        Fact::Anchors => &ANCHORED,
        Fact::Mounted => &MOUNTED,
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
    run_with(probes, DROP)
}

/// [`run`], `App` rendered by `footers`; with `footers.hydrates` a real hydration too: the
/// SSR hydratable build renders `App` to a string, and the DOM hydratable build hydrates it.
fn run_with(probes: &[(String, String, Vec<String>)], footers: Footers) -> Vec<Ran> {
    let rehydrate = footers.hydrates;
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
            if footers.vite {
                case["vite"] = true.into();
            }
            if footers.esm {
                case["esm"] = true.into();
            }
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

/// S2 (`createUniqueId()` of `solid-js`, and its template conversion): `(name, body, [(facts,
/// runtime)])` per key. `facts` is `key c s c s`: `executes` in the client and server builds
/// where the host attests output that never hydrates (`hydratable: false`), then where it
/// attests nothing. `runtime` is `dom hydration server`: the DOM build's runs (`R` all ran,
/// `~` some, `-` none), the DOM hydratable build's with a real hydration of the SSR hydratable
/// build's markup (only where the server rendered some), the SSR builds' (plain, which
/// renders `App` under a `createRoot` with no id, and hydratable, under `renderToString`).
const UNIQUE_IDS: &[Anchored] = &[
    (
        "S2 a template of createUniqueId() in a component",
        "import { createUniqueId } from \"solid-js\";\nexport function App() { const id = `x-${createUniqueId()}`; S(a); return <p id={id} />; }",
        &[("a P U U U", "R R ~")],
    ),
    (
        "S2 createUniqueId() bare and twice, in a local component",
        "import { createUniqueId } from \"solid-js\";\nfunction Row() { const a = createUniqueId(); const b = `${createUniqueId()}-label`; S(a); return <i id={a} />; }\nexport function App() { return <div><Row /></div>; }",
        &[("a P U U U", "R R ~")],
    ),
    // Outside an owner: the client build's fresh render still counts; the server build throws
    // (`createUniqueId cannot be used outside of a reactive context`).
    (
        "S2 createUniqueId() at module scope, no owner",
        "import { createUniqueId } from \"solid-js\";\nconst id = createUniqueId(); S(a);",
        &[("a P U U U", "R R -")],
    ),
    // A hydrating client needs an owner (`getNextContextId cannot be used under non-hydrating
    // context`): `runWithOwner(null, …)` here; a module a `lazy` loads during hydration, at its
    // top level. Never proven where hydration is not ruled out (and `runWithOwner` is not
    // followed at all).
    (
        "S2 twin: no owner while hydrating",
        "import { createUniqueId, runWithOwner } from \"solid-js\";\nexport function App() { if (!isServer) runWithOwner(null, () => { const id = createUniqueId(); S(a); }); return <p />; }",
        &[("a U U U U", "R ~ -")],
    ),
    // A user `createRoot` under a real hydration gets an id (`hydratedCreateRoot`): it completes.
    (
        "S2 under a user createRoot (not followed)",
        "import { createUniqueId } from \"solid-js\";\nfunction Inner() { const id = createUniqueId(); S(a); return <p id={id} />; }\nexport function App() { return createRoot(() => <Inner />); }",
        &[("a U U U U", "R R ~")],
    ),
    (
        "S2 twin: a namespace member",
        "solid.createUniqueId(); S(a);",
        &[("a U U U U", "R R -")],
    ),
    (
        "S2 twin: an optional call",
        "import { createUniqueId } from \"solid-js\";\ncreateUniqueId?.(); S(a);",
        &[("a U U U U", "R R -")],
    ),
    (
        "S2 twin: an argument",
        "import { createUniqueId } from \"solid-js\";\n(createUniqueId as any)(1); S(a);",
        &[("a U U U U", "R R -")],
    ),
    (
        "S2 twin: a shadowed createUniqueId converted",
        "((createUniqueId) => `x-${createUniqueId()}`)(() => ({ toString() { throw new Error(\"s\"); } })); S(a);",
        &[("a U U U U", "- - -")],
    ),
    (
        "S2 twin: createUniqueId of another module",
        "import { pair as createUniqueId } from \"@TESTS@/foreign-stub.ts\";\nconst id = `x-${createUniqueId()}`; S(a);",
        &[("a U U U U", "R R R")],
    ),
];

/// [`UNIQUE_IDS`]: each declared fact and runtime holds, and every `P` ran in its build's
/// every run: with `hydratable: false` the DOM build's (and the server's); unattested, a
/// real hydration's too.
fn check_unique_ids() {
    let tests = concat!(env!("CARGO_MANIFEST_DIR"), "/tests");
    let prepared: Vec<(String, String, Vec<String>)> = UNIQUE_IDS
        .iter()
        .map(|(name, body, _)| {
            let (source, keys) = source(&body.replace("@TESTS@", tests));
            ((*name).to_owned(), source, keys)
        })
        .collect();
    let ran = run_with(&prepared, DROP_REHYDRATE);
    let mut failures = Vec::new();
    let mut table = Vec::new();
    let mut proven = 0;
    for (index, ((name, _, declared), (_, source, keys))) in
        UNIQUE_IDS.iter().zip(&prepared).enumerate()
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
        let fresh = answers_with(source, Fact::Executes, Known::Known(false));
        let unattested = answers(source, Fact::Executes);
        let found: Vec<String> = fresh
            .iter()
            .zip(&unattested)
            .map(|(fresh, unattested)| {
                format!(
                    "{fresh} {}",
                    &unattested[unattested.find(' ').unwrap() + 1..]
                )
            })
            .collect();
        let facts: Vec<&str> = declared.iter().map(|(fact, _)| *fact).collect();
        if found != facts {
            failures.push(format!(
                "{name}: the fact says {found:?}, declared {facts:?}"
            ));
        }
        for ((key, answer), (_, runtime)) in keys.iter().zip(&found).zip(declared.iter()) {
            let mark = format!("s:{key}");
            let side = |lists: &dyn Fn(&Ran) -> Vec<&Vec<String>>| {
                let hits: Vec<bool> = runs
                    .iter()
                    .flat_map(|run| lists(run).into_iter().map(|list| list.contains(&mark)))
                    .collect();
                if hits.iter().all(|hit| *hit) {
                    "R"
                } else if hits.iter().any(|hit| *hit) {
                    "~"
                } else {
                    "-"
                }
            };
            let dom = side(&|run| vec![&run.client]);
            let hydrated = side(&|run| {
                let mut lists = vec![&run.hydrate];
                if run.ssr.iter().any(|mark| mark.starts_with("html:")) {
                    lists.push(&run.rehydrate);
                }
                lists
            });
            let server = side(&|run| vec![&run.server, &run.ssr]);
            let fields: Vec<&str> = answer.split(' ').collect();
            proven += fields[1..].iter().filter(|field| **field == "P").count();
            // `hydratable: false`: the DOM build's runs judge the client build.
            let wrong = (fields[1] == "P" && dom != "R")
                || (fields[2] == "P" && server != "R")
                // Unattested: a hydrating client is the client build too.
                || (fields[3] == "P" && (dom != "R" || hydrated != "R"))
                || (fields[4] == "P" && server != "R");
            if wrong {
                failures.push(format!(
                    "{name} `{key}`: proven ({answer}) where it did not run: dom {dom} hydrated {hydrated} server {server}: {runs:?}"
                ));
            }
            let observed = format!("{dom} {hydrated} {server}");
            if observed != *runtime {
                failures.push(format!(
                    "{name} `{key}`: ran {observed}, declared {runtime}: {runs:?}"
                ));
            }
            table.push(format!(
                "{name} `{key}` | fact {answer} | runtime dom {dom} hydrated {hydrated} server {server}"
            ));
        }
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(proven >= 3, "{proven} proven answers");
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn unique_ids_hold_at_runtime() {
    check_unique_ids();
}

/// [`FOOTER`], marking `loaded` first: the module's body completed.
const LOADED_FOOTER: &str = "\nimport { createComponent as __cc, createRoot as __cr, flush as __fl } from \"solid-js\";\ntry { m(\"loaded\"); if (typeof App === \"function\") { __cr(() => __cc(App, {})); __fl(); } } catch (__e) {} finally { globalThis.done = new Promise((resolve) => setTimeout(resolve, 0)).then(() => { @MARKS@ }); }\n";

/// Ruling L+ (name, whether the host attests Vite, body after [`HEADER`] and [`T`], each key's
/// answer and runtime as [`Anchored`]'s): where nothing can read the module's bindings once its
/// body fails (Vite attested, Solid's renderer, no import cycle: `CheckCx::sealed`) and D2
/// proves no certain throw at load, an importer rendering the export implies every top-level
/// step completed normally: an `await` (fulfilled), a global's read, a conversion, a call the
/// list does not prove. Where a step does throw, the module never loads and nothing renders the
/// export: the `Proven` is vacuous (runtime `-`, the module's `loaded` mark absent in every run
/// of that side), never observed false. The twins: D2's certain throw (W7: the two agree), an
/// import of a module of the project (a cycle), no Vite attested (webpack hands a later import
/// a failed module's exports), the module's own code after the `await` (no entry of L+).
type Loaded = (
    &'static str,
    bool,
    &'static str,
    &'static [(&'static str, &'static str)],
);

const LOADED: &[Loaded] = &[
    (
        "L+ a top-level await",
        true,
        "await Promise.resolve();\nexport function App() { S(a); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "L+ a global constructed, read, converted; Solid's calls",
        true,
        "const fmt = new Intl.NumberFormat(\"en-US\");\nconst x = 1;\nconst label = String(x) + Error.name;\nconst C = solid.createContext();\nsolid.getOwner();\nawait Promise.resolve(fmt);\nexport function App() { S(a); return <p title={label} />; }",
        &[("a P P", "R R")],
    ),
    (
        "L+ document read at the top level: vacuous on the server (the module never loads)",
        true,
        "const el = document.getElementById(\"x\");\nexport function App() { S(a); return <p />; }",
        &[("a P P", "R -")],
    ),
    (
        "L+ an exported component's reads of bindings declared after the await",
        true,
        "await Promise.resolve();\nconst late = { k: 1 };\nexport function App() { const v = late; S(a); return <p />; }",
        &[("a P P", "R R")],
    ),
    (
        "L+ twin: D2's certain throw after the await (W7)",
        true,
        "await Promise.resolve();\n// @ts-ignore\nnull.x;\nexport function App() { S(a); return <p />; }",
        &[("a U U", "- -")],
    ),
    // A throw D2 does not prove (a binding's member, not a literal's): vacuous, the module never
    // loads and nothing renders the export (ruling L+'s premise; never observed false).
    (
        "L+ a throw D2 does not see: vacuous",
        true,
        "await Promise.resolve();\nconst n: any = null;\nn.x;\nexport function App() { S(a); return <p />; }",
        &[("a P P", "- -")],
    ),
    (
        "L+ twin: a throw statement",
        true,
        "await Promise.resolve();\nthrow new Error(\"load\");\nexport function App() { S(a); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "L+ twin: a local function that never completes",
        true,
        "function boom() { throw new Error(\"load\"); }\nawait Promise.resolve();\nboom();\nexport function App() { S(a); return <p />; }",
        &[("a U U", "- -")],
    ),
    (
        "L+ twin: a module of the project imported (an import cycle may run first)",
        true,
        "import { rgb } from \"@TESTS@/foreign-stub.ts\";\nawait Promise.resolve();\nexport function App() { S(a); return <p title={rgb(\"x\")} />; }",
        &[("a U U", "R R")],
    ),
    (
        "L+ twin: no Vite attested (webpack 5's default hands on a failed module's exports)",
        false,
        "await Promise.resolve();\nexport function App() { S(a); return <p />; }",
        &[("a U U", "R R")],
    ),
    (
        "L+ twin: the module's own code after the await is no exported entry's",
        true,
        "await Promise.resolve();\nS(a);\nexport function App() { S(b); return <p />; }",
        &[("a U U", "R R"), ("b P P", "R R")],
    ),
];

/// Runs [`LOADED`]: every declared answer and runtime holds, and every `P` ran in every run of
/// its side, or the module's body completed in none of them (a vacuous answer).
fn check_loaded(probes: &[Loaded]) {
    let tests = concat!(env!("CARGO_MANIFEST_DIR"), "/tests");
    let mut failures = Vec::new();
    let mut table = Vec::new();
    for vite in [false, true] {
        let group: Vec<&Loaded> = probes.iter().filter(|probe| probe.1 == vite).collect();
        let prepared: Vec<(String, String, Vec<String>)> = group
            .iter()
            .map(|(name, _, body, _)| {
                let (source, keys) = source(&format!("{T}{body}").replace("@TESTS@", tests));
                ((*name).to_owned(), source, keys)
            })
            .collect();
        let footers = Footers {
            client: LOADED_FOOTER,
            server: LOADED_FOOTER,
            vite,
            esm: true,
            ..DROP
        };
        let ran = run_with(&prepared, footers);
        for (index, ((name, _, _, declared), (_, source, keys))) in
            group.iter().zip(&prepared).enumerate()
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
            let found = answers_hosted(source, Fact::Executes, Known::Unknown, vite);
            let facts: Vec<&str> = declared.iter().map(|(fact, _)| *fact).collect();
            if found != facts {
                failures.push(format!(
                    "{name}: the fact says {found:?}, declared {facts:?}"
                ));
            }
            // Each side's runs: the client builds (DOM, DOM hydratable), the server build.
            let side = |mark: &str, server: bool| {
                let hits: Vec<bool> = runs
                    .iter()
                    .flat_map(|run| {
                        let lists = if server {
                            vec![&run.server]
                        } else {
                            vec![&run.client, &run.hydrate]
                        };
                        lists
                            .into_iter()
                            .map(|list| list.iter().any(|m| m == mark))
                            .collect::<Vec<_>>()
                    })
                    .collect();
                if hits.iter().all(|hit| *hit) {
                    "R"
                } else if hits.iter().any(|hit| *hit) {
                    "~"
                } else {
                    "-"
                }
            };
            for ((key, answer), (_, runtime)) in keys.iter().zip(&found).zip(declared.iter()) {
                let mark = format!("s:{key}");
                let client = side(&mark, false);
                let server = side(&mark, true);
                let fields: Vec<&str> = answer.split(' ').collect();
                for (field, ran, on_server, label) in [
                    (fields[1], client, false, "client"),
                    (fields[2], server, true, "server"),
                ] {
                    if field == "P" && ran != "R" && side("loaded", on_server) != "-" {
                        failures.push(format!(
                            "{name} `{key}`: proven in the {label} build where it did not run everywhere, and the module loaded: {runs:?}"
                        ));
                    }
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
    }
    eprintln!("{}", table.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn loaded_modules_hold_at_runtime() {
    check_loaded(LOADED);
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

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn merge_and_omit_hold_at_runtime() {
    check_anchored(VIEWS);
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn use_context_holds_at_runtime() {
    check_anchored(CONTEXTS);
}

/// #331: TypeScript erases ambient (`declare`) code, initializers and all (a type error a
/// build that skips type-checking compiles: `// @ts-nocheck` here). Compiled by this compiler,
/// no marker in it runs in any build, while the same code not declared does (the twins); the
/// fact proves none of the first, whatever it proves of the second.
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn declare_code_never_runs() {
    // What the fact claimed before #331 (the module completes: nothing before these stops it),
    // then the other erased forms.
    let erased = "declare const y = (S(b), 1);\ndeclare const k = createMemo(() => { S(k); return 1; });\nfunction Row() { S(c); return null; }\nexport function App() { declare const m = createMemo(() => { S(d); return 1; }); declare const z = <Row />; return <p />; }\nexport declare const Other = () => { S(o); return null; };";
    let forms = "function f() { S(a); return 1; }\ndeclare const x = f();\ndeclare enum E { A = (S(e), 1) }\ndeclare module \"m\" { S(g); }\ndeclare global { S(h); }\ndeclare class C { static { S(i); } }\nclass D { declare [(S(j), \"k\")]: number; }\nfunction o2(a = (S(l), 1)): void;\nfunction o2(a = 2) {}\no2();";
    // The twins: the second's facts prove each marker (the first's call of `f`, whose marker
    // writes a module binding, stops the module's chain).
    let twin = "function f() { S(a); return 1; }\nconst x = f();";
    let proven = "const y = (S(b), 1);\nconst k = createMemo(() => { S(k); return 1; });\nfunction Row() { S(c); return null; }\nexport function App() { const m = createMemo(() => { S(d); return 1; }); const z = <Row />; return <p />; }";
    let prepared: Vec<(String, String, Vec<String>)> = [
        ("#331 declared", erased),
        ("#331 declared, other forms", forms),
        ("#331 twin", twin),
        ("#331 twin, proven", proven),
    ]
    .iter()
    .map(|(name, body)| {
        let (source, keys) = source(body);
        (
            (*name).to_owned(),
            format!("// @ts-nocheck\n{source}"),
            keys,
        )
    })
    .collect();
    let ran = run(&prepared);
    let mut failures = Vec::new();
    for (index, (name, source, keys)) in prepared.iter().enumerate() {
        let runs = &ran[index * ENVIRONMENTS.len()..(index + 1) * ENVIRONMENTS.len()];
        let declared = index < 2;
        for run in runs {
            if run
                .errors
                .iter()
                .any(|error| error.starts_with("bundle") || error.contains("compile:"))
            {
                failures.push(format!("{name}: {:?}", run.errors));
            }
        }
        let found = answers(source, Fact::Executes);
        for (key, answer) in keys.iter().zip(&found) {
            let mark = format!("s:{key}");
            let hits = |run: &Ran| {
                [&run.client, &run.hydrate, &run.server]
                    .iter()
                    .filter(|marks| marks.contains(&mark))
                    .count()
            };
            let total: usize = runs.iter().map(hits).sum();
            if declared {
                if total != 0 {
                    failures.push(format!("{name} `{key}`: erased code ran ({total} builds)"));
                }
                if answer != &format!("{key} U U") {
                    failures.push(format!("{name} `{key}`: the fact says {answer}"));
                }
            } else if total != runs.len() * 3 || (index == 3 && answer != &format!("{key} P P")) {
                failures.push(format!(
                    "{name} `{key}`: the twin ran in {total} of {} builds, the fact says {answer}",
                    runs.len() * 3
                ));
            }
            eprintln!("{name} `{key}` | fact {answer} | ran in {total} builds");
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn children_reads_hold_at_runtime() {
    check_anchored(WAKES);
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn inserted_children_reads_hold_at_runtime() {
    check_anchored(INSERTS);
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn truthy_shows_hold_at_runtime() {
    check_anchored(SHOWS);
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn dynamic_components_hold_at_runtime() {
    check_anchored(DYNAMICS);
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
        hydrates: true,
        vite: false,
        esm: false,
    };
    let ran = run_with(&prepared, footers);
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

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn mount_reads_hold_at_runtime() {
    check_anchored_with(MOUNT_READS, Fact::Mounted, READ);
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn provider_reads_hold_at_runtime() {
    let probes: Vec<Anchored> = PROVIDER_READS
        .iter()
        .map(|(name, body, declared)| {
            let body: &'static str = Box::leak(format!("{PROVIDER_HEAD}{body}").into_boxed_str());
            (*name, body, *declared)
        })
        .collect();
    check_anchored_with(&probes, Fact::Mounted, READ);
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn provider_tags_complete_at_runtime() {
    let probes: Vec<Anchored> = PROVIDER_TAGS
        .iter()
        .map(|(name, body, declared)| {
            let body: &'static str = Box::leak(format!("{PROVIDER_HEAD}{body}").into_boxed_str());
            (*name, body, *declared)
        })
        .collect();
    check_anchored(&probes);
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn for_tags_complete_at_runtime() {
    check_anchored(FOR_TAGS);
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn throwing_for_row_can_halt_first_flush() {
    check_anchored_with(
        &[(
            "F1-S a returned For throws before the first flush applies a queued effect",
            "export function App() { createEffect(() => 1, () => { S(a); }); return <For each={[1]}>{() => t()}</For>; }",
            &[("a U U", "- -")],
        )],
        Fact::Executes,
        READ,
    );
}

/// Fact F1-S: `render` reads the returned value in a render effect at the first flush, before
/// the queued user effects; a thunk there that throws halts the runtime
/// (`Completion::read_runs_code`).
#[test]
#[ignore = "needs Node and `pnpm install`"]
fn throwing_returned_thunk_halts_first_flush() {
    check_anchored_with(
        &[
            (
                "F1-S a returned thunk throws before the first flush applies a queued effect",
                "export function App() { createEffect(() => 1, () => { S(a); }); return [<p />, () => t()]; }",
                &[("a U U", "- -")],
            ),
            (
                "F1-S twin: a thunk in a returned fragment; a binding holding one",
                "export function App() { createEffect(() => 1, () => { S(a); }); const f = () => t(); return <><p />{f}</>; }",
                &[("a U U", "- -")],
            ),
            (
                "F1-S twin: an inert returned value",
                "export function App() { createEffect(() => 1, () => { S(a); }); return [<p />, <>text<b /></>, true ? <i /> : null, false && <u />]; }",
                &[("a P U", "R -")],
            ),
        ],
        Fact::Executes,
        READ,
    );
}

#[test]
#[ignore = "needs Node and `pnpm install`"]
fn mount_dropped_values_are_vacuous() {
    check_dropped(DROPS);
}

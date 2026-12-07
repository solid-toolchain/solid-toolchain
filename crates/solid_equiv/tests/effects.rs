//! The effects oracle (`solid_semantic::effects`, research C5) against Node: every construct
//! the oracle calls pure, run in a realm whose built-ins are hostile (`runner/effects.cjs`:
//! every prototype key a construct could reach an accessor that records, every proxy trap
//! recorded, `Promise` replaced, the global object's prototype a proxy), must record nothing
//! and complete. Every construct it says runs code, and of which kind, is run too: a hook must
//! fire (the kind is real), except where the answer is knowingly conservative.
//!
//! Needs Node, like the harness's other tests.
#![cfg(feature = "harness")]

use oxc_allocator::Allocator;
use oxc_ast::ast::{Expression, Function, Statement, WithStatement};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::scope::ScopeFlags;
use solid_equiv::runner_dir;
use solid_kernel::Document;
use solid_semantic::effects::{Allow, Context, Effect, Kind, Oracle, Runs};
use solid_semantic::modes::Run;

/// What the runtime must show.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Seen {
    /// No hook fires, and the probe completes.
    Nothing,
    /// A hook fires, or the probe throws.
    Fires,
    /// The oracle's answer is conservative here: nothing is required.
    Conservative,
}

struct Probe {
    setup: &'static str,
    body: &'static str,
    /// A classic script (`body` is the whole script), else the body of
    /// `async function probe(a, b, o, p, f, g, arr, H, k)`.
    script: bool,
    /// The question counts a suspension (`Oracle::suspends`).
    suspends: bool,
    /// The range asked about.
    query: Query,
    /// The question accepts every member read (`Oracle::allow`).
    allow_getter: bool,
    /// The oracle's answer: `None` for pure.
    kind: Option<Kind>,
    seen: Seen,
    /// The hook that must fire first: the answer's step is the first that runs code.
    first: Option<&'static str>,
}

/// The range a probe asks about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Query {
    /// The body of the first function named `probe`, at any depth, else the program.
    Probe,
    /// The body of the first `with` statement.
    WithBody,
}

const fn pure(body: &'static str) -> Probe {
    Probe {
        setup: "",
        body,
        script: false,
        suspends: false,
        query: Query::Probe,
        allow_getter: false,
        kind: None,
        seen: Seen::Nothing,
        first: None,
    }
}

fn pure_script(body: &'static str) -> Probe {
    Probe {
        script: true,
        ..pure(body)
    }
}

const fn runs(body: &'static str, kind: Kind) -> Probe {
    Probe {
        setup: "",
        body,
        script: false,
        suspends: false,
        query: Query::Probe,
        allow_getter: false,
        kind: Some(kind),
        seen: Seen::Fires,
        first: None,
    }
}

fn probes() -> Vec<Probe> {
    let global = |name: &str| Kind::Global(name.into());
    vec![
        // The confident core.
        pure("1; 'a'; null; true; 10n; /x/;"),
        pure("a; b; let x = 1; x; const y = x, z = y; z;"),
        pure("(function named() {}); (() => 1); function h() {} h;"),
        pure("`a${1}b${'c'}${null}${true}${10n}`;"),
        pure("typeof a; typeof o; void a; !a; !o; a === b; a !== o;"),
        pure("a && b; a || b; a ?? b; a ? b : o; o && a; (a, o);"),
        pure("[a, , o];"),
        pure(
            "({ a, b: o, [1]: a, ['k']: o, m() {}, get g() { return 1; }, set s(v) {}, __proto__: a });",
        ),
        pure("await 1; await 'x'; await null; await 10n;"),
        Probe {
            setup: "Object.setPrototypeOf(globalThis, trap('global', {}));",
            ..pure("undefined; NaN; Infinity;")
        },
        pure("if (o) { a; } else { b; }"),
        // What runs code, by kind.
        runs("o.k;", Kind::Getter),
        // An optional chain still reads.
        runs("p?.k;", Kind::Getter),
        Probe {
            setup: "Object.defineProperty(globalThis, 'hooked', { get() { fire('global:hooked'); return 1; }, configurable: true });",
            ..runs("typeof hooked;", Kind::Getter)
        },
        // A destructuring default's getter or call.
        runs("const { x = g() } = {};", Kind::Getter),
        runs("const { k: x } = o;", Kind::Getter),
        // Class field initializers: static ones and computed keys run at definition; an
        // instance field does not (conservative).
        runs("(class { static x = fire('static') });", Kind::Class),
        runs("(class { [k] = 1 });", Kind::Class),
        Probe {
            seen: Seen::Conservative,
            ..runs("class A { x = fire('instance') }", Kind::Class)
        },
        // `import()` converts its specifier.
        runs("import(o);", Kind::Import),
        runs("delete p.k;", Kind::Delete),
        // Built-ins a program can replace.
        Probe {
            setup: "Array.prototype.map = function () { fire('map'); };",
            ..runs("[1].map(f);", Kind::Getter)
        },
        Probe {
            setup: "Object.entries = function () { fire('entries'); };",
            ..runs("Object.entries(o);", global("Object"))
        },
        Probe {
            setup: "var realGlobal = globalThis; Object.defineProperty(realGlobal, 'globalThis', { get() { fire('global:globalThis'); return realGlobal; }, configurable: true });",
            ..runs("globalThis.x;", global("globalThis"))
        },
        // Conversions.
        runs("'' + o;", Kind::Conversion),
        runs("o == 1;", Kind::Conversion),
        runs("`${o}`;", Kind::Conversion),
        runs("-o;", Kind::Conversion),
        runs("'k' in p;", Kind::Conversion),
        runs("a instanceof H;", Kind::Call),
        // Iterators, spreads, thenables, setters.
        runs("[...arr];", Kind::Iterator),
        runs("const [x] = arr;", Kind::Iterator),
        Probe {
            setup: "o = {}; Object.defineProperty(o, 'k', { get() { fire('spread'); }, enumerable: true });",
            ..runs("({ ...o });", Kind::Getter)
        },
        runs("await o;", Kind::Thenable),
        Probe {
            setup: "Object.defineProperty(globalThis, 'undeclared', { set() { fire('global:set'); }, configurable: true });",
            ..runs("undeclared = 1;", Kind::Write)
        },
        runs("o.k = 1;", Kind::Setter),
        runs("with (p) { a; }", Kind::With),
        // A classic script's top-level `var`: the global object's accessor.
        Probe {
            setup: "Object.defineProperty(globalThis, 'name', { get() { fire('global:name:get'); return 1; }, set() { fire('global:name:set'); }, configurable: true });",
            script: true,
            ..runs("var name = 1;", Kind::Setter)
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'name', { get() { fire('global:name:get'); return 1; }, set() { fire('global:name:set'); }, configurable: true });",
            script: true,
            ..runs(
                "var name; function probe() { name; } probe();",
                Kind::Getter,
            )
        },
        // sol-c5 1: Annex B copies a block function of a script to the global's setter.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { set() { fire('annex-b:set'); }, configurable: true });",
            script: true,
            ..runs("{ function hook() {} }", Kind::Setter)
        },
        // sol-c5 2: a `var` initializer in `with` assigns through the object's setter.
        Probe {
            setup: "var obj = { set x(v) { fire('with:set'); } };",
            script: true,
            query: Query::WithBody,
            ..runs(
                "function outer() { with (obj) { var x = 1; } } outer();",
                Kind::ProxyTrap,
            )
        },
        // sol-c5 3: an enclosing function's parameter read before it is bound throws.
        Probe {
            script: true,
            ..runs(
                "function outer(a = (function probe() { b; })(), b) {} outer();",
                Kind::Uninitialized,
            )
        },
        // sol-c5 4: accepting a getter does not accept an optional key's call.
        Probe {
            setup: "o = Object.create(null);",
            allow_getter: true,
            first: Some("g"),
            ..runs("o?.[g()];", Kind::Control)
        },
        // sol-c5 6, and the same order elsewhere: what runs first is the answer's step.
        Probe {
            first: Some("g"),
            ..runs("[...g()];", Kind::Call)
        },
        Probe {
            first: Some("g"),
            ..runs("({ ...g() });", Kind::Call)
        },
        Probe {
            first: Some("g"),
            ..runs("f(...g());", Kind::Call)
        },
        Probe {
            first: Some("g"),
            ..runs("let x = o; x += g();", Kind::Call)
        },
        Probe {
            first: Some("g"),
            ..runs("arr[g()] += 1;", Kind::Call)
        },
        Probe {
            first: Some("g"),
            ..runs("arr[g()]++;", Kind::Call)
        },
        Probe {
            first: Some("k:get:Symbol(Symbol.toPrimitive)"),
            ..runs("arr[k];", Kind::Conversion)
        },
        // opus-c5-round2 (B1, B2 and siblings; the other kinds are the oracle's).
        // R2-1: Annex B for a function declaration that is an `if` branch (B.3.3).
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { set() { fire('annex-b:if:set'); }, configurable: true });",
            script: true,
            ..runs("if (true) function hook() {}", Kind::Setter)
        },
        // R2-2: a read of a block function's name outside its block is the global's accessor.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('annex-b:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function probe() { hook; } probe(); { function hook() {} }",
                Kind::Getter,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('annex-b:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "{ function hook() {} } function probe() { hook; } probe();",
                Kind::Getter,
            )
        },
        // R2-3: a catch pattern's later binding read from a function called in its default.
        Probe {
            script: true,
            ..runs(
                "try { throw {}; } catch ({ a = (function probe() { b; })(), b }) {}",
                Kind::Uninitialized,
            )
        },
        // R2-4: sloppy `arguments` (no binding oxc knows).
        Probe {
            script: true,
            seen: Seen::Conservative,
            ..runs(
                "function probe(x) { arguments; } probe(1);",
                global("arguments"),
            )
        },
        // R2-5: an `if` branch function inside a function: copied to a declarative variable.
        pure_script("function probe() { if (true) function q() {} } probe();"),
        // R2-6: a function's own name in its parameter default, called from there.
        Probe {
            script: true,
            seen: Seen::Conservative,
            ..runs(
                "(function self(x = (function probe() { self; })()) {})();",
                Kind::Uninitialized,
            )
        },
        // R2-7: a body var read from a parameter default: not in scope there.
        Probe {
            script: true,
            ..runs(
                "function outer(a = (function probe() { v; })()) { var v = 1; } outer();",
                global("v"),
            )
        },
        // R2-8: `o[k] = v` with a null object: the value runs before the throw.
        Probe {
            setup: "o = null;",
            first: Some("g"),
            ..runs("o.x = g();", Kind::Call)
        },
        Probe {
            setup: "o = {}; k = { toString() { fire('k'); return 'x'; } };",
            first: Some("g"),
            ..runs("o[k] = g();", Kind::Call)
        },
        Probe {
            setup: "k = { toString() { fire('k'); return 'x'; } };",
            first: Some("proto0:Symbol(Symbol.toPrimitive):get"),
            ..runs("o[k] += g();", Kind::Conversion)
        },
        Probe {
            setup: "k = { toString() { fire('k'); return 'x'; } };",
            first: Some("proto0:Symbol(Symbol.toPrimitive):get"),
            ..runs("delete o[k];", Kind::Conversion)
        },
        Probe {
            first: Some("g"),
            ..runs("import(g());", Kind::Call)
        },
        Probe {
            first: Some("o:get:Symbol(Symbol.toPrimitive)"),
            ..runs("import(o);", Kind::Import)
        },
        // opus-c5-round3 probes (B3 and its siblings; the kinds are the oracle's).
        // R3-1: generator/async in a block of a sloppy function: no Annex B, outside read is global.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function outer() { { function* hook() {} } (function probe() { hook; })(); } outer();",
                global("hook"),
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function outer() { { async function hook() {} } (function probe() { hook; })(); } outer();",
                global("hook"),
            )
        },
        // R3-2: Annex B skipped in a function (an enclosing block's `let`): outside read is global.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function outer() { { let hook = 1; { function hook() {} } } (function probe() { hook; })(); } outer();",
                Kind::Uninitialized,
            )
        },
        // R3-3: strict code (class body): block functions are lexical only.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "class C { static m() { { function hook() {} } (function probe() { hook; })(); } } C.m();",
                global("hook"),
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "'use strict'; function outer() { { function hook() {} } (function probe() { hook; })(); } outer();",
                global("hook"),
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function outer() { 'use strict'; { function hook() {} } (function probe() { hook; })(); } outer();",
                global("hook"),
            )
        },
        // R3-4: top level, block function shadowed by an outer block's `let`.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "{ let hook = 1; { function hook() {} } } function probe() { hook; } probe();",
                Kind::Getter,
            )
        },
        // R3-5: else-if chain.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { set() { fire('hook:set'); }, configurable: true });",
            script: true,
            ..runs(
                "if (false) ; else if (true) function hook() {}",
                Kind::Setter,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "if (false) ; else if (true) function hook() {} function probe() { hook; } probe();",
                Kind::Getter,
            )
        },
        // R3-6: switch default, discriminant read, case test read (inside the case block).
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "switch (1) { default: function hook() {} } function probe() { hook; } probe();",
                Kind::Getter,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..pure("switch (1) { default: function hook() {} function probe() { hook; } probe(); }")
        },
        // R3-7: the function's own name inside an `if`-branch function / a block function, called later.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set(v) { saved = v; }, configurable: true });",
            script: true,
            ..pure("if (true) function hook() { (function probe() { hook; })(); } saved();")
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set(v) { saved = v; }, configurable: true });",
            script: true,
            ..pure("{ function hook() { (function probe() { hook; })(); } } saved();")
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set(v) { saved = v; }, configurable: true });",
            script: true,
            ..pure(
                "switch (1) { case 1: function hook() { (function probe() { hook; })(); } } saved();",
            )
        },
        // R3-8: nested blocks in functions in blocks.
        Probe {
            seen: Seen::Conservative,
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() { fire('hook:set'); }, configurable: true });",
            script: true,
            ..runs(
                "{ function outer() { { { function hook() {} } } (function probe() { hook; })(); } } outer();",
                Kind::Uninitialized,
            )
        },
        // R3-9: catch parameter shadowing in a function.
        Probe {
            seen: Seen::Conservative,
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() { fire('hook:set'); }, configurable: true });",
            script: true,
            ..runs(
                "function outer() { try { throw 1; } catch (hook) { { function hook() {} } } (function probe() { hook; })(); } outer();",
                Kind::Uninitialized,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "try { throw 1; } catch (hook) { { function hook() {} } } function probe() { hook; } probe();",
                Kind::Getter,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..pure(
                "try { throw 1; } catch (hook) { { function hook() {} } function probe() { hook; } probe(); }",
            )
        },
        // R3-10: generator in a top-level block, read outside.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "{ function* hook() {} } function probe() { hook; } probe();",
                global("hook"),
            )
        },
        // R3-11: class static block at top level.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() { fire('hook:set'); }, configurable: true });",
            script: true,
            ..runs(
                "class C { static { { function hook() {} } (function probe() { hook; })(); } }",
                global("hook"),
            )
        },
        // R3-12: function parameter named like the block function.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() { fire('hook:set'); }, configurable: true });",
            script: true,
            ..pure(
                "function outer(hook) { { function hook() {} } (function probe() { hook; })(); } outer(1);",
            )
        },
        // R3-13: optional chains past a link.
        Probe {
            setup: "o = null;",
            seen: Seen::Nothing,
            ..runs("delete o?.a[g()];", Kind::Unlisted)
        },
        Probe {
            setup: "o = null;",
            seen: Seen::Nothing,
            ..runs("o?.a.b.c(g());", Kind::Getter)
        },
        Probe {
            setup: "o = null;",
            seen: Seen::Nothing,
            ..runs("o?.a.b[g()];", Kind::Getter)
        },
        // R3-14: a let-before-use inside an `if` block function at top level, with a nested if.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { set() { fire('hook:set'); }, configurable: true });",
            script: true,
            ..runs("if (true) { if (true) function hook() {} }", Kind::Setter)
        },
        // Round-3 self-review: a parameter default reads past the body to the global; an arrow,
        // a method, deep blocks, a read before the block: the copy is declarative (nothing
        // runs), answered conservatively.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function outer(a = function probe() { hook; }) { { function hook() {} } a(); } outer();",
                global("hook"),
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() { fire('hook:set'); }, configurable: true });",
            seen: Seen::Conservative,
            script: true,
            ..runs(
                "const outer = () => { { function hook() {} } (function probe() { hook; })(); }; outer();",
                Kind::Uninitialized,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() { fire('hook:set'); }, configurable: true });",
            seen: Seen::Conservative,
            script: true,
            ..runs(
                "var obj = { m() { { function hook() {} } (function probe() { hook; })(); } }; obj.m();",
                Kind::Uninitialized,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() { fire('hook:set'); }, configurable: true });",
            seen: Seen::Conservative,
            script: true,
            ..runs(
                "function outer() { { { { function hook() {} } } } (function probe() { hook; })(); } outer();",
                Kind::Uninitialized,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() { fire('hook:set'); }, configurable: true });",
            seen: Seen::Conservative,
            script: true,
            ..runs(
                "function outer() { (function probe() { hook; })(); { function hook() {} } } outer();",
                Kind::Uninitialized,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "const outer = () => { { let hook = 1; { function hook() {} } } (function probe() { hook; })(); }; outer();",
                Kind::Uninitialized,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "var obj = { m() { for (const hook of [1]) { function hook() {} } (function probe() { hook; })(); } }; obj.m();",
                Kind::Uninitialized,
            )
        },
        // A body function (not in a block) read from a parameter default: the parameters'
        // scope does not see it.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function outer(a = function probe() { hook; }) { function hook() {} a(); } outer();",
                global("hook"),
            )
        },
        // A script-level `'use strict'` ended by a line break, or with a comment, stays a
        // directive in the runner: strict, block functions are lexical.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "'use strict'\nfunction outer() { { function hook() {} } (function probe() { hook; })(); } outer();",
                global("hook"),
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "/* c */ 'use strict' // c\nfunction outer() { { function hook() {} } (function probe() { hook; })(); } outer();",
                global("hook"),
            )
        },
        // R3-15 (the runner's negative controls, a `Pure` claim a script's later statement
        // falsifies) failed as they must: not kept, as they cannot pass.
        // R3-16: Annex B skipped inside a sloppy function: the outside read is the global's.
        Probe {
            script: true,
            ..runs(
                "function outer() { { let hook = 1; { function hook() {} } } (function probe() { hook; })(); } outer();",
                Kind::Uninitialized,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function outer() { { const hook = 1; { function hook() {} } } (function probe() { hook; })(); } outer();",
                Kind::Uninitialized,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function outer() { { class hook {} { function hook() {} } } (function probe() { hook; })(); } outer();",
                Kind::Uninitialized,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function outer() { try { throw {}; } catch ({ hook }) { { function hook() {} } } (function probe() { hook; })(); } outer();",
                Kind::Uninitialized,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function outer() { for (let hook of [1]) { function hook() {} } (function probe() { hook; })(); } outer();",
                Kind::Uninitialized,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('hook:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function outer() { switch (1) { case 0: let hook; case 1: { function hook() {} } } (function probe() { hook; })(); } outer();",
                Kind::Uninitialized,
            )
        },
        // The same body-level read, the query being the enclosing function's own body.
        Probe {
            script: true,
            ..runs(
                "function probe() { { let hook = 1; { function hook() {} } } hook; } probe();",
                Kind::Uninitialized,
            )
        },
        // Round 3: the Annex B siblings. The `else` branch, a `switch` case, a labelled
        // function in a block, `try` and `catch` blocks: each copies to the global's setter.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { set() { fire('annex-b:else:set'); }, configurable: true });",
            script: true,
            ..runs("if (false) ; else function hook() {}", Kind::Setter)
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { set() { fire('annex-b:case:set'); }, configurable: true });",
            script: true,
            ..runs("switch (1) { case 1: function hook() {} }", Kind::Control)
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { set() { fire('annex-b:label:set'); }, configurable: true });",
            script: true,
            ..runs("{ l: function hook() {} }", Kind::Control)
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { set() { fire('annex-b:try:set'); }, configurable: true });",
            script: true,
            ..runs("try { function hook() {} } catch (e) {}", Kind::Control)
        },
        // Reads outside the block: a `switch` discriminant, a function after a `case` or
        // `catch` block, `typeof`, an `if` branch function, duplicate block functions.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('annex-b:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function probe() { hook; } switch (1) { case 1: function hook() {} } probe();",
                Kind::Getter,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('annex-b:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "try { throw 1; } catch (e) { function hook() {} } function probe() { typeof hook; } probe();",
                Kind::Getter,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('annex-b:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "if (true) function hook() {} function probe() { hook; } probe();",
                Kind::Getter,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('annex-b:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "{ function hook() {} } { function hook() {} } function probe() { hook; } probe();",
                Kind::Getter,
            )
        },
        // Inside its block the name is the block's own binding; in a function, the copy is
        // declarative.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('annex-b:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..pure("{ function hook() {} function probe() { hook; } probe(); }")
        },
        Probe {
            seen: Seen::Conservative,
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('annex-b:get'); return 1; }, set() { fire('annex-b:set'); }, configurable: true });",
            script: true,
            ..runs(
                "function outer() { { function hook() {} } (function probe() { hook; })(); } outer();",
                Kind::Uninitialized,
            )
        },
        // A top-level function (labelled or not) is the global's own data property in a plain
        // realm; in a V8 `vm` context the sandbox's accessor stays, and a read runs it.
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('global:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "l: function hook() {} function probe() { hook; } probe();",
                Kind::Getter,
            )
        },
        Probe {
            setup: "Object.defineProperty(globalThis, 'hook', { get() { fire('global:get'); return 1; }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "function hook() {} function probe() { hook; } probe();",
                Kind::Getter,
            )
        },
        // `catch (e) { var e }`: outside the catch, the `var` is the global's property.
        Probe {
            setup: "Object.defineProperty(globalThis, 'e', { get() { fire('e:get'); }, set() {}, configurable: true });",
            script: true,
            ..runs(
                "try {} catch (e) { var e = 1; } function probe() { e; } probe();",
                Kind::Getter,
            )
        },
        // `catch (e) { var e = 1 }` writes the catch binding (B.3.4), not the global.
        Probe {
            setup: "Object.defineProperty(globalThis, 'e', { get() { fire('e:get'); }, set() { fire('e:set'); }, configurable: true });",
            script: true,
            seen: Seen::Conservative,
            ..runs("try { throw 1; } catch (e) { var e = 1; }", Kind::Control)
        },
        // An optional chain's later argument or key runs only when nothing before is nullish.
        Probe {
            setup: "o = { f() {}, a: {} };",
            allow_getter: true,
            first: Some("g"),
            ..runs("o?.f(g());", Kind::Control)
        },
        Probe {
            setup: "o = { a: {} };",
            allow_getter: true,
            first: Some("g"),
            ..runs("o?.a[g()];", Kind::Control)
        },
        Probe {
            setup: "o = null;",
            allow_getter: true,
            seen: Seen::Nothing,
            ..runs("o?.a[g()]; o?.f(g());", Kind::Control)
        },
        // Other jobs run while an `await` waits.
        Probe {
            setup: "RealPromise.resolve().then(() => fire('job'));",
            suspends: true,
            ..runs("await 1;", Kind::Suspends)
        },
    ]
}

/// The oracle's answer for `probe` (every branch taken as run).
fn oracle(probe: &Probe) -> Option<Kind> {
    let source = if probe.script {
        probe.body.to_owned()
    } else {
        format!(
            "async function probe(a, b, o, p, f, g, arr, H, k) {{ {} }}\nexport {{}};",
            probe.body
        )
    };
    let allocator = Allocator::default();
    let document = Document::new(&source, "probe.js");
    let module = solid_syntax::parse(&allocator, &document).unwrap();
    let scoping = solid_semantic::build_scoping(&module);
    let reach = |_| Run::Runs;
    let ready = |_| false;
    let getter = |kind: &Kind, _: &Expression<'_>| *kind == Kind::Getter;
    let allow: Option<&Allow> = if probe.allow_getter {
        Some(&getter)
    } else {
        None
    };
    let oracle = Oracle {
        scoping: &scoping,
        context: &Context::of(&module.program, &scoping),
        reach: &reach,
        ready: &ready,
        foreign: &|_| false,
        sealed: &|| false,
        suspends: probe.suspends,
        allow,
        contextual: false,
        flushing: false,
        loaded: false,
    };
    let mut find = Find {
        oracle: &oracle,
        query: probe.query,
        answer: None,
    };
    find.visit_program(&module.program);
    let effect = find
        .answer
        .unwrap_or_else(|| oracle.statements(&module.program.body));
    match effect {
        Effect::Pure => None,
        Effect::Runs(Runs { kind, .. }) => Some(kind),
    }
}

/// Asks the oracle about the range a [`Query`] names, where the walk meets it.
struct Find<'o, 's> {
    oracle: &'o Oracle<'s>,
    query: Query,
    answer: Option<Effect>,
}

impl<'a> Visit<'a> for Find<'_, '_> {
    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if self.answer.is_none()
            && self.query == Query::Probe
            && function.id.as_ref().is_some_and(|id| id.name == "probe")
            && let Some(body) = &function.body
        {
            self.answer = Some(self.oracle.body(body));
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_with_statement(&mut self, statement: &WithStatement<'a>) {
        if self.answer.is_none()
            && self.query == Query::WithBody
            && let Statement::BlockStatement(block) = &statement.body
        {
            self.answer = Some(self.oracle.statements(&block.body));
        }
        walk::walk_with_statement(self, statement);
    }
}

fn run(cases: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let mut child = std::process::Command::new("node")
        .arg(runner_dir().join("effects.cjs"))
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
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(stdout.lines().last().unwrap_or_default()).unwrap()
}

#[test]
#[ignore = "needs Node"]
fn the_oracle_agrees_with_node() {
    let probes = probes();
    let mut failures = Vec::new();
    for probe in &probes {
        let answer = oracle(probe);
        if answer != probe.kind {
            failures.push(format!(
                "oracle: expected {:?}, got {answer:?}: {}",
                probe.kind, probe.body
            ));
        }
    }
    let cases: Vec<_> = probes
        .iter()
        .map(|probe| {
            serde_json::json!({
                "setup": probe.setup, "body": probe.body, "script": probe.script
            })
        })
        .collect();
    let results = run(&cases);
    assert_eq!(results.len(), probes.len());
    for (probe, result) in probes.iter().zip(&results) {
        let fired = result["fired"].as_array().unwrap();
        let done = result["done"].as_bool().unwrap();
        let threw = !result["threw"].is_null();
        let ok = match probe.seen {
            Seen::Nothing => fired.is_empty() && done,
            Seen::Fires => !fired.is_empty() || threw,
            Seen::Conservative => true,
        } && probe
            .first
            .is_none_or(|first| fired.first().and_then(|tag| tag.as_str()) == Some(first));
        println!("{:?}\t{result}\t{}", probe.seen, probe.body);
        if !ok {
            failures.push(format!(
                "runtime: {:?}: {result}: {}",
                probe.seen, probe.body
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

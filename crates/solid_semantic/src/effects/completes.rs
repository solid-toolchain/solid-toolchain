//! "Completes normally, whatever runs" (research F1, [`Oracle::completes`]): a looser question
//! than [`super::Effect::Pure`]. User code may run, provided it is proven to return. One list,
//! moved here from `solid/no-write-in-pure-computation`'s private model (#105), which now reads
//! it; [`crate::executes`] composes it with reach and invocation.
//!
//! **Question.** In one build, from the entry of a function's body (or the module's), does every
//! evaluation of its own code before a point complete normally? The point is the end of a node
//! ([`Upto`]): the node's own step (a call, an assignment, a `return`) is not judged, everything
//! it evaluates first is. Code a function holds (a nested function, a callback) is its own.
//!
//! **Answer.** [`Completes::Completes`], or [`Completes::Abrupt`] with the first step, in the
//! order the steps end, that may complete abruptly ([`Runs`]: its span and [`Kind`]). Anything
//! the list below does not name is `Abrupt`: a miss loses an answer, never grants one.
//!
//! # The list
//!
//! - **Proven to complete normally**: literals (a template only without substitutions);
//!   function and arrow literals; `!`, `typeof`, `void`, `===`, `!==`, `&&`, `||`, `??`,
//!   `?:`, sequences, parentheses, TypeScript's assertions; array and object literals without
//!   spreads or computed keys; a read of a `var`, a function, a `catch` binding, an import the
//!   oracle vouches initialized ([`Oracle::ready`]: Solid's own packages where the host proves
//!   their identity, an import the host proves is `isServer` re-exported; they import nothing
//!   of the module), `undefined`, `NaN`, `Infinity`, `globalThis` (not `window` or `document`:
//!   a Web Worker lacks them); a read of, or an assignment (`=`, `&&=`, `||=`, `??=`) to, a
//!   `let`, `const`, class or parameter initialized before it on the chain (a parameter at the
//!   end of its own, its default included: a default reads only the parameters before it, and
//!   none of the body's declarations) (its declaration ends before the site that leads out of
//!   the function declaring it, or before the read there; never one declared directly in a
//!   `switch` case); a static member of a namespace import the oracle vouches for, of
//!   `import.meta`, and `import.meta.env.*` where the host attests Vite replaces it; a native
//!   element whose attributes are literals or event handlers (`on…` holding a function, `null`,
//!   `undefined`, a string or a number: [`Items::handler`]) and whose children are text,
//!   literals or elements, in the client build where F4 answers that the module leaves the DOM
//!   intact (and the listeners, with an `on…` attribute: [`Hazard::Client`]); a declarator's array pattern over a call of a proven primitive that
//!   returns a tuple (`const [a, setA] = createSignal(…)`, `const [s]: [S, unknown] =
//!   createStore(…)`: `createSignal`, `createOptimistic`, `createStore`,
//!   `createOptimisticStore`, which return an array literal in every build of Solid 2.0.4,
//!   whatever their arguments): the standard `[getter, setter]`, and any number of elements,
//!   holes and a rest element (a default and a nested pattern are steps of their own), where F4
//!   answers that the module leaves `Array` intact (`intact(ArrayProto)`: the iterator is the
//!   built-in one, [`TUPLE`]); a call of
//!   - (each with no options argument at all, not even `undefined`, and no spread argument:
//!     Solid reads options, given or inherited, and acts on them: `lazy`, `name`,
//!     `_extraConfig`; #105 round 4)
//!   - (each only where F4 answers that the module leaves intact the built-ins Solid's code
//!     for it relies on, [`premise`]: `Array` and `Function.prototype`, and the timers for
//!     `createMemo`, either effect and a store given a derive function)
//!   - `createSignal(value)`, or `createStore` over an array literal or an object literal
//!     [`plain_object`] accepts (over `null` or a primitive it throws in the browser; it reads
//!     the seed's prototype);
//!   - in the client build only (Solid's client entry passes these on spread), with such a
//!     seed and options a [`plain_object`] of `shallow`,
//!     `key` and `seedLoadingValue` alone (each only compared or tested; `name` may be
//!     converted in development), and where `shallow` holds anything but the literal `false`,
//!     a seed whose every value is a primitive literal or a fresh array or object literal
//!     (Solid ingests each value: development throws on one a deep store already wraps, and
//!     every build reads its prototype; [`ingested`]): `createStore(seed, options)`,
//!     `createOptimisticStore(seed[, options])`, and `createStore`, `createOptimisticStore` or
//!     `createProjection` given `(derive, seed[, options])`, the derive a function or arrow
//!     literal in place, not a generator: the projection's `computed` catches what it throws
//!     (or rejects) at creation; the server build's runs it and rethrows (`solid_equiv`'s
//!     `executes`, "derived, optioned, optimistic and projection stores");
//!   - `createMemo(fn)` (a function literal in place): Solid 2.0.4 catches what the compute
//!     function throws at creation, with or without an `Errored` boundary, in both builds
//!     (`solid_equiv`'s `pure_writes_reach`, "creation"; `completes`);
//!   - `createEffect(fn, effect)` (function literals in place): the client build catches what
//!     the compute function throws at creation; the server build (`server.js`'s
//!     `serverEffect`) runs both halves at creation and rethrows, so there only when both are
//!     proven to complete normally;
//!   - `createRenderEffect(fn, effect)` (function literals in place), which lets either half
//!     throw at creation, when both are proven to complete normally;
//!   - (M14-P2, [`Items::view`]; not a primitive of the call graph's: a value import of that
//!     name from `solid-js`, proven Solid 2.0.4's by the host, no spread, not optional; F4:
//!     `Array`, `Object.prototype`, `Proxy`) `merge(…)` of sources each a falsy literal, an
//!     object or array literal with no `__proto__` key (getters too: neither function reads a
//!     source at creation), a `const` holding one whose every reference is a fresh view's
//!     source, or the props parameter; `omit(first, …keys)` of such a first source that is an
//!     object. Given the props parameter (the first parameter of the function holding the call,
//!     a plain identifier with no default, never written), only on a chain that handed it a
//!     render's props ([`Completion::props_given`]: an exported component's entry, or a tag
//!     with no spread attribute, in a function with no call site); never in a proof that a
//!     called function returns;
//!   - a function of the module (a plain binding's, or an IIFE) whose own code is all proven
//!     to complete normally, that is neither `async` nor a generator: its `return`s are how it
//!     completes; a `var`'s only once its declarator ran (before, the `var` holds `undefined`):
//!     written directly in its function's body and ending before the call on the chain, as a
//!     lexical binding's initialization; a binding it reads from an enclosing function counts as uninitialized (the
//!     proof is not tied to one chain); a recursive call is not proven, nor a chain of such
//!     calls deeper than [`DEEPEST`].
//! - **Everything else may not**: `throw`; `return`, `break` and `continue` in the chain's own
//!   code (a fold the facts do not decide may leave there); loops (they may not end); `await`,
//!   `yield`; other operators (`+`, `<`, `==`, unary `-`: `valueOf`), templates with
//!   substitutions (`toString`), member reads (getters), `new`, tagged templates, `import()`,
//!   spreads, destructuring (iterators, getters), classes, decorators, `enum`s, TypeScript
//!   namespaces; every other call: a setter, a function from another module, a method, Solid's
//!   other primitives; a component or custom element; a native element with a `ref`, a
//!   directive, a spread or a dynamic attribute or child; any other global (`process` throws
//!   in the browser).
//!
//! What the build never runs (the oracle's [`Oracle::reach`]: `Run::Never`) is left out
//! wherever it is. A site's evaluation ends with its call ([`Completion::site_end`]): a
//! callback runs once every argument of the call it is given to is evaluated, a component once
//! its element's props are. Whether a node is written in a loop or a `catch` clause of its own
//! function (it may run zero times) is [`Completion::looped`]; whether it sits where the
//! renderer defers it (a component's props and children, a native element's expression
//! containers) is [`Completion::deferred`]; whether it sits in a destructuring pattern (it runs
//! after the value, written after it) is [`Completion::reordered`].
//!
//! **Foreign steps** (ruling L, [`Oracle::first_abrupt_loaded`]): a step of the module's own
//! code whose value comes from an import ([`Items::root`]: reading it, a member of its value
//! under a static or literal key, a call, `new` or tagged template of one, a conversion of one
//! in a template, a pattern destructuring one, through a module `const` holding one too) keeps
//! that import. Only an importer's question, once the module loaded, leaves out those whose
//! import the oracle calls foreign ([`Oracle::foreign`]); every other question judges them as
//! the list does.
//!
//! A destructuring pattern's own step (the properties it reads, the iterator it takes) ends
//! with the declarator or parameter binding it ([`Completion::anchor`]): after its initializer
//! or default, written after it. A nested pattern's step, a default's and a computed key's
//! keep their own spans (each runs before the rest of the outer pattern). The getters the
//! compiler wraps a local component's dynamic props and children in are recorded
//! ([`Completion::getter`]): [`Oracle::first_abrupt_eager`] leaves their steps out. What a
//! function nested in any component's getter prop or child (or `ref`) reads of a function's
//! `let`, `const`, class or parameter declared outside it is a step of the function holding the
//! tag, at the getter, in the server builds only ([`Hazard::Hoisted`]: `hoistProps` passes it to
//! the props constructor).
//!
//! # Order
//!
//! Whether a module function returns is decided once per build and kept, and never depends on
//! what was asked before: a call is followed only where the build may run it, a function
//! reached again while it is being proven is in a cycle (not proven, whichever is asked first),
//! and the depth bound is the length of the longest chain of calls below the function, not the
//! depth a question happened to reach it at.
//!
//! # Cost
//!
//! One walk of the program ([`Completion::of`]) recording each function's own steps, sorted by
//! their end; a question scans one function's steps in order, a binary search into the mode
//! facts per step; whether a function returns is memoized per build.

use std::cell::RefCell;

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_str::CompactStr;
use oxc_syntax::{
    node::NodeId,
    operator::{AssignmentOperator, BinaryOperator, UnaryOperator},
    scope::{ScopeFlags, ScopeId},
    symbol::{SymbolFlags, SymbolId},
};
use rustc_hash::{FxHashMap, FxHashSet};

use super::{Ask, Builds, Kind, Oracle, Runs};
use crate::calls::{
    Calls, Escape, FnId, FunctionKind, Role, Site, SiteKind, SolidComponent, SolidPackage,
    SolidPrimitive,
};
use crate::imports::Imports;
use crate::intrinsics::Builtin;
use crate::jsx::{JsxFacts, component_child_kept};
use crate::modes::Run;

/// The longest chain of calls of module functions below a function proven to return.
pub const DEEPEST: u32 = 16;

/// How many functions a proof that a function returns may be proving at once (calls through a
/// render effect's halves start a chain of their own): past it, nothing is proven or kept.
const RECURSION: usize = 64;

/// [`Oracle::completes`]' answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Completes {
    Completes,
    /// The first step, in the order steps end, that may complete abruptly.
    Abrupt(Runs),
}

/// The range [`Oracle::completes`] asks about: `function`'s own code from its entry, through
/// the node at `start..end` (that node itself is not judged; a step inside it is: [`before`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Upto {
    pub function: FnId,
    pub start: u32,
    pub end: u32,
}

/// Whether the step at `step` runs before the node at `node` completes: it ends first, or it
/// ends with it and starts inside it (an operand that ends where the node ends, `x = t()`,
/// `void t()`). A step holding the node is the node's own evaluation, not judged.
pub fn before(step: Span, node: Span) -> bool {
    step.end < node.end || (step.end == node.end && step.start > node.start)
}

/// How a function was reached on a chain: the function whose own code ran it, and the start
/// of the site there. A lexical binding of a function on the chain is initialized when its
/// declaration ends before the site that leads out of it.
pub type Via<'v> = &'v dyn Fn(FnId) -> Option<(FnId, u32)>;

/// What may complete abruptly in a function's own code.
#[derive(Clone, Debug)]
enum Hazard {
    /// Whenever it runs.
    Always(Kind),
    /// `return`, `break`, `continue`: the rest of the chain's function may not run; a called
    /// function's `return` is how it completes.
    Exit(Kind),
    /// A read of, or an assignment to, a `let`, `const`, class or parameter: in its temporal
    /// dead zone unless initialized first.
    Lexical(SymbolId),
    /// A read of an import (or a static member of a namespace import): initialized only where
    /// the oracle vouches for it ([`Oracle::ready`]).
    Import(SymbolId),
    /// A call: one of Solid's primitives (whether it completes), or the function of the module
    /// it calls by name or in place.
    Call(Callee),
    /// `const [a, b] = call(…)`: iterates what the call returns. Proven where the call is a
    /// proven primitive that returns a tuple ([`SolidPrimitive::returns_tuple`]: an array
    /// literal in every build of Solid 2.0.4, whatever its arguments), where F4 answers that
    /// the module leaves `Array` intact ([`TUPLE`]: the iterator is the built-in one): any
    /// pattern over a fresh array then completes, the standard `[getter, setter]`
    /// ([`crate::calls::PrimitiveCall::setter`]) as fewer or more elements, holes, a rest
    /// element (a default and a nested pattern are steps of their own).
    Tuple(bool),
    /// A read the list does not prove, recorded apart for a caller that vouches for it
    /// ([`Oracle::completes_vouched`]); `Abrupt` everywhere else, as before it was recorded.
    Read(Read),
    /// A `let`, `const`, class or parameter a function nested in a component's getter prop or
    /// children reads, declared outside the getter and not at module level: outside the client
    /// build, the SSR compiler's `hoistProps` passes it to the props constructor, read at the
    /// tag (`crates/solid_emit_ssr/src/hoist.rs`, whose `Scan` collects references at any
    /// depth). Recorded in the function holding the tag, at the getter: in its temporal dead
    /// zone unless initialized first; nothing in the client build.
    Hoisted(SymbolId),
    /// Abrupt in the client build only: a native element where F4 does not answer that the
    /// module leaves intact the DOM the client build's template clones (`document`,
    /// `cloneNode`, `importNode`: [`Builtin::Dom`]) and, with an `on…` attribute, the
    /// listeners it attaches ([`Builtin::Listener`]). The server build writes a string.
    Client(Kind),
}

/// A read the list does not prove completes normally ([`Hazard::Read`]): only a caller that
/// vouches for it, for one question, goes on past it ([`Vouch::read`]). What a caller vouches
/// for is its own claim, with its own premises: Solid 2.0.4's `read` of a signal calls the
/// development read hook first (`setReadWatch`, which may throw), so a caller vouching for a
/// signal's read proves no code of its module installs one; a member of a component's props
/// runs the parent's getter (which may throw: a plain accessor, `merge`'s or `omit`'s over
/// one, a proxy's trap, a store's accessor), so a caller vouching for one takes the unseen
/// parent's as a premise, and proves its module is no parent (`writes::Scan::passes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// `g()`: a direct call (no `?.`, no argument) of a binding that holds no function of
    /// the module (no [`Calls::bound`]: a signal's accessor, a parameter, an import), not one
    /// of Solid's primitives. [`Kind::Call`].
    Call(SymbolId),
    /// `p.name`: a static member (no `?.`) of a parameter's binding, read. [`Kind::Getter`].
    Member(SymbolId),
}

/// What a caller vouches for, for one question ([`Oracle::completes_vouched`]): its own
/// claim, as [`super::Oracle::allow`]'s is.
pub struct Vouch<'v> {
    /// The reads it proves complete normally where they run.
    pub read: &'v dyn Fn(Read) -> bool,
    /// The functions of the module whose call in the asked function's own code completes
    /// when their own steps do, on the chain through that call (their reads of the asked
    /// function's bindings initialized as the call's are); followed one level, with the same
    /// [`Vouch::read`]. Their `return`s are how they complete.
    pub inline: &'v dyn Fn(FnId) -> bool,
    /// Regions of the asked function's own code the run provably does not evaluate (an `if`'s
    /// branch the caller proves not taken): no step inside one is judged. Disjoint, sorted by
    /// start ([`skipped`] searches them).
    pub skip: &'v [Span],
}

/// Whether `span` lies inside one of `skip` (disjoint spans sorted by start): one binary
/// search.
pub fn skipped(skip: &[Span], span: Span) -> bool {
    solid_kernel::work::tick();
    let after = skip.partition_point(|region| region.start <= span.start);
    after > 0 && span.end <= skip[after - 1].end
}

#[derive(Clone, Copy, Debug)]
enum Callee {
    /// A call of one of Solid's primitives: it completes normally, or (a render effect) when
    /// both function literals it is given do.
    Primitive(Primitive),
    /// Any other call, with the module's function it calls (by name, or in place).
    Function(Option<FnId>),
}

#[derive(Clone, Copy, Debug)]
enum Primitive {
    Completes(bool),
    /// Completes normally in the client build only (the server build's is not probed).
    Client(bool),
    /// `createEffect(fn, effect)`: the client build catches what either half throws at
    /// creation; the server build's (`serverEffect`) runs both and rethrows.
    Effect(Option<FnId>, Option<FnId>),
    RenderEffect(Option<FnId>, Option<FnId>),
    /// `merge(…)` or `omit(…)` given the first parameter of the function holding the call
    /// (M14-P2, [`Items::view`]): completes normally (the claim holds) only on a chain that
    /// entered that function as a component, with the props a render hands it
    /// ([`Completion::props_given`]).
    Props(bool),
}

/// The built-ins (F4 groups, [`crate::intrinsics::Intrinsics::intact`]) Solid 2.0.4's code
/// relies on to complete a proven call of `primitive` (`derive`: a store given a function
/// first), in any build: its claim holds only where the module leaves them intact (a module
/// that writes `Function.prototype.bind`, or `Array.prototype[Symbol.iterator]`, may make the
/// call throw). Recorded by calling each primitive with every built-in of every group wrapped
/// (`solid-js` and `@solidjs/signals` 2.0.4, the browser and node conditions, production and
/// development, at the top level and under an owner), and read off the hydration paths:
///
/// - the client entry passes `createMemo`, `createEffect`, `createOptimistic` and every store
///   creator on through `(...args) => f(...args)`: Array iteration ([`Builtin::ArrayProto`]);
///   development pushes to arrays under an owner (`createSignal` too) and joins and reverses
///   them in its warnings;
/// - an accessor and a setter are bound (`read.bind(null, node)`), an effect's halves called
///   through `call` ([`Builtin::FunctionProto`]);
/// - an effect created outside a flush schedules one (`queueMicrotask(flush)`), and hydration
///   reads a memo's, an effect's or a derived store's serialized value through `then` and
///   `queueMicrotask` ([`Builtin::Timer`]);
/// - nothing reads `Object`'s or `Reflect`'s statics on these paths, and the server build
///   (`server.js`) touches none of the groups: the premise is taken for every build alike.
fn premise(primitive: SolidPrimitive, derive: bool) -> &'static [Builtin] {
    match primitive {
        SolidPrimitive::CreateSignal | SolidPrimitive::CreateOptimistic => {
            &[Builtin::ArrayProto, Builtin::FunctionProto]
        }
        SolidPrimitive::CreateStore
        | SolidPrimitive::CreateOptimisticStore
        | SolidPrimitive::CreateProjection
            if !derive =>
        {
            &[Builtin::ArrayProto, Builtin::FunctionProto]
        }
        _ => &[Builtin::ArrayProto, Builtin::FunctionProto, Builtin::Timer],
    }
}

/// What `createComponent` relies on to call a component at once ([`Completion::renders`]) (Solid 2.0.4's client build:
/// `untrack` binds under an owner; development copies the props with `Object.assign`): an
/// importer rendering an exported component, a tag of the module rendering a local one.
const RENDERS: &[Builtin] = &[Builtin::FunctionProto, Builtin::ObjectStatics];

/// What `const [a, b] = call(…)` relies on to destructure the fresh array a primitive returns:
/// the built-in array iterator ([`Hazard::Tuple`]).
const TUPLE: &[Builtin] = &[Builtin::ArrayProto];

/// What `merge` and `omit` rely on to build a view of the sources [`Items::view`] accepts
/// (M14-P2): `Array` (`new Array(n)`, a `length` written, the server build's spread, a nested
/// view's keys copied with `slice` and `push`), `Object.prototype` (`$PROXY in source` walks
/// it) and `Proxy`.
const VIEWS: &[Builtin] = &[Builtin::ArrayProto, Builtin::ObjectProto, Builtin::Proxy];

#[derive(Clone, Debug)]
struct Item {
    span: Span,
    hazard: Hazard,
    /// In a getter the compiler wraps a local component's prop or children in
    /// ([`Completion::getter`]).
    getter: bool,
    /// The import whose value the step reads, calls, constructs, converts or destructures
    /// ([`Items::root`]): the step runs only that module's code, or reads its binding (ruling L,
    /// [`Oracle::first_abrupt_loaded`]). Module-level steps only.
    root: Option<SymbolId>,
}

/// What a module function's proof found ([`Oracle::returns`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Proof {
    /// Every step completes normally but its `return`s, and the longest chain of calls below
    /// it has this many calls.
    Returns(u32),
    No,
}

/// One module's record for [`Oracle::completes`] (module documentation): each function's own
/// steps, by their end, and what a question needs about them. Built by [`Completion::of`].
pub struct Completion {
    /// Each function's own items, by their end.
    items: Vec<Vec<Item>>,
    /// The walk recorded the function's own code.
    walked: Vec<bool>,
    /// `async` or a generator: a call returns before its body ends.
    lazy: Vec<bool>,
    /// A generator: a call runs none of its body.
    generator: Vec<bool>,
    /// Each function's own loops and `catch` clauses, the outermost only, in source order.
    loops: Vec<Vec<Span>>,
    /// The places the renderer defers, the outermost only, in source order.
    deferred: Vec<Span>,
    /// The destructuring patterns, the outermost only, in source order: what a pattern
    /// evaluates (computed keys, defaults, member targets) runs after the value it destructures,
    /// written after it (`const { [k]: x } = t()`, `[o[k]] = t()`, a default).
    reordered: Vec<Span>,
    /// The patterns a declarator with an initializer binds, and the parameters' own: each
    /// pattern's start, its end, and where its own step ends ([`Completion::anchor`]).
    anchors: FxHashMap<u32, (u32, u32)>,
    /// The getters the compiler wraps a local component's props and children in, the
    /// outermost only, in source order ([`Completion::getter`]).
    getters: Vec<Span>,
    /// Where a site's evaluation ends, by the site's start: a function literal given to a call
    /// runs after the call's arguments, a component after its element's props.
    ends: FxHashMap<u32, u32>,
    /// The end of each `let`, `const` and class declaration, by its binding, of each `var`
    /// declarator written directly in a function's body (what a call of the function it holds
    /// waits for), and of each parameter (its default included: a default reads the parameters
    /// before it only).
    declared: FxHashMap<SymbolId, u32>,
    /// The lexical bindings declared directly in a `switch` case (a jump to a later case skips
    /// their initialization).
    jumpy: FxHashSet<SymbolId>,
    /// The function each function scope is, by the scope.
    homes: FxHashMap<ScopeId, FnId>,
    /// Whether each function returns, per build: decided once, whatever asks first.
    returns: RefCell<FxHashMap<(Builds, bool, FnId), Proof>>,
    /// The proven calls of Solid's primitives whose built-ins F4 does not vouch for
    /// ([`premise`]): Solid's code for them may throw before it computes anything.
    unpremised: FxHashSet<NodeId>,
    /// F4 vouches for what `createComponent` relies on ([`RENDERS`]): set by the caller that
    /// asks `executes` ([`Completion::vouch_renders`]), unset (not vouched) otherwise.
    renders: std::cell::OnceCell<bool>,
    /// The functions whose own code holds a `merge`/`omit` of their first parameter
    /// ([`Primitive::Props`]), each with the render sites that hand it props, by the function
    /// holding the site and the site's start: a tag with no spread attribute
    /// ([`Completion::props_given`]). Only a function every site of which is such a tag's;
    /// none with a call site (F1-D: `C(5)` hands it anything).
    props: FxHashMap<FnId, FxHashSet<(FnId, u32)>>,
    /// Every place the renderer defers ([`Completion::deferred`]'s, the nested ones kept), in
    /// source order (outer first among those starting together), each with the start of the
    /// component tag's name whose props and children it is (`None`: a native element's or a
    /// fragment's expression container), and the index of the innermost one holding it: the
    /// places are nested in the syntax tree, never overlapping ([`Completion::deferred_unless`]).
    nested: Vec<(Span, Option<u32>, Option<usize>)>,
    /// W-a: by the start of a local component tag's name (its render site's), the children its
    /// `children` getter evaluates as soon as the component reads it
    /// ([`Completion::wakes`]); only a tag with no spread attribute and no `children`
    /// attribute.
    wakes: FxHashMap<u32, Vec<Span>>,
    /// W-a: by the start of a local component tag's name, the getters the compiler wraps its
    /// props and children in, in source order ([`Completion::tag_getters`]).
    tag_getters: FxHashMap<u32, Vec<Span>>,
    /// W-a: each function's own reads of its props' `children` ([`Completion::children_reads`]):
    /// `p.children` of its first parameter `p` (a plain identifier with no default, never
    /// written), not `delete`'s operand; or a pattern whose first property is `children`,
    /// the first parameter's (no default) or a declarator's whose initializer is `p`.
    children_reads: FxHashMap<FnId, Vec<Span>>,
    /// K-Show: the tags of Solid's own components that run this module's code as they are
    /// created, by their names, in source order ([`Completion::hops`]).
    hops: Vec<(Span, Hop)>,
    /// The expression containers among the children [`Completion::wakes`] records (a single
    /// dynamic child; not a `<Show>`'s arrow child, whose body is JSX), the outermost only, in source order
    /// ([`Completion::in_woken_expression`]).
    woken_expressions: Vec<Span>,
    /// Ruling Mount, the consumed fact: each function's own `return` statements with an
    /// argument and its expression body, in source order, with what reading the value runs
    /// ([`Completion::returned`]).
    values: FxHashMap<FnId, Vec<Returned>>,
}

/// A value a function returns ([`Completion::returned`]): where, and what Solid's read of it
/// runs, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Returned {
    /// The `return` statement, or the arrow's expression body.
    pub statement: Span,
    /// `statement` is an arrow's expression body: no `return` step of its own.
    pub expression: bool,
    /// What reading the value runs, in the order Solid 2.0.4's `flatten` reads it.
    pub reads: Vec<Part>,
}

/// One part of a value Solid reads the way its `insert` (client) or `resolveSSRNode` (server)
/// does ([`Completion::returned`]): every function of `length` 0 it meets called until a value
/// that is not a function, every array read element by element, in order (`flatten`). A part
/// whose read may throw ends what is known to be read: the parts after it in the same read
/// are read only if it completes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Runs no code of the module's and throws nothing: a literal, a hole, text, a native
    /// element (a node the build already created, or the server's markup).
    Inert,
    /// A function literal with no formal parameter (`length` 0: the client's `flatten` calls
    /// only those, the server's every function), neither `async` nor a generator: the read
    /// calls it, then reads what it returns.
    Thunk(FnId),
    /// M14 K-For: a `<For>` tag ([`Items::rows`]), by its name's start, with its row callback.
    /// The read creates the rows, calling `function` once per element of its `each` (never
    /// empty), then reads each row's value. The hydrating client and the server create them at
    /// the tag already; the fresh client only when the value is read.
    Rows { tag: u32, function: FnId },
    /// Anything else: its read may run code the facts do not follow, or throw.
    Opaque,
}

/// What a tag of one of Solid's own components runs of this module's code as it is created
/// ([`Completion::hops`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hop {
    /// K-Show: the children its `children` getter evaluates directly
    /// ([`Completion::wakes`]), read by `Show` at its creation.
    Children,
    /// K-Show: the arrow written as its only child, its body an element or a fragment, which
    /// `Show` calls once at its creation (its container recorded in [`Completion::wakes`], excused once the call is
    /// proven).
    Calls(FnId),
}

/// W-a: the steps of one function's own code that may complete abruptly on one chain
/// ([`Oracle::abrupt_steps`]), in the order steps end (among those ending together, the inner
/// first), for the question of a tag's evaluation inside a getter: which steps before it may
/// stop it, leaving out its own getters ([`AbruptSteps::before`]).
pub struct AbruptSteps {
    /// The walk did not record the function: it stops at its start.
    unlisted: bool,
    /// The steps no server build makes eager at a tag ([`Oracle::hoisted`]).
    plain: Vec<Span>,
    /// The others: never left out.
    hoisted: Vec<Span>,
}

impl AbruptSteps {
    /// Whether a step before the node at `point` (a tag's evaluation, inside a getter it runs
    /// in) may complete abruptly, leaving out the steps inside `skip` (that tag's own getters,
    /// disjoint, in source order: they run when its component reads them,
    /// [`Completion::tag_getters`]) but for the reads a server build's hoisted props make at
    /// the tag ([`Oracle::hoisted`]). Every other step before it is judged, those of the getter
    /// holding the tag included. Each region of `skip` is passed in one search: the steps
    /// inside it end by its end, after any step holding it that ends there.
    pub fn before(&self, point: Span, skip: &[Span]) -> bool {
        if self.unlisted {
            return before(Span::empty(0), point);
        }
        for &step in &self.hoisted {
            solid_kernel::work::tick();
            if step.end > point.end {
                break;
            }
            if before(step, point) {
                return true;
            }
        }
        let key = |span: Span| (span.end, std::cmp::Reverse(span.start));
        let mut at = 0;
        while let Some(&step) = self.plain.get(at) {
            solid_kernel::work::tick();
            if step.end > point.end {
                return false;
            }
            if !before(step, point) {
                at += 1;
                continue;
            }
            let region = skip
                .partition_point(|region| region.start <= step.start)
                .checked_sub(1)
                .map(|index| skip[index])
                .filter(|region| step.end <= region.end);
            match region {
                None => return true,
                // Past every step inside the region (a step empty at its start aside: one
                // ending there may not be inside it).
                Some(region) if step.end > region.start => {
                    at = self
                        .plain
                        .partition_point(|&other| key(other) <= key(region));
                }
                Some(_) => at += 1,
            }
        }
        false
    }
}

/// Where the renderer's deferral of a node stands ([`Completion::deferral`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deferral {
    /// Not deferred, or every place holding it excused: it runs where its code does.
    Runs,
    /// Deferred until the tag whose name starts here wakes (W-a), at least.
    Waits(u32),
    /// Deferred, whatever wakes.
    Deferred,
}

/// Whether a place excuses a node in it ([`Completion::excuses`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Excuse {
    Yes,
    Waits(u32),
    Never,
}

/// No place ([`Excusal`]).
const NO_PLACE: u32 = u32::MAX;

/// The places the renderer defers known excused for the nodes nested in them, for one set of
/// woken tags that only grows (one run of `Executes`): by place, the nearest place holding it
/// not known excused for what it holds ([`Completion::nested`]'s index; [`NO_PLACE`]: none),
/// shortened as places are found excused, so each place holding many is walked past once
/// (W-a, [`Completion::deferral`]). A place holding another holds it whole, so whether it
/// excuses a node is the same for every node in the inner place.
pub struct Excusal {
    up: RefCell<Vec<u32>>,
}

impl Excusal {
    /// The nearest place holding the place at `index` that does not excuse it now
    /// ([`Completion::excuses`]), each found excused skipped from now on.
    fn blocker(
        &self,
        completion: &Completion,
        index: usize,
        woken: &dyn Fn(u32) -> bool,
    ) -> Option<usize> {
        let region = completion.nested[index].0;
        let mut up = self.up.borrow_mut();
        if up.is_empty() {
            up.extend(completion.nested.iter().map(|&(_, _, parent)| {
                solid_kernel::work::tick();
                parent.map_or(NO_PLACE, |parent| parent as u32)
            }));
        }
        let mut at = up[index];
        while at != NO_PLACE {
            solid_kernel::work::tick();
            if completion.excuses(at as usize, region, woken) != Excuse::Yes {
                break;
            }
            at = up[at as usize];
        }
        // Every place on the way is excused for all it holds: point each at the blocker.
        let mut on = up[index];
        while on != at {
            solid_kernel::work::tick();
            let next = up[on as usize];
            up[on as usize] = at;
            on = next;
        }
        up[index] = at;
        (at != NO_PLACE).then_some(at as usize)
    }
}

impl Completion {
    /// The record of `program`, whose call graph is `calls`, imports `imports` and JSX facts
    /// `jsx` (whether a component's prop or child is dynamic: [`Completion::getter`]);
    /// `meta_env`: the host attests Vite replaces `import.meta.env.*`; `intact`: whether F4
    /// answers that the module leaves a group of built-ins intact ([`premise`], [`TUPLE`],
    /// [`RENDERS`], [`Hazard::Client`]), each group asked at most once, only where a claim
    /// needs it. One walk of the
    /// program: callers keep it under the depth gate (a module whose `calls` is opaque is never
    /// asked).
    pub fn of(
        program: &Program<'_>,
        scoping: &Scoping,
        calls: &Calls,
        imports: &Imports,
        jsx: &JsxFacts,
        meta_env: bool,
        intact: &dyn Fn(Builtin) -> bool,
    ) -> Self {
        let count = calls.functions().len();
        let mut items = Items {
            scoping,
            calls,
            imports,
            jsx,
            comments: &program.comments,
            anchor: None,
            hoists: FxHashSet::default(),
            hoist: None,
            meta_env,
            intact,
            asked: std::cell::Cell::new((0, 0)),
            record: Completion {
                items: vec![Vec::new(); count],
                walked: vec![false; count],
                lazy: vec![false; count],
                generator: vec![false; count],
                loops: vec![Vec::new(); count],
                deferred: Vec::new(),
                reordered: Vec::new(),
                anchors: FxHashMap::default(),
                getters: Vec::new(),
                ends: FxHashMap::default(),
                declared: FxHashMap::default(),
                jumpy: FxHashSet::default(),
                homes: FxHashMap::default(),
                returns: RefCell::default(),
                unpremised: FxHashSet::default(),
                renders: std::cell::OnceCell::new(),
                props: FxHashMap::default(),
                nested: Vec::new(),
                wakes: FxHashMap::default(),
                tag_getters: FxHashMap::default(),
                children_reads: FxHashMap::default(),
                hops: Vec::new(),
                woken_expressions: Vec::new(),
                values: FxHashMap::default(),
            },
            params: FxHashSet::default(),
            stack: vec![Some(FnId::MODULE)],
            depths: vec![0],
            tuple: None,
            lexical: false,
            constant: false,
            direct: FxHashSet::default(),
            in_direct: false,
            scopes: vec![None],
            parameters: None,
            roots: FxHashMap::default(),
            holders: FxHashMap::default(),
            destructures: None,
            first: FxHashMap::default(),
            exporting: false,
            sources: FxHashMap::default(),
            closed: FxHashMap::default(),
            views: Vec::new(),
            spread_tags: FxHashSet::default(),
            deleted: FxHashSet::default(),
            tag_names: FxHashSet::default(),
            dynamics: Vec::new(),
            tag_uses: FxHashMap::default(),
        };
        items.record.walked[FnId::MODULE.index()] = true;
        items.visit_program(program);
        items.close_views();
        items.close_dynamics();
        let mut record = items.record;
        record.deferred = outermost(std::mem::take(&mut record.deferred));
        record.reordered = outermost(std::mem::take(&mut record.reordered));
        record.getters = outermost(std::mem::take(&mut record.getters));
        record.woken_expressions = outermost(std::mem::take(&mut record.woken_expressions));
        record.nest();
        for items in &mut record.items {
            // Among steps ending together, the inner one (it starts later) first: it runs first,
            // and a node's [`before`] reads only the first abrupt step.
            items.sort_by_key(|item| (item.span.end, std::cmp::Reverse(item.span.start)));
            if !record.getters.is_empty() {
                for item in items.iter_mut() {
                    solid_kernel::work::tick();
                    item.getter = within(&record.getters, item.span.start);
                }
            }
        }
        record
    }

    /// Where `site`'s evaluation ends: the call a function literal is given to (its arguments
    /// are evaluated first), the element a component's tag opens (its props are built first),
    /// the site's own end otherwise.
    pub fn site_end(&self, site: &Site) -> u32 {
        self.ends
            .get(&site.span.start)
            .copied()
            .unwrap_or(site.span.end)
            .max(site.span.end)
    }

    /// Whether the node starting at `start` is written in a loop or a `catch` clause of its
    /// own function (the innermost function or arrow holding it, class bodies aside): it may
    /// run zero times.
    pub fn looped(&self, calls: &Calls, start: u32) -> bool {
        self.looped_in(calls, calls.enclosing(start), start)
    }

    /// [`Completion::looped`], in the code of `function` (a class body's: of the function
    /// holding it), which holds the node starting at `start`.
    pub fn looped_in(&self, calls: &Calls, mut function: FnId, start: u32) -> bool {
        while calls.get(function).kind == FunctionKind::Class {
            let Some(parent) = calls.get(function).parent else {
                break;
            };
            function = parent;
        }
        within(&self.loops[function.index()], start)
    }

    /// Whether `span` sits where the renderer defers its evaluation: a component's props and
    /// children (getters the component reads when, and whether, it likes), a native element's
    /// expression containers (attributes and children an effect applies). Its tag is not.
    pub fn deferred(&self, span: Span) -> bool {
        within(&self.deferred, span.start)
    }

    /// [`Completion::deferred`], but where each place holding `span` is a component tag's
    /// props and children whose tag `woken` admits (W-a: a tag of [`Completion::wakes`] whose
    /// component is proven to read its `children` there), with `span` in one of the children
    /// its getter evaluates as soon as it is read: those run then, and the places nested in them
    /// (another tag's, a native element's containers) are judged on their own. `excusal`: the
    /// places already known excused, for one growing `woken` ([`Excusal`]).
    pub fn deferred_unless(
        &self,
        span: Span,
        woken: &dyn Fn(u32) -> bool,
        excusal: &Excusal,
    ) -> bool {
        self.deferral(span, woken, excusal) != Deferral::Runs
    }

    /// [`Completion::deferred_unless`], with what it waits on: the innermost place holding
    /// `span` that is not excused, when it is a tag's whose waking would excuse it.
    pub fn deferral(&self, span: Span, woken: &dyn Fn(u32) -> bool, excusal: &Excusal) -> Deferral {
        if !self.deferred(span) {
            return Deferral::Runs;
        }
        let offset = span.start;
        // The last place starting at or before `offset`; the innermost holding it is that place
        // or one holding it (the places nest).
        let mut at = self
            .nested
            .partition_point(|(region, _, _)| region.start <= offset)
            .checked_sub(1);
        let innermost = loop {
            let Some(index) = at else {
                return Deferral::Runs;
            };
            solid_kernel::work::tick();
            let (region, _, parent) = self.nested[index];
            if region.start <= offset && offset < region.end {
                break index;
            }
            at = parent;
        };
        match self.excuses(innermost, span, woken) {
            Excuse::Yes => {}
            Excuse::Waits(tag) => return Deferral::Waits(tag),
            Excuse::Never => return Deferral::Deferred,
        }
        // Every place holding the innermost one holds it whole: `span` is in one of a tag's
        // children exactly when that place is.
        let Some(blocker) = excusal.blocker(self, innermost, woken) else {
            return Deferral::Runs;
        };
        match self.excuses(blocker, self.nested[innermost].0, woken) {
            Excuse::Waits(tag) => Deferral::Waits(tag),
            Excuse::Yes | Excuse::Never => Deferral::Deferred,
        }
    }

    /// Whether the place at `index` of [`Completion::nested`] is excused for `span` inside it:
    /// a tag's, `span` in one of the children its getter evaluates at the read, the tag
    /// `woken` (or waiting on it).
    fn excuses(&self, index: usize, span: Span, woken: &dyn Fn(u32) -> bool) -> Excuse {
        solid_kernel::work::tick();
        let (_, tag, _) = self.nested[index];
        let Some(children) = tag.and_then(|tag| self.wakes.get(&tag)) else {
            return Excuse::Never;
        };
        let tag = tag.expect("a tag's children");
        // The children are disjoint, in source order: only the last starting at or before
        // `span` may hold it.
        let after = children.partition_point(|child| child.start <= span.start);
        if !after
            .checked_sub(1)
            .is_some_and(|last| span.end <= children[last].end)
        {
            Excuse::Never
        } else if woken(tag) {
            Excuse::Yes
        } else {
            Excuse::Waits(tag)
        }
    }

    /// An empty [`Excusal`] for this module's places (filled on its first question).
    pub fn excusal(&self) -> Excusal {
        Excusal {
            up: RefCell::new(Vec::new()),
        }
    }

    /// W-a: the local component tags (the starts of their names: their render sites') whose
    /// children getter evaluates some children directly as soon as the component reads it,
    /// with no spread attribute and no `children` attribute (Solid's compilers write the props
    /// as one object literal, the children last; `createComponent` passes it on as is, in
    /// every build of Solid 2.0.4): one element or fragment, or one dynamic expression that is
    /// not a condition; among several, the elements and fragments. Each dynamic expression
    /// among several children is wrapped in `memo` (which, with no owner, returns its function
    /// uncalled). A single condition child, and a single static-marked one (`/*@once*/`), are
    /// left out though the read runs them (both compilers keep them in the getter, a
    /// condition's test in a `memo` called in place): conservative, not required
    /// (`condition_shaped`).
    pub fn wakes(&self) -> impl Iterator<Item = u32> + '_ {
        self.wakes.keys().copied()
    }

    /// W-a: the getters the compiler wraps the props and children of the local component tag
    /// whose name starts at `tag` in ([`Completion::getter`]), in source order: their steps run
    /// when the component reads them, not while the tag is evaluated.
    pub fn tag_getters(&self, tag: u32) -> &[Span] {
        self.tag_getters.get(&tag).map_or(&[], Vec::as_slice)
    }

    /// W-a: `function`'s own reads of its props' `children` (each running the getter of the
    /// props object a tag hands it): `p.children` of its first parameter `p` (a plain
    /// identifier with no default, never written), not `delete`'s operand; or an object
    /// pattern whose first property is `children` (non-computed), its first parameter's with no
    /// default, or a declarator's whose initializer is `p` (asked at its
    /// [`Completion::anchor`]).
    pub fn children_reads(&self, function: FnId) -> &[Span] {
        self.children_reads
            .get(&function)
            .map_or(&[], Vec::as_slice)
    }

    /// K-Show: the tags of Solid's own components that run this module's code as they are
    /// created, by their names (each a component tag, its evaluation ending with its element:
    /// [`Completion::site_end`]), in source order, with what they run. A `<Show>`
    /// that [`Calls::component`] proves is Solid 2.0.4's (a plain tag name, every compiler's
    /// `createComponent(Show, …)` or the server's `Show(…)`), with only a `when` whose value is
    /// a literal both compilers pass as it is and that is truthy (no value, a non-empty
    /// string, `true`, a number other than `0` and `NaN`, `!` of a falsy literal) and at most
    /// one `keyed` that is a boolean literal or has no value: no spread, no `fallback`, no
    /// `children` attribute, nothing else. `Show` creates its memos at once, in every build,
    /// and the last one, its `when` truthy, reads `children` and calls a function child whose
    /// `length` is not 0 (solid-js 2.0.4's `Show`, client, development and server). Lowered
    /// (`lowerShow`, a production build's default), it is `when ? children : void 0` in place,
    /// the test a literal: the same children run there, a callback's body in place of its call.
    /// Where F4 vouches for `createMemo`'s built-ins ([`premise`]); the context the tag runs in
    /// and `createComponent`'s premise are the chain's ([`Completion::renders`]).
    pub fn hops(&self) -> &[(Span, Hop)] {
        &self.hops
    }

    /// Whether `span` sits in an expression container among the children a tag's getter
    /// evaluates ([`Completion::wakes`]: a single dynamic child):
    /// where a condition of the module's code may stand between the tag and `span`.
    pub fn in_woken_expression(&self, span: Span) -> bool {
        within(&self.woken_expressions, span.start)
    }

    /// K-Show: whether a tag whose name starts at `tag` is one of [`Completion::hops`].
    pub fn hop_at(&self, tag: u32) -> bool {
        self.hops
            .binary_search_by_key(&tag, |(name, _)| name.start)
            .is_ok()
    }

    /// Ruling Mount, the consumed fact: `function`'s own `return` statements with an argument,
    /// and its arrow expression body, in source order, each with what Solid's read of the
    /// value runs, in the order it reads it ([`Part`]): a fragment's children and an array's
    /// elements in order (a spread among them, or a dynamic expression in a fragment, is
    /// [`Part::Opaque`]), parentheses and TypeScript's wrappers looked through, a conditional
    /// or any other expression [`Part::Opaque`]. Which of those reads happen is
    /// `executes`' question (a consumed value, its return run and its argument completed).
    pub fn returned(&self, function: FnId) -> &[Returned] {
        self.values.get(&function).map_or(&[], Vec::as_slice)
    }

    /// Sorts [`Completion::nested`] and links each place to the innermost one holding it.
    fn nest(&mut self) {
        self.nested
            .sort_by_key(|(region, _, _)| (region.start, std::cmp::Reverse(region.end)));
        let mut open: Vec<usize> = Vec::new();
        for index in 0..self.nested.len() {
            solid_kernel::work::tick();
            let region = self.nested[index].0;
            while open
                .last()
                .is_some_and(|&last| self.nested[last].0.end <= region.start)
            {
                open.pop();
            }
            self.nested[index].2 = open.last().copied();
            open.push(index);
        }
    }

    /// Whether `span` sits in a destructuring pattern: it runs after the value destructured,
    /// which is written after it, so the order of the steps' ends is not the order they run in
    /// (review of #F1).
    pub fn reordered(&self, span: Span) -> bool {
        within(&self.reordered, span.start)
    }

    /// Where the destructuring pattern at exactly `span` runs, when it is one a declarator with
    /// an initializer binds (`const { a } = props`) or a parameter's (`function C({ a })`):
    /// the span from the pattern to the end of its declarator or parameter. Its own step (the
    /// properties it reads, the iterator it takes) ends there, after the value it destructures
    /// (the initializer, the parameter's default), which is written after it: what a node
    /// inside that value runs after is never the pattern's step. `None` for any other span.
    pub fn anchor(&self, span: Span) -> Option<Span> {
        self.anchors
            .get(&span.start)
            .filter(|(end, _)| *end == span.end)
            .map(|&(_, anchor)| Span::new(span.start, anchor))
    }

    /// Whether `span` sits in a getter the compiler wraps a prop or the children of a local
    /// component's tag in (the tag reads a binding holding a function of the module): an
    /// attribute other than `ref` whose value is dynamic (Babel's `isDynamic(value, {
    /// checkMember: true, checkTags: true })`, the JSX facts' `with_tags`) with no comment
    /// before it (the static marker, whatever its text), and the children when the props get a
    /// `children` getter (several kept, or one element, fragment or dynamic expression with
    /// no comment before it). Both of Solid 2.0.4's builds, and both modes of each, pass them
    /// as getters on the props object and `createComponent` calls the component with that
    /// object, reading none of them: their bodies run when, and whether, the component reads them,
    /// never before its body starts. A spread, `ref`, a static value or a marked one is
    /// evaluated while the tag builds the props. The SSR builds' hoisted props
    /// (`hoistProps`) read the bindings a getter closes over at the tag too, in a function
    /// nested in it as well: those reads are steps there ([`Oracle::first_abrupt_eager`],
    /// [`Hazard::Hoisted`]).
    pub fn getter(&self, span: Span) -> bool {
        within(&self.getters, span.start)
    }

    /// `async` or a generator: a call does not run its whole body.
    pub fn lazy(&self, function: FnId) -> bool {
        self.lazy[function.index()]
    }

    /// Whether F4 vouches for the built-ins Solid 2.0.4's code relies on to run the proven
    /// primitive call `call` ([`premise`]): its compute function runs at creation only then.
    pub fn premised(&self, call: NodeId) -> bool {
        !self.unpremised.contains(&call)
    }

    /// Whether the chain that reached `function` through `via` (the function holding the site
    /// and the site's start) handed it, as its first argument, the props object a render does
    /// (M14-P2, [`Primitive::Props`]): `function` is one of [`Completion::props`]'s, and either
    /// an importer renders it (`via` is the module past its end, `executes`' exported entry:
    /// an exported component under the owner's lifetime premise and ruling P2, the unseen
    /// parent's props an object, `createComponent` passing `props || {}` in every build; ruling
    /// E's chains never ask, `Oracle::contextual`), or a tag of this module with no spread
    /// attribute renders it there (Solid's compiler builds an object literal of its props, and
    /// `createComponent` passes it on as is, in every build).
    pub fn props_given(&self, function: FnId, via: Option<(FnId, u32)>) -> bool {
        let Some(sites) = self.props.get(&function) else {
            return false;
        };
        match via {
            Some((FnId::MODULE, u32::MAX)) => true,
            Some(site) => sites.contains(&site),
            None => false,
        }
    }

    /// Whether F4 vouches for the built-ins `createComponent` relies on to call a component
    /// at once ([`RENDERS`]: `Function.prototype.bind`, `Object.assign`): a tag of the module
    /// rendering a local component, an importer rendering an exported one. `false` until
    /// [`Completion::vouch_renders`] answers.
    pub fn renders(&self) -> bool {
        self.renders.get().copied().unwrap_or(false)
    }

    /// Answers [`Completion::renders`] with `intact` (F4's, as [`Completion::of`]'s), once:
    /// asked by whoever builds `executes`, not by the walk (F4 costs a walk of its own, which a
    /// module whose `executes` nobody asks does not pay).
    pub fn vouch_renders(&self, intact: &dyn Fn(Builtin) -> bool) {
        self.renders
            .get_or_init(|| RENDERS.iter().all(|&group| intact(group)));
    }

    /// A generator: a call runs none of its body.
    pub fn generator(&self, function: FnId) -> bool {
        self.generator[function.index()]
    }
}

/// Whether one of `regions` (disjoint, in source order) holds `offset`.
fn within(regions: &[Span], offset: u32) -> bool {
    let after = regions.partition_point(|region| region.start <= offset);
    after
        .checked_sub(1)
        .is_some_and(|index| offset < regions[index].end)
}

/// `regions` sorted, those inside another dropped.
fn outermost(mut regions: Vec<Span>) -> Vec<Span> {
    regions.sort_by_key(|region| (region.start, std::cmp::Reverse(region.end)));
    let mut kept: Vec<Span> = Vec::with_capacity(regions.len());
    for region in regions {
        solid_kernel::work::tick();
        if kept.last().is_none_or(|last| region.start >= last.end) {
            kept.push(region);
        }
    }
    kept
}

impl Oracle<'_> {
    /// Whether `range.function`'s own code completes normally from its entry through the step
    /// ending at `range.end` (module documentation): on the chain `via` reached it by, where a
    /// `return`, `break` or `continue` before the point stops it and a binding of a function up
    /// the chain counts as initialized when its declaration ends before the site leading out of
    /// that function.
    pub fn completes(
        &self,
        completion: &Completion,
        range: Upto,
        via: Via<'_>,
        ask: Ask,
    ) -> Completes {
        match self.first_abrupt(completion, range.function, Some(via), ask) {
            Some(runs) if before(runs.span, Span::new(range.start, range.end)) => {
                Completes::Abrupt(runs)
            }
            _ => Completes::Completes,
        }
    }

    /// The first step of `function`'s own code, in the order steps end, that may complete
    /// abruptly: on the chain `via` reached it by, or (`None`) wherever it is called, where
    /// its `return`s are how it completes and no binding of an enclosing function is
    /// initialized. A function the walk did not record stops at its start.
    pub fn first_abrupt(
        &self,
        completion: &Completion,
        function: FnId,
        via: Option<Via<'_>>,
        ask: Ask,
    ) -> Option<Runs> {
        self.first_among(completion, function, via, ask, false, false)
    }

    /// [`Oracle::first_abrupt`] among the steps outside the getters of local components' props
    /// and children ([`Completion::getter`]), and the reads of bindings in them a server build
    /// may make eager ([`Oracle::hoisted`]): what may stop the code before a node outside
    /// them. A getter's steps run when the component reads it, inside the component's run,
    /// whose own step (the tag: `Kind::Jsx`) any node after the tag counts.
    pub fn first_abrupt_eager(
        &self,
        completion: &Completion,
        function: FnId,
        via: Option<Via<'_>>,
        ask: Ask,
    ) -> Option<Runs> {
        self.first_among(completion, function, via, ask, true, false)
    }

    /// [`Oracle::first_abrupt`] once the module has loaded (ruling L): the first step, among
    /// those not rooted in a foreign import ([`Oracle::foreign`]), that may complete abruptly.
    /// A step rooted in one reads that import, or reads a member of, calls, constructs, tags a
    /// template with, converts or destructures a value of that module's (the walk's
    /// `Items::root`): what it runs is the other module's code, and its binding is initialized
    /// wherever the importer's evaluation reaches this module (an import cycle is the premise's
    /// gap). Everything this module evaluates for such a step in its own order (an argument's
    /// steps, a local callee's own steps, a computed key) is a step of its own, judged as ever: a
    /// visible throw, a local helper that throws, a temporal dead zone, a global a build lacks
    /// still stop it. What the other module does with what it is handed (calls a function
    /// literal, reads a getter, converts an object) is not judged: if the export renders, the
    /// module loaded (ruling L), so where that throws the answer is vacuous, not wrong.
    ///
    /// It never contradicts the dead-code fact: whatever `Modes::find_dead` (D2,
    /// `Modes::load`) proves is a certain load-time throw (a member of a literal `null` or
    /// `undefined`, a `throw`, a call of a local function that never completes) is a local
    /// step, never rooted in an import, so this declines there too
    /// (`solid_check/tests/executes.rs`, `ruling_l_agrees_with_dead_code`).
    pub fn first_abrupt_loaded(
        &self,
        completion: &Completion,
        function: FnId,
        via: Option<Via<'_>>,
        ask: Ask,
    ) -> Option<Runs> {
        self.first_among(completion, function, via, ask, false, true)
    }

    /// Whether a getter's `item` runs while the tag builds its props in `ask`'s build: outside
    /// the client build, a read of a binding that may not be initialized (`Kind::Uninitialized`:
    /// a `let`, `const`, class or parameter, an import, a binding of the parameters' scope). The
    /// SSR compiler's `hoistProps` (on by default; no host attests it off) moves a props object
    /// with a getter into a module-level constructor and passes it the bindings the getters
    /// close over as arguments, read at the tag (`crates/solid_emit_ssr/src/hoist.rs`): one in
    /// its temporal dead zone throws before the component runs. What a function nested in the
    /// getter reads is recorded apart ([`Hazard::Hoisted`]). The getters themselves, and every
    /// other step in them, stay lazy; the DOM builds hoist nothing. The bindings the compiler
    /// keeps out (assigned, declared twice or after the site, a getter using its receiver)
    /// count all the same: which they are depends on the output program (a write in a dropped
    /// handler does not count, the order is its walk's).
    fn hoisted(item: &Item, ask: Ask) -> bool {
        ask.builds != Builds::Client
            && matches!(
                item.hazard,
                Hazard::Lexical(_)
                    | Hazard::Import(_)
                    | Hazard::Hoisted(_)
                    | Hazard::Always(Kind::Uninitialized)
            )
    }

    /// W-a: the steps of `function`'s own code that may complete abruptly on the chain `via`,
    /// in the order steps end, found once for every node of the function
    /// ([`AbruptSteps::before`]).
    pub fn abrupt_steps(
        &self,
        completion: &Completion,
        function: FnId,
        via: Via<'_>,
        ask: Ask,
    ) -> AbruptSteps {
        let mut steps = AbruptSteps {
            unlisted: !completion.walked[function.index()],
            plain: Vec::new(),
            hoisted: Vec::new(),
        };
        if steps.unlisted {
            return steps;
        }
        let mut proving = Vec::new();
        for item in &completion.items[function.index()] {
            solid_kernel::work::tick();
            if self
                .abrupt(completion, function, item, Some(via), ask, &mut proving)
                .unwrap_or(true)
            {
                if Self::hoisted(item, ask) {
                    steps.hoisted.push(item.span);
                } else {
                    steps.plain.push(item.span);
                }
            }
        }
        steps
    }

    fn first_among(
        &self,
        completion: &Completion,
        function: FnId,
        via: Option<Via<'_>>,
        ask: Ask,
        eager: bool,
        loaded: bool,
    ) -> Option<Runs> {
        if !completion.walked[function.index()] {
            return Some(Runs {
                span: Span::empty(0),
                kind: Kind::Unlisted,
            });
        }
        let mut proving = Vec::new();
        completion.items[function.index()]
            .iter()
            .find(|item| {
                solid_kernel::work::tick();
                !(eager && item.getter && !Self::hoisted(item, ask))
                    && !(loaded && item.root.is_some_and(|root| (self.foreign)(root)))
                    && self
                        .abrupt(completion, function, item, via, ask, &mut proving)
                        .unwrap_or(true)
            })
            .map(|item| Runs {
                span: item.span,
                kind: item.kind(),
            })
    }

    /// `item` of `function`'s own code may complete abruptly: on a chain (`via`), or wherever
    /// it is called. `None`: a proof it needs recursed too deep to know.
    fn abrupt(
        &self,
        completion: &Completion,
        function: FnId,
        item: &Item,
        via: Option<Via<'_>>,
        ask: Ask,
        proving: &mut Vec<FnId>,
    ) -> Option<bool> {
        if (self.reach)(item.span) == Run::Never {
            return Some(false);
        }
        Some(match &item.hazard {
            Hazard::Always(_) => true,
            Hazard::Exit(_) => via.is_some(),
            Hazard::Lexical(symbol) => {
                !self.initialized(completion, *symbol, function, item.span.start, via)
            }
            Hazard::Import(symbol) => !(self.ready)(*symbol),
            // The caller's context unknown: the primitive may throw there (`Oracle::contextual`).
            Hazard::Call(Callee::Primitive(_)) if self.contextual => true,
            Hazard::Call(Callee::Primitive(Primitive::Completes(completes))) => !completes,
            // M14-P2: only on a chain that handed the function a render's props; never in a
            // proof that a called function returns (`via` is `None` there: any argument).
            Hazard::Call(Callee::Primitive(Primitive::Props(completes))) => {
                !(*completes
                    && via.is_some_and(|via| completion.props_given(function, via(function))))
            }
            Hazard::Call(Callee::Primitive(Primitive::Client(completes))) => {
                !(*completes && ask.builds == Builds::Client)
            }
            Hazard::Call(Callee::Primitive(Primitive::Effect(compute, effect)))
                if ask.builds == Builds::Client =>
            {
                compute.is_none() || effect.is_none()
            }
            // Each half a chain of its own (a function literal written in place).
            Hazard::Call(Callee::Primitive(
                Primitive::RenderEffect(compute, effect) | Primitive::Effect(compute, effect),
            )) => {
                for half in [compute, effect] {
                    let Some(half) = half else {
                        return Some(true);
                    };
                    if !self.prove(completion, *half, ask, proving)?.returns() {
                        return Some(true);
                    }
                }
                false
            }
            Hazard::Call(Callee::Function(callee)) => match callee {
                Some(callee) => !self.prove(completion, *callee, ask, proving)?.returns(),
                None => true,
            },
            Hazard::Tuple(proven) => !proven,
            Hazard::Client(_) => ask.builds != Builds::Server,
            Hazard::Read(_) => true,
            Hazard::Hoisted(symbol) => {
                ask.builds != Builds::Client
                    && !self.initialized(completion, *symbol, function, item.span.start, via)
            }
        })
    }

    /// [`Oracle::completes`], with what the caller vouches for ([`Vouch`]): the first step of
    /// `range.function`'s own code before the point that may complete abruptly, outside
    /// [`Vouch::skip`], neither a read [`Vouch::read`] accepts nor a call of a function
    /// [`Vouch::inline`] names whose own steps all complete (each such step judged as here,
    /// on the chain through the call). Nothing is kept: a called function's proof is
    /// [`Oracle::completes`]' own. A vouched read is the caller's claim, with its premises
    /// ([`Read`]: no read hook of the module's; an unseen parent's props getter returns). Only
    /// the range's own steps are judged: what an effect or `onSettled` registered on the way
    /// does at the first flush (install Solid's write hook, remove an element) is the caller's
    /// to prove (F2: `writes::Scan::harmless`).
    pub fn completes_vouched(
        &self,
        completion: &Completion,
        range: Upto,
        via: Via<'_>,
        ask: Ask,
        vouch: &Vouch<'_>,
    ) -> Completes {
        let function = range.function;
        if !completion.walked[function.index()] {
            return Completes::Abrupt(Runs {
                span: Span::empty(0),
                kind: Kind::Unlisted,
            });
        }
        let point = Span::new(range.start, range.end);
        let mut proving = Vec::new();
        // Each inlined callee proven once: from the earliest call start its steps were proven
        // on (a later call's bindings are initialized wherever an earlier one's are).
        let mut proven: FxHashMap<FnId, u32> = FxHashMap::default();
        for item in &completion.items[function.index()] {
            solid_kernel::work::tick();
            if !before(item.span, point) || skipped(vouch.skip, item.span) {
                continue;
            }
            let abrupt = match &item.hazard {
                Hazard::Read(read) if (vouch.read)(*read) => false,
                Hazard::Call(Callee::Function(Some(callee)))
                    if (vouch.inline)(*callee) && (self.reach)(item.span) != Run::Never =>
                {
                    let start = item.span.start;
                    if proven
                        .get(callee)
                        .is_some_and(|&earliest| earliest <= start)
                    {
                        continue;
                    }
                    let through = |of: FnId| {
                        if of == *callee {
                            Some((function, start))
                        } else {
                            via(of)
                        }
                    };
                    !completion.walked[callee.index()]
                        || completion.lazy[callee.index()]
                        || completion.items[callee.index()].iter().any(|inner| {
                            solid_kernel::work::tick();
                            match &inner.hazard {
                                Hazard::Read(read) if (vouch.read)(*read) => false,
                                Hazard::Exit(_) => false,
                                _ => self
                                    .abrupt(
                                        completion,
                                        *callee,
                                        inner,
                                        Some(&through),
                                        ask,
                                        &mut proving,
                                    )
                                    .unwrap_or(true),
                            }
                        })
                        || {
                            proven.insert(*callee, start);
                            false
                        }
                }
                _ => self
                    .abrupt(completion, function, item, Some(via), ask, &mut proving)
                    .unwrap_or(true),
            };
            if abrupt {
                return Completes::Abrupt(Runs {
                    span: item.span,
                    kind: item.kind(),
                });
            }
        }
        Completes::Completes
    }

    /// The lexical binding `symbol` is initialized when `function` reads it at `at`: declared
    /// before in the function itself, or, on the chain, before the site that leads out of the
    /// function declaring it (at most 64 steps up).
    fn initialized(
        &self,
        completion: &Completion,
        symbol: SymbolId,
        function: FnId,
        at: u32,
        via: Option<Via<'_>>,
    ) -> bool {
        if completion.jumpy.contains(&symbol) {
            return false;
        }
        let Some(&end) = completion.declared.get(&symbol) else {
            return false;
        };
        let home = self.home(completion, symbol);
        if home == function {
            return end <= at;
        }
        let Some(via) = via else {
            return false;
        };
        let mut current = function;
        for _ in 0..64 {
            solid_kernel::work::tick();
            let Some((from, exit)) = via(current) else {
                return false;
            };
            if from == home {
                return end <= exit;
            }
            current = from;
        }
        false
    }

    /// The function whose own scope declares `symbol` (the module's when none does).
    fn home(&self, completion: &Completion, symbol: SymbolId) -> FnId {
        let scoping = self.scoping;
        let mut scope = Some(scoping.symbol_scope_id(symbol));
        while let Some(id) = scope {
            solid_kernel::work::tick();
            if let Some(&function) = completion.homes.get(&id) {
                return function;
            }
            scope = scoping.scope_parent_id(id);
        }
        FnId::MODULE
    }

    /// Whether `function`, called, completes normally in `ask`'s build (module documentation),
    /// kept per build once decided: `None` when the proof recursed too deep to know (nothing
    /// on that path is kept). `proving`: the functions being proven, outermost first; one
    /// reached again is in a cycle, and not proven whichever is asked first.
    fn prove(
        &self,
        completion: &Completion,
        function: FnId,
        ask: Ask,
        proving: &mut Vec<FnId>,
    ) -> Option<Proof> {
        let index = function.index();
        if let Some(&known) =
            completion
                .returns
                .borrow()
                .get(&(ask.builds, self.contextual, function))
        {
            return Some(known);
        }
        if proving.contains(&function) {
            return Some(Proof::No);
        }
        if !completion.walked[index] || completion.lazy[index] {
            return Some(self.keep(completion, function, ask, Proof::No));
        }
        if proving.len() > RECURSION {
            return None;
        }
        proving.push(function);
        let mut height = 0;
        let mut proof = Proof::Returns(0);
        for item in &completion.items[index] {
            solid_kernel::work::tick();
            let abrupt = match &item.hazard {
                // The chain of calls below: its length decides, not the depth asked from.
                Hazard::Call(Callee::Function(Some(callee)))
                    if (self.reach)(item.span) != Run::Never =>
                {
                    match self.prove(completion, *callee, ask, proving) {
                        None => None,
                        Some(Proof::Returns(below)) => {
                            height = height.max(below + 1);
                            Some(height > DEEPEST)
                        }
                        Some(Proof::No) => Some(true),
                    }
                }
                _ => self.abrupt(completion, function, item, None, ask, proving),
            };
            match abrupt {
                None => {
                    proving.pop();
                    return None;
                }
                Some(true) => {
                    proof = Proof::No;
                    break;
                }
                Some(false) => {}
            }
        }
        proving.pop();
        if let Proof::Returns(_) = proof {
            proof = Proof::Returns(height);
        }
        Some(self.keep(completion, function, ask, proof))
    }

    fn keep(&self, completion: &Completion, function: FnId, ask: Ask, proof: Proof) -> Proof {
        completion
            .returns
            .borrow_mut()
            .insert((ask.builds, self.contextual, function), proof);
        proof
    }
}

impl Proof {
    /// Proven to return: every step completes, and the chain of calls below is short enough.
    fn returns(self) -> bool {
        matches!(self, Proof::Returns(height) if height <= DEEPEST)
    }
}

impl Item {
    fn kind(&self) -> Kind {
        match &self.hazard {
            Hazard::Always(kind) | Hazard::Exit(kind) => kind.clone(),
            Hazard::Lexical(_) | Hazard::Import(_) | Hazard::Hoisted(_) => Kind::Uninitialized,
            Hazard::Call(_) | Hazard::Read(Read::Call(_)) => Kind::Call,
            Hazard::Read(Read::Member(_)) => Kind::Getter,
            Hazard::Tuple(_) => Kind::Iterator,
            Hazard::Client(kind) => kind.clone(),
        }
    }
}

/// The walk behind [`Completion::of`]: each function's own items.
struct Items<'w> {
    scoping: &'w Scoping,
    calls: &'w Calls,
    imports: &'w Imports,
    jsx: &'w JsxFacts,
    /// The program's comments, by their start.
    comments: &'w [Comment],
    /// The pattern about to be walked that a declarator with an initializer binds, or a
    /// parameter's, and where its own step ends ([`Completion::anchor`]).
    anchor: Option<(NodeId, u32)>,
    /// The starts of the props and children of component tags (any tag) the compiler may pass
    /// behind a getter, hoisted with its captures on the server ([`Hazard::Hoisted`]).
    hoists: FxHashSet<u32>,
    /// The outermost such getter the walk is in: the depth of the walk's function stack there,
    /// and its span.
    hoist: Option<(usize, Span)>,
    meta_env: bool,
    /// F4's `intact` ([`Completion::of`]), and its answers once asked: the groups asked, and
    /// those intact among them.
    intact: &'w dyn Fn(Builtin) -> bool,
    asked: std::cell::Cell<(u16, u16)>,
    record: Completion,
    /// The parameters' bindings, read as lexical ones (initialized in order).
    params: FxHashSet<SymbolId>,
    /// The functions the walk is in, innermost last (`None`: not one of the call graph's).
    stack: Vec<Option<FnId>>,
    /// For each of them, how many loops and `catch` clauses of its own code the walk is in.
    depths: Vec<u32>,
    /// The array pattern of `const [a, b] = call(…)` about to be walked, and the call.
    tuple: Option<(NodeId, NodeId)>,
    /// The walk is in a `let`, `const` or `using` declaration.
    lexical: bool,
    /// The walk is in a `const` declaration.
    constant: bool,
    /// The starts of the `var` declarations written directly in a function's body or the
    /// module's (an `export` aside): the only ones whose declarators run whenever the code
    /// before them completes.
    direct: FxHashSet<u32>,
    /// The walk is in one of [`Items::direct`]'s declarations.
    in_direct: bool,
    /// The scope of each function the walk is in, innermost last.
    scopes: Vec<Option<ScopeId>>,
    /// The walk is in the parameters of the function of this scope (its body's declarations
    /// are not visible to them, or not initialized yet).
    parameters: Option<ScopeId>,
    /// [`Items::root`]'s answers, by node: a chain is followed once.
    roots: FxHashMap<NodeId, Option<SymbolId>>,
    /// The module's `const` bindings whose initializer's value is an import's
    /// ([`Items::root`]), with that import: a `const` is never written, so it holds that value
    /// once initialized (its read is a step of its own, judged as ever).
    holders: FxHashMap<SymbolId, SymbolId>,
    /// The pattern about to be walked that a module-level declarator binds whose initializer's
    /// value is an import's ([`Items::root`]), and that import.
    destructures: Option<(NodeId, SymbolId)>,
    /// Each function's first parameter, where it is a plain identifier with no default, never
    /// written: the props a render hands a component (M14-P2, [`Items::view`]).
    first: FxHashMap<FnId, SymbolId>,
    /// The walk is in an exported variable declaration, outside the functions it holds.
    exporting: bool,
    /// The `const` bindings initialized with a [`Source`] (one identifier, not exported), and
    /// what they hold ([`Items::view`]).
    sources: FxHashMap<SymbolId, Source>,
    /// How many references of each of [`Items::sources`] are arguments of a proven `merge` or
    /// `omit` that returns a fresh view of it ([`Items::view`]): one whose every reference is,
    /// nothing else holds, so nothing gives its object a prototype (`Object.setPrototypeOf(D,
    /// proxy)`, which F4 leaves to a literal's `const`) whose `has` trap `merge`'s `in` runs.
    closed: FxHashMap<SymbolId, u32>,
    /// The items a `merge` or `omit` of such `const`s recorded: each function's, by index,
    /// with the `const`s ([`Items::close_views`] withdraws the claim where one is not closed).
    views: Vec<(FnId, usize, Vec<SymbolId>)>,
    /// The starts of the names of component tags with a spread attribute: what such a tag
    /// hands the component is not an object literal of its props ([`Completion::props`]).
    spread_tags: FxHashSet<u32>,
    /// The starts of the static members `delete` removes: no getter runs (W-a,
    /// [`Completion::children_reads`]).
    deleted: FxHashSet<u32>,
    /// K-Dynamic: the starts of the identifiers naming a component tag (opening and closing)
    /// and of each candidate `<Dynamic>`'s `component` value ([`Items::close_dynamics`]).
    tag_names: FxHashSet<u32>,
    /// K-Dynamic: each `<Dynamic component={C}>` whose own premises hold: its name, `C`'s
    /// binding and the function it holds.
    dynamics: Vec<(Span, SymbolId, FnId)>,
    /// K-Dynamic: by binding, how many of its references [`Items::tag_names`] holds.
    tag_uses: FxHashMap<SymbolId, usize>,
}

/// What a `merge` or `omit` source holds (M14-P2, [`Items::view`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// A falsy literal: `merge` skips it.
    Falsy,
    /// An object or array literal (any properties, getters included, no `__proto__` key: its
    /// prototype the built-in one), or the props a render hands a component.
    Object,
}

/// The globals a read of cannot throw in the browser: not `window` or `document`, which a Web
/// Worker lacks (the client build's entries load there too).
const GLOBALS: [&str; 4] = ["undefined", "NaN", "Infinity", "globalThis"];

impl Items<'_> {
    /// Records the `var` declarations written directly in `statements` ([`Items::direct`]).
    fn directly(&mut self, statements: &[Statement<'_>]) {
        for statement in statements {
            let declaration = match statement {
                Statement::VariableDeclaration(declaration) => Some(&**declaration),
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::VariableDeclaration(declaration) => Some(&**declaration),
                    _ => None,
                },
                _ => None,
            };
            if let Some(declaration) = declaration
                && declaration.kind == VariableDeclarationKind::Var
            {
                self.direct.insert(declaration.span.start);
            }
        }
    }

    /// Whether F4 answers that the module leaves every group of `groups` intact, each group
    /// asked once.
    fn intact(&self, groups: &[Builtin]) -> bool {
        groups.iter().all(|&group| {
            let bit = 1u16 << group as u8;
            let (asked, intact) = self.asked.get();
            if asked & bit != 0 {
                return intact & bit != 0;
            }
            let answer = (self.intact)(group);
            self.asked
                .set((asked | bit, if answer { intact | bit } else { intact }));
            answer
        })
    }

    /// `claim`, a call of `primitive` (`derive`: given a function literal first), where F4
    /// answers that the module leaves intact the built-ins Solid 2.0.4's code for it relies
    /// on ([`premise`]); otherwise not proven. Asked only of a claim that holds otherwise.
    fn premised(
        &mut self,
        call: NodeId,
        primitive: SolidPrimitive,
        derive: bool,
        claim: Primitive,
    ) -> Primitive {
        let holds = match claim {
            Primitive::Completes(holds) | Primitive::Client(holds) | Primitive::Props(holds) => {
                holds
            }
            Primitive::Effect(compute, effect) | Primitive::RenderEffect(compute, effect) => {
                compute.is_some() || effect.is_some()
            }
        };
        if holds && !self.intact(premise(primitive, derive)) {
            self.record.unpremised.insert(call);
            Primitive::Completes(false)
        } else {
            claim
        }
    }

    fn push(&mut self, span: Span, hazard: Hazard) {
        if let Some(Some(function)) = self.stack.last() {
            self.record.items[function.index()].push(Item {
                span,
                hazard,
                getter: false,
                root: None,
            });
        }
    }

    /// [`Items::push`], the step's value coming from the import `root`, if any.
    fn push_rooted(&mut self, span: Span, hazard: Hazard, root: Option<SymbolId>) {
        self.push(span, hazard);
        if root.is_some()
            && let Some(Some(function)) = self.stack.last()
            && let Some(item) = self.record.items[function.index()].last_mut()
        {
            item.root = root;
        }
    }

    fn always(&mut self, span: Span, kind: Kind) {
        self.push(span, Hazard::Always(kind));
    }

    /// Walks `inner`, the loop or `catch` clause at `span`, in the current function.
    fn region(&mut self, span: Span, inner: impl FnOnce(&mut Self)) {
        if let (Some(depth), Some(Some(function))) = (self.depths.last_mut(), self.stack.last()) {
            if *depth == 0 {
                self.record.loops[function.index()].push(span);
            }
            *depth += 1;
        } else if let Some(depth) = self.depths.last_mut() {
            *depth += 1;
        }
        inner(self);
        if let Some(depth) = self.depths.last_mut() {
            *depth -= 1;
        }
    }

    fn enter(&mut self, node: NodeId, scope: Option<ScopeId>, lazy: bool, generator: bool) {
        let function = self.calls.function(node);
        if let Some(function) = function {
            self.record.walked[function.index()] = true;
            self.record.lazy[function.index()] = lazy || generator;
            self.record.generator[function.index()] = generator;
            if let Some(scope) = scope {
                self.record.homes.insert(scope, function);
            }
        }
        self.stack.push(function);
        self.depths.push(0);
        self.scopes.push(scope);
    }

    fn leave(&mut self) {
        self.stack.pop();
        self.depths.pop();
        self.scopes.pop();
    }

    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.scoping
            .get_reference(identifier.reference_id())
            .symbol_id()
    }

    /// The import whose value `expression` is (ruling L): an import read (a value import, not
    /// ambient) or a read of a module `const` initialized with such a value
    /// ([`Items::holders`]), a static member or a member under a string or number literal of such a value
    /// (the getter it may run is that module's, and a literal key converts nothing), and a call,
    /// `new` or tagged template whose callee or tag is one (a call of Solid's primitives aside:
    /// the list has its own entries for them). Asked in the module's own code only, where
    /// [`Oracle::first_abrupt_loaded`] reads it; `None` everywhere else. Memoized by node, so a
    /// chain of members and calls is followed once, whichever of its nodes asks first.
    fn root(&mut self, expression: &Expression<'_>) -> Option<SymbolId> {
        if self.stack.last() != Some(&Some(FnId::MODULE)) {
            return None;
        }
        let mut chain: Vec<NodeId> = Vec::new();
        let mut current = expression.get_inner_expression();
        let literal_key = |key: &Expression<'_>| {
            matches!(
                key.get_inner_expression(),
                Expression::StringLiteral(_) | Expression::NumericLiteral(_)
            )
        };
        let found = loop {
            solid_kernel::work::tick();
            if let Some(&known) = self.roots.get(&current.node_id()) {
                break known;
            }
            chain.push(current.node_id());
            let next = match current {
                Expression::Identifier(identifier) => {
                    break self.symbol(identifier).and_then(|symbol| {
                        if self.imports.get(symbol).is_some()
                            && !self.scoping.symbol_flags(symbol).is_ambient()
                        {
                            Some(symbol)
                        } else {
                            self.holders.get(&symbol).copied()
                        }
                    });
                }
                Expression::StaticMemberExpression(member) => &member.object,
                Expression::ComputedMemberExpression(member) if literal_key(&member.expression) => {
                    &member.object
                }
                Expression::CallExpression(call)
                    if self.calls.primitive(call.node_id()).is_none() =>
                {
                    &call.callee
                }
                Expression::NewExpression(new) => &new.callee,
                Expression::TaggedTemplateExpression(tagged) => &tagged.tag,
                Expression::ChainExpression(chain) => match &chain.expression {
                    ChainElement::CallExpression(call)
                        if self.calls.primitive(call.node_id()).is_none() =>
                    {
                        &call.callee
                    }
                    ChainElement::StaticMemberExpression(member) => &member.object,
                    ChainElement::ComputedMemberExpression(member)
                        if literal_key(&member.expression) =>
                    {
                        &member.object
                    }
                    ChainElement::TSNonNullExpression(inner) => &inner.expression,
                    _ => break None,
                },
                _ => break None,
            };
            current = next.get_inner_expression();
        };
        for node in chain {
            self.roots.insert(node, found);
        }
        found
    }

    /// A read of `identifier`.
    fn read(&mut self, identifier: &IdentifierReference<'_>) {
        let span = identifier.span;
        let Some(symbol) = self.symbol(identifier) else {
            if !GLOBALS.contains(&identifier.name.as_str()) {
                self.always(
                    span,
                    Kind::Global(CompactStr::from(identifier.name.as_str())),
                );
            }
            return;
        };
        if self.params.contains(&symbol) {
            self.push(span, Hazard::Lexical(symbol));
            return;
        }
        if self
            .parameters
            .is_some_and(|scope| self.scoping.symbol_scope_id(symbol) == scope)
        {
            self.always(span, Kind::Uninitialized);
            return;
        }
        let flags = self.scoping.symbol_flags(symbol);
        if flags.is_ambient() {
            self.always(span, Kind::Uninitialized);
        } else if flags.is_import() {
            let root = self.imports.get(symbol).is_some().then_some(symbol);
            self.push_rooted(span, Hazard::Import(symbol), root);
        } else if flags.intersects(
            SymbolFlags::BlockScopedVariable | SymbolFlags::ConstVariable | SymbolFlags::Class,
        ) {
            self.push(span, Hazard::Lexical(symbol));
        } else if !flags.intersects(
            SymbolFlags::Function
                | SymbolFlags::FunctionExpression
                | SymbolFlags::FunctionScopedVariable
                | SymbolFlags::CatchVariable,
        ) {
            self.always(span, Kind::Unlisted);
        }
    }

    /// `object.property` cannot run a getter: a static member of a namespace import (a module
    /// namespace has no accessors; initialized where the oracle vouches for the import),
    /// `import.meta`'s, or `import.meta.env`'s where the host attests Vite replaces it.
    fn member(&mut self, member: &StaticMemberExpression<'_>) {
        let plain = match &member.object {
            Expression::Identifier(object) => match self.symbol(object) {
                Some(symbol)
                    if self
                        .imports
                        .get(symbol)
                        .is_some_and(|import| import.is_namespace()) =>
                {
                    self.push_rooted(member.span, Hazard::Import(symbol), Some(symbol));
                    true
                }
                _ => false,
            },
            Expression::ImportMeta(_) => true,
            Expression::StaticMemberExpression(inner) => {
                inner.property.name == "env"
                    && matches!(inner.object, Expression::ImportMeta(_))
                    && self.meta_env
            }
            _ => false,
        };
        if plain {
            return;
        }
        // A parameter's member, recorded apart (`Hazard::Read`): abrupt but where a caller
        // vouches for it.
        match &member.object {
            Expression::Identifier(object)
                if !member.optional
                    && self
                        .symbol(object)
                        .is_some_and(|symbol| self.params.contains(&symbol)) =>
            {
                let symbol = self.symbol(object).expect("resolved above");
                self.push(member.span, Hazard::Read(Read::Member(symbol)));
                // W-a: a read of the props' `children`, which runs its getter.
                if member.property.name == "children"
                    && !self.deleted.contains(&member.span.start)
                    && let Some(Some(function)) = self.stack.last()
                    && self.first.get(function) == Some(&symbol)
                {
                    self.record
                        .children_reads
                        .entry(*function)
                        .or_default()
                        .push(member.span);
                }
            }
            _ => {
                let root = self.root(&member.object);
                self.push_rooted(member.span, Hazard::Always(Kind::Getter), root);
            }
        }
    }

    fn call(&mut self, call: &CallExpression<'_>) {
        let argument = |index: usize| {
            call.arguments
                .get(index)
                .and_then(Argument::as_expression)
                .map(Expression::get_inner_expression)
        };
        let seed = |index: usize| match argument(index) {
            Some(Expression::ObjectExpression(seed)) => plain_object(seed),
            Some(Expression::ArrayExpression(_)) => true,
            _ => false,
        };
        let object = seed(0);
        // Options a store reads safely, given the seed at `seed`: under `shallow` (any value but
        // the literal `false`), Solid ingests each of the seed's values (`markRawIngest`), which
        // the development build throws on for a value a deep store already wraps, and which
        // reads a value's prototype: only fresh literals there ([`ingested`]).
        let options = |index: usize, seed: usize| match argument(index) {
            Some(Expression::ObjectExpression(options)) => store_options(options)
                .is_some_and(|shallow| !shallow || argument(seed).is_some_and(ingested)),
            _ => false,
        };
        // A function literal in place, never a generator.
        let derive = matches!(argument(0), Some(Expression::ArrowFunctionExpression(_)))
            || matches!(argument(0), Some(Expression::FunctionExpression(function))
                if !function.generator);
        // M14-P2: `merge` and `omit` of `solid-js`, no primitive of the call graph's.
        let view = self.view(call);
        let callee = match self.calls.primitive(call.node_id()) {
            _ if view.is_some() => Callee::Primitive(
                view.as_ref()
                    .map_or(Primitive::Completes(false), |(claim, _)| *claim),
            ),
            Some(primitive) => Callee::Primitive(self.premised(
                call.node_id(),
                primitive.primitive,
                derive,
                if !primitive.proven || primitive.spread {
                    // #105 round 4: no options argument at all (Solid reads options it is not
                    // given, and what it is given: `lazy`, `name`, `_extraConfig`, an inherited
                    // getter), no spread.
                    Primitive::Completes(false)
                } else {
                    let literal = |index: usize| {
                        primitive
                            .callbacks
                            .iter()
                            .find(|(at, _)| *at == index)
                            .map(|(_, function)| *function)
                    };
                    match primitive.primitive {
                        SolidPrimitive::CreateSignal => Primitive::Completes(
                            primitive.value_first && matches!(primitive.arity, Some(0 | 1)),
                        ),
                        SolidPrimitive::CreateStore
                            if primitive.value_first && object && primitive.arity == Some(1) =>
                        {
                            Primitive::Completes(true)
                        }
                        // Client build, Solid 2.0.4 (`solid_equiv`'s `executes`, "derived, optioned,
                        // optimistic and projection stores"):
                        // `createStore(seed, options)`, `createOptimisticStore(seed[, options])`, and
                        // `createStore`, `createOptimisticStore` or `createProjection` given
                        // `(derive, seed[, options])`: a derive's throw (or rejection) is caught by
                        // the projection's `computed`. The client entry passes them on spread
                        // (`(...args) => createStore$1(...args)`): Array iteration again
                        // ([`Items::premised`]).
                        SolidPrimitive::CreateStore
                        | SolidPrimitive::CreateOptimisticStore
                        | SolidPrimitive::CreateProjection => {
                            Primitive::Client(match (primitive.arity, derive) {
                                (Some(2), true) => seed(1),
                                (Some(3), true) => seed(1) && options(2, 1),
                                (Some(1), false) => {
                                    primitive.primitive == SolidPrimitive::CreateOptimisticStore
                                        && object
                                }
                                (Some(2), false) => {
                                    primitive.primitive != SolidPrimitive::CreateProjection
                                        && object
                                        && options(1, 0)
                                }
                                _ => false,
                            })
                        }
                        // Solid 2.0.4 catches what the compute function throws, with or without an
                        // `Errored` boundary (`solid_equiv`'s `pure_writes_reach`, "creation").
                        SolidPrimitive::CreateMemo => {
                            Primitive::Completes(primitive.arity == Some(1))
                        }
                        SolidPrimitive::CreateEffect if primitive.arity == Some(2) => {
                            Primitive::Effect(literal(0), literal(1))
                        }
                        SolidPrimitive::CreateRenderEffect if primitive.arity == Some(2) => {
                            Primitive::RenderEffect(literal(0), literal(1))
                        }
                        _ => Primitive::Completes(false),
                    }
                },
            )),
            None => Callee::Function(match call.callee.get_inner_expression() {
                Expression::Identifier(identifier) => {
                    let symbol = self.symbol(identifier);
                    let bound = symbol.and_then(|symbol| self.calls.bound(symbol));
                    // A `var` holds its function only once its declarator ran (`undefined`
                    // before, and a call of it throws): initialized as a lexical binding is,
                    // where its declaration is written directly in its function's body
                    // (`Items::direct`); never otherwise. A `let`'s or `const`'s read is one
                    // already, a function declaration's binding is initialized at entry.
                    if let (Some(symbol), Some(_)) = (symbol, bound)
                        && self
                            .scoping
                            .symbol_flags(symbol)
                            .contains(SymbolFlags::FunctionScopedVariable)
                        && !self
                            .scoping
                            .symbol_flags(symbol)
                            .contains(SymbolFlags::Function)
                    {
                        self.push(identifier.span, Hazard::Lexical(symbol));
                    }
                    bound
                }
                callee => literal(callee).and_then(|node| self.calls.function(node)),
            }),
        };
        // A direct call of a binding holding no function of the module, recorded apart
        // (`Hazard::Read`): abrupt but where a caller vouches for it.
        let read = match (callee, call.callee.get_inner_expression()) {
            (Callee::Function(None), Expression::Identifier(identifier))
                if !call.optional && call.arguments.is_empty() =>
            {
                self.symbol(identifier).map(Read::Call)
            }
            _ => None,
        };
        // A call of an import's value, the import (ruling L).
        let root = match callee {
            Callee::Function(None) => self.root(&call.callee),
            _ => None,
        };
        match read {
            Some(read) => self.push_rooted(call.span, Hazard::Read(read), root),
            None => self.push_rooted(call.span, Hazard::Call(callee), root),
        }
        if let Some((_, consts)) = view
            && !consts.is_empty()
            && let Some(Some(function)) = self.stack.last()
        {
            let index = self.record.items[function.index()].len() - 1;
            self.views.push((*function, index, consts));
        }
        for argument in &call.arguments {
            if let Some(expression) = argument.as_expression()
                && literal(expression).is_some()
            {
                self.record
                    .ends
                    .insert(expression.without_parentheses().span().start, call.span.end);
            }
        }
    }

    /// M14-P2: whether a call of `merge` or `omit` completes normally, and the `const`s its
    /// sources read ([`Items::views`]); `None` for any other call. The callee is the binding
    /// of a value import of that name from `solid-js` (not a namespace member, not an alias),
    /// where the host proves `solid-js` is Solid 2.0.4's ([`Calls::solid_js`]); the call is not
    /// optional and spreads no argument. Then Solid 2.0.4 (`@solidjs/signals`'
    /// `store/utils.js`, the client's prod and dev builds alike; `server.js`' `merge` wraps
    /// function sources in memos first and passes the rest on spread) does, at creation:
    ///
    /// - `merge(...sources)`: one source not a function, returned as is; otherwise for each
    ///   source, a falsy one skipped, an object asked `$PROXY in s` (a `TypeError` on a truthy
    ///   primitive; a proxy's `has` trap), a function made a memo (refused here: development
    ///   forbids it in an effect's callback); then `new Proxy(new MergeView(…))` over two
    ///   truthy sources or more, reading none of them (a getter runs at a read of the view,
    ///   never here). Each source here is a falsy literal (`null`, `false`, `0`, `""`,
    ///   `undefined`, `void …`), an object or array literal (any properties, getters too; no
    ///   `__proto__` key), a `const` holding one of these, or the props parameter;
    /// - `omit(props, ...keys)`: `typeof props`, then `$PROXY in props` (a `TypeError` on
    ///   `null`, `undefined` or a primitive), then `new Proxy(new OmitView(…))`; the keys are
    ///   kept, not read (a key function is called at a read). The first argument here is an
    ///   object literal, a `const` holding one, or the props parameter; the keys anything
    ///   (their own steps are judged as ever).
    ///
    /// `in` on an object literal (or the array or props it is) walks its prototype chain: the
    /// built-in `Object.prototype` (or `Array.prototype`) gained no `$PROXY` key, so no record
    /// is read. A `const`'s object is the literal's only where nothing else holds it
    /// ([`Items::closed`]: `Object.setPrototypeOf` on it is left to the premise by F4). The
    /// props parameter is the first parameter of the function holding the call, a plain
    /// identifier with no default and never written ([`Items::first`]): the claim then holds
    /// only on a chain that handed it a render's props ([`Primitive::Props`]).
    ///
    /// F4: `Array` (`new Array(n)`, `length` written, the server's spread, `omit`'s
    /// `slice`/`push` of a nested view's keys), `Object.prototype` (the `in` above) and
    /// `Proxy` ([`VIEWS`]).
    fn view(&mut self, call: &CallExpression<'_>) -> Option<(Primitive, Vec<SymbolId>)> {
        let Expression::Identifier(callee) = call.callee.get_inner_expression() else {
            return None;
        };
        let import = self
            .symbol(callee)
            .and_then(|symbol| self.imports.get(symbol))?;
        if import.is_namespace() || &*import.source != SolidPackage::SolidJs.specifier() {
            return None;
        }
        let merge = match import.imported.as_str() {
            "merge" => true,
            "omit" => false,
            _ => return None,
        };
        let refused = Some((Primitive::Completes(false), Vec::new()));
        if !self.calls.solid_js()
            || call.optional
            || call.arguments.iter().any(Argument::is_spread)
            || (!merge && call.arguments.is_empty())
        {
            return refused;
        }
        let function = self.stack.last().copied().flatten();
        let first = function.and_then(|function| self.first.get(&function).copied());
        let mut props = false;
        let mut consts = Vec::new();
        let mut truthy = 0;
        for argument in call
            .arguments
            .iter()
            .take(if merge { usize::MAX } else { 1 })
        {
            let Some(expression) = argument.as_expression() else {
                return refused;
            };
            let source = match expression.get_inner_expression() {
                Expression::Identifier(identifier) => match self.symbol(identifier) {
                    None if identifier.name == "undefined" => Source::Falsy,
                    Some(symbol) if Some(symbol) == first => {
                        props = true;
                        Source::Object
                    }
                    Some(symbol) => match self.sources.get(&symbol) {
                        Some(&source) => {
                            consts.push(symbol);
                            source
                        }
                        None => return refused,
                    },
                    None => return refused,
                },
                expression => match source(expression) {
                    Some(source) => source,
                    None => return refused,
                },
            };
            if !merge && source != Source::Object {
                return refused;
            }
            if source == Source::Object {
                truthy += 1;
            }
        }
        if !self.intact(VIEWS) {
            return refused;
        }
        // A fresh view (every `omit`, a `merge` of two truthy sources or more) holds the
        // `const`s' objects where no code of the module reads them; one source alone is
        // returned as is, and whoever holds the result holds the object.
        if !merge || truthy >= 2 {
            for &symbol in &consts {
                *self.closed.entry(symbol).or_default() += 1;
            }
        }
        Some((
            if props {
                Primitive::Props(true)
            } else {
                Primitive::Completes(true)
            },
            consts,
        ))
    }

    /// Withdraws [`Items::view`]'s claim where a `const` it read holds an object some other
    /// reference may reach ([`Items::closed`]): not every reference of it is an argument of a
    /// fresh view. Once, after the walk.
    fn close_views(&mut self) {
        for (function, index, consts) in std::mem::take(&mut self.views) {
            solid_kernel::work::tick();
            let open = consts.iter().any(|&symbol| {
                self.sources.get(&symbol) == Some(&Source::Object)
                    && self.closed.get(&symbol).copied().unwrap_or(0) as usize
                        != self.scoping.get_resolved_reference_ids(symbol).len()
            });
            if open {
                self.record.items[function.index()][index].hazard =
                    Hazard::Call(Callee::Primitive(Primitive::Completes(false)));
            }
        }
        // The functions a `merge`/`omit` of their first parameter may complete in: every site
        // of theirs a tag's, the tags with no spread attribute (no call site: F1-D).
        let holders: Vec<FnId> = self
            .calls
            .ids()
            .zip(&self.record.items)
            .filter(|(_, items)| {
                items.iter().any(|item| {
                    solid_kernel::work::tick();
                    matches!(
                        item.hazard,
                        Hazard::Call(Callee::Primitive(Primitive::Props(true)))
                    )
                })
            })
            .map(|(function, _)| function)
            .collect();
        for function in holders {
            solid_kernel::work::tick();
            let sites = self.calls.sites(function);
            if sites
                .iter()
                .all(|site| site.kind == SiteKind::Callback(Role::Render))
            {
                let given = sites
                    .iter()
                    .filter(|site| !self.spread_tags.contains(&site.span.start))
                    .map(|site| (site.from, site.span.start))
                    .collect();
                self.record.props.insert(function, given);
            }
        }
    }

    fn element(&mut self, element: &JSXElement<'_>) {
        let opening = &element.opening_element;
        // K-Dynamic: a tag reads its binding, which hands the function to nothing else.
        if let JSXElementName::IdentifierReference(name) = &opening.name {
            self.tag_names.insert(name.span.start);
        }
        if let Some(JSXElementName::IdentifierReference(name)) = element
            .closing_element
            .as_ref()
            .map(|closing| &closing.name)
        {
            self.tag_names.insert(name.span.start);
        }
        let native = matches!(&opening.name, JSXElementName::Identifier(name)
            if !name.name.contains('-'));
        let mut rows = false;
        let component = matches!(
            &opening.name,
            JSXElementName::IdentifierReference(_)
                | JSXElementName::MemberExpression(_)
                | JSXElementName::ThisExpression(_)
        );
        // What the renderer defers: a component's props and children (getters), a native
        // element's expression containers (an effect applies them).
        if component {
            self.defer(
                Span::new(opening.name.span().end, element.span.end),
                Some(opening.name.span().start),
            );
            let local = matches!(&opening.name, JSXElementName::IdentifierReference(name)
                if self
                    .symbol(name)
                    .is_some_and(|symbol| self.calls.bound(symbol).is_some()));
            self.getters(element, local);
            if !local && let Some(hop) = self.hop(element) {
                self.record.hops.push((opening.name.span(), hop));
            }
            // M14 K-For: its tag completes; its callback's container is excused once a read
            // of its value is proven (`executes`' consumed fact).
            if !local && let Some((_, container)) = self.rows(element) {
                self.record
                    .wakes
                    .insert(opening.name.span().start, vec![container]);
                rows = true;
            }
        } else {
            for attribute in &opening.attributes {
                if let JSXAttributeItem::Attribute(attribute) = attribute
                    && let Some(JSXAttributeValue::ExpressionContainer(container)) =
                        &attribute.value
                {
                    self.defer(container.span, None);
                }
            }
            self.defer_children(&element.children);
        }
        if !native {
            if !rows {
                self.always(element.span, Kind::Jsx);
            }
            // The tag is read before the props (a binding in its temporal dead zone throws);
            // a member tag may run a getter.
            match &opening.name {
                JSXElementName::IdentifierReference(name) => {
                    self.record.ends.insert(name.span.start, element.span.end);
                    if opening
                        .attributes
                        .iter()
                        .any(|attribute| matches!(attribute, JSXAttributeItem::SpreadAttribute(_)))
                    {
                        self.spread_tags.insert(name.span.start);
                    }
                    self.read(name);
                }
                name => self.always(name.span(), Kind::Jsx),
            }
            // A spread is read while the props are built, before the component runs.
            for attribute in &opening.attributes {
                if let JSXAttributeItem::SpreadAttribute(spread) = attribute {
                    self.always(spread.span, Kind::Jsx);
                }
            }
            return;
        }
        // The client build clones it from a template, and attaches the listeners it is given
        // (a function or a binding: a string or a number is written into the template).
        let listens = opening.attributes.iter().any(|attribute| {
            matches!(attribute, JSXAttributeItem::Attribute(attribute)
                if matches!(&attribute.name, JSXAttributeName::Identifier(name)
                    if name.name.starts_with("on"))
                    && matches!(&attribute.value,
                        Some(JSXAttributeValue::ExpressionContainer(container))
                            if matches!(container.expression.as_expression()
                                .map(Expression::get_inner_expression),
                                Some(Expression::ArrowFunctionExpression(_)
                                    | Expression::FunctionExpression(_)
                                    | Expression::Identifier(_)))))
        });
        let dom: &[Builtin] = if listens {
            &[Builtin::Dom, Builtin::Listener]
        } else {
            &[Builtin::Dom]
        };
        if !self.intact(dom) {
            self.push(element.span, Hazard::Client(Kind::Jsx));
        }
        for attribute in &opening.attributes {
            match attribute {
                JSXAttributeItem::SpreadAttribute(spread) => self.always(spread.span, Kind::Jsx),
                JSXAttributeItem::Attribute(attribute) => {
                    let JSXAttributeName::Identifier(name) = &attribute.name else {
                        self.always(attribute.span, Kind::Jsx);
                        continue;
                    };
                    let plain = match &attribute.value {
                        None | Some(JSXAttributeValue::StringLiteral(_)) => name.name != "ref",
                        Some(JSXAttributeValue::ExpressionContainer(container)) => {
                            name.name != "ref"
                                && match &container.expression {
                                    JSXExpression::EmptyExpression(_) => true,
                                    expression => {
                                        expression.as_expression().is_some_and(|expression| {
                                            if name.name.starts_with("on") {
                                                self.handler(expression)
                                            } else {
                                                expression.is_literal()
                                            }
                                        })
                                    }
                                }
                        }
                        Some(_) => false,
                    };
                    if !plain {
                        self.always(attribute.span, Kind::Jsx);
                    }
                }
            }
        }
        for child in &element.children {
            match child {
                JSXChild::ExpressionContainer(container) => {
                    let plain = match &container.expression {
                        JSXExpression::EmptyExpression(_) => true,
                        expression => expression
                            .as_expression()
                            .is_some_and(Expression::is_literal),
                    };
                    if !plain {
                        self.always(container.span, Kind::Jsx);
                    }
                }
                JSXChild::Spread(spread) => self.always(spread.span, Kind::Jsx),
                JSXChild::Text(_) | JSXChild::Element(_) | JSXChild::Fragment(_) => {}
            }
        }
    }

    /// The import whose value the pattern at `node` destructures, when it is
    /// [`Items::destructures`]' (a nested pattern reads a member of it: not followed).
    fn destructured(&mut self, node: NodeId) -> Option<SymbolId> {
        match self.destructures {
            Some((pattern, root)) if pattern == node => {
                self.destructures = None;
                Some(root)
            }
            _ => None,
        }
    }

    /// The span of the step of the pattern at `node` (`span`): to the end of its declarator or
    /// parameter where it is [`Items::anchor`]'s, recorded ([`Completion::anchor`]); its own
    /// otherwise (a nested pattern's, whose step runs before the rest of the outer one).
    fn step(&mut self, node: NodeId, span: Span) -> Span {
        match self.anchor.take() {
            Some((anchor, end)) if anchor == node => {
                self.record.anchors.insert(span.start, (span.end, end));
                Span::new(span.start, end)
            }
            other => {
                self.anchor = other;
                span
            }
        }
    }

    /// Records the getters the compiler wraps the props and children of a local component's
    /// `element` in ([`Completion::getter`]).
    /// `local`: the tag reads a binding holding a function of the module. Every component tag's
    /// props and children that may be getters (an element or fragment value too), whatever a
    /// comment before them says, are [`Items::hoists`].
    fn getters(&mut self, element: &JSXElement<'_>, local: bool) {
        let recorded = self.record.getters.len();
        for attribute in &element.opening_element.attributes {
            // An element or fragment value is a getter too (`label=<b />`).
            if let JSXAttributeItem::Attribute(attribute) = attribute
                && let Some(
                    value @ (JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_)),
                ) = &attribute.value
            {
                self.hoists.insert(value.span().start);
            }
            if let JSXAttributeItem::Attribute(attribute) = attribute
                && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
            {
                // A `ref` is a method of the hoisted props object, its captures scanned too.
                if self.maybe_dynamic(container)
                    || matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "ref")
                {
                    self.hoists.insert(container.span.start);
                }
                if local
                    && let JSXAttributeName::Identifier(name) = &attribute.name
                    && name.name != "ref"
                    && self.dynamic(container)
                {
                    self.record.getters.push(container.span);
                }
            }
        }
        // `component_children.rs`: one getter returns several kept children; one alone is a
        // getter when it is an element, a fragment or a dynamic expression.
        let mut kept = element
            .children
            .iter()
            .filter(|child| component_child_kept(child));
        match (kept.next(), kept.next()) {
            (None, _) => {}
            (Some(child), None) => {
                let (getter, maybe) = match child {
                    JSXChild::Element(_) | JSXChild::Fragment(_) => (true, true),
                    JSXChild::ExpressionContainer(container) => {
                        (self.dynamic(container), self.maybe_dynamic(container))
                    }
                    JSXChild::Text(_) | JSXChild::Spread(_) => (false, false),
                };
                if maybe {
                    self.hoists.insert(child.span().start);
                }
                if getter && local {
                    self.record.getters.push(child.span());
                }
            }
            (Some(_), Some(_)) => {
                for child in &element.children {
                    self.hoists.insert(child.span().start);
                    if local {
                        self.record.getters.push(child.span());
                    }
                }
            }
        }
        if local {
            let mut own = self.record.getters[recorded..].to_vec();
            if !own.is_empty() {
                own.sort_by_key(|span| span.start);
                self.record
                    .tag_getters
                    .insert(element.opening_element.name.span().start, own);
            }
            self.wake(element);
        }
    }

    /// W-a: records the children the `children` getter of a local component's `element`
    /// evaluates as soon as the component reads it ([`Completion::wakes`]).
    fn wake(&mut self, element: &JSXElement<'_>) {
        let opening = &element.opening_element;
        // A spread merges the props (its own `children` may win, a proxy's trap runs); a
        // `children` attribute is a second source of the key.
        let plain = opening.attributes.iter().all(|attribute| match attribute {
            JSXAttributeItem::Attribute(attribute) => {
                !matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "children")
            }
            JSXAttributeItem::SpreadAttribute(_) => false,
        });
        if !plain {
            return;
        }
        let direct = self.read_children(element);
        self.woken_expression(element, &direct);
        if !direct.is_empty() {
            self.record.wakes.insert(opening.name.span().start, direct);
        }
    }

    /// Records the expression container among `direct`, the children of `element` its getter
    /// evaluates ([`Completion::woken_expressions`]).
    fn woken_expression(&mut self, element: &JSXElement<'_>, direct: &[Span]) {
        for child in &element.children {
            if let JSXChild::ExpressionContainer(container) = child
                && direct.contains(&container.span)
            {
                self.record.woken_expressions.push(container.span);
            }
        }
    }

    /// The children of the component `element` its `children` getter evaluates directly as
    /// soon as it is read (W-a, [`Completion::wakes`]; K-Show).
    fn read_children(&self, element: &JSXElement<'_>) -> Vec<Span> {
        let kept: Vec<&JSXChild<'_>> = element
            .children
            .iter()
            .filter(|child| component_child_kept(child))
            .collect();
        match kept.as_slice() {
            [] => Vec::new(),
            [child] => match child {
                JSXChild::Element(_) | JSXChild::Fragment(_) => vec![child.span()],
                // Evaluated in the getter. A condition is too (both compilers memo only its
                // test, called in place), and so is a static-marked child (`self.dynamic`
                // false: both keep a getter); leaving them out only loses proofs.
                JSXChild::ExpressionContainer(container)
                    if self.dynamic(container)
                        && container
                            .expression
                            .as_expression()
                            .is_some_and(|expression| {
                                !condition_shaped(expression)
                                    && !condition_shaped(expression.get_inner_expression())
                            }) =>
                {
                    vec![container.span]
                }
                _ => Vec::new(),
            },
            // An array of the children: each dynamic expression behind `memo` (with no owner,
            // its function returned uncalled).
            several => several
                .iter()
                .filter(|child| matches!(child, JSXChild::Element(_) | JSXChild::Fragment(_)))
                .map(|child| child.span())
                .collect(),
        }
    }

    /// K-Show: what the tag `element` of one of Solid's own components (not a local one) runs
    /// as it is created ([`Completion::hops`]); its children recorded in
    /// [`Completion::wakes`].
    fn hop(&mut self, element: &JSXElement<'_>) -> Option<Hop> {
        let opening = &element.opening_element;
        // A plain name: the tag's evaluation ends with its element (`Completion::site_end`).
        if !matches!(&opening.name, JSXElementName::IdentifierReference(_)) {
            return None;
        }
        match self.calls.component(element.node_id())? {
            SolidComponent::Show => {}
            SolidComponent::Dynamic => {
                self.dynamic_tag(element);
                return None;
            }
            _ => return None,
        }
        let (mut when, mut keyed) = (false, false);
        for attribute in &opening.attributes {
            let JSXAttributeItem::Attribute(attribute) = attribute else {
                return None;
            };
            let JSXAttributeName::Identifier(name) = &attribute.name else {
                return None;
            };
            match name.name.as_str() {
                "when" if !when && truthy_literal(attribute.value.as_ref()) => when = true,
                "keyed" if !keyed && boolean_literal(attribute.value.as_ref()) => keyed = true,
                _ => return None,
            }
        }
        if !when || !self.intact(premise(SolidPrimitive::CreateMemo, false)) {
            return None;
        }
        let mut kept = element
            .children
            .iter()
            .filter(|child| component_child_kept(child));
        // A function literal, the only child: a value (no getter), called when its `length` is
        // not 0 (its first parameter neither a rest nor defaulted).
        if let (Some(JSXChild::ExpressionContainer(container)), None) = (kept.next(), kept.next())
            && let Some(expression) = container.expression.as_expression()
        {
            let (node, parameters, lazy, jsx) = match expression {
                // Its body an element or a fragment: only JSX between the tag and what it
                // holds (no condition of the module's code, `executes::runs`).
                Expression::ArrowFunctionExpression(arrow) => (
                    arrow.node_id(),
                    &arrow.params,
                    arrow.r#async,
                    arrow.get_expression().is_some_and(|body| {
                        matches!(
                            body.without_parentheses(),
                            Expression::JSXElement(_) | Expression::JSXFragment(_)
                        )
                    }),
                ),
                Expression::FunctionExpression(_) => return None,
                _ => return self.show_children(element),
            };
            let called = parameters
                .items
                .first()
                .is_some_and(|first| first.initializer.is_none());
            return match self.calls.function(node) {
                Some(function) if called && !lazy && jsx => {
                    // Where `Show` calls it, its body is not deferred: the container is
                    // excused once the hop is taken (`Completion::deferred_unless`).
                    self.record
                        .wakes
                        .insert(opening.name.span().start, vec![container.span]);
                    Some(Hop::Calls(function))
                }
                _ => None,
            };
        }
        self.show_children(element)
    }

    /// Ruling Mount, the consumed fact: records the value `value` the function the walk is in
    /// returns at `statement` ([`Completion::returned`]).
    fn returned(&mut self, statement: Span, expression: bool, value: &Expression<'_>) {
        let Some(Some(function)) = self.stack.last().copied() else {
            return;
        };
        if function == FnId::MODULE {
            return;
        }
        let mut reads = Vec::new();
        self.reads(value, &mut reads);
        self.record
            .values
            .entry(function)
            .or_default()
            .push(Returned {
                statement,
                expression,
                reads,
            });
    }

    /// What reading `expression`'s value runs, in `flatten`'s order ([`Part`]), appended to
    /// `out`.
    fn reads(&self, expression: &Expression<'_>, out: &mut Vec<Part>) {
        let thunk = |node: NodeId, parameters: &FormalParameters<'_>, lazy: bool| match self
            .calls
            .function(node)
        {
            Some(function) if !lazy && parameters.items.is_empty() && parameters.rest.is_none() => {
                Part::Thunk(function)
            }
            _ => Part::Opaque,
        };
        match expression.get_inner_expression() {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_) => out.push(Part::Inert),
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                out.push(Part::Inert);
            }
            Expression::JSXElement(element) => out.push(self.element_read(element)),
            Expression::JSXFragment(fragment) => self.fragment_reads(fragment, out),
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    match element {
                        ArrayExpressionElement::SpreadElement(_) => out.push(Part::Opaque),
                        ArrayExpressionElement::Elision(_) => out.push(Part::Inert),
                        element => match element.as_expression() {
                            Some(element) => self.reads(element, out),
                            None => out.push(Part::Opaque),
                        },
                    }
                }
            }
            Expression::ArrowFunctionExpression(arrow) => {
                out.push(thunk(arrow.node_id(), &arrow.params, arrow.r#async));
            }
            Expression::FunctionExpression(function) => out.push(thunk(
                function.node_id(),
                &function.params,
                function.r#async || function.generator,
            )),
            _ => out.push(Part::Opaque),
        }
    }

    /// [`Items::reads`] of a fragment's children.
    fn fragment_reads(&self, fragment: &JSXFragment<'_>, out: &mut Vec<Part>) {
        for child in &fragment.children {
            match child {
                JSXChild::Text(_) => out.push(Part::Inert),
                JSXChild::Element(element) => out.push(self.element_read(element)),
                JSXChild::Fragment(inner) => self.fragment_reads(inner, out),
                JSXChild::ExpressionContainer(container)
                    if matches!(container.expression, JSXExpression::EmptyExpression(_)) =>
                {
                    out.push(Part::Inert);
                }
                _ => out.push(Part::Opaque),
            }
        }
    }

    /// [`Items::reads`] of an element: a native one is a node (or the server's markup), a
    /// K-For tag its rows ([`Items::rows`]), any other component [`Part::Opaque`].
    fn element_read(&self, element: &JSXElement<'_>) -> Part {
        match &element.opening_element.name {
            JSXElementName::Identifier(name) if !name.name.contains('-') => Part::Inert,
            JSXElementName::IdentifierReference(name) => match self.rows(element) {
                Some((function, _)) => Part::Rows {
                    tag: name.span.start,
                    function,
                },
                None => Part::Opaque,
            },
            _ => Part::Opaque,
        }
    }

    /// M14 K-For: a `<For>` ([`Calls::component`]: solid-js 2.0.4's, a plain tag name) with no
    /// spread and one `each`, an array literal of one or more elements none of which is a
    /// spread (never empty: holes count), at most one `keyed`, a boolean literal or no value (a
    /// `keyed` function runs per item), at most one `fallback` (read only for an empty list),
    /// nothing else; its only child a function or arrow literal, neither `async` nor a
    /// generator. Every prop's value is a step of the tag's own, judged there (this module's
    /// steps record no getter for a tag of Solid's: [`Completion::getter`]), and the callback's
    /// parameters are steps of its own, judged where it runs; where F4 vouches for what
    /// `For` and `mapArray` rely on (`Array`, `Function.prototype`, the timers,
    /// `Object.prototype`: the `$TRACK` lookup) and for `createComponent` ([`RENDERS`]). Its
    /// callback and the container holding it.
    ///
    /// Its tag completes in every build: `For` reads no prop but `keyed` at its tag in the
    /// fresh client (it returns its list, created at the first read); the hydrating client and
    /// the server create the list at once, under a memo that catches what a row throws
    /// (`computed`, the server's `createSyncMemo`), rethrown only where the value is read.
    fn rows(&self, element: &JSXElement<'_>) -> Option<(FnId, Span)> {
        let opening = &element.opening_element;
        if !matches!(&opening.name, JSXElementName::IdentifierReference(_))
            || self.calls.component(element.node_id()) != Some(SolidComponent::For)
        {
            return None;
        }
        let (mut each, mut keyed, mut fallback) = (false, false, false);
        for attribute in &opening.attributes {
            let JSXAttributeItem::Attribute(attribute) = attribute else {
                return None;
            };
            let JSXAttributeName::Identifier(name) = &attribute.name else {
                return None;
            };
            match name.name.as_str() {
                "each" if !each && fresh_list(attribute.value.as_ref()) => each = true,
                "keyed" if !keyed && boolean_literal(attribute.value.as_ref()) => keyed = true,
                // Read only where the list is empty.
                "fallback" if !fallback => fallback = true,
                _ => return None,
            }
        }
        if !each {
            return None;
        }
        let mut kept = element
            .children
            .iter()
            .filter(|child| component_child_kept(child));
        let (Some(JSXChild::ExpressionContainer(container)), None) = (kept.next(), kept.next())
        else {
            return None;
        };
        let (node, lazy) = match container.expression.as_expression()? {
            Expression::ArrowFunctionExpression(arrow) => (arrow.node_id(), arrow.r#async),
            Expression::FunctionExpression(function) => {
                (function.node_id(), function.r#async || function.generator)
            }
            _ => return None,
        };
        if lazy
            || !self.intact(&[
                Builtin::ArrayProto,
                Builtin::FunctionProto,
                Builtin::Timer,
                Builtin::ObjectProto,
            ])
            || !self.intact(RENDERS)
        {
            return None;
        }
        Some((self.calls.function(node)?, container.span))
    }

    /// K-Dynamic: a `<Dynamic>` ([`Calls::component`]: `@solidjs/web`'s, solid-js 2.0.4 exports
    /// none) whose only `component` is a bare identifier holding a plain function of the
    /// module (neither `async` nor a generator, not in a derived class's constructor; a
    /// declaration, a `let` or a `const`, never a `var`), with no
    /// spread, where F4 vouches for what Solid's code relies on: `createMemo`'s groups, and
    /// `omit`'s (`Array`, `Object.prototype`, `Proxy`); the client looks `then` and the
    /// component-binding symbol up on the function, through `Function.prototype` and
    /// `Object.prototype`. A candidate until [`Items::close_dynamics`] proves the module hands
    /// the function to nothing but tags and such `component` values.
    fn dynamic_tag(&mut self, element: &JSXElement<'_>) {
        let mut component = None;
        for attribute in &element.opening_element.attributes {
            let JSXAttributeItem::Attribute(attribute) = attribute else {
                return;
            };
            if !matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "component")
            {
                continue;
            }
            if component.is_some() {
                return;
            }
            let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
                return;
            };
            let Some(Expression::Identifier(identifier)) = container.expression.as_expression()
            else {
                return;
            };
            component = Some(identifier);
        }
        let Some(identifier) = component else {
            return;
        };
        let Some(symbol) = self.symbol(identifier) else {
            return;
        };
        let Some(function) = self.calls.bound(symbol) else {
            return;
        };
        let info = self.calls.get(function);
        // A `var` holds `undefined` until its declarator runs, and a read before it throws
        // nothing (`<Dynamic component={K} />` above `var K = …` renders nothing): only a
        // function declaration, or a `let` or `const` (a read too early throws, a step).
        let flags = self.scoping.symbol_flags(symbol);
        if (flags.contains(SymbolFlags::FunctionScopedVariable) && !flags.is_function())
            || self.calls.canonical(symbol) != symbol
            || info.kind != FunctionKind::Function
            || info.deferred
            || info.derived
            || !self.intact(&[
                Builtin::ArrayProto,
                Builtin::FunctionProto,
                Builtin::Timer,
                Builtin::ObjectProto,
                Builtin::Proxy,
            ])
        {
            return;
        }
        self.tag_names.insert(identifier.span.start);
        self.dynamics
            .push((element.opening_element.name.span(), symbol, function));
    }

    /// K-Dynamic: keeps each candidate `<Dynamic>` whose component's binding the module reads
    /// only as tags and candidates' `component` values (every resolved reference, types'
    /// included, counted: a member write `C.then = …` or a value handed elsewhere is a
    /// reference of another kind), not exported, and spelled by no unresolved reference
    /// (TypeScript's `import D = C` leaves its `C` unresolved): no code but Solid's reads
    /// `C.then` or `C[Symbol.for("solid.component-binding")]`, which then find nothing of the
    /// module's ([`Completion::hops`]).
    fn close_dynamics(&mut self) {
        for (name, symbol, function) in std::mem::take(&mut self.dynamics) {
            solid_kernel::work::tick();
            let uses = self.tag_uses.get(&symbol).copied().unwrap_or(0);
            if uses == self.scoping.get_resolved_reference_ids(symbol).len()
                && self.calls.get(function).escape != Some(Escape::Exported)
                && !self
                    .scoping
                    .root_unresolved_references()
                    .contains_key(self.scoping.symbol_name(symbol))
            {
                self.record.hops.push((name, Hop::Calls(function)));
            }
        }
        self.record.hops.sort_by_key(|(name, _)| name.start);
    }

    /// K-Show: a `<Show>`'s children evaluated as its `children` getter is read
    /// ([`Items::read_children`]), recorded in [`Completion::wakes`].
    fn show_children(&mut self, element: &JSXElement<'_>) -> Option<Hop> {
        let direct = self.read_children(element);
        if direct.is_empty() {
            return None;
        }
        self.woken_expression(element, &direct);
        self.record
            .wakes
            .insert(element.opening_element.name.span().start, direct);
        Some(Hop::Children)
    }

    /// Whether `container`'s expression is dynamic (the JSX facts' `with_tags`), a comment
    /// before it or not: what may be a getter.
    fn maybe_dynamic(&self, container: &JSXExpressionContainer<'_>) -> bool {
        container
            .expression
            .as_expression()
            .is_some_and(|expression| {
                self.jsx
                    .get(expression.node_id())
                    .is_some_and(|dynamic| dynamic.with_tags)
            })
    }

    /// Walks `inner`, a component's prop or child starting at `start`: where it may be a getter
    /// (`Items::hoists`) and the walk is in no other one, it is [`Items::hoist`] (at module
    /// level too, where the compiler does not hoist: a capture there is a binding of a block,
    /// counted all the same).
    fn hoisting(&mut self, start: u32, span: Span, inner: impl FnOnce(&mut Self)) {
        let open = self.hoist.is_none() && !self.hoists.is_empty() && self.hoists.contains(&start);
        if open {
            self.hoist = Some((self.stack.len(), span));
        }
        inner(self);
        if open {
            self.hoist = None;
        }
    }

    /// A reference to `identifier` in a function nested in [`Items::hoist`]'s getter: a
    /// [`Hazard::Hoisted`] step of the function holding the tag, at the getter, when it reads a
    /// `let`, `const`, class or parameter declared outside the getter, not at module level.
    fn captured(&mut self, identifier: &IdentifierReference<'_>) {
        let Some((depth, getter)) = self.hoist else {
            return;
        };
        if self.stack.len() <= depth {
            return;
        }
        let Some(symbol) = self.symbol(identifier) else {
            return;
        };
        let scoping = self.scoping;
        if scoping.symbol_scope_id(symbol) == scoping.root_scope_id() {
            return;
        }
        let declared = scoping.symbol_span(symbol).start;
        if getter.start <= declared && declared < getter.end {
            return;
        }
        let flags = scoping.symbol_flags(symbol);
        if !(self.params.contains(&symbol)
            || flags.intersects(
                SymbolFlags::BlockScopedVariable | SymbolFlags::ConstVariable | SymbolFlags::Class,
            ))
        {
            return;
        }
        if let Some(Some(function)) = self.stack.get(depth - 1) {
            self.record.items[function.index()].push(Item {
                span: getter,
                hazard: Hazard::Hoisted(symbol),
                getter: false,
                root: None,
            });
        }
    }

    /// Whether the compiler passes `container`'s expression to a component behind a getter:
    /// dynamic (the JSX facts' `with_tags`, Babel's `checkMember` and `checkTags`) with no
    /// comment from the `{` to the expression's first token (a static marker, whatever its
    /// text, passes the value as it is).
    fn dynamic(&self, container: &JSXExpressionContainer<'_>) -> bool {
        let Some(expression) = container.expression.as_expression() else {
            return false;
        };
        let first = expression.get_inner_expression().span().start;
        let after = self
            .comments
            .partition_point(|comment| comment.span.start < container.span.start);
        self.jsx
            .get(expression.node_id())
            .is_some_and(|dynamic| dynamic.with_tags)
            && self
                .comments
                .get(after)
                .is_none_or(|comment| comment.span.start >= first)
    }

    /// Whether a native element's `on…` attribute holding `expression` is attached without
    /// throwing: a function literal, the function a plain binding holds (`undefined` before its
    /// `var` ran), `null`, `undefined`, or a string or number literal (both compilers write it
    /// into the template). A listener that is any other primitive throws in the browser
    /// (`addEventListener`'s listener must be an object; with delegation off, `onClick` is one
    /// too: review of #F1).
    fn handler(&self, expression: &Expression<'_>) -> bool {
        match expression.get_inner_expression() {
            Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::NullLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::NumericLiteral(_) => true,
            Expression::Identifier(identifier) => match self.symbol(identifier) {
                Some(symbol) => self.calls.bound(symbol).is_some(),
                None => identifier.name == "undefined",
            },
            _ => false,
        }
    }

    /// A place the renderer defers ([`Completion::deferred`]); `tag`: the start of the name of
    /// the component tag whose props and children it is ([`Completion::nested`]).
    fn defer(&mut self, span: Span, tag: Option<u32>) {
        self.record.deferred.push(span);
        self.record.nested.push((span, tag, None));
    }

    /// The expression containers and spreads among `children`: the renderer defers them.
    fn defer_children(&mut self, children: &[JSXChild<'_>]) {
        for child in children {
            match child {
                JSXChild::ExpressionContainer(container) => self.defer(container.span, None),
                JSXChild::Spread(spread) => self.defer(spread.span, None),
                JSXChild::Text(_) | JSXChild::Element(_) | JSXChild::Fragment(_) => {}
            }
        }
    }

    fn assignment(&mut self, assignment: &AssignmentExpression<'_>) {
        // A compound or logical assignment reads its target before the right-hand side runs.
        if assignment.operator != AssignmentOperator::Assign {
            match &assignment.left {
                AssignmentTarget::AssignmentTargetIdentifier(identifier) => self.read(identifier),
                target => self.always(target.span(), Kind::Getter),
            }
        }
        let plain = matches!(
            assignment.operator,
            AssignmentOperator::Assign
                | AssignmentOperator::LogicalAnd
                | AssignmentOperator::LogicalOr
                | AssignmentOperator::LogicalNullish
        );
        let target = match &assignment.left {
            AssignmentTarget::AssignmentTargetIdentifier(identifier) if plain => {
                self.symbol(identifier)
            }
            _ => None,
        };
        let Some(symbol) = target else {
            self.always(assignment.span, Kind::Setter);
            return;
        };
        if self.params.contains(&symbol) {
            self.push(assignment.span, Hazard::Lexical(symbol));
            return;
        }
        if self
            .parameters
            .is_some_and(|scope| self.scoping.symbol_scope_id(symbol) == scope)
        {
            self.always(assignment.span, Kind::Uninitialized);
            return;
        }
        let flags = self.scoping.symbol_flags(symbol);
        if flags.is_ambient() || flags.is_const_variable() || flags.is_import() {
            self.always(assignment.span, Kind::Write);
        } else if flags.intersects(SymbolFlags::BlockScopedVariable) {
            self.push(assignment.span, Hazard::Lexical(symbol));
        } else if !flags
            .intersects(SymbolFlags::FunctionScopedVariable | SymbolFlags::CatchVariable)
        {
            self.always(assignment.span, Kind::Write);
        }
    }

    /// The getter step of the computed member `expression` (at `span`): an import's value's
    /// under a literal key ([`Items::root`]).
    fn computed(&mut self, span: Span, expression: &Expression<'_>) {
        let root = self.root(expression);
        self.push_rooted(span, Hazard::Always(Kind::Getter), root);
    }

    /// Classifies `expression` itself (its operands are classified on their own).
    fn expression(&mut self, expression: &Expression<'_>) {
        match expression {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::ArrayExpression(_)
            | Expression::ObjectExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::ConditionalExpression(_)
            | Expression::LogicalExpression(_)
            | Expression::SequenceExpression(_)
            | Expression::ParenthesizedExpression(_)
            | Expression::ThisExpression(_)
            | Expression::ImportMeta(_)
            | Expression::NewTarget(_)
            | Expression::JSXFragment(_)
            | Expression::TSAsExpression(_)
            | Expression::TSSatisfiesExpression(_)
            | Expression::TSTypeAssertion(_)
            | Expression::TSNonNullExpression(_)
            | Expression::TSInstantiationExpression(_) => {}
            // Each substitution is converted as soon as it is evaluated, before the next one; a
            // primitive literal converts without running anything.
            Expression::TemplateLiteral(template) => {
                for substitution in &template.expressions {
                    if !matches!(
                        substitution.get_inner_expression(),
                        Expression::StringLiteral(_)
                            | Expression::NumericLiteral(_)
                            | Expression::BooleanLiteral(_)
                            | Expression::NullLiteral(_)
                            | Expression::BigIntLiteral(_)
                    ) {
                        let root = self.root(substitution);
                        self.push_rooted(
                            substitution.span(),
                            Hazard::Always(Kind::Conversion),
                            root,
                        );
                    }
                }
            }
            Expression::Identifier(identifier) => self.read(identifier),
            Expression::AssignmentExpression(assignment) => self.assignment(assignment),
            Expression::BinaryExpression(binary) => {
                if !matches!(
                    binary.operator,
                    BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
                ) {
                    self.always(binary.span, Kind::Conversion);
                }
            }
            Expression::UnaryExpression(unary) => {
                if unary.operator == UnaryOperator::Delete
                    && let Expression::StaticMemberExpression(member) =
                        unary.argument.get_inner_expression()
                {
                    self.deleted.insert(member.span.start);
                }
                if !matches!(
                    unary.operator,
                    UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void
                ) {
                    self.always(unary.span, Kind::Conversion);
                }
            }
            Expression::CallExpression(call) => self.call(call),
            Expression::StaticMemberExpression(member) => self.member(member),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => self.call(call),
                ChainElement::StaticMemberExpression(member) => self.member(member),
                ChainElement::TSNonNullExpression(_) => {}
                ChainElement::ComputedMemberExpression(member) => {
                    self.computed(member.span, expression);
                }
                other => self.always(other.span(), Kind::Getter),
            },
            // Classified where every element is visited (a child element is not an expression).
            Expression::JSXElement(_) => {}
            Expression::NewExpression(new) => {
                let root = self.root(&new.callee);
                self.push_rooted(new.span, Hazard::Always(Kind::New), root);
            }
            Expression::TaggedTemplateExpression(tagged) => {
                let root = self.root(&tagged.tag);
                self.push_rooted(tagged.span, Hazard::Always(Kind::TaggedTemplate), root);
            }
            Expression::AwaitExpression(expression) => self.always(expression.span, Kind::Thenable),
            Expression::YieldExpression(expression) => self.always(expression.span, Kind::Suspends),
            Expression::ImportExpression(expression) => self.always(expression.span, Kind::Import),
            Expression::ClassExpression(class) => self.always(class.span, Kind::Class),
            Expression::UpdateExpression(update) => self.always(update.span, Kind::Write),
            Expression::ComputedMemberExpression(member) => self.computed(member.span, expression),
            other => self.always(other.span(), Kind::Unlisted),
        }
    }
}

impl<'a> Visit<'a> for Items<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        self.expression(expression);
        walk::walk_expression(self, expression);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.element(element);
        walk::walk_jsx_element(self, element);
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.defer_children(&fragment.children);
        walk::walk_jsx_fragment(self, fragment);
    }

    fn visit_jsx_child(&mut self, child: &JSXChild<'a>) {
        let span = child.span();
        self.hoisting(span.start, span, |walk| walk::walk_jsx_child(walk, child));
    }

    fn visit_jsx_attribute_value(&mut self, value: &JSXAttributeValue<'a>) {
        let span = value.span();
        self.hoisting(span.start, span, |walk| {
            walk::walk_jsx_attribute_value(walk, value);
        });
    }

    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        self.hoisting(container.span.start, container.span, |walk| {
            walk::walk_jsx_expression_container(walk, container);
        });
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self.tag_names.contains(&identifier.span.start)
            && let Some(symbol) = self.symbol(identifier)
        {
            *self.tag_uses.entry(symbol).or_default() += 1;
        }
        if self.hoist.is_some() {
            self.captured(identifier);
        }
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        // `typeof undeclared` does not throw.
        if unary.operator == UnaryOperator::Typeof
            && let Expression::Identifier(identifier) = unary.argument.without_parentheses()
            && self.symbol(identifier).is_none()
        {
            return;
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.enter(
            function.node_id(),
            function.scope_id.get(),
            function.r#async,
            function.generator,
        );
        let outer = self.parameters.take();
        let exporting = std::mem::take(&mut self.exporting);
        walk::walk_function(self, function, flags);
        self.exporting = exporting;
        self.parameters = outer;
        self.leave();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.enter(arrow.node_id(), arrow.scope_id.get(), arrow.r#async, false);
        if let Some(body) = arrow.get_expression() {
            self.returned(body.span(), true, body);
        }
        let outer = self.parameters.take();
        let exporting = std::mem::take(&mut self.exporting);
        walk::walk_arrow_function_expression(self, arrow);
        self.exporting = exporting;
        self.parameters = outer;
        self.leave();
    }

    fn visit_formal_parameters(&mut self, parameters: &FormalParameters<'a>) {
        let bindings = parameters
            .items
            .iter()
            .map(|item| (item.pattern.get_binding_identifiers(), item.span.end))
            .chain(
                parameters
                    .rest
                    .iter()
                    .map(|rest| (rest.rest.argument.get_binding_identifiers(), rest.span.end)),
            );
        for (identifiers, end) in bindings {
            for identifier in identifiers {
                if let Some(symbol) = identifier.symbol_id.get() {
                    self.record.declared.insert(symbol, end);
                    self.params.insert(symbol);
                }
            }
        }
        // M14-P2: the first parameter, a plain identifier with no default, never written.
        if let Some(Some(function)) = self.stack.last()
            && let Some(first) = parameters.items.first()
            && first.initializer.is_none()
            && let BindingPattern::BindingIdentifier(identifier) = &first.pattern
            && let Some(symbol) = identifier.symbol_id.get()
            && !self
                .scoping
                .get_resolved_reference_ids(symbol)
                .iter()
                .any(|&reference| self.scoping.get_reference(reference).is_write())
        {
            self.first.insert(*function, symbol);
        }
        // W-a: a first parameter destructuring `children` first, with no default.
        if let Some(Some(function)) = self.stack.last()
            && let Some(first) = parameters.items.first()
            && first.initializer.is_none()
            && let Some(span) = children_first(&first.pattern)
        {
            self.record
                .children_reads
                .entry(*function)
                .or_default()
                .push(span);
        }
        let outer = std::mem::replace(&mut self.parameters, self.scopes.last().copied().flatten());
        walk::walk_formal_parameters(self, parameters);
        self.parameters = outer;
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        self.always(class.span, Kind::Class);
        if let Some(id) = &class.id
            && let Some(symbol) = id.symbol_id.get()
        {
            self.record.declared.insert(symbol, class.span.end);
        }
        walk::walk_class(self, class);
    }

    fn visit_export_declaration(&mut self, declaration: &ExportDeclaration<'a>) {
        let outer = std::mem::replace(
            &mut self.exporting,
            matches!(declaration.declaration, Declaration::VariableDeclaration(_)),
        );
        walk::walk_export_declaration(self, declaration);
        self.exporting = outer;
    }

    fn visit_program(&mut self, program: &Program<'a>) {
        self.directly(&program.body);
        walk::walk_program(self, program);
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        self.directly(&body.statements);
        walk::walk_function_body(self, body);
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.kind.is_using() {
            self.always(declaration.span, Kind::Unlisted);
        }
        let outer = std::mem::replace(&mut self.lexical, declaration.kind.is_lexical());
        let constant = std::mem::replace(
            &mut self.constant,
            declaration.kind == VariableDeclarationKind::Const,
        );
        let direct = std::mem::replace(
            &mut self.in_direct,
            declaration.kind == VariableDeclarationKind::Var
                && self.direct.contains(&declaration.span.start),
        );
        walk::walk_variable_declaration(self, declaration);
        self.lexical = outer;
        self.constant = constant;
        self.in_direct = direct;
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if self.lexical || self.in_direct {
            for identifier in declarator.id.get_binding_identifiers() {
                if let Some(symbol) = identifier.symbol_id.get() {
                    self.record.declared.insert(symbol, declarator.span.end);
                }
            }
        }
        if let BindingPattern::ArrayPattern(pattern) = &declarator.id
            && let Some(Expression::CallExpression(call)) = declarator
                .init
                .as_ref()
                .map(Expression::get_inner_expression)
        {
            self.tuple = Some((pattern.node_id(), call.node_id()));
        }
        // W-a: `const { children } = p`, `p` the props parameter of the function holding it.
        if let Some(span) = children_first(&declarator.id)
            && let Some(Expression::Identifier(init)) = declarator
                .init
                .as_ref()
                .map(Expression::get_inner_expression)
            && let Some(Some(function)) = self.stack.last().copied()
            && let Some(symbol) = self.symbol(init)
            && self.first.get(&function) == Some(&symbol)
        {
            self.record
                .children_reads
                .entry(function)
                .or_default()
                .push(span);
        }
        // The pattern's own step runs once the initializer is evaluated.
        let outer = self.anchor.take();
        if declarator.init.is_some() {
            self.anchor = anchored(&declarator.id, declarator.span.end);
        }
        // A module-level pattern destructuring an import's value, or a module `const` holding
        // one (ruling L).
        self.destructures = match (self.anchor, &declarator.init) {
            (Some((pattern, _)), Some(init)) => self.root(init).map(|root| (pattern, root)),
            _ => None,
        };
        if self.constant
            && let (BindingPattern::BindingIdentifier(identifier), Some(init)) =
                (&declarator.id, &declarator.init)
            && let Some(symbol) = identifier.symbol_id.get()
        {
            if let Some(root) = self.root(init) {
                self.holders.insert(symbol, root);
            }
            // M14-P2: a `const` holding a `merge`/`omit` source; not exported (an importer
            // holds its object).
            let held = match init.get_inner_expression() {
                Expression::Identifier(read)
                    if read.name == "undefined" && self.symbol(read).is_none() =>
                {
                    Some(Source::Falsy)
                }
                // Not an accessor: a view reads a key of its source as `source[key]`, so a
                // getter's `this` is the object, which then escapes `Items::closed`.
                Expression::ObjectExpression(object)
                    if object.properties.iter().any(|property| {
                        matches!(property, ObjectPropertyKind::MethodProperty(method)
                            if method.kind != ObjectMethodKind::Method)
                    }) =>
                {
                    None
                }
                init => source(init),
            };
            if let Some(held) = held
                && !self.exporting
            {
                self.sources.insert(symbol, held);
            }
        }
        walk::walk_variable_declarator(self, declarator);
        self.anchor = outer;
        self.tuple = None;
        self.destructures = None;
    }

    fn visit_formal_parameter(&mut self, parameter: &FormalParameter<'a>) {
        // The pattern's own step runs once the default is evaluated, when there is one.
        let outer = self.anchor.take();
        self.anchor = anchored(&parameter.pattern, parameter.span.end);
        walk::walk_formal_parameter(self, parameter);
        self.anchor = outer;
    }

    fn visit_array_pattern(&mut self, pattern: &ArrayPattern<'a>) {
        self.record.reordered.push(pattern.span);
        let span = self.step(pattern.node_id(), pattern.span);
        match self.tuple.take() {
            Some((node, call)) if node == pattern.node_id() => {
                // Any shape over the fresh array, where F4 vouches for the built-in iterator
                // ([`TUPLE`]): the standard `[getter, setter]` too.
                let proven = self.calls.primitive(call).is_some_and(|call| {
                    call.proven
                        && (call.setter.is_some() || call.primitive.returns_tuple())
                        && self.intact(TUPLE)
                });
                let root = self.destructured(pattern.node_id());
                self.push_rooted(span, Hazard::Tuple(proven), root);
            }
            _ => {
                let root = self.destructured(pattern.node_id());
                self.push_rooted(span, Hazard::Always(Kind::Iterator), root);
            }
        }
        walk::walk_array_pattern(self, pattern);
    }

    fn visit_object_pattern(&mut self, pattern: &ObjectPattern<'a>) {
        self.record.reordered.push(pattern.span);
        let span = self.step(pattern.node_id(), pattern.span);
        let root = self.destructured(pattern.node_id());
        self.push_rooted(span, Hazard::Always(Kind::Getter), root);
        walk::walk_object_pattern(self, pattern);
    }

    fn visit_array_assignment_target(&mut self, target: &ArrayAssignmentTarget<'a>) {
        self.record.reordered.push(target.span);
        walk::walk_array_assignment_target(self, target);
    }

    fn visit_object_assignment_target(&mut self, target: &ObjectAssignmentTarget<'a>) {
        self.record.reordered.push(target.span);
        walk::walk_object_assignment_target(self, target);
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        // A computed key is converted as soon as it is evaluated, before the value.
        if let Some(key) = property.key.as_expression()
            && !key.is_literal()
        {
            self.always(key.span(), Kind::Conversion);
        }
        walk::walk_object_property(self, property);
    }

    fn visit_spread_element(&mut self, spread: &SpreadElement<'a>) {
        self.always(spread.span, Kind::Iterator);
        walk::walk_spread_element(self, spread);
    }

    fn visit_throw_statement(&mut self, statement: &ThrowStatement<'a>) {
        self.always(statement.span, Kind::Leaves);
        walk::walk_throw_statement(self, statement);
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        self.push(statement.span, Hazard::Exit(Kind::Leaves));
        if let Some(argument) = &statement.argument {
            self.returned(statement.span, false, argument);
        }
        walk::walk_return_statement(self, statement);
    }

    fn visit_break_statement(&mut self, statement: &BreakStatement<'a>) {
        self.push(statement.span, Hazard::Exit(Kind::Control));
    }

    fn visit_continue_statement(&mut self, statement: &ContinueStatement<'a>) {
        self.push(statement.span, Hazard::Exit(Kind::Control));
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        self.always(statement.span, Kind::Control);
        self.region(statement.span, |walk| {
            walk::walk_for_statement(walk, statement)
        });
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        self.always(statement.span, Kind::Control);
        self.region(statement.span, |walk| {
            walk::walk_for_in_statement(walk, statement)
        });
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        self.always(statement.span, Kind::Control);
        self.region(statement.span, |walk| {
            walk::walk_for_of_statement(walk, statement)
        });
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.always(statement.span, Kind::Control);
        self.region(statement.span, |walk| {
            walk::walk_while_statement(walk, statement)
        });
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        self.always(statement.span, Kind::Control);
        self.region(statement.span, |walk| {
            walk::walk_do_while_statement(walk, statement)
        });
    }

    fn visit_catch_clause(&mut self, clause: &CatchClause<'a>) {
        self.region(clause.span, |walk| walk::walk_catch_clause(walk, clause));
    }

    fn visit_switch_case(&mut self, case: &SwitchCase<'a>) {
        for statement in &case.consequent {
            let identifiers = match statement {
                Statement::VariableDeclaration(declaration) if declaration.kind.is_lexical() => {
                    declaration
                        .declarations
                        .iter()
                        .flat_map(|declarator| declarator.id.get_binding_identifiers())
                        .collect()
                }
                Statement::ClassDeclaration(class) => class.id.iter().collect(),
                _ => Vec::new(),
            };
            for identifier in identifiers {
                if let Some(symbol) = identifier.symbol_id.get() {
                    self.record.jumpy.insert(symbol);
                }
            }
        }
        walk::walk_switch_case(self, case);
    }

    fn visit_decorator(&mut self, decorator: &Decorator<'a>) {
        self.always(decorator.span, Kind::Unlisted);
        walk::walk_decorator(self, decorator);
    }

    fn visit_ts_enum_declaration(&mut self, declaration: &TSEnumDeclaration<'a>) {
        self.always(declaration.span, Kind::Unlisted);
        walk::walk_ts_enum_declaration(self, declaration);
    }

    fn visit_ts_namespace_declaration(&mut self, declaration: &TSNamespaceDeclaration<'a>) {
        if !declaration.declare {
            self.always(declaration.span, Kind::Unlisted);
        }
        walk::walk_ts_namespace_declaration(self, declaration);
    }

    fn visit_ts_import_equals_declaration(&mut self, declaration: &TSImportEqualsDeclaration<'a>) {
        self.always(declaration.span, Kind::Unlisted);
        walk::walk_ts_import_equals_declaration(self, declaration);
    }

    fn visit_ts_export_assignment(&mut self, assignment: &TSExportAssignment<'a>) {
        self.always(assignment.span, Kind::Unlisted);
        walk::walk_ts_export_assignment(self, assignment);
    }

    // Types run nothing.
    fn visit_ts_type(&mut self, _: &TSType<'a>) {}

    fn visit_ts_type_parameter_instantiation(&mut self, _: &TSTypeParameterInstantiation<'a>) {}
}

/// K-Show: a `<Show>`'s `when` value that is a truthy literal both compilers pass as it is (no
/// value, a non-empty string, `true`, a number other than `0` and `NaN`, `!` of a falsy
/// literal): never a getter, and a lowered `<Show>`'s ternary on it never memoized.
fn truthy_literal(value: Option<&JSXAttributeValue<'_>>) -> bool {
    fn falsy(expression: &Expression<'_>) -> bool {
        match expression {
            Expression::BooleanLiteral(literal) => !literal.value,
            Expression::NumericLiteral(literal) => literal.value == 0.0,
            Expression::StringLiteral(literal) => literal.value.is_empty(),
            Expression::NullLiteral(_) => true,
            _ => false,
        }
    }
    match value {
        None => true,
        Some(JSXAttributeValue::StringLiteral(literal)) => !literal.value.is_empty(),
        Some(JSXAttributeValue::ExpressionContainer(container)) => {
            match container.expression.as_expression() {
                Some(Expression::BooleanLiteral(literal)) => literal.value,
                Some(Expression::NumericLiteral(literal)) => {
                    literal.value != 0.0 && !literal.value.is_nan()
                }
                Some(Expression::StringLiteral(literal)) => !literal.value.is_empty(),
                Some(Expression::UnaryExpression(unary)) => {
                    unary.operator == UnaryOperator::LogicalNot && falsy(&unary.argument)
                }
                _ => false,
            }
        }
        Some(_) => false,
    }
}

/// K-Show: a `keyed` value read once by `Show`'s setup that runs no code: no value, or a
/// boolean literal.
fn boolean_literal(value: Option<&JSXAttributeValue<'_>>) -> bool {
    match value {
        None => true,
        Some(JSXAttributeValue::ExpressionContainer(container)) => matches!(
            container.expression.as_expression(),
            Some(Expression::BooleanLiteral(_))
        ),
        Some(_) => false,
    }
}

/// M14 K-For: an `each` value that is an array literal of one or more elements, holes
/// included, none a spread (which may add none): never empty ([`Items::rows`]). Its elements
/// are steps of the tag's own, judged there.
fn fresh_list(value: Option<&JSXAttributeValue<'_>>) -> bool {
    let Some(JSXAttributeValue::ExpressionContainer(container)) = value else {
        return false;
    };
    let Some(Expression::ArrayExpression(array)) = container.expression.as_expression() else {
        return false;
    };
    !array.elements.is_empty()
        && !array
            .elements
            .iter()
            .any(|element| matches!(element, ArrayExpressionElement::SpreadElement(_)))
}

/// A conditional or logical expression (`solid_plan`'s `is_condition_shape`, under
/// `wrap_conditionals`): W-a does not wake a single condition child (`Items::wake`). Not
/// because it would not run: in Solid 2.0.4 both compilers (ours, and
/// `@solidjs/babel-plugin` 2.0.3) keep a single condition child plain in the getter and wrap
/// only its test in `memo`, called in place (`_$memo(() => !!x())() ? … : …`), so the read
/// runs it. The exclusion is conservative: it only loses proofs. Do not read it as required.
fn condition_shaped(expression: &Expression<'_>) -> bool {
    matches!(
        expression,
        Expression::ConditionalExpression(_) | Expression::LogicalExpression(_)
    )
}

/// Whether `pattern` is an object pattern whose first property is a non-computed `children`
/// (W-a, [`Completion::children_reads`]): its first read runs the props' `children` getter.
fn children_first(pattern: &BindingPattern<'_>) -> Option<Span> {
    let BindingPattern::ObjectPattern(object) = pattern else {
        return None;
    };
    let first = object.properties.first()?;
    matches!(&first.key, PropertyKey::StaticIdentifier(key) if key.name == "children")
        .then_some(object.span)
}

/// The pattern `pattern` is, with the end of what binds it, when it destructures.
fn anchored(pattern: &BindingPattern<'_>, end: u32) -> Option<(NodeId, u32)> {
    match pattern {
        BindingPattern::ObjectPattern(object) => Some((object.node_id(), end)),
        BindingPattern::ArrayPattern(array) => Some((array.node_id(), end)),
        BindingPattern::BindingIdentifier(_) | BindingPattern::AssignmentPattern(_) => None,
    }
}

/// A store's options whose every key Solid 2.0.4 reads at creation only to compare or test it
/// (`shallow === true`, `!!shallow`, `key === undefined`, `typeof key`, `seedLoadingValue`,
/// `"loadingValue" in`), a [`plain_object`]: never `name` or `loc` (development may convert a
/// name), nor any other key.
///
/// `Some(shallow)` where they are, `shallow` whether a `shallow` key holds anything but the
/// literal `false` (Solid then ingests the seed's values: [`ingested`]); `None` otherwise.
fn store_options(options: &ObjectExpression<'_>) -> Option<bool> {
    if !plain_object(options) {
        return None;
    }
    let mut shallow = false;
    for property in &options.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return None;
        };
        let name = property.key.static_name()?;
        match name.as_str()? {
            "shallow" => {
                shallow |= !matches!(
                    property.value.get_inner_expression(),
                    Expression::BooleanLiteral(literal) if !literal.value
                );
            }
            "key" | "seedLoadingValue" => {}
            _ => return None,
        }
    }
    Some(shallow)
}

/// A seed whose values a shallow store ingests without running code or throwing (Solid 2.0.4's
/// `markRawIngest`: `markRawOne` on each value, one level deep; `for … in` over an object):
/// an array literal without a spread, or a [`plain_object`], each value a primitive literal (a
/// template without substitutions too), a hole, or a fresh array or [`plain_object`] literal
/// (never tracked by a deep store, and its prototype the built-in one: `isWrappable` reads
/// nothing else).
fn ingested(seed: &Expression<'_>) -> bool {
    let fresh = |value: &Expression<'_>| match value.get_inner_expression() {
        Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::ArrayExpression(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        Expression::ObjectExpression(object) => plain_object(object),
        _ => false,
    };
    match seed {
        Expression::ArrayExpression(array) => array.elements.iter().all(|element| match element {
            ArrayExpressionElement::Elision(_) => true,
            ArrayExpressionElement::SpreadElement(_) => false,
            element => element.as_expression().is_some_and(fresh),
        }),
        Expression::ObjectExpression(object) => {
            plain_object(object)
                && object.properties.iter().all(|property| match property {
                    ObjectPropertyKind::ObjectProperty(property) => fresh(&property.value),
                    _ => false,
                })
        }
        _ => false,
    }
}

/// What `expression` (TypeScript's wrappers and parentheses aside) holds as a `merge` or `omit`
/// source ([`Items::view`]), written in place: a falsy literal (`null`, `false`, `0`, `""`,
/// `void …`; `undefined` is a read, [`Items::view`]'s), or an object or array literal whose
/// prototype is the built-in one (no `__proto__` key in any form). `None` otherwise.
fn source(expression: &Expression<'_>) -> Option<Source> {
    match expression.get_inner_expression() {
        Expression::NullLiteral(_) => Some(Source::Falsy),
        Expression::BooleanLiteral(literal) if !literal.value => Some(Source::Falsy),
        Expression::NumericLiteral(literal) if literal.value == 0.0 => Some(Source::Falsy),
        Expression::StringLiteral(literal) if literal.value.is_empty() => Some(Source::Falsy),
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::Void => {
            Some(Source::Falsy)
        }
        Expression::ArrayExpression(_) => Some(Source::Object),
        Expression::ObjectExpression(object)
            if object.properties.iter().all(|property| match property {
                // A `__proto__` key in any form (written plainly, it installs a prototype).
                ObjectPropertyKind::ObjectProperty(property) => property
                    .key
                    .static_name()
                    .is_none_or(|name| name != "__proto__"),
                // A getter, setter or method: a function, not run at creation.
                ObjectPropertyKind::MethodProperty(method) => method
                    .key
                    .static_name()
                    .is_none_or(|name| name != "__proto__"),
                ObjectPropertyKind::SpreadProperty(_) => true,
            }) =>
        {
            Some(Source::Object)
        }
        _ => None,
    }
}

/// The function literal `expression` is, parentheses aside.
fn literal(expression: &Expression<'_>) -> Option<NodeId> {
    match expression.without_parentheses() {
        Expression::FunctionExpression(function) => Some(function.node_id()),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
        _ => None,
    }
}

/// An object literal Solid may read any property of without running code: every property a
/// plain `key: value` under a static key (no spread, getter, setter, method or computed key),
/// none named `__proto__` (it installs a prototype whose getters an absent option's read runs;
/// `__proto__: null` too, the same shape). Its values are items of their own.
pub fn plain_object(object: &ObjectExpression<'_>) -> bool {
    object.properties.iter().all(|property| match property {
        ObjectPropertyKind::ObjectProperty(property) => match &property.key {
            PropertyKey::StaticIdentifier(name) => name.name != "__proto__",
            PropertyKey::StaticStringLiteral(name) => name.value != "__proto__",
            PropertyKey::StaticNumericLiteral(_) => true,
            _ => false,
        },
        _ => false,
    })
}

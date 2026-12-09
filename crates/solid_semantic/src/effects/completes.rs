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
//!   `?:`, sequences, parentheses, TypeScript's assertions; a template's conversion of
//!   `createUniqueId()` (a string or `undefined` wherever the call completes); array and object literals without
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
//!     `_extraConfig`; #105 round 4; but the options named below)
//!   - (each only where F4 answers that the module leaves intact the built-ins Solid's code
//!     for it relies on, [`premise`]: `Array` and `Function.prototype`, and the timers for
//!     `createMemo`, either effect and a store given a derive function)
//!   - `createSignal(value)` and `createSignal(value, options)`, the value no function (a
//!     literal, a template, an object or array literal, an operation, or the global
//!     `undefined`) and the options a [`signal_options`] object (`{ ownedWrite: true }`, `{
//!     name: "n" }`: a plain object literal holding only `ownedWrite`, a primitive literal,
//!     and `name`, a string), written in place or held by a `const` nothing else reads (not
//!     exported), where F4 answers
//!     that the module leaves `Object.prototype` intact (an absent option reads it); or
//!     `createStore` over an array literal or an object literal
//!     [`plain_object`] accepts (over `null` or a primitive it throws in the browser; it reads
//!     the seed's prototype);
//!   - in the client build only (Solid's client entry passes these on spread), with such a
//!     seed and options a [`plain_object`] of `shallow`,
//!     `key` and `seedLoadingValue` alone (and `ownedWrite` in a plain `createStore(seed,
//!     options)`, which never reads it; the literal's absent options are read through
//!     `Object.prototype`, so F4 must vouch for it) (each only compared or tested; `name` may be
//!     converted in development), and where `shallow` holds anything but the literal `false`,
//!     a seed whose every value is a primitive literal or a fresh array or object literal
//!     (Solid ingests each value: development throws on one a deep store already wraps, and
//!     every build reads its prototype; [`ingested`]): `createStore(seed, options)`,
//!     `createOptimisticStore(seed[, options])`, and `createStore`, `createOptimisticStore` or
//!     `createProjection` given `(derive, seed[, options])`, the derive a function or arrow
//!     literal in place, not a generator: the projection's `computed` catches what it throws
//!     (or rejects) at creation; the server build's runs it and rethrows (`solid_equiv`'s
//!     `executes`, "derived, optioned, optimistic and projection stores");
//!   - `createUniqueId()` of `solid-js` (no argument, S2), in the client build where the host
//!     attests output that never hydrates and proves Solid's identity
//!     ([`Completion::with_unique_ids`]): Solid 2.0.4 returns `` `cl-${n}` `` there (a
//!     hydrating client and the server build throw without an owner carrying an id);
//!   - `createMemo(fn)` (a function literal in place): Solid 2.0.4 catches what the compute
//!     function throws at creation, with or without an `Errored` boundary, in both builds
//!     (`solid_equiv`'s `pure_writes_reach`, "creation"; `completes`);
//!   - `createEffect(fn, effect)` (function literals in place): the client build catches what
//!     the compute function throws at creation; the server build (`server.js`'s
//!     `serverEffect`) runs both halves at creation and rethrows, so there only when both are
//!     proven to complete normally;
//!   - `createEffect(fn)`, one argument (a function literal in place), in the server build
//!     only, where `fn` is proven to complete normally: `serverEffect(fn, undefined)` creates
//!     an owner, runs `fn` at once and rethrows; the client build throws on the missing
//!     effect function (development's `MISSING_EFFECT_FN`, production's `effectFn.effect`
//!     read on `undefined`) ([`Primitive::ServerEffect`]);
//!   - `createRenderEffect(fn, effect)` (function literals in place), which lets either half
//!     throw at creation, when both are proven to complete normally; in the client build, the
//!     apply half as an effect callback (`Oracle::flushes`): no primitive completes there, and
//!     it completes with `undefined` or a function only ([`Completion::cleans`]: development
//!     throws on any other cleanup, after the half ran);
//!   - `onSettled(fn)` (M14 P3), its only argument a function literal in place: the client
//!     build registers it (an owner's tracked effect, created lazily, or a queued job), the
//!     server build takes a child id under an owner with one (`getNextChildId`); neither calls
//!     it now;
//!   - `createContext(default[, options])` imported from `solid-js` (M14 P0, the import binding
//!     itself; options allowed as below, its F4 premise its own): Solid 2.0.4's, in
//!     every build, is `Symbol(options && options.name || "")` and two writes on a fresh
//!     function (development also reads `arguments.length`): no owner, no memo, no user code.
//!     With no spread, at most two arguments, options absent or a [`plain_object`] whose
//!     `name`, if any, is a string, a template with no substitution, a number, a boolean or
//!     `null` (a symbol or an object would be converted: a throw, a `toString`), where F4
//!     answers that the module leaves `Symbol` intact ([`CONTEXT`]). A module defining a
//!     context at its top level is then loaded (ruling L), so its exports are entries;
//!   - `useContext(C)` imported from `solid-js` (M14 P1, [`Primitive::Owned`]), `C` a closed
//!     context with a default ([`Items::use_context`]), only on a chain that gives the call an
//!     owner ([`Completion::owned`]): Solid 2.0.4's `getContext` reads the owner's value, else
//!     `C.defaultValue`, and throws only where both are `undefined` (`ContextNotFoundError`)
//!     or, in development and on the server, where there is no owner (`NoOwnerError`); a
//!     component tag among a provider tag's children (no other component tag between them,
//!     in the provider's holder's own code) keeps an owner: the provider's inner memo
//!     evaluates them (M14 K-Provider, [`Items::provided_site`]);
//!   - the tag of a closed context of the module's (M14 K-Provider, [`Items::provider_tag`]):
//!     Solid 2.0.4's provider reads `props.value` (a step of the tag's own) and creates two
//!     lazy memos, in every build; its children are getters, run only where a read of its
//!     value is proven (`executes`' consumed fact, [`Part::Provider`]);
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
//!   - in the client build only, where F4 answers that the module leaves the timers intact
//!     (`intact(Timer)`: no timer, canceller or `Promise` of the module's, none written, no
//!     timer given a string), a registration ([`Items::timer`], F1-T): a call of the global
//!     `setTimeout` or `setInterval` given a callback and at most a number literal as its
//!     delay, then any arguments, of the global `queueMicrotask` given a callback alone, or
//!     `Promise.resolve().then(callback)`; the callback a function or arrow literal, or a
//!     binding holding a function of the module that is a function declaration, a `let` or a
//!     `const` (never a `var`: `undefined` before its declarator ran), no spread, no `?.`.
//!     The registration returns (a handle, `undefined`, a promise): every browser and worker
//!     has the three globals (premise: the host's timers are native, as the store rule's),
//!     a function callback is accepted as is, and a number delay converts without running
//!     code (an object delay runs its `valueOf`; a callback that is no function throws in
//!     Node, and in browsers' and jsdom's `queueMicrotask` too). The callback runs later, if ever: nothing here claims it runs. The server
//!     build is left out: workerd throws on a timer set at global scope, and which server
//!     runtime deploys is not attested (`RenderConfig::server_runtime` names a build target);
//!   - a function of the module (a plain binding's, or an IIFE) whose own code is all proven
//!     to complete normally, that is neither `async` nor a generator: its `return`s are how it
//!     completes; a `var`'s only once its declarator ran (before, the `var` holds `undefined`):
//!     written directly in its function's body and ending before the call on the chain, as a
//!     lexical binding's initialization; a binding it reads from an enclosing function counts as uninitialized (the
//!     proof is not tied to one chain); a recursive call is not proven, nor a chain of such
//!     calls deeper than [`DEEPEST`];
//!   - a component tag `<C …/>` (fact M6, piece P3a, [`Hazard::Component`]), where the host
//!     attests the DOM's or the server's output and Solid's JSX transform, F4 vouches for
//!     `createComponent`'s built-ins, and outside ruling E's context: `C` a function of the
//!     module held by a plain binding, never written, that does not escape (every use a call
//!     or a tag of this module), neither `async`, a generator nor in a derived class's
//!     constructor, props-blind (plain parameters, none referenced, no `arguments`) or, piece
//!     P3b ([`Shape::Reads`]), reading its first parameter only as `props.k` (no `?.`, never
//!     written, aliased, passed or spread) or through an object pattern of plain names (no
//!     default, no rest, no computed key, no nested pattern), every later parameter unread,
//!     with no spread among the tag's props or children, whose call completes as above with
//!     this tag's props and which returns a value the renderer takes as is
//!     ([`Completion::delivers`], for the DOM's normalization and the server's `escape`
//!     alike). Each read in the component's own code, where the build may run it, runs the
//!     tag's getter for its key: every step of that attribute's value is judged at the tag,
//!     as the holder's own (a static, marked or string value reads as is, its steps judged
//!     there too; each attribute of a key passed twice); a key the tag does not pass reads
//!     `undefined` where F4 vouches for `Object.prototype`; `children` the tag passes (M14's
//!     W-a) and a `__proto__` attribute are not proven; a read in a nested function is a
//!     step of that function, judged where it runs (a memo's catches, an effect's compute
//!     the server runs). The component's own steps are proven once per build, its reads left
//!     to the tag ([`Oracle::reader`]); each tag answers them from its own attributes
//!     ([`Oracle::passes`]), kept per tag. The tag's binding, the props' eager values are
//!     steps of their own; a getter no read runs never runs.
//! - **A store write in the module's own code** ([`Hazard::StoreWrite`], in the client build
//!   only where F4 answers that the module leaves `Array`, `Object.prototype`, the conversions
//!   and the diagnostics intact, [`STORE_WRITE`]): `s.key = v` or `delete s.key` (a static key
//!   or a string or number literal one, not optional, not `delete s.length`: an array store's
//!   `length` is non-configurable and the proxy invariant throws), `s` the store binding of a
//!   proven, non-spread `createStore`, `createOptimisticStore` or `createProjection` over a
//!   fresh array literal, an object literal with no `__proto__` key, or no seed. Outside a
//!   setter Solid 2.0.4's `set` and `deleteProperty` traps return `true`; development first
//!   warns (`WeakMap`, `Set`, `RegExp#test`, `String`, `JSON.stringify`, `console.warn`). The
//!   module body never runs inside a setter (ruling O7). The value is a step of its own. Never
//!   where the module may reach Solid's `OBSERVE` by its own code ([`Attests::observed`], or an
//!   `import()`): the warning calls its diagnostics listeners synchronously, and one may throw
//!   (review B2);
//! - **An untracked read of a store's key in the module's own code**, made by an update
//!   (`s.key++`, `--`), a compound assignment (`s.key += v`) or a logical one (`s.key ||= v`,
//!   `&&=`, `??=`), and the write that follows it ([`Hazard::StoreWrite`] too, in the client
//!   build only where F4 answers that the module leaves [`STORE_READ`] and [`STORE_WRITE`]
//!   intact; [`Items::close_store_reads`]): `s` the store of a module-level `createStore` over
//!   one object literal (not exported, no option), `key` a static or string literal key (not
//!   `constructor`, `prototype` or `__proto__`) holding a primitive literal there, or for an
//!   update or a compound an object or array literal [`crate::operation::Literal::of`] takes
//!   (its last definition, no spread, no computed key), the setter never referenced, and every reference
//!   of `s` the object of such a member (no `?.`, never called) in the module's own code,
//!   outside JSX and classes, or anywhere in a function of the module's top level only an
//!   importer runs ([`Calls::exported_only`], no site here: nothing of it runs during the
//!   module's evaluation, where a read of an import is no step this list holds). Then no tracked read of the store ever ran (the module body runs
//!   on an empty stack, where Solid 2.0.4 has restored `tracking`, `context`, `writeScopes`,
//!   `strictRead` and its copy's `running` in `finally`s: owner ruling O7's reason), so the
//!   key has no node and the store no staging: every build's `get` trap serves the seed's own
//!   data value straight from the literal (no getter; `isWrappable` of a primitive is
//!   `false`, and an object or array literal is wrapped in a fresh proxy, whose traps
//!   `ToPrimitive` reaches serve the literal's own keys and `Object.prototype`'s built-ins); development first checks a foreign read (`Solid$$copies`, `console.warn`) and,
//!   while an async computation's flight is open, the post-await read (`hasOwnProperty.call`,
//!   `Error.captureStackTrace`'s call sites, `queueMicrotask`, a `RegExp`'s `exec`). The update
//!   converts that literal, a compound only where its operation completes over the seed's
//!   literal and a literal right-hand side ([`crate::operation::operation_completes`]: `"a" +
//!   1n` concatenates, `0 + 1n` throws; an object or array literal of the seed converts through
//!   built-ins only, [`crate::operation::converts_to_string`]), a logical one tests a primitive
//!   literal; the write is the store write above;
//! - **A loop entered at once** (its body runs a first time; later iterations stay
//!   [`Completion::looped`]): a `for` with no test, a truthy literal test or a [`counted`] one
//!   (`for (let i = 0; i < 3; i++)`: a single numeric declarator, compared to a number literal
//!   it passes, the update absent or `i++`/`i--`, neither a step); `while` with a truthy
//!   literal test; `do … while` (its test looped); `for (const x of [a, b])` over a non-empty
//!   array literal with no spread, plain bindings, where F4 answers that `Array` is intact;
//! - **Everything else may not**: `throw`; `return`, `break` and `continue` in the chain's own
//!   code (a fold the facts do not decide may leave there); other loops (they may not end); `await`,
//!   `yield`; other operators (`+`, `<`, `==`, unary `-`: `valueOf`), templates with
//!   substitutions (`toString`), member reads (getters), `new`, tagged templates, `import()`,
//!   spreads, destructuring (iterators, getters), classes, decorators, `enum`s, TypeScript
//!   namespaces; every other call: a setter, a function from another module, a method, Solid's
//!   other primitives; any other component, a custom element; a native element with a `ref`, a
//!   directive, a spread or a dynamic attribute or child; any other global (`process` throws
//!   in the browser).
//!
//! **The flush mode** ([`Oracle::flushing`], fact F1-S's): a call that queues or runs user
//! code completes only when that code is proven to as well: `createEffect`'s compute half, and
//! its apply half as an effect callback (`Oracle::flushes`), `onSettled`'s callback so, a
//! memo's compute function; a primitive given any other function literal does not.
//!
//! What the build never runs (the oracle's [`Oracle::reach`]: `Run::Never`) is left out
//! wherever it is. What TypeScript erases ([`Completion::erased`]: `declare` code, ambient
//! modules and `declare global`, overloads and other body-less functions, `declare` and
//! `abstract` fields, interfaces and type aliases, a `.d.ts` module) never runs either: its
//! steps are kept (they only stop more), but no node in it is ever proven to run and no site in
//! it invokes anything ([`crate::executes`], #331). A site's evaluation ends with its call ([`Completion::site_end`]): a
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
//! **Templates** (fact M6, piece P1: `Oracle::template`, in `template.rs`): the walk also
//! records each native template of the client build, its parts and what their values may be;
//! a question about one judges its parts' own steps by this list, vouching besides for a plain
//! signal's read and a conversion of primitives. Piece P4 (`Oracle::insert_limit`) asks
//! which of a template's insert containers run once its code reaches them. Piece P2
//! (`Oracle::after`, in `survival.rs`) asks what a function's steps after a point do, a
//! `return` being how it completes, and what its `return`s hand the caller.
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
    operator::{AssignmentOperator, BinaryOperator, LogicalOperator, UnaryOperator},
    reference::ReferenceId,
    scope::{ScopeFlags, ScopeId},
    symbol::{SymbolFlags, SymbolId},
};
use rustc_hash::{FxHashMap, FxHashSet};

use super::{Ask, Builds, Kind, Oracle, Runs};
use crate::calls::{
    Calls, Escape, FnId, FunctionKind, Role, Site, SiteKind, SolidComponent, SolidPackage,
    SolidPrimitive, Tracked,
};
use crate::imports::Imports;
use crate::intrinsics::Builtin;
use crate::jsx::{JsxFacts, component_child_kept};
use crate::modes::Run;
use crate::operation::{Literal, operation_completes};

mod survival;
mod template;
pub use template::Stops;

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

/// A registration F1-T proves returns in the client build ([`Completion::registrations`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Registration {
    /// The callback: a function or arrow literal in place, or a function of the module a plain
    /// binding holds.
    pub callback: FnId,
    /// The registration's call.
    pub call: Span,
    pub kind: Scheduler,
    /// The call's argument count (the callback, the delay and what is handed to the callback).
    pub arguments: usize,
    /// The delay, if any, is a number literal of at most 2^31 - 1 ms: the host waits that long
    /// (a longer one wraps in its conversion to a 32-bit integer).
    pub fires: bool,
}

/// How a [`Registration`] queues its callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheduler {
    /// `setTimeout(callback, …)`: a task, once.
    Timeout,
    /// `setInterval(callback, …)`: a task, at least once (nothing of the module clears it).
    Interval,
    /// `queueMicrotask(callback)`.
    Microtask,
    /// `Promise.resolve().then(callback)`: a microtask (a promise reaction).
    Reaction,
}

impl Scheduler {
    /// A task the host's timer queues (not a microtask).
    pub fn task(self) -> bool {
        matches!(self, Scheduler::Timeout | Scheduler::Interval)
    }
}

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
    /// A timer's or a microtask's registration ([`Items::timer`], F1-T): it returns in the
    /// client build, where F4 vouches for the timers; abrupt in any other.
    Timer,
    /// A component tag `<C …/>` of a function of the module (fact M6, pieces P3a and P3b,
    /// [`Items::component`]), with the index of its props in [`Completion::tags`]: it completes
    /// where `C`, called with this tag's props, completes and returns a value the renderer
    /// takes as is ([`Completion::delivers`]), outside ruling E's context.
    Component(FnId, u32),
    /// A write to a store's read proxy in the module's own code ([`Items::store_write`]):
    /// `store.key = value` or `delete store.key`; or an untracked read of a seed's primitive
    /// key an update, a compound or a logical assignment makes, and its write
    /// ([`Items::close_store_reads`]). In the client build, where `proven` (F4
    /// vouches for what the development build's warning runs: [`STORE_WRITE`]), Solid 2.0.4's
    /// `set` or `deleteProperty` trap returns `true` at once (no setter is open in a module
    /// body: owner ruling O7), development warning first; abrupt in any other build (the
    /// server's store is the plain seed, whose own setter may run).
    StoreWrite(bool),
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
    /// `createEffect(fn)`, one argument, `fn` the compute function written in place: Solid
    /// 2.0.4's client build throws (development's `MISSING_EFFECT_FN`, production's read of
    /// `effectFn.effect` on `undefined`); the server build's `serverEffect(fn, undefined)`
    /// creates an owner, runs `fn` at once and rethrows what it throws, calling nothing else
    /// (no `ssrSource`, no options). Completes in the server build only, where `fn` does.
    ServerEffect(Option<FnId>),
    /// `merge(…)` or `omit(…)` given the first parameter of the function holding the call
    /// (M14-P2, [`Items::view`]): completes normally (the claim holds) only on a chain that
    /// entered that function as a component, with the props a render hands it
    /// ([`Completion::props_given`]).
    Props(bool),
    /// `createMemo(…)` or `createDeferred(…)` with no options (completes: Solid catches what its
    /// compute throws), and the compute function written in place.
    Memo(bool, Option<FnId>),
    /// `useContext(C)` of a closed context with a default (M14 P1, [`Items::use_context`]):
    /// completes normally (the claim holds) only on a chain that gives the call an owner
    /// ([`Completion::owned`]).
    Owned(bool),
    /// `onSettled(fn)`, its only argument a function literal in place (M14 P3): completes in
    /// every build. The client build's registers `fn` (an owner's tracked effect, or a queued
    /// job); the server build's only takes a child id (`getNextChildId`) and never calls `fn`.
    Settled(Option<FnId>),
    /// S2: `createUniqueId()` of `solid-js`. Solid 2.0.4's client build returns
    /// `` `cl-${counter++}` `` while nothing hydrates (`sharedConfig.hydrating` false); a
    /// hydrating client and the server build need an owner carrying an id, and throw without
    /// one. Completes normally in the client build only, where [`Completion::unique_ids`] holds.
    UniqueId,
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

/// What the host attests that [`Completion::of`] reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct Attests {
    /// Vite replaces `import.meta.env.*`.
    pub meta_env: bool,
    /// The DOM's or the server's output (`generate` `dom`, `ssr` or the web's: not a universal
    /// or dynamic renderer's), where a props-blind component's tag may complete
    /// ([`Hazard::Component`], fact M6's piece P3a).
    pub components: bool,
    /// The DOM's output (`generate` `dom` or the web's: not the server's, a universal or a
    /// dynamic renderer's), where the client build's templates are the ones fact M6 records
    /// ([`Completion::dom`]: M14 W-b), and where an insert container runs at its place in
    /// its template's code (fact M6's piece P4, [`Completion::insert`]).
    pub dom: bool,
    /// The compiler binds dynamic attributes in an effect (`effectWrapper` attested on): they
    /// are computed after every insert of their template (fact M6's piece P4).
    pub effect_wrapper: bool,
    /// The module may reach Solid's `OBSERVE` by its own code (review B2): a diagnostics
    /// listener it subscribes runs synchronously inside a development build's warning (a
    /// store write outside its setter: [`Hazard::StoreWrite`]) and may throw. Another
    /// module's own listener is the premise.
    pub observed: bool,
    /// The module may reach Solid's `setReadWatch` by its own code, under any name (review B3:
    /// a facade's re-export, an escaped import name): a read hook it installs runs at every
    /// read ([`Completion::templates`]' `hooked`).
    pub watched: bool,
    /// The host proves Solid 2.0.4's read premise ([`crate::instrumentation::Premise::Read`]:
    /// no module of the program installs a read hook, `DEV.hooks.onRead` among them) and the
    /// module reaches none by its own code: a read of a key's node, made from an empty stack,
    /// runs no code ([`Items::close_timer_reads`]).
    pub reads_unhooked: bool,
}

/// What `createComponent` relies on to call a component at once ([`Completion::renders`]) (Solid 2.0.4's client build:
/// `untrack` binds under an owner; development copies the props with `Object.assign`): an
/// importer rendering an exported component, a tag of the module rendering a local one.
const RENDERS: &[Builtin] = &[Builtin::FunctionProto, Builtin::ObjectStatics];

/// What Solid 2.0.4's `createContext` relies on ([`Items::context`]): the global `Symbol`
/// called (a prototype written, which its two writes on a fresh function could meet, touches
/// every group).
const CONTEXT: &[Builtin] = &[Builtin::Symbol];

/// What `useContext(C)` relies on (M14 P1, [`Items::use_context`]): `C`'s `id` and
/// `defaultValue` the own properties `createContext` wrote (a prototype written, which
/// could hold a setter for either key, touches every group), the owner's context a plain
/// object.
const USES: &[Builtin] = &[
    Builtin::Symbol,
    Builtin::FunctionProto,
    Builtin::ObjectProto,
];

/// What `const [a, b] = call(…)` relies on to destructure the fresh array a primitive returns:
/// the built-in array iterator ([`Hazard::Tuple`]).
const TUPLE: &[Builtin] = &[Builtin::ArrayProto];
/// What Solid 2.0.4's development build runs for a store write outside its setter
/// ([`Hazard::StoreWrite`]): `warnWriteOutsideSetter` (a `WeakMap`, `Set`s, a `RegExp`'s
/// `test`, `String` and `JSON.stringify` of the key), `emitDiagnostic` (an object spread, the
/// entry's absent keys read through `Object.prototype`, a `Set`'s iteration) and
/// `reportDiagnostic` (solid-js's footer, `toLowerCase`, an array spread into
/// `console.warn`). Only main's F4 groups are asked: `console`, the collections and `RegExp`
/// are the realm's own in an ordinary program (the ruling of 2026-12-10).
const STORE_WRITE: &[Builtin] = &[
    Builtin::ArrayProto,
    Builtin::ObjectProto,
    Builtin::Conversions,
];
/// What Solid 2.0.4's development build runs in a store proxy's `get` trap for an untracked
/// read of an own data key with no node, outside any setter ([`Items::close_store_reads`]):
/// `checkForeignRead` (the copies' shared record, `console.warn` through `warnOnce`) and,
/// while an async computation's flight is open, `checkPostAwaitRead`: `hasOwnProperty`'s
/// `call` on the seed, `attributedFlight`'s `Error.captureStackTrace` and `stackTraceLimit`,
/// `Array.isArray` and an array's iteration over the call sites, their `getFunctionName`, a
/// `RegExp`'s `exec`, `queueMicrotask`, the flights' `Map` and `WeakRef`s and the
/// diagnostics of [`STORE_WRITE`]. Production runs none of it. Only main's F4 groups are
/// asked, as for [`STORE_WRITE`]; the copies' record `Solid$$copies` is Solid's own.
const STORE_READ: &[Builtin] = &[
    Builtin::ArrayProto,
    Builtin::ObjectProto,
    Builtin::FunctionProto,
    Builtin::Error,
    Builtin::Timer,
];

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

/// The steps [`Oracle::first_among`] leaves out: `eager`, those in a component's getter
/// ([`Oracle::first_abrupt_eager`]); `loaded`, those rooted in a foreign import
/// ([`Oracle::first_abrupt_loaded`]); `exits`, the `return`s, `break`s and `continue`s
/// ([`Oracle::returns_on`]).
#[derive(Clone, Copy, Debug, Default)]
struct Among {
    eager: bool,
    loaded: bool,
    exits: bool,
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
    /// What TypeScript erases, the outermost only, in source order ([`Completion::erased`]).
    erased: Vec<Span>,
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
    returns: RefCell<FxHashMap<(Builds, u8, FnId), Proof>>,
    /// The proven calls of Solid's primitives whose built-ins F4 does not vouch for
    /// ([`premise`]): Solid's code for them may throw before it computes anything.
    unpremised: FxHashSet<NodeId>,
    /// F4 vouches for what `createComponent` relies on ([`RENDERS`]): set by the caller that
    /// asks `executes` ([`Completion::vouch_renders`]), unset (not vouched) otherwise.
    renders: std::cell::OnceCell<bool>,
    /// The client build's templates (fact M6, [`Oracle::template`]).
    templates: template::Templates,
    /// What survival after a template's creation reads (fact M6, P2: [`Oracle::after`]).
    outputs: survival::Outputs,
    /// The functions whose own code holds a `merge`/`omit` of their first parameter
    /// ([`Primitive::Props`]), each with the render sites that hand it props, by the function
    /// holding the site and the site's start: a tag with no spread attribute
    /// ([`Completion::props_given`]). Only a function every site of which is such a tag's;
    /// none with a call site (F1-D: `C(5)` hands it anything).
    props: FxHashMap<FnId, FxHashSet<(FnId, u32)>>,
    /// The sites a chain may reach a function by keeping an owner (M14 P1,
    /// [`Completion::owned`]), by the function holding the site, the site's start and the
    /// function reached: `true` where the site makes one (a computation's compute function),
    /// `false` where the reached function runs under its caller's (a direct call, a tag's
    /// render outside another component's props). Filled only in a module with a
    /// [`Primitive::Owned`] claim.
    owner_hops: FxHashMap<(FnId, u32, FnId), bool>,
    /// What each function's completions may yield ([`Yields`] bits): its `return`s' arguments
    /// and an arrow's expression body ([`Completion::settles`], [`Completion::cleans`]).
    yields: Vec<u8>,
    /// The starts of proven primitives that can run user code the claim does not name,
    /// including K-For and K-Provider tags when their values are read ([`Primitive::Completes`],
    /// [`Primitive::Client`]). The flush mode treats them as abrupt ([`Oracle::flushing`]).
    runs_code: FxHashSet<u32>,
    /// Each `onSettled(fn)` call the list proves completes ([`Primitive::Settled`]): `fn`, and
    /// the call's span, in source order.
    settled: Vec<(FnId, Span)>,
    /// Each registration F1-T proves returns in the client build ([`Items::timer`]), in source
    /// order: fact F1-Q's candidates ([`Completion::registrations`]).
    registrations: Vec<Registration>,
    /// The roots `render(fn, el)` of `@solidjs/web` ([`Completion::roots`]).
    roots: Vec<(FnId, Span)>,
    /// Per registration (in [`Completion::registrations`]' order), whether the caller vouches
    /// that the event loop gets to its callback ([`Completion::vouch_event_loop`]); unset (none
    /// vouched) otherwise.
    event_loop: std::cell::OnceCell<Box<[bool]>>,
    /// The flush mode's callbacks not proven to complete ([`Blame`]), for the proof running.
    blame: std::cell::Cell<Blame>,
    /// [`Completion::blame`] of each function proof kept in the flush mode.
    blames: RefCell<FxHashMap<(Builds, u8, FnId), Blame>>,
    /// [`Completion::unique_ids`].
    unique_ids: bool,
    /// [`Completion::dom`].
    dom: bool,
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
    /// What each function, called as a component, reads of its props ([`Shape`]: fact M6,
    /// P3a and P3b).
    shapes: Vec<Shape>,
    /// The reads of a component's props in its own code ([`Shape::Reads`]), by the step's
    /// span: `props.k`'s, or the object pattern's of its first parameter (the keys in order).
    reads: FxHashMap<(u32, u32), Box<[CompactStr]>>,
    /// The props of each [`Hazard::Component`] tag (fact M6, P3b).
    tags: Vec<Tag>,
    /// F4 answers that the module leaves `Object.prototype` intact (an absent prop reads
    /// `undefined`): asked once the walk ends, where a tag of a [`Shape::Reads`] component is.
    object_proto: bool,
    /// Whether a component, called with a tag's props, returns: per build and tag (fact M6,
    /// P3b: context-sensitive, so kept per tag, not per function).
    tag_returns: RefCell<FxHashMap<(Builds, u8, u32), Proof>>,
    /// What a component's own steps prove but its reads of its props, and the keys those read
    /// (fact M6, P3b: [`Oracle::reader`]), per build and function.
    readers: RefCell<FxHashMap<(Builds, u8, FnId), Reader>>,
    /// Ruling Mount, the consumed fact: each function's own `return` statements with an
    /// argument and its expression body, in source order, with what reading the value runs
    /// ([`Completion::returned`]).
    values: FxHashMap<FnId, Vec<Returned>>,
    /// The functions some `return` (or arrow expression body) of which hands over a value
    /// whose read may run code ([`Completion::read_runs_code`]): fact F1-S's renderer reads
    /// an exported component's value at the first flush.
    read_runs: FxHashSet<FnId>,
    /// M14 K-Provider: the tags of closed contexts ([`Items::provider`]), by their names'
    /// starts ([`Completion::provider`]).
    providers: FxHashMap<u32, Provider>,
}

/// M14 K-Provider: a tag `<C value={v}>…</C>` of a closed context `C` of the module's
/// ([`Items::provider`]). Solid 2.0.4's provider (the function `createContext` returns, in
/// every build) reads `props.value` at its tag and creates two lazy memos, nothing else; the
/// memo it returns, once read, sets the context on its owner and reads the inner memo, which
/// sets it on its own owner and evaluates the `children` getter there; then `flatten`s the
/// children's value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provider {
    /// The function whose own code holds the tag (and the children getter's code).
    pub holder: FnId,
    /// From the end of the opening tag to the start of the closing one: the children.
    pub children: Span,
    /// What the provider's read of the children's value runs, in `flatten`'s order (every
    /// kept child: text, a native element, a fragment, a nested tag; one expression alone is
    /// read as a value, one among several is behind a memo and [`Part::Opaque`]).
    pub reads: Vec<Part>,
    /// The getters of the component tags among the children (outermost, in source order):
    /// they run when those components read them, not as the children are evaluated.
    pub nested: Vec<Span>,
}

/// What a component's own steps prove but its reads of its props, and the keys those read,
/// sorted ([`Oracle::reader`]).
type Reader = (Proof, std::rc::Rc<[CompactStr]>);

/// What a function, called as a component, reads of the props object `createComponent` passes
/// it (fact M6, pieces P3a and P3b). Every parameter after the first is a plain identifier,
/// no default, none referenced; no rest; no `arguments` is read inside the function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// Anything else: not proven as a component.
    Opaque,
    /// Nothing (P3a): no parameter, or a plain one never referenced.
    Blind,
    /// The first parameter's static members (P3b): a plain identifier, no default, every
    /// reference of it the object of a member `props.k` (no `?.`; never written, aliased,
    /// passed, spread, enumerated), or an object pattern, no default, whose properties are
    /// static keys bound to plain identifiers (no default, no rest, no nested pattern). The
    /// reads in its own code are [`Completion::reads`]; one in a nested function is a step of
    /// that function, judged where it runs as any parameter's member (`Hazard::Read`).
    Reads,
}

/// The props a component tag passes (fact M6, P3b): what a [`Shape::Reads`] component's read
/// of `props.k` runs.
#[derive(Debug)]
struct Tag {
    /// The component it renders.
    component: FnId,
    /// The function whose own code holds the tag (and the props' values).
    holder: FnId,
    /// Each attribute named by an identifier, in order: its name and, where its value has
    /// steps (an expression container, an element or a fragment), the attribute's span (a
    /// string literal, or no value at all, `true`, has none).
    props: Vec<(CompactStr, Option<Span>)>,
    /// The tag has a child the compiler keeps (a `children` getter or value: not modeled
    /// here, M14's W-a).
    children: bool,
    /// The tag has a `__proto__` attribute: an object literal's `__proto__: v` sets its
    /// prototype, every absent key then read through `v` (this compiler writes a computed key,
    /// an own property; another may not). Declined wherever the component reads its props.
    proto: bool,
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
    /// M14 K-Provider: a tag of a closed context of the module's ([`Items::provider`],
    /// [`Completion::provider`]), by its name's start. The read calls the memo the provider
    /// returned: it evaluates the children getter under the provider's owner, its context set,
    /// then reads the children's value ([`Provider::reads`]).
    Provider { tag: u32 },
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

/// The callbacks a flush-mode proof ([`Oracle::flushing`]) queued that are not proven to
/// complete at the flush ([`Oracle::returns_blamed`]): none, one (its own throw halts nothing
/// before its own code ran, so a claim about that callback holds), or more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blame {
    None,
    One(FnId),
    Many,
}

impl Blame {
    /// Whether a claim about `callback` holds: nothing blamed, or `callback` alone.
    pub fn spares(self, callback: FnId) -> bool {
        self == Blame::None || self == Blame::One(callback)
    }

    /// Both blames.
    pub fn with(self, other: Blame) -> Blame {
        match (self, other) {
            (Blame::None, other) | (other, Blame::None) => other,
            (Blame::One(a), Blame::One(b)) if a == b => Blame::One(a),
            _ => Blame::Many,
        }
    }
}

/// What a function's completion may yield ([`Completion::yields`]): `undefined` (no `return`
/// argument, falling off the end, `void …`, the global `undefined`), a primitive (a literal, a
/// template with no substitution, `!`, `typeof`, an equality or a relation), a function
/// literal, or anything else.
struct Yields;

impl Yields {
    const PRIMITIVE: u8 = 1;
    const FUNCTION: u8 = 2;
    const OTHER: u8 = 4;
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
    /// Fact M6, piece P4: whether a step inside `region` (an insert container), before the node
    /// at `node` inside it, may complete abruptly: the first step ending inside the region, in
    /// the order steps end (a step ending there starts there, or holds it whole and ends after
    /// `node`). One binary search per list.
    pub fn inside(&self, region: Span, node: Span) -> bool {
        if self.unlisted {
            return true;
        }
        [&self.hoisted, &self.plain].into_iter().any(|steps| {
            let at = steps.partition_point(|step| step.end <= region.start);
            steps.get(at).is_some_and(|&step| before(step, node))
        })
    }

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
    /// `attests`: what the host attests ([`Attests`]); `intact`: whether F4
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
        attests: Attests,
        intact: &dyn Fn(Builtin) -> bool,
    ) -> Self {
        let Attests {
            meta_env,
            components,
            dom,
            effect_wrapper,
            observed,
            watched,
            reads_unhooked,
        } = attests;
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
            observed,
            reads_unhooked,
            components,
            arguments: Vec::new(),
            intact,
            asked: crate::intrinsics::Answers::default(),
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
                erased: Vec::new(),
                ends: FxHashMap::default(),
                declared: FxHashMap::default(),
                jumpy: FxHashSet::default(),
                homes: FxHashMap::default(),
                returns: RefCell::default(),
                unpremised: FxHashSet::default(),
                renders: std::cell::OnceCell::new(),
                templates: template::Templates::default(),
                outputs: survival::Outputs::default(),
                props: FxHashMap::default(),
                owner_hops: FxHashMap::default(),
                yields: vec![0; count],
                runs_code: FxHashSet::default(),
                settled: Vec::new(),
                registrations: Vec::new(),
                roots: Vec::new(),
                event_loop: std::cell::OnceCell::new(),
                blame: std::cell::Cell::new(Blame::None),
                blames: RefCell::default(),
                unique_ids: false,
                dom,
                nested: Vec::new(),
                wakes: FxHashMap::default(),
                tag_getters: FxHashMap::default(),
                children_reads: FxHashMap::default(),
                hops: Vec::new(),
                woken_expressions: Vec::new(),
                shapes: vec![Shape::Opaque; count],
                reads: FxHashMap::default(),
                tags: Vec::new(),
                object_proto: false,
                tag_returns: RefCell::default(),
                readers: RefCell::default(),
                values: FxHashMap::default(),
                read_runs: FxHashSet::default(),
                providers: FxHashMap::default(),
            },
            firsts: FxHashMap::default(),
            members: FxHashMap::default(),
            pattern: None,
            params: FxHashSet::default(),
            stack: vec![Some(FnId::MODULE)],
            depths: vec![0],
            stores: FxHashSet::default(),
            store_deleted: FxHashSet::default(),
            counted: None,
            counted_update: None,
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
            walk: template::Walk::default(),
            first: FxHashMap::default(),
            exporting: false,
            signal_option_consts: FxHashSet::default(),
            sources: FxHashMap::default(),
            closed: FxHashMap::default(),
            views: Vec::new(),
            spread_tags: FxHashSet::default(),
            registered: FxHashSet::default(),
            deleted: FxHashSet::default(),
            tag_names: FxHashSet::default(),
            dynamics: Vec::new(),
            tag_uses: FxHashMap::default(),
            contexts: FxHashSet::default(),
            context_reads: FxHashSet::default(),
            owned: Vec::new(),
            provider_contexts: FxHashSet::default(),
            provider_items: Vec::new(),
            component_elements: Vec::new(),
            finalizing: None,
            seeds: FxHashMap::default(),
            seed_literals: FxHashMap::default(),
            seed_paths: FxHashSet::default(),
            deep_writes: Vec::new(),
            store_members: FxHashMap::default(),
            callees: FxHashSet::default(),
            nested_code: 0,
            store_reads: Vec::new(),
            timer_reads: Vec::new(),
        };
        items.record.walked[FnId::MODULE.index()] = true;
        items.visit_program(program);
        items.close_views();
        items.close_store_reads();
        items.close_timer_reads(program);
        items.close_deep_writes();
        items.close_dynamics();
        items.close_providers();
        items.close_contexts(calls);
        items.signals();
        items.bindings();
        let dynamic = items.walk.imports;
        if dynamic {
            // Review B2: a module loaded by `import()` may hand this one `OBSERVE`.
            for items in &mut items.record.items {
                for item in items {
                    if let Hazard::StoreWrite(proven) = &mut item.hazard {
                        *proven = false;
                    }
                }
            }
        }
        let mut arguments = std::mem::take(&mut items.arguments);
        // A first parameter referenced otherwise than as `props.k` (passed, spread, written,
        // aliased, `props?.k`, `props[k]`, a type query): not [`Shape::Reads`]. (`delete
        // props.k` counts as a read here: the `delete` is a step no proof passes.)
        for (&symbol, &function) in &items.firsts {
            solid_kernel::work::tick();
            let reads = items.members.get(&symbol).copied().unwrap_or(0);
            if reads != scoping.get_resolved_reference_ids(symbol).len() {
                items.record.shapes[function.index()] = Shape::Opaque;
            }
        }
        // A function reading `arguments` (its own, or an enclosing one's in an arrow, or a
        // nested function's: not told apart) reads what it is given.
        arguments.sort_unstable();
        for id in calls.ids() {
            solid_kernel::work::tick();
            if items.record.shapes[id.index()] != Shape::Opaque {
                let span = calls.get(id).span;
                let after = arguments.partition_point(|&start| start < span.start);
                if arguments.get(after).is_some_and(|&start| start < span.end) {
                    items.record.shapes[id.index()] = Shape::Opaque;
                }
            }
        }
        // An absent prop reads `Object.prototype` (the DOM builds' props are an object literal,
        // the server's a constructor's whose prototype is `Object.prototype`).
        if items.record.tags.iter().any(|tag| {
            solid_kernel::work::tick();
            items.record.shapes[tag.component.index()] == Shape::Reads
        }) {
            items.record.object_proto = items.intact(&[Builtin::ObjectProto]);
        }
        let mut record = items.record;
        record.templates.dom = dom;
        record.templates.effect_wrapper = effect_wrapper;
        record.templates.hook(program, scoping, dynamic || watched);
        record.deferred = outermost(std::mem::take(&mut record.deferred));
        record.reordered = outermost(std::mem::take(&mut record.reordered));
        record.getters = outermost(std::mem::take(&mut record.getters));
        record.outputs.jsx = outermost(std::mem::take(&mut record.outputs.jsx));
        record.erased = outermost(std::mem::take(&mut record.erased));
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

    /// Fact F1-S: whether some `return` of `function`'s own (its arrow expression body
    /// included, a `return` in a `try` with a finalizer too) hands over a value whose read by
    /// Solid 2.0.4's renderer may run code: anything but a literal, a native element, or an
    /// array, fragment, conditional or `&&` of those ([`Items::inert_value`]). The fresh
    /// client's `render` reads the value in a render effect at the first flush, before the
    /// queued user effects: a throw there halts the runtime.
    pub fn read_runs_code(&self, function: FnId) -> bool {
        self.read_runs.contains(&function)
    }

    /// M14 K-Provider: the provider tag whose name starts at `tag` ([`Part::Provider`]).
    pub fn provider(&self, tag: u32) -> Option<&Provider> {
        self.providers.get(&tag)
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

    /// Whether `span` sits in code TypeScript erases (#331): a `declare` variable, function,
    /// class, enum or namespace (`declare const x = f()`, `declare enum E { A = f() }`: an
    /// initializer there is a type error, which a build that skips type-checking compiles), an
    /// ambient module (`declare module "m"`) or `declare global`, a function without a body (an
    /// overload, an abstract method: their parameters' defaults), a `declare` or `abstract`
    /// field, an interface, a type alias, or a whole `.d.ts` module. None of it runs: no node
    /// in it runs, and no site in it invokes anything ([`crate::executes`]).
    pub fn erased(&self, span: Span) -> bool {
        within(&self.erased, span.start)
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

    /// Whether the chain that reached `function` (`via`, as [`Chains`](crate::executes)
    /// records it) gives its own code an owner (M14 P1, [`Primitive::Owned`]): walking back
    /// from `function`, a site that makes one is met (a computation's compute function: Solid
    /// 2.0.4 runs it under the computation in every build, the server's `createMemo` and
    /// `serverEffect` under a fresh owner) before the module's own code, through sites that
    /// keep their caller's (a direct call; a tag of this module rendering a local component
    /// outside another component's props: `createComponent` calls it at once under the current
    /// owner, the development build's under a root of it), or the walk reaches an importer's
    /// render (`via` the module past its end: an exported component under the owner's
    /// lifetime premise, rendered under the importer's owner; ruling E's and the effect
    /// callbacks' chains never ask, `Oracle::contextual`). The module's own code has none:
    /// the server and development builds throw `NoOwnerError` there. Any other hop (a vouched
    /// callback's registration, a getter's) has no owner proven.
    pub fn owned(&self, function: FnId, via: Via<'_>) -> bool {
        let mut current = function;
        for _ in 0..1024 {
            solid_kernel::work::tick();
            match via(current) {
                Some((FnId::MODULE, u32::MAX)) => return true,
                Some((from, at)) => match self.owner_hops.get(&(from, at, current)) {
                    Some(true) => return true,
                    Some(false) if from != FnId::MODULE => current = from,
                    _ => return false,
                },
                None => return false,
            }
        }
        false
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

    /// The record, where the host proves Solid's identity and attests output that never
    /// hydrates (`hydratable: false`) when `fresh` holds: `createUniqueId()` of `solid-js` then
    /// completes normally in the client build ([`Primitive::UniqueId`]). `false` (never
    /// proven) unless the caller says so. The `hydratable` gate is conservative, not
    /// load-bearing: on every path F1 follows, the owner chain has an id (`hydrate()` gives its
    /// root `""` and owners inherit it), so a hydrating client's call would complete too; it
    /// matters only if F1 ever follows `runWithOwner` callbacks.
    pub fn with_unique_ids(mut self, fresh: bool) -> Self {
        self.unique_ids = fresh;
        self
    }

    /// Whether the host attests the DOM's output ([`Attests::dom`]): the client build's
    /// templates are those fact M6 records ([`Oracle::template`]; M14 W-b reads it).
    pub fn dom(&self) -> bool {
        self.dom
    }

    /// Whether `createUniqueId()` completes normally in the client build
    /// ([`Completion::with_unique_ids`]).
    pub fn unique_ids(&self) -> bool {
        self.unique_ids
    }

    /// A generator: a call runs none of its body.
    pub fn generator(&self, function: FnId) -> bool {
        self.generator[function.index()]
    }

    /// Whether every value `function` may complete with is settled, never pending: neither
    /// `async` nor a generator, each `return`'s argument and an arrow's expression body
    /// `undefined`, a primitive or a function literal ([`Yields`]). Solid 2.0.4 takes a compute
    /// function's value for async (`isFlight`) only when it is an object (`typeof` `"object"`,
    /// not `null`) with a `then` function or an async iterator: the effect's apply half then
    /// waits for it, or never runs. None of these is one, whatever any prototype holds.
    pub fn settles(&self, function: FnId) -> bool {
        let index = function.index();
        self.walked[index] && !self.lazy[index] && self.yields[index] & Yields::OTHER == 0
    }

    /// Whether `function` completes with `undefined` or a function only ([`Yields`]): what
    /// Solid 2.0.4's development build accepts from an effect's apply half or an `onSettled`
    /// callback as its cleanup (anything else throws, after it ran: "callback returned an
    /// invalid cleanup value").
    pub fn cleans(&self, function: FnId) -> bool {
        let index = function.index();
        self.walked[index]
            && !self.lazy[index]
            && self.yields[index] & (Yields::OTHER | Yields::PRIMITIVE) == 0
    }

    /// Whether `function` may complete with a function literal ([`Yields`]).
    pub fn may_return_function(&self, function: FnId) -> bool {
        self.yields[function.index()] & Yields::FUNCTION != 0
    }

    /// The `onSettled(fn)` calls the list proves complete ([`Primitive::Settled`]): `fn` and
    /// the call's span, in source order.
    pub fn settled(&self) -> &[(FnId, Span)] {
        &self.settled
    }

    /// Whether `function`, called, reads nothing of its arguments (fact M6, P3a): its
    /// parameters are plain identifiers with no default and no rest, none referenced, and no
    /// `arguments` is read inside it.
    pub fn blind(&self, function: FnId) -> bool {
        self.shapes[function.index()] == Shape::Blind
    }

    /// Whether `function`, called as a component, reads of its props only static members of
    /// its first parameter, or the properties an object pattern there names (fact M6, P3b:
    /// [`Shape::Reads`]).
    pub fn reads_props(&self, function: FnId) -> bool {
        self.shapes[function.index()] == Shape::Reads
    }

    /// The registrations F1-T proves return in the client build where they run ([`Items::timer`],
    /// module documentation), in source order: fact F1-Q's candidates
    /// (`crate::executes::Entry::Timer`).
    pub fn registrations(&self) -> &[Registration] {
        &self.registrations
    }

    /// The module's calls of `render(fn, el, …)` and `hydrate(fn, el, …)`, the import itself
    /// of `@solidjs/web` (a plain callee, no `?.`, no spread), whose first argument is a
    /// function or an arrow written in place, neither `async` nor a generator: that callback,
    /// and the call's span. Solid 2.0.4 calls it under a fresh root (`createRoot`) while the
    /// call runs (`hydrate` may wait for `DOMContentLoaded`), where the element exists
    /// (development throws otherwise) and, for `hydrate`, the page carries Solid's bootstrap:
    /// the owner's app-renders premise (`executes`' `Entry::Root`).
    pub fn roots(&self) -> &[(FnId, Span)] {
        &self.roots
    }

    /// Whether the caller vouched that the event loop gets to the callback of the registration
    /// at `index` in [`Completion::registrations`] ([`Completion::vouch_event_loop`]); `false`
    /// until it answers.
    pub fn event_loop(&self, index: usize) -> bool {
        self.event_loop
            .get()
            .and_then(|vouched| vouched.get(index))
            .copied()
            .unwrap_or(false)
    }

    /// Answers [`Completion::event_loop`] with `ends`, once, and only where the module holds
    /// a registration (a module without one never pays for `ends`). `ends` answers per
    /// registration, in order (a missing answer is `false`): the code that may run between the
    /// registration and its callback ends (fact Starvation, the registration's window: per
    /// callback, never the module's alone) and nothing the module shows may cancel a timer where
    /// F4 leaves the value to the premise (`crate::cancellers::reaches_canceller`).
    pub fn vouch_event_loop(&self, ends: &dyn Fn(&[Registration]) -> Vec<bool>) {
        if !self.registrations.is_empty() {
            self.event_loop
                .get_or_init(|| ends(&self.registrations).into_boxed_slice());
        }
    }
}

/// The keys an object pattern reads, in order, where each property is a static identifier key
/// bound to a plain identifier: no default, no rest, no nested
/// pattern, no computed key (fact M6, P3b: [`Shape::Reads`]).
fn keys(pattern: &ObjectPattern<'_>) -> Option<Box<[CompactStr]>> {
    if pattern.rest.is_some() {
        return None;
    }
    pattern
        .properties
        .iter()
        .map(|property| {
            solid_kernel::work::tick();
            match (&property.key, &property.value) {
                // Never computed (`[k]` is an expression key).
                (PropertyKey::StaticIdentifier(key), BindingPattern::BindingIdentifier(_)) => {
                    Some(CompactStr::from(key.name.as_str()))
                }
                _ => None,
            }
        })
        .collect()
}

/// Whether one of `regions` (disjoint, in source order) holds `offset`.
/// Whether Solid 2.0.4 wraps the root of the store `call` creates in its proxy: a fresh array
/// literal, a fresh object literal with no `__proto__` key (its prototype `Object.prototype`),
/// or no seed (a fresh `{}`). The root is the first argument, or the second where the first is
/// a function literal (a derived store) and always for `createProjection`. A value from
/// elsewhere may be `markRaw`'d, ingested by a shallow store or of an unwrappable class.
/// A member's key, where it is static, a string literal or a number literal (no conversion
/// runs; a number names the key JavaScript's `Number::toString` prints: `s[0]` is `s["0"]`).
fn static_key<'b>(member: &'b MemberExpression<'_>) -> Option<std::borrow::Cow<'b, str>> {
    crate::static_value::member_key(member)
}

/// Whether `expression` is a primitive literal (TypeScript's wrappers aside): `Some(bigint)`.
fn primitive_literal(expression: &Expression<'_>) -> Option<bool> {
    match expression.get_inner_expression() {
        Expression::NumericLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => Some(false),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => Some(false),
        Expression::BigIntLiteral(_) => Some(true),
        // A negated number or bigint literal: `-` on a primitive runs no code.
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::UnaryNegation => {
            match unary.argument.get_inner_expression() {
                Expression::NumericLiteral(_) => Some(false),
                Expression::BigIntLiteral(_) => Some(true),
                _ => None,
            }
        }
        _ => None,
    }
}

/// `-` over a number or bigint literal (`-1`, `-1n`): a primitive's negation runs no code
/// and never throws.
fn negated_literal(unary: &UnaryExpression<'_>) -> bool {
    unary.operator == UnaryOperator::UnaryNegation
        && matches!(
            unary.argument.get_inner_expression(),
            Expression::NumericLiteral(_) | Expression::BigIntLiteral(_)
        )
}

/// A deeper write of the module's own code to a store of [`Items::seeds`]
/// ([`Items::deep_store_write`]).
struct DeepWrite {
    store: SymbolId,
    /// The static keys between the root and the written key.
    path: Box<[CompactStr]>,
    /// The spans of the chain's reads (`store.a`, `store.a.b`).
    getters: Vec<Span>,
    /// The span of the whole assignment.
    write: Span,
}

/// Writes into `out` every static key path from `object` that names a plain object literal
/// (only `key: value` properties of keys [`seed_key`] reads, none `__proto__`, each named once)
/// or a dense array literal (no hole, no spread: its elements own data keys `"0"`, `"1"`…),
/// each object on the way plain itself.
fn seed_paths(
    object: &ObjectExpression<'_>,
    prefix: &mut Vec<CompactStr>,
    out: &mut Vec<Vec<CompactStr>>,
) {
    let mut counts: FxHashMap<CompactStr, u32> = FxHashMap::default();
    for property in &object.properties {
        solid_kernel::work::tick();
        let ObjectPropertyKind::ObjectProperty(_) = property else {
            return;
        };
        let Some((key, _)) = seed_key(property) else {
            return;
        };
        if key == "__proto__" {
            return;
        }
        *counts.entry(CompactStr::from(&*key)).or_default() += 1;
    }
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(inner) = property else {
            continue;
        };
        let Some((key, _)) = seed_key(property) else {
            continue;
        };
        let key = CompactStr::from(&*key);
        if counts.get(&key) == Some(&1) {
            seed_path_value(&inner.value, key, prefix, out);
        }
    }
}

/// [`seed_paths`] of the value `value` under `key`.
fn seed_path_value(
    value: &Expression<'_>,
    key: CompactStr,
    prefix: &mut Vec<CompactStr>,
    out: &mut Vec<Vec<CompactStr>>,
) {
    match value.get_inner_expression() {
        Expression::ObjectExpression(inner) => {
            prefix.push(key);
            out.push(prefix.clone());
            seed_paths(inner, prefix, out);
            prefix.pop();
        }
        Expression::ArrayExpression(array)
            if array.elements.iter().all(|element| {
                !matches!(
                    element,
                    ArrayExpressionElement::SpreadElement(_) | ArrayExpressionElement::Elision(_)
                )
            }) =>
        {
            prefix.push(key);
            out.push(prefix.clone());
            for (index, element) in array.elements.iter().enumerate() {
                solid_kernel::work::tick();
                if let Some(element) = element.as_expression() {
                    seed_path_value(element, CompactStr::from(index.to_string()), prefix, out);
                }
            }
            prefix.pop();
        }
        _ => {}
    }
}

/// The key of a seed's property ([`seed_keys`]): a static one or a string literal; `None` for
/// a spread or a computed key (any key).
fn seed_key<'p>(
    property: &'p ObjectPropertyKind<'_>,
) -> Option<(std::borrow::Cow<'p, str>, Option<Seeded>)> {
    let (key, literal) = match property {
        ObjectPropertyKind::ObjectProperty(property) => (
            &property.key,
            Literal::of(&property.value).map(|literal| Seeded {
                literal,
                primitive: primitive_literal(&property.value).is_some(),
            }),
        ),
        // A method or accessor: its key holds no literal.
        ObjectPropertyKind::MethodProperty(method) => (&method.key, None),
        ObjectPropertyKind::SpreadProperty(_) => return None,
    };
    let key = match key {
        PropertyKey::StaticIdentifier(key) => std::borrow::Cow::Borrowed(key.name.as_str()),
        PropertyKey::StaticStringLiteral(key) | PropertyKey::StringLiteral(key) => {
            std::borrow::Cow::Borrowed(key.value.as_str()?)
        }
        // `{ 0: v }` defines the key `Number::toString` prints.
        PropertyKey::StaticNumericLiteral(key) | PropertyKey::NumericLiteral(key) => {
            std::borrow::Cow::Owned(crate::static_value::format_number(key.value))
        }
        _ => return None,
    };
    Some((key, literal))
}

/// Writes into `keys`, under `store`, the keys of the object literal `object` whose last
/// definition is a plain property holding a primitive literal (whether a bigint), two passes in
/// order; `false` (nothing written) where a key may be any (a spread or a computed key). A later
/// accessor, method or other value takes its key out. One map for every store: no allocation
/// per seed.
fn seed_keys(
    keys: &mut FxHashMap<(SymbolId, CompactStr), Seeded>,
    store: SymbolId,
    object: &ObjectExpression<'_>,
) -> bool {
    if object.properties.iter().any(|property| {
        solid_kernel::work::tick();
        seed_key(property).is_none()
    }) {
        return false;
    }
    for property in &object.properties {
        solid_kernel::work::tick();
        let Some((key, literal)) = seed_key(property) else {
            continue;
        };
        let key = (store, CompactStr::from(&*key));
        match literal {
            Some(seeded) => {
                keys.insert(key, seeded);
            }
            None => {
                keys.remove(&key);
            }
        }
    }
    true
}

fn wraps(primitive: SolidPrimitive, call: &CallExpression<'_>) -> bool {
    let first = call.arguments.first();
    let derived = primitive == SolidPrimitive::CreateProjection
        || first.is_none_or(|first| {
            first.as_expression().is_some_and(|first| {
                matches!(
                    first.get_inner_expression(),
                    Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                )
            })
        });
    let root = if derived {
        call.arguments.get(1)
    } else {
        first
    };
    let Some(root) = root else {
        return true;
    };
    match root.as_expression().map(Expression::get_inner_expression) {
        Some(Expression::ArrayExpression(_)) => true,
        Some(Expression::ObjectExpression(object)) => {
            object.properties.iter().all(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    !matches!(&property.key,
                        PropertyKey::StaticIdentifier(key) if key.name == "__proto__")
                        && !matches!(&property.key,
                            PropertyKey::StringLiteral(key) if key.value == "__proto__")
                }
                _ => true,
            })
        }
        _ => false,
    }
}

/// The test of a counted `for` loop whose first evaluation holds (`for (let i = 0; i < 3;
/// i++)`): a single `let` or `var` declarator of a plain name initialized with a number literal,
/// compared with a number literal by `<`, `<=`, `>`, `>=`, `!=` or `!==`, the comparison true
/// for those two numbers. Nothing runs between the init and the first test, so it compares two
/// numbers (no conversion) and enters the body.
pub fn counted(scoping: &Scoping, statement: &ForStatement<'_>) -> Option<Span> {
    let test = statement.test.as_ref()?;
    let Some(ForStatementInit::VariableDeclaration(declaration)) = &statement.init else {
        return None;
    };
    if !matches!(
        declaration.kind,
        VariableDeclarationKind::Let | VariableDeclarationKind::Var
    ) || declaration.declarations.len() != 1
    {
        return None;
    }
    let declarator = &declaration.declarations[0];
    let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
        return None;
    };
    let Some(Expression::NumericLiteral(start)) = declarator.init.as_ref() else {
        return None;
    };
    let Expression::BinaryExpression(binary) = test.without_parentheses() else {
        return None;
    };
    let (Expression::Identifier(left), Expression::NumericLiteral(bound)) =
        (&binary.left, &binary.right)
    else {
        return None;
    };
    let read = left
        .reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id());
    if read.is_none() || read != binding.symbol_id.get() {
        return None;
    }
    // The update, if any, `i++`, `i--`, `++i` or `--i` of the counter: a step of its own that
    // runs only after the body's first iteration (written before the body, it is left out of
    // the steps: [`Items::counted`]).
    if let Some(update) = &statement.update {
        let Expression::UpdateExpression(update) = update.without_parentheses() else {
            return None;
        };
        let SimpleAssignmentTarget::AssignmentTargetIdentifier(target) = &update.argument else {
            return None;
        };
        let written = target
            .reference_id
            .get()
            .and_then(|reference| scoping.get_reference(reference).symbol_id());
        if written != binding.symbol_id.get() {
            return None;
        }
    }
    let (a, b) = (start.value, bound.value);
    let holds = match binary.operator {
        BinaryOperator::LessThan => a < b,
        BinaryOperator::LessEqualThan => a <= b,
        BinaryOperator::GreaterThan => a > b,
        BinaryOperator::GreaterEqualThan => a >= b,
        BinaryOperator::Inequality | BinaryOperator::StrictInequality => a != b,
        _ => false,
    };
    holds.then_some(binary.span)
}

/// Whether `test` is a truthy literal (`true`, a number other than `0` and `NaN`, a non-empty
/// string), through parentheses and TypeScript's wrappers.
fn truthy(test: &Expression<'_>) -> bool {
    match test.get_inner_expression() {
        Expression::BooleanLiteral(literal) => literal.value,
        Expression::NumericLiteral(literal) => literal.value != 0.0 && !literal.value.is_nan(),
        Expression::StringLiteral(literal) => !literal.value.is_empty(),
        _ => false,
    }
}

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
        self.first_among(completion, function, via, ask, Among::default())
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
        self.first_among(
            completion,
            function,
            via,
            ask,
            Among {
                eager: true,
                ..Among::default()
            },
        )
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
        self.first_among(
            completion,
            function,
            via,
            ask,
            Among {
                loaded: true,
                ..Among::default()
            },
        )
    }

    /// Whether `function`'s own code, on the chain `via` reached it by, completes normally
    /// whatever path it takes: no step may complete abruptly but its `return`s, `break`s and
    /// `continue`s (a `return` is how it completes; a jump skips steps, and adds none).
    /// `loaded`: once the module has loaded ([`Oracle::first_abrupt_loaded`]), for the module.
    pub fn returns_on(
        &self,
        completion: &Completion,
        function: FnId,
        via: Option<Via<'_>>,
        ask: Ask,
        loaded: bool,
    ) -> bool {
        self.first_among(
            completion,
            function,
            via,
            ask,
            Among {
                loaded,
                exits: true,
                ..Among::default()
            },
        )
        .is_none()
    }

    /// [`Oracle::returns_on`] in the flush mode ([`Oracle::flushing`]): `None` where a step
    /// may complete abruptly, otherwise the callbacks queued on the way (at any depth) not
    /// proven to complete at the flush ([`Blame`]).
    pub fn returns_blamed(
        &self,
        completion: &Completion,
        function: FnId,
        via: Option<Via<'_>>,
        ask: Ask,
        loaded: bool,
    ) -> Option<Blame> {
        let outer = completion.blame.replace(Blame::None);
        let returns = self.returns_on(completion, function, via, ask, loaded);
        let blame = completion.blame.replace(outer);
        returns.then_some(blame)
    }

    /// Records that `callback`, queued in the flush mode, is not proven to complete.
    fn blame(completion: &Completion, callback: FnId) {
        completion
            .blame
            .set(completion.blame.get().with(Blame::One(callback)));
    }

    /// The proofs' mode: [`Oracle::contextual`], [`Oracle::flushing`].
    fn mode(&self) -> u8 {
        u8::from(self.contextual) | (u8::from(self.flushing) << 1) | (u8::from(self.loaded) << 2)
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
        among: Among,
    ) -> Option<Runs> {
        let Among {
            eager,
            loaded,
            exits,
        } = among;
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
                    && !(exits && matches!(item.hazard, Hazard::Exit(_)))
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
            // The flush mode: a primitive given a function literal it may run, which the claim
            // does not name.
            Hazard::Call(Callee::Primitive(
                Primitive::Completes(true) | Primitive::Client(true),
            )) if self.flushing && completion.runs_code.contains(&item.span.start) => true,
            Hazard::Call(Callee::Primitive(Primitive::Completes(completes))) => !completes,
            // M14-P2: only on a chain that handed the function a render's props; never in a
            // proof that a called function returns (`via` is `None` there: any argument).
            Hazard::Call(Callee::Primitive(Primitive::Props(completes))) => {
                !(*completes
                    && via.is_some_and(|via| completion.props_given(function, via(function))))
            }
            // M14 P1: only on a chain that gives the call an owner; never in a proof that a
            // called function returns (`via` is `None` there: any caller).
            Hazard::Call(Callee::Primitive(Primitive::Owned(completes))) => {
                !(*completes && via.is_some_and(|via| completion.owned(function, via)))
            }
            Hazard::Call(Callee::Primitive(Primitive::Client(completes))) => {
                !(*completes && ask.builds == Builds::Client)
            }
            Hazard::Call(Callee::Primitive(Primitive::Memo(completes, compute))) => {
                !completes
                    || (self.flushing
                        && match compute {
                            Some(compute) => {
                                !self.prove(completion, *compute, ask, proving)?.returns()
                            }
                            None => true,
                        })
            }
            // M14 P3: the call completes; in the flush mode, its callback too, at the flush.
            Hazard::Call(Callee::Primitive(Primitive::Settled(callback))) => match callback {
                None => true,
                Some(callback) => {
                    // Unowned (the module's own code, not an exported component's: not
                    // `Oracle::loaded`), development throws on any cleanup the callback
                    // returns, a function too, and the queue's later runs are dropped.
                    if self.flushing
                        && (!self.flushes(completion, *callback, ask, proving, true)?
                            || (!self.loaded && completion.may_return_function(*callback)))
                    {
                        Self::blame(completion, *callback);
                    }
                    false
                }
            },
            Hazard::Call(Callee::Primitive(Primitive::UniqueId)) => {
                !(completion.unique_ids && ask.builds == Builds::Client)
            }
            // One-argument `createEffect(fn)`: the server build runs `fn` now, and rethrows.
            Hazard::Call(Callee::Primitive(Primitive::ServerEffect(compute))) => match compute {
                Some(compute) if ask.builds == Builds::Server => {
                    !self.prove(completion, *compute, ask, proving)?.returns()
                }
                _ => true,
            },
            Hazard::Call(Callee::Primitive(Primitive::Effect(compute, effect)))
                if ask.builds == Builds::Client =>
            {
                match (compute, effect) {
                    (Some(compute), Some(effect)) => {
                        if self.flushing
                            && !self.flushes(completion, *effect, ask, proving, true)?
                        {
                            Self::blame(completion, *effect);
                        }
                        self.flushing && !self.prove(completion, *compute, ask, proving)?.returns()
                    }
                    _ => true,
                }
            }
            // Each half a chain of its own (a function literal written in place). The client
            // build runs a render effect's apply half at creation as an effect callback
            // (development throws creating a primitive there, and on a cleanup that is neither
            // `undefined` nor a function: `Oracle::flushes`).
            Hazard::Call(Callee::Primitive(
                Primitive::RenderEffect(compute, effect) | Primitive::Effect(compute, effect),
            )) => {
                let render = matches!(
                    item.hazard,
                    Hazard::Call(Callee::Primitive(Primitive::RenderEffect(..)))
                );
                let Some(compute) = compute else {
                    return Some(true);
                };
                let Some(effect) = effect else {
                    return Some(true);
                };
                if !self.prove(completion, *compute, ask, proving)?.returns() {
                    return Some(true);
                }
                if render && ask.builds != Builds::Server {
                    // At creation, not at a flush: while the module may still be loading.
                    !self.flushes(completion, *effect, ask, proving, false)?
                } else {
                    !self.prove(completion, *effect, ask, proving)?.returns()
                }
            }
            Hazard::Call(Callee::Function(callee)) => match callee {
                Some(callee) => !self.prove(completion, *callee, ask, proving)?.returns(),
                None => true,
            },
            Hazard::Component(component, tag) => {
                !self.renders_at_once(completion, *component)
                    || !self
                        .prove_component(completion, *component, *tag, ask, proving)?
                        .returns()
            }
            Hazard::Tuple(proven) => !proven,
            Hazard::Client(_) => ask.builds != Builds::Server,
            Hazard::Timer => ask.builds != Builds::Client,
            Hazard::StoreWrite(proven) => !proven || ask.builds != Builds::Client,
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
        // Once the module has loaded ([`Oracle::loaded`]), a binding its own top-level code
        // declares was initialized (no `return` or jump leaves the module's top level).
        if self.loaded
            && home == FnId::MODULE
            && function != FnId::MODULE
            && self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id()
        {
            return true;
        }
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
        let key = (ask.builds, self.mode(), function);
        if let Some(&known) = completion.returns.borrow().get(&key) {
            if let Some(&blame) = completion.blames.borrow().get(&key) {
                completion.blame.set(completion.blame.get().with(blame));
            }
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
        // What this proof blames, apart from the caller's ([`Blame`]): kept with it.
        let outer = completion.blame.replace(Blame::None);
        let proof = self.own_steps(completion, function, None, ask, proving);
        proving.pop();
        let inner = completion.blame.get();
        completion.blame.set(outer.with(inner));
        let proof = proof?;
        if self.flushing {
            completion.blames.borrow_mut().insert(key, inner);
        }
        Some(self.keep(completion, function, ask, proof))
    }

    /// What `function`'s own steps prove, every one judged wherever it is called (its
    /// `return`s are how it completes). With `keys`, the function is called as a component
    /// (fact M6, P3b): its reads of its props ([`Completion::reads`]) are not judged here,
    /// their keys gathered into `keys` instead (where the build may run them), for each tag's
    /// props to answer ([`Oracle::passes`]). `None`: a proof it needs recursed too deep to know.
    fn own_steps(
        &self,
        completion: &Completion,
        function: FnId,
        mut keys: Option<&mut Vec<CompactStr>>,
        ask: Ask,
        proving: &mut Vec<FnId>,
    ) -> Option<Proof> {
        let mut height = 0;
        for item in &completion.items[function.index()] {
            solid_kernel::work::tick();
            if let Some(keys) = keys.as_deref_mut()
                && matches!(
                    item.hazard,
                    Hazard::Read(Read::Member(_)) | Hazard::Always(Kind::Getter)
                )
                && let Some(read) = completion.reads.get(&(item.span.start, item.span.end))
            {
                if (self.reach)(item.span) != Run::Never {
                    keys.extend(read.iter().cloned());
                }
                continue;
            }
            match self.step(completion, function, item, ask, proving, &mut height) {
                None => return None,
                Some(true) => return Some(Proof::No),
                Some(false) => {}
            }
        }
        Some(Proof::Returns(height))
    }

    /// Whether `item` of `function`'s own code may complete abruptly, wherever the function is
    /// called; a call of a module function (a component's tag too) raises `height`, the
    /// longest chain of calls below, past [`DEEPEST`] an abrupt step.
    fn step(
        &self,
        completion: &Completion,
        function: FnId,
        item: &Item,
        ask: Ask,
        proving: &mut Vec<FnId>,
        height: &mut u32,
    ) -> Option<bool> {
        let below = match &item.hazard {
            // The chain of calls below: its length decides, not the depth asked from.
            Hazard::Component(callee, _) if !self.renders_at_once(completion, *callee) => {
                return Some(true);
            }
            Hazard::Call(Callee::Function(Some(callee)))
                if (self.reach)(item.span) != Run::Never =>
            {
                self.prove(completion, *callee, ask, proving)
            }
            Hazard::Component(callee, tag) if (self.reach)(item.span) != Run::Never => {
                self.prove_component(completion, *callee, *tag, ask, proving)
            }
            _ => return self.abrupt(completion, function, item, None, ask, proving),
        };
        match below? {
            Proof::Returns(below) => {
                *height = (*height).max(below + 1);
                Some(*height > DEEPEST)
            }
            Proof::No => Some(true),
        }
    }

    /// Whether `component`, called by the tag whose props are `tag` ([`Completion::tags`]),
    /// returns in `ask`'s build (fact M6, P3a and P3b): a props-blind one's proof is its own,
    /// kept per function; one that reads its props is proven once per function with its reads
    /// left to the tag ([`Oracle::reader`]), then with this tag's props ([`Oracle::passes`]),
    /// kept per tag.
    fn prove_component(
        &self,
        completion: &Completion,
        component: FnId,
        tag: u32,
        ask: Ask,
        proving: &mut Vec<FnId>,
    ) -> Option<Proof> {
        if !completion.reads_props(component) {
            return self.prove(completion, component, ask, proving);
        }
        // Kept per mode ([`Oracle::mode`]); never in the flush mode, whose proofs also gather
        // the callbacks they blame ([`Completion::blame`]), which a kept answer would drop.
        let key = (ask.builds, self.mode(), tag);
        if !self.flushing
            && let Some(&known) = completion.tag_returns.borrow().get(&key)
        {
            return Some(known);
        }
        if proving.contains(&component) {
            // A cycle: not proven, and not kept (another path may reach it first).
            return Some(Proof::No);
        }
        let (base, keys) = self.reader(completion, component, ask, proving)?;
        let proof = match base {
            Proof::Returns(height) if !keys.is_empty() => {
                proving.push(component);
                let proof = self.passes(
                    completion,
                    &completion.tags[tag as usize],
                    &keys,
                    height,
                    ask,
                    proving,
                );
                proving.pop();
                proof?
            }
            proof => proof,
        };
        if !self.flushing {
            completion.tag_returns.borrow_mut().insert(key, proof);
        }
        Some(proof)
    }

    /// What `component`'s own steps prove but its reads of its props (fact M6, P3b), and the
    /// keys those read where the build may run them (sorted, each once): kept per function and
    /// build, so a tag pays for its own props only.
    fn reader(
        &self,
        completion: &Completion,
        component: FnId,
        ask: Ask,
        proving: &mut Vec<FnId>,
    ) -> Option<Reader> {
        // Kept per mode, never in the flush mode ([`Oracle::prove_component`]).
        let key = (ask.builds, self.mode(), component);
        if !self.flushing
            && let Some(known) = completion.readers.borrow().get(&key)
        {
            return Some(known.clone());
        }
        let index = component.index();
        let mut keys = Vec::new();
        let proof = if !completion.walked[index] || completion.lazy[index] {
            Proof::No
        } else if proving.len() > RECURSION {
            return None;
        } else {
            proving.push(component);
            let proof = self.own_steps(completion, component, Some(&mut keys), ask, proving);
            proving.pop();
            proof?
        };
        keys.sort_unstable();
        keys.dedup();
        let known = (proof, std::rc::Rc::from(keys));
        if !self.flushing {
            completion.readers.borrow_mut().insert(key, known.clone());
        }
        Some(known)
    }

    /// What a component whose own steps return below a chain of `height` calls proves when
    /// `tag` calls it, its code reading `keys` of its props (fact M6, P3b): each key the tag
    /// passes reads its value, running the getter the compiler wraps it in where it does
    /// (every step of the attribute's value judged as the holder's own, at the tag: what the
    /// getter evaluates, a dynamic value; a static or marked one is evaluated at the tag
    /// already, and again here; a `ref` reads the method the compiler writes, its value's
    /// steps judged all the same); a key it does not pass reads `undefined` where F4 answers
    /// that the module leaves `Object.prototype` intact. A key passed twice reads whichever
    /// the compiler keeps: every attribute of it is judged. Not proven: `children` where the
    /// tag has children (M14's W-a models them), any read where the tag has a `__proto__`
    /// attribute (F4 already declines one: it names `__proto__`, every group touched; kept as
    /// this fact's own premise). One pass over the tag's attributes.
    fn passes(
        &self,
        completion: &Completion,
        tag: &Tag,
        keys: &[CompactStr],
        mut height: u32,
        ask: Ask,
        proving: &mut Vec<FnId>,
    ) -> Option<Proof> {
        let read = |name: &str| keys.binary_search_by(|key| key.as_str().cmp(name)).is_ok();
        if tag.proto || (tag.children && read("children")) {
            return Some(Proof::No);
        }
        let items = &completion.items[tag.holder.index()];
        // The distinct keys read that the tag passes: fewer than `keys`, one is absent.
        let mut passed = 0;
        let mut seen: FxHashSet<&str> = FxHashSet::default();
        for (name, steps) in &tag.props {
            solid_kernel::work::tick();
            if !read(name) {
                continue;
            }
            if seen.insert(name.as_str()) {
                passed += 1;
            }
            let Some(span) = steps else {
                continue;
            };
            // The holder's steps inside the attribute: sorted by their end.
            let from = items.partition_point(|item| item.span.end <= span.start);
            for item in &items[from..] {
                solid_kernel::work::tick();
                if item.span.end > span.end {
                    break;
                }
                if item.span.start < span.start {
                    continue;
                }
                if self.step(completion, tag.holder, item, ask, proving, &mut height)? {
                    return Some(Proof::No);
                }
            }
        }
        if passed < keys.len() && !completion.object_proto {
            return Some(Proof::No);
        }
        Some(Proof::Returns(height))
    }

    /// Whether `callback`, run as an effect callback (an apply half, an `onSettled` callback),
    /// completes normally: proven to return with no Solid primitive completing in its code
    /// ([`Oracle::contextual`]: development throws creating one there), with `undefined` or
    /// a function only ([`Completion::cleans`]: development throws on any other cleanup).
    /// `at_flush`: it runs at the flush, after the module loaded ([`Oracle::loaded`]); a
    /// render effect's apply half runs at its creation instead, maybe while the module loads.
    fn flushes(
        &self,
        completion: &Completion,
        callback: FnId,
        ask: Ask,
        proving: &mut Vec<FnId>,
        at_flush: bool,
    ) -> Option<bool> {
        let contextual = Oracle {
            contextual: true,
            loaded: at_flush || self.loaded,
            ..*self
        };
        Some(
            completion.cleans(callback)
                && contextual
                    .prove(completion, callback, ask, proving)?
                    .returns(),
        )
    }

    /// What a props-blind component's tag needs besides its body's proof (fact M6, P3a,
    /// [`Hazard::Component`]): a context where `createComponent` completes (outside ruling
    /// E's: development's `createRoot` throws inside an effect's callback or under an owner
    /// forbidding children, as a primitive does), a function that reads nothing it is given,
    /// and a value the renderer takes as is.
    fn renders_at_once(&self, completion: &Completion, component: FnId) -> bool {
        !self.contextual
            && (completion.blind(component) || completion.reads_props(component))
            && completion.delivers(component)
    }

    fn keep(&self, completion: &Completion, function: FnId, ask: Ask, proof: Proof) -> Proof {
        completion
            .returns
            .borrow_mut()
            .insert((ask.builds, self.mode(), function), proof);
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
            Hazard::Call(_) | Hazard::Read(Read::Call(_)) | Hazard::Timer => Kind::Call,
            Hazard::Read(Read::Member(_)) => Kind::Getter,
            Hazard::Tuple(_) => Kind::Iterator,
            Hazard::StoreWrite(_) => Kind::Setter,
            Hazard::Client(kind) => kind.clone(),
            Hazard::Component(..) => Kind::Jsx,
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
    /// [`Attests::observed`].
    observed: bool,
    /// [`Attests::reads_unhooked`].
    reads_unhooked: bool,
    /// The host attests an output whose components' tags may complete ([`Completion::of`]).
    components: bool,
    /// The starts of the reads of an unresolved `arguments`.
    arguments: Vec<u32>,
    /// The first parameters that are plain identifiers of functions that may be
    /// [`Shape::Reads`], with their function (fact M6, P3b).
    firsts: FxHashMap<SymbolId, FnId>,
    /// How many reads `p.k` (no `?.`) of each of [`Items::firsts`] the walk met, nested
    /// functions' too.
    members: FxHashMap<SymbolId, usize>,
    /// The object pattern of the first parameter of the function just entered, when it may
    /// be [`Shape::Reads`]'s, with the keys it reads in order.
    pattern: Option<(NodeId, Box<[CompactStr]>)>,
    /// F4's `intact` ([`Completion::of`]), and its answers once asked: the groups asked, and
    /// those intact among them.
    intact: &'w dyn Fn(Builtin) -> bool,
    asked: crate::intrinsics::Answers,
    record: Completion,
    /// The parameters' bindings, read as lexical ones (initialized in order).
    params: FxHashSet<SymbolId>,
    /// The functions the walk is in, innermost last (`None`: not one of the call graph's).
    stack: Vec<Option<FnId>>,
    /// For each of them, how many loops and `catch` clauses of its own code the walk is in.
    depths: Vec<u32>,
    /// The stores ([`Calls::tracked`]) of proven calls, met so far, whose root Solid 2.0.4
    /// wraps in its proxy ([`wraps`]).
    stores: FxHashSet<SymbolId>,
    /// The starts of the store members a `delete` in [`Hazard::StoreWrite`] removes: the trap
    /// reads nothing, so the member is no step of its own.
    store_deleted: FxHashSet<u32>,
    /// The test of the counted `for` loop being walked ([`Items::entered_for`]): its first
    /// evaluation compares two numbers and completes.
    counted: Option<Span>,
    /// That loop's update (`i++`), run only after the body's first iteration: no step.
    counted_update: Option<Span>,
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
    /// What recording the templates keeps ([`Oracle::template`]).
    walk: template::Walk,
    /// Each function's first parameter, where it is a plain identifier with no default, never
    /// written: the props a render hands a component (M14-P2, [`Items::view`]).
    first: FxHashMap<FnId, SymbolId>,
    /// The walk is in an exported variable declaration, outside the functions it holds.
    exporting: bool,
    /// The `const` bindings (not exported) initialized with a [`signal_options`] object literal
    /// and read once in the module: that read is the only way to its object, so what a
    /// `createSignal` given it reads is the literal's (nothing writes a key first).
    signal_option_consts: FxHashSet<SymbolId>,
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
    /// The nodes (by span) a timer's registration covers ([`Items::timer`]): the global's
    /// read, `Promise.resolve()` and its members; their steps are the registration's.
    registered: FxHashSet<(u32, u32)>,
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
    /// The module `const`s (not exported) initialized with `createContext(d[, o])` of
    /// `solid-js`, `d` a literal never `undefined` (M14 P1, [`Items::use_context`]).
    contexts: FxHashSet<SymbolId>,
    /// The references that are a `useContext` argument or a component tag's name
    /// ([`Items::use_context`]): a context every reference of which is one is closed.
    context_reads: FxHashSet<ReferenceId>,
    /// The items a `useContext` recorded ([`Primitive::Owned`]): each function's, by index,
    /// with the context read ([`Items::close_contexts`] withdraws the claim where it is not a
    /// closed context with a default).
    owned: Vec<(FnId, usize, SymbolId)>,
    /// M14 K-Provider: the module `const`s (not exported) initialized with
    /// `createContext(…)` of `solid-js` ([`Items::context_call`]), any default.
    provider_contexts: FxHashSet<SymbolId>,
    /// M14 K-Provider: each provider tag's step, by function and index, with its context and
    /// its name's start ([`Items::close_providers`] withdraws it where the context is not
    /// closed).
    provider_items: Vec<(FnId, usize, SymbolId, u32)>,
    /// Every component element (any tag name), in source order: its span, its children's
    /// region (from the opening tag's end) and its name's start, for [`Items::provided_sites`].
    component_elements: Vec<(Span, Span, u32)>,
    /// The innermost try with a finalizer's function. Mount declines returns in its own code.
    finalizing: Option<FnId>,
    /// The stores of [`Items::stores`] a module-level `createStore` over one object literal
    /// makes (no option, the declaration not exported), with their seed
    /// ([`Items::close_store_reads`]).
    seeds: FxHashMap<SymbolId, Option<SymbolId>>,
    /// By store of [`Items::seeds`] and key, the keys whose last definition in the seed is a
    /// literal an operator converts without user code ([`seed_keys`]).
    seed_literals: FxHashMap<(SymbolId, CompactStr), Seeded>,
    /// By store of [`Items::seeds`], the static key paths that name a plain object literal or
    /// a dense array literal in the seed ([`seed_paths`]).
    seed_paths: FxHashSet<(SymbolId, Box<[CompactStr]>)>,
    /// The module's own deeper writes (`store.a.b = v`) to a store of [`Items::seeds`], for
    /// [`Items::close_deep_writes`].
    deep_writes: Vec<DeepWrite>,
    /// By store of [`Items::seeds`], how many of its references are the object of a static
    /// member or one under a string literal key, with no `?.`, not called, in the module's own
    /// code outside JSX and classes: an untracked read or write of the proxy.
    store_members: FxHashMap<SymbolId, usize>,
    /// The callees (by span) of the calls, `new`s and tagged templates walked: a member called
    /// is no plain read.
    callees: FxHashSet<(u32, u32)>,
    /// How many JSX elements, fragments and classes the walk is in.
    nested_code: u32,
    /// The steps of the module's own code an untracked store read makes, by index in its
    /// items ([`Items::close_store_reads`]).
    store_reads: Vec<(usize, SymbolId, CompactStr, StoreStep)>,
    /// The reads of a seed's key in a timer's callback ([`Items::timer_callback`]): the
    /// function, the getter step's index in its items, the store and the key
    /// ([`Items::close_timer_reads`]).
    timer_reads: Vec<(FnId, usize, SymbolId, CompactStr)>,
}

/// A seed key's literal ([`Items::seed_literals`]).
#[derive(Clone, Copy)]
struct Seeded {
    literal: Literal,
    /// A primitive literal (not an object or array literal that converts to a string).
    primitive: bool,
}

/// What a step reading a seed's key needs of its literal ([`Items::close_store_reads`]).
#[derive(Clone, Copy)]
enum StoreStep {
    /// The read itself, a logical assignment's write: a primitive literal.
    Read,
    /// An update (`++`, `--`) or a compound assignment's read: any literal of [`Literal::of`]
    /// (the get trap serves an object literal wrapped, and `ToNumeric` or `ToPrimitive` of it
    /// runs only built-ins: twin `store-object-operand`; an update's `ToNumeric` of a bigint
    /// stays one, of anything else a number).
    Converted,
    /// A compound assignment's operation and write: the operation completes over the seed's
    /// literal and the right-hand side's ([`operation_completes`], review 4 of lane B, R4-B2:
    /// `"a" + 1n` concatenates, `{} + 1` converts the object; `0 + 1n` throws). `None`: the
    /// right-hand side is no literal.
    Compound {
        operator: AssignmentOperator,
        rhs: Option<Literal>,
    },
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
        groups
            .iter()
            .all(|&group| self.asked.intact(group, self.intact))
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
            Primitive::Completes(holds)
            | Primitive::Client(holds)
            | Primitive::Props(holds)
            | Primitive::Owned(holds) => holds,
            Primitive::UniqueId => true,
            Primitive::Effect(compute, effect) | Primitive::RenderEffect(compute, effect) => {
                compute.is_some() || effect.is_some()
            }
            Primitive::Memo(holds, _) => holds,
            Primitive::Settled(callback) | Primitive::ServerEffect(callback) => callback.is_some(),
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
            let loops = &mut self.record.loops[function.index()];
            // Inside the part of an entered loop that may run zero times ([`Items::entered_loop`]):
            // already covered.
            if *depth == 0
                && !loops
                    .last()
                    .is_some_and(|last| last.start <= span.start && span.end <= last.end)
            {
                loops.push(span);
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

    /// Walks `inner`, a loop whose first iteration's body is entered once its head completes
    /// ([`Items::entered_for`], [`Items::entered_for_of`], a `while` over a truthy literal, a
    /// `do … while`): its body runs at least once there, as straight-line code would (a
    /// `break` or `continue` in it is a step of its own); only `looped`, the part that may run
    /// zero times (a `for`'s update, a `do … while`'s test), is recorded as a loop. Nested
    /// loops and `catch` clauses in the body are recorded on their own.
    fn entered_loop(&mut self, looped: Option<Span>, inner: impl FnOnce(&mut Self)) {
        if let (Some(0), Some(Some(function)), Some(span)) =
            (self.depths.last(), self.stack.last(), looped)
        {
            let loops = &mut self.record.loops[function.index()];
            if !loops
                .last()
                .is_some_and(|last| last.start <= span.start && span.end <= last.end)
            {
                loops.push(span);
            }
        }
        inner(self);
    }

    /// Records the store `call` creates ([`Items::stores`]): a proven call (no spread) whose
    /// first tuple element or result [`Calls::tracked`] holds a store, over a root Solid wraps.
    fn store_created(&mut self, call: &CallExpression<'_>) {
        if let Some(primitive) = self.calls.primitive(call.node_id())
            && primitive.proven
            && !primitive.spread
            && let Some(symbol) = primitive.getter.or(primitive.result)
            && self.calls.tracked(symbol) == Some(Tracked::Store)
            && wraps(primitive.primitive, call)
        {
            self.stores.insert(symbol);
            if primitive.primitive == SolidPrimitive::CreateStore
                && primitive.getter == Some(symbol)
                && call.arguments.len() == 1
                && !self.exporting
                && self.stack.last() == Some(&Some(FnId::MODULE))
                && let Some(Expression::ObjectExpression(object)) = call.arguments[0]
                    .as_expression()
                    .map(Expression::get_inner_expression)
                && seed_keys(&mut self.seed_literals, symbol, object)
            {
                self.seeds.insert(symbol, primitive.setter);
                let mut paths = Vec::new();
                seed_paths(object, &mut Vec::new(), &mut paths);
                self.seed_paths.extend(
                    paths
                        .into_iter()
                        .map(|path| (symbol, path.into_boxed_slice())),
                );
            }
        }
    }

    /// Records `call` among [`Completion::roots`] where it is one.
    fn root_call(&mut self, call: &CallExpression<'_>) {
        let Expression::Identifier(callee) = call.callee.get_inner_expression() else {
            return;
        };
        if call.optional
            || call.arguments.len() < 2
            || call.arguments.iter().any(Argument::is_spread)
        {
            return;
        }
        let Some(symbol) = self.symbol(callee) else {
            return;
        };
        if !self.imports.get(symbol).is_some_and(|import| {
            &*import.source == "@solidjs/web"
                // Not `hydrate`: it reads `globalThis._$HY` before its code, which only a
                // server render's hydration script defines (R5-B5).
                && import.imported.as_str() == "render"
        }) {
            return;
        }
        let node = match call.arguments[0]
            .as_expression()
            .map(Expression::get_inner_expression)
        {
            Some(Expression::ArrowFunctionExpression(arrow)) => arrow.node_id(),
            Some(Expression::FunctionExpression(function)) => function.node_id(),
            _ => return,
        };
        if let Some(callback) = self.calls.function(node)
            && !self.calls.get(callback).deferred
        {
            self.record.roots.push((callback, call.span));
        }
    }

    /// The store of [`Items::seeds`] and the key `member` reads in the module's own code,
    /// where that key holds a primitive literal in the seed: no `?.`, a static key or a string
    /// literal one, not `constructor`, `prototype` or `__proto__` (the trap's
    /// `hasOwnProperty.call` path).
    fn seeded_key(&self, member: &MemberExpression<'_>) -> Option<(SymbolId, CompactStr)> {
        if self.stack.last() != Some(&Some(FnId::MODULE)) || member.optional() {
            return None;
        }
        let key = static_key(member)?;
        if matches!(&*key, "constructor" | "prototype" | "__proto__") {
            return None;
        }
        let Expression::Identifier(object) = member.object() else {
            return None;
        };
        let symbol = self.symbol(object)?;
        let key = (symbol, CompactStr::from(&*key));
        self.seed_literals.contains_key(&key).then_some(key)
    }

    /// Records the item just pushed, `step` reading `member`'s key, for
    /// [`Items::close_store_reads`] where it is a seed's key ([`Items::seeded_key`]).
    fn store_step(&mut self, member: &MemberExpression<'_>, step: StoreStep) {
        if let Some((symbol, key)) = self.seeded_key(member)
            && let Some(index) = self.record.items[FnId::MODULE.index()].len().checked_sub(1)
        {
            self.store_reads.push((index, symbol, key, step));
            return;
        }
        // A timer's callback: only the read itself (a getter step), never what the
        // assignment does after it.
        if matches!(step, StoreStep::Read | StoreStep::Converted)
            && let Some(Some(function)) = self.stack.last().copied()
            && self.timer_callback(function)
            && !member.optional()
            && let Some(key) = static_key(member)
            && !matches!(&*key, "constructor" | "prototype" | "__proto__")
            && let Expression::Identifier(object) = member.object()
            && let Some(symbol) = self.symbol(object)
            && self.seeds.contains_key(&symbol)
            && let Some(index) = self.record.items[function.index()].len().checked_sub(1)
            && self.record.items[function.index()][index].span == member.span()
            && matches!(
                self.record.items[function.index()][index].hazard,
                Hazard::Always(Kind::Getter)
            )
        {
            self.timer_reads
                .push((function, index, symbol, CompactStr::from(&*key)));
        }
    }

    /// Whether `function` is a timer's callback the module never calls (`Calls::when`:
    /// `Scheduled::Timer`, no site of its own), neither `async` nor a generator: where the
    /// host's timers are native (fact F4, [`Builtin::Timer`]), the event loop enters it on an
    /// empty stack, where Solid 2.0.4 has restored its `context`, `tracking`, `strictRead` and
    /// verdict window in `finally`s.
    fn timer_callback(&self, function: FnId) -> bool {
        function != FnId::MODULE
            && self.calls.when(function)
                == crate::calls::When::Scheduled(crate::calls::Scheduled::Timer)
            && self.calls.sites(function).is_empty()
            && !self.calls.get(function).deferred
    }

    /// A plain read of a seed's key (`store.key`, `store["key"]`): the getter step just pushed
    /// for it, recorded for [`Items::close_store_reads`].
    fn store_read(&mut self, expression: &Expression<'_>) {
        let Some(Some(function)) = self.stack.last().copied() else {
            return;
        };
        if let Some(member) = expression.as_member_expression()
            && self.record.items[function.index()]
                .last()
                .is_some_and(|item| {
                    item.span == member.span()
                        && matches!(item.hazard, Hazard::Always(Kind::Getter))
                })
        {
            self.store_step(member, StoreStep::Read);
        }
    }

    /// Counts `member` among [`Items::store_members`] where it is such a use of a store of
    /// [`Items::seeds`].
    fn store_member(&mut self, member: &MemberExpression<'_>) {
        if self.nested_code != 0
            || self.stack.last() != Some(&Some(FnId::MODULE))
            || member.optional()
            || static_key(member).is_none()
            || self
                .callees
                .contains(&(member.span().start, member.span().end))
        {
            return;
        }
        if let Expression::Identifier(object) = member.object()
            && let Some(symbol) = self.symbol(object)
            && self.seeds.contains_key(&symbol)
        {
            *self.store_members.entry(symbol).or_default() += 1;
        }
    }

    /// Counts a reference of a seeded store among [`Items::store_members`] where it is in the
    /// code of a function of the module's top level that runs only from an importer
    /// ([`Calls::exported_only`], no site in the module): nothing of it runs during the module's
    /// evaluation, where any read of an import is a step no proof passes (an importer's code
    /// runs only through one). Whatever it does with the store (a tracked read, the proxy
    /// handed out) comes after every module-body step.
    fn dormant_store_use(&mut self, identifier: &IdentifierReference<'_>) {
        let Some(&Some(outer)) = self.stack.get(1) else {
            return;
        };
        if self.stack.first() != Some(&Some(FnId::MODULE))
            || self.calls.get(outer).parent != Some(FnId::MODULE)
            // A class body runs its static blocks and fields where the class is evaluated.
            || self.calls.get(outer).kind != crate::calls::FunctionKind::Function
            || !self.calls.exported_only(outer)
            || !self.calls.sites(outer).is_empty()
        {
            return;
        }
        if let Some(symbol) = self.symbol(identifier)
            && self.seeds.contains_key(&symbol)
        {
            *self.store_members.entry(symbol).or_default() += 1;
        }
    }

    /// Records `callee`, a call's, `new`'s or tagged template's, among [`Items::callees`].
    fn callee(&mut self, callee: &Expression<'_>) {
        let span = callee.get_inner_expression().span();
        self.callees.insert((span.start, span.end));
    }

    /// Proves the steps [`Items::store_reads`] recorded where their store is closed: the setter
    /// never referenced, every reference of the store one [`Items::store_members`] counts (no
    /// tracked read, no raw value handed out, nothing written), so each read is an untracked
    /// one of the seed's own literal; each then completes in the client build where F4 vouches
    /// for [`STORE_READ`] and [`STORE_WRITE`] (`Hazard::StoreWrite`).
    fn close_store_reads(&mut self) {
        let reads = std::mem::take(&mut self.store_reads);
        if reads.is_empty() {
            return;
        }
        let proven = !self.observed && self.intact(STORE_READ) && self.intact(STORE_WRITE);
        for (index, store, key, step) in reads {
            solid_kernel::work::tick();
            if !self.seeds.contains_key(&store) {
                continue;
            }
            let closed = self.store_closed(store);
            let fits = match (step, self.seed_literals.get(&(store, key))) {
                (_, None) => false,
                (StoreStep::Read, Some(seeded)) => seeded.primitive,
                (StoreStep::Converted, Some(_)) => true,
                (StoreStep::Compound { operator, rhs }, Some(seeded)) => {
                    rhs.is_some_and(|rhs| operation_completes(operator, seeded.literal, rhs))
                }
            };
            if closed && fits {
                self.record.items[FnId::MODULE.index()][index].hazard = Hazard::StoreWrite(proven);
            }
        }
    }

    /// Proves the reads [`Items::timer_reads`] recorded in a timer's callback (lane B, the
    /// read of a compound or logical write: `setInterval(() => { state.count += 2; })`). Code
    /// that ran before the callback may have read the key tracked (a node exists: core's
    /// `read()` serves it), so the module-body proof ([`Items::close_store_reads`]) does not
    /// carry over; this one rests on what can never change the node:
    ///
    /// - the store is closed module-wide ([`StoreUses`]): its setter never referenced and
    ///   every reference of it, in any function, JSX and classes included, the object of a
    ///   static member (no `?.`, never called, not `constructor`, `prototype` or `__proto__`):
    ///   no raw value of the root handed out, no setter, so nothing ever writes the key; its
    ///   node (if any) is a plain signal never pending, never errored, never held, holding the
    ///   seed's primitive literal;
    /// - the callback is entered on an empty stack ([`Items::timer_callback`], F4's
    ///   [`Builtin::Timer`]): Solid's `context` is `null`, no verdict window or strict-read
    ///   label is open, so `read()` serves the node's value (a hydration snapshot is served only
    ///   to a reader under a snapshot scope);
    /// - no read hook runs ([`Attests::reads_unhooked`]: `DEV.hooks.onRead`), no diagnostics
    ///   listener may throw ([`Attests::observed`]), and F4 vouches for what development's
    ///   foreign and post-await checks run ([`STORE_READ`], [`STORE_WRITE`]).
    ///
    /// The key must hold a primitive literal in the seed (its read wraps nothing). Twins
    /// `ITEM1` (`solid_equiv` `store_writes`: `item1_twins`, `item1_twins_hydrated`), client,
    /// fresh hydratable and real hydration, development and production.
    fn close_timer_reads(&mut self, program: &Program<'_>) {
        let reads = std::mem::take(&mut self.timer_reads);
        if reads.is_empty() {
            return;
        }
        let proven = !self.observed
            && self.reads_unhooked
            && self.intact(&[Builtin::Timer])
            && self.intact(STORE_READ)
            && self.intact(STORE_WRITE);
        if !proven {
            return;
        }
        let mut uses = StoreUses {
            scoping: self.scoping,
            seeds: &self.seeds,
            members: FxHashMap::default(),
            callees: FxHashSet::default(),
        };
        uses.visit_program(program);
        let StoreUses {
            members, callees, ..
        } = uses;
        for (function, index, store, key) in reads {
            solid_kernel::work::tick();
            let closed = self.seeds.get(&store).is_some_and(|setter| {
                setter
                    .is_none_or(|setter| self.scoping.get_resolved_reference_ids(setter).is_empty())
            }) && {
                let references = self.scoping.get_resolved_reference_ids(store);
                members.get(&store).is_some_and(|spans| {
                    spans.len() == references.len()
                        && spans.iter().all(|span| !callees.contains(span))
                })
            };
            let primitive = self
                .seed_literals
                .get(&(store, key))
                .is_some_and(|seeded| seeded.primitive);
            if closed && primitive {
                self.record.items[function.index()][index].hazard = Hazard::StoreWrite(true);
            }
        }
    }

    /// Records `member`, written (`=`) at `write` in the module's own code, among
    /// [`Items::deep_writes`] where it is a deeper path of a store of [`Items::seeds`]
    /// (`store.a.b = v`): every key of the chain static (no `?.`), the written one not
    /// `__proto__`, `constructor`, `prototype` or `length` (an array's own non-configurable key).
    fn deep_store_write(&mut self, member: &MemberExpression<'_>, write: Span) {
        if self.stack.last() != Some(&Some(FnId::MODULE)) || member.optional() {
            return;
        }
        let Some(last) = static_key(member) else {
            return;
        };
        if matches!(&*last, "__proto__" | "constructor" | "prototype" | "length") {
            return;
        }
        let mut path = Vec::new();
        let mut getters = Vec::new();
        let mut current = member.object();
        let store = loop {
            match current.get_inner_expression() {
                Expression::Identifier(identifier) => match self.symbol(identifier) {
                    Some(symbol) if self.seeds.contains_key(&symbol) => break symbol,
                    _ => return,
                },
                expression => {
                    let Some(inner) = expression.as_member_expression() else {
                        return;
                    };
                    if inner.optional() {
                        return;
                    }
                    let Some(key) = static_key(inner) else {
                        return;
                    };
                    path.push(CompactStr::from(&*key));
                    getters.push(inner.span());
                    current = inner.object();
                }
            }
        };
        if path.is_empty() {
            return;
        }
        path.reverse();
        self.deep_writes.push(DeepWrite {
            store,
            path: path.into_boxed_slice(),
            getters,
            write,
        });
    }

    /// Proves the module's own deeper writes (review 4 of lane B, R4-F2): where the store is
    /// closed ([`Items::store_closed`]) and the path names a plain object or array literal of
    /// the seed, each read of the chain serves a nested proxy of Solid's (an own data key of a
    /// plain literal: no user code), whose `set` trap warns in development and ignores the write
    /// in production, as the root's does: the chain's reads and the write complete in the
    /// client build where F4 vouches for [`STORE_READ`] and [`STORE_WRITE`]
    /// (`Hazard::StoreWrite`, twin `r4-f2-deep-write`).
    fn close_deep_writes(&mut self) {
        let writes = std::mem::take(&mut self.deep_writes);
        if writes.is_empty() {
            return;
        }
        let proven = !self.observed && self.intact(STORE_READ) && self.intact(STORE_WRITE);
        for write in writes {
            solid_kernel::work::tick();
            if !self.store_closed(write.store)
                || !self.seed_paths.contains(&(write.store, write.path.clone()))
            {
                continue;
            }
            for item in &mut self.record.items[FnId::MODULE.index()] {
                let getter = matches!(item.hazard, Hazard::Always(Kind::Getter))
                    && write.getters.contains(&item.span);
                let setter =
                    matches!(item.hazard, Hazard::Always(Kind::Setter)) && item.span == write.write;
                if getter || setter {
                    item.hazard = Hazard::StoreWrite(proven);
                }
            }
        }
    }

    /// Whether the store of [`Items::seeds`] is closed: its setter (if bound) never referenced,
    /// and every reference of the store one [`Items::store_members`] counts.
    fn store_closed(&self, store: SymbolId) -> bool {
        let Some(&setter) = self.seeds.get(&store) else {
            return false;
        };
        setter.is_none_or(|setter| self.scoping.get_resolved_reference_ids(setter).is_empty())
            && self.store_members.get(&store).copied().unwrap_or(0)
                == self.scoping.get_resolved_reference_ids(store).len()
    }

    /// `Some(proven)` where `member`, written (`=`) or deleted (`delete`) in the module's own
    /// code, is a key of a store's read proxy: `store.key` or `store["key"]` (a string or number
    /// literal: no conversion runs), no `?.`, `store` a binding of [`Items::stores`] itself
    /// (its temporal dead zone is the identifier's own step); not `delete` of `length` (an
    /// array store's shell owns a non-configurable `length`: the proxy's invariant throws a
    /// `TypeError` when the trap returns `true`). `proven` where F4 vouches for
    /// [`STORE_WRITE`]. `None` otherwise: the write is the setter step it always was.
    fn store_write(&self, member: &MemberExpression<'_>, delete: bool) -> Option<bool> {
        if self.stack.last() != Some(&Some(FnId::MODULE)) || member.optional() {
            return None;
        }
        let key = static_key(member)?;
        if delete && key == "length" {
            return None;
        }
        let Expression::Identifier(object) = member.object() else {
            return None;
        };
        let symbol = self.symbol(object)?;
        self.stores
            .contains(&symbol)
            .then(|| !self.observed && self.intact(STORE_WRITE))
    }

    /// Whether the first iteration of the `for` loop `statement` enters its body once its
    /// init and test complete: no test, a truthy literal, or a counted loop ([`counted`]).
    /// `Some(Some(test))` for a counted loop: its test's first evaluation compares two numbers,
    /// runs no conversion and completes; its later ones follow the body's first iteration, past
    /// what a question about the body asks.
    fn entered_for(&self, statement: &ForStatement<'_>) -> Option<Option<Span>> {
        match &statement.test {
            None => Some(None),
            Some(test) if truthy(test) => Some(None),
            Some(_) => counted(self.scoping, statement).map(Some),
        }
    }

    /// Whether the first iteration of the `for … of` loop `statement` enters its body: not
    /// `for await`, over an array literal written in place with at least one element and no
    /// spread, its head declaring plain names (`const x`, `let x`, `var x`), where F4 answers
    /// that the module leaves `Array` intact (the built-in array iterator yields the first
    /// element).
    fn entered_for_of(&self, statement: &ForOfStatement<'_>) -> bool {
        let ForStatementLeft::VariableDeclaration(declaration) = &statement.left else {
            return false;
        };
        let Expression::ArrayExpression(array) = statement.right.get_inner_expression() else {
            return false;
        };
        !statement.r#await
            && declaration.declarations.iter().all(|declarator| {
                matches!(declarator.id, BindingPattern::BindingIdentifier(_))
                    && declarator.init.is_none()
            })
            && !array.elements.is_empty()
            && array
                .elements
                .iter()
                .all(|element| !matches!(element, ArrayExpressionElement::SpreadElement(_)))
            && self.intact(&[Builtin::ArrayProto])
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

    /// What `expression`, a completion's value, may be ([`Yields`] bits; `0`: `undefined`).
    fn yielded(&self, expression: &Expression<'_>) -> u8 {
        match expression.get_inner_expression() {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_) => Yields::PRIMITIVE,
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                Yields::PRIMITIVE
            }
            Expression::UnaryExpression(unary) => match unary.operator {
                UnaryOperator::Void => 0,
                UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Delete => {
                    Yields::PRIMITIVE
                }
                _ => Yields::OTHER,
            },
            Expression::BinaryExpression(binary)
                if binary.operator.is_equality()
                    || binary.operator.is_compare()
                    || matches!(
                        binary.operator,
                        BinaryOperator::In | BinaryOperator::Instanceof
                    ) =>
            {
                Yields::PRIMITIVE
            }
            Expression::Identifier(identifier)
                if identifier.name == "undefined" && self.symbol(identifier).is_none() =>
            {
                0
            }
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
                Yields::FUNCTION
            }
            Expression::ConditionalExpression(conditional) => {
                self.yielded(&conditional.consequent) | self.yielded(&conditional.alternate)
            }
            Expression::LogicalExpression(logical) => {
                self.yielded(&logical.left) | self.yielded(&logical.right)
            }
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .last()
                .map_or(Yields::OTHER, |last| self.yielded(last)),
            _ => Yields::OTHER,
        }
    }

    /// Adds `bits` to what the current function may yield.
    fn yield_bits(&mut self, bits: u8) {
        if let Some(Some(function)) = self.stack.last() {
            self.record.yields[function.index()] |= bits;
        }
    }

    /// Records the [`Shape`] of the function just entered from its own `parameters`
    /// (`arguments`, and how a plain first parameter is referenced, are judged once the walk
    /// ends). Not from `visit_formal_parameters`: a type's method, call or construct
    /// signature in its body has parameters too.
    fn shape(&mut self, parameters: &FormalParameters<'_>) {
        let Some(Some(function)) = self.stack.last().copied() else {
            return;
        };
        let scoping = self.scoping;
        let unread = |item: &FormalParameter<'_>| {
            item.initializer.is_none()
                && matches!(&item.pattern, BindingPattern::BindingIdentifier(identifier)
                if identifier.symbol_id.get().is_some_and(|symbol| {
                    scoping.get_resolved_reference_ids(symbol).is_empty()
                }))
        };
        let shape = if parameters.rest.is_some() || !parameters.items.iter().skip(1).all(&unread) {
            Shape::Opaque
        } else {
            match parameters.items.first() {
                None => Shape::Blind,
                Some(first) if unread(first) => Shape::Blind,
                Some(first) if first.initializer.is_some() || !first.decorators.is_empty() => {
                    Shape::Opaque
                }
                Some(first) => match &first.pattern {
                    BindingPattern::BindingIdentifier(identifier) => {
                        match identifier.symbol_id.get() {
                            Some(symbol) => {
                                self.firsts.insert(symbol, function);
                                Shape::Reads
                            }
                            None => Shape::Opaque,
                        }
                    }
                    BindingPattern::ObjectPattern(pattern) => match keys(pattern) {
                        Some(keys) => {
                            self.pattern = Some((pattern.node_id(), keys));
                            Shape::Reads
                        }
                        None => Shape::Opaque,
                    },
                    _ => Shape::Opaque,
                },
            }
        };
        self.record.shapes[function.index()] = shape;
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
        if self.covered(span) {
            return;
        }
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
        if self.covered(member.span) || self.store_deleted.contains(&member.span.start) {
            return;
        }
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
                // A component's read of its props (fact M6, P3b): in its own code, run at the
                // tag that calls it. Not one in a nested function: a nested component reading
                // its parent's `props.k` must not have it answered by its own tag (its read of
                // `props`, an enclosing function's binding, declines it too).
                if let Some(&function) = self.firsts.get(&symbol) {
                    *self.members.entry(symbol).or_default() += 1;
                    if self.stack.last() == Some(&Some(function)) {
                        self.record.reads.insert(
                            (member.span.start, member.span.end),
                            Box::new([CompactStr::from(member.property.name.as_str())]),
                        );
                    }
                }
            }
            _ => {
                let root = self.root(&member.object);
                self.push_rooted(member.span, Hazard::Always(Kind::Getter), root);
            }
        }
    }

    /// `createUniqueId()` (S2): a direct call (no `?.`, no argument) of a named import of
    /// `createUniqueId` from `solid-js`. Its value is a string or `undefined` wherever the call
    /// completes in Solid 2.0.4 (`` `cl-${n}` ``, `getNextChildId`'s `prefix + id`, or
    /// `undefined` under `NoHydration`): a template converts it without running code.
    fn unique_id(&self, call: &CallExpression<'_>) -> bool {
        let Expression::Identifier(callee) = call.callee.get_inner_expression() else {
            return false;
        };
        !call.optional
            && call.arguments.is_empty()
            && self
                .symbol(callee)
                .and_then(|symbol| self.imports.get(symbol))
                .is_some_and(|import| {
                    !import.is_namespace()
                        && &*import.source == "solid-js"
                        && import.imported == "createUniqueId"
                })
    }

    fn call(&mut self, call: &CallExpression<'_>) {
        if self.covered(call.span) {
            return;
        }
        if self.timer(call) {
            self.push(call.span, Hazard::Timer);
            self.registration(call);
            for argument in &call.arguments {
                if let Some(expression) = argument.as_expression()
                    && literal(expression).is_some()
                {
                    self.record
                        .ends
                        .insert(expression.without_parentheses().span().start, call.span.end);
                }
            }
            return;
        }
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
        // `plain`: a plain `createStore(seed, options)`, which never reads `ownedWrite`. An
        // absent option (`options?.shallow`) reads `Object.prototype`'s: F4 answers the module
        // leaves it intact ([`Builtin::ObjectProto`]).
        let prototype = self
            .calls
            .primitive(call.node_id())
            .is_some_and(|primitive| {
                matches!(
                    primitive.primitive,
                    SolidPrimitive::CreateStore
                        | SolidPrimitive::CreateOptimisticStore
                        | SolidPrimitive::CreateProjection
                ) && call.arguments.iter().skip(1).any(|argument| {
                    matches!(
                        argument
                            .as_expression()
                            .map(Expression::get_inner_expression),
                        Some(Expression::ObjectExpression(_))
                    )
                })
            })
            && self.intact(&[Builtin::ObjectProto]);
        let options = |index: usize, seed: usize, plain: bool| match argument(index) {
            Some(Expression::ObjectExpression(options)) => {
                prototype
                    && store_options(options, plain)
                        .is_some_and(|shallow| !shallow || argument(seed).is_some_and(ingested))
            }
            _ => false,
        };
        // A function literal in place, never a generator.
        let derive = matches!(argument(0), Some(Expression::ArrowFunctionExpression(_)))
            || matches!(argument(0), Some(Expression::FunctionExpression(function))
                if !function.generator);
        let context = self.context(call);
        // M14-P2: `merge` and `omit` of `solid-js`, no primitive of the call graph's.
        let view = self.view(call);
        // M14 P1: `useContext` of `solid-js`.
        let used = self.use_context(call);
        let callee = match self.calls.primitive(call.node_id()) {
            _ if view.is_some() => Callee::Primitive(
                view.as_ref()
                    .map_or(Primitive::Completes(false), |(claim, _)| *claim),
            ),
            None if let Some(claim) = context => Callee::Primitive(claim),
            None if let Some((claim, _)) = used => Callee::Primitive(claim),
            None if self.get_owner(call) => Callee::Primitive(Primitive::Completes(true)),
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
                        // S1: a seed that is no function (`value_first`, or the global
                        // `undefined`: Solid 2.0.4 tests `typeof` first), and options a
                        // [`signal_options`] object. Every build stores what it reads of
                        // them (`equals`, `ownedWrite` tested for truth, `_noSnapshot`,
                        // `name`, `loc`, `unobserved`) and calls nothing; the server build
                        // reads none for such a seed. An absent key reads
                        // `Object.prototype`'s: F4 answers the module leaves it intact
                        // ([`Builtin::ObjectProto`]).
                        SolidPrimitive::CreateSignal => {
                            let seeded = primitive.value_first
                                || matches!(argument(0), Some(Expression::Identifier(seed))
                                    if seed.name == "undefined" && self.symbol(seed).is_none());
                            Primitive::Completes(match primitive.arity {
                                Some(0 | 1) => seeded,
                                Some(2) => {
                                    seeded
                                        && match argument(1) {
                                            Some(Expression::ObjectExpression(options)) => {
                                                signal_options(options)
                                            }
                                            // Its read is a step of its own (a temporal dead
                                            // zone), judged as any `const`'s.
                                            Some(Expression::Identifier(options)) => {
                                                self.symbol(options).is_some_and(|symbol| {
                                                    self.signal_option_consts.contains(&symbol)
                                                })
                                            }
                                            _ => false,
                                        }
                                        && self.intact(&[Builtin::ObjectProto])
                                }
                                _ => false,
                            })
                        }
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
                                (Some(3), true) => seed(1) && options(2, 1, false),
                                (Some(1), false) => {
                                    primitive.primitive == SolidPrimitive::CreateOptimisticStore
                                        && object
                                }
                                (Some(2), false) => {
                                    primitive.primitive != SolidPrimitive::CreateProjection
                                        && object
                                        && options(
                                            1,
                                            0,
                                            primitive.primitive == SolidPrimitive::CreateStore,
                                        )
                                }
                                _ => false,
                            })
                        }
                        // Solid 2.0.4 catches what the compute function throws, with or without an
                        // `Errored` boundary (`solid_equiv`'s `pure_writes_reach`, "creation").
                        // `createDeferred(fn)` is a memo whose compute calls `fn` at once and
                        // rethrows what it throws (`@solidjs/signals`; the server's is
                        // `createMemo`): the same claim.
                        SolidPrimitive::CreateMemo | SolidPrimitive::CreateDeferred => {
                            Primitive::Memo(primitive.arity == Some(1), literal(0))
                        }
                        // M14 P3: `onSettled(fn)`, `fn` a function literal in place and nothing
                        // else (not a binding, no second argument). Solid 2.0.4's client build
                        // creates an owner's tracked effect (`trackedEffect(() =>
                        // untrack(fn))`, lazy: `fn` is not called now) or queues a job when
                        // unowned; its server build takes a child id (`getNextChildId`, under
                        // an owner with an id) and never calls `fn` (`solid_equiv`'s
                        // `executes`, "onSettled").
                        SolidPrimitive::OnSettled if primitive.arity == Some(1) => {
                            Primitive::Settled(
                                primitive
                                    .literals
                                    .iter()
                                    .find(|(at, _)| *at == 0)
                                    .map(|(_, function)| *function),
                            )
                        }
                        SolidPrimitive::CreateEffect if primitive.arity == Some(2) => {
                            Primitive::Effect(literal(0), literal(1))
                        }
                        SolidPrimitive::CreateEffect if primitive.arity == Some(1) => {
                            Primitive::ServerEffect(literal(0))
                        }
                        SolidPrimitive::CreateRenderEffect if primitive.arity == Some(2) => {
                            Primitive::RenderEffect(literal(0), literal(1))
                        }
                        _ => Primitive::Completes(false),
                    }
                },
            )),
            None if self.unique_id(call) => Callee::Primitive(Primitive::UniqueId),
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
        // A primitive given a function literal it may run now (a store's derive, a memo's or
        // projection's compute): the flush mode's proofs ([`Oracle::flushing`]) do not follow
        // it, unless its claim names the function ([`Primitive::Memo`], the effects,
        // [`Primitive::Settled`]).
        if let Callee::Primitive(Primitive::Completes(true) | Primitive::Client(true)) = callee
            && self
                .calls
                .primitive(call.node_id())
                .is_some_and(|primitive| !primitive.literals.is_empty())
        {
            self.record.runs_code.insert(call.span.start);
        }
        // `onSettled(fn)`'s registrations, by the call ([`Completion::settled`]).
        if let Callee::Primitive(Primitive::Settled(Some(callback))) = callee {
            self.record.settled.push((callback, call.span));
        }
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
        if let Some((_, Some(context))) = used
            && let Some(Some(function)) = self.stack.last()
        {
            let index = self.record.items[function.index()].len() - 1;
            self.owned.push((*function, index, context));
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

    /// M14 P0: a call of `createContext` imported from `solid-js` (the import binding itself,
    /// read where the oracle vouches for it: [`Hazard::Import`]), whose claim is
    /// [`Primitive::Completes`]: Solid 2.0.4's, in every build, is `Symbol(options &&
    /// options.name || "")` and two writes on a fresh function (development also reads
    /// `arguments.length`): no owner, no memo, no user code. Proven with no spread, at most two
    /// arguments (the default any expression, a step of its own), options absent or a
    /// [`plain_object`] whose `name`, if any, is a literal `Symbol` converts without code (a
    /// string, a template with no substitution, a number, a boolean, `null`), and where F4
    /// answers that the module leaves [`CONTEXT`] intact. `None` for any other call.
    fn context(&mut self, call: &CallExpression<'_>) -> Option<Primitive> {
        let Expression::Identifier(identifier) = call.callee.get_inner_expression() else {
            return None;
        };
        let import = self.imports.get(self.symbol(identifier)?)?;
        if import.imported != "createContext" || &*import.source != "solid-js" {
            return None;
        }
        let named = |value: &Expression<'_>| match value.get_inner_expression() {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => true,
            Expression::TemplateLiteral(template) => template.expressions.is_empty(),
            _ => false,
        };
        let options = match call.arguments.get(1) {
            None => true,
            Some(Argument::ObjectExpression(options)) => {
                plain_object(options)
                    && options.properties.iter().all(|property| match property {
                        ObjectPropertyKind::ObjectProperty(property) => {
                            property.key.static_name().is_none_or(|key| key != "name")
                                || named(&property.value)
                        }
                        _ => false,
                    })
            }
            Some(_) => false,
        };
        let holds =
            options && call.arguments.len() <= 2 && !call.arguments.iter().any(Argument::is_spread);
        if holds && !self.intact(CONTEXT) {
            self.record.unpremised.insert(call.node_id());
            return Some(Primitive::Completes(false));
        }
        Some(Primitive::Completes(holds))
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

    /// Whether the node at `span` is covered by a registration's step ([`Items::registered`]),
    /// once.
    fn covered(&mut self, span: Span) -> bool {
        !self.registered.is_empty() && self.registered.remove(&(span.start, span.end))
    }

    /// Whether `call` is a registration F1-T proves returns in the client build (module
    /// documentation: the global `setTimeout(callback[, delay, …])`,
    /// `setInterval(callback[, delay, …])`, `queueMicrotask(callback)`, or
    /// `Promise.resolve().then(callback)`, where F4 vouches for the timers). Records the nodes
    /// its step covers ([`Items::registered`]); its arguments are steps of their own.
    fn timer(&mut self, call: &CallExpression<'_>) -> bool {
        if call.optional
            || call.arguments.is_empty()
            || call.arguments.iter().any(Argument::is_spread)
            || !call
                .arguments
                .first()
                .and_then(Argument::as_expression)
                .is_some_and(|callback| self.callback(callback))
        {
            return false;
        }
        let global = |walk: &Self, expression: &Expression<'_>, name: &str| {
            matches!(expression.get_inner_expression(), Expression::Identifier(identifier)
                if identifier.name == name && walk.symbol(identifier).is_none())
        };
        let callee = call.callee.get_inner_expression();
        let covered: Vec<Span> = if global(self, callee, "queueMicrotask") {
            if call.arguments.len() != 1 {
                return false;
            }
            vec![callee.span()]
        } else if global(self, callee, "setTimeout") || global(self, callee, "setInterval") {
            let delay = call.arguments.get(1).and_then(Argument::as_expression);
            if delay.is_some_and(|delay| {
                !matches!(delay.get_inner_expression(), Expression::NumericLiteral(_))
            }) {
                return false;
            }
            vec![callee.span()]
        } else {
            // `Promise.resolve().then(callback)`.
            let Expression::StaticMemberExpression(then) = callee else {
                return false;
            };
            let Expression::CallExpression(resolved) = then.object.get_inner_expression() else {
                return false;
            };
            let Expression::StaticMemberExpression(resolve) =
                resolved.callee.get_inner_expression()
            else {
                return false;
            };
            if then.optional
                || then.property.name != "then"
                || call.arguments.len() != 1
                || resolved.optional
                || !resolved.arguments.is_empty()
                || resolve.optional
                || resolve.property.name != "resolve"
                || !global(self, &resolve.object, "Promise")
            {
                return false;
            }
            vec![
                then.span,
                resolved.span,
                resolve.span,
                resolve.object.get_inner_expression().span(),
            ]
        };
        if !self.intact(&[Builtin::Timer]) {
            return false;
        }
        self.registered
            .extend(covered.into_iter().map(|span| (span.start, span.end)));
        true
    }

    /// A timer's callback F1-T accepts ([`Items::timer`]): a function or arrow literal, or a
    /// binding holding a function of the module (a plain one: one declaration, never written)
    /// that is a function declaration, a `let` or a `const` (its read is a step of its own,
    /// in its temporal dead zone until declared), never a `var` (`undefined` before its
    /// declarator ran: a callback that is no function throws, in Node and in browsers' and
    /// jsdom's `queueMicrotask` alike).
    fn callback(&self, callback: &Expression<'_>) -> bool {
        match callback.get_inner_expression() {
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => true,
            Expression::Identifier(identifier) => self.symbol(identifier).is_some_and(|symbol| {
                let flags = self.scoping.symbol_flags(symbol);
                self.calls.bound(symbol).is_some()
                    && !flags.is_ambient()
                    && (flags.contains(SymbolFlags::Function)
                        || flags.intersects(
                            SymbolFlags::BlockScopedVariable | SymbolFlags::ConstVariable,
                        ))
            }),
            _ => false,
        }
    }

    /// M14 P1: a call of `useContext` imported from `solid-js` (the import binding itself,
    /// under the host's proof of Solid's identity), whose claim is [`Primitive::Owned`], with
    /// the context it reads. Solid 2.0.4's `getContext` (client, server, development alike,
    /// development's `checkForeignCopy` only without an owner) reads `C.id` and the owner's
    /// value under it, else `C.defaultValue`: it throws `ContextNotFoundError` where both are
    /// `undefined`, `NoOwnerError` without an owner (development, server), and nothing else.
    /// Proven for one argument, a read of a module `const` (not exported) initialized with
    /// `createContext(d[, o])` of `solid-js`, `d` a literal never `undefined` (a provider given
    /// `undefined` stores the default), every reference of which is such an argument or a
    /// component tag's name (a provider: Solid reads `props.value` and writes the owner's
    /// context, never `C`), so no code reaches `C` to write `defaultValue` or define a getter
    /// for it ([`Items::close_contexts`]); where F4 leaves [`USES`] intact. The closed-world
    /// check counts resolved references and unresolved ones spelling `C`'s name only: a direct
    /// `eval` (or an alias of it) reaches `C` by a name in a string, and the check relies on
    /// `eval` making the whole module unproven (no claim of this module stands there). `None`
    /// for any other call.
    fn use_context(&mut self, call: &CallExpression<'_>) -> Option<(Primitive, Option<SymbolId>)> {
        let Expression::Identifier(callee) = call.callee.get_inner_expression() else {
            return None;
        };
        let import = self.imports.get(self.symbol(callee)?)?;
        if import.is_namespace()
            || import.imported != "useContext"
            || &*import.source != SolidPackage::SolidJs.specifier()
        {
            return None;
        }
        let refused = Some((Primitive::Owned(false), None));
        let context = match call.arguments.as_slice() {
            [Argument::Identifier(read)] if !call.optional => {
                if let Some(reference) = read.reference_id.get() {
                    self.context_reads.insert(reference);
                }
                self.symbol(read)
            }
            _ => None,
        };
        let Some(context) = context else {
            return refused;
        };
        if !self.calls.solid_js() || !self.intact(USES) {
            return refused;
        }
        Some((Primitive::Owned(true), Some(context)))
    }

    /// Whether `call` is `getOwner()` of `solid-js` (the import binding itself, no argument,
    /// not optional) where the host proves `solid-js` Solid 2.0.4's: every build's returns the
    /// owner running (`context`) and runs nothing else, so it completes (review 3 of lane B,
    /// F3: `runWithOwner(getOwner(), fn)` in a compute function).
    fn get_owner(&self, call: &CallExpression<'_>) -> bool {
        let Expression::Identifier(callee) = call.callee.get_inner_expression() else {
            return false;
        };
        let Some(import) = self
            .symbol(callee)
            .and_then(|symbol| self.imports.get(symbol))
        else {
            return false;
        };
        !call.optional
            && call.arguments.is_empty()
            && !import.is_namespace()
            && import.imported == "getOwner"
            && &*import.source == SolidPackage::SolidJs.specifier()
            && self.calls.solid_js()
    }

    /// Whether `init` is `createContext(d[, o])` of `solid-js` (the import binding itself), no
    /// spread, `d` a literal whose value is never `undefined` (`null`, a boolean, a number, a
    /// string, a bigint, a regular expression, a template, an object or array literal, a
    /// function or class), parentheses and type assertions aside (M14 P1).
    fn defaulted_context(&self, init: &Expression<'_>) -> bool {
        let Some(call) = self.context_call(init) else {
            return false;
        };
        call.arguments
            .first()
            .and_then(Argument::as_expression)
            .is_some_and(|default| {
                matches!(
                    default.get_inner_expression(),
                    Expression::NullLiteral(_)
                        | Expression::BooleanLiteral(_)
                        | Expression::NumericLiteral(_)
                        | Expression::StringLiteral(_)
                        | Expression::BigIntLiteral(_)
                        | Expression::RegExpLiteral(_)
                        | Expression::TemplateLiteral(_)
                        | Expression::ObjectExpression(_)
                        | Expression::ArrayExpression(_)
                        | Expression::ArrowFunctionExpression(_)
                        | Expression::FunctionExpression(_)
                        | Expression::ClassExpression(_)
                )
            })
    }

    /// `init`, parentheses and type assertions aside, as `createContext(…)` of `solid-js` (the
    /// import binding itself, under the host's proof of Solid's identity), not optional, at
    /// most two arguments, no spread (M14 P0's shape: whether it completes is P0's question).
    fn context_call<'b>(&self, init: &'b Expression<'b>) -> Option<&'b CallExpression<'b>> {
        let Expression::CallExpression(call) = init.get_inner_expression() else {
            return None;
        };
        let Expression::Identifier(callee) = call.callee.get_inner_expression() else {
            return None;
        };
        let import = self
            .symbol(callee)
            .and_then(|symbol| self.imports.get(symbol))?;
        (!import.is_namespace()
            && import.imported == "createContext"
            && &*import.source == SolidPackage::SolidJs.specifier()
            && self.calls.solid_js()
            && !call.optional
            && call.arguments.len() <= 2
            && !call.arguments.iter().any(Argument::is_spread))
        .then_some(&**call)
    }

    /// M14 K-Provider: the context `element` is a tag of, where its shape is a provider's: a
    /// plain tag name resolving to a `const` of the module's top level (whether it holds a
    /// closed context, [`Items::provider_contexts`], is [`Items::close_providers`]' question),
    /// not one of Solid's own components nor a binding of a module function; no spread; at
    /// most one attribute, `value` (a provider reads no other prop but `children`; a
    /// `children` attribute is a second source of the key). `None` otherwise.
    fn provider(&self, element: &JSXElement<'_>) -> Option<SymbolId> {
        let opening = &element.opening_element;
        let JSXElementName::IdentifierReference(name) = &opening.name else {
            return None;
        };
        let symbol = self.symbol(name)?;
        if self.scoping.symbol_scope_id(symbol) != self.scoping.root_scope_id()
            || !self
                .scoping
                .symbol_flags(symbol)
                .contains(SymbolFlags::ConstVariable)
            || self.calls.bound(symbol).is_some()
            || self.calls.component(element.node_id()).is_some()
        {
            return None;
        }
        let mut value = false;
        for attribute in &opening.attributes {
            let JSXAttributeItem::Attribute(attribute) = attribute else {
                return None;
            };
            match &attribute.name {
                JSXAttributeName::Identifier(name) if name.name == "value" && !value => {
                    value = true;
                }
                _ => return None,
            }
        }
        Some(symbol)
    }

    /// M14 K-Provider: what reading a provider tag's children value runs ([`Provider::reads`]).
    fn provider_reads(&self, element: &JSXElement<'_>) -> Vec<Part> {
        let kept: Vec<&JSXChild<'_>> = element
            .children
            .iter()
            .filter(|child| component_child_kept(child))
            .collect();
        let mut out = Vec::new();
        let alone = kept.len() == 1;
        for child in kept {
            match child {
                JSXChild::Text(_) => out.push(Part::Inert),
                JSXChild::Element(element) => out.push(self.element_read(element)),
                JSXChild::Fragment(fragment) => self.fragment_reads(fragment, &mut out),
                JSXChild::ExpressionContainer(container) => {
                    match container.expression.as_expression() {
                        Some(expression) if alone => self.reads(expression, &mut out),
                        _ => out.push(Part::Opaque),
                    }
                }
                JSXChild::Spread(_) => out.push(Part::Opaque),
            }
        }
        out
    }

    /// M14 K-Provider: records the provider tag `element` of `context`
    /// ([`Completion::provider`]): its children are getters (the provider reads them in its
    /// inner memo, never at its tag) woken as a W-a tag's are once a read of its value is
    /// proven (`executes`' consumed fact), and its tag a step that completes where F4 vouches
    /// for what the provider relies on: `createComponent` ([`RENDERS`]), `createMemo`, and, at
    /// the read, `setContext`'s spread of the owner's context (`Object.prototype`) and
    /// `Symbol`. A step of the flush mode's that may throw ([`Completion::runs_code`]): the
    /// read may run the children at the first flush.
    fn provider_tag(&mut self, element: &JSXElement<'_>, context: SymbolId) {
        let opening = &element.opening_element;
        let vouched = self.intact(RENDERS)
            && self.intact(premise(SolidPrimitive::CreateMemo, false))
            && self.intact(&[Builtin::ObjectProto, Builtin::Symbol]);
        let Some(Some(holder)) = self.stack.last().copied() else {
            self.always(element.span, Kind::Jsx);
            return;
        };
        if !vouched {
            self.always(element.span, Kind::Jsx);
            return;
        }
        let tag = opening.name.span().start;
        let recorded = self.record.getters.len();
        let mut kept = element
            .children
            .iter()
            .filter(|child| component_child_kept(child));
        match (kept.next(), kept.next()) {
            (None, _) => {}
            (Some(child), None) => {
                let getter = match child {
                    JSXChild::Element(_) | JSXChild::Fragment(_) => true,
                    JSXChild::ExpressionContainer(container) => self.dynamic(container),
                    JSXChild::Text(_) | JSXChild::Spread(_) => false,
                };
                if getter {
                    self.record.getters.push(child.span());
                }
            }
            (Some(_), Some(_)) => {
                for child in &element.children {
                    self.record.getters.push(child.span());
                }
            }
        }
        let own = self.record.getters[recorded..].to_vec();
        if !own.is_empty() {
            self.record.tag_getters.insert(tag, own);
        }
        self.wake(element);
        // A function literal, the only child: a value the read calls (`flatten`), its
        // container excused with the tag.
        let mut kept = element
            .children
            .iter()
            .filter(|child| component_child_kept(child));
        if let (Some(JSXChild::ExpressionContainer(container)), None) = (kept.next(), kept.next())
            && matches!(
                container.expression.as_expression(),
                Some(Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_))
            )
        {
            self.record
                .wakes
                .entry(tag)
                .or_default()
                .push(container.span);
        }
        let end = element
            .closing_element
            .as_ref()
            .map_or(element.span.end, |closing| closing.span.start);
        let children = Span::new(opening.span.end, end.max(opening.span.end));
        let reads = self.provider_reads(element);
        self.record.providers.insert(
            tag,
            Provider {
                holder,
                children,
                reads,
                nested: Vec::new(),
            },
        );
        self.push(
            element.span,
            Hazard::Call(Callee::Primitive(Primitive::Completes(true))),
        );
        self.record.runs_code.insert(element.span.start);
        let index = self.record.items[holder.index()].len() - 1;
        self.provider_items.push((holder, index, context, tag));
    }

    /// M14 K-Provider: withdraws [`Items::provider_tag`]'s claims where the context is not
    /// closed: a module `const` (not exported) initialized with `createContext(…)` of
    /// `solid-js`, every resolved reference of which is a `useContext` argument or a component
    /// tag's name ([`Items::context_reads`]), and no unresolved reference spelling its name
    /// (TypeScript's `import D = C`): no code but Solid's reaches the function (a write of
    /// its component binding, `Symbol.for("solid.component-binding")`, or of `id` would
    /// change what the tag runs). A withdrawn tag is [`Hazard::Always`] and its parts
    /// [`Part::Opaque`]. Then the nested getters of each standing provider. Once, after the
    /// walk.
    fn close_providers(&mut self) {
        for (function, index, context, tag) in std::mem::take(&mut self.provider_items) {
            solid_kernel::work::tick();
            let closed = self.provider_contexts.contains(&context)
                && !self
                    .scoping
                    .root_unresolved_references()
                    .contains_key(self.scoping.symbol_name(context))
                && self
                    .scoping
                    .get_resolved_reference_ids(context)
                    .iter()
                    .all(|reference| self.context_reads.contains(reference));
            if !closed {
                self.record.items[function.index()][index].hazard = Hazard::Always(Kind::Jsx);
                self.record.providers.remove(&tag);
                self.record.wakes.remove(&tag);
            }
        }
        let recorded: FxHashSet<u32> = self.record.providers.keys().copied().collect();
        if recorded.is_empty() {
            for values in self.record.values.values_mut() {
                for value in values {
                    for part in &mut value.reads {
                        if matches!(part, Part::Provider { .. }) {
                            *part = Part::Opaque;
                        }
                    }
                }
            }
            return;
        }
        let mut tags: Vec<(u32, Vec<Span>)> = self
            .record
            .tag_getters
            .iter()
            .map(|(tag, getters)| (*tag, getters.clone()))
            .collect();
        tags.sort_by_key(|(tag, _)| *tag);
        let standing = |part: &mut Part| {
            if let Part::Provider { tag } = part
                && !recorded.contains(tag)
            {
                *part = Part::Opaque;
            }
        };
        for provider in self.record.providers.values_mut() {
            solid_kernel::work::tick();
            let region = provider.children;
            let from = tags.partition_point(|(tag, _)| *tag < region.start);
            let nested: Vec<Span> = tags[from..]
                .iter()
                .take_while(|(tag, _)| *tag < region.end)
                .flat_map(|(_, getters)| getters.iter().copied())
                .collect();
            provider.nested = outermost(nested);
            provider.reads.iter_mut().for_each(standing);
        }
        for values in self.record.values.values_mut() {
            for value in values {
                value.reads.iter_mut().for_each(standing);
            }
        }
    }

    /// M14 K-Provider and P1: for each tag among a provider's children, the provider's
    /// holder. The provider's inner memo gives the tag an owner. Another component between
    /// them may read its children under a different owner. Scan in source order so sibling
    /// tags do not each search the entire prefix for an enclosing tag.
    fn provided_sites(&self) -> FxHashMap<u32, FnId> {
        let mut provided = FxHashMap::default();
        if self.record.providers.is_empty() {
            return provided;
        }
        let mut enclosing: Vec<(Span, Span, u32)> = Vec::new();
        for &(element, children, tag) in &self.component_elements {
            solid_kernel::work::tick();
            while enclosing
                .last()
                .is_some_and(|(outer, _, _)| outer.end <= tag)
            {
                enclosing.pop();
            }
            if let Some(&(_, region, parent)) = enclosing.last()
                && region.start <= tag
                && tag < region.end
                && let Some(provider) = self.record.providers.get(&parent)
            {
                provided.insert(tag, provider.holder);
            }
            enclosing.push((element, children, tag));
        }
        provided
    }

    /// Withdraws [`Items::use_context`]'s claim where the context read is not a closed
    /// context with a default ([`Items::contexts`], every reference counted in
    /// [`Items::context_reads`]); then, where a claim stands, records the sites a chain keeps
    /// an owner through ([`Completion::owner_hops`]). Once, after the walk.
    fn close_contexts(&mut self, calls: &Calls) {
        for (function, index, context) in std::mem::take(&mut self.owned) {
            solid_kernel::work::tick();
            // An unresolved reference spelling its name may read it (TypeScript's `import D =
            // C` compiles to `var D = C`, its `C` left unresolved).
            let closed = self.contexts.contains(&context)
                && !self
                    .scoping
                    .root_unresolved_references()
                    .contains_key(self.scoping.symbol_name(context))
                && self
                    .scoping
                    .get_resolved_reference_ids(context)
                    .iter()
                    .all(|reference| self.context_reads.contains(reference));
            if !closed {
                self.record.items[function.index()][index].hazard =
                    Hazard::Call(Callee::Primitive(Primitive::Owned(false)));
            }
        }
        let claimed = self.record.items.iter().flatten().any(|item| {
            matches!(
                item.hazard,
                Hazard::Call(Callee::Primitive(Primitive::Owned(true)))
            )
        });
        if !claimed {
            return;
        }
        let provided = self.provided_sites();
        for function in calls.ids() {
            for site in calls.sites_from(function) {
                solid_kernel::work::tick();
                let makes = match site.kind {
                    SiteKind::Callback(Role::Compute) => true,
                    // M14 K-Provider: under the provider's inner memo, an owner in every build.
                    SiteKind::Callback(Role::Render)
                        if provided.get(&site.span.start) == Some(&site.from) =>
                    {
                        true
                    }
                    SiteKind::Callback(Role::Render) if !site.props => false,
                    SiteKind::Call => false,
                    _ => continue,
                };
                self.record
                    .owner_hops
                    .insert((site.from, site.span.start, site.to), makes);
            }
        }
    }

    /// Records the registration `call` ([`Items::timer`] holds) and its callback, a function of
    /// the module ([`Completion::registrations`]).
    fn registration(&mut self, call: &CallExpression<'_>) {
        let Some(callback) = call.arguments.first().and_then(Argument::as_expression) else {
            return;
        };
        let callback = match callback.get_inner_expression() {
            Expression::ArrowFunctionExpression(arrow) => self.calls.function(arrow.node_id()),
            Expression::FunctionExpression(function) => self.calls.function(function.node_id()),
            Expression::Identifier(identifier) => self
                .symbol(identifier)
                .and_then(|symbol| self.calls.bound(symbol)),
            _ => None,
        };
        let Some(callback) = callback else {
            return;
        };
        let callee = call.callee.get_inner_expression();
        let kind = match callee {
            Expression::Identifier(identifier) if identifier.name == "setTimeout" => {
                Scheduler::Timeout
            }
            Expression::Identifier(identifier) if identifier.name == "setInterval" => {
                Scheduler::Interval
            }
            Expression::Identifier(_) => Scheduler::Microtask,
            _ => Scheduler::Reaction,
        };
        // A delay past 2^31 - 1 ms wraps in its conversion to a 32-bit integer (`1e10` waits
        // some 16 days): the page may be gone by then.
        let fires = call
            .arguments
            .get(1)
            .and_then(Argument::as_expression)
            .is_none_or(|delay| {
                matches!(delay.get_inner_expression(), Expression::NumericLiteral(delay)
                    if delay.value <= 2_147_483_647.0)
            });
        self.record.registrations.push(Registration {
            callback,
            call: call.span,
            kind,
            arguments: call.arguments.len(),
            fires,
        });
    }

    fn element(&mut self, element: &JSXElement<'_>) {
        self.template(element);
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
        let mut provided = None;
        let component = matches!(
            &opening.name,
            JSXElementName::IdentifierReference(_)
                | JSXElementName::MemberExpression(_)
                | JSXElementName::ThisExpression(_)
        );
        if component {
            let end = element
                .closing_element
                .as_ref()
                .map_or(element.span.end, |closing| closing.span.start);
            self.component_elements.push((
                element.span,
                Span::new(opening.span.end, end.max(opening.span.end)),
                opening.name.span().start,
            ));
        }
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
                // A returned list can create throwing rows when the renderer reads it at
                // the first flush, before a queued effect's apply half.
                self.push(
                    element.span,
                    Hazard::Call(Callee::Primitive(Primitive::Completes(true))),
                );
                self.record.runs_code.insert(element.span.start);
                rows = true;
            }
            // M14 K-Provider: a tag of a context of the module's.
            if !local {
                provided = self.provider(element);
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
            // K-For: a `<For>` whose rows are proven completes at its tag; K-Provider: a
            // provider's tag completes where it is vouched for.
            if let Some(context) = provided {
                self.provider_tag(element, context);
            } else if !rows {
                match &opening.name {
                    JSXElementName::IdentifierReference(name) => {
                        match self.component(element, name) {
                            Some(component) => self.tag(element, component),
                            None => self.always(element.span, Kind::Jsx),
                        }
                    }
                    _ => self.always(element.span, Kind::Jsx),
                }
            }
            // The tag is read before the props (a binding in its temporal dead zone throws);
            // a member tag may run a getter.
            match &opening.name {
                JSXElementName::IdentifierReference(name) => {
                    self.record.ends.insert(name.span.start, element.span.end);
                    self.record
                        .outputs
                        .tags
                        .insert(name.span.start, element.span.start);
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
                        self.insert(container);
                    }
                }
                JSXChild::Spread(spread) => self.always(spread.span, Kind::Jsx),
                JSXChild::Text(_) | JSXChild::Element(_) | JSXChild::Fragment(_) => {}
            }
        }
    }

    /// Fact M6, piece P3a: the function of the module the component tag `name` of `element`
    /// renders, when the tag's step is [`Hazard::Component`]'s, proven where the function's
    /// body is (Solid 2.0.4's `createComponent` calls it at once in every build and mode:
    /// `untrack(() => Comp(props || {}))` in the client's, `Comp(props || {})` on the server,
    /// development's under an owner of its own, `Object.assign`ing a marker to it first). Here:
    /// the host attests an output whose tags compile to `createComponent`
    /// ([`Completion::of`]'s `components`) and Solid's JSX transform
    /// ([`crate::calls::Calls::solid_jsx`]); the tag names a plain binding, never written,
    /// holding a function that does not escape (every use is a call or this module's tag: no
    /// importer, no alias, no `Object.freeze` sees it), neither `async`, a generator nor in a
    /// derived class's constructor; no spread among the props or children (the props object
    /// is then a literal whose getters nothing evaluates: the function is props-blind,
    /// [`Completion::blind`], decided once the walk ends); F4 vouches for what
    /// `createComponent` relies on ([`RENDERS`]). The props' eager values are steps of their
    /// own, before the tag's.
    fn component(&self, element: &JSXElement<'_>, name: &IdentifierReference<'_>) -> Option<FnId> {
        if !self.components || !self.calls.solid_jsx() || element.span.is_empty() {
            return None;
        }
        let opening = &element.opening_element;
        if opening
            .attributes
            .iter()
            .any(|attribute| matches!(attribute, JSXAttributeItem::SpreadAttribute(_)))
            || element
                .children
                .iter()
                .any(|child| matches!(child, JSXChild::Spread(_)))
        {
            return None;
        }
        let function = self.calls.bound(self.symbol(name)?)?;
        let info = self.calls.get(function);
        if info.kind != FunctionKind::Function
            || info.deferred
            || info.derived
            || info.escape.is_some()
        {
            return None;
        }
        self.intact(RENDERS).then_some(function)
    }

    /// Records `element`, a tag rendering `component` ([`Items::component`]), as a
    /// [`Hazard::Component`] step, with the props it passes ([`Tag`], fact M6, P3b).
    fn tag(&mut self, element: &JSXElement<'_>, component: FnId) {
        let Some(Some(holder)) = self.stack.last().copied() else {
            return;
        };
        let mut props = Vec::new();
        let mut proto = false;
        for attribute in &element.opening_element.attributes {
            solid_kernel::work::tick();
            let JSXAttributeItem::Attribute(attribute) = attribute else {
                continue;
            };
            // A namespaced name (`a:b`) is a key no static read names.
            match &attribute.name {
                JSXAttributeName::Identifier(name) if name.name == "__proto__" => proto = true,
                JSXAttributeName::Identifier(name) => {
                    let steps = match &attribute.value {
                        None | Some(JSXAttributeValue::StringLiteral(_)) => None,
                        Some(_) => Some(attribute.span),
                    };
                    props.push((CompactStr::from(name.name.as_str()), steps));
                }
                JSXAttributeName::NamespacedName(_) => {}
            }
        }
        let index = self.record.tags.len() as u32;
        self.record.tags.push(Tag {
            component,
            holder,
            props,
            children: element.children.iter().any(component_child_kept),
            proto,
        });
        self.push(element.span, Hazard::Component(component, index));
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
    fn consumed(&mut self, statement: Span, expression: bool, value: &Expression<'_>) {
        let Some(Some(function)) = self.stack.last().copied() else {
            return;
        };
        if function == FnId::MODULE {
            return;
        }
        if !self.inert_value(value) {
            self.record.read_runs.insert(function);
        }
        if self.finalizing == Some(function) {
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

    /// Fact F1-S: whether reading `value` the way Solid 2.0.4's `flatten` does runs no code
    /// of the module's and throws nothing ([`Completion::read_runs_code`]): a literal, a
    /// template without substitutions, a native element (its own content is a step of its
    /// own), an array without spreads, a fragment of text, native elements and empty
    /// containers, a conditional of two such, `a && b` with `b` such (a falsy value is never a
    /// function), a sequence ending in one. Not a function, a binding, a call, a component.
    fn inert_value(&self, value: &Expression<'_>) -> bool {
        solid_kernel::work::tick();
        match value.get_inner_expression() {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_) => true,
            Expression::TemplateLiteral(template) => template.expressions.is_empty(),
            Expression::Identifier(identifier) => {
                identifier.name == "undefined" && self.symbol(identifier).is_none()
            }
            Expression::JSXElement(element) => self.element_read(element) == Part::Inert,
            Expression::JSXFragment(fragment) => self.inert_fragment(fragment),
            Expression::ArrayExpression(array) => {
                array.elements.iter().all(|element| match element {
                    ArrayExpressionElement::SpreadElement(_) => false,
                    ArrayExpressionElement::Elision(_) => true,
                    element => element
                        .as_expression()
                        .is_some_and(|element| self.inert_value(element)),
                })
            }
            Expression::ConditionalExpression(conditional) => {
                self.inert_value(&conditional.consequent)
                    && self.inert_value(&conditional.alternate)
            }
            Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
                self.inert_value(&logical.right)
            }
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .last()
                .is_some_and(|last| self.inert_value(last)),
            _ => false,
        }
    }

    /// [`Items::inert_value`] of a fragment.
    fn inert_fragment(&self, fragment: &JSXFragment<'_>) -> bool {
        fragment.children.iter().all(|child| match child {
            JSXChild::Text(_) => true,
            JSXChild::Element(element) => self.element_read(element) == Part::Inert,
            JSXChild::Fragment(inner) => self.inert_fragment(inner),
            JSXChild::ExpressionContainer(container) => {
                matches!(container.expression, JSXExpression::EmptyExpression(_))
            }
            JSXChild::Spread(_) => false,
        })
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
                // Withdrawn after the walk where it is not a closed context's
                // (`Items::close_providers`).
                None if self.provider(element).is_some() => Part::Provider {
                    tag: name.span.start,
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
        self.assigned(assignment);
        // A compound or logical assignment reads its target before the right-hand side runs.
        if assignment.operator != AssignmentOperator::Assign {
            match &assignment.left {
                AssignmentTarget::AssignmentTargetIdentifier(identifier) => self.read(identifier),
                target => {
                    self.always(target.span(), Kind::Getter);
                    if let Some(member) = target.as_member_expression() {
                        // A compound's read hands the value to its operator; a logical's tests it.
                        let step = if assignment.operator.is_logical() {
                            StoreStep::Read
                        } else {
                            StoreStep::Converted
                        };
                        self.store_step(member, step);
                    }
                }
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
            if assignment.operator == AssignmentOperator::Assign
                && let Some(member) = assignment.left.as_member_expression()
                && let Some(proven) = self.store_write(member, false)
            {
                self.push(assignment.span, Hazard::StoreWrite(proven));
            } else {
                if assignment.operator == AssignmentOperator::Assign
                    && let Some(member) = assignment.left.as_member_expression()
                {
                    self.deep_store_write(member, assignment.span);
                }
                self.always(assignment.span, Kind::Setter);
                if let Some(member) = assignment.left.as_member_expression() {
                    let step = if assignment.operator.is_logical() {
                        StoreStep::Read
                    } else {
                        StoreStep::Compound {
                            operator: assignment.operator,
                            rhs: Literal::of(&assignment.right),
                        }
                    };
                    self.store_step(member, step);
                }
            }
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
        if self.store_deleted.contains(&span.start) {
            return;
        }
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
                    ) && !matches!(substitution.get_inner_expression(),
                        Expression::CallExpression(call) if self.unique_id(call))
                    {
                        self.discharge(None, substitution);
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
                ) && self.counted != Some(binary.span)
                {
                    self.discharge(Some(binary), expression);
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
                let store = match unary.argument.get_inner_expression() {
                    Expression::StaticMemberExpression(_)
                    | Expression::ComputedMemberExpression(_)
                        if unary.operator == UnaryOperator::Delete =>
                    {
                        unary
                            .argument
                            .get_inner_expression()
                            .as_member_expression()
                            .and_then(|member| self.store_write(member, true))
                    }
                    _ => None,
                };
                if let Some(proven) = store {
                    self.store_deleted
                        .insert(unary.argument.get_inner_expression().span().start);
                    self.push(unary.span, Hazard::StoreWrite(proven));
                } else if !matches!(
                    unary.operator,
                    UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void
                ) && !negated_literal(unary)
                {
                    self.always(unary.span, Kind::Conversion);
                }
            }
            Expression::CallExpression(call) => {
                self.callee(&call.callee);
                self.store_created(call);
                self.root_call(call);
                self.call(call);
            }
            Expression::StaticMemberExpression(member) => {
                self.member(member);
                self.store_read(expression);
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => {
                    self.callee(&call.callee);
                    self.call(call);
                }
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
                self.callee(&new.callee);
                let root = self.root(&new.callee);
                self.push_rooted(new.span, Hazard::Always(Kind::New), root);
            }
            Expression::TaggedTemplateExpression(tagged) => {
                self.callee(&tagged.tag);
                let root = self.root(&tagged.tag);
                self.push_rooted(tagged.span, Hazard::Always(Kind::TaggedTemplate), root);
            }
            Expression::AwaitExpression(expression) => self.always(expression.span, Kind::Thenable),
            Expression::YieldExpression(expression) => self.always(expression.span, Kind::Suspends),
            Expression::ImportExpression(expression) => {
                self.walk.imports = true;
                self.always(expression.span, Kind::Import);
            }
            Expression::ClassExpression(class) => self.always(class.span, Kind::Class),
            // A counted loop's update runs after its body's first iteration ([`counted`]).
            Expression::UpdateExpression(update) if self.counted_update == Some(update.span) => {}
            Expression::UpdateExpression(update) => {
                self.always(update.span, Kind::Write);
                if let Some(member) = update.argument.as_member_expression() {
                    self.store_step(member, StoreStep::Converted);
                }
            }
            Expression::ComputedMemberExpression(member) => {
                self.computed(member.span, expression);
                self.store_read(expression);
            }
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
        // M14 P1: a tag's name reads a context closed ([`Items::use_context`]).
        let closing = element
            .closing_element
            .as_ref()
            .map(|closing| &closing.name);
        for name in std::iter::once(&element.opening_element.name).chain(closing) {
            if let JSXElementName::IdentifierReference(name) = name
                && let Some(reference) = name.reference_id.get()
            {
                self.context_reads.insert(reference);
            }
        }
        self.record.outputs.jsx.push(element.span);
        self.element(element);
        let raw = self.entered(element);
        self.nested_code += 1;
        walk::walk_jsx_element(self, element);
        self.nested_code -= 1;
        self.left(raw);
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.record.outputs.jsx.push(fragment.span);
        self.defer_children(&fragment.children);
        self.nested_code += 1;
        walk::walk_jsx_fragment(self, fragment);
        self.nested_code -= 1;
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
        self.store_member(member);
        walk::walk_member_expression(self, member);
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
        self.dormant_store_use(identifier);
        if self.tag_names.contains(&identifier.span.start)
            && let Some(symbol) = self.symbol(identifier)
        {
            *self.tag_uses.entry(symbol).or_default() += 1;
        }
        if identifier.name == "arguments" && self.symbol(identifier).is_none() {
            self.arguments.push(identifier.span.start);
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
        if function.declare || function.body.is_none() {
            self.record.erased.push(function.span);
        }
        self.enter(
            function.node_id(),
            function.scope_id.get(),
            function.r#async,
            function.generator,
        );
        self.shape(&function.params);
        let outer = self.parameters.take();
        let exporting = std::mem::take(&mut self.exporting);
        walk::walk_function(self, function, flags);
        self.exporting = exporting;
        self.parameters = outer;
        self.leave();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.enter(arrow.node_id(), arrow.scope_id.get(), arrow.r#async, false);
        self.shape(&arrow.params);
        if let Some(body) = arrow.get_expression() {
            self.returned(Some(body));
            self.consumed(body.span(), true, body);
            // An expression body is what the arrow completes with.
            let bits = self.yielded(body);
            self.yield_bits(bits);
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
        if class.declare {
            self.record.erased.push(class.span);
        }
        self.always(class.span, Kind::Class);
        if let Some(id) = &class.id
            && let Some(symbol) = id.symbol_id.get()
        {
            self.record.declared.insert(symbol, class.span.end);
        }
        self.nested_code += 1;
        walk::walk_class(self, class);
        self.nested_code -= 1;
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
        if program.source_type.is_typescript_definition() {
            self.record.erased.push(program.span);
        }
        self.directly(&program.body);
        walk::walk_program(self, program);
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        self.directly(&body.statements);
        walk::walk_function_body(self, body);
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.declare {
            self.record.erased.push(declaration.span);
        }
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
            // A `createSignal`'s options held in a `const` read once, not exported.
            if !self.exporting
                && matches!(init.get_inner_expression(),
                    Expression::ObjectExpression(options) if signal_options(options))
                && self.scoping.get_resolved_reference_ids(symbol).len() == 1
            {
                self.signal_option_consts.insert(symbol);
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
            // M14 P1: a module context with a default, not exported.
            if !self.exporting
                && self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id()
                && self.defaulted_context(init)
            {
                self.contexts.insert(symbol);
            }
            // M14 K-Provider: a module context, any default, not exported.
            if !self.exporting
                && self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id()
                && self.context_call(init).is_some()
            {
                self.provider_contexts.insert(symbol);
            }
        }
        self.declared(declarator);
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
        // A component's first parameter (fact M6, P3b): its getters, read at entry.
        if let Some((node, keys)) = self.pattern.take() {
            if node == pattern.node_id() {
                self.record.reads.insert((span.start, span.end), keys);
            } else {
                self.pattern = Some((node, keys));
            }
        }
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

    fn visit_try_statement(&mut self, statement: &TryStatement<'a>) {
        let outer = self.finalizing;
        if statement.finalizer.is_some() {
            // A completed return expression need not be the value handed to the renderer.
            self.finalizing = self.stack.last().copied().flatten();
        }
        walk::walk_try_statement(self, statement);
        self.finalizing = outer;
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        self.push(statement.span, Hazard::Exit(Kind::Leaves));
        self.returned(statement.argument.as_ref());
        if let Some(argument) = &statement.argument {
            self.consumed(statement.span, false, argument);
        }
        let bits = statement
            .argument
            .as_ref()
            .map_or(0, |argument| self.yielded(argument));
        self.yield_bits(bits);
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
        match self.entered_for(statement) {
            Some(counted) => {
                let update = statement.update.as_ref().map(GetSpan::span);
                let outer = std::mem::replace(&mut self.counted, counted);
                let outer_update = std::mem::replace(
                    &mut self.counted_update,
                    counted.and(
                        statement
                            .update
                            .as_ref()
                            .map(|update| update.without_parentheses().span()),
                    ),
                );
                self.entered_loop(update, |walk| walk::walk_for_statement(walk, statement));
                self.counted = outer;
                self.counted_update = outer_update;
            }
            None => self.region(statement.span, |walk| {
                walk::walk_for_statement(walk, statement)
            }),
        }
    }

    fn visit_for_in_statement(&mut self, statement: &ForInStatement<'a>) {
        self.head(&statement.left);
        self.always(statement.span, Kind::Control);
        self.region(statement.span, |walk| {
            walk::walk_for_in_statement(walk, statement)
        });
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        self.head(&statement.left);
        self.always(statement.span, Kind::Control);
        if self.entered_for_of(statement) {
            self.entered_loop(None, |walk| walk::walk_for_of_statement(walk, statement));
        } else {
            self.region(statement.span, |walk| {
                walk::walk_for_of_statement(walk, statement)
            });
        }
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.always(statement.span, Kind::Control);
        if truthy(&statement.test) {
            self.entered_loop(None, |walk| walk::walk_while_statement(walk, statement));
        } else {
            self.region(statement.span, |walk| {
                walk::walk_while_statement(walk, statement)
            });
        }
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        self.always(statement.span, Kind::Control);
        // The body runs once whatever the test; the test only where the body completes
        // normally or continues.
        self.entered_loop(Some(statement.test.span()), |walk| {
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
        if declaration.declare {
            self.record.erased.push(declaration.span);
        }
        self.always(declaration.span, Kind::Unlisted);
        walk::walk_ts_enum_declaration(self, declaration);
    }

    fn visit_ts_namespace_declaration(&mut self, declaration: &TSNamespaceDeclaration<'a>) {
        if declaration.declare {
            self.record.erased.push(declaration.span);
        } else {
            self.always(declaration.span, Kind::Unlisted);
        }
        walk::walk_ts_namespace_declaration(self, declaration);
    }

    // An ambient module and `declare global` are erased whole, `declare` written or not.
    fn visit_ts_external_module_declaration(
        &mut self,
        declaration: &TSExternalModuleDeclaration<'a>,
    ) {
        self.record.erased.push(declaration.span);
        walk::walk_ts_external_module_declaration(self, declaration);
    }

    fn visit_ts_global_declaration(&mut self, declaration: &TSGlobalDeclaration<'a>) {
        self.record.erased.push(declaration.span);
        walk::walk_ts_global_declaration(self, declaration);
    }

    fn visit_ts_interface_declaration(&mut self, declaration: &TSInterfaceDeclaration<'a>) {
        self.record.erased.push(declaration.span);
        walk::walk_ts_interface_declaration(self, declaration);
    }

    fn visit_ts_type_alias_declaration(&mut self, declaration: &TSTypeAliasDeclaration<'a>) {
        self.record.erased.push(declaration.span);
        walk::walk_ts_type_alias_declaration(self, declaration);
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        if property.declare
            || property.r#type == PropertyDefinitionType::TSAbstractPropertyDefinition
        {
            self.record.erased.push(property.span);
        }
        walk::walk_property_definition(self, property);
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
/// `plain`: the options of a plain `createStore(seed, options)`, whose `createStore$1` reads
/// only `shallow`, then `name` and `loc` where an attribution engine is installed: an
/// `ownedWrite` key is never read there (its value's own evaluation is a step of its own;
/// the setter guards whatever it holds: twin `wpc-008`, eslint-plugin-solid's invalid #8).
/// A derived store's options reach its computation, which reads `ownedWrite`.
///
/// `Some(shallow)` where they are, `shallow` whether a `shallow` key holds anything but the
/// literal `false` (Solid then ingests the seed's values: [`ingested`]); `None` otherwise.
fn store_options(options: &ObjectExpression<'_>, plain: bool) -> Option<bool> {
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
            "ownedWrite" if plain => {}
            _ => return None,
        }
    }
    Some(shallow)
}

/// A signal's options Solid 2.0.4 reads at creation without running code (S1): a
/// [`plain_object`] whose every property is `ownedWrite` (only tested for truth) holding a
/// primitive literal, or `name` holding a string (a string literal, a template with no
/// substitution: every build stores it as is, `_name: options?.name ?? "signal"`, and a
/// conversion of a string runs nothing; twins C2-020, C2-021). Any other key is refused until
/// probed (`equals` is called on a write).
fn signal_options(options: &ObjectExpression<'_>) -> bool {
    plain_object(options)
        && options.properties.iter().all(|property| {
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                return false;
            };
            let name = property.key.static_name();
            match name.as_ref().and_then(oxc_ast::StaticPropertyName::as_str) {
                Some("ownedWrite") => matches!(
                    property.value.get_inner_expression(),
                    Expression::BooleanLiteral(_)
                        | Expression::NullLiteral(_)
                        | Expression::NumericLiteral(_)
                        | Expression::StringLiteral(_)
                ),
                Some("name") => match property.value.get_inner_expression() {
                    Expression::StringLiteral(_) => true,
                    Expression::TemplateLiteral(template) => template.expressions.is_empty(),
                    _ => false,
                },
                _ => false,
            }
        })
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
        // A getter, a setter or a method (oxc's own kind of property, #333): a getter runs
        // when read.
        ObjectPropertyKind::MethodProperty(_) => false,
        ObjectPropertyKind::SpreadProperty(_) => false,
    })
}

/// Every use of a store of [`Items::seeds`] in the module, for [`Items::close_timer_reads`]:
/// by store, the spans of the static members (no `?.`, a static key or a string literal one,
/// not `constructor`, `prototype` or `__proto__`) whose object is a reference of it, anywhere;
/// and every callee's span (a call's, a `new`'s, a tagged template's).
struct StoreUses<'s> {
    scoping: &'s Scoping,
    seeds: &'s FxHashMap<SymbolId, Option<SymbolId>>,
    members: FxHashMap<SymbolId, Vec<(u32, u32)>>,
    callees: FxHashSet<(u32, u32)>,
}

impl StoreUses<'_> {
    fn callee(&mut self, callee: &Expression<'_>) {
        let span = match callee.get_inner_expression() {
            Expression::ChainExpression(chain) => chain.expression.span(),
            inner => inner.span(),
        };
        self.callees.insert((span.start, span.end));
    }
}

impl<'a> Visit<'a> for StoreUses<'_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.callee(&call.callee);
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        self.callee(&new.callee);
        walk::walk_new_expression(self, new);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.callee(&tagged.tag);
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
        if !member.optional()
            && let Expression::Identifier(object) = member.object()
            && let Some(symbol) = object
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            && self.seeds.contains_key(&symbol)
            && let Some(key) = static_key(member)
            && !matches!(&*key, "constructor" | "prototype" | "__proto__")
        {
            let span = member.span();
            self.members
                .entry(symbol)
                .or_default()
                .push((span.start, span.end));
        }
        walk::walk_member_expression(self, member);
    }
}

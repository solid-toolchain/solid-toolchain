//! Effective writes (research F2): a plain signal provably changes its truthiness after a
//! component's run read it, in the client build. Moved from the parked `rules::client_flip`
//! (`facts/c7-consumers`), whose round-3 open findings each answer `None` here.
//!
//! **Question.** [`Writes::flips`]`(getter, owner)`: does every read of `getter` that `owner`'s
//! run makes before it returns see the signal's first value, and a write of the other
//! truthiness provably commit after it?
//!
//! **Answer.** `Some(`[`Flip`]`)`, with the way the write runs ([`Via`]), only when all hold;
//! `None` otherwise:
//!
//! 1. **The signal** (`Calls::flips_once`): a proven `createSignal` given one primitive literal
//!    and no options, its tuple plain `const`s, called in `owner`'s own top-level code, which
//!    runs in the client build (`executes`, F1); every use of its setter a direct call writing
//!    one and the same literal, of the other truthiness: no write order, batch or `equals`
//!    nets it back. Every use of `getter` a direct call in `owner`'s own code, or in the own
//!    code of one of `owner`'s derived accessors (fact C7, `evaluation::derived_accessor`: a
//!    `const` arrow with no parameter and a plain expression body, declared by a top-level
//!    statement of `owner`) each of whose uses is a direct call in `owner`'s own code where
//!    it is initialized; each outside a foreign component's props: no other function,
//!    component or module reads it, so no condition of this module that renders `owner` can
//!    depend on it. **One read runs in the first run** ([`Scan::read`]): a certain call
//!    (`Use::certain`) of the getter, or of a derived accessor whose body certainly calls it,
//!    in `owner`'s own code before the `return` taken and outside the branches skipped; a test
//!    of the returned conditional the run selects through ([`Returned`]: `return on() ? … :
//!    …`, evaluated whenever the `return` is, or past a test so evaluated); or one
//!    at the top of a child expression, or of an attribute's expression ([`EVALUATED`]), of
//!    an element of the returned template that every evaluation of the template creates
//!    (`{open() ? … : …}`, ``class={`btn ${open() ? … : …}`}``; not in a `?:` branch or the
//!    right of `&&`). The compiler evaluates both during the run, in every build: in the DOM
//!    and hydratable builds inline or in the template's render effects (the attributes' one
//!    `effect`, each child's `insert`), whose compute Solid 2.0.4 runs as it creates them
//!    (`createRenderEffect`'s first `recompute`); in the server build as it renders the
//!    markup. A use in dead code (`if (false) on()`) is no read.
//! 2. **The owner**: an exported component held by a plain binding whose only use is the export
//!    (the importer renders it and keeps it mounted: the owner's premise; a parent unmounting
//!    it is the unseen caller's), whose own code calls `createSignal` at most [`SIGNALS`]
//!    times (a cost bound, read from the source: "Cost"). A component this module calls, renders or passes on (a local
//!    one above all) may be run unmounted or under a condition: not proven. The `return` its
//!    first run takes (or its expression body) gives, as [`Scan::select`] reads it (through a
//!    returned `?:`, `&&`, `||` or `??` whose test the getter decides, the branch the first
//!    literal selects, by its truthiness or, for `??`, its nullishness: [`Returned`]; the
//!    compiler leaves a `return`'s conditional plain JavaScript in every build), a primitive that renders no element ([`Returned::primitive`]: no template
//!    at all), or a native element or a fragment of them
//!    whose template is calm ([`Template`]: no `ref`, spread, namespaced attribute, component,
//!    in-place style, or expression that runs code; a derived accessor's call counts as its
//!    body), and runs: the run returns what it renders, with nothing that can reach an element
//!    before it returns. The `return` taken is found by path (`Scan::walk`): through the
//!    top-level statements, each `if` whose test reads the getter (`getter()`, `!getter()`,
//!    or a derived accessor's call or its `!` whose body is one of those) takes the branch the
//!    first literal selects, and skips the other; the first `return` reached is taken. It runs
//!    when the mode facts do not prove it never does (`Run::Runs` where nothing was skipped)
//!    and everything before it outside the skipped branches completes normally
//!    (`Oracle::completes_vouched`, F1, from `owner`'s entry; `executes` proves the signal's
//!    call runs, so `owner` is invoked): a `return`, `throw`, `break` or loop anywhere else
//!    on the way is declined there. The question vouches for what F1's list leaves
//!    out ([`Scan::vouched`]): a call of `getter` (a plain signal's read returns its value,
//!    no hook of the module's installed: point 4), a static member of `owner`'s props
//!    parameter (the caller's object, as Solid 2.0.4 hands it on: a getter of it that throws
//!    is the unseen caller's, **a premise**: see "Residuals"; never where the module passes
//!    the parameter on, or hands a component of its own props (Solid's own tags aside),
//!    defines a getter, or calls `merge` or `omit`: [`Scan::props`], [`Sweep::passes`]), and a
//!    call of a derived accessor whose own steps do.
//! 3. **Every write is late**: in the own code of a pointer listener written in place in that
//!    template (only a user's pointer fires it, and nothing dispatches one before the run
//!    returns), or of a function only the host's event loop runs (`Calls::runs`: a timer's or a
//!    microtask's callback), never while `owner`'s synchronous run is on the stack; or in code
//!    the run never evaluates (Solid 2.0.4 runs the component once; [`Scan::late`]): a branch
//!    of the returned conditional the run does not select ([`Scan::unselected`]), a branch of
//!    an `if` the getter decides that its walk skips ([`Scan::skip`]: up to the first write,
//!    every read sees the first literal, so every such test selects as the walk did, and no
//!    write in a skipped branch is the first), a branch of an `if` whose test is a primitive
//!    literal that the literal never selects ([`Scan::dead`]), or the own code of a function a
//!    top-level declaration of `owner` holds and nothing names ([`Scan::idle`]: no reference,
//!    no site, no escape, so never called). A use of the getter in such a function reads
//!    nothing either (point 1).
//! 4. **Nothing the module does can stop the write, the listener or the read** ([`Sweep`];
//!    anywhere in it, whatever runs it: an importer may call any export, before or after the
//!    render). It never writes, reads as a value, names as a member or in a string one of
//!    [`NAMES`] (`setTimeout`, `addEventListener`, `innerHTML`...), nor an `on…` handler
//!    property; never reaches the global object or the document ([`GLOBAL_OBJECTS`]), nor any
//!    global but [`SAFE_GLOBALS`] (a named element: `flipTarget` for `id="flipTarget"`; an
//!    observer; a prototype); replaces or observes no built-in (fact F4, every group of
//!    `intrinsics::Builtin` intact); never writes a computed member. Solid: it imports from
//!    Solid's packages only names of [`SOLID_EXPORTS`] (no hook: `setWriteHook`,
//!    `setReadWatch`...; no `render`, `Portal`, `createRoot`, `children`...), by name (no
//!    default or namespace import, no `import()`), and re-exports none but those; calls each
//!    or renders it as a tag, never passes or keeps it; gives each call only function literals
//!    whose bodies are pure (F1's `Oracle`: `createEffect(() => 0, () => {})`) and data
//!    literals ([`Sweep::harmless`]): no effect, memo or `onSettled` callback of the module
//!    does anything at the first flush.
//!    Elements: it is handed none (no `ref`, no `this`, no listener but a function literal
//!    with no parameter, so no event's `target`), and holds none it can walk from, restyle,
//!    move or raise ([`HANDLES`]: `parentNode`, `children`, `style`, `animate`,
//!    `showModal`...); it renders no spread and no in-place `style`; holds no string handler,
//!    no namespaced attribute, and no tag of [`UNCALM`] (`<style>`: a sheet may hide any
//!    element) in any of its templates.
//! 5. **One write fires**, at the top level of its function's own code, which completes up to
//!    it (`Oracle::completes`, F1, reached from `owner` where the function is written), through:
//!    - [`Via::Timer`]: a top-level statement `setTimeout(fn)`, `setTimeout(fn, n)` (`n` a
//!      numeric literal of at most [`DELAY`] ms) or `queueMicrotask(fn)` of `owner` that runs
//!      (`executes` at its start), `fn` written in place, neither `async` nor a generator: its
//!      handle is dropped, so nothing clears it. A by-name callback is declined (no sole-use
//!      fact yet).
//!    - [`Via::Listener`]: a pointer listener ([`POINTER`]) of a native element of the
//!      template's static part, and **the only listener of the whole returned template** (no
//!      other `on…` attribute of any event, on any element, static or in an expression: one
//!      may remove, hide or disable the element, or cancel `pointerdown`, before the pointer's
//!      event reaches it); every element of the template a tag of [`QUIET_TAGS`] (an
//!      allowlist: in flow, nothing it does on its own; a `dialog` only as the listener's
//!      ancestor or itself, since an open one is positioned over what follows it), every
//!      attribute one of [`QUIET_ATTRIBUTES`] (an allowlist: no `href`, `popovertarget`,
//!      `commandfor`, `contenteditable`, size...) or `aria-…` / `data-…`; the element and its
//!      template ancestors each a tag that renders and whose content a browser draws and
//!      hit-tests ([`RENDERS`], an allowlist; `dialog` only with a static `open`; `input` only
//!      with a static `type` of [`INPUT_TYPES`] or none; [`LEAVES`] drawn but never walked
//!      into: `canvas`, `meter` and `progress` draw no content), none `hidden`, `inert`,
//!      `disabled` or `popover` (any case); and the element drawn whatever the style (a control
//!      the browser sizes, or static text in its drawn content).
//!
//! **Choice.** [`Writes::flips_choice`]`(getter, owner)`: all of the above, and the `return`
//! a run would take with the signal at its other literal (the same walk, each such `if` taking
//! the other branch; reached as the first run's is), or what it returns there ([`Returned`],
//! the returned conditional's other branch: F2-a; with the setter's literal read where the
//! getter's own value is returned, [`Scan::written`], and `??` selected by its nullishness),
//! is a different one: the write changes which `return` statement a run would enter, or which
//! branch of it, while Solid 2.0.4 runs the component once. `Some(`[`Choice`]`)` with the flip, both `return`s and both values;
//! `None` when the walk finds the same `return` and value, none, or one it cannot prove
//! reached (the same `return` past the same branches is the first run's path, proven). Only
//! the entry is proven: that the other `return`'s expression completes, or renders something different, is the consumer's to
//! prove (C8's [`branches_differ`]). [`Writes::flips`] keeps its own question.
//!
//! **Residuals** (premises, by the owner's criterion: an unseen caller, page or module
//! behaves normally; what this module does is proven):
//! - The unseen parent's props (the owner's ruling P2): a getter of the object it renders
//!   `owner` with may throw or differ by build (a plain accessor, `merge`'s or `omit`'s over
//!   one, a proxy's trap, a store's accessor: `sol-f2-extension.md`'s finding 3, each through
//!   Solid 2.0.4's `createComponent`; `solid_equiv`'s `writes` runs one, a getter that throws
//!   on the client only). Vouched for only where the module itself can be no such parent
//!   ([`Sweep::passes`]: it may render `owner` through an import of itself).
//! - Another module installing Solid's hooks (`setReadWatch`, `setWriteHook`) or replacing a
//!   built-in, a test runner's fake timers, a page's stylesheet hiding or covering an element.
//! - Solid's code imported under another specifier: a relative path into
//!   `node_modules/solid-js/dist/…` or a bundler alias is no Solid package to
//!   [`Writes::solid_imports`], so a hook imported that way counts as another module's.
//! - The owner's ruling I (2026-12-06): a function imported from another module, called by
//!   this module outside `owner`'s own render path, is unseen code that behaves normally (it
//!   installs no Solid hook and removes no element of `owner`'s), since the module cannot hand
//!   it the signal, the setter, an element or a Solid import: the getter or setter as a value,
//!   an element (`ref`, `this`, an event's `target`, [`HANDLES`]) and a Solid import passed on
//!   are declined, and the owner's binding has the export as its only use. On `owner`'s own
//!   path F1 declines the call (an import's code is not proven to complete).
//!   `export const go = () => install();` answers yes.
//!
//! What a consumer then needs, outside this fact: a test that reads the getter directly
//! ([`decides`]: `getter()` or `!getter()`; every other test declined), and two branches whose
//! output differs as the browser parses it ([`branches_differ`], C8's `same_tree`), never by
//! the syntax tree.
//!
//! **Cost.** What no question's signal or owner changes is found once per module
//! ([`Writes::module`], [`Module`]): one visit of the program ([`Sweep`]: point 4's names,
//! Solid's imports and their calls, the props the module hands on) and one of F4's, the
//! getters' primitive calls, the plain bindings and the bindings used other than by the
//! export (point 2). A question then reads only its owner: found by its span
//! ([`Locate`]: the top-level statements and the declarators searched by bisection, only
//! what holds the owner entered), its code, its returned template, and the uses of its signal,
//! setter and derived accessors, plus `executes` and `completes` at a few points: linear in
//! the owner (the skipped branches sorted and searched, the derived accessors keyed by
//! binding, each inlined accessor proven once, the setter's uses grouped by function), never
//! in the rest of the module. Every question asks of a signal its own owner creates, and an
//! owner creating more than [`SIGNALS`] is declined before its code is read, so a module's
//! questions together read each owner at most [`SIGNALS`] times: linear in the module.
//! [`Writes::unshared`] answers as F2 did before [`Module`] (every premise found again per
//! question): the reference the shared answers are tested against.

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::{scope::ScopeFlags, symbol::SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_html::content::{Context, Tree, same_tree};
use std::cell::Cell;

use crate::calls::{
    Calls, Escape, FnId, FunctionKind, Range, Scheduled, SolidPrimitive, UseKind, When,
};
use crate::effects::{Ask, Completes, Completion, Oracle, Read, Upto, Vouch, skipped};
use crate::evaluation::{derived_accessor, initialized};
use crate::imports::is_solid_module;
use crate::intrinsics::{Builtin, Intrinsics};
use crate::modes::Run;

/// How the write that flips the signal runs ([`Flip::via`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    /// A pointer event's listener on a native element the component renders.
    Listener,
    /// A `setTimeout` or `queueMicrotask` callback the component registers.
    Timer,
    /// An array method's callback run at once (needs fact F4): never answered yet.
    ArrayNow,
}

/// [`Writes::flips`]' answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flip {
    pub via: Via,
}

/// [`Writes::flips_choice`]' answer: the flip, and the two `return`s it chooses between, with
/// the value each run returns there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub flip: Flip,
    /// The `return` statement the first run takes (the signal at its first literal), or the
    /// owner's expression body.
    pub taken: Span,
    /// The `return` statement a run would take with the signal at its other literal: a
    /// different one, or the same one returning another value ([`Choice::other_value`]: a
    /// branch of a returned conditional the signal decides).
    pub other: Span,
    /// What the first run returns at [`Choice::taken`] ([`Returned`]).
    pub taken_value: Returned,
    /// What a run with the signal at its other literal returns at [`Choice::other`]: when
    /// [`Choice::other`] is [`Choice::taken`], a different value.
    pub other_value: Returned,
}

/// The value a run returns at a `return` ([`Choice`]): the `return`'s argument, or, where it
/// is a `?:`, `&&`, `||` or `??` whose test (the logical's left; for `??` the getter's own
/// value, no `!`, its nullishness selecting) reads the getter ([`read_of`]: a
/// call of it or of a derived accessor whose body is one, through `!`), the branch the
/// signal's value selects, followed into each such choice the selected branch is in turn
/// (parentheses and TypeScript's wrappers aside). A run evaluates only that branch: the test
/// reads a value and completes, and Solid 2.0.4 runs the component once, so the compiler, which
/// leaves a `return`'s conditional plain JavaScript in every build (only one inside JSX, `<>{…}
/// </>`, is memoized), never decides it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Returned {
    /// The value's span (inside parentheses and TypeScript's wrappers); the `return`'s own for
    /// `return;`.
    pub span: Span,
    /// The value is a primitive that renders no element (nothing, or text): `null`, a boolean,
    /// a number, `undefined` (the global), a string literal with no `<` or `&` (Solid 2.0.4's
    /// server inserts a returned string unescaped), `return;`, or the test's own value where a
    /// logical returns it: `&&`'s (falsy: `false`, `0`, `""`, `null`), one through an odd
    /// number of `!` (a boolean), or the getter's literal in that run (the first, or the
    /// setter's once written: [`Scan::written`]) when it is such a primitive (`||`, `??`).
    pub primitive: bool,
}

/// What a question needs of one module, in the client build ([module documentation](self)).
pub struct Writes<'w, 'a> {
    pub program: &'w Program<'a>,
    pub scoping: &'w Scoping,
    pub calls: &'w Calls,
    pub completion: &'w Completion,
    /// The client build's oracle, and its question.
    pub oracle: &'w Oracle<'w>,
    pub ask: Ask,
    /// Whether the node at a span runs at least once in the client build (F1's `Exec::Proven`).
    pub executes: &'w dyn Fn(Span) -> bool,
    /// Whether a tag the DOM output lays out as a native element (no universal renderer's).
    pub native: &'w dyn Fn(&str) -> bool,
}

/// The pointer events any rendered element receives from a mouse or a touch screen, by listener
/// name (Solid 2.0.4 binds `name[2..]` lowercased); not `onAuxClick` (a middle button). Only
/// a user's pointer fires them: no element's creation or insertion does.
pub const POINTER: &str = "onClick onContextMenu onDblClick onMouseDown onMouseEnter \
    onMouseLeave onMouseMove onMouseOut onMouseOver onMouseUp onPointerDown onPointerEnter \
    onPointerLeave onPointerMove onPointerOut onPointerOver onPointerUp";

/// The HTML tags whose element renders a box a pointer reaches wherever its parent puts it:
/// an allowlist. Not the media and embedded elements (`object`, `video`, `audio`, `iframe`,
/// `picture`: fallback content never drawn), the table parts (laid out only in a table), `a`
/// and `form` (they navigate), `details`, `summary` and the select family (`select`,
/// `option`, `optgroup`, `datalist`: content hidden or drawn by the browser), `svg` and
/// anything in it, nor any tag that does not render (`template`, `slot`, `noscript`, `area`,
/// `param`, `source`, `rp`, `noembed`, `noframes`...). `dialog` and `input` are [`renders`]'
/// conditions. The content of each is drawn and hit-tested, but [`LEAVES`]'.
pub const RENDERS: &str = "abbr address article aside b bdi bdo blockquote button canvas cite \
    code data dd del dfn div dl dt em fieldset figcaption figure footer h1 h2 h3 h4 h5 h6 \
    header hgroup i ins kbd label legend li main mark menu meter nav ol output p pre progress \
    q s samp section small span strong sub sup textarea time u ul var";

/// The controls the browser draws and sizes itself, whose content it never draws: `canvas`'
/// fallback content, `meter`'s and `progress`'s widget, `textarea`'s text, `input` (void). A
/// listener of theirs counts; nothing inside them is walked into.
pub const LEAVES: &str = "canvas input meter progress textarea";

/// The `type`s of an `input` that draws a box a pointer reaches, with no `src` or size to give.
pub const INPUT_TYPES: &str =
    "button checkbox email number password radio reset search submit tel text url";

/// The tags a template answering [`Via::Listener`] may hold anywhere: [`RENDERS`]' and a few
/// void elements, each laid out in flow and doing nothing on its own (an allowlist). A `dialog`
/// only on the listener's path ([`renders`]).
pub const QUIET_TAGS: &str = "br hr img input wbr";

/// The attributes a template answering [`Via::Listener`] may hold, lower-cased (besides the one
/// listener, `aria-…` and `data-…`): none runs code, navigates, toggles, covers, edits or sizes
/// an element. An allowlist.
pub const QUIET_ATTRIBUTES: &str = "alt class classname dir for htmlfor id lang name open placeholder role src tabindex title \
    type value";

/// The attributes whose expression the compiler evaluates as the element is created, in every
/// build ([`Template::reads`]), as written (an allowlist; besides `aria-…` and `data-…`): each
/// a plain attribute or property write in the template's one render `effect` (DOM and
/// hydratable; `value` of a `textarea` its content's `insert`; inline under a static marker),
/// or the server's markup. Only the last attribute of its exact name on the element: the
/// compiler drops every earlier one unevaluated, in every build (`title={…} title="x"`, two
/// `class`es, two `data-a`s; `class` beside `className`, `title` beside `TITLE` are two
/// names). Not the ones the compiler drops or moves (`_hk`, `$ServerOnly`, a `children` or
/// `textContent` attribute beside JSX children...), nor a listener, `ref`, `style` or
/// namespaced one. An element in a `?:` branch, on the right of `&&`, `||` or `??`, or in JSX
/// inside an attribute's value is not always created: its attributes are no read; nor are a
/// `noscript`'s or a `template`'s elements, whose content is never created as written (the
/// question declines them: `tests/writes.rs`).
pub const EVALUATED: &str = "alt autofocus checked class className dir for hidden htmlFor id \
    lang name open placeholder role src tabindex title type value";

/// The most `createSignal` calls an owner's own code may hold for F2 to answer of it (point
/// 2): each question reads the owner's code once, and every question asks of a signal the
/// owner creates, so an owner is read at most this many times ([module documentation](self),
/// "Cost"). Read from the source, the same answer whichever question is asked first.
pub const SIGNALS: usize = 16;

/// The longest literal delay a [`Via::Timer`] write may wait, in milliseconds: a write due
/// later than that is the page lifetime's to see.
pub const DELAY: f64 = 10_000.0;

/// The tags that style, script or embed another document: nowhere in a calm template
/// ([`Template`]).
const UNCALM: &str = "base embed frame frameset iframe link meta object portal script style";

/// The attributes that keep a pointer from an element (lower-cased).
const UNREACHED: &str = "disabled hidden inert popover";

/// The names through which the module could replace a host timer, add a listener that stops
/// an event, or run code built from a string: as a member, a binding, a value, or inside a
/// string.
const NAMES: &str = "addEventListener createContextualFragment defaultView getRootNode \
    innerHTML insertAdjacentHTML outerHTML ownerDocument queueMicrotask requestAnimationFrame \
    requestIdleCallback setAttribute setHTMLUnsafe setInterval setTimeout srcdoc";

/// The globals that reach the global object or the document, or build code from strings.
const GLOBAL_OBJECTS: &str =
    "Function Object Reflect document frames globalThis parent self top window";

/// The exports of Solid 2.0.4's packages a module may import (an allowlist): none installs a
/// hook (`setWriteHook`, `setReadWatch`, `enableExternalSource`, `DEV`...), renders or hydrates
/// elsewhere (`render`, `hydrate`, `Portal`), runs code under another owner (`createRoot`,
/// `runWithOwner`, `getOwner`), or hands the module an element (`children`,
/// `createComponent`, `Dynamic`, `dynamic`, `lazy`). Each is called directly or used as a tag
/// ([`SOLID_VALUES`] aside), and each call is given only function literals that run no code
/// ([`Sweep::harmless`]) and data literals: an effect, a memo or an `onSettled` callback of
/// the module does nothing at the first flush, or ever.
const SOLID_EXPORTS: &str = "Errored For Loading Match Repeat Reveal Show Switch action \
    createContext createEffect createMemo createOptimistic createOptimisticStore \
    createProjection createRenderEffect createSignal createStore createTrackedEffect \
    createUniqueId deep flush isPending isServer latest mapArray merge omit onCleanup \
    onSettled reconcile refresh snapshot untrack useContext";

/// The [`SOLID_EXPORTS`] read as values anywhere: a boolean.
const SOLID_VALUES: &str = "isServer";

/// The globals the module may read (an allowlist, beside the host timers called by name): the
/// language's built-ins and a few host functions that reach no element. Any other global may
/// be one of the window's named elements (`flipTarget` for `id="flipTarget"`), the document,
/// an observer or a prototype.
const SAFE_GLOBALS: &str = "AggregateError Array ArrayBuffer BigInt BigInt64Array \
    BigUint64Array Boolean DataView Date Error EvalError Float32Array Float64Array Infinity \
    Int16Array Int32Array Int8Array Intl JSON Map Math NaN Number Promise RangeError \
    ReferenceError RegExp Set String Symbol SyntaxError TypeError URIError URL \
    URLSearchParams Uint16Array Uint32Array Uint8Array Uint8ClampedArray WeakMap WeakRef \
    WeakSet clearInterval clearTimeout console decodeURI decodeURIComponent encodeURI \
    encodeURIComponent fetch isFinite isNaN parseFloat parseInt structuredClone undefined";

/// The members through which code holding an element reaches another (its tree, its root,
/// its children), restyles or moves it, or puts one in the top layer or under the pointer's
/// capture: as a member, a key or a binding, anywhere in the module.
const HANDLES: &str = "activeElement animate assignedElements assignedNodes assignedSlot \
    childNodes children closest elementFromPoint elementsFromPoint firstChild firstElementChild \
    getElementById getElementsByClassName getElementsByName getElementsByTagName \
    getElementsByTagNameNS host lastChild lastElementChild nextElementSibling nextSibling \
    offsetParent parentElement parentNode previousElementSibling previousSibling \
    querySelector querySelectorAll requestFullscreen requestPointerLock setPointerCapture \
    shadowRoot showModal showPopover style togglePopover";

/// The host timers, called by their global names ([`NAMES`]' only exception).
const TIMERS: &str =
    "queueMicrotask requestAnimationFrame requestIdleCallback setInterval setTimeout";

/// An `on…` handler property's name (`onclick`).
fn handler(name: &str) -> bool {
    name.strip_prefix("on")
        .is_some_and(|rest| rest.starts_with(|first: char| first.is_ascii_lowercase()))
}

/// Whether `name` is one of `table`'s words.
fn listed(table: &str, name: &str) -> bool {
    table.split_ascii_whitespace().any(|word| word == name)
}

/// What every question of one module shares ([`Writes::module`]): what neither the signal
/// nor the owner asked about changes, found once, so that a question reads only its owner's
/// code and its signal's uses ([module documentation](self), "Cost"). Asked through
/// [`Writes::flips`] and [`Writes::flips_choice`] with the [`Writes`] it was found by.
#[derive(Default)]
pub struct Module {
    /// Each getter's primitive call (the first `Calls::primitive_calls` lists of a getter):
    /// the primitive, the function whose code holds the call, the call's span.
    signals: FxHashMap<SymbolId, (SolidPrimitive, FnId, Span)>,
    /// How many `createSignal` calls each function's own code holds ([`SIGNALS`]).
    created: FxHashMap<FnId, usize>,
    /// The functions some plain binding holds (`Calls::plainly_bound`).
    plain: FxHashSet<FnId>,
    /// The functions a binding holds that has a use other than the export (a call, a tag, an
    /// alias, an argument).
    used: FxHashSet<FnId>,
    /// Fact F4: every built-in group intact (none the module may replace or observe).
    intact: bool,
    /// [`Sweep::touched`], with the imports' ([`Writes::solid_imports`]).
    touched: bool,
    /// [`Sweep::passes`].
    passes: bool,
}

impl<'a> Writes<'_, 'a> {
    /// What every question of this module shares ([`Module`]): one visit of the program and
    /// one of F4's, the call facts' functions, bindings and uses read once.
    pub fn module(&self) -> Module {
        let calls = self.calls;
        if calls.opaque() {
            // No question is answered ([`Writes::question`]).
            return Module::default();
        }
        let mut signals = FxHashMap::default();
        let mut created = FxHashMap::default();
        for (_, call) in calls.primitive_calls() {
            solid_kernel::work::tick();
            if call.primitive == SolidPrimitive::CreateSignal {
                *created.entry(call.from).or_default() += 1;
            }
            if let Some(getter) = call.getter {
                signals
                    .entry(getter)
                    .or_insert((call.primitive, call.from, call.span));
            }
        }
        let plain = calls.plain_bindings().collect();
        let mut used = FxHashSet::default();
        for symbol in self.scoping.symbol_ids() {
            solid_kernel::work::tick();
            let Some(function) = calls.bound(symbol) else {
                continue;
            };
            if calls
                .uses(symbol)
                .iter()
                .any(|(_, used)| used.kind != UseKind::Export)
            {
                used.insert(function);
            }
        }
        let intrinsics = Intrinsics::find(self.program, self.scoping);
        let intact =
            !intrinsics.opaque() && Builtin::ALL.iter().all(|&group| intrinsics.intact(group));
        let (solid, touched) = self.solid_imports();
        let mut sweep = Sweep {
            writes: self,
            solid: &solid,
            touched,
            passes: false,
            callee: None,
            tag: false,
            owner: None,
        };
        sweep.visit_program(self.program);
        let (touched, passes) = (sweep.touched, sweep.passes);
        Module {
            signals,
            created,
            plain,
            used,
            intact,
            touched,
            passes,
        }
    }

    /// Whether `getter` flips after `owner`'s run read it ([module documentation](self)), in
    /// the module `module` was found of ([`Writes::module`]).
    pub fn flips(&self, module: &Module, getter: SymbolId, owner: FnId) -> Option<Flip> {
        self.question(Some(module), getter, owner)
            .map(|(flip, _, _)| flip)
    }

    /// [`Writes::flips`], and the choice the flip changes ([module documentation](self),
    /// "Choice"): the `return` the first run takes, and the different one a run would take
    /// with the signal at its other literal.
    pub fn flips_choice(&self, module: &Module, getter: SymbolId, owner: FnId) -> Option<Choice> {
        choice(self.question(Some(module), getter, owner))
    }

    /// [`Writes::flips`] and [`Writes::flips_choice`] as F2 answered them before
    /// [`Module`]: every module-wide premise found again for the one question, and the owner
    /// found by visiting the whole program. Quadratic over a module's questions; only the
    /// reference the shared answers are tested against (`tests/writes.rs`).
    #[doc(hidden)]
    pub fn unshared(&self, getter: SymbolId, owner: FnId) -> (Option<Flip>, Option<Choice>) {
        let answer = self.question(None, getter, owner);
        (answer.map(|(flip, _, _)| flip), choice(answer))
    }

    /// The flip, the `return` the first run takes, and the other run's when it differs.
    /// `module`: the module's shared premises ([`Module`]); `None` finds each for this
    /// question alone ([`Writes::unshared`]).
    fn question(
        &self,
        module: Option<&Module>,
        getter: SymbolId,
        owner: FnId,
    ) -> Option<(Flip, Ran, Option<Ran>)> {
        let calls = self.calls;
        if calls.opaque() || !calls.flips_once(getter) {
            return None;
        }
        let setter = calls.setter(getter)?;
        let (primitive, from, signal) = match module {
            Some(module) => *module.signals.get(&getter)?,
            None => calls
                .primitive_calls()
                .find(|(_, call)| call.getter == Some(getter))
                .map(|(_, call)| (call.primitive, call.from, call.span))?,
        };
        // At most [`SIGNALS`] signals created by the owner: it is read once per question.
        let created = match module {
            Some(module) => module.created.get(&owner).copied().unwrap_or(0),
            None => calls
                .primitive_calls()
                .filter(|(_, call)| {
                    call.primitive == SolidPrimitive::CreateSignal && call.from == owner
                })
                .count(),
        };
        if created > SIGNALS {
            return None;
        }
        let info = calls.get(owner);
        let plainly_bound = match module {
            Some(module) => module.plain.contains(&owner),
            None => calls.plainly_bound(owner),
        };
        // The importer's render is the only one: no site of the module runs it, and its
        // binding's only use is the export (no call, tag, alias or argument).
        let used = || match module {
            Some(module) => module.used.contains(&owner),
            None => self.scoping.symbol_ids().any(|symbol| {
                calls.bound(symbol) == Some(owner)
                    && calls
                        .uses(symbol)
                        .iter()
                        .any(|(_, used)| used.kind != UseKind::Export)
            }),
        };
        if primitive != SolidPrimitive::CreateSignal
            || from != owner
            || info.kind != FunctionKind::Function
            || info.escape != Some(Escape::Exported)
            || !plainly_bound
            || info.deferred
            || info.derived
            || !(self.executes)(signal)
            || !calls.sites(owner).is_empty()
            || used()
        {
            return None;
        }
        // F4: no built-in group the module may replace or observe.
        let intact = match module {
            Some(module) => module.intact,
            None => {
                let intrinsics = Intrinsics::find(self.program, self.scoping);
                !intrinsics.opaque() && Builtin::ALL.iter().all(|&group| intrinsics.intact(group))
            }
        };
        if !intact {
            return None;
        }
        let mut setters: FxHashMap<FnId, Vec<(Span, bool)>> = FxHashMap::default();
        for (_, used) in calls.uses(setter) {
            solid_kernel::work::tick();
            setters
                .entry(used.from)
                .or_default()
                .push((used.span, used.certain));
        }
        let mut certain = FxHashSet::default();
        for (_, used) in calls.uses(getter) {
            if used.certain && matches!(used.kind, UseKind::Call { .. }) {
                certain.insert(used.from);
            }
        }
        let mut scan = Scan {
            writes: self,
            owner: info.node?,
            owner_id: owner,
            getter,
            setter,
            setters,
            signal,
            late: FxHashSet::default(),
            listener: false,
            mounted: false,
            timers: Vec::new(),
            dialogs: Vec::new(),
            derived: FxHashSet::default(),
            certain,
            readers: FxHashSet::default(),
            props: None,
            vouched_props: Cell::new(false),
            read: false,
            taken: None,
            skipped: false,
            other: None,
            unselected: Vec::new(),
            skip: Vec::new(),
            dead: Vec::new(),
            idle: FxHashSet::default(),
        };
        // The owner's own code ([`Scan::owner`]): found by its span in the shared answer, met
        // by the module's visit in the reference.
        let (touched, passes) = match module {
            Some(module) => {
                let mut locate = Locate {
                    scan: &mut scan,
                    at: info.span.start,
                };
                locate.visit_program(self.program);
                (module.touched, module.passes)
            }
            None => {
                let (solid, touched) = self.solid_imports();
                let mut sweep = Sweep {
                    writes: self,
                    solid: &solid,
                    touched,
                    passes: false,
                    callee: None,
                    tag: false,
                    owner: Some(&mut scan),
                };
                sweep.visit_program(self.program);
                (sweep.touched, sweep.passes)
            }
        };
        // Every use of `getter` a direct call in `owner`'s own code, or in the own code of one
        // of its derived accessors ([`Scan::accessors`]: each called only there), or of a
        // function nothing names ([`Scan::idle`]: never called), outside a foreign component's
        // props; one of them proven to run in the first run ([`Scan::read`]); the props
        // parameter vouched for only where the module passes no props of its own
        // ([`Sweep::passes`]).
        if touched
            || !scan.mounted
            || !scan.read
            || (passes && scan.vouched_props.get())
            || !calls.uses(getter).iter().all(|(_, used)| {
                matches!(used.kind, UseKind::Call { .. })
                    && (used.from == owner
                        || scan.derived.contains(&used.from)
                        || scan.idle.contains(&used.from))
                    && !used.props
            })
        {
            return None;
        }
        let choice = |flip| Some((flip, scan.taken?, scan.other));
        if !calls
            .uses(setter)
            .iter()
            .all(|(_, used)| scan.late(used.from, used.span))
        {
            return None;
        }
        if scan.timers.iter().any(|&(callback, start)| {
            self.fires(&scan.setters, callback, owner, start, scan.skipped)
        }) {
            return choice(Flip { via: Via::Timer });
        }
        if scan.listener {
            return choice(Flip { via: Via::Listener });
        }
        None
    }

    /// Whether `function` (reached from `owner` at `start`) writes `setter` in its own
    /// top-level code, with everything before the write completing normally. `skipped`: the
    /// owner's run reaches `start` past a branch it skips ([`Scan::walk`]), which the mode
    /// facts do not decide: the write then needs only not to be `Run::Never` there (it is
    /// `certain` in its function, after steps that all complete).
    fn fires(
        &self,
        setters: &FxHashMap<FnId, Vec<(Span, bool)>>,
        function: FnId,
        owner: FnId,
        start: u32,
        skipped: bool,
    ) -> bool {
        let via = |of: FnId| {
            if of == function {
                Some((owner, start))
            } else if of == owner {
                Some((FnId::MODULE, u32::MAX))
            } else {
                None
            }
        };
        let uses = setters.get(&function).map_or(&[][..], Vec::as_slice);
        uses.iter().any(|&(span, certain)| {
            let run = (self.oracle.reach)(span);
            certain
                && (run == Run::Runs || (skipped && run != Run::Never))
                && !self.completion.looped(self.calls, span.start)
                && self.oracle.completes(
                    self.completion,
                    Upto {
                        function,
                        start: span.start,
                        end: span.end,
                    },
                    &via,
                    self.ask,
                ) == Completes::Completes
        })
    }

    /// The function a function literal is, when written in place, neither `async` nor a
    /// generator; with its top-level writes of `setter` (the arrow's expression body, or an
    /// expression statement of its body).
    fn literal(&self, expression: &Expression<'a>, setter: SymbolId) -> Option<(FnId, bool)> {
        let (node, statements, body) = match expression.get_inner_expression() {
            Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => {
                let body = arrow.get_expression();
                let statements = arrow
                    .body
                    .as_function_body()
                    .map(|body| &body.statements[..]);
                (arrow.node_id(), statements.unwrap_or_default(), body)
            }
            Expression::FunctionExpression(function)
                if !function.r#async && !function.generator =>
            {
                (
                    function.node_id(),
                    &function.body.as_ref()?.statements[..],
                    None,
                )
            }
            _ => return None,
        };
        let writes = |expression: &Expression<'a>| self.writes(expression, setter);
        let top = match body {
            Some(body) => writes(body),
            None => statements.iter().any(|statement| {
                matches!(statement, Statement::ExpressionStatement(statement) if writes(&statement.expression))
            }),
        };
        Some((self.calls.function(node)?, top))
    }

    /// The local bindings of the module's imports from Solid's packages, each with whether it
    /// is `merge` or `omit` (props of the module's own); and whether an import or re-export
    /// declines the question: a default or namespace import of a Solid package, `export *`
    /// from one, or a name not on [`SOLID_EXPORTS`] imported or re-exported. Type-only imports
    /// aside.
    fn solid_imports(&self) -> (FxHashMap<SymbolId, Solid>, bool) {
        let mut found = FxHashMap::default();
        let mut touched = false;
        let solid = |source: &str| {
            is_solid_module(source)
                || source.starts_with("solid-js")
                || source.starts_with("@solidjs/")
        };
        for statement in &self.program.body {
            solid_kernel::work::tick();
            // A re-export of Solid's: whole, or a name off the list (a hook the module hands on).
            match statement {
                Statement::ExportAllDeclaration(export) => {
                    touched |= export.source.value.as_str().is_none_or(solid);
                    continue;
                }
                Statement::ExportFromDeclaration(export) => {
                    touched |= export.source.value.as_str().is_none_or(solid)
                        && export.specifiers.iter().any(|specifier| {
                            !listed(SOLID_EXPORTS, specifier.local.name().as_str())
                        });
                    continue;
                }
                _ => {}
            }
            let Statement::ImportDeclaration(import) = statement else {
                continue;
            };
            if import.import_kind.is_type() {
                continue;
            }
            let Some(source) = import.source.value.as_str() else {
                touched = true;
                continue;
            };
            if !solid(source) {
                continue;
            }
            for specifier in import.specifiers.iter().flatten() {
                let ImportDeclarationSpecifier::ImportSpecifier(specifier) = specifier else {
                    touched = true;
                    continue;
                };
                if specifier.import_kind.is_type() {
                    continue;
                }
                let name = specifier.imported.name();
                let Some(symbol) = specifier.local.symbol_id.get() else {
                    touched = true;
                    continue;
                };
                touched |= !listed(SOLID_EXPORTS, name.as_str());
                found.insert(
                    symbol,
                    Solid {
                        props: matches!(name.as_str(), "merge" | "omit"),
                        value: listed(SOLID_VALUES, name.as_str()),
                    },
                );
            }
        }
        (found, touched)
    }

    /// `setter(…)`, a direct call.
    fn writes(&self, expression: &Expression<'a>, setter: SymbolId) -> bool {
        matches!(expression.get_inner_expression(), Expression::CallExpression(call)
            if !call.optional && self.symbol(&call.callee) == Some(setter))
    }

    /// The binding an identifier expression reads.
    fn symbol(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        let Expression::Identifier(identifier) = expression.get_inner_expression() else {
            return None;
        };
        self.scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()
    }

    /// An unresolved global's name, read by `expression`.
    fn global(&self, expression: &Expression<'a>) -> Option<&'a str> {
        let Expression::Identifier(identifier) = expression.get_inner_expression() else {
            return None;
        };
        let reference = identifier.reference_id.get()?;
        self.scoping
            .get_reference(reference)
            .symbol_id()
            .is_none()
            .then_some(identifier.name.as_str())
    }
}

/// [`Writes::flips_choice`]' answer from [`Writes::question`]'s: the flip and both `return`s,
/// where the other run's differs.
fn choice(answer: Option<(Flip, Ran, Option<Ran>)>) -> Option<Choice> {
    let (flip, (taken, taken_value), other) = answer?;
    let (other, other_value) = other?;
    Some(Choice {
        flip,
        taken,
        other,
        taken_value,
        other_value,
    })
}

/// A `return` a run takes (its span, or the expression body's), and what it returns there.
type Ran = (Span, Returned);

/// A question's read of its owner's code ([`Scan::owner`]); what the rest of the module may
/// do is [`Sweep`]'s, shared by every question ([`Module`]).
struct Scan<'s, 'w, 'a> {
    writes: &'s Writes<'w, 'a>,
    owner: oxc_syntax::node::NodeId,
    owner_id: FnId,
    getter: SymbolId,
    setter: SymbolId,
    /// The setter's uses by the function whose own code holds each: its span, and whether
    /// it is certain there.
    setters: FxHashMap<FnId, Vec<(Span, bool)>>,
    /// The `createSignal` call.
    signal: Span,
    /// The owner's derived accessors whose every use is a call in its own code
    /// ([`Scan::accessors`]): a read of the getter in their own code is one in the owner's.
    derived: FxHashSet<FnId>,
    /// The functions whose own code calls the getter where it is certain to run.
    certain: FxHashSet<FnId>,
    /// The derived accessors whose body calls the getter where it is certain to run.
    readers: FxHashSet<SymbolId>,
    /// The owner's props parameter, a plain binding only read ([`Scan::props`]).
    props: Option<SymbolId>,
    /// [`Scan::vouched`] vouched for a member of [`Scan::props`].
    vouched_props: Cell<bool>,
    /// A read of the getter is proven to run in the first run, before its `return`: a certain
    /// call in the owner's own code before the `return` taken, outside the skipped branches,
    /// of the getter or of a derived accessor whose body certainly calls it; or one at the
    /// top of a child or attribute expression of the returned template ([`Template::reads`]).
    read: bool,
    /// The `return` the first run takes ([`Scan::walk`]), and what it returns
    /// ([`Scan::select`]).
    taken: Option<Ran>,
    /// That run skips a branch, or takes one, of an `if` the getter decides, or of the
    /// returned conditional ([`Scan::select`]).
    skipped: bool,
    /// The `return` a run would take with the signal at its other literal, and what it
    /// returns there, when either differs and the run provably reaches it.
    other: Option<Ran>,
    /// The branches of the returned conditional the first run does not select
    /// ([`Scan::select`]), sorted and disjoint: nothing in them is evaluated, and Solid 2.0.4
    /// runs the component once.
    unselected: Vec<Span>,
    /// The branches of the `if`s the getter decides that the first run skips on its way to
    /// the `return` it takes ([`Scan::walk`]), sorted and disjoint: never evaluated in it, and
    /// Solid 2.0.4 runs the component once.
    skip: Vec<Span>,
    /// The branches of the owner's code no run evaluates ([`Scan::dead`]), sorted and
    /// disjoint.
    dead: Vec<Span>,
    /// The functions of the owner's top-level declarations nothing names ([`Scan::accessors`]):
    /// never created as a value, so never called.
    idle: FxHashSet<FnId>,
    /// The listeners written in place in the owner's returned template.
    late: FxHashSet<FnId>,
    /// A pointer listener of the returned template fires a write.
    listener: bool,
    /// The owner's run returns its calm template ([`Template`]): it renders, and completes.
    mounted: bool,
    /// The owner's top-level timer statements right before its `return` ([`Scan::timer`]):
    /// the callback, and the call's start.
    timers: Vec<(FnId, u32)>,
    /// The returned template's `dialog`s: each must be on the listener's path.
    dialogs: Vec<Span>,
}

/// The visit of the whole module, every question's ([`Writes::module`]): every place the
/// module could replace a host timer or stop an event outside what it renders
/// ([`Sweep::touched`]), or hand a component props of its own ([`Sweep::passes`]). The owner
/// plays no part in it, nor the signal.
struct Sweep<'q, 's, 'w, 'a> {
    writes: &'s Writes<'w, 'a>,
    /// The module's imports from Solid's packages ([`Writes::solid_imports`]).
    solid: &'q FxHashMap<SymbolId, Solid>,
    /// The module may replace a host timer or stop an event outside what it renders ([`NAMES`],
    /// [`GLOBAL_OBJECTS`], a string handler, a computed member written, a tag of [`UNCALM`]).
    touched: bool,
    /// The module may itself hand a component props whose read runs code: a component tag
    /// (not one of Solid's) given attributes or children, a getter it defines, a call of
    /// `merge` or `omit`. A member of the props parameter is then not vouched for (the parent
    /// may be the module's, through an import of itself).
    passes: bool,
    /// Visiting a JSX element's name.
    tag: bool,
    /// The callee of the call being visited, a global timer's name read there as a callee.
    callee: Option<Span>,
    /// The reference's question ([`Writes::unshared`]): its owner's code read where the visit
    /// meets the owner.
    owner: Option<&'q mut Scan<'s, 'w, 'a>>,
}

/// Finds the owner in the program by its start ([`Locate::at`]), entering only the statements,
/// declarators and expressions that hold it, and reads its code ([`Scan::owner`]): a
/// question's only visit, outside the owner, of what it does not hold. The top-level
/// statements and a declaration's declarators (in source order, disjoint) are searched by
/// bisection.
struct Locate<'q, 's, 'w, 'a> {
    scan: &'q mut Scan<'s, 'w, 'a>,
    /// The owner's start (`FnInfo::span`).
    at: u32,
}

/// The owner's derived accessors ([`Scan::accessors`]): each binding with its body.
type Accessors<'b, 'a> = FxHashMap<SymbolId, &'b Expression<'a>>;

/// An import of Solid's ([`Writes::solid_imports`]).
#[derive(Clone, Copy)]
struct Solid {
    /// `merge` or `omit`.
    props: bool,
    /// One of [`SOLID_VALUES`].
    value: bool,
}

/// How deep [`Scan::walk`] follows `if`s inside `if`s.
const NESTED: usize = 16;

/// A run of the owner's own code, each `if` the getter decides taken as its value says
/// ([`Scan::walk`]).
enum Walked<'b, 'a> {
    /// It reaches the `return` at `index` of `list`; `decided`: inside a branch such an `if`
    /// took.
    Returns {
        list: &'b [Statement<'a>],
        index: usize,
        decided: bool,
    },
    /// It runs past the end of the list.
    Through,
    /// Not followed: an `if` the getter decides with no first literal known, or too deep.
    Unknown,
}

/// What a run returns at a `return` ([`Scan::select`]).
struct Selected<'b, 'a> {
    /// The value's expression, where it is one of the `return`'s (not a logical's left value).
    value: Option<&'b Expression<'a>>,
    /// The branches not selected on the way (a conditional's other branch, a short-circuited
    /// logical's right), in source order: disjoint.
    unselected: Vec<Span>,
    returned: Returned,
    /// A test on the way calls the getter ([`Scan::reads`]): a read of the run's.
    read: bool,
    /// The value is inside a choice the getter decides.
    decided: bool,
}

/// What the getter returns in a run: the signal's first literal, or the setter's literal once a
/// write committed ([`Scan::first`], [`Scan::written`]).
#[derive(Clone, Copy, Debug)]
struct Held {
    truthy: bool,
    /// `null` (`Range::nullish`); `None` where the literal is not known.
    nullish: Option<bool>,
    /// The literal renders no element as a value: not a string with `<` or `&` ([`Returned`]).
    safe: bool,
}

impl Held {
    /// A primitive literal written as such (`Range::literal`).
    fn of(literal: &Expression<'_>) -> Option<Held> {
        let range = Range::literal(literal)?;
        let safe = match literal.get_inner_expression() {
            Expression::StringLiteral(literal) => literal.value.as_str().is_some_and(inert_text),
            _ => true,
        };
        Some(Held {
            truthy: range.truthy?,
            nullish: range.nullish,
            safe,
        })
    }
}

/// Finds the first write of the setter ([`Scan::written`]): `setter(literal)`.
struct Written<'s, 'w, 'a> {
    writes: &'s Writes<'w, 'a>,
    setter: SymbolId,
    found: Option<Held>,
    done: bool,
}

impl<'a> Visit<'a> for Written<'_, '_, 'a> {
    fn enter_node(&mut self, _: AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if !self.done {
            walk::walk_expression(self, expression);
        }
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if !self.done {
            walk::walk_statement(self, statement);
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if self.done {
            return;
        }
        if !call.optional && self.writes.symbol(&call.callee) == Some(self.setter) {
            self.done = true;
            if let [argument] = call.arguments.as_slice() {
                self.found = argument.as_expression().and_then(Held::of);
            }
            return;
        }
        walk::walk_call_expression(self, call);
    }
}

/// Collects the branches of the `if`s whose test is a primitive literal, through `!`, that
/// the test never selects ([`Scan::dead`]): the outermost only, in source order (disjoint).
struct Dead {
    found: Vec<Span>,
}

impl<'a> Visit<'a> for Dead {
    fn enter_node(&mut self, _: AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_if_statement(&mut self, branch: &IfStatement<'a>) {
        let mut test = branch.test.get_inner_expression();
        let mut negated = false;
        while let Expression::UnaryExpression(unary) = test
            && unary.operator == oxc_syntax::operator::UnaryOperator::LogicalNot
        {
            solid_kernel::work::tick();
            test = unary.argument.get_inner_expression();
            negated = !negated;
        }
        let Some(truthy) = Range::literal(test).and_then(|range| range.truthy) else {
            return walk::walk_if_statement(self, branch);
        };
        self.visit_expression(&branch.test);
        if truthy != negated {
            self.visit_statement(&branch.consequent);
            self.found
                .extend(branch.alternate.as_ref().map(GetSpan::span));
        } else {
            self.found.push(branch.consequent.span());
            if let Some(alternate) = &branch.alternate {
                self.visit_statement(alternate);
            }
        }
    }
}

/// Whether a string, inserted as markup as Solid 2.0.4's server inserts a returned one, is
/// only text: no `<` (no element) and no `&` (no character reference).
fn inert_text(text: &str) -> bool {
    !text.contains(['<', '&'])
}

impl<'a> Scan<'_, '_, 'a> {
    /// The owner's own code: the `return` its first run takes ([`Scan::walk`], the signal at
    /// its first literal), or its expression body; the timer statements right before that
    /// `return` in its list are [`Scan::timers`]. Then the `return` a run would take with the
    /// signal at its other literal ([`Scan::other`]).
    fn owner(
        &mut self,
        params: &FormalParameters<'a>,
        statements: &[Statement<'a>],
        body: Option<&Expression<'a>>,
    ) {
        self.props = self.props(params);
        let accessors = self.accessors(statements);
        if let Some(body) = body {
            let selected = self.select(Some(body), body.span(), None, &accessors);
            self.taken = selected
                .as_ref()
                .map(|chosen| (body.span(), chosen.returned));
            return self.returned(selected, body.span().start, &[], false, &accessors);
        }
        let first = self.first(statements);
        let truthy = first.map(|held| held.truthy);
        let mut skip = Vec::new();
        let Walked::Returns {
            list,
            index,
            decided,
        } = self.walk(statements, truthy, false, 0, &mut skip, &accessors)
        else {
            return;
        };
        let Statement::ReturnStatement(ret) = &list[index] else {
            return;
        };
        // The branches skipped are disjoint ([`Scan::walk`] never enters one).
        skip.sort_unstable_by_key(|span| span.start);
        // A certain call of the getter, or of a derived accessor that certainly calls it, in
        // the owner's own code before the `return` taken, outside the skipped branches: it
        // runs when the run reaches that `return` ([`Scan::reaches`], below).
        let calls = self.writes.calls;
        let owner = self.owner_id;
        let early = |symbol: SymbolId| {
            calls.uses(symbol).iter().any(|(_, used)| {
                solid_kernel::work::tick();
                used.from == owner
                    && used.certain
                    && matches!(used.kind, UseKind::Call { .. })
                    && used.span.end <= ret.span.start
                    && !skipped(&skip, used.span)
            })
        };
        let read = early(self.getter)
            || accessors
                .keys()
                .any(|&accessor| self.readers.contains(&accessor) && early(accessor));
        self.timers = list[..index]
            .iter()
            .rev()
            .map_while(|statement| match statement {
                Statement::ExpressionStatement(statement) => self.timer(&statement.expression),
                _ => None,
            })
            .collect();
        self.timers.reverse();
        let selected = self.select(ret.argument.as_ref(), ret.span, first, &accessors);
        let taken = selected.as_ref().map(|chosen| chosen.returned);
        self.taken = taken.map(|value| (ret.span, value));
        self.skipped = decided || !skip.is_empty();
        let start = ret
            .argument
            .as_ref()
            .map_or(ret.span.start, |argument| argument.span().start);
        self.returned(selected, start, &skip, decided, &accessors);
        self.read |= read;
        // The setter's uses in the branches the first run skips never run (point 3).
        self.skip.clone_from(&skip);
        let taken_skip = skip;
        let mut skip = Vec::new();
        let other = truthy.map(|truthy| !truthy);
        // The getter then holds the setter's literal ([`Scan::written`]); where it is not
        // found, its own value returned is a primitive only by its operator or a `!`
        // ([`Returned`]), and its nullishness is unknown.
        let held = other.map(|truthy| {
            self.written(statements)
                .filter(|held| held.truthy == truthy)
                .unwrap_or(Held {
                    truthy,
                    nullish: None,
                    safe: false,
                })
        });
        if let Walked::Returns {
            list,
            index,
            decided,
        } = self.walk(statements, other, false, 0, &mut skip, &accessors)
            && let Statement::ReturnStatement(at) = &list[index]
            && let Some(chosen) = self.select(at.argument.as_ref(), at.span, held, &accessors)
        {
            skip.sort_unstable_by_key(|span| span.start);
            // The same `return` past the same branches: the first run's path, which the run
            // was proven to take up to the `return`'s value ([`Scan::returned`], timers
            // included; the getter's reads vouched for whatever value they return).
            let same_path = at.span == ret.span && skip == taken_skip && self.mounted;
            if (at.span != ret.span || Some(chosen.returned) != taken)
                && (same_path || self.reaches(at.span.start, &skip, decided))
            {
                self.other = Some((at.span, chosen.returned));
            }
        }
        if self.mounted {
            self.dead(statements);
        }
    }

    /// Whether a use of the setter at `span`, in `from`'s own code, is late (point 3): in the
    /// own code of a listener of the returned template, or of a function only the host's event
    /// loop runs (`When::Scheduled`: no call of the module's own runs it, and it does not
    /// escape; `outside` only says its holder may be run from outside); or it never runs while
    /// the owner's run is on the stack: in a branch of the returned conditional the run does not
    /// select ([`Scan::unselected`]), or of an `if` the getter decides that it skips
    /// ([`Scan::skip`]), in a branch no run of its `if` selects ([`Scan::dead`]), or in a
    /// function nothing names ([`Scan::idle`]).
    fn late(&self, from: FnId, span: Span) -> bool {
        self.late.contains(&from)
            || matches!(
                self.writes.calls.runs(from).when,
                When::Scheduled(Scheduled::Timer | Scheduled::Microtask)
            )
            || skipped(&self.unselected, span)
            || skipped(&self.skip, span)
            || skipped(&self.dead, span)
            || self.idle.contains(&from)
    }

    /// The branches of the owner's code no run evaluates ([`Dead`]: an `if` whose test is a
    /// primitive literal), found only where a setter use is not late otherwise: one visit of
    /// the owner's statements.
    fn dead(&mut self, statements: &[Statement<'a>]) {
        let early = self
            .setters
            .iter()
            .any(|(&from, uses)| uses.iter().any(|&(span, _)| !self.late(from, span)));
        if !early {
            return;
        }
        let mut dead = Dead { found: Vec::new() };
        for statement in statements {
            dead.visit_statement(statement);
        }
        self.dead = dead.found;
    }

    /// What a run returns from a `return` at `at` whose argument is `value` (`None`: `return;`),
    /// the signal's value of truthiness `truthy` ([`Returned`]): through each `?:`, `&&` or
    /// `||` whose test the getter decides ([`Scan::decided`]), the branch it selects (a
    /// logical's left value where it short-circuits); `safe`: the getter's value is its first
    /// literal, a primitive that renders no element ([`Scan::first`]). `None` where such a test
    /// is met with `truthy` unknown. Each test evaluated on the way reads a value and completes
    /// (a call of the getter, or of a derived accessor whose body is one, through `!`).
    fn select<'b>(
        &self,
        value: Option<&'b Expression<'a>>,
        at: Span,
        held: Option<Held>,
        accessors: &Accessors<'_, 'a>,
    ) -> Option<Selected<'b, 'a>> {
        let Some(mut value) = value.map(Expression::get_inner_expression) else {
            return Some(Selected {
                value: None,
                unselected: Vec::new(),
                returned: Returned {
                    span: at,
                    primitive: true,
                },
                read: false,
                decided: false,
            });
        };
        let mut read = false;
        let mut decided = false;
        let mut unselected = Vec::new();
        loop {
            solid_kernel::work::tick();
            // `??`: the getter's own value on its left, no `!` on the way ([`Scan::plain`]); its
            // nullishness, not its truthiness, selects.
            if let Expression::LogicalExpression(logical) = value
                && logical.operator == LogicalOperator::Coalesce
            {
                if !self.plain(&logical.left, accessors) {
                    break;
                }
                let held = held?;
                let nullish = held.nullish?;
                read |= self.reads(&logical.left);
                decided = true;
                if nullish {
                    value = logical.right.get_inner_expression();
                    continue;
                }
                unselected.push(logical.right.span());
                unselected.sort_unstable_by_key(|span| span.start);
                return Some(Selected {
                    value: None,
                    unselected,
                    returned: Returned {
                        span: logical.left.get_inner_expression().span(),
                        primitive: held.safe,
                    },
                    read,
                    decided,
                });
            }
            let test = match value {
                Expression::ConditionalExpression(conditional) => &conditional.test,
                Expression::LogicalExpression(logical) => &logical.left,
                _ => break,
            };
            let Some(same) = self.decided(test, accessors) else {
                break;
            };
            let Held { truthy, safe, .. } = held?;
            read |= self.reads(test);
            decided = true;
            // The test's truthiness in this run.
            let holds = same == truthy;
            value = match value {
                Expression::ConditionalExpression(conditional) if holds => {
                    unselected.push(conditional.alternate.span());
                    &conditional.consequent
                }
                Expression::ConditionalExpression(conditional) => {
                    unselected.push(conditional.consequent.span());
                    &conditional.alternate
                }
                Expression::LogicalExpression(logical)
                    if holds == (logical.operator == LogicalOperator::And) =>
                {
                    &logical.right
                }
                Expression::LogicalExpression(logical) => {
                    unselected.push(logical.right.span());
                    // The test's own value: falsy past `&&` (`false`, `0`, `""`, `null`), a
                    // boolean through an odd number of `!` (`same` false), else the getter's
                    // value or a boolean.
                    let primitive = logical.operator == LogicalOperator::And || !same || safe;
                    unselected.sort_unstable_by_key(|span| span.start);
                    return Some(Selected {
                        value: None,
                        unselected,
                        returned: Returned {
                            span: logical.left.get_inner_expression().span(),
                            primitive,
                        },
                        read,
                        decided,
                    });
                }
                _ => break,
            }
            .get_inner_expression();
        }
        let primitive = match value {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_) => true,
            Expression::StringLiteral(literal) => literal.value.as_str().is_some_and(inert_text),
            Expression::Identifier(_) => self.writes.global(value) == Some("undefined"),
            _ => false,
        };
        unselected.sort_unstable_by_key(|span| span.start);
        Some(Selected {
            value: Some(value),
            unselected,
            returned: Returned {
                span: value.span(),
                primitive,
            },
            read,
            decided,
        })
    }

    /// Whether evaluating `test` (one [`Scan::decided`] answers) calls the getter: directly, or
    /// through a derived accessor whose body certainly does ([`Scan::readers`]).
    fn reads(&self, test: &Expression<'a>) -> bool {
        read_of(test, self.writes.scoping)
            .is_some_and(|(symbol, _)| symbol == self.getter || self.readers.contains(&symbol))
    }

    /// The signal's first literal ([`Held`]): its `createSignal` call the initializer of a
    /// top-level declarator of the owner, given a primitive literal.
    fn first(&self, statements: &[Statement<'a>]) -> Option<Held> {
        statements.iter().find_map(|statement| {
            let Statement::VariableDeclaration(declaration) = statement else {
                return None;
            };
            declaration.declarations.iter().find_map(|declarator| {
                let Expression::CallExpression(call) =
                    declarator.init.as_ref()?.get_inner_expression()
                else {
                    return None;
                };
                if call.span != self.signal {
                    return None;
                }
                Held::of(call.arguments.first()?.as_expression()?)
            })
        })
    }

    /// The literal every write of the setter writes (`Calls::flips_once`: one and the same
    /// primitive literal, by its text, in every use, each a direct call; so the first found in
    /// the owner's code, where the setter is declared and every use is written), as
    /// [`Held`]: what the getter returns once a write committed. Read only for the other run
    /// ([`Scan::owner`]), once per question: one visit of the owner's statements, stopped at
    /// the first write.
    fn written(&self, statements: &[Statement<'a>]) -> Option<Held> {
        let mut find = Written {
            writes: self.writes,
            setter: self.setter,
            found: None,
            done: false,
        };
        for statement in statements {
            if find.done {
                break;
            }
            find.visit_statement(statement);
        }
        find.found
    }

    /// Whether `test`'s value is the getter's own (no `!` on the way, so its nullishness is
    /// the getter's): a call of the getter, or of one of `accessors` whose body is one
    /// (parentheses and TypeScript's wrappers aside).
    fn plain(&self, test: &Expression<'a>, accessors: &Accessors<'_, 'a>) -> bool {
        let scoping = self.writes.scoping;
        let call = |expression: &Expression<'a>| {
            matches!(
                expression.get_inner_expression(),
                Expression::CallExpression(_)
            )
            .then(|| read_of(expression, scoping))
            .flatten()
            .map(|(symbol, _)| symbol)
        };
        match call(test) {
            Some(symbol) if symbol == self.getter => true,
            Some(symbol) => accessors
                .get(&symbol)
                .is_some_and(|body| call(body) == Some(self.getter)),
            None => false,
        }
    }

    /// The owner's props parameter: its first, a plain binding with no default, whose every
    /// use reads a member of it (a member read, a member call, `typeof`): never written,
    /// passed on (`merge(props)`, `omit(props)`, `keep(props)`), aliased or spread. The
    /// object the unseen caller's render passed (Solid 2.0.4's `createComponent` hands it on
    /// as is).
    fn props(&self, params: &FormalParameters<'a>) -> Option<SymbolId> {
        let param = params.items.first()?;
        let BindingPattern::BindingIdentifier(binding) = &param.pattern else {
            return None;
        };
        let symbol = binding.symbol_id.get()?;
        let calls = self.writes.calls;
        (param.initializer.is_none()
            && calls.uses(symbol).iter().all(|(_, used)| {
                matches!(
                    used.kind,
                    UseKind::Member { write: false }
                        | UseKind::MemberEscape
                        | UseKind::MethodCall
                        | UseKind::Typeof
                )
            }))
        .then_some(symbol)
    }

    /// The owner's derived accessors (fact C7, [`derived_accessor`]: a `const` arrow with no
    /// parameter whose body is a plain expression) declared by its top-level statements, each
    /// of whose uses is a direct call in the owner's own code, outside a foreign component's
    /// props, where the binding is initialized ([`initialized`]): each call runs its body
    /// there, during the owner's run or in what its template evaluates, and nowhere else.
    ///
    /// Also the functions nothing names ([`Scan::idle`]): one held by a top-level declaration
    /// of the owner (a declarator's binding, a function declaration) whose binding has no
    /// reference at all, that does not escape, and that no site of the module runs. Nothing
    /// creates a reference to it, so nothing calls it: its reads and writes never run.
    fn accessors<'b>(&mut self, statements: &'b [Statement<'a>]) -> Accessors<'b, 'a> {
        let writes = self.writes;
        let calls = writes.calls;
        let idle = |symbol: Option<SymbolId>| {
            let symbol = symbol?;
            let function = calls.bound(symbol)?;
            (calls.canonical(symbol) == symbol
                && writes.scoping.get_resolved_reference_ids(symbol).is_empty()
                && !calls.escapes(function)
                && calls.sites(function).is_empty())
            .then_some(function)
        };
        let mut found = FxHashMap::default();
        for statement in statements {
            solid_kernel::work::tick();
            let declaration = match statement {
                Statement::VariableDeclaration(declaration) => declaration,
                Statement::FunctionDeclaration(function) => {
                    let symbol = function.id.as_ref().and_then(|id| id.symbol_id.get());
                    self.idle.extend(idle(symbol));
                    continue;
                }
                _ => continue,
            };
            for declarator in &declaration.declarations {
                if let BindingPattern::BindingIdentifier(binding) = &declarator.id {
                    self.idle.extend(idle(binding.symbol_id.get()));
                }
            }
            if declaration.kind != VariableDeclarationKind::Const {
                continue;
            }
            for declarator in &declaration.declarations {
                solid_kernel::work::tick();
                let Some((symbol, body)) = derived_accessor(writes.scoping, calls, declarator)
                else {
                    continue;
                };
                let (Some(function), uses) = (calls.bound(symbol), calls.uses(symbol)) else {
                    continue;
                };
                if uses.iter().all(|(_, used)| {
                    matches!(used.kind, UseKind::Call { .. })
                        && used.from == self.owner_id
                        && !used.props
                        && initialized(calls, used.span, declarator.span, self.owner_id)
                }) {
                    self.derived.insert(function);
                    if self.certain.contains(&function) {
                        self.readers.insert(symbol);
                    }
                    found.insert(symbol, body);
                }
            }
        }
        found
    }

    /// Follows a run of `list` ([`Walked`]): each `if` whose test reads the getter directly,
    /// or through one of `accessors` ([`Scan::decided`]), takes the branch the getter's value
    /// (`truthy`) selects, the other added to `skip` (the run does not evaluate it); every
    /// other statement is left to the completion question ([`Scan::reaches`]), which declines
    /// any `return`, `throw` or loop it holds. Sound because every read of the getter during
    /// the run sees its first literal: every write is late ([module documentation](self)).
    fn walk<'b>(
        &self,
        list: &'b [Statement<'a>],
        truthy: Option<bool>,
        decided: bool,
        depth: usize,
        skip: &mut Vec<Span>,
        accessors: &Accessors<'_, 'a>,
    ) -> Walked<'b, 'a> {
        if depth > NESTED {
            return Walked::Unknown;
        }
        for (index, statement) in list.iter().enumerate() {
            solid_kernel::work::tick();
            let branch = match statement {
                Statement::ReturnStatement(_) => {
                    return Walked::Returns {
                        list,
                        index,
                        decided,
                    };
                }
                Statement::IfStatement(branch) => branch,
                _ => continue,
            };
            let Some(same) = self.decided(&branch.test, accessors) else {
                continue;
            };
            let Some(truthy) = truthy else {
                return Walked::Unknown;
            };
            let (taken, not) = if same == truthy {
                (Some(&branch.consequent), branch.alternate.as_ref())
            } else {
                (branch.alternate.as_ref(), Some(&branch.consequent))
            };
            skip.extend(not.map(GetSpan::span));
            let Some(taken) = taken else {
                continue;
            };
            let inner = match taken {
                Statement::BlockStatement(block) => &block.body[..],
                single => std::slice::from_ref(single),
            };
            match self.walk(inner, Some(truthy), true, depth + 1, skip, accessors) {
                Walked::Through => {}
                other => return other,
            }
        }
        Walked::Through
    }

    /// Whether `test` reads the getter directly ([`read_of`]: `getter()`, `!getter()`,
    /// `!!getter()`...), or through one of `accessors` whose body does (`on()`, `!on()`,
    /// `!!on()`...): `Some(true)` when the
    /// test's truthiness is the getter's value's, `Some(false)` when it is the other.
    fn decided(&self, test: &Expression<'a>, accessors: &Accessors<'_, 'a>) -> Option<bool> {
        let scoping = self.writes.scoping;
        let (symbol, negated) = read_of(test, scoping)?;
        if symbol == self.getter {
            return Some(!negated);
        }
        let body = accessors.get(&symbol)?;
        let (read, inner) = read_of(body, scoping)?;
        (read == self.getter).then_some(negated == inner)
    }

    /// Whether the owner's run reaches `from` with everything before it completing normally,
    /// `skip` aside (the branches the getter's first literal does not take): the mode facts
    /// prove it runs (`Run::Runs`; past a skipped branch or inside a `decided` one, not
    /// `Run::Never`), and
    /// `Oracle::completes_vouched` (F1) answers `Completes` from the owner's entry (its
    /// invocation is `executes`' at the signal's call), vouching for the getter's calls, the
    /// props parameter's members ([`Scan::vouched`]), and the calls of its derived accessors.
    fn reaches(&self, from: u32, skip: &[Span], decided: bool) -> bool {
        let writes = self.writes;
        let run = (writes.oracle.reach)(Span::empty(from));
        // Past a branch the run skips, the mode facts may say `Maybe` (they do not decide the
        // getter); what they leave open the completion question declines (a `return`, a
        // `throw`, a loop), but what never runs.
        if !(if decided || !skip.is_empty() {
            run != Run::Never
        } else {
            run == Run::Runs
        }) {
            return false;
        }
        let owner = self.owner_id;
        let via = |of: FnId| (of == owner).then_some((FnId::MODULE, u32::MAX));
        let read = |read: Read| self.vouched(read);
        let inline = |function: FnId| self.derived.contains(&function);
        writes.oracle.completes_vouched(
            writes.completion,
            Upto {
                function: owner,
                start: from,
                end: from,
            },
            &via,
            writes.ask,
            &Vouch {
                read: &read,
                inline: &inline,
                skip,
            },
        ) == Completes::Completes
    }

    /// The reads [`Scan::reaches`] vouches for:
    ///
    /// - `getter()`: a proven `createSignal`'s accessor (`Calls::flips_once`: one primitive
    ///   literal, no options; a `const` of a tuple nothing writes, so the module cannot replace
    ///   it), called with no argument. Solid 2.0.4's `read` of a plain signal returns its value:
    ///   it throws only for a pending or errored node (an async computation's), never a
    ///   signal's whose every write is a primitive literal; a body's read in development only
    ///   warns (`STRICT_READ_UNTRACKED`). `solid_equiv`'s `writes` runs it in both builds.
    /// - `props.name`: a static member of the owner's props parameter ([`Scan::props`]). Solid
    ///   2.0.4 hands the caller's props object to the component as is, in both builds (no
    ///   proxy of its own); its getters are the caller's JSX expressions, or `merge`'s and
    ///   `omit`'s over them, which read the caller's values: one that throws is the unseen
    ///   caller's (the owner's premise). The module itself never writes the binding or a
    ///   member of it.
    fn vouched(&self, read: Read) -> bool {
        match read {
            Read::Call(symbol) => symbol == self.getter,
            Read::Member(symbol) => {
                let props = Some(symbol) == self.props;
                if props {
                    self.vouched_props.set(true);
                }
                props
            }
        }
    }

    /// `setTimeout(fn)`, `setTimeout(fn, n)` or `queueMicrotask(fn)`, `fn` written in place and
    /// writing the setter at its top level: the callback, and the call's start. Its evaluation
    /// completes normally (the host's timer, a function literal, a numeric literal).
    fn timer(&self, expression: &Expression<'a>) -> Option<(FnId, u32)> {
        let writes = self.writes;
        let Expression::CallExpression(call) = expression.get_inner_expression() else {
            return None;
        };
        let name = writes.global(&call.callee);
        let delay = match call.arguments.get(1) {
            None => true,
            Some(Argument::NumericLiteral(delay)) => {
                name == Some("setTimeout") && (0.0..=DELAY).contains(&delay.value)
            }
            Some(_) => false,
        };
        let callback = call.arguments.first().and_then(Argument::as_expression)?;
        match writes.literal(callback, self.setter) {
            Some((function, true))
                if !call.optional
                    && matches!(name, Some("setTimeout" | "queueMicrotask"))
                    && call.arguments.len() <= 2
                    && delay =>
            {
                Some((function, call.span.start))
            }
            _ => None,
        }
    }

    /// The owner's returned value ([`Scan::select`]: the branch of a returned conditional the
    /// signal selects): a native element or a fragment of them, whose template is one nothing
    /// reaches into ([`Template`]), or a primitive ([`Returned::primitive`]: no template),
    /// reached by the run ([`Scan::reaches`]) at `start` (the `return`'s argument, before any
    /// test [`Scan::select`] read), or at the start of the timer statements right before it
    /// (each completes normally).
    fn returned(
        &mut self,
        selected: Option<Selected<'_, 'a>>,
        start: u32,
        skip: &[Span],
        decided: bool,
        accessors: &Accessors<'_, 'a>,
    ) {
        let Some(mut selected) = selected else {
            self.timers.clear();
            return;
        };
        self.unselected = std::mem::take(&mut selected.unselected);
        // A branch the getter selects is one the mode facts do not decide (`Maybe`), as an
        // `if`'s it decides is ([`Scan::skipped`]).
        self.skipped |= selected.decided;
        let writes = self.writes;
        let mut template = Template {
            writes,
            accessors,
            getter: self.getter,
            readers: &self.readers,
            sure: true,
            reads: false,
            setter: self.setter,
            late: Vec::new(),
            calm: true,
            listeners: 0,
            quiet: true,
            dialogs: Vec::new(),
            bodies: FxHashMap::default(),
        };
        let roots: Vec<&JSXElement<'a>> = match selected.value {
            _ if selected.returned.primitive => Vec::new(),
            Some(Expression::JSXElement(element)) => {
                template.element(element);
                vec![element]
            }
            Some(Expression::JSXFragment(fragment)) => {
                template.children(&fragment.children);
                fragment
                    .children
                    .iter()
                    .filter_map(|child| match child {
                        JSXChild::Element(element) => Some(&**element),
                        _ => None,
                    })
                    .collect()
            }
            _ => {
                self.timers.clear();
                return;
            }
        };
        if !template.calm {
            self.timers.clear();
            return;
        }
        self.late.extend(template.late.iter().copied());
        let from = self.timers.first().map_or(start, |&(_, timer)| timer);
        if !self.reaches(from, skip, decided) {
            self.timers.clear();
            return;
        }
        self.mounted = true;
        self.read |= template.reads || selected.read;
        // A listener only alone in a quiet template: any other may stop the pointer's event
        // first (remove, hide or disable the element; cancel `pointerdown`), with or without
        // a user.
        if template.listeners != 1 || !template.quiet {
            return;
        }
        self.dialogs = template.dialogs;
        let mut path = Vec::new();
        self.listener = roots.iter().any(|root| self.fired(root, &mut path, start));
    }

    /// Whether a pointer listener of `element` or a static descendant's fires a write
    /// ([module documentation](self), point 4), `path` its template ancestors.
    fn fired<'e>(
        &self,
        element: &'e JSXElement<'a>,
        path: &mut Vec<&'e JSXOpeningElement<'a>>,
        start: u32,
    ) -> bool {
        solid_kernel::work::tick();
        let opening = &element.opening_element;
        if !renders(opening) {
            return false;
        }
        for item in &opening.attributes {
            let JSXAttributeItem::Attribute(attribute) = item else {
                continue;
            };
            let JSXAttributeName::Identifier(name) = &attribute.name else {
                continue;
            };
            let name = name.name.as_str();
            // Every `dialog` of the template the element or one of its ancestors: an open one
            // elsewhere may lie over it.
            let covered = self.dialogs.iter().any(|&dialog| {
                opening.span != dialog && path.iter().all(|ancestor| ancestor.span != dialog)
            });
            if !listed(POINTER, name) || covered || !sized(element) {
                continue;
            }
            let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
                continue;
            };
            let Some((function, true)) = container
                .expression
                .as_expression()
                .and_then(|value| self.writes.literal(value, self.setter))
            else {
                continue;
            };
            if self
                .writes
                .fires(&self.setters, function, self.owner_id, start, self.skipped)
            {
                return true;
            }
        }
        if leaf(opening) {
            return false;
        }
        path.push(opening);
        let fired = element.children.iter().any(|child| match child {
            JSXChild::Element(child) => self.fired(child, path, start),
            _ => false,
        });
        path.pop();
        fired
    }
}

/// Parameters that bind the arguments as they are and run nothing: each a plain name, with no
/// default (`x = boom()` runs when Solid passes no value), no pattern (`({ a })` throws on
/// `null`), no rest and no decorator: an allowlist.
fn plain_parameters(params: &FormalParameters<'_>) -> bool {
    params.rest.is_none()
        && params.items.iter().all(|param| {
            solid_kernel::work::tick();
            param.initializer.is_none()
                && param.decorators.is_empty()
                && matches!(param.pattern, BindingPattern::BindingIdentifier(_))
        })
}

/// A data literal: a primitive literal, a template literal with no expression, a negated
/// number, an array of data literals, or an object of them under static keys (no spread, no
/// method, no getter): nothing in it runs code, now or when read.
fn data(expression: &Expression<'_>) -> bool {
    solid_kernel::work::tick();
    match expression.get_inner_expression() {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        Expression::UnaryExpression(unary) => {
            unary.operator == oxc_syntax::operator::UnaryOperator::UnaryNegation
                && matches!(unary.argument, Expression::NumericLiteral(_))
        }
        Expression::ArrayExpression(array) => array
            .elements
            .iter()
            .all(|element| element.as_expression().is_some_and(data)),
        Expression::ObjectExpression(object) => object.properties.iter().all(|property| {
            matches!(property, ObjectPropertyKind::ObjectProperty(property)
                if !property.shorthand
                    && matches!(
                        property.key,
                        PropertyKey::StaticIdentifier(_)
                            | PropertyKey::StaticStringLiteral(_)
                            | PropertyKey::StaticNumericLiteral(_)
                    )
                    && data(&property.value))
        }),
        _ => false,
    }
}

/// The binary operators a calm template may apply to two primitives ([`Template::expression`]):
/// `+` and the comparisons. On primitives that are neither BigInts nor symbols none runs code
/// or throws; on an object each may call its `valueOf`, `toString` or `Symbol.toPrimitive`.
fn calm_operator(operator: BinaryOperator) -> bool {
    matches!(
        operator,
        BinaryOperator::Addition
            | BinaryOperator::Equality
            | BinaryOperator::Inequality
            | BinaryOperator::StrictEquality
            | BinaryOperator::StrictInequality
            | BinaryOperator::LessThan
            | BinaryOperator::LessEqualThan
            | BinaryOperator::GreaterThan
            | BinaryOperator::GreaterEqualThan
    )
}

/// Whether a tag is one of [`LEAVES`]: drawn, its content not.
fn leaf(element: &JSXOpeningElement<'_>) -> bool {
    matches!(&element.name, JSXElementName::Identifier(tag) if listed(LEAVES, tag.name.as_str()))
}

/// Whether a box a pointer reaches is drawn for `element` whatever the page's style: a control
/// the browser sizes, or text in its drawn content (each element on the way one that renders,
/// not a leaf's content).
fn sized(element: &JSXElement<'_>) -> bool {
    let JSXElementName::Identifier(tag) = &element.opening_element.name else {
        return false;
    };
    if matches!(
        tag.name.as_str(),
        "button" | "canvas" | "input" | "meter" | "progress" | "textarea"
    ) {
        return true;
    }
    element.children.iter().any(|child| match child {
        JSXChild::Text(text) => !text.value.trim().is_empty(),
        JSXChild::Element(child) => renders(&child.opening_element) && sized(child),
        _ => false,
    })
}

/// The name of an attribute item, when not namespaced.
fn name<'b>(item: &'b JSXAttributeItem<'_>) -> Option<&'b str> {
    match item {
        JSXAttributeItem::Attribute(attribute) => match &attribute.name {
            JSXAttributeName::Identifier(name) => Some(name.name.as_str()),
            JSXAttributeName::NamespacedName(_) => None,
        },
        JSXAttributeItem::SpreadAttribute(_) => None,
    }
}

/// Whether an element renders and a pointer reaches it ([`RENDERS`], [`UNREACHED`]); HTML's
/// attribute names in any case (`HIDDEN`, `TYPE`).
fn renders(element: &JSXOpeningElement<'_>) -> bool {
    let JSXElementName::Identifier(tag) = &element.name else {
        return false;
    };
    // The attribute's static value: `Some(None)` when dynamic, or written more than once.
    let static_value = |wanted: &str| {
        let mut found = element.attributes.iter().filter_map(|item| match item {
            JSXAttributeItem::Attribute(attribute)
                if name(item).is_some_and(|name| name.eq_ignore_ascii_case(wanted)) =>
            {
                Some(match &attribute.value {
                    None => Some(""),
                    Some(JSXAttributeValue::StringLiteral(literal)) => literal.value.as_str(),
                    _ => None,
                })
            }
            _ => None,
        });
        let first = found.next()?;
        Some(if found.next().is_some() { None } else { first })
    };
    let tag = tag.name.as_str();
    let rendered = match tag {
        "dialog" => static_value("open").is_some_and(|open| open.is_some()),
        "input" => static_value("type").is_none_or(|kind| {
            kind.is_some_and(|kind| listed(INPUT_TYPES, &kind.to_ascii_lowercase()))
        }),
        _ => listed(RENDERS, tag),
    };
    rendered
        && !element.attributes.iter().any(|item| {
            name(item).is_some_and(|name| listed(UNREACHED, &name.to_ascii_lowercase()))
        })
}

/// The owner's returned template, checked calm: native elements (lower-case, no `-`, not a
/// universal renderer's) with no `ref`, no namespaced attribute (`use:`, `on:`, `attr:`...),
/// no spread; each attribute bare, a string, an `on…` listener written in place, or a calm
/// expression; each child text, such an element or fragment, or a calm expression: a primitive
/// literal, a template of calm parts, `!`, `?:`, `&&`, `||`, `??`, `+` or a comparison of two
/// primitives ([`calm_operator`]), a call with no argument of a source whose every value is a
/// primitive literal (`Calls::range`), or calm JSX. Nothing in it runs code that could reach
/// an element, dispatch an event or throw.
struct Template<'t, 'w, 'a> {
    writes: &'t Writes<'w, 'a>,
    /// The owner's derived accessors ([`Scan::accessors`]): a call of one evaluates its body.
    accessors: &'t Accessors<'t, 'a>,
    getter: SymbolId,
    /// [`Scan::readers`].
    readers: &'t FxHashSet<SymbolId>,
    /// What is being visited is evaluated whenever the template is: in no branch of a `?:`,
    /// and not the right side of `&&`, `||` or `??`.
    sure: bool,
    /// A child expression, or an attribute's expression ([`EVALUATED`]), evaluated
    /// whenever the template is calls the getter first thing ([`Template::first_read`]): Solid
    /// 2.0.4 computes each child's and each attribute's value as it creates the template, in
    /// the owner's run (module documentation, point 1; `solid_equiv`'s `writes` shows the value
    /// it read).
    reads: bool,
    setter: SymbolId,
    /// The listeners written in place in it.
    late: Vec<FnId>,
    calm: bool,
    /// Its `on…` attributes, of any event (any case).
    listeners: usize,
    /// Every tag one of [`RENDERS`], [`QUIET_TAGS`] or `dialog`, every attribute one of
    /// [`QUIET_ATTRIBUTES`], `aria-…`, `data-…` or a listener.
    quiet: bool,
    /// Its `dialog`s.
    dialogs: Vec<Span>,
    /// Whether each derived accessor's body walked so far is calm, and whether its value is
    /// always a primitive ([`Template::expression`]).
    bodies: FxHashMap<SymbolId, (bool, bool)>,
}

impl<'a> Template<'_, '_, 'a> {
    fn element(&mut self, element: &JSXElement<'a>) {
        solid_kernel::work::tick();
        let opening = &element.opening_element;
        let native = match &opening.name {
            JSXElementName::Identifier(tag) => {
                let tag = tag.name.as_str();
                tag.starts_with(|first: char| first.is_ascii_lowercase())
                    && !tag.contains('-')
                    && !listed(UNCALM, tag)
                    && (self.writes.native)(tag)
            }
            _ => false,
        };
        if !native {
            self.calm = false;
            return;
        }
        if let JSXElementName::Identifier(tag) = &opening.name {
            let tag = tag.name.as_str();
            if tag == "dialog" {
                self.dialogs.push(opening.span);
            }
            self.quiet &= tag == "dialog" || listed(RENDERS, tag) || listed(QUIET_TAGS, tag);
        }
        // Each name's last attribute: the compiler drops the earlier ones ([`EVALUATED`]).
        let mut last: FxHashMap<&str, usize> = FxHashMap::default();
        for (index, item) in opening.attributes.iter().enumerate() {
            solid_kernel::work::tick();
            if let JSXAttributeItem::Attribute(attribute) = item
                && let JSXAttributeName::Identifier(name) = &attribute.name
            {
                last.insert(name.name.as_str(), index);
            }
        }
        for (index, item) in opening.attributes.iter().enumerate() {
            let JSXAttributeItem::Attribute(attribute) = item else {
                self.calm = false;
                return;
            };
            let JSXAttributeName::Identifier(name) = &attribute.name else {
                self.calm = false;
                return;
            };
            let name = name.name.as_str();
            let listener = name
                .get(..2)
                .is_some_and(|on| on.eq_ignore_ascii_case("on"));
            let lower = name.to_ascii_lowercase();
            self.listeners += usize::from(listener);
            self.quiet &= listener
                || listed(QUIET_ATTRIBUTES, &lower)
                || lower.starts_with("aria-")
                || lower.starts_with("data-");
            match &attribute.value {
                // In-place style anywhere (an overlay may cover the listener's element).
                _ if name.eq_ignore_ascii_case("style") => self.calm = false,
                None | Some(JSXAttributeValue::StringLiteral(_)) => self.calm &= name != "ref",
                Some(JSXAttributeValue::ExpressionContainer(container)) => {
                    let Some(value) = container.expression.as_expression() else {
                        continue;
                    };
                    if name == "ref" {
                        self.calm = false;
                    } else if listener {
                        // Late only for a pointer's events: a user fires them, never the
                        // element's creation (a mutation event, `onLoad`, `onFocus`...).
                        match self.writes.literal(value, self.setter) {
                            Some((function, _)) if listed(POINTER, name) => {
                                self.late.push(function);
                            }
                            Some(_) => {}
                            None => self.calm = false,
                        }
                    } else {
                        // The attribute's own first read counts where the element is always
                        // created and the compiler evaluates it there ([`EVALUATED`]); JSX
                        // inside its value does not.
                        let evaluated = (listed(EVALUATED, name)
                            || name.starts_with("aria-")
                            || name.starts_with("data-"))
                            && last.get(name) == Some(&index);
                        self.reads |= self.sure && evaluated && self.first_read(value);
                        let sure = std::mem::replace(&mut self.sure, false);
                        self.expression(value);
                        self.sure = sure;
                    }
                }
                Some(_) => self.calm = false,
            }
        }
        // A void element's children are dropped unevaluated in every build (#282): none is a
        // read.
        let void = matches!(&opening.name, JSXElementName::Identifier(tag)
            if solid_html::is_void_element(tag.name.as_str()));
        let sure = self.sure;
        self.sure = sure && !void;
        self.children(&element.children);
        self.sure = sure;
    }

    fn children(&mut self, children: &[JSXChild<'a>]) {
        for child in children {
            match child {
                JSXChild::Text(_) => {}
                JSXChild::Element(element) => self.element(element),
                JSXChild::Fragment(fragment) => self.children(&fragment.children),
                JSXChild::ExpressionContainer(container) => {
                    if let Some(value) = container.expression.as_expression() {
                        self.reads |= self.sure && self.first_read(value);
                        self.expression(value);
                    }
                }
                JSXChild::Spread(_) => self.calm = false,
            }
        }
    }

    /// Walks a calm expression ([`Template`]), clearing `calm` where it is not one; returns
    /// whether its value is always a primitive (never an object: a primitive literal, a string
    /// built by a template, a boolean from `!` or a comparison, a call of a source whose every
    /// value is a primitive literal, `Calls::range`; never a BigInt or a symbol), which is what
    /// [`calm_operator`]'s operands must be: converting one runs no code and never throws.
    fn expression(&mut self, expression: &Expression<'a>) -> bool {
        solid_kernel::work::tick();
        match expression.get_inner_expression() {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => true,
            Expression::TemplateLiteral(template) => {
                template.expressions.iter().for_each(|part| {
                    self.expression(part);
                });
                true
            }
            Expression::UnaryExpression(unary)
                if unary.operator == oxc_syntax::operator::UnaryOperator::LogicalNot =>
            {
                self.expression(&unary.argument);
                true
            }
            // Both operands primitives: `+` adds or concatenates, a comparison compares, and
            // neither calls `valueOf` or `toString` nor throws (no BigInt beside a number, no
            // symbol). An object's operand may run its methods: not calm.
            Expression::BinaryExpression(binary) if calm_operator(binary.operator) => {
                let left = self.expression(&binary.left);
                let right = self.expression(&binary.right);
                self.calm &= left && right;
                true
            }
            Expression::LogicalExpression(logical) => {
                let left = self.expression(&logical.left);
                let sure = std::mem::replace(&mut self.sure, false);
                let right = self.expression(&logical.right);
                self.sure = sure;
                left && right
            }
            Expression::ConditionalExpression(conditional) => {
                self.expression(&conditional.test);
                let sure = std::mem::replace(&mut self.sure, false);
                let consequent = self.expression(&conditional.consequent);
                let alternate = self.expression(&conditional.alternate);
                self.sure = sure;
                consequent && alternate
            }
            Expression::CallExpression(call) if !call.optional && call.arguments.is_empty() => {
                let symbol = self.writes.symbol(&call.callee);
                if symbol.is_some_and(|source| self.writes.calls.range(source).is_some()) {
                    return true;
                }
                // A derived accessor's call: its body, evaluated there (a plain expression,
                // calling no other accessor: `evaluation::derived_accessor`), walked once
                // ([`Template::bodies`]: it holds no JSX, so it changes nothing but `calm`).
                let accessors = self.accessors;
                let Some((symbol, body)) =
                    symbol.and_then(|symbol| Some((symbol, accessors.get(&symbol)?)))
                else {
                    self.calm = false;
                    return false;
                };
                let (calm, primitive) = match self.bodies.get(&symbol) {
                    Some(&body) => body,
                    None => {
                        let outer = std::mem::replace(&mut self.calm, true);
                        let primitive = self.expression(body);
                        let calm = std::mem::replace(&mut self.calm, outer);
                        self.bodies.insert(symbol, (calm, primitive));
                        (calm, primitive)
                    }
                };
                self.calm &= calm;
                primitive
            }
            Expression::JSXElement(element) => {
                self.element(element);
                false
            }
            Expression::JSXFragment(fragment) => {
                self.children(&fragment.children);
                false
            }
            _ => {
                self.calm = false;
                false
            }
        }
    }

    /// Whether evaluating `expression` calls the getter before anything else it might skip:
    /// `getter()`, or a call of a derived accessor whose body certainly does
    /// ([`Scan::readers`]); through `!`, a `?:`'s test, the left side of `&&`, `||` or `??`,
    /// any part of a template literal, and either operand of a [`calm_operator`] (a calm
    /// template's parts all complete).
    fn first_read(&self, expression: &Expression<'a>) -> bool {
        solid_kernel::work::tick();
        match expression.get_inner_expression() {
            Expression::CallExpression(call) if !call.optional && call.arguments.is_empty() => self
                .writes
                .symbol(&call.callee)
                .is_some_and(|symbol| symbol == self.getter || self.readers.contains(&symbol)),
            Expression::UnaryExpression(unary)
                if unary.operator == oxc_syntax::operator::UnaryOperator::LogicalNot =>
            {
                self.first_read(&unary.argument)
            }
            Expression::ConditionalExpression(conditional) => self.first_read(&conditional.test),
            Expression::LogicalExpression(logical) => self.first_read(&logical.left),
            // Both operands always evaluated, each completing (calm).
            Expression::BinaryExpression(binary) if calm_operator(binary.operator) => {
                self.first_read(&binary.left) || self.first_read(&binary.right)
            }
            Expression::TemplateLiteral(template) => template
                .expressions
                .iter()
                .any(|part| self.first_read(part)),
            _ => false,
        }
    }
}

impl<'a> Sweep<'_, '_, '_, 'a> {
    /// An argument of a call of one of Solid's imports that does nothing, when or wherever
    /// Solid runs it: a function literal (neither `async` nor a generator) whose parameters
    /// are plain names ([`plain_parameters`]: no default, pattern or rest, which run code or
    /// throw as Solid calls it) and whose body is pure (`Oracle`, F1: no call, no member read,
    /// no global; `() => 0`, `(v) => {}`), or a data literal ([`data`]). An effect's halves, a
    /// memo's compute, an `onSettled` callback: none can install a hook, reach an element or
    /// throw at the first flush.
    fn harmless(&self, argument: &Argument<'a>) -> bool {
        let Some(expression) = argument.as_expression() else {
            return false;
        };
        let oracle = self.writes.oracle;
        match expression.get_inner_expression() {
            Expression::ArrowFunctionExpression(arrow) => {
                !arrow.r#async
                    && plain_parameters(&arrow.params)
                    && match arrow.get_expression() {
                        Some(body) => oracle.expression(body).is_pure(),
                        None => arrow
                            .body
                            .as_function_body()
                            .is_some_and(|body| oracle.body(body).is_pure()),
                    }
            }
            Expression::FunctionExpression(function) => {
                !function.r#async
                    && !function.generator
                    && plain_parameters(&function.params)
                    && function
                        .body
                        .as_ref()
                        .is_some_and(|body| oracle.body(body).is_pure())
            }
            other => data(other),
        }
    }
}

/// Reads the owner's code when `function` is the owner ([`Scan::owner`]): `true` when it is.
fn read_owner<'a>(scan: &mut Scan<'_, '_, 'a>, function: &Function<'a>) -> bool {
    if function.node_id() != scan.owner {
        return false;
    }
    if let Some(body) = &function.body {
        scan.owner(&function.params, &body.statements, None);
    }
    true
}

/// [`read_owner`], for an arrow function.
fn read_owner_arrow<'a>(scan: &mut Scan<'_, '_, 'a>, arrow: &ArrowFunctionExpression<'a>) -> bool {
    if arrow.node_id() != scan.owner {
        return false;
    }
    let statements = arrow
        .body
        .as_function_body()
        .map(|body| &body.statements[..]);
    scan.owner(
        &arrow.params,
        statements.unwrap_or_default(),
        arrow.get_expression(),
    );
    true
}

impl<'a> Locate<'_, '_, '_, 'a> {
    /// Whether the node at `span` may hold the owner: it starts at or before the owner's start,
    /// and ends after it (AST spans nest).
    fn holds(&self, span: Span) -> bool {
        span.start <= self.at && self.at < span.end
    }

    /// The one of `items` (in source order, disjoint) that may hold the owner, by bisection.
    fn bisect<'i, T: GetSpan>(&self, items: &'i [T]) -> Option<&'i T> {
        let after = items.partition_point(|item| item.span().start <= self.at);
        let item = &items[after.checked_sub(1)?];
        self.holds(item.span()).then_some(item)
    }
}

impl<'a> Visit<'a> for Locate<'_, '_, '_, 'a> {
    fn enter_node(&mut self, _: AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_program(&mut self, program: &Program<'a>) {
        if let Some(statement) = self.bisect(&program.body) {
            self.visit_statement(statement);
        }
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if self.holds(statement.span()) {
            walk::walk_statement(self, statement);
        }
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if let Some(declarator) = self.bisect(&declaration.declarations) {
            self.visit_variable_declarator(declarator);
        }
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if self.holds(expression.span()) {
            walk::walk_expression(self, expression);
        }
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if self.holds(function.span) && !read_owner(self.scan, function) {
            walk::walk_function(self, function, flags);
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        if self.holds(arrow.span) && !read_owner_arrow(self.scan, arrow) {
            walk::walk_arrow_function_expression(self, arrow);
        }
    }
}

impl<'a> Visit<'a> for Sweep<'_, '_, '_, 'a> {
    fn enter_node(&mut self, _: AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if let Some(scan) = self.owner.as_deref_mut() {
            read_owner(scan, function);
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        if let Some(scan) = self.owner.as_deref_mut() {
            read_owner_arrow(scan, arrow);
        }
        walk::walk_arrow_function_expression(self, arrow);
    }

    /// A call of one of Solid's imports: each argument a function literal that runs no code
    /// or a data literal ([`Sweep::harmless`]); `merge` and `omit` make props of the module's.
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Some(solid) = self
            .writes
            .symbol(&call.callee)
            .and_then(|symbol| self.solid.get(&symbol).copied())
        {
            self.passes |= solid.props;
            self.touched |= !call
                .arguments
                .iter()
                .all(|argument| self.harmless(argument));
        }
        let callee = self
            .callee
            .replace(call.callee.get_inner_expression().span());
        walk::walk_call_expression(self, call);
        self.callee = callee;
    }

    /// `import(…)`: any module, Solid's hooks included.
    fn visit_import_expression(&mut self, expression: &ImportExpression<'a>) {
        self.touched = true;
        walk::walk_import_expression(self, expression);
    }

    /// `this`: a listener's element, a classic script's global object.
    fn visit_this_expression(&mut self, _: &ThisExpression) {
        self.touched = true;
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let name = identifier.name.as_str();
        let reference = identifier
            .reference_id
            .get()
            .map(|reference| self.writes.scoping.get_reference(reference));
        let symbol = reference.and_then(|reference| reference.symbol_id());
        let global = reference.is_some_and(|reference| reference.symbol_id().is_none());
        let value = reference.is_some_and(|reference| reference.is_value());
        // One of the names but a host timer called by its global name; the global object
        // reached; a global `on…` handler (`onclick = …` sets the window's); any global read
        // as a value but [`SAFE_GLOBALS`] (a named element, an observer, a prototype).
        let callee = self.callee == Some(identifier.span);
        let timer = listed(TIMERS, name) && global && callee;
        self.touched |= (listed(NAMES, name) && !timer)
            || (global && (listed(GLOBAL_OBJECTS, name) || handler(name)))
            || (global && value && !timer && !listed(SAFE_GLOBALS, name));
        // One of Solid's imports called, or a tag; never passed or kept (its calls would run
        // unchecked).
        if let Some(solid) = symbol.and_then(|symbol| self.solid.get(&symbol)) {
            self.touched |= !(callee || self.tag || solid.value);
        }
    }

    fn visit_binding_identifier(&mut self, identifier: &BindingIdentifier<'a>) {
        let name = identifier.name.as_str();
        self.touched |= listed(NAMES, name) || listed(HANDLES, name);
    }

    /// A member or key: one of the names, an `on…` handler property (`el.onclick = …`), or one
    /// through which an element reaches another ([`HANDLES`]: `props.children`, `parentNode`).
    fn visit_identifier_name(&mut self, identifier: &IdentifierName<'a>) {
        let name = identifier.name.as_str();
        self.touched |= listed(NAMES, name) || handler(name) || listed(HANDLES, name);
    }

    fn visit_jsx_element_name(&mut self, name: &JSXElementName<'a>) {
        let tag = std::mem::replace(&mut self.tag, true);
        walk::walk_jsx_element_name(self, name);
        self.tag = tag;
    }

    /// A component given attributes or children: props of the module's. Not one of Solid's
    /// own (`<Show when={…}>`: Solid's code reads them, and renders no component of the
    /// module's with them).
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        let component = match &element.opening_element.name {
            JSXElementName::Identifier(_) => false,
            JSXElementName::IdentifierReference(tag) => !tag
                .reference_id
                .get()
                .and_then(|reference| self.writes.scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| self.solid.contains_key(&symbol)),
            _ => true,
        };
        self.passes |= component
            && (!element.opening_element.attributes.is_empty() || !element.children.is_empty());
        walk::walk_jsx_element(self, element);
    }

    /// A spread anywhere: props or children the module does not show (`<div {...props}>`
    /// renders the caller's children in the module's element).
    fn visit_jsx_spread_attribute(&mut self, attribute: &JSXSpreadAttribute<'a>) {
        self.touched = true;
        walk::walk_jsx_spread_attribute(self, attribute);
    }

    fn visit_jsx_spread_child(&mut self, child: &JSXSpreadChild<'a>) {
        self.touched = true;
        walk::walk_jsx_spread_child(self, child);
    }

    /// A getter or setter the module defines: a read of it runs code.
    fn visit_object_method_property(&mut self, method: &ObjectMethodProperty<'a>) {
        self.passes |= method.kind != ObjectMethodKind::Method;
        walk::walk_object_method_property(self, method);
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        self.passes |= matches!(
            method.kind,
            MethodDefinitionKind::Get | MethodDefinitionKind::Set
        );
        walk::walk_method_definition(self, method);
    }

    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        let value = literal.value.as_str().unwrap_or("setTimeout");
        self.touched |= NAMES
            .split_ascii_whitespace()
            .any(|name| value.contains(name));
    }

    fn visit_template_element(&mut self, element: &TemplateElement<'a>) {
        let raw = element.value.raw.as_str();
        self.touched |= NAMES
            .split_ascii_whitespace()
            .any(|name| raw.contains(name));
    }

    /// A string handler (`onclick="…"`, any case) or markup (`innerHTML`, `srcdoc`) anywhere,
    /// and any namespaced attribute (`prop:`, `attr:`, `on:`...): code the module does not
    /// show. A `ref` (an element handed to the module) or in-place `style` (an overlay)
    /// anywhere; an `on…` listener anywhere but a function literal with no parameter (the
    /// event's `target` is an element).
    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        match &attribute.name {
            JSXAttributeName::Identifier(name) => {
                let name = name.name.as_str();
                let listener = name
                    .get(..2)
                    .is_some_and(|on| on.eq_ignore_ascii_case("on"));
                let bare = |value: &Expression<'a>| match value.get_inner_expression() {
                    Expression::ArrowFunctionExpression(arrow) => !arrow.params.has_parameter(),
                    Expression::FunctionExpression(function) => !function.params.has_parameter(),
                    _ => false,
                };
                self.touched |= listed(NAMES, name)
                    || name == "ref"
                    || name.eq_ignore_ascii_case("style")
                    || (listener
                        && !matches!(
                            &attribute.value,
                            Some(JSXAttributeValue::ExpressionContainer(container))
                                if container.expression.as_expression().is_some_and(bare)
                        ));
            }
            JSXAttributeName::NamespacedName(_) => self.touched = true,
        }
        walk::walk_jsx_attribute(self, attribute);
    }

    /// A tag of [`UNCALM`] anywhere in the module (`<style>`: a sheet may hide any element).
    fn visit_jsx_opening_element(&mut self, opening: &JSXOpeningElement<'a>) {
        self.touched |= matches!(&opening.name, JSXElementName::Identifier(tag) if listed(UNCALM, tag.name.as_str()));
        walk::walk_jsx_opening_element(self, opening);
    }

    /// A computed member written (`o[k] = …`): it may be any name of any object.
    fn visit_assignment_target(&mut self, target: &AssignmentTarget<'a>) {
        self.touched |= matches!(target, AssignmentTarget::ComputedMemberExpression(member)
            if !matches!(member.expression, Expression::NumericLiteral(_)));
        walk::walk_assignment_target(self, target);
    }
}

/// The getter a test reads directly: `getter()` or `!getter()` (parentheses and TypeScript's
/// wrappers aside; a direct call with no argument). Every other test is declined: a
/// comparison, `!!`, a member, a memo.
pub fn decides(test: &Expression<'_>, scoping: &Scoping) -> Option<SymbolId> {
    let mut read = test.get_inner_expression();
    if let Expression::UnaryExpression(unary) = read
        && unary.operator == oxc_syntax::operator::UnaryOperator::LogicalNot
    {
        read = unary.argument.get_inner_expression();
    }
    let Expression::CallExpression(call) = read else {
        return None;
    };
    let Expression::Identifier(getter) = call.callee.get_inner_expression() else {
        return None;
    };
    if call.optional || !call.arguments.is_empty() {
        return None;
    }
    scoping
        .get_reference(getter.reference_id.get()?)
        .symbol_id()
}

/// The binding a test reads by a direct call with no argument, and whether through an odd
/// number of `!`: `f()`, `!f()`, `!!f()`... (parentheses and TypeScript's wrappers aside; `!`
/// converts to a boolean and runs no code), nothing else (a comparison, `&&`, a member).
fn read_of(test: &Expression<'_>, scoping: &Scoping) -> Option<(SymbolId, bool)> {
    let mut read = test.get_inner_expression();
    let mut negated = false;
    while let Expression::UnaryExpression(unary) = read
        && unary.operator == oxc_syntax::operator::UnaryOperator::LogicalNot
    {
        solid_kernel::work::tick();
        read = unary.argument.get_inner_expression();
        negated = !negated;
    }
    let Expression::CallExpression(call) = read else {
        return None;
    };
    if call.optional || !call.arguments.is_empty() {
        return None;
    }
    Some((decides(read, scoping)?, negated))
}

/// Whether two branches' output, each parsed as the content of `context`, leaves different DOM
/// trees: C8's `same_tree` answers `Differs` (an unknown answer is not a difference). Never
/// asked of the syntax tree: `<b>x</b>` and `<b>{"x"}</b>` render alike.
pub fn branches_differ(context: Context<'_>, a: &str, b: &str) -> bool {
    same_tree(context, a, b) == Tree::Differs
}

/// The attributes [`static_markup`] writes as they are: each a plain HTML attribute every build
/// emits in the element's markup, its string unchanged (an allowlist; besides `aria-…` and
/// `data-…`). Not one the compiler sets as a property (`value`, `checked`), moves or renames
/// (`className`, `htmlFor`, `textContent`, `innerHTML`, `children`), nor `style`, `ref` or one
/// that loads (`src`).
const MARKUP_ATTRIBUTES: &str = "alt class dir id lang role title";

/// The void tags [`static_markup`] writes (of [`QUIET_TAGS`]): no content, no end tag.
const VOID: &str = "br hr img input wbr";

/// How deep [`static_markup`] follows elements inside elements.
const MARKUP_DEPTH: usize = 64;

/// The markup a JSX element renders, where all of it is static, in a form for comparing two
/// `return`s of one tag (fact F2-c, C8's `same_tree` given the two): a difference in it is one
/// in what the browser shows; one it may not show is left out (a class as its set of tokens,
/// text trimmed at its edges) or declined (an attribute value with white space other than
/// single spaces between words, as the compiler normalizes a `class`'s; an empty value).
/// Every element a native tag of
/// [`RENDERS`] or [`QUIET_TAGS`] (`textarea` aside: its content is text) that `tag` accepts (the
/// consumer's: no universal renderer's), each attribute one of [`MARKUP_ATTRIBUTES`], `aria-…`
/// or `data-…` given a string with no `&`, `<`, `>`, quote, backslash or control character (so
/// no character reference or escape to decode, and no escaping that differs between builds),
/// once; or an
/// `on…` listener written as a function literal, which renders nothing in the markup (Solid
/// 2.0.4 binds it as the element is created). Each child text, trimmed as the compiler trims it
/// (`jsx::trim_jsx_text`: dom-expressions' `trimWhitespace`), none blank but empty, none with
/// `&`; an element of the same kind; or an empty expression (`{/* … */}`, dropped). `None`
/// wherever anything is not static: an expression, a spread, a fragment, a component, a
/// namespaced or bare attribute, a duplicate, a void tag with content. The compiler writes such
/// a tree as the same markup in every build (a DOM template, the server's string); a hydratable
/// build only adds what it adds to both sides alike.
pub fn static_markup(root: &JSXElement<'_>, tag: &dyn Fn(&str) -> bool) -> Option<String> {
    let mut markup = String::new();
    write_markup(root, tag, 0, &mut markup)?;
    Some(markup)
}

/// [`static_markup`] of `element` at `depth`, appended to `markup`.
fn write_markup(
    element: &JSXElement<'_>,
    accept: &dyn Fn(&str) -> bool,
    depth: usize,
    markup: &mut String,
) -> Option<()> {
    solid_kernel::work::tick();
    if depth > MARKUP_DEPTH {
        return None;
    }
    let opening = &element.opening_element;
    let JSXElementName::Identifier(tag) = &opening.name else {
        return None;
    };
    let tag = tag.name.as_str();
    if !(listed(RENDERS, tag) || listed(QUIET_TAGS, tag)) || tag == "textarea" || !accept(tag) {
        return None;
    }
    markup.push('<');
    markup.push_str(tag);
    let mut names: Vec<String> = Vec::new();
    for item in &opening.attributes {
        solid_kernel::work::tick();
        let JSXAttributeItem::Attribute(attribute) = item else {
            return None;
        };
        let JSXAttributeName::Identifier(name) = &attribute.name else {
            return None;
        };
        let name = name.name.as_str();
        let lower = name.to_ascii_lowercase();
        if names.contains(&lower) {
            return None;
        }
        names.push(lower.clone());
        match &attribute.value {
            Some(JSXAttributeValue::ExpressionContainer(container)) if lower.starts_with("on") => {
                if !matches!(
                    container
                        .expression
                        .as_expression()
                        .map(Expression::get_inner_expression),
                    Some(
                        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                    )
                ) {
                    return None;
                }
            }
            Some(JSXAttributeValue::StringLiteral(literal))
                if listed(MARKUP_ATTRIBUTES, name)
                    || lower.starts_with("aria-")
                    || lower.starts_with("data-") =>
            {
                let value = literal.value.as_str()?;
                // Only single spaces between words: no run, no edge, no other white space
                // (the compiler collapses a `class`'s, NBSP included; an edge is not seen).
                if value.is_empty()
                    || value.contains(['&', '<', '>', '"', '\'', '\\'])
                    || value
                        .chars()
                        .any(|c| c.is_control() || (c.is_whitespace() && c != ' '))
                    || value.starts_with(' ')
                    || value.ends_with(' ')
                    || value.contains("  ")
                {
                    return None;
                }
                markup.push(' ');
                markup.push_str(name);
                markup.push_str("=\"");
                if name == "class" {
                    // The class as a set: order and repeats change nothing a style selects.
                    let mut tokens: Vec<&str> = value.split(' ').collect();
                    tokens.sort_unstable();
                    tokens.dedup();
                    markup.push_str(&tokens.join(" "));
                } else {
                    markup.push_str(value);
                }
                markup.push('"');
            }
            _ => return None,
        }
    }
    markup.push('>');
    if listed(VOID, tag) {
        return element.children.is_empty().then_some(());
    }
    for child in &element.children {
        match child {
            JSXChild::Text(text) => {
                let text = crate::jsx::trim_jsx_text(text.value.as_str());
                if text.contains('&') || (!text.is_empty() && text.trim().is_empty()) {
                    return None;
                }
                // White space at a text's edges is not compared (not seen in most layouts).
                markup.push_str(text.trim());
            }
            JSXChild::Element(child) => write_markup(child, accept, depth + 1, markup)?,
            JSXChild::ExpressionContainer(container)
                if matches!(container.expression, JSXExpression::EmptyExpression(_)) => {}
            _ => return None,
        }
    }
    markup.push_str("</");
    markup.push_str(tag);
    markup.push('>');
    Some(())
}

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
//!    depend on it.
//! 2. **The owner**: an exported component held by a plain binding whose only use is the export
//!    (the importer renders it and keeps it mounted: the owner's premise; a parent unmounting
//!    it is the unseen caller's). A component this module calls, renders or passes on (a local
//!    one above all) may be run unmounted or under a condition: not proven. The `return` its
//!    first run takes (or its expression body) gives a native element or a fragment of them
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
//!    out ([`Scan::vouched`]): a call of `getter` (a plain signal's read returns its value),
//!    a static member of `owner`'s props parameter (the caller's object, as Solid 2.0.4 hands
//!    it on: a getter of it that throws is the unseen caller's), and a call of a derived
//!    accessor whose own steps do.
//! 3. **Every write is late**: in the own code of a pointer listener written in place in that
//!    template (only a user's pointer fires it, and nothing dispatches one before the run
//!    returns), or of a function only the host's event loop runs (`Calls::runs`: a timer's or a
//!    microtask's callback), never while `owner`'s synchronous run is on the stack.
//! 4. **Nothing in the module can replace a host timer or stop an event outside what it
//!    renders** ([`Scan`]): it never writes, reads as a value, names as a member or in a string
//!    one of [`NAMES`] (`setTimeout`, `addEventListener`, `innerHTML`...), nor an `on…` handler
//!    property; never reaches the global object or the document ([`GLOBAL_OBJECTS`]); never
//!    writes a computed member; holds no string handler, no namespaced attribute, and no tag of
//!    [`UNCALM`] (`<style>`: a sheet may hide any element) in any of its templates.
//!    Replacement outside the module (another module, a test runner's fake timers) is the
//!    host's premise: built-ins are not assumed intact where the module could reach them.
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
//! the other branch; reached as the first run's is) is a different one: the write changes
//! which `return` a run would take, while Solid 2.0.4 runs the component once. `Some(`
//! [`Choice`]`)` with the flip and both `return`s; `None` when the walk finds the same
//! `return`, none, or one it cannot prove reached. [`Writes::flips`] keeps its own question.
//!
//! What a consumer then needs, outside this fact: a test that reads the getter directly
//! ([`decides`]: `getter()` or `!getter()`; every other test declined), and two branches whose
//! output differs as the browser parses it ([`branches_differ`], C8's `same_tree`), never by
//! the syntax tree.
//!
//! **Cost.** One visit of the program per question, plus `executes` and `completes` at a few
//! points.

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::{scope::ScopeFlags, symbol::SymbolId};
use rustc_hash::FxHashSet;
use solid_html::content::{Context, Tree, same_tree};

use crate::calls::{
    Calls, Escape, FnId, FunctionKind, Range, Scheduled, SolidPrimitive, UseKind, When,
};
use crate::effects::{Ask, Completes, Completion, Oracle, Read, Upto, Vouch};
use crate::evaluation::{derived_accessor, initialized};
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

/// [`Writes::flips_choice`]' answer: the flip, and the two `return`s it chooses between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub flip: Flip,
    /// The `return` statement the first run takes (the signal at its first literal), or the
    /// owner's expression body.
    pub taken: Span,
    /// The `return` statement a run would take with the signal at its other literal: a
    /// different one.
    pub other: Span,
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

impl<'a> Writes<'_, 'a> {
    /// Whether `getter` flips after `owner`'s run read it ([module documentation](self)).
    pub fn flips(&self, getter: SymbolId, owner: FnId) -> Option<Flip> {
        self.question(getter, owner).map(|(flip, _, _)| flip)
    }

    /// [`Writes::flips`], and the choice the flip changes ([module documentation](self),
    /// "Choice"): the `return` the first run takes, and the different one a run would take
    /// with the signal at its other literal.
    pub fn flips_choice(&self, getter: SymbolId, owner: FnId) -> Option<Choice> {
        let (flip, taken, other) = self.question(getter, owner)?;
        Some(Choice {
            flip,
            taken,
            other: other?,
        })
    }

    /// The flip, the `return` the first run takes, and the other run's when it differs.
    fn question(&self, getter: SymbolId, owner: FnId) -> Option<(Flip, Span, Option<Span>)> {
        let calls = self.calls;
        if calls.opaque() || !calls.flips_once(getter) {
            return None;
        }
        let setter = calls.setter(getter)?;
        let (_, signal) = calls
            .primitive_calls()
            .find(|(_, call)| call.getter == Some(getter))?;
        let info = calls.get(owner);
        if signal.primitive != SolidPrimitive::CreateSignal
            || signal.from != owner
            || info.kind != FunctionKind::Function
            || info.escape != Some(Escape::Exported)
            || !calls.plainly_bound(owner)
            || info.deferred
            || info.derived
            || !(self.executes)(signal.span)
            // The importer's render is the only one: no site of the module runs it, and its
            // binding's only use is the export (no call, tag, alias or argument).
            || !calls.sites(owner).is_empty()
            || self.scoping.symbol_ids().any(|symbol| {
                calls.bound(symbol) == Some(owner)
                    && calls.uses(symbol).iter().any(|(_, used)| used.kind != UseKind::Export)
            })
        {
            return None;
        }
        let mut scan = Scan {
            writes: self,
            owner: info.node?,
            owner_id: owner,
            getter,
            setter,
            signal: signal.span,
            late: FxHashSet::default(),
            listener: false,
            mounted: false,
            timers: Vec::new(),
            touched: false,
            dialogs: Vec::new(),
            callee: None,
            derived: FxHashSet::default(),
            props: None,
            taken: None,
            skipped: false,
            other: None,
        };
        scan.visit_program(self.program);
        // Every use of `getter` a direct call in `owner`'s own code, or in the own code of one
        // of its derived accessors ([`Scan::accessors`]: each called only there), outside a
        // foreign component's props.
        if scan.touched
            || !scan.mounted
            || !calls.uses(getter).iter().all(|(_, used)| {
                matches!(used.kind, UseKind::Call { .. })
                    && (used.from == owner || scan.derived.contains(&used.from))
                    && !used.props
            })
        {
            return None;
        }
        let choice = |flip| Some((flip, scan.taken?, scan.other));
        // Every write in the own code of a late function: a listener of the returned template,
        // or a function only the host's event loop runs (`When::Scheduled`: no call of the
        // module's own runs it, and it does not escape; `outside` only says its holder may be
        // run from outside).
        let late = |from: FnId| {
            scan.late.contains(&from)
                || matches!(
                    calls.runs(from).when,
                    When::Scheduled(Scheduled::Timer | Scheduled::Microtask)
                )
        };
        if !calls.uses(setter).iter().all(|(_, used)| late(used.from)) {
            return None;
        }
        if scan
            .timers
            .iter()
            .any(|&(callback, start)| self.fires(setter, callback, owner, start, scan.skipped))
        {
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
        setter: SymbolId,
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
        self.calls.uses(setter).iter().any(|(_, used)| {
            let run = (self.oracle.reach)(used.span);
            used.from == function
                && used.certain
                && (run == Run::Runs || (skipped && run != Run::Never))
                && !self.completion.looped(self.calls, used.span.start)
                && self.oracle.completes(
                    self.completion,
                    Upto {
                        function,
                        start: used.span.start,
                        end: used.span.end,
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

/// The visit of a question: the owner's body ([`Scan::owner`]) and every place the module
/// could replace a host timer or stop an event outside what it renders ([`Scan::touched`]).
struct Scan<'s, 'w, 'a> {
    writes: &'s Writes<'w, 'a>,
    owner: oxc_syntax::node::NodeId,
    owner_id: FnId,
    getter: SymbolId,
    setter: SymbolId,
    /// The `createSignal` call.
    signal: Span,
    /// The owner's derived accessors whose every use is a call in its own code
    /// ([`Scan::accessors`]): a read of the getter in their own code is one in the owner's.
    derived: FxHashSet<FnId>,
    /// The owner's props parameter, a plain binding never written ([`Scan::props`]).
    props: Option<SymbolId>,
    /// The `return` the first run takes ([`Scan::walk`]).
    taken: Option<Span>,
    /// That run skips a branch, or takes one, of an `if` the getter decides.
    skipped: bool,
    /// The `return` a run would take with the signal at its other literal, when it differs
    /// and the run provably reaches it.
    other: Option<Span>,
    /// The listeners written in place in the owner's returned template.
    late: FxHashSet<FnId>,
    /// A pointer listener of the returned template fires a write.
    listener: bool,
    /// The owner's run returns its calm template ([`Template`]): it renders, and completes.
    mounted: bool,
    /// The owner's top-level timer statements right before its `return` ([`Scan::timer`]):
    /// the callback, and the call's start.
    timers: Vec<(FnId, u32)>,
    /// The module may replace a host timer or stop an event outside what it renders ([`NAMES`],
    /// [`GLOBAL_OBJECTS`], a string handler, a computed member written, a tag of [`UNCALM`]).
    touched: bool,
    /// The returned template's `dialog`s: each must be on the listener's path.
    dialogs: Vec<Span>,
    /// The callee of the call being visited, a global timer's name read there as a callee.
    callee: Option<Span>,
}

/// The owner's derived accessors ([`Scan::accessors`]): each binding with its body.
type Accessors<'b, 'a> = Vec<(SymbolId, &'b Expression<'a>)>;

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
            self.taken = Some(body.span());
            return self.returned(body, &[], false, &accessors);
        }
        let first = self.first(statements);
        let mut skip = Vec::new();
        let Walked::Returns {
            list,
            index,
            decided,
        } = self.walk(statements, first, false, 0, &mut skip, &accessors)
        else {
            return;
        };
        let Statement::ReturnStatement(ret) = &list[index] else {
            return;
        };
        self.timers = list[..index]
            .iter()
            .rev()
            .map_while(|statement| match statement {
                Statement::ExpressionStatement(statement) => self.timer(&statement.expression),
                _ => None,
            })
            .collect();
        self.timers.reverse();
        self.taken = Some(ret.span);
        self.skipped = decided || !skip.is_empty();
        if let Some(argument) = &ret.argument {
            self.returned(argument, &skip, decided, &accessors);
        }
        let mut skip = Vec::new();
        if let Walked::Returns {
            list,
            index,
            decided,
        } = self.walk(
            statements,
            first.map(|first| !first),
            false,
            0,
            &mut skip,
            &accessors,
        ) {
            let span = list[index].span();
            if span != ret.span && self.reaches(span.start, &skip, decided) {
                self.other = Some(span);
            }
        }
    }

    /// The truthiness of the signal's first literal: its `createSignal` call the initializer
    /// of a top-level declarator of the owner, given a primitive literal.
    fn first(&self, statements: &[Statement<'a>]) -> Option<bool> {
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
                Range::literal(call.arguments.first()?.as_expression()?)?.truthy
            })
        })
    }

    /// The owner's props parameter: its first, a plain binding with no default, never written
    /// (no assignment, update or member write): the object the unseen caller's render passed
    /// (Solid 2.0.4's `createComponent` hands it on as is).
    fn props(&self, params: &FormalParameters<'a>) -> Option<SymbolId> {
        let param = params.items.first()?;
        let BindingPattern::BindingIdentifier(binding) = &param.pattern else {
            return None;
        };
        let symbol = binding.symbol_id.get()?;
        let calls = self.writes.calls;
        (param.initializer.is_none()
            && !calls.uses(symbol).iter().any(|(_, used)| {
                matches!(used.kind, UseKind::Write | UseKind::Member { write: true })
            }))
        .then_some(symbol)
    }

    /// The owner's derived accessors (fact C7, [`derived_accessor`]: a `const` arrow with no
    /// parameter whose body is a plain expression) declared by its top-level statements, each
    /// of whose uses is a direct call in the owner's own code, outside a foreign component's
    /// props, where the binding is initialized ([`initialized`]): each call runs its body
    /// there, during the owner's run or in what its template evaluates, and nowhere else.
    fn accessors<'b>(&mut self, statements: &'b [Statement<'a>]) -> Accessors<'b, 'a> {
        let writes = self.writes;
        let calls = writes.calls;
        let mut found = Vec::new();
        for statement in statements {
            let Statement::VariableDeclaration(declaration) = statement else {
                continue;
            };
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
                    found.push((symbol, body));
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

    /// Whether `test` reads the getter directly ([`read_of`]: `getter()`, `!getter()`), or
    /// through one of `accessors` whose body does (`on()`, `!on()`): `Some(true)` when the
    /// test's truthiness is the getter's value's, `Some(false)` when it is the other.
    fn decided(&self, test: &Expression<'a>, accessors: &Accessors<'_, 'a>) -> Option<bool> {
        let scoping = self.writes.scoping;
        let (symbol, negated) = read_of(test, scoping)?;
        if symbol == self.getter {
            return Some(!negated);
        }
        let (_, body) = accessors.iter().find(|(accessor, _)| *accessor == symbol)?;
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
            Read::Member(symbol) => Some(symbol) == self.props,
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

    /// The owner's returned value: a native element or a fragment of them, whose template is
    /// one nothing reaches into ([`Template`]), reached by the run ([`Scan::reaches`]) at its
    /// start, or at the start of the timer statements right before it (each completes
    /// normally).
    fn returned(
        &mut self,
        value: &Expression<'a>,
        skip: &[Span],
        decided: bool,
        accessors: &Accessors<'_, 'a>,
    ) {
        let writes = self.writes;
        let start = value.span().start;
        let mut template = Template {
            writes,
            accessors,
            setter: self.setter,
            late: Vec::new(),
            calm: true,
            listeners: 0,
            quiet: true,
            dialogs: Vec::new(),
        };
        let roots: Vec<&JSXElement<'a>> = match value.get_inner_expression() {
            Expression::JSXElement(element) => {
                template.element(element);
                vec![element]
            }
            Expression::JSXFragment(fragment) => {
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
            _ => return,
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
                .fires(self.setter, function, self.owner_id, start, self.skipped)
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
/// literal, a template of calm parts, `!`, `?:`, `&&`, `||`, `??`, a call with no argument of
/// a source whose every value is a primitive literal (`Calls::range`), or calm JSX. Nothing in
/// it runs code that could reach an element, dispatch an event or throw.
struct Template<'t, 'w, 'a> {
    writes: &'t Writes<'w, 'a>,
    /// The owner's derived accessors ([`Scan::accessors`]): a call of one evaluates its body.
    accessors: &'t Accessors<'t, 'a>,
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
        for item in &opening.attributes {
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
                        self.expression(value);
                    }
                }
                Some(_) => self.calm = false,
            }
        }
        self.children(&element.children);
    }

    fn children(&mut self, children: &[JSXChild<'a>]) {
        for child in children {
            match child {
                JSXChild::Text(_) => {}
                JSXChild::Element(element) => self.element(element),
                JSXChild::Fragment(fragment) => self.children(&fragment.children),
                JSXChild::ExpressionContainer(container) => {
                    if let Some(value) = container.expression.as_expression() {
                        self.expression(value);
                    }
                }
                JSXChild::Spread(_) => self.calm = false,
            }
        }
    }

    fn expression(&mut self, expression: &Expression<'a>) {
        solid_kernel::work::tick();
        match expression.get_inner_expression() {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => {}
            Expression::TemplateLiteral(template) => {
                template
                    .expressions
                    .iter()
                    .for_each(|part| self.expression(part));
            }
            Expression::UnaryExpression(unary)
                if unary.operator == oxc_syntax::operator::UnaryOperator::LogicalNot =>
            {
                self.expression(&unary.argument);
            }
            Expression::LogicalExpression(logical) => {
                self.expression(&logical.left);
                self.expression(&logical.right);
            }
            Expression::ConditionalExpression(conditional) => {
                self.expression(&conditional.test);
                self.expression(&conditional.consequent);
                self.expression(&conditional.alternate);
            }
            Expression::CallExpression(call) if !call.optional && call.arguments.is_empty() => {
                let symbol = self.writes.symbol(&call.callee);
                if symbol.is_some_and(|source| self.writes.calls.range(source).is_some()) {
                    return;
                }
                // A derived accessor's call: its body, evaluated there (a plain expression,
                // calling no other accessor: `evaluation::derived_accessor`).
                let accessors = self.accessors;
                match accessors
                    .iter()
                    .find(|(accessor, _)| Some(*accessor) == symbol)
                {
                    Some((_, body)) => self.expression(body),
                    None => self.calm = false,
                }
            }
            Expression::JSXElement(element) => self.element(element),
            Expression::JSXFragment(fragment) => self.children(&fragment.children),
            _ => self.calm = false,
        }
    }
}

impl<'a> Visit<'a> for Scan<'_, '_, 'a> {
    fn enter_node(&mut self, _: AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if function.node_id() == self.owner
            && let Some(body) = &function.body
        {
            self.owner(&function.params, &body.statements, None);
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        if arrow.node_id() == self.owner {
            let statements = arrow
                .body
                .as_function_body()
                .map(|body| &body.statements[..]);
            self.owner(
                &arrow.params,
                statements.unwrap_or_default(),
                arrow.get_expression(),
            );
        }
        walk::walk_arrow_function_expression(self, arrow);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let callee = self
            .callee
            .replace(call.callee.get_inner_expression().span());
        walk::walk_call_expression(self, call);
        self.callee = callee;
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let name = identifier.name.as_str();
        let global = identifier.reference_id.get().is_some_and(|reference| {
            self.writes
                .scoping
                .get_reference(reference)
                .symbol_id()
                .is_none()
        });
        // One of the names but a host timer called by its global name; the global object
        // reached; a global `on…` handler (`onclick = …` sets the window's).
        let timer = listed(TIMERS, name) && global && self.callee == Some(identifier.span);
        self.touched |= (listed(NAMES, name) && !timer)
            || (global && (listed(GLOBAL_OBJECTS, name) || handler(name)));
    }

    fn visit_binding_identifier(&mut self, identifier: &BindingIdentifier<'a>) {
        self.touched |= listed(NAMES, identifier.name.as_str());
    }

    /// A member or key: one of the names, or an `on…` handler property (`el.onclick = …`).
    fn visit_identifier_name(&mut self, identifier: &IdentifierName<'a>) {
        let name = identifier.name.as_str();
        self.touched |= listed(NAMES, name) || handler(name);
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
    /// and any namespaced attribute (`prop:`, `attr:`, `on:`...): code the module does not show.
    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        match &attribute.name {
            JSXAttributeName::Identifier(name) => {
                let name = name.name.as_str();
                self.touched |= listed(NAMES, name)
                    || (name
                        .get(..2)
                        .is_some_and(|on| on.eq_ignore_ascii_case("on"))
                        && !matches!(
                            attribute.value,
                            Some(JSXAttributeValue::ExpressionContainer(_))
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

/// The binding a test reads by a direct call with no argument, and whether through one `!`:
/// `f()` or `!f()` (parentheses and TypeScript's wrappers aside), nothing else (`!!f()`, a
/// comparison, `&&`, a member).
fn read_of(test: &Expression<'_>, scoping: &Scoping) -> Option<(SymbolId, bool)> {
    let mut read = test.get_inner_expression();
    let mut negated = false;
    if let Expression::UnaryExpression(unary) = read
        && unary.operator == oxc_syntax::operator::UnaryOperator::LogicalNot
    {
        read = unary.argument.get_inner_expression();
        negated = true;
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

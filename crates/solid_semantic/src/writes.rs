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
//!    nets it back. Every use of `getter` a direct call in `owner`'s own code, outside a
//!    foreign component's props: no other function, component or module reads it, so no
//!    condition of this module that renders `owner` can depend on it.
//! 2. **The owner**: an exported component held by a plain binding whose only use is the export
//!    (the importer renders it and keeps it mounted: the owner's premise; a parent unmounting
//!    it is the unseen caller's). A component this module calls, renders or passes on (a local
//!    one above all) may be run unmounted or under a condition: not proven. Its first
//!    top-level `return` (or its expression body) gives a native element or a fragment of them
//!    whose template is calm ([`Template`]: no `ref`, spread, namespaced attribute, component,
//!    in-place style, or expression that runs code), and runs (`executes` at its start): the
//!    run returns what it renders, with nothing that can reach an element before it returns.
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

use crate::calls::{Calls, Escape, FnId, FunctionKind, Scheduled, SolidPrimitive, UseKind, When};
use crate::effects::{Ask, Completes, Completion, Oracle, Upto};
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
            || !calls.uses(getter).iter().all(|(_, used)| {
                matches!(used.kind, UseKind::Call { .. }) && used.from == owner && !used.props
            })
        {
            return None;
        }
        let mut scan = Scan {
            writes: self,
            owner: info.node?,
            owner_id: owner,
            setter,
            late: FxHashSet::default(),
            listener: false,
            mounted: false,
            timers: Vec::new(),
            touched: false,
            dialogs: Vec::new(),
            callee: None,
        };
        scan.visit_program(self.program);
        if scan.touched || !scan.mounted {
            return None;
        }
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
            .any(|&(callback, start)| self.fires(setter, callback, owner, start))
        {
            return Some(Flip { via: Via::Timer });
        }
        scan.listener.then_some(Flip { via: Via::Listener })
    }

    /// Whether `function` (reached from `owner` at `start`) writes `setter` in its own
    /// top-level code, with everything before the write completing normally.
    fn fires(&self, setter: SymbolId, function: FnId, owner: FnId, start: u32) -> bool {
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
            used.from == function
                && used.certain
                && (self.oracle.reach)(used.span) == Run::Runs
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
    setter: SymbolId,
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

impl<'a> Scan<'_, '_, 'a> {
    /// The owner's own code: its top-level statements up to its first `return`, or its
    /// expression body. The timer statements right before the `return` are [`Scan::timers`].
    fn owner(&mut self, statements: &[Statement<'a>], body: Option<&Expression<'a>>) {
        if let Some(body) = body {
            return self.returned(body);
        }
        for statement in statements {
            let timer = match statement {
                Statement::ReturnStatement(ret) => {
                    if let Some(argument) = &ret.argument {
                        self.returned(argument);
                    }
                    return;
                }
                Statement::ExpressionStatement(statement) => self.timer(&statement.expression),
                _ => None,
            };
            match timer {
                Some(timer) => self.timers.push(timer),
                None => self.timers.clear(),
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

    /// The owner's returned value: a native element or a fragment of them, whose template is
    /// one nothing reaches into ([`Template`]), reached by the run: `executes` at its start, or
    /// at the start of the timer statements right before it (each completes normally).
    fn returned(&mut self, value: &Expression<'a>) {
        let writes = self.writes;
        let start = value.span().start;
        let mut template = Template {
            writes,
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
        if !(writes.executes)(Span::empty(from)) {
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
                .fires(self.setter, function, self.owner_id, start)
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
            Expression::CallExpression(call)
                if !call.optional
                    && call.arguments.is_empty()
                    && self
                        .writes
                        .symbol(&call.callee)
                        .is_some_and(|source| self.writes.calls.range(source).is_some()) => {}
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
            self.owner(&body.statements, None);
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        if arrow.node_id() == self.owner {
            let statements = arrow
                .body
                .as_function_body()
                .map(|body| &body.statements[..]);
            self.owner(statements.unwrap_or_default(), arrow.get_expression());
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

/// Whether two branches' output, each parsed as the content of `context`, leaves different DOM
/// trees: C8's `same_tree` answers `Differs` (an unknown answer is not a difference). Never
/// asked of the syntax tree: `<b>x</b>` and `<b>{"x"}</b>` render alike.
pub fn branches_differ(context: Context<'_>, a: &str, b: &str) -> bool {
    same_tree(context, a, b) == Tree::Differs
}

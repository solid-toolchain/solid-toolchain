//! Listeners that may run before the first render settles (`components-return-once`, #345):
//! [`CheckCx::listener_settles`], read by [`CheckCx::settle_writes`]'s walk where it reaches a
//! native element's event handler (`Scheduled::Handler`).
//!
//! A listener is counted as running only at a user's input ([`USER_EVENTS`]) and only where no
//! code of the module may dispatch one ([`CheckCx::dispatches`]). Every other listener may run
//! as the render settles:
//! - an event the browser fires on its own (`load`/`error` of a frame, an image, a script or a
//!   media element; `focus` with `autofocus`; `toggle` of an open `<details>`; `input`/`change`
//!   from autofill; animations, transitions, scrolling, resizing, media, pointer boundary events
//!   after a layout change): any event name but [`USER_EVENTS`]', whatever the element;
//! - an event the module's own code dispatches (`el.click()` in a ref or a microtask,
//!   `dispatchEvent`, `requestSubmit`, `execCommand("paste")`): every listener of a module that
//!   may dispatch one, outside code proven never to run in the client build.
//!
//! - an event code the module does not see may dispatch (#346, [`CheckCx::exposure`]): an
//!   imported child component that clicks its own element, which bubbles to this module's
//!   listener; a component given the element in its children or props; a helper handed an
//!   element. Where the module may hand an element on, every listener; otherwise the
//!   listeners of the elements such code may reach.
//!
//! Code that finds an element in the document on its own (`querySelector`, an id) is the
//! lifetime premise's (`solid_fuzz/fixes/components-return-once-foreign-*.tsx`: each shape
//! fails the fix check without the gate; `-sibling`, a clicking child beside the listener,
//! keeps its fixes).

use std::cell::OnceCell;

use oxc_ast::ast::{
    BindingPattern, CallExpression, ComputedMemberExpression, Expression, JSXAttributeItem,
    JSXAttributeName, JSXAttributeValue, JSXElementName, JSXOpeningElement, PropertyKey,
    StaticMemberExpression,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::SymbolId;
use oxc_span::GetSpan;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::calls::{FnId, UseKind};
use solid_semantic::host::Build;

use crate::CheckCx;

/// The events only a user's input fires (or code: [`DISPATCHERS`]), under Solid's naming: an
/// `onX` attribute's lowercased `X`, an `on:x`/`oncapture:x` attribute's `x` as written. Each
/// needs a pointer, a key, a touch, a drag, a wheel or the clipboard; a `submit` a click or an
/// Enter (implicit submission), or `requestSubmit`. Left out, though a user fires them too:
/// `focus`/`blur`/`focusin`/`focusout` (`autofocus`, a dialog's or a popover's focusing steps),
/// `input`/`change`/`beforeinput` (autofill), `select`, `reset`, `toggle`, `mouseover`/`move`/
/// `enter`/`leave`/`out` and the pointer ones (fired after a layout change or a scroll under a
/// still pointer), `scroll`, every media, load and animation event.
const USER_EVENTS: &[&str] = &[
    "auxclick",
    "click",
    "contextmenu",
    "copy",
    "cut",
    "dblclick",
    "drag",
    "dragend",
    "dragenter",
    "dragleave",
    "dragover",
    "dragstart",
    "drop",
    "keydown",
    "keypress",
    "keyup",
    "mousedown",
    "mouseup",
    "paste",
    "pointerdown",
    "pointerup",
    "submit",
    "touchcancel",
    "touchend",
    "touchmove",
    "touchstart",
    "wheel",
];

/// The member names through which code fires one of [`USER_EVENTS`] at an element: `click()`
/// (a click, and a label's or a submit button's activation), `dispatchEvent`, `requestSubmit`
/// and `submit` (a `submit`), `execCommand` (`copy`, `cut`, `paste`), `createEvent` (a synthetic
/// event to dispatch). `focus()`, `blur()`, `select()`, `reset()` fire none of them (their
/// events are never counted as a user's).
const DISPATCHERS: &[&str] = &[
    "click",
    "createEvent",
    "dispatchEvent",
    "execCommand",
    "requestSubmit",
    "submit",
];

#[derive(Default)]
pub(crate) struct Cells {
    dispatches: OnceCell<bool>,
    /// The value spans of native elements' handler attributes for an event a user's input
    /// alone does not fire.
    unsafe_handlers: OnceCell<Vec<Span>>,
    exposure: OnceCell<Exposed>,
}

impl CheckCx<'_, '_> {
    /// Whether the listener `function` (a [`solid_semantic::calls::Scheduled::Handler`]) may
    /// run before the first render settles: the module may dispatch an event
    /// ([`CheckCx::dispatches`]), or `function` is bound as a listener for an event a user's
    /// input alone does not fire ([`USER_EVENTS`]): written in such an attribute's value, or
    /// held by a binding (or a plain alias of one) used in one.
    pub(crate) fn listener_settles(&self, function: FnId) -> bool {
        if self.dispatches() || self.exposure().handed {
            return true;
        }
        let spans = self.unsafe_handlers();
        if spans.is_empty() {
            return false;
        }
        let calls = self.calls();
        let inside = |span: Span| {
            // A span the lowering left empty (TSRX's `@if`/`@for`) places nothing.
            span.is_empty()
                || spans.iter().any(|outer| {
                    outer.is_empty() || (outer.start <= span.start && span.end <= outer.end)
                })
        };
        if inside(calls.get(function).span) {
            return true;
        }
        let mut seen = FxHashSet::default();
        let mut work = self.bindings_of(function);
        while let Some(binding) = work.pop() {
            if !seen.insert(binding) {
                continue;
            }
            for (_, used) in calls.uses(binding) {
                solid_kernel::work::tick();
                if let UseKind::Alias(alias) = used.kind {
                    work.push(alias);
                } else if inside(used.span) {
                    return true;
                }
            }
        }
        false
    }

    /// Whether code of the module may dispatch an event to an element outside code proven
    /// never to run in the client build (on steps every build keeps,
    /// [`CheckCx::dead_in_every_build`]): a name [`dispatcher`] matches (a member read or
    /// called, a key, destructured or not, a value's identifier), or a computed member called
    /// with a key that is not a literal. Always in a module the call graph
    /// cannot read (`eval`, `with`) or above the depth gate.
    pub(crate) fn dispatches(&self) -> bool {
        *self.shared.listeners.dispatches.get_or_init(|| {
            if self.depth().is_err() || self.calls().opaque() {
                return true;
            }
            let mut scan = Dispatches::default();
            scan.visit_program(&self.module.program);
            scan.sites
                .into_iter()
                .any(|span| !self.dead_in_every_build(span, Build::Client))
        })
    }

    fn unsafe_handlers(&self) -> &[Span] {
        self.shared.listeners.unsafe_handlers.get_or_init(|| {
            if self.depth().is_err() {
                // Every listener settles: one empty span stands for any.
                return vec![Span::default()];
            }
            let mut scan = Handlers::default();
            scan.visit_program(&self.module.program);
            let mut spans = scan.spans;
            // The listeners a foreign element's event may bubble to, or a component holds
            // (#346).
            spans.extend_from_slice(&self.exposure().spans);
            spans
        })
    }
}

#[derive(Default)]
struct Dispatches {
    sites: Vec<Span>,
}

/// A name in [`DISPATCHERS`], or one ending in `Event`: an event's constructor (`MouseEvent`,
/// `CustomEvent`, `Event`) read as a value, whatever then dispatches the event it builds.
fn dispatcher(name: &str) -> bool {
    DISPATCHERS.contains(&name) || name.ends_with("Event")
}

impl<'a> Visit<'a> for Dispatches {
    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        solid_kernel::work::tick();
        if dispatcher(&member.property.name) {
            self.sites.push(member.span);
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if member
            .static_property_name()
            .is_some_and(|name| name.as_str().is_some_and(dispatcher))
        {
            self.sites.push(member.span);
        }
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        solid_kernel::work::tick();
        if let Expression::ComputedMemberExpression(member) = call.callee.without_parentheses()
            && member.static_property_name().is_none()
            && !matches!(member.expression, Expression::NumericLiteral(_))
        {
            self.sites.push(call.span);
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if let Expression::Identifier(identifier) = expression
            && dispatcher(&identifier.name)
        {
            self.sites.push(identifier.span);
        }
        walk::walk_expression(self, expression);
    }

    fn visit_property_key(&mut self, key: &PropertyKey<'a>) {
        if key
            .static_name()
            .is_some_and(|name| name.as_js_str().as_str().is_some_and(dispatcher))
        {
            self.sites.push(key.span());
        }
        walk::walk_property_key(self, key);
    }
}

#[derive(Default)]
struct Handlers {
    spans: Vec<Span>,
}

impl<'a> Visit<'a> for Handlers {
    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        solid_kernel::work::tick();
        // A native element, as the call graph reads one (`Scheduled::Handler`).
        if matches!(&element.name, JSXElementName::Identifier(_)) {
            for attribute in &element.attributes {
                let JSXAttributeItem::Attribute(attribute) = attribute else {
                    continue;
                };
                let event = match &attribute.name {
                    JSXAttributeName::Identifier(name)
                        if solid_semantic::jsx::is_event_name(&name.name) =>
                    {
                        name.name[2..].to_ascii_lowercase()
                    }
                    JSXAttributeName::NamespacedName(name)
                        if matches!(name.namespace.name.as_str(), "on" | "oncapture") =>
                    {
                        name.name.name.to_string()
                    }
                    _ => continue,
                };
                if USER_EVENTS.contains(&event.as_str()) {
                    continue;
                }
                if let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value {
                    self.spans.push(container.span);
                }
            }
        }
        walk::walk_jsx_opening_element(self, element);
    }
}

/// What code the module does not see may dispatch to (#346): [`CheckCx::exposure`].
#[derive(Default)]
pub(crate) struct Exposed {
    /// The module may hand one of its elements to code it does not follow: every listener
    /// settles.
    pub(crate) handed: bool,
    /// The value spans of the handler attributes of native elements a foreign element's event
    /// may bubble to, or that a component receives.
    pub(crate) spans: Vec<Span>,
}

/// The components of Solid's runtime that only insert what they are given (the children, a
/// `fallback`): code of their own dispatches nothing to it.
const TRANSPARENT: &[&str] = &[
    "Errored", "For", "Loading", "Match", "Portal", "Repeat", "Reveal", "Show", "Switch",
];

/// The globals that call a function they are given and discard its value.
const DISCARDING: &[&str] = &[
    "queueMicrotask",
    "requestAnimationFrame",
    "requestIdleCallback",
    "setInterval",
    "setTimeout",
];

/// Where a value reached a node's parent: what that parent does with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flow {
    /// Discarded, converted to a primitive, or inserted where the module's own tree holds it.
    Contained,
    /// Handed to code the module does not follow (an argument, a component's prop, stored,
    /// exported, thrown).
    Escapes,
    /// Bound to a plain local (`const x = v`, `x = v`): the local's uses decide.
    Alias(SymbolId),
    /// Returned by a named local function: its uses decide.
    Returned(SymbolId),
    /// Returned by an anonymous function the module exports by default (`export default () =>
    /// …`): JSX written there is the importer's to render (the premise); an element the
    /// module made elsewhere is handed on.
    Exported,
}

/// A value reference to a local binding, with what it flows to.
struct Use {
    symbol: SymbolId,
    flow: Flow,
    /// As a call's callee: what the call's value flows to.
    call: Option<Flow>,
    /// As a component's tag: whether a component other than a [`TRANSPARENT`] one holds it.
    tag: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Native,
    Transparent,
    Component,
    /// A native element code the module does not see holds as a component holds its
    /// children: a custom element (`<x-tab>`, `is="…"`: its class runs on its own, may click
    /// it or what it holds), or a `<label>` whose subtree such code may click (the label's
    /// activation clicks its control, a descendant: `<label><input onClick={…} /><Child
    /// /></label>`). Its own listeners are exposed too.
    Relay,
}

struct Exposure<'s, 'a> {
    scoping: &'s oxc_semantic::Scoping,
    imports: &'s crate::Imports,
    calls: &'s solid_semantic::Calls,
    stack: Vec<oxc_ast::AstKind<'a>>,
    owners: Vec<Owner>,
    foreign: usize,
    /// The starts of the `<label>`s [`Owner::Relay`] holds.
    relays: FxHashSet<u32>,
    handed: bool,
    spans: Vec<Span>,
    /// The bindings that hold an element (a `ref`'s, a JSX value's).
    seeds: Vec<SymbolId>,
    /// The named local functions that return an element.
    factories: Vec<SymbolId>,
    /// The bindings an `export` declaration declares (`export let el`, `export const get = …`,
    /// `export function get() {}`, `export default function get() {}`): an importer reads them
    /// as an `export { … }` specifier's.
    exported: FxHashSet<SymbolId>,
    uses: Vec<Use>,
}

impl CheckCx<'_, '_> {
    /// Which listeners code the module does not see may dispatch to before the first render
    /// settles (#346), beyond the module's own dispatches ([`CheckCx::dispatches`]):
    ///
    /// - every listener, where the module may hand an element to such code ([`Exposed::handed`]):
    ///   a `ref` that is not a `let`/`var` binding or an arrow of one parameter, a spread on a
    ///   native element that is not an object literal without a `ref` (a parent's `ref` may
    ///   ride in it), an element-valued binding (a `ref`'s, a JSX value's, a named function
    ///   returning one) used in any way but a member's read or call, a test, an operand, a
    ///   plain local's initializer or a child of a native element, a JSX value placed anywhere
    ///   else, or a local component's tag (or an element factory's call) inside a component's
    ///   children or props; an `export` declaration of such a binding, or of a function
    ///   returning one; a tagged template's substitution; a `for`/`form` attribute (a label's
    ///   control, a button's form, named anywhere) on an element such code may click;
    /// - the listeners of a native element ([`Exposed::spans`]) a component holds (in its
    ///   children or a prop: it receives the element), or whose subtree holds a component's tag
    ///   (an imported child may click its own element, and the click bubbles), a child that
    ///   may be an element made elsewhere (`{props.children}`, `{x}`, a call: anything but a
    ///   literal, an operator's result, a signal or memo of primitive values, or JSX of the
    ///   same kinds), or markup set from a value (`innerHTML`); the listeners on or inside a
    ///   custom element or a `<label>` such code may click ([`Owner::Relay`]), and a value
    ///   inserted anywhere inside what a component holds. Solid's own [`TRANSPARENT`]
    ///   components insert what they are given and dispatch nothing: their children and
    ///   `fallback` are walked as the element's.
    ///
    /// Not followed: code that finds an element in the document on its own (`querySelector`,
    /// an id), the lifetime premise's. One walk of the module.
    pub(crate) fn exposure(&self) -> &Exposed {
        self.shared.listeners.exposure.get_or_init(|| {
            if self.depth().is_err() || self.calls().opaque() {
                return Exposed {
                    handed: true,
                    spans: Vec::new(),
                };
            }
            let mut walk = Exposure {
                scoping: &self.facts.scoping,
                imports: self.imports(),
                calls: self.calls(),
                stack: Vec::new(),
                owners: Vec::new(),
                foreign: 0,
                relays: FxHashSet::default(),
                handed: false,
                spans: Vec::new(),
                seeds: Vec::new(),
                factories: Vec::new(),
                exported: FxHashSet::default(),
                uses: Vec::new(),
            };
            walk.visit_program(&self.module.program);
            let handed = walk.handed || walk.resolve();
            Exposed {
                handed,
                spans: walk.spans,
            }
        })
    }
}

impl<'a> Exposure<'_, 'a> {
    fn symbol(&self, identifier: &oxc_ast::ast::IdentifierReference<'_>) -> Option<SymbolId> {
        self.scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()
    }

    fn owner(&self, element: &oxc_ast::ast::JSXElement<'_>) -> Owner {
        let opening = &element.opening_element;
        match &opening.name {
            JSXElementName::Identifier(name) => {
                if name.name.contains('-')
                    || self.relays.contains(&element.span.start)
                    || opening.attributes.iter().any(|attribute| {
                        matches!(attribute, JSXAttributeItem::Attribute(attribute)
                            if matches!(&attribute.name, JSXAttributeName::Identifier(name)
                                if name.name == "is"))
                    })
                {
                    Owner::Relay
                } else {
                    Owner::Native
                }
            }
            JSXElementName::NamespacedName(_) => Owner::Native,
            JSXElementName::IdentifierReference(identifier) => match self.symbol(identifier) {
                Some(symbol)
                    if TRANSPARENT
                        .iter()
                        .any(|name| self.imports.is_solid(symbol, name)) =>
                {
                    Owner::Transparent
                }
                _ => Owner::Component,
            },
            _ => Owner::Component,
        }
    }

    /// Whether `symbol` is a local the module declares (not an import, not a global).
    fn local(&self, symbol: SymbolId) -> bool {
        self.imports.kind(symbol).is_none()
    }

    /// What the value of the node at `span`, whose ancestors are `self.stack[..depth]`, flows
    /// to. `literal`: the node is JSX written there, whose elements' holders the walk sees
    /// (in a component's children or props, the listeners it holds are exposed one by one).
    fn flow(&self, mut span: Span, mut depth: usize, literal: bool) -> Flow {
        use oxc_ast::AstKind;
        while depth > 0 {
            solid_kernel::work::tick();
            depth -= 1;
            let inside = |outer: Span| outer.start <= span.start && span.end <= outer.end;
            match self.stack[depth] {
                AstKind::ParenthesizedExpression(_)
                | AstKind::TSAsExpression(_)
                | AstKind::TSSatisfiesExpression(_)
                | AstKind::TSNonNullExpression(_)
                | AstKind::TSTypeAssertion(_)
                | AstKind::ChainExpression(_)
                | AstKind::LogicalExpression(_) => {}
                AstKind::StaticMemberExpression(member) => {
                    if !inside(member.object.span()) {
                        return Flow::Contained;
                    }
                }
                AstKind::ComputedMemberExpression(member) => {
                    // A key is converted to a string.
                    if !inside(member.object.span()) {
                        return Flow::Contained;
                    }
                }
                AstKind::PrivateFieldExpression(member) => {
                    if !inside(member.object.span()) {
                        return Flow::Contained;
                    }
                }
                // A method's result is derived from its receiver; an argument is handed on.
                AstKind::CallExpression(call) => {
                    if !inside(call.callee.span()) {
                        return Flow::Escapes;
                    }
                }
                AstKind::ConditionalExpression(conditional) => {
                    if inside(conditional.test.span()) {
                        return Flow::Contained;
                    }
                }
                AstKind::SequenceExpression(sequence) => {
                    if !sequence
                        .expressions
                        .last()
                        .is_some_and(|last| inside(last.span()))
                    {
                        return Flow::Contained;
                    }
                }
                // An arrow's expression body is its value.
                AstKind::ArrowFunctionExpression(arrow) => {
                    return if arrow
                        .get_expression()
                        .is_some_and(|body| inside(body.span()))
                    {
                        self.returned(depth + 1)
                    } else {
                        Flow::Contained
                    };
                }
                // A tagged template's substitutions are its tag's arguments.
                AstKind::TemplateLiteral(_)
                    if depth > 0
                        && matches!(
                            self.stack[depth - 1],
                            AstKind::TaggedTemplateExpression(_)
                        ) =>
                {
                    return Flow::Escapes;
                }
                AstKind::BinaryExpression(_)
                | AstKind::UnaryExpression(_)
                | AstKind::UpdateExpression(_)
                | AstKind::TemplateLiteral(_)
                | AstKind::ExpressionStatement(_)
                | AstKind::IfStatement(_)
                | AstKind::WhileStatement(_)
                | AstKind::DoWhileStatement(_)
                | AstKind::ForStatement(_)
                | AstKind::SwitchStatement(_) => return Flow::Contained,
                AstKind::AssignmentExpression(assignment) => {
                    if inside(assignment.left.span()) {
                        return Flow::Contained;
                    }
                    return match &assignment.left {
                        oxc_ast::ast::AssignmentTarget::AssignmentTargetIdentifier(target)
                            if assignment.operator
                                == oxc_syntax::operator::AssignmentOperator::Assign =>
                        {
                            match self.symbol(target) {
                                Some(symbol) if self.local(symbol) => Flow::Alias(symbol),
                                _ => Flow::Escapes,
                            }
                        }
                        _ => Flow::Escapes,
                    };
                }
                AstKind::VariableDeclarator(declarator) => {
                    return match &declarator.id {
                        BindingPattern::BindingIdentifier(id) => {
                            id.symbol_id.get().map_or(Flow::Escapes, Flow::Alias)
                        }
                        _ => Flow::Escapes,
                    };
                }
                AstKind::ReturnStatement(_) => return self.returned(depth),
                AstKind::JSXExpressionContainer(_) | AstKind::JSXSpreadChild(_) => {
                    return self.inserted(depth, literal);
                }
                AstKind::JSXElement(_) | AstKind::JSXFragment(_) => return Flow::Contained,
                _ => return Flow::Escapes,
            }
            span = self.stack[depth].span();
        }
        Flow::Escapes
    }

    /// A JSX container at `self.stack[depth]`: a native element's or a [`TRANSPARENT`]
    /// component's child (or `fallback`) keeps the value in the module's tree, a `ref`'s value
    /// is the ref's site; anything else (a prop, a component's child, another attribute) hands
    /// it on, but JSX written there (`literal`), whose holder the walk sees.
    fn inserted(&self, depth: usize, literal: bool) -> Flow {
        if literal {
            return Flow::Contained;
        }
        use oxc_ast::AstKind;
        let attribute = depth
            .checked_sub(1)
            .and_then(|parent| match self.stack[parent] {
                AstKind::JSXAttribute(attribute) => Some(attribute),
                _ => None,
            });
        if let Some(attribute) = attribute {
            let name = match &attribute.name {
                JSXAttributeName::Identifier(name) => name.name.as_str(),
                JSXAttributeName::NamespacedName(_) => "",
            };
            let holder = self.stack[..depth]
                .iter()
                .rev()
                .find_map(|kind| match kind {
                    AstKind::JSXElement(element) => Some(self.owner(element)),
                    _ => None,
                });
            return match (name, holder) {
                ("ref", _) | ("fallback" | "children", Some(Owner::Transparent)) => Flow::Contained,
                _ => Flow::Escapes,
            };
        }
        // A child: of the innermost element around it, and of every element around that one
        // (a component holding `<div>{node}</div>` holds `node` too).
        let mut holders = self.stack[..depth]
            .iter()
            .rev()
            .filter_map(|kind| match kind {
                AstKind::JSXElement(element) => Some(self.owner(element)),
                AstKind::JSXFragment(_) => Some(Owner::Native),
                _ => None,
            })
            .peekable();
        if holders.peek().is_none() {
            return Flow::Escapes;
        }
        if holders.all(|owner| matches!(owner, Owner::Native | Owner::Transparent)) {
            Flow::Contained
        } else {
            Flow::Escapes
        }
    }

    /// A value returned by the function `self.stack[..depth]` ends in: a named local
    /// function's uses decide; an anonymous one's position (a JSX child or attribute: what
    /// holds it there renders it; a `map`'s callback: the call's value; anything else: it
    /// is handed on).
    fn returned(&self, depth: usize) -> Flow {
        use oxc_ast::AstKind;
        let Some(at) = self.stack[..depth].iter().rposition(|kind| {
            matches!(
                kind,
                AstKind::ArrowFunctionExpression(_) | AstKind::Function(_)
            )
        }) else {
            return Flow::Escapes;
        };
        if let AstKind::Function(function) = self.stack[at]
            && let Some(id) = &function.id
            && let Some(symbol) = id.symbol_id.get()
            && function.is_declaration()
        {
            return Flow::Returned(symbol);
        }
        let mut parent = at;
        while parent > 0 {
            parent -= 1;
            match self.stack[parent] {
                AstKind::ParenthesizedExpression(_)
                | AstKind::TSAsExpression(_)
                | AstKind::TSSatisfiesExpression(_) => {}
                AstKind::VariableDeclarator(declarator) => {
                    return match &declarator.id {
                        BindingPattern::BindingIdentifier(id) => {
                            id.symbol_id.get().map_or(Flow::Escapes, Flow::Returned)
                        }
                        _ => Flow::Escapes,
                    };
                }
                AstKind::JSXExpressionContainer(_) => return Flow::Contained,
                // The importer's: it renders it (the premise).
                AstKind::ExportDefaultDeclaration(_) => return Flow::Exported,
                AstKind::CallExpression(call) => {
                    let first = call
                        .arguments
                        .first()
                        .is_some_and(|first| first.span() == self.stack[at].span());
                    // A timer's or a microtask's callback: its value is discarded; Solid's
                    // `render`/`hydrate` insert what the function returns.
                    if first
                        && let Expression::Identifier(callee) = call.callee.without_parentheses()
                        && match self.symbol(callee) {
                            None => DISCARDING.contains(&callee.name.as_str()),
                            Some(symbol) => ["render", "hydrate"]
                                .iter()
                                .any(|name| self.imports.is_solid(symbol, name)),
                        }
                    {
                        return Flow::Contained;
                    }
                    let mapped = matches!(
                        call.callee.without_parentheses(),
                        Expression::StaticMemberExpression(member)
                            if matches!(member.property.name.as_str(), "map" | "flatMap")
                    ) && first;
                    return if mapped {
                        self.flow(call.span, parent, false)
                    } else {
                        Flow::Escapes
                    };
                }
                _ => return Flow::Escapes,
            }
        }
        Flow::Escapes
    }

    /// The `ref` attribute's value `value`: a `let`/`var` binding Solid assigns, or an arrow
    /// of one plain parameter; anything else may hand the element on.
    fn reference(&mut self, value: &Expression<'_>) {
        match value.without_parentheses() {
            Expression::Identifier(identifier) => match self.symbol(identifier) {
                Some(symbol) => {
                    let flags = self.scoping.symbol_flags(symbol);
                    if flags.is_variable() && !flags.is_const_variable() && self.local(symbol) {
                        self.seeds.push(symbol);
                    } else {
                        self.handed = true;
                    }
                }
                None => self.handed = true,
            },
            Expression::ArrowFunctionExpression(arrow) => {
                match (arrow.params.items.as_slice(), &arrow.params.rest) {
                    ([parameter], None) => match &parameter.pattern {
                        BindingPattern::BindingIdentifier(id)
                            if parameter.initializer.is_none() =>
                        {
                            self.seeds.extend(id.symbol_id.get());
                        }
                        _ => self.handed = true,
                    },
                    ([], None) => {}
                    _ => self.handed = true,
                }
            }
            _ => self.handed = true,
        }
    }

    /// Whether `children` (of a native element whose listeners are asked) may hold an
    /// element made by code the module does not see.
    fn foreign_children(&self, children: &[oxc_ast::ast::JSXChild<'_>]) -> bool {
        use oxc_ast::ast::JSXChild;
        children.iter().any(|child| {
            solid_kernel::work::tick();
            match child {
                JSXChild::Text(_) => false,
                JSXChild::Element(element) => self.foreign_element(element),
                JSXChild::Fragment(fragment) => self.foreign_children(&fragment.children),
                JSXChild::ExpressionContainer(container) => match &container.expression {
                    oxc_ast::ast::JSXExpression::EmptyExpression(_) => false,
                    expression => expression
                        .as_expression()
                        .is_none_or(|expression| self.foreign_value(expression)),
                },
                JSXChild::Spread(_) => true,
            }
        })
    }

    fn foreign_element(&self, element: &oxc_ast::ast::JSXElement<'_>) -> bool {
        let opening = &element.opening_element;
        match self.owner(element) {
            Owner::Component | Owner::Relay => true,
            Owner::Native => {
                opening.attributes.iter().any(|attribute| match attribute {
                    JSXAttributeItem::Attribute(attribute) => {
                        matches!(&attribute.name, JSXAttributeName::Identifier(name)
                            if matches!(name.name.as_str(), "innerHTML" | "outerHTML" | "children"))
                            && !matches!(attribute.value, Some(JSXAttributeValue::StringLiteral(_)))
                    }
                    // A spread may set `innerHTML` or `children`.
                    JSXAttributeItem::SpreadAttribute(_) => true,
                }) || self.foreign_children(&element.children)
            }
            Owner::Transparent => {
                opening.attributes.iter().any(|attribute| match attribute {
                    JSXAttributeItem::Attribute(attribute) => {
                        matches!(&attribute.name, JSXAttributeName::Identifier(name)
                            if matches!(name.name.as_str(), "fallback" | "children"))
                            && match &attribute.value {
                                Some(JSXAttributeValue::ExpressionContainer(container)) => {
                                    container
                                        .expression
                                        .as_expression()
                                        .is_some_and(|expression| self.foreign_value(expression))
                                }
                                Some(
                                    JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_),
                                ) => true,
                                _ => false,
                            }
                    }
                    JSXAttributeItem::SpreadAttribute(_) => true,
                }) || self.foreign_children(&element.children)
            }
        }
    }

    /// Whether the value `expression`, inserted as a child, may be an element made by code
    /// the module does not see: anything but a primitive literal, an operator's result, a
    /// call of a signal or memo of primitive values (`Calls::range`), JSX whose children are
    /// none, and the branches, the last expression or the function body of such.
    fn foreign_value(&self, expression: &Expression<'_>) -> bool {
        solid_kernel::work::tick();
        match super::super::rules::unwrap_ts(expression) {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::BinaryExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::UpdateExpression(_) => false,
            Expression::Identifier(identifier) => {
                !(identifier.name == "undefined" && self.symbol(identifier).is_none())
            }
            Expression::ConditionalExpression(conditional) => {
                self.foreign_value(&conditional.consequent)
                    || self.foreign_value(&conditional.alternate)
            }
            Expression::LogicalExpression(logical) => {
                self.foreign_value(&logical.left) || self.foreign_value(&logical.right)
            }
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .last()
                .is_none_or(|last| self.foreign_value(last)),
            Expression::ArrowFunctionExpression(arrow) => arrow
                .get_expression()
                .is_none_or(|body| self.foreign_value(body)),
            Expression::JSXElement(element) => self.foreign_element(element),
            Expression::JSXFragment(fragment) => self.foreign_children(&fragment.children),
            Expression::CallExpression(call) => {
                !(call.arguments.is_empty()
                    && !call.optional
                    && matches!(call.callee.without_parentheses(), Expression::Identifier(callee)
                    if self.symbol(callee).is_some_and(|symbol| self.calls.range(symbol).is_some())))
            }
            _ => true,
        }
    }

    /// After the walk: whether an element-valued binding or an element factory is handed on.
    /// A factory is `bound` when what it returns is an element-valued binding (not JSX written
    /// in it): exported, it hands the module's element to the importer, where an exported
    /// function returning JSX it writes is a component the importer renders (the premise).
    fn resolve(&mut self) -> bool {
        let mut by_symbol: FxHashMap<SymbolId, Vec<usize>> = FxHashMap::default();
        for (index, used) in self.uses.iter().enumerate() {
            by_symbol.entry(used.symbol).or_default().push(index);
        }
        let mut seen = FxHashSet::default();
        let mut values: Vec<SymbolId> = std::mem::take(&mut self.seeds);
        let mut factories: Vec<(SymbolId, bool)> = std::mem::take(&mut self.factories)
            .into_iter()
            .map(|symbol| (symbol, false))
            .collect();
        let follow = |flow: Flow,
                      bound: bool,
                      values: &mut Vec<SymbolId>,
                      factories: &mut Vec<(SymbolId, bool)>| match flow {
            Flow::Contained => false,
            Flow::Escapes => true,
            Flow::Exported => bound,
            Flow::Alias(symbol) => {
                values.push(symbol);
                false
            }
            Flow::Returned(symbol) => {
                factories.push((symbol, bound));
                false
            }
        };
        loop {
            solid_kernel::work::tick();
            if let Some(symbol) = values.pop() {
                if !seen.insert((symbol, 0u8)) {
                    continue;
                }
                if self.exported.contains(&symbol) {
                    return true;
                }
                for &index in by_symbol.get(&symbol).into_iter().flatten() {
                    let used = &self.uses[index];
                    if used.tag.is_some() || follow(used.flow, true, &mut values, &mut factories) {
                        return true;
                    }
                }
            } else if let Some((symbol, bound)) = factories.pop() {
                if !seen.insert((symbol, 1 + u8::from(bound))) {
                    continue;
                }
                if bound && self.exported.contains(&symbol) {
                    return true;
                }
                for &index in by_symbol.get(&symbol).into_iter().flatten() {
                    let used = &self.uses[index];
                    let handed = match (used.tag, used.call) {
                        (Some(foreign), _) => foreign,
                        (None, Some(call)) => follow(call, bound, &mut values, &mut factories),
                        (None, None) => follow(used.flow, bound, &mut values, &mut factories),
                    };
                    if handed {
                        return true;
                    }
                }
            } else {
                return false;
            }
        }
    }
}

impl<'a> Visit<'a> for Exposure<'_, 'a> {
    fn enter_node(&mut self, kind: oxc_ast::AstKind<'a>) {
        use oxc_ast::AstKind;
        solid_kernel::work::tick();
        match kind {
            AstKind::JSXElement(element) => {
                let opening = &element.opening_element;
                // An outermost JSX value: where it goes.
                if !matches!(
                    self.stack.last(),
                    Some(AstKind::JSXElement(_) | AstKind::JSXFragment(_))
                ) {
                    match self.flow(element.span, self.stack.len(), true) {
                        Flow::Contained => {}
                        Flow::Escapes => self.handed = true,
                        Flow::Alias(symbol) => self.seeds.push(symbol),
                        Flow::Returned(symbol) => self.factories.push(symbol),
                        // The importer's component: it renders it (the premise).
                        Flow::Exported => {}
                    }
                }
                // What code the module does not see may click in this element (#346): a
                // `<label>`'s activation clicks its control, which `for` (or a button's
                // `form`, the form it submits) may name anywhere in the document.
                if let JSXElementName::Identifier(name) = &opening.name
                    && (self.foreign > 0 || self.foreign_children(&element.children))
                {
                    if name.name == "label" {
                        self.relays.insert(element.span.start);
                    }
                    if opening.attributes.iter().any(|attribute| {
                        matches!(attribute, JSXAttributeItem::Attribute(attribute)
                            if matches!(&attribute.name, JSXAttributeName::Identifier(name)
                                if matches!(name.name.as_str(), "for" | "htmlFor" | "form")))
                    }) {
                        self.handed = true;
                    }
                }
                let owner = self.owner(element);
                if matches!(owner, Owner::Native | Owner::Relay) {
                    let mut listeners = Vec::new();
                    for attribute in &opening.attributes {
                        match attribute {
                            JSXAttributeItem::Attribute(attribute) => {
                                let listener = match &attribute.name {
                                    JSXAttributeName::Identifier(name) => {
                                        solid_semantic::jsx::is_event_name(&name.name)
                                    }
                                    JSXAttributeName::NamespacedName(name) => {
                                        matches!(name.namespace.name.as_str(), "on" | "oncapture")
                                    }
                                };
                                if listener
                                    && let Some(JSXAttributeValue::ExpressionContainer(container)) =
                                        &attribute.value
                                {
                                    listeners.push(container.span);
                                }
                            }
                            JSXAttributeItem::SpreadAttribute(spread) => {
                                let plain = match spread.argument.without_parentheses() {
                                    Expression::ObjectExpression(object) => {
                                        object.properties.iter().all(|property| match property {
                                            oxc_ast::ast::ObjectPropertyKind::ObjectProperty(
                                                property,
                                            ) => {
                                                property.key.as_expression().is_none()
                                                    && property
                                                        .key
                                                        .static_name()
                                                        .is_some_and(|name| name != "ref")
                                            }
                                            // A method or a getter may be a `ref`.
                                            _ => false,
                                        })
                                    }
                                    _ => false,
                                };
                                if !plain {
                                    self.handed = true;
                                }
                            }
                        }
                    }
                    if !listeners.is_empty()
                        && (owner == Owner::Relay
                            || self.foreign > 0
                            || self.foreign_children(&element.children))
                    {
                        self.spans.extend(listeners);
                    }
                }
                if matches!(owner, Owner::Component | Owner::Relay) {
                    self.foreign += 1;
                }
                self.owners.push(owner);
            }
            AstKind::JSXFragment(fragment) => {
                if !matches!(
                    self.stack.last(),
                    Some(AstKind::JSXElement(_) | AstKind::JSXFragment(_))
                ) {
                    match self.flow(fragment.span, self.stack.len(), true) {
                        Flow::Contained => {}
                        Flow::Escapes => self.handed = true,
                        Flow::Alias(symbol) => self.seeds.push(symbol),
                        Flow::Returned(symbol) => self.factories.push(symbol),
                        // The importer's component: it renders it (the premise).
                        Flow::Exported => {}
                    }
                }
            }
            AstKind::ExportDeclaration(export) => match &export.declaration {
                oxc_ast::ast::Declaration::VariableDeclaration(declaration) => {
                    for declarator in &declaration.declarations {
                        for id in declarator.id.get_binding_identifiers() {
                            self.exported.extend(id.symbol_id.get());
                        }
                    }
                }
                oxc_ast::ast::Declaration::FunctionDeclaration(function) => {
                    if let Some(id) = &function.id {
                        self.exported.extend(id.symbol_id.get());
                    }
                }
                _ => {}
            },
            AstKind::ExportDefaultDeclaration(export) => {
                if let oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(function) =
                    &export.declaration
                    && let Some(id) = &function.id
                {
                    self.exported.extend(id.symbol_id.get());
                }
            }
            AstKind::JSXAttribute(attribute) => {
                if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "ref")
                {
                    match &attribute.value {
                        Some(JSXAttributeValue::ExpressionContainer(container)) => {
                            if let Some(value) = container.expression.as_expression() {
                                self.reference(value);
                            }
                        }
                        _ => self.handed = true,
                    }
                }
            }
            AstKind::IdentifierReference(identifier) => {
                if let Some(reference) = identifier.reference_id.get()
                    && let reference = self.scoping.get_reference(reference)
                    && reference.is_value()
                    && let Some(symbol) = reference.symbol_id()
                    && self.local(symbol)
                {
                    let depth = self.stack.len();
                    let tag = match self.stack.last() {
                        Some(AstKind::JSXOpeningElement(_)) => {
                            // Held by a component around this one's element (not its own).
                            let own = usize::from(matches!(
                                self.owners.last(),
                                Some(Owner::Component | Owner::Relay)
                            ));
                            Some(self.foreign > own)
                        }
                        _ => None,
                    };
                    let call = match self.stack.last() {
                        Some(AstKind::CallExpression(call))
                            if call.callee.without_parentheses().span() == identifier.span =>
                        {
                            Some(self.flow(call.span, depth - 1, false))
                        }
                        _ => None,
                    };
                    let flow = if tag.is_some() {
                        Flow::Contained
                    } else {
                        self.flow(identifier.span, depth, false)
                    };
                    self.uses.push(Use {
                        symbol,
                        flow,
                        call,
                        tag,
                    });
                }
            }
            _ => {}
        }
        self.stack.push(kind);
    }

    fn leave_node(&mut self, kind: oxc_ast::AstKind<'a>) {
        self.stack.pop();
        if let oxc_ast::AstKind::JSXElement(_) = kind
            && matches!(self.owners.pop(), Some(Owner::Component | Owner::Relay))
        {
            self.foreign -= 1;
        }
    }
}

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
//! What another module does with the document (an imported child component that clicks its own
//! element, which bubbles to this module's listener; a helper handed an element) is not
//! followed (#345's follow-up).

use std::cell::OnceCell;

use oxc_ast::ast::{
    CallExpression, ComputedMemberExpression, Expression, JSXAttributeItem, JSXAttributeName,
    JSXAttributeValue, JSXElementName, JSXOpeningElement, PropertyKey, StaticMemberExpression,
};
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use rustc_hash::FxHashSet;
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
}

impl CheckCx<'_, '_> {
    /// Whether the listener `function` (a [`solid_semantic::calls::Scheduled::Handler`]) may
    /// run before the first render settles: the module may dispatch an event
    /// ([`CheckCx::dispatches`]), or `function` is bound as a listener for an event a user's
    /// input alone does not fire ([`USER_EVENTS`]): written in such an attribute's value, or
    /// held by a binding (or a plain alias of one) used in one.
    pub(crate) fn listener_settles(&self, function: FnId) -> bool {
        if self.dispatches() {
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
    /// never to run in the client build: a name [`dispatcher`] matches (a member read or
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
                .any(|span| !self.dead(span, Build::Client))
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
            scan.spans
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

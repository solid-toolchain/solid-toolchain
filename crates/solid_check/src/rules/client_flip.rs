//! **Parked (2026-12-06).** The C7 consumers were blocked twice in review, and this helper
//! with them; the fact (`Slots::derived`) shipped alone. The round-3 review's open findings,
//! for the future effective-writes fact that should replace this model:
//!
//! - An inline string `onclick=` attribute (any case: `onClick="…"` as a string, `ONCLICK`),
//!   on the listener's element or an ancestor, runs code a click reaches first and may stop
//!   it; only function listeners are looked at here.
//! - Tags that never render are listed (a denylist) where an allowlist is needed: `audio`
//!   without `controls`; SVG `defs`, `symbol`, `clipPath`, `mask`, `marker`, `pattern`, the
//!   gradients, `filter`; `datalist`, `area`, `param`, `rp`, `noembed`, `noframes`.
//! - A write before the read: an element other than a root dispatching an event (with a
//!   `flush()`) while the component runs writes the signal before its test reads it.
//! - `prefer-structured-class` never looks at the class element's JSX ancestors: a `ref` there
//!   with `stopPropagation`, or `hidden`, keeps the listener from ever running.
//!
//! Whether a plain signal provably changes its value after a function's run read it, in the
//! client build ([`flips_after_mount`]): what a rule reading a derived accessor's call (fact C7,
//! `Slots::derived`) needs before it calls the read stale. That a setter is used
//! (`Calls::changes`) is a possibility only: the write may never run (`if (false) set(true)`),
//! run before the read (`set(true); flush()` in the body), write the value held, or be undone
//! before the runtime applies it (a listener of an ancestor writing the value back while the
//! event bubbles).
//!
//! Proven only of one shape, the narrowest that settles all of these: the signal is created in
//! the function itself, with one primitive literal and no options; every use of its setter is a
//! call writing one and the same other literal, inside a listener of a native element, so
//! nothing writes it before an event and every write leaves that literal; and each root the
//! caller knows mounted holds, in a static template nothing else can reach into, a pointer
//! listener `() => set(literal)` on an element a pointer reaches.
//!
//! **The premise** (the rules that ask document it): a mounted component may receive user
//! events. A parent that unmounts it before any event (a `<Show>` closed from a microtask), CSS
//! that hides an element or stops the pointer (`display: none`, `pointer-events: none`), and a
//! listener outside what the component renders that stops the event are the caller's or the
//! page's, not the module's: no rule of this checker models them, and every report of these
//! rules assumes a component that stays mounted is used.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::symbol::SymbolId;
use solid_semantic::calls::{FnId, SolidPrimitive, Tracked};

use crate::CheckCx;

/// Whether the plain signal `getter` changes its value after the function `owner`'s run read
/// it, in the client build, while what `owner` renders stays mounted and receives user events
/// (the premise, above). `roots`: groups of elements `owner` creates, a group inserted together;
/// whatever its run renders, the caller knows it is one group. `truthiness`: the change must
/// also flip the value's truthiness (a test that reads it directly, or its `!`).
///
/// Proven when all of these hold:
///
/// - `getter` is a proven `createSignal`'s accessor (`Calls::tracked`, `Calls::range`: a
///   tuple destructured into `const`s nothing writes), declared in `owner`'s own run as
///   `const [getter, setter] = createSignal(first)`: one argument, a boolean, number, string or
///   `null` literal, and no options (a custom `equals` may hold every write equal). Each run of
///   `owner` creates its own signal, so no other run's write is shared;
/// - every reference to the setter is the callee of a direct call `setter(other)` (not `?.`,
///   one argument), every one with the same primitive literal `other`, not `===` `first` (and,
///   with `truthiness`, of the other truthiness): whatever writes run, in whatever order, the
///   signal holds `first` until the first and `other` after it, never written back;
/// - every reference to the setter is inside a listener written in place on a native element
///   ([`listener`], [`native`]): Solid attaches it to the element and only an event runs it, so
///   until one fires the signal holds `first`, read so by `owner`'s run;
/// - each group of `roots` (at least one) is [`clean`] (every element of it), and one of them
///   holds, on an element a pointer reaches ([`unreached`]: not inside one it does not), a
///   pointer event's listener ([`POINTER`], the only one of that name there) that is the arrow
///   `() => setter(other)` (expression body, not `async`), with no listener on any element
///   inside that one (a click lands on the deepest element, whose listener could stop it).
///
/// A visit of the program per question.
pub(crate) fn flips_after_mount(
    cx: &CheckCx<'_, '_>,
    getter: SymbolId,
    owner: FnId,
    truthiness: bool,
    roots: &[Vec<&JSXElement<'_>>],
) -> bool {
    let calls = cx.calls();
    if roots.is_empty()
        || cx.depth().is_err()
        || calls.opaque()
        || calls.tracked(getter) != Some(Tracked::Accessor)
        || calls.range(getter).is_none()
    {
        return false;
    }
    let Some(setter) = calls.setter(getter) else {
        return false;
    };
    let mut find = Find {
        cx,
        getter,
        setter,
        owner,
        first: None,
        in_listeners: 0,
        calls: 0,
        written: None,
        mixed: false,
        listener: false,
    };
    find.visit_program(&cx.module.program);
    let (Some(first), Some(other)) = (find.first, find.written) else {
        return false;
    };
    let references = cx.facts.scoping.get_resolved_reference_ids(setter).len();
    references > 0
        && !find.mixed
        && find.in_listeners == references
        && find.calls == references
        && other != first
        && (!truthiness || other.truthy() != first.truthy())
        && roots.iter().all(|group| {
            group.iter().all(|root| clean(cx, root))
                && group.iter().any(|root| flipped(cx, setter, root))
        })
}

/// Whether `root`'s static template is one nothing but its own listeners can reach into: it
/// and the elements nested in it as JSX children are native elements ([`native`]) with no
/// `ref`, no `use:`, `on:` or `oncapture:` directive and no spread (each may add a listener
/// that stops the event, a capture-phase one included), whose other children are text or an
/// expression that renders no element ([`inert`]). A component element or any other child may
/// render elements that do.
fn clean(cx: &CheckCx<'_, '_>, root: &JSXElement<'_>) -> bool {
    let mut work = vec![root];
    while let Some(element) = work.pop() {
        solid_kernel::work::tick();
        let opening = &element.opening_element;
        if !native(cx, opening) {
            return false;
        }
        let directive = opening.attributes.iter().any(|item| {
            matches!(
                item,
                JSXAttributeItem::Attribute(attribute)
                    if matches!(
                        &attribute.name,
                        JSXAttributeName::NamespacedName(name)
                            if matches!(name.namespace.name.as_str(), "use" | "on" | "oncapture")
                    )
            )
        });
        if directive {
            return false;
        }
        for child in &element.children {
            match child {
                JSXChild::Text(_) => {}
                JSXChild::Element(child) => work.push(child),
                JSXChild::ExpressionContainer(container) => {
                    if container
                        .expression
                        .as_expression()
                        .is_some_and(|expression| !inert(cx, expression))
                    {
                        return false;
                    }
                }
                JSXChild::Fragment(_) | JSXChild::Spread(_) => return false,
            }
        }
    }
    true
}

/// An expression a JSX child renders as text: a primitive literal, a template of such parts,
/// or a call with no argument of a source whose every value is a primitive literal
/// (`Calls::range`).
fn inert(cx: &CheckCx<'_, '_>, expression: &Expression<'_>) -> bool {
    match super::unwrap_ts(expression.without_parentheses()) {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => true,
        Expression::TemplateLiteral(template) => template
            .expressions
            .iter()
            .all(|expression| inert(cx, expression)),
        Expression::CallExpression(call) => {
            let Expression::Identifier(callee) = super::unwrap_ts(&call.callee) else {
                return false;
            };
            !call.optional
                && call.arguments.is_empty()
                && callee
                    .reference_id
                    .get()
                    .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
                    .is_some_and(|symbol| cx.calls().range(symbol).is_some())
        }
        _ => false,
    }
}

/// Whether `root`'s static template ([`clean`]) holds, on an element a pointer reaches, a
/// pointer listener `() => setter(…)` with no listener inside that element.
fn flipped(cx: &CheckCx<'_, '_>, setter: SymbolId, root: &JSXElement<'_>) -> bool {
    let mut work = vec![root];
    while let Some(element) = work.pop() {
        solid_kernel::work::tick();
        if unreached(&element.opening_element) {
            continue;
        }
        let writes = element.opening_element.attributes.iter().any(|item| {
            let JSXAttributeItem::Attribute(attribute) = item else {
                return false;
            };
            if !pointer(attribute) || repeated(&element.opening_element, attribute) {
                return false;
            }
            let Some(Expression::ArrowFunctionExpression(arrow)) = listener(attribute) else {
                return false;
            };
            let Some(Expression::CallExpression(call)) =
                arrow.get_expression().map(|body| super::unwrap_ts(body))
            else {
                return false;
            };
            let Expression::Identifier(callee) = super::unwrap_ts(&call.callee) else {
                return false;
            };
            !arrow.r#async
                && callee
                    .reference_id
                    .get()
                    .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
                    == Some(setter)
        });
        if writes && quiet(element) {
            return true;
        }
        work.extend(element.children.iter().filter_map(|child| match child {
            JSXChild::Element(child) => Some(&**child),
            _ => None,
        }));
    }
    false
}

/// Whether `attribute`'s name is written more than once on `element`.
fn repeated(element: &JSXOpeningElement<'_>, attribute: &JSXAttribute<'_>) -> bool {
    element
        .attributes
        .iter()
        .filter(|item| {
            matches!(item, JSXAttributeItem::Attribute(other) if other.name.get_identifier().name == attribute.name.get_identifier().name)
        })
        .count()
        > 1
}

/// Whether no element inside `element` (its static template) has a listener (`onX`).
fn quiet(element: &JSXElement<'_>) -> bool {
    let mut work: Vec<&JSXElement<'_>> = vec![element];
    while let Some(inner) = work.pop() {
        solid_kernel::work::tick();
        let listens = !std::ptr::eq(inner, element)
            && inner.opening_element.attributes.iter().any(|item| {
                matches!(
                    item,
                    JSXAttributeItem::Attribute(attribute)
                        if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name.starts_with("on"))
                )
            });
        if listens {
            return false;
        }
        work.extend(inner.children.iter().filter_map(|child| match child {
            JSXChild::Element(child) => Some(&**child),
            _ => None,
        }));
    }
    true
}

/// The elements whose content no pointer reaches (sorted): not rendered (`<template>`'s
/// content, `<script>`, `<style>`, the document's head), or hidden until opened (a
/// `<dialog>` or `<details>` without a static `open`, see [`unreached`]).
const UNRENDERED: &[&str] = &[
    "base", "head", "link", "meta", "noscript", "script", "style", "template", "title",
];

/// Whether no pointer reaches `element` (nor anything inside it): an [`UNRENDERED`] tag; a
/// `<dialog>` or `<details>` with no static `open` attribute (written bare or with a string);
/// an `<input>` whose `type` is `hidden` or not a static string; any element `disabled`,
/// `inert` or `hidden`, whatever the value (a dynamic one may be true).
fn unreached(element: &JSXOpeningElement<'_>) -> bool {
    let JSXElementName::Identifier(tag) = &element.name else {
        return true;
    };
    let attribute = |name: &str| {
        element.attributes.iter().find_map(|item| match item {
            JSXAttributeItem::Attribute(attribute) if attribute.is_identifier(name) => {
                Some(attribute)
            }
            _ => None,
        })
    };
    fn static_value<'b>(attribute: &'b JSXAttribute<'_>) -> Option<&'b str> {
        match &attribute.value {
            None => Some(""),
            Some(JSXAttributeValue::StringLiteral(literal)) => literal.value.as_str(),
            _ => None,
        }
    }
    let tag = tag.name.as_str();
    UNRENDERED.binary_search(&tag).is_ok()
        || (matches!(tag, "dialog" | "details")
            && attribute("open")
                .and_then(|open| static_value(open))
                .is_none())
        || (tag == "input"
            && attribute("type").is_some_and(|kind| {
                static_value(kind).is_none_or(|kind| kind.eq_ignore_ascii_case("hidden"))
            }))
        || ["disabled", "inert", "hidden"]
            .iter()
            .any(|name| attribute(name).is_some())
}

/// A native element whose listeners only an event runs: a lower-case tag the DOM or SSR output
/// lays out (not a universal renderer's), no spread (it may replace a listener), no `ref` (it
/// may dispatch an event while the element is created).
fn native(cx: &CheckCx<'_, '_>, element: &JSXOpeningElement<'_>) -> bool {
    let JSXElementName::Identifier(tag) = &element.name else {
        return false;
    };
    !cx.options.universal_tag(&tag.name)
        && !cx.render_config().may_be_universal(&tag.name)
        && element.attributes.iter().all(|item| match item {
            JSXAttributeItem::Attribute(attribute) => !matches!(
                &attribute.name,
                JSXAttributeName::Identifier(name) if name.name == "ref"
            ),
            JSXAttributeItem::SpreadAttribute(_) => false,
        })
}

/// A primitive literal written as such.
#[derive(Clone, Copy, PartialEq)]
enum Literal<'a> {
    Boolean(bool),
    Null,
    /// Never `NaN`: a literal written as such is not.
    Number(f64),
    String(&'a str),
}

impl<'a> Literal<'a> {
    fn of(expression: &Expression<'a>) -> Option<Literal<'a>> {
        match expression {
            Expression::BooleanLiteral(literal) => Some(Literal::Boolean(literal.value)),
            Expression::NullLiteral(_) => Some(Literal::Null),
            Expression::NumericLiteral(literal) => Some(Literal::Number(literal.value)),
            Expression::StringLiteral(literal) => literal.value.as_str().map(Literal::String),
            _ => None,
        }
    }

    fn truthy(self) -> bool {
        match self {
            Literal::Boolean(value) => value,
            Literal::Null => false,
            Literal::Number(value) => value != 0.0,
            Literal::String(value) => !value.is_empty(),
        }
    }
}

struct Find<'c, 'x, 'a> {
    cx: &'c CheckCx<'x, 'a>,
    getter: SymbolId,
    setter: SymbolId,
    owner: FnId,
    /// The signal's literal, once its declaration in `owner` is found as proven.
    first: Option<Literal<'a>>,
    /// The setter's references inside listeners.
    in_listeners: usize,
    /// The setter's references that are the callee of a call `setter(literal)`.
    calls: usize,
    /// The literal those calls write, the first one's.
    written: Option<Literal<'a>>,
    /// Two of those calls write different literals.
    mixed: bool,
    /// Inside a listener.
    listener: bool,
}

impl<'a> Find<'_, '_, 'a> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        let reference = identifier.reference_id.get()?;
        self.cx.facts.scoping.get_reference(reference).symbol_id()
    }

    /// `const [getter, setter] = createSignal(literal)`, in `owner`'s own run.
    fn declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.kind != VariableDeclarationKind::Const {
            return;
        }
        for declarator in &declaration.declarations {
            let BindingPattern::ArrayPattern(pattern) = &declarator.id else {
                continue;
            };
            let binds = |index: usize, symbol: SymbolId| {
                matches!(
                    pattern.elements.get(index),
                    Some(Some(BindingPattern::BindingIdentifier(binding)))
                        if binding.symbol_id.get() == Some(symbol)
                )
            };
            if !binds(0, self.getter) || !binds(1, self.setter) || pattern.rest.is_some() {
                continue;
            }
            let calls = self.cx.calls();
            let Some(Expression::CallExpression(call)) =
                declarator.init.as_ref().map(|init| super::unwrap_ts(init))
            else {
                continue;
            };
            let proven = calls.primitive(call.node_id()).is_some_and(|primitive| {
                primitive.proven && primitive.primitive == SolidPrimitive::CreateSignal
            });
            if proven
                && call.arguments.len() == 1
                && calls.enclosing(declarator.span.start) == self.owner
                && let Some(first) = call.arguments[0].as_expression().and_then(Literal::of)
            {
                self.first = Some(first);
            }
        }
    }
}

/// The listener an `onX` attribute (an upper-case third letter) holds written in place: an
/// arrow or a function expression. Any event: what the setter's references need.
fn listener<'b, 'a>(attribute: &'b JSXAttribute<'a>) -> Option<&'b Expression<'a>> {
    let JSXAttributeName::Identifier(name) = &attribute.name else {
        return None;
    };
    if !name
        .name
        .strip_prefix("on")
        .and_then(|rest| rest.chars().next())
        .is_some_and(|first| first.is_ascii_uppercase())
    {
        return None;
    }
    let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
        return None;
    };
    match container.expression.as_expression()? {
        value @ (Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)) => {
            Some(value)
        }
        _ => None,
    }
}

/// The events a pointer fires at any element it reaches, by the listener's name (`onClick`:
/// Solid 2.0.4 binds `name[2..]` lowercased). Sorted. Not `onLoad` (an `<img>`'s), not
/// `onClickCapture` (the event `clickcapture`, which nothing fires), not the keyboard's (a
/// focusable element's).
const POINTER: &[&str] = &[
    "onAuxClick",
    "onClick",
    "onContextMenu",
    "onDblClick",
    "onMouseDown",
    "onMouseEnter",
    "onMouseLeave",
    "onMouseMove",
    "onMouseOut",
    "onMouseOver",
    "onMouseUp",
    "onPointerDown",
    "onPointerEnter",
    "onPointerLeave",
    "onPointerMove",
    "onPointerOut",
    "onPointerOver",
    "onPointerUp",
];

/// Whether `attribute` is a pointer event's listener ([`POINTER`]).
fn pointer(attribute: &JSXAttribute<'_>) -> bool {
    matches!(&attribute.name, JSXAttributeName::Identifier(name) if POINTER.binary_search(&name.name.as_str()).is_ok())
}

impl<'a> Visit<'a> for Find<'_, '_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        self.declaration(declaration);
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::Identifier(callee) = super::unwrap_ts(&call.callee)
            && self.symbol(callee) == Some(self.setter)
            && !call.optional
            && call.arguments.len() == 1
            && let Some(value) = call.arguments[0].as_expression().and_then(Literal::of)
        {
            self.calls += 1;
            match self.written {
                None => self.written = Some(value),
                Some(written) => self.mixed |= written != value,
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self.listener && self.symbol(identifier) == Some(self.setter) {
            self.in_listeners += 1;
        }
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        if self.listener || !native(self.cx, element) {
            return walk::walk_jsx_opening_element(self, element);
        }
        self.visit_jsx_element_name(&element.name);
        for item in &element.attributes {
            let value = match item {
                JSXAttributeItem::Attribute(attribute) => listener(attribute),
                JSXAttributeItem::SpreadAttribute(_) => None,
            };
            match value {
                Some(value) => {
                    self.listener = true;
                    self.visit_expression(value);
                    self.listener = false;
                }
                None => self.visit_jsx_attribute_item(item),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// Searched by bisection.
    #[test]
    fn the_tag_tables_are_sorted() {
        assert!(super::POINTER.is_sorted());
        assert!(super::UNRENDERED.is_sorted());
    }
}

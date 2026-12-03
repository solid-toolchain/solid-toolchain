//! The uses of a set of bindings in the positions of a component's JSX that the compiler tracks:
//! what `solid/reactivity` and `solid/no-destructure` read to decide that a value read once in
//! the component's body is shown where the compiler would have tracked the read itself.
//!
//! A tracked position is a JSX attribute value (not an event handler, not a `ref`) or a JSX
//! child expression, not marked `/*@static*/`, and not inside a function written there (that
//! function runs when it is called, which the compiler does not decide). A spread attribute is
//! not one (the object is merged as it is).

use std::cell::Cell;

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::SymbolId;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::{ScopeFlags, ScopeId};

use super::{Scopes, unwrap_ts};
use crate::CheckCx;

/// How a use reads the binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    /// As a whole value: `{name}`, `title={name}`, `a[name]`. The span is the identifier's.
    Whole(Span),
    /// A shorthand object property, `{ name }`: the span is the property's.
    Shorthand(Span),
    /// Read through: the object of a member (`name.kind`, `name?.kind`, `name!.kind`) or the
    /// callee of a call (`name()`). The span is the identifier's.
    Through(Span),
}

/// Calls `found` with each use of a binding in `wanted` (by symbol) in a tracked position of
/// `node`'s JSX, the scope it is written in included, and `true`. With
/// [`TrackedUses::everywhere`], also with every other use, and `false`. `found` is called in
/// source order.
pub(crate) struct TrackedUses<'s, 'c, 'a, W, F> {
    cx: &'s CheckCx<'c, 'a>,
    wanted: W,
    found: F,
    scopes: Scopes,
    /// Inside a tracked JSX expression: the functions entered there.
    container: Option<u32>,
    /// Every use is wanted, not only those in tracked JSX.
    everywhere: bool,
}

impl<'s, 'c, 'a, W, F> TrackedUses<'s, 'c, 'a, W, F>
where
    W: Fn(SymbolId) -> bool,
    F: FnMut(SymbolId, Use, ScopeId, bool),
{
    pub(crate) fn new(cx: &'s CheckCx<'c, 'a>, wanted: W, found: F) -> Self {
        Self {
            cx,
            wanted,
            found,
            scopes: Scopes::default(),
            container: None,
            everywhere: false,
        }
    }

    /// Reports every use, `false` for those outside tracked JSX.
    pub(crate) fn everywhere(mut self) -> Self {
        self.everywhere = true;
        self
    }

    /// Hands a use to `found`, when it is wanted where it is.
    fn report(&mut self, symbol: SymbolId, at: Use) {
        let top = self.at_top();
        if top || self.everywhere {
            (self.found)(symbol, at, self.scopes.current(), top);
        }
    }

    fn wanted(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        let symbol = self
            .cx
            .facts
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()?;
        (self.wanted)(symbol).then_some(symbol)
    }

    fn at_top(&self) -> bool {
        self.container == Some(0)
    }

    /// A use read through `object` (a member's object, a call's callee), when it is a wanted
    /// binding; whether it was one.
    fn through(&mut self, object: &Expression<'_>) -> bool {
        let Expression::Identifier(identifier) = unwrap_ts(object) else {
            return false;
        };
        let Some(symbol) = self.wanted(identifier) else {
            return false;
        };
        self.report(symbol, Use::Through(identifier.span));
        true
    }

    /// A JSX expression the compiler tracks, visited with `container` set.
    fn tracked(&mut self, expression: &Expression<'a>) {
        let marked = self
            .cx
            .facts
            .jsx()
            .get(expression.node_id())
            .is_some_and(|dynamic| dynamic.marked);
        let outer = self.container.replace(0);
        if marked {
            self.container = None;
        }
        self.visit_expression(expression);
        self.container = outer;
    }

    fn untracked(&mut self, expression: &Expression<'a>) {
        let outer = self.container.take();
        self.visit_expression(expression);
        self.container = outer;
    }
}

/// An attribute whose value is not read in a tracked position: an event handler (`onClick`,
/// `on:click`) or a `ref`.
pub(crate) fn untracked_attribute(name: &JSXAttributeName<'_>) -> bool {
    match name {
        JSXAttributeName::Identifier(name) => {
            name.name == "ref"
                || name
                    .name
                    .strip_prefix("on")
                    .is_some_and(|rest| !rest.is_empty())
        }
        JSXAttributeName::NamespacedName(name) => {
            matches!(name.namespace.name.as_str(), "on" | "oncapture")
        }
    }
}

impl<'a, W, F> Visit<'a> for TrackedUses<'_, '_, 'a, W, F>
where
    W: Fn(SymbolId) -> bool,
    F: FnMut(SymbolId, Use, ScopeId, bool),
{
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn enter_scope(&mut self, _: ScopeFlags, scope: &Cell<Option<ScopeId>>) {
        self.scopes.enter(scope);
    }

    fn leave_scope(&mut self) {
        self.scopes.leave();
    }

    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        if let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
            && let Some(expression) = container.expression.as_expression()
        {
            if untracked_attribute(&attribute.name) {
                self.untracked(expression);
            } else {
                self.tracked(expression);
            }
            return;
        }
        walk::walk_jsx_attribute(self, attribute);
    }

    fn visit_jsx_child(&mut self, child: &JSXChild<'a>) {
        if let JSXChild::ExpressionContainer(container) = child
            && let Some(expression) = container.expression.as_expression()
        {
            self.tracked(expression);
            return;
        }
        walk::walk_jsx_child(self, child);
    }

    fn visit_jsx_spread_attribute(&mut self, attribute: &JSXSpreadAttribute<'a>) {
        let outer = self.container.take();
        walk::walk_jsx_spread_attribute(self, attribute);
        self.container = outer;
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if let Some(depth) = &mut self.container {
            *depth += 1;
        }
        walk::walk_function(self, function, flags);
        if let Some(depth) = &mut self.container {
            *depth -= 1;
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        if let Some(depth) = &mut self.container {
            *depth += 1;
        }
        walk::walk_arrow_function_expression(self, arrow);
        if let Some(depth) = &mut self.container {
            *depth -= 1;
        }
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if property.shorthand
            && let Expression::Identifier(value) = &property.value
            && let Some(symbol) = self.wanted(value)
        {
            self.report(symbol, Use::Shorthand(property.span));
            return;
        }
        walk::walk_object_property(self, property);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if !self.through(&member.object) {
            walk::walk_static_member_expression(self, member);
        }
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if !self.through(&member.object) {
            self.visit_expression(&member.object);
        }
        self.visit_expression(&member.expression);
    }

    fn visit_private_field_expression(&mut self, member: &PrivateFieldExpression<'a>) {
        if !self.through(&member.object) {
            walk::walk_private_field_expression(self, member);
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if !self.through(&call.callee) {
            self.visit_expression(&call.callee);
        }
        for argument in &call.arguments {
            self.visit_argument(argument);
        }
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(symbol) = self.wanted(identifier) {
            self.report(symbol, Use::Whole(identifier.span()));
        }
    }
}

/// Whether a binding in `wanted` is read, in `component`, anywhere but where Solid binds the
/// value once by design: the value itself of a native element's event handler or `ref` (the
/// DOM output binds it once), a component's tag (`<Icon />` creates that component once), a
/// value marked `/*@static*/`. A binding read only there, or never, holds what reading the
/// prop there would have: nothing a later value could change.
pub(crate) fn read_beyond_once(
    cx: &CheckCx<'_, '_>,
    component: crate::ComponentFn<'_, '_>,
    wanted: impl Fn(SymbolId) -> bool,
) -> bool {
    let mut visitor = BeyondOnce {
        cx,
        wanted,
        functions: 0,
        once: Vec::new(),
        found: false,
    };
    component.visit(&mut visitor);
    visitor.found
}

struct BeyondOnce<'s, 'c, 'a, W> {
    cx: &'s CheckCx<'c, 'a>,
    wanted: W,
    /// Functions entered, the component's own included.
    functions: u32,
    /// For each JSX expression or tag entered: whether Solid reads its value once.
    once: Vec<bool>,
    found: bool,
}

impl<W: Fn(SymbolId) -> bool> BeyondOnce<'_, '_, '_, W> {
    fn marked(&self, expression: &Expression<'_>) -> bool {
        self.cx
            .facts
            .jsx()
            .get(expression.node_id())
            .is_some_and(|dynamic| dynamic.marked)
    }

    fn expression<'a>(&mut self, expression: &Expression<'a>, once: bool)
    where
        Self: Visit<'a>,
    {
        self.once.push(once || self.marked(expression));
        self.visit_expression(expression);
        self.once.pop();
    }
}

/// A native element whose event handlers and `ref` the DOM output binds once: a lowercase tag
/// that is not a custom element or a universal renderer's.
fn native(cx: &CheckCx<'_, '_>, name: &JSXElementName<'_>) -> bool {
    matches!(name, JSXElementName::Identifier(tag)
        if !tag.name.contains('-') && !cx.options.universal_tag(&tag.name))
}

impl<'a, W: Fn(SymbolId) -> bool> Visit<'a> for BeyondOnce<'_, '_, 'a, W> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.functions += 1;
        walk::walk_function(self, function, flags);
        self.functions -= 1;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.functions += 1;
        walk::walk_arrow_function_expression(self, arrow);
        self.functions -= 1;
    }

    fn visit_jsx_element_name(&mut self, name: &JSXElementName<'a>) {
        self.once.push(true);
        walk::walk_jsx_element_name(self, name);
        self.once.pop();
    }

    fn visit_jsx_closing_element(&mut self, element: &JSXClosingElement<'a>) {
        self.visit_jsx_element_name(&element.name);
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        let native = native(self.cx, &element.name);
        self.visit_jsx_element_name(&element.name);
        for item in &element.attributes {
            match item {
                JSXAttributeItem::Attribute(attribute) => {
                    if let Some(JSXAttributeValue::ExpressionContainer(container)) =
                        &attribute.value
                        && let Some(expression) = container.expression.as_expression()
                    {
                        let once = native && untracked_attribute(&attribute.name);
                        self.expression(expression, once);
                    } else {
                        walk::walk_jsx_attribute(self, attribute);
                    }
                }
                JSXAttributeItem::SpreadAttribute(spread) => {
                    self.expression(&spread.argument, false);
                }
            }
        }
    }

    fn visit_jsx_child(&mut self, child: &JSXChild<'a>) {
        if let JSXChild::ExpressionContainer(container) = child
            && let Some(expression) = container.expression.as_expression()
        {
            self.expression(expression, false);
            return;
        }
        walk::walk_jsx_child(self, child);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self.found {
            return;
        }
        let Some(symbol) = identifier
            .reference_id
            .get()
            .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id())
        else {
            return;
        };
        if !(self.wanted)(symbol) {
            return;
        }
        let once = self.functions <= 1 && self.once.last().is_some_and(|once| *once);
        self.found = !once;
    }
}

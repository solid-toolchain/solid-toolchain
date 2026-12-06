//! What may stop a native element's template in the client build (#277):
//! [`CheckCx::template_stops`].
//!
//! Question: in the client build, which dynamic parts of the template holding a native element
//! are not proven to complete normally? Solid 2.0.4's compiler (`@solidjs/babel-plugin` 2.0.3,
//! the DOM and hydratable outputs) builds a template's root native element and every native
//! element written directly inside it as one template, then binds its event handlers and refs,
//! then runs every insert (each dynamic child, each component created, later siblings too),
//! then creates one effect computing every dynamic attribute of every element of the template,
//! in source order. A part that throws stops what comes after it: an insert, every attribute;
//! an attribute, the ones after it, and the effect never re-runs.
//!
//! Answer: the parts not proven, at most two (two already stop every attribute), each by the
//! span of its value (an attribute's expression, an insert's expression) or of the attribute,
//! child or element that holds it. A part is proven, by a positive list (`completes`):
//!
//! - a literal (a template only without substitutions);
//! - a read of a proven `createSignal(value)`'s getter, called with no argument (Solid 2.0.4's
//!   plain signal read; a derived signal is a memo, not one);
//! - a static member read of the template's own function's props parameter (a plain name,
//!   without a default, never written): the premise's data;
//! - `!`, `?:`, `&&`, `||`, `??`, parentheses and TypeScript's assertions over proven
//!   operands; a template or a `+` whose every operand converts to a string without running
//!   code (a primitive literal, or `?:`, `&&`, `||`, `??` and `!` over such operands, their
//!   tests proven): `` `btn ${on() ? "on" : ""}` ``;
//! - an event handler (`on…`, not namespaced) holding a function literal;
//! - a static attribute (no value, or a string);
//! - a nested native element (its own parts, in the same template), text;
//! - a component tag of a function of the module the completion list proves returns wherever
//!   it is called (research F1, `Oracle::first_abrupt`: it reads none of its props), with no
//!   spread, each prop proven or a function literal, its children text or proven
//!   expressions.
//!
//! Everything else is a stop: a call, a member read of anything else, an operator converting
//! a value, a `ref`, a spread, a namespaced attribute (`on:`, `prop:`, `attr:`), a function
//! inserted as a child, JSX in a child or an attribute (a template of its own, run in the
//! insert), a fragment child, an imported or unknown component, a custom element (its
//! properties may run its setters), a `<template>` element (its content is no child the
//! compiler's walk reaches).
//!
//! Not judged: the value a proven part yields (a signal holding a `Symbol` throws in
//! `setAttribute`), the code before the template (`CheckCx::executes` at the element's tag),
//! and anything outside the template (a fragment's sibling, the rest of the component).
//!
//! Cost: one walk of the module on first use, each template's parts judged once; each
//! component's proof that it returns asked once.

use std::cell::{OnceCell, RefCell};

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::calls::{Calls, FnId, FunctionKind, Role, SiteKind, SolidPrimitive};
use solid_semantic::components::ComponentShapes;
use solid_semantic::effects::{Ask, Completion, Oracle};
use solid_semantic::host::Build;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Option<TemplateStops>>;

/// Each template's stops, by its native elements ([`CheckCx::template_stops`]).
pub struct TemplateStops {
    /// Each native element of a template, by its node: its template's index.
    template: FxHashMap<NodeId, usize>,
    /// Each template's stops, at most two.
    stops: Vec<Vec<Span>>,
}

impl CheckCx<'_, '_> {
    /// The dynamic parts of the template holding the native element at `node` (its
    /// `JSXElement`) not proven to complete normally in the client build (module
    /// documentation), at most two. `None` where nothing is known: the module's call graph is
    /// opaque, or `node` is no native element of a template.
    pub fn template_stops(&self, node: NodeId) -> Option<&[Span]> {
        let stops = self
            .shared
            .template_stops
            .get_or_init(|| {
                let completion = self.completion()?;
                let calls = self.calls();
                let shapes = ComponentShapes::find_used(&self.module.program, calls);
                Some(self.completes_oracle(Build::Client, |oracle, ask| {
                    let mut walk = Templates {
                        shapes: &shapes,
                        calls,
                        completion,
                        oracle,
                        ask,
                        scoping: &self.facts.scoping,
                        signals: calls
                            .primitive_calls()
                            .filter(|(_, call)| {
                                call.primitive == SolidPrimitive::CreateSignal
                                    && call.proven
                                    && call.value_first
                            })
                            .filter_map(|(_, call)| call.getter)
                            .collect(),
                        components: calls
                            .ids()
                            .flat_map(|id| calls.sites_from(id))
                            .filter(|site| site.kind == SiteKind::Callback(Role::Render))
                            .map(|site| (site.span.start, site.to))
                            .collect(),
                        returns: RefCell::default(),
                        props: Vec::new(),
                        found: TemplateStops {
                            template: FxHashMap::default(),
                            stops: Vec::new(),
                        },
                    };
                    walk.visit_program(&self.module.program);
                    walk.found
                }))
            })
            .as_ref()?;
        let index = *stops.template.get(&node)?;
        Some(&stops.stops[index])
    }
}

/// The walk behind [`CheckCx::template_stops`].
struct Templates<'w, 'o> {
    calls: &'w Calls,
    completion: &'w Completion,
    oracle: &'w Oracle<'o>,
    ask: Ask,
    scoping: &'w oxc_semantic::Scoping,
    /// The getters of the proven `createSignal(value)` calls.
    signals: FxHashSet<SymbolId>,
    /// The module's component tags: each render site's start (its tag's name), with the
    /// function it renders.
    components: FxHashMap<u32, FnId>,
    /// Each component's proof that it returns, asked once.
    returns: RefCell<FxHashMap<FnId, bool>>,
    /// The component-shaped functions.
    shapes: &'w ComponentShapes,
    /// The functions the walk is in, innermost last: each one's props parameter, when it is a
    /// plain name without a default, never written.
    props: Vec<Option<SymbolId>>,
    found: TemplateStops,
}

/// A native element of a template (not a component, not a member or namespaced tag).
fn native<'e>(element: &'e JSXElement<'_>) -> Option<&'e str> {
    match &element.opening_element.name {
        JSXElementName::Identifier(name) => Some(name.name.as_str()),
        _ => None,
    }
}

impl Templates<'_, '_> {
    /// Enters the function at `node`: its props parameter, when it is component-shaped
    /// (`ComponentShapes`: a component's props are the premise's data, a callback's first
    /// parameter is whatever its caller passes).
    fn enter(&mut self, node: NodeId, params: &FormalParameters<'_>) {
        if !self.shapes.contains(node) {
            self.props.push(None);
            return;
        }
        let props = params.items.first().and_then(|item| match &item.pattern {
            BindingPattern::BindingIdentifier(id) if item.initializer.is_none() => {
                id.symbol_id.get().filter(|symbol| {
                    !self
                        .scoping
                        .get_resolved_references(*symbol)
                        .any(|reference| reference.is_write())
                })
            }
            _ => None,
        });
        self.props.push(props);
    }

    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.scoping
            .get_reference(identifier.reference_id())
            .symbol_id()
    }

    fn stop(&mut self, template: usize, span: Span) {
        let stops = &mut self.found.stops[template];
        if stops.len() < 2 {
            stops.push(span);
        }
    }

    /// Whether evaluating `expression` completes normally (module documentation).
    fn completes(&self, expression: &Expression<'_>, props: Option<SymbolId>) -> bool {
        match expression.get_inner_expression() {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_) => true,
            Expression::TemplateLiteral(template) => template
                .expressions
                .iter()
                .all(|part| self.converts(part, props)),
            Expression::CallExpression(call) => {
                !call.optional
                    && call.arguments.is_empty()
                    && matches!(call.callee.get_inner_expression(), Expression::Identifier(getter)
                        if self.symbol(getter).is_some_and(|symbol| self.signals.contains(&symbol)))
            }
            Expression::StaticMemberExpression(member) => {
                matches!(member.object.get_inner_expression(), Expression::Identifier(object)
                    if props.is_some() && self.symbol(object) == props)
            }
            Expression::UnaryExpression(unary) => {
                unary.operator == UnaryOperator::LogicalNot
                    && self.completes(&unary.argument, props)
            }
            Expression::ConditionalExpression(conditional) => {
                self.completes(&conditional.test, props)
                    && self.completes(&conditional.consequent, props)
                    && self.completes(&conditional.alternate, props)
            }
            Expression::LogicalExpression(logical) => {
                self.completes(&logical.left, props) && self.completes(&logical.right, props)
            }
            Expression::BinaryExpression(binary) => {
                binary.operator == BinaryOperator::Addition && self.converts(expression, props)
            }
            _ => false,
        }
    }

    /// Whether evaluating `expression` completes normally and yields a primitive that converts
    /// to a string without running code.
    fn converts(&self, expression: &Expression<'_>, props: Option<SymbolId>) -> bool {
        match expression.get_inner_expression() {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_) => true,
            Expression::TemplateLiteral(template) => template
                .expressions
                .iter()
                .all(|part| self.converts(part, props)),
            Expression::UnaryExpression(unary) => {
                unary.operator == UnaryOperator::LogicalNot
                    && self.completes(&unary.argument, props)
            }
            Expression::ConditionalExpression(conditional) => {
                self.completes(&conditional.test, props)
                    && self.converts(&conditional.consequent, props)
                    && self.converts(&conditional.alternate, props)
            }
            // A falsy left operand is a primitive.
            Expression::LogicalExpression(logical) if logical.operator == LogicalOperator::And => {
                self.completes(&logical.left, props) && self.converts(&logical.right, props)
            }
            Expression::LogicalExpression(logical) => {
                self.converts(&logical.left, props) && self.converts(&logical.right, props)
            }
            Expression::BinaryExpression(binary) => {
                binary.operator == BinaryOperator::Addition
                    && self.converts(&binary.left, props)
                    && self.converts(&binary.right, props)
            }
            _ => false,
        }
    }

    /// Whether the component tag `element` creates a component proven to return, with every
    /// prop and child it is given proven (module documentation).
    fn component(&self, element: &JSXElement<'_>, props: Option<SymbolId>) -> bool {
        let opening = &element.opening_element;
        let JSXElementName::IdentifierReference(name) = &opening.name else {
            return false;
        };
        let Some(&function) = self.components.get(&name.span.start) else {
            return false;
        };
        let attributes = opening.attributes.iter().all(|attribute| match attribute {
            JSXAttributeItem::Attribute(attribute) => match &attribute.value {
                None | Some(JSXAttributeValue::StringLiteral(_)) => true,
                Some(JSXAttributeValue::ExpressionContainer(container)) => {
                    match container.expression.as_expression() {
                        None => true,
                        Some(expression) => {
                            matches!(
                                expression.get_inner_expression(),
                                Expression::ArrowFunctionExpression(_)
                                    | Expression::FunctionExpression(_)
                            ) || self.completes(expression, props)
                        }
                    }
                }
                Some(_) => false,
            },
            JSXAttributeItem::SpreadAttribute(_) => false,
        });
        let children = element.children.iter().all(|child| match child {
            JSXChild::Text(_) => true,
            JSXChild::ExpressionContainer(container) => container
                .expression
                .as_expression()
                .is_none_or(|expression| self.completes(expression, props)),
            _ => false,
        });
        attributes
            && children
            && *self
                .returns
                .borrow_mut()
                .entry(function)
                .or_insert_with(|| {
                    let info = self.calls.get(function);
                    info.kind == FunctionKind::Function
                        && !info.deferred
                        && !info.derived
                        && !self.completion.lazy(function)
                        && self
                            .oracle
                            .first_abrupt(self.completion, function, None, self.ask)
                            .is_none()
                })
    }

    /// Judges the native element `element` of template `index` and the native elements
    /// written directly inside it, and walks what they hold for templates of their own.
    fn template<'a>(&mut self, element: &JSXElement<'a>, index: usize, props: Option<SymbolId>) {
        solid_kernel::work::tick();
        self.found.template.insert(element.node_id(), index);
        let opening = &element.opening_element;
        // A custom element's properties may run its setters; a `<template>`'s content is no
        // child the compiler's walk reaches.
        if native(element).is_none_or(|tag| tag == "template" || tag.contains('-')) {
            self.stop(index, opening.name.span());
        }
        for attribute in &opening.attributes {
            match attribute {
                JSXAttributeItem::SpreadAttribute(spread) => {
                    self.stop(index, spread.span);
                    self.visit_jsx_spread_attribute(spread);
                }
                JSXAttributeItem::Attribute(attribute) => {
                    let proven = match (&attribute.name, &attribute.value) {
                        (JSXAttributeName::Identifier(name), _) if name.name == "ref" => false,
                        (JSXAttributeName::Identifier(_), None)
                        | (
                            JSXAttributeName::Identifier(_),
                            Some(JSXAttributeValue::StringLiteral(_)),
                        ) => true,
                        (
                            JSXAttributeName::Identifier(name),
                            Some(JSXAttributeValue::ExpressionContainer(container)),
                        ) => match container.expression.as_expression() {
                            None => true,
                            // A listener: the compiler's event rule (`on` and an upper-case
                            // letter), bound before the inserts.
                            Some(expression)
                                if name.name.starts_with("on")
                                    && name.name[2..]
                                        .starts_with(|c: char| c.is_ascii_uppercase()) =>
                            {
                                matches!(
                                    expression.get_inner_expression(),
                                    Expression::ArrowFunctionExpression(_)
                                        | Expression::FunctionExpression(_)
                                )
                            }
                            Some(expression) => self.completes(expression, props),
                        },
                        _ => false,
                    };
                    if !proven {
                        let span = match &attribute.value {
                            Some(JSXAttributeValue::ExpressionContainer(container)) => container
                                .expression
                                .as_expression()
                                .map_or(attribute.span, GetSpan::span),
                            _ => attribute.span,
                        };
                        self.stop(index, span);
                    }
                    if let Some(value) = &attribute.value {
                        self.visit_jsx_attribute_value(value);
                    }
                }
            }
        }
        for child in &element.children {
            match child {
                JSXChild::Text(_) => {}
                JSXChild::Element(child) if native(child).is_some() => {
                    self.template(child, index, props);
                }
                JSXChild::Element(child) => {
                    if !self.component(child, props) {
                        self.stop(index, child.span);
                    }
                    walk::walk_jsx_element(self, child);
                }
                JSXChild::ExpressionContainer(container) => {
                    if let Some(expression) = container.expression.as_expression()
                        && !self.completes(expression, props)
                    {
                        self.stop(index, expression.span());
                    }
                    self.visit_jsx_expression_container(container);
                }
                JSXChild::Fragment(fragment) => {
                    self.stop(index, fragment.span);
                    self.visit_jsx_fragment(fragment);
                }
                JSXChild::Spread(spread) => {
                    self.stop(index, spread.span);
                    self.visit_jsx_spread_child(spread);
                }
            }
        }
    }
}

impl<'a> Visit<'a> for Templates<'_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.enter(function.node_id(), &function.params);
        walk::walk_function(self, function, flags);
        self.props.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.enter(arrow.node_id(), &arrow.params);
        walk::walk_arrow_function_expression(self, arrow);
        self.props.pop();
    }

    /// A native element reached here is a template's root: one written directly inside a
    /// native element is judged with its root ([`Templates::template`]).
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if native(element).is_some() {
            let index = self.found.stops.len();
            self.found.stops.push(Vec::new());
            let props = self.props.last().copied().flatten();
            self.template(element, index, props);
        } else {
            walk::walk_jsx_element(self, element);
        }
    }
}

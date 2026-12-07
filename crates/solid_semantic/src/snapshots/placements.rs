//! Where each identifier reference of a module is read ([`Placements`]): the use index the
//! `solid/reactivity` stack and `solid/no-destructure` share, built by one walk of the module.
//!
//! Question: for a reference, how does the code read the binding ([`Read`]), is it in a JSX
//! position the compiler tracks ([`Placement::tracked`]), and did the author mark that position
//! static ([`Placement::marked`])? With, from the same walk, two answers the timing fact needs:
//! the module's component-shaped functions with their props objects ([`Placements::components`],
//! the props premise of `super`), and what each function literal given first to a call returns
//! ([`Placements::results`]: whether a memo's value is computed from a read).
//!
//! # Confident core
//!
//! - **Tracked**: the reference is in a JSX attribute's value (not an event handler's, not a
//!   `ref`'s: [`untracked_attribute`]) or a JSX child expression, and in no function written
//!   there (that function runs when it is called, which the compiler does not decide). A spread
//!   attribute is not one (the object is merged as it is).
//! - **Marked**: the reference is inside a JSX expression that a static-marker comment precedes
//!   (`{/*@static*/ value}`, the compiler's own reading: `crate::jsx::Dynamic::marked`), or in a
//!   spread that opens with one, at any depth, inside functions written there too. The author
//!   said the compiler must not track it: no consumer reports or rewrites such a use.
//! - **[`Read`]**: `Whole` only when replacing the identifier by another expression of the same
//!   value means the same program: not the callee of a call or of `new`, nor the tag of a
//!   template (the receiver, or what is constructed, would change), not a member's object (the value may be reactive however reached),
//!   not a JSX tag (an opening tag and its closing tag are two references).
//! - **Results**: for a function literal written as the first argument of a call, the
//!   expressions its own code returns (an arrow's expression body, each `return`'s argument),
//!   down to the operand that is the value: the last of a comma expression, nothing under
//!   `void`. A read outside them (a statement, a comma expression's head) runs, and the value
//!   returned is not computed from it.
//!
//! A reference the walk does not reach (a type's, a declaration's) has no placement.
//!
//! # Cost
//!
//! One walk of the module, on first use; a constant amount per node, and per function given
//! first to a call one pass over its own statements (no expression is entered: a function
//! written inside is not walked again). Answers are constant time, by `ReferenceId`.

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use super::{PropsObject, Sources, props_objects, strip};
use crate::components::Finder;
use crate::jsx::JsxFacts;

/// How a reference reads its binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// As a whole value: `{name}`, `title={name}`, `a[name]`, `f(name)`.
    Whole,
    /// A shorthand object property, `{ name }` (the property's span is the identifier's).
    Shorthand,
    /// Read through: the object of a member (`name.kind`, `name?.kind`, `name!.kind`,
    /// `<name.Item />`), the callee of a call or of `new` (`name()`), the tag of a template.
    Through,
    /// A JSX tag (`<Name />`, and its closing tag).
    Tag,
}

/// Where one reference is read ([`Placements::of`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// The identifier.
    pub span: Span,
    pub read: Read,
    /// In a JSX position the compiler tracks (see the module documentation).
    pub tracked: bool,
    /// Inside a JSX expression marked static.
    pub marked: bool,
    /// Inside the value of a property of a `style` or `class` object written in place on a
    /// native element (through parentheses), a value a static-marker comment precedes:
    /// (the element's `JSXElement`, the value's node). Whether the compiler honours the marker
    /// there is the render facts' (it does only where it splits the object, on the DOM): the
    /// consumer asks them (`solid_check`'s `CheckCx::written_once_marked`, #323).
    pub part: Option<(NodeId, NodeId)>,
}

/// One function of the module that may be a component ([`crate::components`]): whether it is
/// one is [`Component::is_component`], its uses deciding first.
#[derive(Clone, Debug)]
pub struct Component {
    /// The function's node.
    pub node: NodeId,
    /// What the shape rule says of it: a candidate, or excluded by its name only.
    pub shape: crate::components::Shape,
    /// Its props objects (the props premise of `super`), sorted by symbol.
    pub props: Vec<PropsObject>,
}

impl Component {
    /// Whether it is a component: its shape, or a proven Solid render of it
    /// ([`crate::components::Shape::decide`]).
    pub fn is_component(&self, calls: &crate::calls::Calls) -> bool {
        self.shape.decide(|| calls.function_use(self.node))
    }
}

/// The module's use index (see the module documentation).
#[derive(Debug, Default)]
pub struct Placements {
    uses: Vec<Option<Placement>>,
    components: Vec<Component>,
    results: FxHashMap<NodeId, Vec<Span>>,
}

impl Placements {
    /// The index of `program`. `sources` gives the bindings and the imports the props objects
    /// are found with.
    pub fn find(program: &Program<'_>, jsx: &JsxFacts, sources: &dyn Sources) -> Placements {
        let mut walk = Walk {
            jsx,
            renderers: crate::components::renderers(sources.imports()),
            sources,
            finder: Finder::default(),
            results: sources.solid().sources,
            container: None,
            marked: 0,
            element: None,
            part: None,
            parts: Vec::new(),
            found: Placements::default(),
        };
        walk.visit_program(program);
        walk.found
    }

    /// Where `reference` is read, when the walk reached it. Constant time.
    pub fn of(&self, reference: ReferenceId) -> Option<Placement> {
        self.uses.get(reference.index()).copied().flatten()
    }

    /// The module's functions that may be components, inner ones first: which are is
    /// [`Component::is_component`], asked of the call graph by whoever holds it (the walk does
    /// not build it).
    pub fn components(&self) -> &[Component] {
        &self.components
    }

    /// What the function literal at `function`, given first to a call, returns (see the module
    /// documentation). `None` for any other function.
    pub fn results(&self, function: NodeId) -> Option<&[Span]> {
        self.results.get(&function).map(Vec::as_slice)
    }
}

/// An attribute whose value is not read in a tracked position: an event handler (`onClick`,
/// `on:click`) or a `ref`.
pub fn untracked_attribute(name: &JSXAttributeName<'_>) -> bool {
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

struct Walk<'s> {
    jsx: &'s JsxFacts,
    /// The module imports what renders a function by its binding
    /// ([`crate::components::renderers`]).
    renderers: bool,
    sources: &'s dyn Sources,
    finder: Finder,
    /// Whether the module imports a primitive that computes a source: only then is what a
    /// function literal returns ever asked.
    results: bool,
    /// Inside a tracked JSX expression: the functions entered there.
    container: Option<u32>,
    /// The marked JSX expressions entered.
    marked: u32,
    /// The native element whose attributes the walk is in.
    element: Option<NodeId>,
    /// [`Placement::part`] where the walk is.
    part: Option<(NodeId, NodeId)>,
    /// The parts of the `style` or `class` object the walk is in: each value's span, and its
    /// [`Placement::part`].
    parts: Vec<(Span, (NodeId, NodeId))>,
    found: Placements,
}

impl<'a> Walk<'_> {
    fn place(&mut self, identifier: &IdentifierReference<'_>, read: Read) {
        let Some(reference) = identifier.reference_id.get() else {
            return;
        };
        let index = reference.index();
        if self.found.uses.len() <= index {
            self.found.uses.resize(index + 1, None);
        }
        self.found.uses[index] = Some(Placement {
            span: identifier.span,
            read,
            tracked: self.container == Some(0),
            marked: self.marked > 0,
            part: self.part,
        });
    }

    /// A use read through `object` (a member's object, a call's callee), when it is an
    /// identifier; whether it was one.
    fn through(&mut self, object: &Expression<'_>) -> bool {
        let Expression::Identifier(identifier) = strip(object) else {
            return false;
        };
        self.place(identifier, Read::Through);
        true
    }

    fn is_marked(&self, expression: &Expression<'_>) -> bool {
        self.jsx
            .get(expression.node_id())
            .is_some_and(|dynamic| dynamic.marked)
    }

    /// A JSX container's expression, visited as tracked or not.
    fn contained(
        &mut self,
        container: &JSXExpressionContainer<'a>,
        expression: &Expression<'a>,
        tracked: bool,
    ) {
        self.finder
            .enter(AstKind::JSXExpressionContainer(container));
        let marked = self.is_marked(expression);
        let outer = std::mem::replace(&mut self.container, tracked.then_some(0));
        self.marked += u32::from(marked);
        self.visit_expression(expression);
        self.marked -= u32::from(marked);
        self.container = outer;
    }

    fn function(
        &mut self,
        kind: AstKind<'a>,
        walk: impl FnOnce(&mut Self),
    ) -> Option<crate::components::Shape> {
        self.finder.enter(kind);
        if let Some(depth) = &mut self.container {
            *depth += 1;
        }
        walk(self);
        if let Some(depth) = &mut self.container {
            *depth -= 1;
        }
        // The functions that may be components: their uses decide later, where the call graph
        // is at hand (`Component::is_component`).
        self.finder
            .leave_shape(kind)
            .filter(|shape| shape.possible(self.renderers))
    }

    fn component(
        &mut self,
        node: NodeId,
        shape: crate::components::Shape,
        params: &FormalParameters<'_>,
        body: &[Statement<'_>],
    ) {
        let props = props_objects(params, body, self.sources);
        self.found.components.push(Component { node, shape, props });
    }

    /// Records what the function literal `argument`, given first to a call, returns.
    fn results(&mut self, argument: &Expression<'_>) {
        let mut spans = Vec::new();
        let node = match strip(argument) {
            Expression::ArrowFunctionExpression(arrow) => {
                match arrow.body.as_function_body() {
                    Some(body) => returned(&body.statements, &mut spans),
                    None => {
                        if let Some(body) = arrow.body.as_expression() {
                            result(body, &mut spans);
                        }
                    }
                }
                arrow.node_id()
            }
            Expression::FunctionExpression(function) => {
                if let Some(body) = &function.body {
                    returned(&body.statements, &mut spans);
                }
                function.node_id()
            }
            _ => return,
        };
        self.found.results.insert(node, spans);
    }
}

/// The operand of `expression` that is its value: the last of a comma expression, nothing
/// under `void`.
fn result(expression: &Expression<'_>, spans: &mut Vec<Span>) {
    let mut expression = strip(expression);
    while let Expression::SequenceExpression(sequence) = expression {
        match sequence.expressions.last() {
            Some(last) => expression = strip(last),
            None => return,
        }
    }
    if matches!(expression, Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::Void)
    {
        return;
    }
    spans.push(expression.span());
}

/// Each `return`'s argument in `statements`, the function's own (an explicit stack: nested
/// blocks cost no stack, and no expression is entered).
fn returned<'b, 'a>(statements: &'b [Statement<'a>], spans: &mut Vec<Span>) {
    let mut stack: Vec<&'b Statement<'a>> = statements.iter().rev().collect();
    while let Some(statement) = stack.pop() {
        solid_kernel::work::tick();
        match statement {
            Statement::ReturnStatement(statement) => {
                if let Some(argument) = &statement.argument {
                    result(argument, spans);
                }
            }
            Statement::BlockStatement(block) => stack.extend(block.body.iter().rev()),
            Statement::IfStatement(branch) => {
                stack.extend(&branch.alternate);
                stack.push(&branch.consequent);
            }
            Statement::ForStatement(each) => stack.push(&each.body),
            Statement::ForInStatement(each) => stack.push(&each.body),
            Statement::ForOfStatement(each) => stack.push(&each.body),
            Statement::WhileStatement(each) => stack.push(&each.body),
            Statement::DoWhileStatement(each) => stack.push(&each.body),
            Statement::LabeledStatement(labeled) => stack.push(&labeled.body),
            Statement::SwitchStatement(switch) => {
                for case in switch.cases.iter().rev() {
                    stack.extend(case.consequent.iter().rev());
                }
            }
            Statement::TryStatement(tried) => {
                if let Some(finalizer) = &tried.finalizer {
                    stack.extend(finalizer.body.iter().rev());
                }
                if let Some(handler) = &tried.handler {
                    stack.extend(handler.body.body.iter().rev());
                }
                stack.extend(tried.block.body.iter().rev());
            }
            _ => {}
        }
    }
}

impl<'a> Visit<'a> for Walk<'_> {
    fn enter_node(&mut self, _: AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.finder.enter(AstKind::JSXElement(element));
        solid_kernel::work::tick();
        let native = !crate::jsx::is_component_tag(&element.opening_element.name);
        let outer = std::mem::replace(&mut self.element, native.then(|| element.node_id()));
        self.visit_jsx_opening_element(&element.opening_element);
        self.element = None;
        for child in &element.children {
            self.visit_jsx_child(child);
        }
        if let Some(closing) = &element.closing_element {
            self.visit_jsx_closing_element(closing);
        }
        self.element = outer;
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.finder.enter(AstKind::JSXFragment(fragment));
        walk::walk_jsx_fragment(self, fragment);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        self.finder.enter(AstKind::VariableDeclarator(declarator));
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        self.finder.enter(AstKind::MethodDefinition(method));
        walk::walk_method_definition(self, method);
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        self.finder.enter(AstKind::PropertyDefinition(property));
        walk::walk_property_definition(self, property);
    }

    fn visit_object_method_property(&mut self, property: &ObjectMethodProperty<'a>) {
        self.finder.enter(AstKind::ObjectMethodProperty(property));
        walk::walk_object_method_property(self, property);
    }

    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        // A container that is no attribute's value and no child (none today): not tracked.
        self.finder
            .enter(AstKind::JSXExpressionContainer(container));
        walk::walk_jsx_expression_container(self, container);
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        let part = self
            .parts
            .iter()
            .find(|(span, _)| *span == property.value.span())
            .map(|&(_, part)| part);
        let Some(part) = part else {
            if property.shorthand
                && let Expression::Identifier(value) = &property.value
            {
                self.place(value, Read::Shorthand);
                return;
            }
            walk::walk_object_property(self, property);
            return;
        };
        self.visit_property_key(&property.key);
        let outer = self.part.replace(part);
        self.visit_expression(&property.value);
        self.part = outer;
    }

    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        if let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
            && let Some(expression) = container.expression.as_expression()
        {
            let tracked = !untracked_attribute(&attribute.name);
            // A `style` or `class` object on a native element: each property value a comment
            // precedes ([`Placement::part`]).
            let object = match (&attribute.name, self.element) {
                (JSXAttributeName::Identifier(name), Some(element))
                    if matches!(name.name.as_str(), "style" | "class") =>
                {
                    match expression.without_parentheses() {
                        Expression::ObjectExpression(object) => Some((element, object)),
                        _ => None,
                    }
                }
                _ => None,
            };
            let Some((element, object)) = object else {
                self.contained(container, expression, tracked);
                return;
            };
            let parts: Vec<(Span, NodeId)> = object
                .properties
                .iter()
                .filter_map(|property| match property {
                    ObjectPropertyKind::ObjectProperty(property)
                        if !property.shorthand
                            && self
                                .jsx
                                .get(property.value.node_id())
                                .is_some_and(|dynamic| dynamic.marked) =>
                    {
                        Some((property.value.span(), property.value.node_id()))
                    }
                    _ => None,
                })
                .collect();
            if parts.is_empty() {
                self.contained(container, expression, tracked);
                return;
            }
            // Each identifier placed in a part's value is the part's ([`Walk::parts`]).
            let outer = std::mem::replace(
                &mut self.parts,
                parts
                    .into_iter()
                    .map(|(span, value)| (span, (element, value)))
                    .collect(),
            );
            self.contained(container, expression, tracked);
            self.parts = outer;
            return;
        }
        walk::walk_jsx_attribute(self, attribute);
    }

    fn visit_jsx_child(&mut self, child: &JSXChild<'a>) {
        if let JSXChild::ExpressionContainer(container) = child
            && let Some(expression) = container.expression.as_expression()
        {
            self.contained(container, expression, true);
            return;
        }
        walk::walk_jsx_child(self, child);
    }

    fn visit_jsx_spread_attribute(&mut self, attribute: &JSXSpreadAttribute<'a>) {
        let marked = self
            .jsx
            .get(attribute.node_id())
            .is_some_and(|dynamic| dynamic.opens_marked);
        let outer = self.container.take();
        self.marked += u32::from(marked);
        walk::walk_jsx_spread_attribute(self, attribute);
        self.marked -= u32::from(marked);
        self.container = outer;
    }

    fn visit_jsx_element_name(&mut self, name: &JSXElementName<'a>) {
        match name {
            JSXElementName::IdentifierReference(identifier) => self.place(identifier, Read::Tag),
            _ => walk::walk_jsx_element_name(self, name),
        }
    }

    fn visit_jsx_member_expression_object(&mut self, object: &JSXMemberExpressionObject<'a>) {
        match object {
            JSXMemberExpressionObject::IdentifierReference(identifier) => {
                self.place(identifier, Read::Through);
            }
            _ => walk::walk_jsx_member_expression_object(self, object),
        }
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let component = self.function(AstKind::Function(function), |walk| {
            walk::walk_function(walk, function, flags);
        });
        if let Some(shape) = component {
            let body = function
                .body
                .as_ref()
                .map_or(&[][..], |body| &body.statements);
            self.component(function.node_id(), shape, &function.params, body);
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let component = self.function(AstKind::ArrowFunctionExpression(arrow), |walk| {
            walk::walk_arrow_function_expression(walk, arrow);
        });
        if let Some(shape) = component {
            let body = arrow
                .body
                .as_function_body()
                .map_or(&[][..], |body| &body.statements);
            self.component(arrow.node_id(), shape, &arrow.params, body);
        }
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
        self.finder.enter(AstKind::CallExpression(call));
        if self.results
            && let Some(first) = call.arguments.first().and_then(Argument::as_expression)
        {
            self.results(first);
        }
        if !self.through(&call.callee) {
            self.visit_expression(&call.callee);
        }
        for argument in &call.arguments {
            self.visit_argument(argument);
        }
    }

    fn visit_new_expression(&mut self, new: &NewExpression<'a>) {
        if !self.through(&new.callee) {
            self.visit_expression(&new.callee);
        }
        for argument in &new.arguments {
            self.visit_argument(argument);
        }
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        if !self.through(&tagged.tag) {
            self.visit_expression(&tagged.tag);
        }
        self.visit_template_literal(&tagged.quasi);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        self.place(identifier, Read::Whole);
    }
}

/// The symbols of `props`, as [`super::Timing::find`] takes its premise: those every member of
/// which may change (no key hidden).
pub fn premise<'c>(components: impl IntoIterator<Item = &'c Component>) -> Vec<SymbolId> {
    let mut symbols: Vec<SymbolId> = components
        .into_iter()
        .flat_map(|component| &component.props)
        .filter(|object| object.hidden.is_empty())
        .map(|object| object.symbol)
        .collect();
    symbols.sort_unstable();
    symbols.dedup();
    symbols
}

//! What a name inside a JSX root is bound to: whether it is a constant or a function, and the
//! string, number or boolean it holds, when that is known where the root reads it.
//!
//! One rule, the same in every output mode: a reference sees the declaration it resolves to
//! through scoping, wherever a read of it there can succeed. A never-reassigned `const` or `let`
//! read either throws (its temporal dead zone) or yields its initializer, so a value known there
//! is the value every successful read gets.
//!
//! - An import is initialized before the module runs, and a function declaration when its
//!   scope is entered: both are seen everywhere in their scope.
//! - A `const` or `let` declarator is initialized when it completes. In the function that
//!   declares it, code before the declarator in source order that runs where it is written (a
//!   top-level JSX root, an initializer) can never read it: every run of it is in the temporal
//!   dead zone, so nothing is known there. Everywhere else in its scope it is seen: after the
//!   declarator (a later declarator of the same declaration included), inside a nested
//!   function, which runs when it is called, and in a JSX root nested in another root's
//!   expression, which Solid renders when that expression is evaluated (a condition, a getter,
//!   an effect: possibly later). So a component the refresh transform hoists above the
//!   module's constants folds them as before.
//! - A `var` is hoisted as `undefined` and assigned when a declarator runs, so a read can
//!   succeed with the wrong value. It is seen only where it is provably assigned: in the
//!   function that declares it, after every declaration of it, each of which runs whenever the
//!   function body does (only plain blocks between it and the body: no branch, loop, `switch`,
//!   `try` or label). The last declarator's value is the one seen.
//! - Parameters, `catch` parameters, classes, enums, namespaces and globals: nothing is known.
//!
//! A value or flag is known only for a name never reassigned anywhere in the module.
//!
//! One walk in source order computes it. An initializer in a nested function can read a
//! declaration the walk reaches later (`function C() { const c = P + "x"; } const P = "a";`):
//! it reads the previous walk's answer, and the walk is repeated until those answers hold
//! (once more per such chain; never for a module without one).

use std::cell::RefCell;

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::{
    node::NodeId,
    scope::{ScopeFlags, ScopeId},
    symbol::{SymbolFlags, SymbolId},
};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::static_value::{Resolve, StaticValue, static_expression};

/// What a declaration a reference sees is known to be.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BindingFacts {
    /// `const`, or an import.
    pub is_const: bool,
    /// A function declaration, or a `const` or `let` initialized with a function or arrow.
    pub is_function: bool,
    /// The string or number its initializer folds to, unless the name is ever reassigned.
    pub value: Option<StaticValue>,
    /// Its initializer when that is a boolean literal, unless the name is ever reassigned.
    pub flag: Option<bool>,
}

/// What one reference sees.
#[derive(Clone, Debug, PartialEq)]
pub enum Visible {
    /// An initialized declaration (see the module docs).
    Binding(BindingFacts),
    /// Nothing known: no declaration, or one not initialized there or with nothing to know.
    Unbound,
    /// The identifier has no reference to resolve.
    Unknown,
}

impl Visible {
    pub fn value(&self) -> Option<&StaticValue> {
        self.binding().and_then(|facts| facts.value.as_ref())
    }

    pub fn flag(&self) -> Option<bool> {
        self.binding().and_then(|facts| facts.flag)
    }

    pub fn binding(&self) -> Option<&BindingFacts> {
        match self {
            Visible::Binding(facts) => Some(facts),
            Visible::Unbound | Visible::Unknown => None,
        }
    }
}

/// What every identifier the JSX transform may evaluate sees: the identifiers of each JSX
/// root's attribute values and children, reached through the operators static evaluation looks
/// through (never into functions or nested JSX, which are roots of their own).
#[derive(Debug, Default)]
pub struct StaticValues {
    visible: FxHashMap<NodeId, Visible>,
}

impl StaticValues {
    pub fn get(&self, reference: NodeId) -> Option<&Visible> {
        self.visible.get(&reference)
    }

    pub fn len(&self) -> usize {
        self.visible.len()
    }

    pub fn is_empty(&self) -> bool {
        self.visible.is_empty()
    }
}

pub(crate) fn analyze(
    program: &Program<'_>,
    scoping: &Scoping,
    reassigned: &FxHashSet<String>,
    shows: Option<&crate::ShowFacts>,
) -> StaticValues {
    let mut previous = FxHashMap::default();
    loop {
        let mut collector = Collector {
            scoping,
            reassigned,
            shows,
            initialized: FxHashMap::default(),
            previous,
            borrowed: RefCell::new(Vec::new()),
            later: Vec::new(),
            vars: FxHashMap::default(),
            straight: true,
            jsx: Vec::new(),
            containers: 0,
            visible: FxHashMap::default(),
        };
        collector.visit_program(program);
        let held = collector
            .borrowed
            .borrow()
            .iter()
            .all(|(symbol, facts)| collector.initialized.get(symbol) == facts.as_ref());
        if held {
            let mut visible = collector.visible;
            for (node, symbol) in collector.later {
                let answer = collector
                    .initialized
                    .get(&symbol)
                    .map_or(Visible::Unbound, |facts| Visible::Binding(facts.clone()));
                visible.insert(node, answer);
            }
            return StaticValues { visible };
        }
        previous = collector.initialized;
    }
}

/// The declarators of a `var` the walk has reached.
struct Var {
    seen: usize,
    /// Each of them runs whenever its function body does.
    straight: bool,
    /// The last one's.
    facts: BindingFacts,
}

/// One walk in source order: a declaration is recorded when it is initialized, and a root's
/// identifiers are answered when the walk reaches the root.
struct Collector<'s> {
    scoping: &'s Scoping,
    reassigned: &'s FxHashSet<String>,
    /// The `<Show>` elements `lowerShow` rewrites: their children are a root of their own.
    shows: Option<&'s crate::ShowFacts>,
    /// The declarations initialized so far, by symbol.
    initialized: FxHashMap<SymbolId, BindingFacts>,
    /// Every declaration the previous walk initialized: what an initializer in a nested function
    /// reads of one this walk has not reached yet.
    previous: FxHashMap<SymbolId, BindingFacts>,
    /// The answers initializers took from `previous`, to check against this walk's.
    borrowed: RefCell<Vec<(SymbolId, Option<BindingFacts>)>>,
    /// Root identifiers in a nested function whose declaration the walk has not reached yet:
    /// answered once it has walked everything.
    later: Vec<(NodeId, SymbolId)>,
    /// The `var`s whose declarators the walk has reached.
    vars: FxHashMap<SymbolId, Var>,
    /// Whether the statement being walked runs whenever its function body does: only plain
    /// blocks between it and the body.
    straight: bool,
    /// The expression-container depth at each JSX element or fragment being walked: a JSX node
    /// entered at a deeper one sits in an expression, and is a root of its own.
    jsx: Vec<u32>,
    containers: u32,
    visible: FxHashMap<NodeId, Visible>,
}

impl Collector<'_> {
    fn initialize(&mut self, binding: &BindingIdentifier<'_>, facts: BindingFacts) {
        let Some(symbol) = binding.symbol_id.get() else {
            return;
        };
        // Only a function declaration's overloads declare a symbol twice here.
        let held = self.initialized.entry(symbol).or_default();
        held.is_const |= facts.is_const;
        held.is_function |= facts.is_function;
        if facts.value.is_some() {
            held.value = facts.value;
        }
        if facts.flag.is_some() {
            held.flag = facts.flag;
        }
    }

    /// Imports and function declarations, initialized when their scope is entered.
    fn hoist(&mut self, statement: &Statement<'_>) {
        let function = match statement {
            Statement::FunctionDeclaration(function) => function,
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::FunctionDeclaration(function) => function,
                _ => return,
            },
            Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(function) => function,
                _ => return,
            },
            Statement::ImportDeclaration(import) => {
                for specifier in import.specifiers.iter().flatten() {
                    let facts = BindingFacts {
                        is_const: true,
                        ..BindingFacts::default()
                    };
                    self.initialize(specifier.local(), facts);
                }
                return;
            }
            _ => return,
        };
        // A `var` or parameter of the same name is the same binding, assigned later.
        if let Some(id) = &function.id
            && id.symbol_id.get().is_some_and(|symbol| {
                !self
                    .scoping
                    .symbol_flags(symbol)
                    .contains(SymbolFlags::FunctionScopedVariable)
            })
        {
            let facts = BindingFacts {
                is_function: true,
                ..BindingFacts::default()
            };
            self.initialize(id, facts);
        }
    }

    /// A declarator, once it completes: a `const` or `let` is initialized, a `var` counted.
    fn declarator(&mut self, kind: VariableDeclarationKind, declarator: &VariableDeclarator<'_>) {
        let is_const = kind == VariableDeclarationKind::Const;
        let var = kind == VariableDeclarationKind::Var;
        if !(var || is_const || kind == VariableDeclarationKind::Let) {
            return;
        }
        let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
            let mut bindings = Vec::new();
            binding_identifiers(&declarator.id, &mut bindings);
            for binding in bindings {
                let facts = BindingFacts {
                    is_const,
                    ..BindingFacts::default()
                };
                self.declared(binding, var, facts);
            }
            return;
        };
        let mut facts = BindingFacts {
            is_const,
            ..BindingFacts::default()
        };
        if let Some(init) = &declarator.init {
            facts.is_function = matches!(
                init,
                Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
            );
            if !self.reassigned.contains(binding.name.as_str()) {
                if let Expression::BooleanLiteral(literal) = init {
                    facts.flag = Some(literal.value);
                }
                // Evaluated before the binding is initialized: it does not see itself.
                facts.value = static_expression(init, &Now(self));
            }
        }
        self.declared(binding, var, facts);
    }

    fn declared(&mut self, binding: &BindingIdentifier<'_>, var: bool, facts: BindingFacts) {
        if !var {
            self.initialize(binding, facts);
            return;
        }
        let Some(symbol) = binding.symbol_id.get() else {
            return;
        };
        let straight = self.straight;
        let held = self.vars.entry(symbol).or_insert(Var {
            seen: 0,
            straight: true,
            facts: BindingFacts::default(),
        });
        held.seen += 1;
        held.straight &= straight;
        held.facts = facts;
    }

    /// What `identifier` sees now, or the symbol of a declaration the walk has not reached yet
    /// that a read there may still see: one in an enclosing function, or any when the read is
    /// `deferred` (a nested root's).
    fn lookup(
        &self,
        identifier: &IdentifierReference<'_>,
        deferred: bool,
    ) -> Result<Visible, SymbolId> {
        let Some(reference) = identifier.reference_id.get() else {
            return Ok(Visible::Unknown);
        };
        let scope = self.scoping.get_reference(reference).scope_id();
        let Some(symbol) = self
            .scoping
            .scope_ancestors(scope)
            .find_map(|scope| self.scoping.get_binding(scope, identifier.name))
        else {
            return Ok(Visible::Unbound);
        };
        if let Some(facts) = self.initialized.get(&symbol) {
            return Ok(Visible::Binding(facts.clone()));
        }
        let declared_in = self.function_scope(self.scoping.symbol_scope_id(symbol));
        if let Some(var) = self.vars.get(&symbol) {
            // Every declaration of it is one of these declarators, each run before this read
            // (oxc lists the first declaration among the redeclarations once there is one).
            let declarations = self.scoping.symbol_redeclarations(symbol).len().max(1);
            let known = var.straight
                && var.seen == declarations
                && self.function_scope(scope) == declared_in;
            return Ok(if known {
                Visible::Binding(var.facts.clone())
            } else {
                Visible::Unbound
            });
        }
        if deferred || self.function_scope(scope) != declared_in {
            return Err(symbol);
        }
        Ok(Visible::Unbound)
    }

    /// The function (or the module) whose body `scope` is in.
    fn function_scope(&self, scope: ScopeId) -> ScopeId {
        self.scoping
            .scope_ancestors(scope)
            .find(|&scope| self.scoping.scope_flags(scope).is_function())
            .unwrap_or_else(|| self.scoping.root_scope_id())
    }

    fn record(&mut self, identifiers: Vec<&IdentifierReference<'_>>, deferred: bool) {
        for identifier in identifiers {
            match self.lookup(identifier, deferred) {
                Ok(visible) => {
                    self.visible.insert(identifier.node_id(), visible);
                }
                Err(symbol) => self.later.push((identifier.node_id(), symbol)),
            }
        }
    }

    /// Records what every evaluable identifier of a JSX root sees. A root nested in another
    /// root's expression is rendered when that expression is evaluated, which Solid may do later
    /// (a condition, a getter, an effect): its reads are deferred.
    fn query_root(&mut self, root: JsxRoot<'_, '_>) {
        let nested = !self.jsx.is_empty();
        let mut identifiers = Vec::new();
        let shows = self.shows;
        match root {
            JsxRoot::Element(element) => element_identifiers(element, shows, &mut identifiers),
            JsxRoot::Fragment(fragment) => {
                children_identifiers(&fragment.children, shows, &mut identifiers)
            }
        }
        self.record(identifiers, nested);
    }

    /// A lowered `<Show>`'s children: the fragment its ternary renders, a root of its own.
    fn query_show_body(&mut self, element: &JSXElement<'_>) {
        if self
            .shows
            .is_some_and(|shows| shows.get(element.node_id()).is_some())
        {
            let mut identifiers = Vec::new();
            children_identifiers(&element.children, self.shows, &mut identifiers);
            self.record(identifiers, true);
        }
    }

    fn is_root(&self) -> bool {
        self.jsx.last().is_none_or(|&depth| self.containers > depth)
    }
}

/// Resolves an initializer's identifiers as they are when it is evaluated.
struct Now<'c, 's>(&'c Collector<'s>);

impl Now<'_, '_> {
    fn visible(&self, identifier: &IdentifierReference<'_>) -> Visible {
        match self.0.lookup(identifier, false) {
            Ok(visible) => visible,
            Err(symbol) => {
                let facts = self.0.previous.get(&symbol).cloned();
                self.0.borrowed.borrow_mut().push((symbol, facts.clone()));
                facts.map_or(Visible::Unbound, Visible::Binding)
            }
        }
    }
}

impl Resolve for Now<'_, '_> {
    fn value(&self, identifier: &IdentifierReference<'_>) -> Option<StaticValue> {
        self.visible(identifier).value().cloned()
    }

    fn flag(&self, identifier: &IdentifierReference<'_>) -> Option<bool> {
        self.visible(identifier).flag()
    }
}

#[derive(Clone, Copy)]
enum JsxRoot<'n, 'a> {
    Element(&'n JSXElement<'a>),
    Fragment(&'n JSXFragment<'a>),
}

fn element_identifiers<'n, 'a>(
    element: &'n JSXElement<'a>,
    shows: Option<&crate::ShowFacts>,
    out: &mut Vec<&'n IdentifierReference<'a>>,
) {
    // A lowered `<Show>` becomes a ternary whose test (`when`) is read as a static flag; its
    // children are a root of their own.
    if shows.is_some_and(|shows| shows.get(element.node_id()).is_some()) {
        for attribute in &element.opening_element.attributes {
            if let JSXAttributeItem::Attribute(attribute) = attribute
                && matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "when")
                && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                && let Some(expression) = container.expression.as_expression()
            {
                evaluable_identifiers(expression, out);
            }
        }
        return;
    }
    for attribute in &element.opening_element.attributes {
        match attribute {
            JSXAttributeItem::Attribute(attribute) => {
                if let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                    && let Some(expression) = container.expression.as_expression()
                {
                    evaluable_identifiers(expression, out);
                }
            }
            JSXAttributeItem::SpreadAttribute(spread) => {
                evaluable_identifiers(&spread.argument, out);
            }
        }
    }
    children_identifiers(&element.children, shows, out);
}

fn children_identifiers<'n, 'a>(
    children: &'n [JSXChild<'a>],
    shows: Option<&crate::ShowFacts>,
    out: &mut Vec<&'n IdentifierReference<'a>>,
) {
    for child in children {
        match child {
            JSXChild::Element(element) => element_identifiers(element, shows, out),
            JSXChild::Fragment(fragment) => children_identifiers(&fragment.children, shows, out),
            JSXChild::ExpressionContainer(container) => {
                if let Some(expression) = container.expression.as_expression() {
                    evaluable_identifiers(expression, out);
                }
            }
            JSXChild::Spread(spread) => evaluable_identifiers(&spread.expression, out),
            JSXChild::Text(_) => {}
        }
    }
}

/// The identifiers static evaluation can reach from `expression`: through operators, template
/// literals, conditionals and object and array literals (and `!`/`as`, which a ref looks
/// through), never into calls, members, functions or JSX.
fn evaluable_identifiers<'n, 'a>(
    expression: &'n Expression<'a>,
    out: &mut Vec<&'n IdentifierReference<'a>>,
) {
    match expression {
        Expression::Identifier(identifier) => out.push(identifier),
        Expression::UnaryExpression(unary) => evaluable_identifiers(&unary.argument, out),
        Expression::BinaryExpression(binary) => {
            evaluable_identifiers(&binary.left, out);
            evaluable_identifiers(&binary.right, out);
        }
        Expression::LogicalExpression(logical) => {
            evaluable_identifiers(&logical.left, out);
            evaluable_identifiers(&logical.right, out);
        }
        Expression::ConditionalExpression(conditional) => {
            evaluable_identifiers(&conditional.test, out);
            evaluable_identifiers(&conditional.consequent, out);
            evaluable_identifiers(&conditional.alternate, out);
        }
        Expression::ParenthesizedExpression(parenthesized) => {
            evaluable_identifiers(&parenthesized.expression, out);
        }
        // A `ref` looks through `!` and `as` to its target (a component's through `satisfies`
        // too).
        Expression::TSNonNullExpression(inner) => evaluable_identifiers(&inner.expression, out),
        Expression::TSAsExpression(inner) => evaluable_identifiers(&inner.expression, out),
        Expression::TSSatisfiesExpression(inner) => evaluable_identifiers(&inner.expression, out),
        Expression::TemplateLiteral(template) => {
            for expression in &template.expressions {
                evaluable_identifiers(expression, out);
            }
        }
        Expression::ObjectExpression(object) => {
            for property in &object.properties {
                match property {
                    ObjectPropertyKind::ObjectProperty(property) => {
                        if property.key.is_computed()
                            && let Some(key) = property.key.as_expression()
                        {
                            evaluable_identifiers(key, out);
                        }
                        evaluable_identifiers(&property.value, out);
                    }
                    // The function never runs here; its computed key does.
                    ObjectPropertyKind::MethodProperty(property) => {
                        if property.key.is_computed()
                            && let Some(key) = property.key.as_expression()
                        {
                            evaluable_identifiers(key, out);
                        }
                    }
                    ObjectPropertyKind::SpreadProperty(_) => {}
                }
            }
        }
        Expression::ArrayExpression(array) => {
            for element in &array.elements {
                if let Some(expression) = element.as_expression() {
                    evaluable_identifiers(expression, out);
                }
            }
        }
        _ => {}
    }
}

/// The bindings a pattern declares, each name once, in source order.
fn binding_identifiers<'n, 'a>(
    pattern: &'n BindingPattern<'a>,
    out: &mut Vec<&'n BindingIdentifier<'a>>,
) {
    match pattern {
        BindingPattern::BindingIdentifier(binding) => {
            if !out.iter().any(|b| b.name == binding.name) {
                out.push(binding);
            }
        }
        BindingPattern::ArrayPattern(array) => {
            for element in array
                .elements
                .iter()
                .filter_map(ArrayPatternElement::as_binding_pattern)
            {
                binding_identifiers(element, out);
            }
            if let Some(rest) = &array.rest {
                binding_identifiers(&rest.argument, out);
            }
        }
        BindingPattern::ObjectPattern(object) => {
            for property in &object.properties {
                binding_identifiers(&property.value, out);
            }
            if let Some(rest) = &object.rest {
                binding_identifiers(&rest.argument, out);
            }
        }
        BindingPattern::AssignmentPattern(assignment) => {
            binding_identifiers(&assignment.left, out);
        }
    }
}

impl<'a> Visit<'a> for Collector<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    // Every statement list: program and function bodies, blocks, switch cases, static blocks
    // and namespace bodies.
    fn visit_statements(&mut self, statements: &oxc_allocator::Vec<'a, Statement<'a>>) {
        for statement in statements {
            self.hoist(statement);
        }
        walk::walk_statements(self, statements);
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        for declarator in &declaration.declarations {
            self.visit_variable_declarator(declarator);
            self.declarator(declaration.kind, declarator);
        }
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        let conditional = matches!(
            statement,
            Statement::IfStatement(_)
                | Statement::ForStatement(_)
                | Statement::ForInStatement(_)
                | Statement::ForOfStatement(_)
                | Statement::WhileStatement(_)
                | Statement::DoWhileStatement(_)
                | Statement::SwitchStatement(_)
                | Statement::TryStatement(_)
                | Statement::LabeledStatement(_)
                | Statement::WithStatement(_)
        );
        let straight = self.straight;
        self.straight &= !conditional;
        walk::walk_statement(self, statement);
        self.straight = straight;
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let straight = std::mem::replace(&mut self.straight, true);
        walk::walk_function(self, function, flags);
        self.straight = straight;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let straight = std::mem::replace(&mut self.straight, true);
        walk::walk_arrow_function_expression(self, arrow);
        self.straight = straight;
    }

    fn visit_static_block(&mut self, block: &StaticBlock<'a>) {
        let straight = std::mem::replace(&mut self.straight, true);
        walk::walk_static_block(self, block);
        self.straight = straight;
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if self.is_root() {
            self.query_root(JsxRoot::Element(element));
        }
        self.query_show_body(element);
        self.jsx.push(self.containers);
        walk::walk_jsx_element(self, element);
        self.jsx.pop();
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        if self.is_root() {
            self.query_root(JsxRoot::Fragment(fragment));
        }
        self.jsx.push(self.containers);
        walk::walk_jsx_fragment(self, fragment);
        self.jsx.pop();
    }

    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        self.containers += 1;
        walk::walk_jsx_expression_container(self, container);
        self.containers -= 1;
    }

    fn visit_jsx_spread_child(&mut self, spread: &JSXSpreadChild<'a>) {
        self.containers += 1;
        walk::walk_jsx_spread_child(self, spread);
        self.containers -= 1;
    }

    fn visit_jsx_spread_attribute(&mut self, spread: &JSXSpreadAttribute<'a>) {
        self.containers += 1;
        walk::walk_jsx_spread_attribute(self, spread);
        self.containers -= 1;
    }
}

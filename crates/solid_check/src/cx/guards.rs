//! Where each reference sits, for what may guard or narrow it ([`CheckCx::guards`]).
//!
//! Question: for a binding's reference, is it a test (an `if`, loop or `?:` test, a logical
//! operator's left, a `switch`'s discriminant or a case's test, the operand of `!`, `typeof` or
//! a comparison, the identifier alone as the argument of a call made as a statement: an
//! assertion), copied into a local (in a variable's initializer that is not a function
//! literal), or in a prop or child (an expression, at any depth) of a component element; and
//! which setters' calls hold it in their arguments? Answer: one [`Place`] per reference, and the
//! setters' argument spans ([`Guards::in_write_of`]). One walk of the module, on first use, by a
//! rule that has a fix to decide (`solid/reactivity`, #146); every question after it costs a
//! lookup or a binary search, so a use's answer never depends on the depth it is written at or on
//! the other uses (the scaling gate's `stale-nested-components`). Not asked past the depth gate
//! (the walk recurses on the tree).

use std::cell::OnceCell;

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{ReferenceId, Scoping, SymbolId};
use oxc_span::Span;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::calls::FnId;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Guards>;

/// Where one reference sits ([`Guards::place`]).
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub start: u32,
    /// The function whose own code holds it (`Calls::function` of the innermost function
    /// literal or declaration around it; the module's otherwise).
    pub function: FnId,
    /// In a test or an operand that may guard or narrow.
    pub guard: bool,
    /// In a variable's initializer (not a function declared so).
    pub alias: bool,
    /// The innermost component element whose prop or child holds it.
    pub owner: Option<Span>,
}

/// Spans that nest or are disjoint, by distinct start, with the running maximum of their ends:
/// a point lies in one of them when the maximum end over those starting at or before it lies
/// past it. One binary search per question (`slice::binary_search`, which charges no per-step
/// work: [`at_or_before`]).
#[derive(Debug, Default)]
pub struct Stabbed {
    starts: Vec<u32>,
    ends: Vec<u32>,
}

impl Stabbed {
    pub fn new(mut spans: Vec<(u32, u32)>) -> Self {
        spans.sort_unstable();
        let mut starts: Vec<u32> = Vec::with_capacity(spans.len());
        let mut ends: Vec<u32> = Vec::with_capacity(spans.len());
        let mut most = 0;
        for (start, end) in spans {
            solid_kernel::work::tick();
            most = most.max(end);
            if starts.last() == Some(&start) {
                *ends.last_mut().expect("beside its start") = most;
            } else {
                starts.push(start);
                ends.push(most);
            }
        }
        Self { starts, ends }
    }

    /// Whether `at` lies in one of the spans.
    pub fn holds(&self, at: u32) -> bool {
        at_or_before(&self.starts, at).is_some_and(|index| self.ends[index] > at)
    }
}

/// The index of the last of `starts` (sorted, distinct) at or before `at`. A binary search with
/// no closure of ours: one unit of work, whatever the length.
pub fn at_or_before(starts: &[u32], at: u32) -> Option<usize> {
    solid_kernel::work::tick();
    match starts.binary_search(&at) {
        Ok(index) => Some(index),
        Err(index) => index.checked_sub(1),
    }
}

/// The module's references' places, and the spans of the setters' calls' arguments.
#[derive(Debug, Default)]
pub struct Guards {
    /// By reference (the scopes number references densely).
    places: Vec<Option<Place>>,
    /// Each binding's first reference in a test, by offset; by symbol.
    first_test: Vec<Option<u32>>,
    /// Each setter's calls' arguments.
    writes: FxHashMap<SymbolId, Stabbed>,
}

impl Guards {
    pub fn place(&self, reference: ReferenceId) -> Option<Place> {
        self.places.get(reference.index()).copied().flatten()
    }

    /// The offset of `symbol`'s first reference in a test, if any.
    pub fn first_test(&self, symbol: SymbolId) -> Option<u32> {
        self.first_test.get(symbol.index()).copied().flatten()
    }

    /// Whether the arguments of a call of `setter` hold the offset `at`, at any depth.
    pub fn in_write_of(&self, setter: SymbolId, at: u32) -> bool {
        self.writes
            .get(&setter)
            .is_some_and(|writes| writes.holds(at))
    }
}

impl CheckCx<'_, '_> {
    /// Where each reference of the module sits ([`Guards`]), computed on first use: one walk.
    /// Asked within the depth gate only ([`CheckCx::depth`]).
    pub fn guards(&self) -> &Guards {
        self.shared.guards.get_or_init(|| {
            let calls = self.calls();
            let setters: FxHashSet<SymbolId> = calls.setters().collect();
            let scoping = &self.facts.scoping;
            let mut walk = Walk {
                scoping: &self.facts.scoping,
                calls,
                functions: vec![FnId::MODULE],
                setters: &setters,
                owners: Vec::new(),
                guard: 0,
                alias: 0,
                statement_call: None,
                guards: Guards {
                    places: vec![None; scoping.references_len()],
                    first_test: vec![None; scoping.symbols_len()],
                    writes: FxHashMap::default(),
                },
                writes: FxHashMap::default(),
            };
            walk.visit_program(&self.module.program);
            let mut guards = walk.guards;
            guards.writes = walk
                .writes
                .into_iter()
                .map(|(setter, spans)| (setter, Stabbed::new(spans)))
                .collect();
            guards
        })
    }
}

struct Walk<'s> {
    scoping: &'s Scoping,
    calls: &'s solid_semantic::calls::Calls,
    /// The functions around the walk, innermost last.
    functions: Vec<FnId>,
    setters: &'s FxHashSet<SymbolId>,
    /// The component elements whose prop or child (an expression) holds the walk, innermost
    /// last.
    owners: Vec<Span>,
    guard: u32,
    alias: u32,
    /// The call an expression statement makes, by its start (its identifier arguments: a
    /// guard).
    statement_call: Option<u32>,
    guards: Guards,
    writes: FxHashMap<SymbolId, Vec<(u32, u32)>>,
}

impl Walk<'_> {
    fn guarded(&mut self, expression: &Expression<'_>) {
        self.guard += 1;
        self.visit_expression(expression);
        self.guard -= 1;
    }

    fn owned(&mut self, expression: &Expression<'_>, element: Span) {
        self.owners.push(element);
        self.visit_expression(expression);
        self.owners.pop();
    }
}

impl<'a> Visit<'a> for Walk<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let Some(reference) = identifier.reference_id.get() else {
            return;
        };
        let Some(symbol) = self.scoping.get_reference(reference).symbol_id() else {
            return;
        };
        let start = identifier.span.start;
        let guard = self.guard > 0;
        if guard && let Some(first) = self.guards.first_test.get_mut(symbol.index()) {
            *first = Some(first.map_or(start, |first| first.min(start)));
        }
        if let Some(place) = self.guards.places.get_mut(reference.index()) {
            *place = Some(Place {
                start,
                function: *self.functions.last().expect("the module"),
                guard,
                alias: self.alias > 0,
                owner: self.owners.last().copied(),
            });
        }
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        let id = self.calls.function(function.node_id());
        self.functions.extend(id);
        walk::walk_function(self, function, flags);
        if id.is_some() {
            self.functions.pop();
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let id = self.calls.function(arrow.node_id());
        self.functions.extend(id);
        walk::walk_arrow_function_expression(self, arrow);
        if id.is_some() {
            self.functions.pop();
        }
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if !solid_semantic::jsx::is_component_tag(&element.opening_element.name) {
            walk::walk_jsx_element(self, element);
            return;
        }
        self.visit_jsx_element_name(&element.opening_element.name);
        for attribute in &element.opening_element.attributes {
            match attribute {
                JSXAttributeItem::Attribute(attribute) => match &attribute.value {
                    Some(JSXAttributeValue::ExpressionContainer(container)) => {
                        if let Some(expression) = container.expression.as_expression() {
                            self.owned(expression, element.span);
                        }
                    }
                    Some(value) => self.visit_jsx_attribute_value(value),
                    None => {}
                },
                JSXAttributeItem::SpreadAttribute(spread) => {
                    self.owned(&spread.argument, element.span);
                }
            }
        }
        for child in &element.children {
            match child {
                JSXChild::ExpressionContainer(container) => {
                    if let Some(expression) = container.expression.as_expression() {
                        self.owned(expression, element.span);
                    }
                }
                child => self.visit_jsx_child(child),
            }
        }
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        self.visit_binding_pattern(&declarator.id);
        let Some(init) = &declarator.init else {
            return;
        };
        // A function declared so holds no value of its own: a read in it is a use where it
        // runs (a test there is a guard all the same).
        let value = !matches!(
            init.without_parentheses(),
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
        );
        self.alias += u32::from(value);
        self.visit_expression(init);
        self.alias -= u32::from(value);
    }

    fn visit_expression_statement(&mut self, statement: &ExpressionStatement<'a>) {
        if let Expression::CallExpression(call) = statement.expression.without_parentheses() {
            self.statement_call = Some(call.span.start);
        }
        walk::walk_expression_statement(self, statement);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let assertion = self.statement_call.take() == Some(call.span.start);
        self.visit_expression(&call.callee);
        if let Expression::Identifier(callee) = call.callee.without_parentheses()
            && let Some(setter) = callee
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                .filter(|symbol| self.setters.contains(symbol))
            && let (Some(first), Some(last)) = (call.arguments.first(), call.arguments.last())
        {
            use oxc_span::GetSpan;
            self.writes
                .entry(setter)
                .or_default()
                .push((first.span().start, last.span().end));
        }
        for argument in &call.arguments {
            // An assertion function narrows the argument it is given as it is.
            let asserted = assertion
                && matches!(
                    argument
                        .as_expression()
                        .map(Expression::without_parentheses),
                    Some(Expression::Identifier(_))
                );
            self.guard += u32::from(asserted);
            self.visit_argument(argument);
            self.guard -= u32::from(asserted);
        }
    }

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.guarded(&statement.test);
        self.visit_statement(&statement.consequent);
        if let Some(alternate) = &statement.alternate {
            self.visit_statement(alternate);
        }
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.guarded(&statement.test);
        self.visit_statement(&statement.body);
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        self.visit_statement(&statement.body);
        self.guarded(&statement.test);
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        if let Some(init) = &statement.init {
            self.visit_for_statement_init(init);
        }
        if let Some(test) = &statement.test {
            self.guarded(test);
        }
        if let Some(update) = &statement.update {
            self.visit_expression(update);
        }
        self.visit_statement(&statement.body);
    }

    fn visit_switch_statement(&mut self, statement: &SwitchStatement<'a>) {
        self.guarded(&statement.discriminant);
        for case in &statement.cases {
            if let Some(test) = &case.test {
                self.guarded(test);
            }
            for statement in &case.consequent {
                self.visit_statement(statement);
            }
        }
    }

    fn visit_conditional_expression(&mut self, conditional: &ConditionalExpression<'a>) {
        self.guarded(&conditional.test);
        self.visit_expression(&conditional.consequent);
        self.visit_expression(&conditional.alternate);
    }

    fn visit_logical_expression(&mut self, logical: &LogicalExpression<'a>) {
        self.guarded(&logical.left);
        self.visit_expression(&logical.right);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if matches!(
            unary.operator,
            UnaryOperator::LogicalNot | UnaryOperator::Typeof
        ) {
            self.guarded(&unary.argument);
        } else {
            walk::walk_unary_expression(self, unary);
        }
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        if binary.operator.is_equality()
            || binary.operator.is_compare()
            || matches!(
                binary.operator,
                BinaryOperator::Instanceof | BinaryOperator::In
            )
        {
            self.guarded(&binary.left);
            self.guarded(&binary.right);
        } else {
            walk::walk_binary_expression(self, binary);
        }
    }
}

//! A closed world on function values (research M10, review rows S3, S8, S9): the function
//! literals no code of the module can ever reach, and the generator calls that never run their
//! generator's body. [`crate::called`] reads it ([`Called::find_every`](crate::called::Called::find_every)
//! only: the dead-code fact) as more functions with no way to run.
//!
//! **Question.** Which function literals of the module can never be obtained, so never run;
//! which calls drop their result, so never resume a generator?
//!
//! **Answer.** [`Closed`]: [`Closed::unreachable`] function nodes, [`Closed::dropped`] call
//! spans and [`Closed::generators`] (the generators whose call runs nothing of their own). Nothing
//! is claimed in an opaque module (the caller's: [`crate::calls::Calls::opaque`]).
//!
//! # The confident core
//!
//! Each shape holds a fresh value in a binding of one declaration (no redeclaration; not a
//! top-level binding named like a component, which solid-refresh may register in a development
//! build), and the
//! statement right after the declaration, in the same list (a program's, a block's, a function
//! body's or a static block's; not a `switch` case's), replaces it: nothing of the module runs
//! between the binding's initialization and the replacement but the replacement's own operands.
//!
//! - **A `let` overwritten before any read** (S8): `let f = <function literal>; f = …;`, the
//!   declarator the declaration's last. Every reference to `f` but the overwrite's target is
//!   written in the literal itself (it runs only if the literal does), or after the end of the
//!   overwrite's statement, outside every function declaration that does not also hold the
//!   overwrite (a declaration is hoisted: created before the overwrite, written after it) and
//!   outside every export specifier and `export default` (an importer may read the live
//!   binding whenever the module hands control out, the overwrite's operands included; a
//!   reference inside an exported declaration, `export const k = () => f`, is evaluated at its
//!   own position, after the overwrite, like any other). Code
//!   created before the overwrite reads `f` only from a reference written before it, which no
//!   case admits: a closure, a hoisted declaration, the overwrite's own operands
//!   (`f = wrap(f)`), all refused. A block's binding is fresh at each entry (a loop's body), so a
//!   closure of an earlier entry reads its own. The literal is unreachable.
//! - **An own method replaced by a function that ignores its parameters** (S9):
//!   `const o = <fresh value>; o.m = <arrow>;`, the arrow's parameters plain identifiers with no
//!   default and no reference (an arrow has no `this` nor `arguments` of its own), and every
//!   other reference to `o` the object of a static member `o.m` called (not constructed, not a
//!   tagged template), outside every export specifier and `export default`. From the replacement on, `o.m` is the arrow, which
//!   never reads what a call passes it: a function literal written directly as an argument of
//!   such a call is unreachable. Before it, `o` is in its temporal dead zone (a `const`), and
//!   nothing runs between. The fresh value and why the assignment creates an own data property:
//!   - an object literal whose keys are all static, none `__proto__`, no spread, holding `m` once
//!     as a value or a method (not an accessor): the assignment writes that own property. Its
//!     original value, if a function literal, is unreachable too;
//!   - an array literal, `m` a method of `Array.prototype`; a function literal, `m` one of
//!     `call`, `apply`, `bind`: the assignment creates an own property only where the prototype's
//!     is a writable data property, which the caller vouches for ([`Closed::find`]'s `intact`:
//!     F4 sees no route that may redefine or freeze a built-in prototype; a frozen one makes the
//!     assignment throw, which a caught throw would survive with the built-in in place). A
//!     function literal so replaced, `o` itself, is unreachable.
//! - **A generator whose call result is dropped** (S3): a generator (`async` too) runs nothing of
//!   its body at its call: the call evaluates its parameters (their defaults and patterns, here
//!   none: [`Closed::generators`] holds only one whose parameters are plain identifiers with no
//!   default) and returns an iterator, whose `next` alone resumes the body. A call written as a
//!   whole expression statement (`g();`, `g?.();`) drops the iterator: that call runs nothing of
//!   the body. Any other use of the result (assigned, returned, spread, iterated, passed,
//!   `yield*`ed, awaited) is a way to run it.
//!
//! A function literal with its own name (`function h() {}`) is in none of these shapes once the
//! name is referenced anywhere, its own body included (`save = h` hands it out).
//!
//! # Cost
//!
//! One walk of the module, constant work per node, then for each candidate one pass over its
//! binding's references (each binding a candidate at most once).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::node::NodeId;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

/// What the closed world proves (see the module documentation).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Closed {
    /// Function literals (by node) no code can obtain.
    pub unreachable: FxHashSet<NodeId>,
    /// Calls (by span) written as a whole expression statement: their result is dropped.
    pub dropped: FxHashSet<Span>,
    /// Generators (by node) whose call evaluates nothing of their own: plain parameters.
    pub generators: FxHashSet<NodeId>,
}

/// The methods of `Array.prototype` an array literal inherits (ES2023).
const ARRAY_METHODS: [&str; 38] = [
    "at",
    "concat",
    "copyWithin",
    "entries",
    "every",
    "fill",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flat",
    "flatMap",
    "forEach",
    "includes",
    "indexOf",
    "join",
    "keys",
    "lastIndexOf",
    "map",
    "pop",
    "push",
    "reduce",
    "reduceRight",
    "reverse",
    "shift",
    "slice",
    "some",
    "sort",
    "splice",
    "toLocaleString",
    "toReversed",
    "toSorted",
    "toSpliced",
    "toString",
    "unshift",
    "values",
    "with",
];

/// The methods of `Function.prototype` that run their receiver.
const FUNCTION_METHODS: [&str; 3] = ["call", "apply", "bind"];

/// Where a reference is written.
#[derive(Clone, Copy)]
struct At {
    span: Span,
    /// The innermost function declaration holding it, if any: hoisted, created when the scope
    /// holding it is entered.
    declaration: Option<Span>,
    /// Inside an `export` declaration or specifier.
    exported: bool,
    /// The object of a static member `o.<name>` called (not `new`, not a tag): the call's index
    /// in [`Walk::calls`].
    method_call: Option<u32>,
}

/// A call `o.m(…)`: the member's name and the function literals written directly as its
/// arguments.
struct MethodCall<'a> {
    name: &'a str,
    literals: Vec<(NodeId, Option<SymbolId>)>,
}

/// `let f = <literal>; f = …;`.
struct Overwrite {
    symbol: SymbolId,
    literal: (NodeId, Span, Option<SymbolId>),
    /// The overwrite's statement's start and end.
    start: u32,
    end: u32,
    target: ReferenceId,
}

/// The fresh value of `const o = …` (see the module documentation).
enum Fresh {
    /// An object literal holding `m` once as a value or a method: the literal it holds there,
    /// if any.
    Object(Option<(NodeId, Option<SymbolId>)>),
    Array,
    Function((NodeId, Option<SymbolId>)),
}

/// `const o = <fresh>; o.m = <arrow>;`.
struct Replace<'a> {
    symbol: SymbolId,
    fresh: Fresh,
    name: &'a str,
    /// The replacement's target's object.
    target: ReferenceId,
}

struct Walk<'s, 'a> {
    scoping: &'s Scoping,
    refs: FxHashMap<ReferenceId, At>,
    calls: Vec<MethodCall<'a>>,
    overwrites: Vec<Overwrite>,
    replaces: Vec<Replace<'a>>,
    dropped: FxHashSet<Span>,
    generators: FxHashSet<NodeId>,
    /// The function declarations holding the walk, innermost last.
    declarations: Vec<Span>,
    exported: u32,
    /// The method call whose callee's object is being visited.
    pending_call: Option<u32>,
}

/// `expression` without parentheses and TypeScript wrappers.
fn strip<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        solid_kernel::work::tick();
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

/// A function literal: its node, span and own name.
fn literal(expression: &Expression<'_>) -> Option<(NodeId, Span, Option<SymbolId>)> {
    match strip(expression) {
        Expression::FunctionExpression(function) => Some((
            function.node_id(),
            function.span,
            function.id.as_ref().map(BindingIdentifier::symbol_id),
        )),
        Expression::ArrowFunctionExpression(arrow) => Some((arrow.node_id(), arrow.span, None)),
        _ => None,
    }
}

/// Whether every parameter is a plain identifier with no default (`unreferenced`: nor any
/// reference to it).
fn plain_parameters(params: &FormalParameters<'_>, scoping: &Scoping, unreferenced: bool) -> bool {
    let plain = |pattern: &BindingPattern<'_>| match pattern {
        BindingPattern::BindingIdentifier(binding) => {
            !unreferenced
                || scoping
                    .get_resolved_reference_ids(binding.symbol_id())
                    .is_empty()
        }
        _ => false,
    };
    params
        .items
        .iter()
        .all(|item| item.initializer.is_none() && plain(&item.pattern))
        && params
            .rest
            .as_ref()
            .is_none_or(|rest| plain(&rest.rest.argument))
}

impl<'s, 'a> Walk<'s, 'a> {
    fn symbol_of(&self, reference: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.scoping
            .get_reference(reference.reference_id())
            .symbol_id()
    }

    /// The candidates of a statement list: each declaration and the statement after it.
    fn statements(&mut self, statements: &[Statement<'a>]) {
        for pair in statements.windows(2) {
            solid_kernel::work::tick();
            let (Statement::VariableDeclaration(declaration), Statement::ExpressionStatement(next)) =
                (&pair[0], &pair[1])
            else {
                continue;
            };
            let Some(declarator) = declaration.declarations.last() else {
                continue;
            };
            let (BindingPattern::BindingIdentifier(binding), Some(init)) =
                (&declarator.id, &declarator.init)
            else {
                continue;
            };
            let symbol = binding.symbol_id();
            let Expression::AssignmentExpression(assign) = &next.expression else {
                continue;
            };
            if assign.operator != AssignmentOperator::Assign {
                continue;
            }
            match (declaration.kind, &assign.left) {
                (
                    VariableDeclarationKind::Let,
                    AssignmentTarget::AssignmentTargetIdentifier(target),
                ) if self.symbol_of(target) == Some(symbol) => {
                    if let Some(literal) = literal(init) {
                        self.overwrites.push(Overwrite {
                            symbol,
                            literal,
                            start: next.span.start,
                            end: next.span.end,
                            target: target.reference_id(),
                        });
                    }
                }
                (
                    VariableDeclarationKind::Const,
                    AssignmentTarget::StaticMemberExpression(member),
                ) => {
                    let Expression::Identifier(object) = &member.object else {
                        continue;
                    };
                    if self.symbol_of(object) != Some(symbol) {
                        continue;
                    }
                    let Expression::ArrowFunctionExpression(arrow) = strip(&assign.right) else {
                        continue;
                    };
                    if !plain_parameters(&arrow.params, self.scoping, true) {
                        continue;
                    }
                    let name = member.property.name.as_str();
                    if let Some(fresh) = fresh(init, name) {
                        self.replaces.push(Replace {
                            symbol,
                            fresh,
                            name,
                            target: object.reference_id(),
                        });
                    }
                }
                _ => {}
            }
        }
    }
}

/// The fresh value `init` holds for a replacement of its member `name` (see the module
/// documentation); `None`: not one.
fn fresh(init: &Expression<'_>, name: &str) -> Option<Fresh> {
    match strip(init) {
        Expression::ArrayExpression(_) => ARRAY_METHODS.contains(&name).then_some(Fresh::Array),
        Expression::ObjectExpression(object) => {
            let mut held = None;
            let mut count = 0;
            for property in &object.properties {
                let (key, value) = match property {
                    ObjectPropertyKind::SpreadProperty(_) => return None,
                    ObjectPropertyKind::ObjectProperty(property) => (
                        property.key.static_name()?,
                        literal(&property.value).map(|(node, _, own)| (node, own)),
                    ),
                    ObjectPropertyKind::MethodProperty(method) => {
                        let key = method.key.static_name()?;
                        if method.kind != ObjectMethodKind::Method {
                            if key.as_str() == Some(name) {
                                return None;
                            }
                            continue;
                        }
                        let function = &method.value;
                        (
                            key,
                            Some((
                                function.node_id(),
                                function.id.as_ref().map(BindingIdentifier::symbol_id),
                            )),
                        )
                    }
                };
                if key.as_str() == Some("__proto__") {
                    return None;
                }
                if key.as_str() == Some(name) {
                    count += 1;
                    held = value;
                }
            }
            (count == 1).then_some(Fresh::Object(held))
        }
        expression => {
            let (node, _, own) = literal(expression)?;
            FUNCTION_METHODS
                .contains(&name)
                .then_some(Fresh::Function((node, own)))
        }
    }
}

impl<'a> Visit<'a> for Walk<'_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_program(&mut self, program: &Program<'a>) {
        self.statements(&program.body);
        walk::walk_program(self, program);
    }

    fn visit_block_statement(&mut self, block: &BlockStatement<'a>) {
        self.statements(&block.body);
        walk::walk_block_statement(self, block);
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        self.statements(&body.statements);
        walk::walk_function_body(self, body);
    }

    fn visit_static_block(&mut self, block: &StaticBlock<'a>) {
        self.statements(&block.body);
        walk::walk_static_block(self, block);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if function.generator && plain_parameters(&function.params, self.scoping, false) {
            self.generators.insert(function.node_id());
        }
        let declaration = function.is_declaration();
        if declaration {
            self.declarations.push(function.span);
        }
        walk::walk_function(self, function, flags);
        if declaration {
            self.declarations.pop();
        }
    }

    fn visit_export_named_declaration(&mut self, export: &ExportNamedDeclaration<'a>) {
        self.exported += 1;
        walk::walk_export_named_declaration(self, export);
        self.exported -= 1;
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        self.exported += 1;
        walk::walk_export_default_declaration(self, export);
        self.exported -= 1;
    }

    fn visit_expression_statement(&mut self, statement: &ExpressionStatement<'a>) {
        match &statement.expression {
            Expression::CallExpression(call) => {
                self.dropped.insert(call.span);
            }
            Expression::ChainExpression(chain) => {
                if let ChainElement::CallExpression(call) = &chain.expression {
                    self.dropped.insert(call.span);
                }
            }
            _ => {}
        }
        walk::walk_expression_statement(self, statement);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::StaticMemberExpression(member) = &call.callee
            && let Expression::Identifier(_) = &member.object
        {
            let literals = call
                .arguments
                .iter()
                .filter_map(|argument| {
                    let (node, _, own) = literal(argument.as_expression()?)?;
                    Some((node, own))
                })
                .collect();
            self.calls.push(MethodCall {
                name: member.property.name.as_str(),
                literals,
            });
            self.pending_call = Some(self.calls.len() as u32 - 1);
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_identifier_reference(&mut self, reference: &IdentifierReference<'a>) {
        self.refs.insert(
            reference.reference_id(),
            At {
                span: reference.span,
                declaration: self.declarations.last().copied(),
                exported: self.exported > 0,
                method_call: self.pending_call.take(),
            },
        );
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        // A method call's mark is for the identifier its callee's object is, visited first in
        // the call (callee, then its object): any other node visited first drops it.
        if !matches!(
            expression,
            Expression::Identifier(_) | Expression::StaticMemberExpression(_)
        ) {
            self.pending_call = None;
        }
        walk::walk_expression(self, expression);
    }
}

impl Closed {
    /// The closed world of `program` (not opaque: the caller's), `intact` whether F4 sees no
    /// route that may redefine or freeze a built-in prototype (asked at most once, at the first
    /// array's or function's replaced method).
    pub fn find(program: &Program<'_>, scoping: &Scoping, intact: &dyn Fn() -> bool) -> Closed {
        let mut walk = Walk {
            scoping,
            refs: FxHashMap::default(),
            calls: Vec::new(),
            overwrites: Vec::new(),
            replaces: Vec::new(),
            dropped: FxHashSet::default(),
            generators: FxHashSet::default(),
            declarations: Vec::new(),
            exported: 0,
            pending_call: None,
        };
        walk.visit_program(program);
        let unreferenced = |own: Option<SymbolId>| {
            own.is_none_or(|own| scoping.get_resolved_reference_ids(own).is_empty())
        };
        // One declaration, and not a top-level binding named like a component: solid-refresh
        // may register it in a development build (its registry then holds the value).
        let single = |symbol: SymbolId| {
            scoping.symbol_redeclarations(symbol).is_empty()
                && !(scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
                    && scoping
                        .symbol_name(symbol)
                        .starts_with(|c: char| c.is_ascii_uppercase()))
        };
        let mut unreachable = FxHashSet::default();
        for overwrite in &walk.overwrites {
            solid_kernel::work::tick();
            let (node, span, own) = overwrite.literal;
            if !single(overwrite.symbol) || !unreferenced(own) {
                continue;
            }
            let closed = scoping
                .get_resolved_reference_ids(overwrite.symbol)
                .iter()
                .all(|&reference| {
                    solid_kernel::work::tick();
                    if reference == overwrite.target {
                        return true;
                    }
                    // A function declaration holding the reference but not the overwrite is
                    // created before it (the declarations holding it are nested: the innermost
                    // decides).
                    walk.refs.get(&reference).is_some_and(|at| {
                        span.contains_inclusive(at.span)
                            || (at.span.start >= overwrite.end
                                && !at.exported
                                && at.declaration.is_none_or(|declaration| {
                                    declaration.start <= overwrite.start
                                        && overwrite.end <= declaration.end
                                }))
                    })
                });
            if closed {
                unreachable.insert(node);
            }
        }
        let mut vouched: Option<bool> = None;
        for replace in &walk.replaces {
            solid_kernel::work::tick();
            if !single(replace.symbol) {
                continue;
            }
            let mut literals = Vec::new();
            let closed = scoping
                .get_resolved_reference_ids(replace.symbol)
                .iter()
                .all(|&reference| {
                    solid_kernel::work::tick();
                    if reference == replace.target {
                        return true;
                    }
                    let Some(at) = walk.refs.get(&reference) else {
                        return false;
                    };
                    match at.method_call {
                        Some(call) => {
                            let call = &walk.calls[call as usize];
                            literals.extend(call.literals.iter().copied());
                            call.name == replace.name
                        }
                        _ => false,
                    }
                });
            if !closed {
                continue;
            }
            let own = match replace.fresh {
                Fresh::Object(held) => held,
                Fresh::Array | Fresh::Function(_) => {
                    if !*vouched.get_or_insert_with(intact) {
                        continue;
                    }
                    match replace.fresh {
                        Fresh::Function(held) => Some(held),
                        _ => None,
                    }
                }
            };
            for (node, own) in own.into_iter().chain(literals) {
                if unreferenced(own) {
                    unreachable.insert(node);
                }
            }
        }
        Closed {
            unreachable,
            dropped: walk.dropped,
            generators: walk.generators,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn array_methods_are_sorted_and_unique() {
        assert!(ARRAY_METHODS.windows(2).all(|pair| pair[0] < pair[1]));
    }
}

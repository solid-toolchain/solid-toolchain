//! The after-`await` kind of `solid/reactivity`: a reactive source read after an `await` in an
//! async computation. Solid 2.0.4 tracks what a computation reads while its function's call
//! runs; an `async` function returns at its first `await`, and the rest of its body runs later,
//! from a microtask, where nothing is tracking. A read there subscribes nothing: the
//! computation does not run again when that source changes (the development build warns
//! `UNTRACKED_READ_AFTER_AWAIT` at run time).
//!
//! Reported, narrowly, from the facts:
//!
//! - **The computation**: the first argument, written in place, of a proven `createMemo`, or of
//!   a proven `createEffect`/`createRenderEffect` given its effect function too (the compute
//!   function): an `async` arrow or function expression, not a generator
//!   ([`Calls::primitive`](solid_semantic::Calls::primitive), `PrimitiveCall::proven`).
//! - **After an `await`**: the read is in a top-level statement of the function's body that
//!   follows a top-level statement that awaits whenever it completes (`await x;`, or one
//!   declarator `const v = await x;`). A later statement runs only after that one completed, so
//!   after the `await` resumed.
//! - **The read**: in that statement's own code (not in a function, class or JSX written there:
//!   a callback runs when its callee decides, and the compiler wraps JSX expressions in their
//!   own computations), not assigned, updated or deleted:
//!   - a call of a signal's accessor whose setter is used, or of a memo that changes
//!     ([`Calls::changes`](solid_semantic::Calls::changes), `Timing::changes`);
//!   - a member of a store at a path the module writes (`Stores::read_changes`);
//!   - a member of a rendered component's props parameter (the props premise), not called.
//! - **Not read before**: the code before the `await` (the statements before it and the awaited
//!   statement) names no binding the read is rooted at, and is at most [`PREFIX`] nodes; a
//!   larger one is not looked at (silent). So the read is not also tracked by name there.
//!
//! The message states only what is always true: this read, after an `await`, does not make
//! the computation run again. No fix: moving a read before the `await` changes when it, and
//! its getter, runs, which is not provably the same program but for the freshness.

use oxc_ast::ast::{
    ArrowFunctionBody, ArrowFunctionExpression, AssignmentTarget, CallExpression, Class,
    Expression, Function, IdentifierReference, JSXElement, JSXFragment, MemberExpression,
    SimpleAssignmentTarget, Statement, UnaryExpression, UnaryOperator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::SymbolId;
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashSet;
use solid_kernel::Span;
use solid_semantic::calls::{SolidPrimitive, Tracked};

use crate::CheckCx;

/// The most nodes the code before the `await` is walked for (nested functions included);
/// past it the computation is not looked at. Bounds the walk of a prefix that holds other
/// computations' functions, which their own checks walk again.
const PREFIX: usize = 256;

/// The after-`await` kind (see the module documentation) for the call `call`.
pub(super) fn after_await(cx: &mut CheckCx<'_, '_>, call: &CallExpression<'_>) {
    // Cheap first: an async function written in place, whose body awaits in a top-level
    // statement that has a statement after it.
    let Some(argument) = call
        .arguments
        .first()
        .and_then(|argument| argument.as_expression())
    else {
        return;
    };
    let statements = match argument.without_parentheses() {
        Expression::ArrowFunctionExpression(arrow) if arrow.r#async => match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => &body.statements,
            _ => return,
        },
        Expression::FunctionExpression(function) if function.r#async && !function.generator => {
            let Some(body) = &function.body else {
                return;
            };
            &body.statements
        }
        _ => return,
    };
    let Some(at) = statements.iter().position(suspends) else {
        return;
    };
    if at + 1 == statements.len() {
        return;
    }
    let what = {
        let Some(primitive) = cx.calls().primitive(call.node_id()) else {
            return;
        };
        if !primitive.proven {
            return;
        }
        match primitive.primitive {
            SolidPrimitive::CreateMemo => "memo",
            SolidPrimitive::CreateEffect | SolidPrimitive::CreateRenderEffect
                if primitive.arity >= Some(2) =>
            {
                "effect"
            }
            _ => return,
        }
    };
    // The walks below recurse on the tree: only under the depth gate.
    if cx.depth().is_err() {
        return;
    }
    // What the code before the `await` names.
    let mut prefix = Prefix {
        cx,
        named: FxHashSet::default(),
        nodes: 0,
    };
    for statement in &statements[..=at] {
        prefix.visit_statement(statement);
    }
    if prefix.nodes > PREFIX {
        return;
    }
    let named = prefix.named;
    // The reads after it.
    let mut reads = Reads {
        cx,
        found: Vec::new(),
    };
    for statement in &statements[at + 1..] {
        reads.visit_statement(statement);
    }
    let found = reads.found;
    let mut reports = Vec::new();
    for read in found {
        if named.contains(&read.root) || !changes(cx, &read) {
            continue;
        }
        let text = &cx.module.program.source_text[read.span.start as usize..read.span.end as usize];
        let quoted = if text.len() <= 80 {
            text.to_owned()
        } else {
            let mut end = 79;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            format!("{}…", &text[..end])
        };
        reports.push((
            read.span,
            format!(
                "`{quoted}` is read after an `await`: Solid tracks an async {what}'s reads only until its first `await`, so this read does not make the {what} run again when it changes. Read it before the first `await` (or wrap it in `untrack()` if a one-time value is meant)"
            ),
        ));
    }
    for (span, message) in reports {
        cx.report(span, message, Vec::new());
    }
}

/// Whether a top-level statement of an async function's body awaits whenever it completes:
/// `await x;`, or a declaration of one declarator `… = await x`.
fn suspends(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::ExpressionStatement(statement) => matches!(
            statement.expression.without_parentheses(),
            Expression::AwaitExpression(_)
        ),
        Statement::VariableDeclaration(declaration) => {
            matches!(declaration.declarations.as_slice(), [declarator]
            if matches!(
                declarator.init.as_ref().map(Expression::without_parentheses),
                Some(Expression::AwaitExpression(_))
            ))
        }
        _ => false,
    }
}

/// A source's read after the `await`, and what proves it changes.
struct Read {
    span: Span,
    /// The binding the read is rooted at: the accessor, the store, the props parameter.
    root: SymbolId,
    tracked: Tracked,
}

/// Whether the module shows the read's source can change (see the module documentation).
fn changes(cx: &CheckCx<'_, '_>, read: &Read) -> bool {
    match read.tracked {
        Tracked::Props => true,
        Tracked::Store => cx.stores().read_changes(read.span.start),
        Tracked::Accessor => cx.calls().changes(read.root),
        Tracked::Memo => {
            cx.calls().changes(read.root)
                || cx
                    .timing()
                    .is_some_and(|timing| timing.changes(cx.settled(), read.root))
        }
    }
}

/// The bindings the code before the `await` names, nested functions included, up to [`PREFIX`]
/// nodes.
struct Prefix<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    named: FxHashSet<SymbolId>,
    nodes: usize,
}

impl<'a> Visit<'a> for Prefix<'_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
        self.nodes += 1;
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if self.nodes <= PREFIX {
            walk::walk_statement(self, statement);
        }
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if self.nodes <= PREFIX {
            walk::walk_expression(self, expression);
        }
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(symbol) = identifier
            .reference_id
            .get()
            .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id())
        {
            self.named.insert(symbol);
        }
    }
}

/// The source reads in the own code of the statements after the `await`.
struct Reads<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    found: Vec<Read>,
}

impl Reads<'_, '_, '_> {
    /// What `expression` (an identifier) is, when it is a tracked source.
    fn tracked(&self, expression: &Expression<'_>) -> Option<(SymbolId, Tracked)> {
        let Expression::Identifier(identifier) = expression else {
            return None;
        };
        let symbol = self
            .cx
            .facts
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()?;
        Some((symbol, self.cx.calls().tracked(symbol)?))
    }
}

impl<'a> Visit<'a> for Reads<'_, '_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    // Not the function's own code: they run when something else decides.
    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &Class<'a>) {}

    // The compiler reads JSX expressions in their own computations.
    fn visit_jsx_element(&mut self, _: &JSXElement<'a>) {}

    fn visit_jsx_fragment(&mut self, _: &JSXFragment<'a>) {}

    // Written, not read.
    fn visit_assignment_target(&mut self, _: &AssignmentTarget<'a>) {}

    fn visit_simple_assignment_target(&mut self, _: &SimpleAssignmentTarget<'a>) {}

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator != UnaryOperator::Delete {
            walk::walk_unary_expression(self, unary);
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let callee = call.callee.without_parentheses();
        if let Some((root, tracked @ (Tracked::Accessor | Tracked::Memo))) = self.tracked(callee) {
            self.found.push(Read {
                span: call.span,
                root,
                tracked,
            });
        }
        // A member called (`props.onPick()`) is a handler's call, not a value read: its
        // object's reads below it still count.
        if let Some(member) = callee.as_member_expression() {
            self.visit_expression(member.object());
            if let MemberExpression::ComputedMemberExpression(computed) = member {
                self.visit_expression(&computed.expression);
            }
        } else {
            self.visit_expression(&call.callee);
        }
        for argument in &call.arguments {
            self.visit_argument(argument);
        }
    }

    fn visit_member_expression(&mut self, member: &MemberExpression<'a>) {
        if let Some((root, tracked @ (Tracked::Store | Tracked::Props))) =
            self.tracked(member.object())
            && !matches!(member, MemberExpression::PrivateFieldExpression(_))
        {
            self.found.push(Read {
                span: member.span(),
                root,
                tracked,
            });
        }
        walk::walk_member_expression(self, member);
    }
}

//! Returned templates (#246): [`CheckCx::returned_root`], [`CheckCx::returned_alone`].

use std::cell::OnceCell;

use oxc_ast::ast::{ArrowFunctionBody, ArrowFunctionExpression, Expression, Function, Statement};
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::FxHashMap;
use solid_kernel::Span;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<FxHashMap<u32, Returned>>;

/// A function's returned root, and whether that `return` is all its body does.
#[derive(Clone, Copy)]
pub(crate) struct Returned {
    root: Span,
    alone: bool,
}

impl CheckCx<'_, '_> {
    /// The JSX element or fragment the function starting at `function` (its span's start: a
    /// function declaration or expression, an arrow) returns as its last word: an arrow's
    /// expression body, or the argument of the last top-level statement of its body when that
    /// is a `return` (through parentheses and TypeScript's wrappers). Its span; `None` for any
    /// other function. Whether that `return` runs is the caller's to ask
    /// ([`CheckCx::reach`]). One walk of the module on first use.
    pub fn returned_root(&self, function: u32) -> Option<Span> {
        self.returned(function).map(|returned| returned.root)
    }

    /// [`CheckCx::returned_root`] where returning it is all the function's body does: an
    /// arrow's expression body, or a body of that one `return` statement; and the function is
    /// neither `async` nor a generator (its call returns the root itself, not a promise or an
    /// iterator). Nothing of the function's own code runs but the root's evaluation (its
    /// parameters' defaults aside).
    pub fn returned_alone(&self, function: u32) -> Option<Span> {
        self.returned(function)
            .filter(|returned| returned.alone)
            .map(|returned| returned.root)
    }

    fn returned(&self, function: u32) -> Option<Returned> {
        self.shared
            .returned
            .get_or_init(|| {
                let mut roots = Roots(FxHashMap::default());
                roots.visit_program(&self.module.program);
                roots.0
            })
            .get(&function)
            .copied()
    }
}

struct Roots(FxHashMap<u32, Returned>);

fn jsx(expression: &Expression<'_>) -> Option<Span> {
    match expression.get_inner_expression() {
        expression @ (Expression::JSXElement(_) | Expression::JSXFragment(_)) => {
            Some(expression.span())
        }
        _ => None,
    }
}

impl<'a> Visit<'a> for Roots {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if let Some(body) = &function.body
            && let Some(Statement::ReturnStatement(statement)) = body.statements.last()
            && let Some(root) = statement.argument.as_ref().and_then(jsx)
        {
            let alone = body.statements.len() == 1 && !function.r#async && !function.generator;
            self.0.insert(function.span.start, Returned { root, alone });
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let (root, alone) = match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => match body.statements.last() {
                Some(Statement::ReturnStatement(statement)) => (
                    statement.argument.as_ref().and_then(jsx),
                    body.statements.len() == 1,
                ),
                _ => (None, false),
            },
            body => (body.as_expression().and_then(jsx), true),
        };
        if let Some(root) = root {
            let alone = alone && !arrow.r#async;
            self.0.insert(arrow.span.start, Returned { root, alone });
        }
        walk::walk_arrow_function_expression(self, arrow);
    }
}

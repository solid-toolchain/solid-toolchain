//! Caught locally (research gaps-server-rules F, ruling T): whether a throw at a node is handled
//! by a `try` statement of its own function, so that a rule claiming "this throws" stays silent
//! on a deliberate feature test (`try { return document.title } catch { return "" }`).
//!
//! **The answer.** [`Caught::at`] holds for a node in the block of a `try` that handles what it
//! throws, with no function boundary between the node and that `try`. A `try` handles a throw
//! from its block when its `catch` clause may complete without throwing, or its `finally` clause
//! may complete abruptly other than by a throw (a `return`, `break` or `continue` there
//! discards the throw); such a `finally` also discards a throw from the `catch` clause, which
//! is then caught too.
//!
//! **Wide, for a consumer's silence**: `true` does not prove the throw is discarded. A `catch`
//! rethrows only where its statement list reaches a `throw` through expression statements and
//! declarations alone (`catch (e) { log(e); throw e }`); a `finally` keeps the throw only where
//! it holds nothing but those and `throw`s (a labelled block it breaks out of itself counts as
//! a jump); a `catch` parameter's destructuring may throw.
//!
//! **`false` is "not caught by its own function"**, not "the throw escapes": a node in a
//! function created inside a handling `try` (an IIFE, an awaited async arrow, a `[1].map`
//! callback) answers `false`, though its caller's `try` catches what it throws.
//!
//! **Function boundaries**: a function's or arrow's body and parameters (they run when it is
//! called, wherever that is), and a class's instance fields (they run at each `new`). A class's
//! static blocks and static fields run while the class is evaluated, inside the `try`: they are
//! not boundaries; nor are a class's computed keys, decorators and `extends` clause.
//!
//! **Cost.** One walk of the module (a caller keeps it within the depth gate, as for
//! [`crate::intrinsics`]); the intervals sorted once, kept as sorted ranges and queried by
//! binary search.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeFlags;

/// Where a throw is caught locally ([module documentation](self)).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Caught {
    /// Where each answer starts, sorted; the first at 0.
    starts: Vec<u32>,
    answers: Vec<bool>,
}

impl Caught {
    /// One walk of `program`.
    pub fn find(program: &Program<'_>) -> Caught {
        let mut walk = Walk::default();
        walk.visit_program(program);
        let mut intervals = walk.intervals;
        intervals.sort_by_key(|&(start, end, _)| (start, std::cmp::Reverse(end)));
        let mut caught = Caught {
            starts: vec![0],
            answers: vec![false],
        };
        // The intervals nest as their nodes do: each offset answers its innermost one's.
        let mut open: Vec<(u32, bool)> = vec![(u32::MAX, false)];
        let close = |caught: &mut Caught, open: &mut Vec<(u32, bool)>| {
            let (end, _) = open.pop().expect("an interval");
            caught.push(end, open.last().expect("the root").1);
        };
        for (start, end, answer) in intervals {
            solid_kernel::work::tick();
            if start >= end {
                continue;
            }
            while open.last().expect("the root").0 <= start {
                close(&mut caught, &mut open);
            }
            caught.push(start, answer);
            open.push((end, answer));
        }
        while open.len() > 1 {
            close(&mut caught, &mut open);
        }
        caught
    }

    fn push(&mut self, at: u32, answer: bool) {
        if *self.starts.last().expect("one range") == at {
            *self.answers.last_mut().expect("one range") = answer;
        } else if *self.answers.last().expect("one range") != answer {
            self.starts.push(at);
            self.answers.push(answer);
        }
    }

    /// Whether a throw at `offset` is handled by a `try` of its own function.
    pub fn at(&self, offset: u32) -> bool {
        let index = self.starts.partition_point(|start| *start <= offset);
        self.answers[index.saturating_sub(1)]
    }
}

/// The intervals: a handling `try`'s block (`true`), a function boundary (`false`).
#[derive(Default)]
struct Walk {
    intervals: Vec<(u32, u32, bool)>,
}

/// Completes normally or by a throw, never by a `return`, `break` or `continue`.
fn plain(statement: &Statement<'_>) -> bool {
    matches!(
        statement,
        Statement::ExpressionStatement(_)
            | Statement::VariableDeclaration(_)
            | Statement::FunctionDeclaration(_)
            | Statement::EmptyStatement(_)
    )
}

/// Whether a `try`'s `catch` clause handles a throw from its block ([module
/// documentation](self)).
fn handles(statement: &TryStatement<'_>) -> bool {
    let rethrows = |list: &[Statement<'_>]| {
        list.iter()
            .find(|statement| !plain(statement))
            .is_some_and(|statement| matches!(statement, Statement::ThrowStatement(_)))
    };
    statement
        .handler
        .as_ref()
        .is_some_and(|handler| !rethrows(&handler.body.body))
}

/// Whether a `try`'s `finally` clause may jump, discarding a throw from its block or its
/// `catch` clause.
fn jumps(statement: &TryStatement<'_>) -> bool {
    statement.finalizer.as_ref().is_some_and(|finalizer| {
        !finalizer
            .body
            .iter()
            .all(|statement| plain(statement) || matches!(statement, Statement::ThrowStatement(_)))
    })
}

impl<'a> Visit<'a> for Walk {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.intervals
            .push((function.span.start, function.span.end, false));
        walk::walk_function(self, function, flags);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.intervals
            .push((arrow.span.start, arrow.span.end, false));
        walk::walk_arrow_function_expression(self, arrow);
    }

    fn visit_property_definition(&mut self, definition: &PropertyDefinition<'a>) {
        if !definition.r#static
            && let Some(value) = &definition.value
        {
            self.intervals
                .push((value.span().start, value.span().end, false));
        }
        walk::walk_property_definition(self, definition);
    }

    fn visit_accessor_property(&mut self, property: &AccessorProperty<'a>) {
        if !property.r#static
            && let Some(value) = &property.value
        {
            self.intervals
                .push((value.span().start, value.span().end, false));
        }
        walk::walk_accessor_property(self, property);
    }

    fn visit_try_statement(&mut self, statement: &TryStatement<'a>) {
        let jumps = jumps(statement);
        if jumps || handles(statement) {
            let block = statement.block.span;
            self.intervals.push((block.start, block.end, true));
        }
        if jumps && let Some(handler) = &statement.handler {
            // The parameter's pattern too.
            self.intervals
                .push((handler.span.start, handler.span.end, true));
        }
        walk::walk_try_statement(self, statement);
    }
}

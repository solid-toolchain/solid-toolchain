//! The writes kind of `solid/reactivity` (eslint-plugin-solid's `noWrite`, narrowed): a member
//! of a component's props object assigned or updated. Solid never sees the write. In Solid
//! 2.0.4, in every build (client, server, hydratable; production and development):
//!
//! - the compiler passes a prop the parent gives as an expression as a getter without a setter
//!   (`createComponent` hands the object over as is), so assigning it throws a `TypeError` in
//!   strict code (every ES module);
//! - a `merge`/`omit` result is a view whose `set` trap ignores the write; so is a spread
//!   combined with other props, and a single store spread ignores it on the client (it lands on
//!   the server): the message says a spread *may* ignore it;
//! - otherwise (a literal prop, a prop not passed) the write lands, and nothing that read the
//!   prop updates: a plain property notifies nothing.
//!
//! Reported, narrowly, from the facts:
//!
//! - **The props object**: one of the component's props objects (the props premise,
//!   [`CheckCx::captures`]: the parameter, `merge`/`omit` results derived from it and its
//!   aliases, all never written), when the parameter is a rendered component's
//!   ([`Calls::tracked`](solid_semantic::Calls::tracked) is `Props`: a JSX tag renders the
//!   function, and the parameter is never reassigned).
//! - **The write**: an assignment (any operator) or an update (`++`, `--`) whose target is a
//!   member, static or computed, of that object itself (`props.label = …`, `p[key] ??= …`,
//!   through parentheses and TypeScript wrappers). Not a member of a member (`props.api.n = 1`:
//!   the parent may hand a mutable object on purpose), `delete`, a destructuring or `for`-`in`/
//!   `of` target. The candidates come from the call graph's uses
//!   ([`Calls::uses`](solid_semantic::Calls::uses), `UseKind::Member { write: true }`); only a
//!   component that has one is walked, and only into the subtrees that hold one.
//! - **The write may run**: not one the modes fact proves never runs in either build
//!   ([`CheckCx::reach`] is [`Reach::NEVER`]: a condition the constants fold rules it out in
//!   both builds, `if (false)`, `if (DEBUG)` of a `const DEBUG = false`; or it follows a
//!   `return` or a `throw`; or it is in a function declaration nothing references). The
//!   constants fold a condition only when every value it may hold agrees
//!   (`Value::truthy`), never on a two-valued answer's settledness (#149). Nor one the
//!   dead-code fact proves never runs in either build ([`CheckCx::dead`], #259: after a
//!   throwing IIFE, in an uncalled arrow or an empty array's callback, in a component never
//!   rendered, in JSX never read).
//! - **Not TypeScript's** (D12): reported where TypeScript accepts the write
//!   ([`CheckCx::report_where_accepted`]): a `readonly` prop is TS2540 already; without a type
//!   layer, only in files TypeScript does not check.
//!
//! The message states only what Solid does with the write. No fix: a prop needs a value of the
//! component's own, which changes the program by more than the write.
//!
//! Not reported (misses, #79): a signal's or memo's value changed in place (`list().push(x)`),
//! the props or a `let` accessor reassigned, `delete` of a prop, writes through a member of a
//! member or a destructuring target, components the facts do not shape.

use oxc_ast::ast::{
    AssignmentExpression, AssignmentTarget, Expression, SimpleAssignmentTarget, Statement,
    UpdateExpression,
};
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeFlags;
use solid_kernel::Span;
use solid_semantic::calls::{Tracked, UseKind};
use solid_semantic::modes::Reach;

use super::super::unwrap_ts;
use crate::{CheckCx, ComponentFn};

/// What TypeScript reports on a write it rejects, at the written member: a `readonly` property
/// (2540, 2542 for an index signature), a property the type lacks (2339, 2551), a value of
/// the wrong type (2322), an update of a possibly-`undefined` or non-numeric member (2532,
/// 18048, 2356).
const REJECTED: &[u32] = &[2322, 2339, 2356, 2532, 2540, 2542, 2551, 18048];

/// The writes kind (see the module documentation) for `component`.
pub(super) fn writes(cx: &mut CheckCx<'_, '_>, component: ComponentFn<'_, '_>) {
    let found = {
        let cx = &*cx;
        // The parameter is a rendered component's props.
        let [parameter] = component.params().items.as_slice() else {
            return;
        };
        let Some(symbol) = parameter
            .pattern
            .get_binding_identifier()
            .and_then(|id| id.symbol_id.get())
        else {
            return;
        };
        if cx.calls().tracked(symbol) != Some(Tracked::Props) {
            return;
        }
        // Cheap: a member write of one of its props objects, from the call graph's uses.
        let captures = cx.captures(component);
        let mut targets: Vec<u32> = Vec::new();
        for object in captures.props() {
            for (_, used) in cx.calls().uses(object.symbol) {
                solid_kernel::work::tick();
                if used.kind == (UseKind::Member { write: true }) {
                    targets.push(used.span.start);
                }
            }
        }
        if targets.is_empty() {
            return;
        }
        // The walk below recurses on the tree: only under the depth gate.
        if cx.depth().is_err() {
            return;
        }
        targets.sort_unstable();
        targets.dedup();
        let mut walk = Writes {
            targets: &targets,
            found: Vec::new(),
        };
        for statement in component.statements() {
            walk.visit_statement(statement);
        }
        // A write that never runs, in either build (`if (false) …`, `if (DEBUG) …` with a
        // `const DEBUG = false`, a statement after `return`: the modes fact, `CheckCx::reach`),
        // throws nothing and lands nowhere. Asked of the writes found only.
        let mut found = walk.found;
        // Then the dead-code fact's other proofs (ruling M, #259): a write neither build runs.
        found.retain(|span| cx.reach(*span) != Reach::NEVER && !super::never_runs(cx, *span));
        // A write in a handler whose event is never delivered (fact M2, #259 S4): `<button
        // disabled onClick={() => { props.x = 1; }}>`.
        found.retain(|span| !cx.in_undelivered_handler(*span));
        found
    };
    for span in found {
        let text = &cx.module.program.source_text[span.start as usize..span.end as usize];
        let quoted = if text.len() <= 80 {
            text.to_owned()
        } else {
            let mut end = 79;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            format!("{}…", &text[..end])
        };
        let message = format!(
            "`{quoted}` is written, but Solid never sees a write to a prop: a prop the parent passes as an expression is a getter without a setter, so the write throws a `TypeError` in strict code (every ES module); a `merge`/`omit` result or a spread may ignore it; and where it lands (a literal prop, a prop not passed), nothing that read the prop updates. Keep a value of the component's own in a signal (`createSignal(…)`), or give defaults with `merge`"
        );
        let diagnostic = cx.diagnostic(span, message, Vec::new());
        cx.report_where_accepted(REJECTED, span, diagnostic);
    }
}

/// The member writes of the props objects, by the start of the object's identifier (the call
/// graph's use span); the walk enters only statements and expressions that hold one.
struct Writes<'t> {
    targets: &'t [u32],
    /// The written members' spans.
    found: Vec<Span>,
}

impl Writes<'_> {
    /// Whether a target lies in `span`.
    fn holds(&self, span: oxc_span::Span) -> bool {
        let at = self.targets.partition_point(|&start| start < span.start);
        self.targets.get(at).is_some_and(|&start| start < span.end)
    }

    /// The span of `target` when it is a member of a target object itself.
    fn member(&self, target: &SimpleAssignmentTarget<'_>) -> Option<Span> {
        let object = match target {
            SimpleAssignmentTarget::StaticMemberExpression(member) => &member.object,
            SimpleAssignmentTarget::ComputedMemberExpression(member) => &member.object,
            _ => return None,
        };
        let Expression::Identifier(identifier) = unwrap_ts(object) else {
            return None;
        };
        self.targets
            .binary_search(&identifier.span.start)
            .is_ok()
            .then(|| target.span())
    }
}

impl<'a> Visit<'a> for Writes<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if self.holds(statement.span()) {
            walk::walk_statement(self, statement);
        }
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if self.holds(expression.span()) {
            walk::walk_expression(self, expression);
        }
    }

    fn visit_function(&mut self, function: &oxc_ast::ast::Function<'a>, flags: ScopeFlags) {
        if self.holds(function.span) {
            walk::walk_function(self, function, flags);
        }
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if let AssignmentTarget::StaticMemberExpression(_)
        | AssignmentTarget::ComputedMemberExpression(_) = &assignment.left
            && let Some(target) = assignment.left.as_simple_assignment_target()
            && let Some(span) = self.member(target)
        {
            self.found.push(span);
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        if let Some(span) = self.member(&update.argument) {
            self.found.push(span);
        }
        walk::walk_update_expression(self, update);
    }
}

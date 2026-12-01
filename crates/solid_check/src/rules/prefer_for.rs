//! `solid/prefer-for`: `{items.map(item => <li />)}` as a JSX child (eslint-plugin-solid's
//! `prefer-for`).
//!
//! The compiler inserts the mapped array as one expression in an effect: every change of what it
//! reads re-runs the map and creates every element again. Reported only where the compiler's
//! facts say so: the child is re-evaluated (it reads something reactive, and no `/*@static*/`
//! marks it) and holds JSX (a map to strings creates no elements), and the array is not a
//! literal of constants (`["sm", "md"].map(...)` maps the same items on every run). `<For each={items}>{item => <li />}</For>` keeps the
//! elements of the items that stay. The fix is offered when the callback takes exactly one
//! parameter (with an index, `<For>`'s index is an accessor, so the body would change) and
//! `<For>` written there renders the runtime's built-in (the compiler imports it, or it is
//! imported from Solid).

use oxc_ast::ast::*;
use oxc_span::GetSpan;
use solid_kernel::{Edit, Span, Suggestion};

use crate::model::built_in_in_scope;
use crate::{Check, CheckCx, Visits};
use oxc_syntax::scope::ScopeId;

pub struct PreferFor;

impl Check for PreferFor {
    fn rule(&self) -> &'static str {
        "solid/prefer-for"
    }

    fn description(&self) -> &'static str {
        "`array.map(...)` as a JSX child: use `<For>`, which keeps the elements of unchanged items"
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_children: true,
            ..Visits::default()
        }
    }

    fn jsx_child(&self, cx: &mut CheckCx<'_, '_>, child: &JSXChild<'_>, scope: ScopeId) {
        let JSXChild::ExpressionContainer(container) = child else {
            return;
        };
        let Some(expression) = container.expression.as_expression() else {
            return;
        };
        let Some((array, callback, call)) = map_call(expression) else {
            return;
        };
        if !re_evaluated_with_jsx(cx, expression) || constant_array(array) {
            return;
        }
        if !single_parameter(callback) {
            cx.report(
                call,
                "`.map` re-creates every element whenever the array changes: use Solid's `<For>` (its index is an accessor), or `<For keyed={false}>` for an index-keyed list",
                Vec::new(),
            );
            return;
        }
        let fix = built_in_in_scope(
            &cx.facts.scoping,
            cx.imports(),
            cx.options.built_ins,
            scope,
            "For",
        )
        .then(|| {
            Suggestion::new(
                "Render the list with <For>",
                vec![Edit::new(
                    container.span,
                    format!(
                        "<For each={{{}}}>{{{}}}</For>",
                        cx.text(array),
                        cx.text(callback)
                    ),
                )],
            )
        });
        cx.report(
            call,
            "`.map` re-creates every element whenever the array changes: Solid's `<For>` keeps the elements of the items that stay",
            fix.into_iter().collect(),
        );
    }
}

/// Whether the compiler re-evaluates the child (it reads something reactive and carries no
/// static marker) and it holds JSX: only then does a re-run create elements again.
fn re_evaluated_with_jsx(cx: &CheckCx<'_, '_>, expression: &Expression<'_>) -> bool {
    cx.facts
        .jsx()
        .get(expression.node_id())
        .is_some_and(|dynamic| dynamic.has_jsx && dynamic.without_tags && !dynamic.marked)
}

/// The `.map` call a child expression is, through an optional chain: the array, the callback.
fn map_call<'b, 'a>(
    expression: &'b Expression<'a>,
) -> Option<(&'b Expression<'a>, &'b Expression<'a>, Span)> {
    let call = match expression {
        Expression::CallExpression(call) => &**call,
        Expression::ChainExpression(chain) => match &chain.expression {
            ChainElement::CallExpression(call) => &**call,
            _ => return None,
        },
        _ => return None,
    };
    let Expression::StaticMemberExpression(member) = &call.callee else {
        return None;
    };
    if member.property.name != "map" || call.arguments.len() != 1 {
        return None;
    }
    let callback = call.arguments[0].as_expression()?;
    matches!(
        callback,
        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
    )
    .then_some((&member.object, callback, expression.span()))
}

/// The callback's single plain parameter (not a rest), when it has exactly one.
/// An array literal of literals (`["sm", "md"]`, `[1, 2] as const`): its items never change, so
/// a re-run maps the same values (eslint-plugin-solid reports it; nothing is gained here).
fn constant_array(array: &Expression<'_>) -> bool {
    let Expression::ArrayExpression(array) = super::unwrap_ts(array) else {
        return false;
    };
    array.elements.iter().all(|element| {
        element.as_expression().is_some_and(|element| {
            matches!(
                super::unwrap_ts(element),
                Expression::StringLiteral(_)
                    | Expression::NumericLiteral(_)
                    | Expression::BooleanLiteral(_)
                    | Expression::NullLiteral(_)
            ) || matches!(element, Expression::TemplateLiteral(template) if template.expressions.is_empty())
        })
    })
}

fn single_parameter(callback: &Expression<'_>) -> bool {
    let params = match callback {
        Expression::ArrowFunctionExpression(arrow) => &arrow.params,
        Expression::FunctionExpression(function) => &function.params,
        _ => return false,
    };
    params.items.len() == 1 && params.rest.is_none()
}

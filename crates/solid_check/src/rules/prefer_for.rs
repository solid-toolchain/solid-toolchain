//! `solid/prefer-for`: `{items.map(item => <li />)}` as a JSX child (eslint-plugin-solid's
//! `prefer-for`).
//!
//! The compiler inserts the mapped array as one expression in an effect: every change of what it
//! reads re-runs the map and creates every element again. Reported only where the compiler's
//! facts say so: the child is re-evaluated (it reads something reactive, and no `/*@static*/`
//! marks it) and holds JSX (a map to strings creates no elements), and the array is not one
//! whose items never change (`solid_semantic::origins`: a literal of constants,
//! `["sm", "md"].map(...)`, or a `const` holding one, `SIZES.map(...)`), which maps the same
//! items on every run.
//! `<For each={items}>{item => <li />}</For>` keeps the elements of the items that stay.
//!
//! The fix is offered when `<For>` written there can render the runtime's built-in
//! ([`CheckCx::built_ins_for_fix`]: it is imported from Solid, under its name or another, or it
//! is unbound and one of `builtIns`, and the fix then imports it so TypeScript resolves it too)
//! and the callback can be `<For>`'s child: no
//! parameter or the item alone as written; with an index (`(item, i)`), each read of `i`
//! becomes `i()`, since `<For>` passes the index as an accessor (a shorthand `{ i }` becomes
//! `{ i: i() }`). Not with a rest, a third parameter (`.map`'s array), an index that is a
//! pattern, has a default or is written, or a `function` that reads `arguments`.
//! Not inside JSX a user component is handed (its children or an attribute's value, at any
//! depth: [`CheckCx::in_props_not_in_place`]): the component may read its children without
//! inserting them, and during hydration `.map` creates its rows when the children are read,
//! `<For>` when its accessor is, so the module's later elements claim other hydration keys (a
//! later list's row then sets a `prop:` binding the original's hydration skips; Solid 2.0.4,
//! the official compiler alike: crates/solid_fuzz README, F3), and a component that reads the
//! value sees the rows or the accessor. Unless the component is one of this module's proven to
//! insert that prop in place (#118: `<div>{props.children}</div>`, read nowhere else): the
//! getter is then read only inside the compiler's insertion, where both forms create their rows.
//!
//! Only over a receiver proven an array: `<For>` over anything else (a custom collection's own
//! `.map`, an observable, a typed array) renders nothing, so the fix would break the page and
//! the advice is wrong. The facts prove it unasked (`Origins::is_array`: a literal,
//! `Array.from`/`of`, `Object.keys`/`values`/`entries`, an array method's result, a `const`
//! holding one, an array-typed assertion); any other receiver is reported only when the type
//! layer (ARCHITECTURE.md D12) answers that the `.map` is the standard library's `Array` (or
//! `ReadonlyArray`) method (`Ask::ArrayMap`, asked at the `map` token). Without a type layer,
//! or for a file it cannot type, such a receiver is not reported (`props.items.map(...)`,
//! `items().map(...)`: a miss, never a broken fix).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use solid_kernel::{Edit, Span, Suggestion};

use crate::types::{Ask, Question};
use crate::{Check, CheckCx, Needs, Visits};
use oxc_syntax::scope::ScopeId;

pub struct PreferFor;

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta = crate::RuleMeta::new(&PreferFor, crate::Presets::all(2));

impl Check for PreferFor {
    fn rule(&self) -> &'static str {
        "solid/prefer-for"
    }

    fn description(&self) -> &'static str {
        "`array.map(...)` as a JSX child: use `<For>`, which keeps the elements of unchanged items"
    }

    fn needs(&self) -> Needs {
        Needs::JSX | Needs::TYPES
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
        let Some((array, callback, call, method)) = map_call(expression) else {
            return;
        };
        if !re_evaluated_with_jsx(cx, expression)
            || cx.origins().constant_array(&cx.facts.scoping, array)
        {
            return;
        }
        // The report and its fix need the receiver proven an array: `<For>` over anything else
        // (a custom collection's own `.map`, an observable) renders nothing, and the advice is
        // wrong there. Proven by the facts (`solid_semantic::origins`: a literal, `Array.from`,
        // a `const` holding one, ...) unasked; otherwise only by the type layer (`Ask::ArrayMap`
        // yes). Disproven or unknown: nothing.
        let known_array = cx.origins().is_array(&cx.facts.scoping, array);
        let report = |cx: &mut CheckCx<'_, '_>, diagnostic: solid_kernel::Diagnostic| {
            if known_array {
                cx.report(diagnostic.span, diagnostic.message, diagnostic.suggestions);
            } else {
                cx.ask(
                    vec![Question::new(Ask::ArrayMap, method)],
                    Some(diagnostic),
                    None,
                    None,
                );
            }
        };
        let Some(body) = callback_for(cx, callback) else {
            let diagnostic = cx.diagnostic(
                call,
                "`.map` re-creates every element whenever the array changes: use Solid's `<For>` (its index is an accessor), or `<For keyed={false}>` for an index-keyed list",
                Vec::new(),
            );
            report(cx, diagnostic);
            return;
        };
        let indexed = body.is_some();
        // Inside JSX a user component is handed, the rows may be created outside the document
        // during hydration: `.map` creates them when the children are read, `<For>` when its
        // accessor is, so the module's later elements claim other hydration keys. Not when the
        // component is proven to insert that prop in place (#118). Asked last: one walk of the
        // module, only once a fix is otherwise offered.
        let in_place = !cx.in_props_not_in_place(call);
        let fix = in_place
            .then(|| cx.built_ins_for_fix(scope, &["For"]))
            .flatten()
            .map(|built_ins| {
                let callback = body.unwrap_or_else(|| cx.text(callback).to_owned());
                let tag = &built_ins.tags[0];
                Suggestion::new(
                    if indexed {
                        "Render the list with <For>, reading its index accessor"
                    } else {
                        "Render the list with <For>"
                    },
                    built_ins.edits(Edit::new(
                        container.span,
                        format!("<{tag} each={{{}}}>{{{callback}}}</{tag}>", cx.text(array)),
                    )),
                )
            });
        let diagnostic = cx.diagnostic(
            call,
            if indexed {
                "`.map` re-creates every element whenever the array changes: Solid's `<For>` keeps the elements of the items that stay (its index is an accessor: `i` becomes `i()`)"
            } else {
                "`.map` re-creates every element whenever the array changes: Solid's `<For>` keeps the elements of the items that stay"
            },
            fix.into_iter().collect(),
        );
        report(cx, diagnostic);
    }
}

/// Whether the compiler re-evaluates the child and it holds JSX: only then does a re-run create
/// elements again. Two layers: the placement (the JSX facts: the compiler wraps it, it holds
/// JSX, no static marker) and the subscription (the evaluation fact, FACTS2 E: not proven
/// `Reruns::No`; a `.map` call is never `No`, so this is what a future `.map` model narrows).
fn re_evaluated_with_jsx(cx: &CheckCx<'_, '_>, expression: &Expression<'_>) -> bool {
    cx.facts
        .jsx()
        .get(expression.node_id())
        .is_some_and(|dynamic| dynamic.has_jsx && dynamic.without_tags && !dynamic.marked)
        && !cx.reruns(expression).is_no()
}

/// The `.map` call a child expression is, through an optional chain: the array, the callback,
/// the call's span and the `map` token's.
fn map_call<'b, 'a>(
    expression: &'b Expression<'a>,
) -> Option<(&'b Expression<'a>, &'b Expression<'a>, Span, Span)> {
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
    .then_some((
        &member.object,
        callback,
        expression.span(),
        member.property.span,
    ))
}

/// The callback as `<For>`'s child: `Some(None)` as written (no parameter, or the item alone),
/// `Some(Some(text))` with the index read as the accessor `<For>` passes (`(item, i)`, each read
/// of `i` becoming `i()`), `None` when it cannot be written so (a rest, a pattern or a default
/// for the index, a third parameter, a write of the index, `arguments`).
fn callback_for(cx: &CheckCx<'_, '_>, callback: &Expression<'_>) -> Option<Option<String>> {
    let params = match callback {
        Expression::ArrowFunctionExpression(arrow) => &arrow.params,
        Expression::FunctionExpression(function) => &function.params,
        _ => return None,
    };
    if params.rest.is_some() || params.items.len() > 2 {
        return None;
    }
    // `.map` passes a third argument, `<For>` does not: a `function` reading its `arguments`
    // (as the scopes resolve it) would see it. A lookup in the module's set, built once
    // (`CheckCx::reads_arguments`), not a scan of every `arguments` reference per callback.
    if let Expression::FunctionExpression(function) = callback
        && function
            .scope_id
            .get()
            .is_some_and(|scope| cx.reads_arguments().contains(&scope))
    {
        return None;
    }
    let [_, index] = params.items.as_slice() else {
        return Some(None);
    };
    let (BindingPattern::BindingIdentifier(index), None) = (&index.pattern, &index.initializer)
    else {
        return None;
    };
    if index.name == "arguments" {
        return None;
    }
    let scoping = &cx.facts.scoping;
    let symbol = index.symbol_id.get()?;
    if scoping
        .get_resolved_references(symbol)
        .any(|reference| reference.is_write())
    {
        return None;
    }
    let mut references = References {
        scoping,
        symbol,
        found: Vec::new(),
    };
    references.visit_expression(callback);
    let mut spans = references.found;
    if spans.len() != scoping.get_resolved_reference_ids(symbol).len() {
        return None;
    }
    spans.sort_by_key(|(span, _)| span.start);
    let start = callback.span().start;
    let text = cx.text(callback);
    let mut out = String::with_capacity(text.len() + 2 * spans.len());
    let mut at = 0usize;
    for (span, shorthand) in spans {
        let from = (span.start - start) as usize;
        let to = (span.end - start) as usize;
        out.push_str(&text[at..from]);
        if shorthand {
            out.push_str(&format!("{0}: {0}()", index.name));
        } else {
            out.push_str(&format!("{}()", index.name));
        }
        at = to;
    }
    out.push_str(&text[at..]);
    Some(Some(out))
}

/// The references to `symbol`, by span, and whether each is a shorthand property's value
/// (`{ i }`).
struct References<'s> {
    scoping: &'s oxc_semantic::Scoping,
    symbol: oxc_semantic::SymbolId,
    found: Vec<(Span, bool)>,
}

impl References<'_> {
    fn resolves(&self, identifier: &IdentifierReference<'_>) -> bool {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            == Some(self.symbol)
    }
}

impl<'a> Visit<'a> for References<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if property.shorthand
            && let Expression::Identifier(value) = &property.value
            && self.resolves(value)
        {
            self.found.push((value.span, true));
            return;
        }
        walk::walk_object_property(self, property);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self.resolves(identifier) {
            self.found.push((identifier.span, false));
        }
    }
}

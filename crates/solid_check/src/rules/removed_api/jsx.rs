//! `solid/removed-api`, the JSX part: a removed 1.x attribute form the build's web backend
//! refuses, as the compiler's verdict says (FACTS.md V: the rule renames a verdict the compiler
//! already produces, it derives none).
//!
//! - **The verdict** (`solid_plan::effective::Verdict::RemovedAttribute`, through
//!   [`CheckCx::render`]): the selected backend refuses the attribute on an element it emits,
//!   every such attribute (the compile stops at its first). Not one on another renderer's
//!   element (a universal or dynamic renderer's takes the prop as written), nor on JSX the mode
//!   drops (SSR does not lay out a `children` attribute's JSX beside JSX children).
//! - **The mode** ([`CheckCx::host_modes`]): the one the host says the project builds, from
//!   its render configuration (`render.generate` in `solid-check.json`, the compile's own
//!   options in `check()`); reported only where every mode the build may be refuses it (DOM
//!   with and without hydration when that is unknown). Unknown output, or dynamic output over
//!   plans not built for it: silent.
//! - **One owner** ([`CheckCx::host_compiles`]): a compile reports its own
//!   `solid/removed-attribute` error; the rule reports only in a check-only host.
//! - **TypeScript** ([`CheckCx::report_where_accepted`] with TS2322): where TypeScript checks
//!   the file it reports the attribute itself (`Property 'classList' does not exist`), except
//!   where it is not checked (a hyphenated name, an `any` spread, no Solid JSX types); reported
//!   in a file TypeScript does not check, and elsewhere only where the type layer answers that
//!   TypeScript reports no TS2322 there. Nothing in server-only code.
//!
//! No fix: the replacement depends on what the code meant (gate-pr32 5: a `classList` →
//! `class` rename changes reactive toggling and class order).
//!
//! Cost: a test of each native element's attribute names (the shared walk); the render facts
//! only for a native element with a removed form's name (never for a component's props), the
//! verdicts read once per element and mode (a set of spans for a second mode).

use oxc_ast::ast::{JSXAttributeItem, JSXAttributeName, JSXElement};
use oxc_span::GetSpan;
use rustc_hash::FxHashSet;
use solid_plan::RemovedAttribute;
use solid_plan::effective::Verdict;

use crate::CheckCx;

/// TypeScript's error for an attribute the element's props do not declare.
const TS_NOT_ASSIGNABLE: u32 = 2322;

pub(super) fn element(cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
    // A component's props are its own: no backend has a verdict on them, so nothing is
    // planned for one (`<Comp classList={…}>`, common in 1.x code; opus-pr32-r2 5).
    if solid_semantic::jsx::is_component_tag(&element.opening_element.name) {
        return;
    }
    // The trigger: a name the planning holds as a removed form on a native element
    // (`RemovedAttribute`'s own test; the verdicts decide).
    let candidate = element.opening_element.attributes.iter().any(|item| {
        solid_kernel::work::tick();
        let JSXAttributeItem::Attribute(attribute) = item else {
            return false;
        };
        match &attribute.name {
            // No `:` in an identifier: `is_removed`'s namespace half never matches.
            JSXAttributeName::Identifier(name) => name.name == "classList",
            JSXAttributeName::NamespacedName(name) => {
                RemovedAttribute::is_removed_namespace(name.namespace.name.as_str())
            }
        }
    });
    if !candidate || cx.host_compiles() {
        return;
    }
    let Ok(modes) = cx.host_modes() else {
        return;
    };
    let Some((&first, others)) = modes.split_first() else {
        return;
    };
    let Some(render) = cx.render() else {
        return;
    };
    let node = element.node_id();
    let refused = |mode| {
        render
            .verdicts(node, mode)
            .iter()
            .filter(|verdict| matches!(verdict, Verdict::RemovedAttribute(_)))
    };
    // Refused in every mode the build may be: the spans of the others, once.
    let elsewhere: Vec<FxHashSet<oxc_span::Span>> = others
        .iter()
        .map(|&mode| refused(mode).map(Verdict::span).collect())
        .collect();
    let found: Vec<(oxc_span::Span, String)> = refused(first)
        .filter(|verdict| {
            elsewhere
                .iter()
                .all(|spans| spans.contains(&verdict.span()))
        })
        .filter_map(|verdict| {
            Some((
                verdict.span(),
                render.removed_message(node, first, verdict)?,
            ))
        })
        .collect();
    debug_assert!(
        found
            .iter()
            .all(|(span, _)| element.span().contains_inclusive(*span))
    );
    for (span, message) in found {
        let diagnostic = cx.diagnostic(span, message, Vec::new());
        cx.report_where_accepted(&[TS_NOT_ASSIGNABLE], span, diagnostic);
    }
}

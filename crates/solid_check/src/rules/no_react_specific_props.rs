//! `solid/no-react-specific-props`: `className`, `htmlFor` and `key` on a native element the DOM
//! renderer lays out (eslint-plugin-solid's rule of the same name).
//!
//! The compiler writes an attribute it does not know under the name as written, so
//! `<div className="a">` sets an HTML attribute `classname`, not the class, and a `key` is an
//! attribute too. Only native elements the DOM (or SSR) output lays out are checked: a
//! component's props are its own, and a universal renderer may give these names a meaning.
//! Which renderer that is comes from the host's render configuration
//! (`solid_semantic::host::RenderConfig::generate`: a compile's own mode, the Vite plugin's,
//! `solid-check.json`'s `render.generate`); where the host does not know it, nothing is
//! reported.
//!
//! **Never duplicating TypeScript** (D12): Solid 2.0.4's JSX types declare none of the three
//! names on a native element, so in a file TypeScript checks, `tsc` reports TS2322 at the
//! attribute (for the first undeclared attribute of the element: `<div className="a" key="k">`
//! gets it on `className` alone). Each attribute goes through the gate
//! (`CheckCx::report_where_accepted`): reported at once in a file TypeScript does not check
//! (`// @ts-nocheck`, JavaScript no checking program holds), and elsewhere only where the type
//! layer answers that TypeScript reports no [`REJECTED`] code starting at the attribute (a
//! project with its own JSX types, a spread typed `any`, the second undeclared attribute).
//! Without a type layer, a file TypeScript may check gets nothing.

use oxc_ast::ast::*;
use solid_kernel::{Edit, Span, Suggestion};

use crate::{Check, CheckCx, Needs, Visits};

pub struct NoReactSpecificProps;

const RENAMED: [(&str, &str); 2] = [("className", "class"), ("htmlFor", "for")];

/// What TypeScript reports on an attribute the element's JSX type does not declare (TS2322,
/// "Property '…' does not exist on type '…'", at the attribute's name).
const REJECTED: [u32; 1] = [2322];

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoReactSpecificProps, crate::Presets::split(1, 2));

impl Check for NoReactSpecificProps {
    fn rule(&self) -> &'static str {
        "solid/no-react-specific-props"
    }

    fn description(&self) -> &'static str {
        "React's `className`/`htmlFor` and `key` on a native element: Solid writes them as plain attributes"
    }

    fn needs(&self) -> Needs {
        Needs::TYPES | Needs::COVERAGE
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_elements: true,
            ..Visits::default()
        }
    }

    fn jsx_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXOpeningElement<'_>) {
        // The scaling gate's `rule-scan` mutant (`solid_kernel::work::mutant`): the module's text
        // scanned again at every element.
        #[cfg(solid_scaling)]
        if solid_kernel::work::mutant("rule-scan") {
            std::hint::black_box(cx.source().bytes().filter(|byte| *byte == b'<').count());
        }
        let JSXElementName::Identifier(tag) = &element.name else {
            return;
        };
        // Only where the host knows the DOM's renderer (or the server's HTML) writes the
        // element: a universal renderer may give these names a meaning, and an unknown output
        // mode may be one.
        if cx.render_config().dom_tag(&tag.name) != Some(true) {
            return;
        }
        for (from, to) in RENAMED {
            let Some(attribute) = find_attribute(element, from) else {
                continue;
            };
            let JSXAttributeName::Identifier(name) = &attribute.name else {
                continue;
            };
            // With `class` already there, renaming would write it twice.
            let suggestion = find_attribute(element, to).is_none().then(|| {
                Suggestion::new(
                    format!("Rename `{from}` to `{to}`"),
                    vec![Edit::new(name.span, to)],
                )
            });
            let diagnostic = cx.diagnostic(
                attribute.span,
                format!(
                    "`{from}` is React's name: on <{}> Solid writes it as the HTML attribute `{}`. Use `{to}`",
                    tag.name,
                    from.to_ascii_lowercase()
                ),
                suggestion.into_iter().collect(),
            );
            cx.report_where_accepted(&REJECTED, attribute.span, diagnostic);
        }
        if let Some(key) = find_attribute(element, "key") {
            let removal = removal(cx.source(), key.span);
            let diagnostic = cx.diagnostic(
                key.span,
                format!(
                    "`key` means nothing to Solid: on <{}> it is written as an HTML attribute. `<For>` keys its items by reference",
                    tag.name
                ),
                vec![Suggestion::new(
                    "Remove the `key` attribute",
                    vec![Edit::new(removal, "")],
                )],
            );
            cx.report_where_accepted(&REJECTED, key.span, diagnostic);
        }
    }
}

fn find_attribute<'b, 'a>(
    element: &'b JSXOpeningElement<'a>,
    name: &str,
) -> Option<&'b JSXAttribute<'a>> {
    element.attributes.iter().find_map(|item| match item {
        JSXAttributeItem::Attribute(attribute) if attribute.is_identifier(name) => {
            Some(&**attribute)
        }
        _ => None,
    })
}

/// `span` widened over the whitespace before it, so removing an attribute leaves no gap.
fn removal(source: &str, span: Span) -> Span {
    let before = &source[..span.start as usize];
    let trimmed = before.trim_end_matches([' ', '\t']);
    Span::new(trimmed.len() as u32, span.end)
}

//! `solid/no-react-specific-props`: `className`, `htmlFor` and `key` on a native element the DOM
//! renderer lays out (eslint-plugin-solid's rule of the same name).
//!
//! The compiler writes an attribute it does not know under the name as written, so
//! `<div className="a">` sets an HTML attribute `classname`, not the class, and a `key` is an
//! attribute too. Only native elements the DOM (or SSR) output lays out are checked: a
//! component's props are its own, and a universal renderer may give these names a meaning.

use oxc_ast::ast::*;
use solid_kernel::{Edit, Span, Suggestion};

use crate::{Check, CheckCx, Visits};

pub struct NoReactSpecificProps;

const RENAMED: [(&str, &str); 2] = [("className", "class"), ("htmlFor", "for")];

impl Check for NoReactSpecificProps {
    fn rule(&self) -> &'static str {
        "solid/no-react-specific-props"
    }

    fn description(&self) -> &'static str {
        "React's `className`/`htmlFor` and `key` on a native element: Solid writes them as plain attributes"
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_elements: true,
            ..Visits::default()
        }
    }

    fn jsx_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXOpeningElement<'_>) {
        let JSXElementName::Identifier(tag) = &element.name else {
            return;
        };
        if cx.options.universal_tag(&tag.name) {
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
            cx.report(
                attribute.span,
                format!(
                    "`{from}` is React's name: on <{}> Solid writes it as the HTML attribute `{}`. Use `{to}`",
                    tag.name,
                    from.to_ascii_lowercase()
                ),
                suggestion.into_iter().collect(),
            );
        }
        if let Some(key) = find_attribute(element, "key") {
            let removal = removal(cx.source(), key.span);
            cx.report(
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

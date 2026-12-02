//! `solid/self-closing-comp`: an element with no children written with a closing tag, or one
//! that should not self-close written self-closing (eslint-plugin-solid's rule of the same name,
//! with its options).
//!
//! "No children" is the compiler's: every child is ASCII whitespace that
//! `solid_plan::text::trim_jsx_text` (Babel's `trimWhitespace`, what the DOM, SSR and universal
//! transforms read) reduces to nothing, which is whitespace spanning lines (`<div>\n  </div>`),
//! not a space on one line (`<div> </div>` keeps a text node). Not other Unicode whitespace,
//! which the trim drops too: SSR still reads it as an `<option>`'s value. The element then compiles the same either way, so the
//! fix changes nothing but the spelling. Except where whitespace children still count: on a
//! native or universal element, any JSX children take the place of what else holds its content,
//! a spread's `children` (`spread(el, props, true)`, as Babel's) or a child property
//! (`children`, `innerHTML`, `textContent`, `innerText`: `solid_html::is_child_property`). Such
//! an element is left alone (`<div children={x}>\n</div>` renders nothing, `<div children={x} />`
//! renders `x`); with no text at all it is reported. A component's props are the same either
//! way.
//!
//! Options, the plugin's: `component` (`"all"`, the default: a component with no children
//! self-closes; `"none"`: it is written with a closing tag) and `html` (`"all"`, the default;
//! `"void"`: only `area`, `base`, `br`, `col`, `embed`, `hr`, `img`, `input`, `link`, `meta`,
//! `param`, `source`, `track`, `wbr` self-close; `"none"`). An element is HTML when its name
//! starts with a lowercase ASCII letter, a component otherwise (a member expression included),
//! as the plugin decides; a namespaced name (`<svg:rect>`) always self-closes. [`RULES`] runs
//! the defaults; [`SelfClosingComp::with_options`] gives the instance for other options (the
//! project host's configuration picks it from `solid-check.json` or the LSP settings).
//!
//! [`RULES`]: crate::RULES

use oxc_ast::ast::*;
use solid_kernel::{Edit, Span, Suggestion};

use crate::{Check, CheckCx, Visits};

/// Which components should self-close when they can.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Components {
    All,
    None,
}

/// Which HTML elements should self-close when they can.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Html {
    All,
    Void,
    None,
}

pub struct SelfClosingComp {
    pub component: Components,
    pub html: Html,
}

/// Every combination of the options, so a configured instance is `'static` like the rules.
static CONFIGURED: [SelfClosingComp; 6] = [
    SelfClosingComp::DEFAULT,
    SelfClosingComp {
        component: Components::All,
        html: Html::Void,
    },
    SelfClosingComp {
        component: Components::All,
        html: Html::None,
    },
    SelfClosingComp {
        component: Components::None,
        html: Html::All,
    },
    SelfClosingComp {
        component: Components::None,
        html: Html::Void,
    },
    SelfClosingComp {
        component: Components::None,
        html: Html::None,
    },
];

impl SelfClosingComp {
    /// The plugin's defaults: `{ component: "all", html: "all" }`.
    pub const DEFAULT: SelfClosingComp = SelfClosingComp {
        component: Components::All,
        html: Html::All,
    };

    /// The rule under the plugin's options (`component`: `"all"`/`"none"`; `html`:
    /// `"all"`/`"void"`/`"none"`; `None` for an option not given), or why they are not valid.
    pub fn with_options(
        component: Option<&str>,
        html: Option<&str>,
    ) -> Result<&'static SelfClosingComp, String> {
        let component = match component {
            None | Some("all") => Components::All,
            Some("none") => Components::None,
            Some(other) => {
                return Err(format!("`component` is \"all\" or \"none\", not {other:?}"));
            }
        };
        let html = match html {
            None | Some("all") => Html::All,
            Some("void") => Html::Void,
            Some("none") => Html::None,
            Some(other) => {
                return Err(format!(
                    "`html` is \"all\", \"void\" or \"none\", not {other:?}"
                ));
            }
        };
        Ok(CONFIGURED
            .iter()
            .find(|rule| rule.component == component && rule.html == html)
            .expect("every combination"))
    }

    /// Whether the element named `name` should self-close when it has no children.
    fn should_self_close(&self, name: &JSXElementName<'_>, text: &str) -> bool {
        let html = match name {
            JSXElementName::NamespacedName(_) => return true,
            JSXElementName::MemberExpression(_) => false,
            JSXElementName::Identifier(_)
            | JSXElementName::IdentifierReference(_)
            | JSXElementName::ThisExpression(_) => {
                text.starts_with(|first: char| first.is_ascii_lowercase())
            }
        };
        if !html {
            return self.component == Components::All;
        }
        match self.html {
            Html::All => true,
            Html::Void => is_void(text),
            Html::None => false,
        }
    }
}

fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

impl Check for SelfClosingComp {
    fn rule(&self) -> &'static str {
        "solid/self-closing-comp"
    }

    fn description(&self) -> &'static str {
        "An element with no children written with a closing tag (or, by the options, one that should not self-close written self-closing)"
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_whole_elements: true,
            ..Visits::default()
        }
    }

    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        let opening = &element.opening_element;
        // ASCII whitespace only: SSR reads an `<option>`'s value from its raw text with ASCII
        // whitespace collapsed, so a non-breaking space the trim drops would still be its value.
        let empty = element.children.iter().all(|child| {
            matches!(child, JSXChild::Text(text)
                if text.value.chars().all(|ch| ch.is_ascii_whitespace())
                    && solid_plan::text::trim_jsx_text(&text.value).is_empty())
        });
        if !empty {
            return;
        }
        // On a native (or universal) element, any JSX children, whitespace included, take the
        // place of what holds its content: a spread's `children` (`spread(el, props, true)`) and
        // a child property (`children`, `innerHTML`, `textContent`, `innerText`:
        // `solid_html::is_child_property`). `<div children={x}>\n</div>` renders nothing,
        // `<div children={x} />` renders `x`. Not the same element. A component's props are the
        // same either way.
        if !element.children.is_empty()
            && !solid_plan::is_component_tag(&opening.name)
            && opening.attributes.iter().any(|attribute| match attribute {
                JSXAttributeItem::SpreadAttribute(_) => true,
                JSXAttributeItem::Attribute(attribute) => matches!(&attribute.name,
                    JSXAttributeName::Identifier(name) if solid_html::is_child_property(&name.name)),
            })
        {
            return;
        }
        let source = cx.source();
        let name = cx.text(&opening.name);
        let should = self.should_self_close(&opening.name, name);
        match &element.closing_element {
            Some(closing) if should => {
                // `<div ...></div>` and anything between: ` />` from the opening `>`.
                // Comments in the removed text (the closing tag's) are kept, before ` />`.
                let removed = Span::new(opening.span.end - 1, closing.span.end);
                let mut replacement = String::new();
                for comment in &cx.module.program.comments {
                    if comment.span.start >= removed.start && comment.span.end <= removed.end {
                        replacement.push(' ');
                        replacement.push_str(
                            &source[comment.span.start as usize..comment.span.end as usize],
                        );
                        // A line comment ends at its line: ` />` goes on the next.
                        if comment.is_line() {
                            replacement.push('\n');
                        }
                    }
                }
                replacement.push_str(" />");
                let edit = Edit::new(removed, replacement);
                cx.report(
                    opening.span,
                    "Empty components are self-closing.",
                    vec![Suggestion::new("Self-close the element", vec![edit])],
                );
            }
            None if !should => {
                // `<div />`: the `/`, and the whitespace before it, become `></div>`.
                let text = &source[opening.span.start as usize..opening.span.end as usize];
                let Some(before_slash) = text
                    .strip_suffix('>')
                    .map(str::trim_end)
                    .and_then(|rest| rest.strip_suffix('/'))
                    .map(str::trim_end)
                else {
                    return;
                };
                let start = opening.span.start + before_slash.len() as u32;
                let edit = Edit::new(Span::new(start, opening.span.end), format!("></{name}>"));
                cx.report(
                    opening.span,
                    "This element should not be self-closing.",
                    vec![Suggestion::new("Write a closing tag", vec![edit])],
                );
            }
            _ => {}
        }
    }
}

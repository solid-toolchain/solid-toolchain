//! `solid/self-closing-comp`: an element with no children written with a closing tag, or one
//! that should not self-close written self-closing (eslint-plugin-solid's rule of the same name,
//! with its options).
//!
//! "No children" is the compiler's: every child is ASCII whitespace that
//! `solid_plan::text::trim_jsx_text` (Babel's `trimWhitespace`, what the DOM, SSR and universal
//! transforms read) reduces to nothing, which is whitespace spanning lines (`<div>\n  </div>`),
//! not a space on one line (`<div> </div>` keeps a text node). Not other Unicode whitespace,
//! which the trim drops too: SSR still reads it as an `<option>`'s value. The element then
//! compiles the same either way, so the fix changes nothing but the spelling: such children
//! are none to the compiler in every mode, beside a spread's `children` or a content property
//! (`children`, `innerHTML`, `textContent`, `innerText`) too (`solid_plan`'s
//! `has_jsx_children`: `<div innerHTML={x}>\n</div>` is `<div innerHTML={x} />`).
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

use crate::{Check, CheckCx, FixOutput, Visits};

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

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&SelfClosingComp::DEFAULT, crate::Presets::all(1))
        .with_options(&["component", "html"]);

impl Check for SelfClosingComp {
    /// Self-closing an element without children, or writing its closing tag, compiles to the
    /// same template and props (the fix-offer gate, #232 part A).
    fn fix_output(&self) -> FixOutput {
        FixOutput::Same
    }

    fn rule(&self) -> &'static str {
        "solid/self-closing-comp"
    }

    fn options(&self) -> String {
        format!("component: {:?}, html: {:?}", self.component, self.html)
    }

    fn description(&self) -> &'static str {
        "An element with no children written with a closing tag (or, by the options, one that should not self-close written self-closing)"
    }

    /// The element's syntax alone: its tag, its children's text and comments.
    fn marker_blind(&self) -> bool {
        true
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
        let source = cx.source();
        let name = cx.text(&opening.name);
        let should = self.should_self_close(&opening.name, name);
        match &element.closing_element {
            Some(closing) if should => {
                // `<div ...></div>` and anything between: ` />` from the opening `>`.
                // Comments in the removed text (the closing tag's) are kept, before ` />`.
                let removed = Span::new(opening.span.end - 1, closing.span.end);
                let mut replacement = String::new();
                for comment in cx.module.comments_in(removed) {
                    solid_kernel::work::tick();
                    let end = comment.span.end as usize;
                    replacement.push(' ');
                    replacement.push_str(&source[comment.span.start as usize..end]);
                    // A line comment ends at its line: ` />` goes on the next, after the
                    // file's own line break.
                    if comment.is_line() {
                        replacement.push_str(if source[end..].starts_with("\r\n") {
                            "\r\n"
                        } else {
                            "\n"
                        });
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
                // `<div />`: the `/`, and the whitespace before it, go; the `>` becomes
                // `></div>`. Comments between the `/` and the `>` stay where they are (the `/`
                // is found before them: `<div / /* c */ >`, whose comment ends with one).
                let comments = &cx.module.program.comments;
                let gt = opening.span.end - 1;
                let slash = skip_comments_back(source, comments, gt);
                if !source[..slash as usize].ends_with('/') {
                    return;
                }
                let slash = slash - 1;
                let mut start = source[..slash as usize].trim_end().len() as u32;
                // After a line comment, its line break stays (only the `/` goes): `></div>`
                // must not land in the comment. The comment's span takes its trailing
                // whitespace, which the trimmed text does not: `// c ⏎/>` ends inside it.
                if solid_syntax::comments::ending_at(comments, start).is_some_and(|c| c.is_line()) {
                    start = slash;
                }
                let edits = if source[slash as usize + 1..gt as usize].trim().is_empty() {
                    vec![Edit::new(
                        Span::new(start, opening.span.end),
                        format!("></{name}>"),
                    )]
                } else {
                    vec![
                        Edit::new(Span::new(start, slash + 1), String::new()),
                        Edit::new(Span::new(gt, opening.span.end), format!("></{name}>")),
                    ]
                };
                cx.report(
                    opening.span,
                    "This element should not be self-closing.",
                    vec![Suggestion::new("Write a closing tag", edits)],
                );
            }
            _ => {}
        }
    }
}

/// The offset before `at` without the whitespace and comments that end the text before it.
fn skip_comments_back(source: &str, comments: &[oxc_ast::Comment], mut at: u32) -> u32 {
    loop {
        solid_kernel::work::tick();
        let end = source[..at as usize].trim_end().len() as u32;
        match solid_syntax::comments::ending_at(comments, end) {
            Some(comment) => at = comment.span.start,
            None => return end,
        }
    }
}

//! Whether the build's `staticMarker` and `builtIns` are the analysis's (W4, #202): the facts
//! read the analysis options' own (`AnalysisOptions::static_marker`, `built_ins`), and a host
//! attests them only where it knows the build compiles with them
//! (`RenderConfig::static_marker`, `RenderConfig::built_ins`: a compile's own options, a
//! project's `solid-check.json`, a Vite config read whole). Research 2.10: a premise comes from
//! an attested value, never from the compiler's default standing in for one.
//!
//! Where one is not attested, a module it may change is not checked ([`Unattested`]):
//!
//! - **The static marker** is a free string the compiler compares with the first comment of a
//!   run right before a JSX expression (`Module::is_marked`), so any comment there may be it.
//!   The JSX facts record whether a comment, whatever its text, sits where the analysis reads a
//!   marker (`JsxFacts::may_be_marked`); a module with none means the same under every marker.
//!   A rule that reads nothing a marker decides ([`crate::Check::marker_blind`]: syntax alone)
//!   still runs there.
//! - **The built-ins** apply to an unbound component tag (the compiler's `builtIns` rule: the
//!   name is one of them and no binding in scope has it, `solid_semantic::shadowing`). A module
//!   whose every component tag resolves to a binding (or is a native element) means the same
//!   under every list. A member tag counts by its object. No rule runs there.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::Span;
use solid_semantic::{AnalysisOptions, Facts};
use solid_syntax::Module;

/// What an unattested static marker or built-in leaves unchecked in a module.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Unattested {
    #[default]
    /// Both attested, or neither may change the module: every rule runs.
    No,
    /// A comment may be the marker: only the rules that read nothing it decides run. The
    /// span is the first such comment (`JsxFacts::marker_comment`), which a host names.
    Marker(Span),
    /// An unbound tag may or may not be a built-in: no rule runs.
    BuiltIns,
}

/// What the build's static marker or built-ins, where `options.host.render` does not attest them
/// to be the analysis's, may change in `module`.
pub(crate) fn unattested(
    module: &Module<'_>,
    facts: &Facts,
    options: &AnalysisOptions<'_>,
) -> Unattested {
    let render = options.host.render;
    let built_ins = render.built_ins.known().map(Vec::as_slice) != Some(options.built_ins);
    if built_ins {
        let mut scan = Scan {
            scoping: &facts.scoping,
            unbound: false,
        };
        scan.visit_program(&module.program);
        if scan.unbound {
            return Unattested::BuiltIns;
        }
    }
    let marker = render.static_marker.known().map(String::as_str) != Some(options.static_marker);
    if marker && let Some(comment) = facts.jsx().marker_comment() {
        return Unattested::Marker(comment);
    }
    Unattested::No
}

/// Finds an unbound component tag.
struct Scan<'s> {
    scoping: &'s Scoping,
    unbound: bool,
}

impl Scan<'_> {
    fn unresolved(&self, identifier: &IdentifierReference<'_>) -> bool {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            .is_none()
    }
}

impl<'a> Visit<'a> for Scan<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        if self.unbound {
            return;
        }
        let mut name = None;
        match &element.name {
            JSXElementName::IdentifierReference(identifier) => name = Some(&**identifier),
            JSXElementName::MemberExpression(member) => {
                let mut object = &member.object;
                loop {
                    match object {
                        JSXMemberExpressionObject::IdentifierReference(identifier) => {
                            name = Some(&**identifier);
                            break;
                        }
                        JSXMemberExpressionObject::MemberExpression(inner) => {
                            object = &inner.object;
                        }
                        JSXMemberExpressionObject::ThisExpression(_) => break,
                    }
                }
            }
            JSXElementName::Identifier(_)
            | JSXElementName::NamespacedName(_)
            | JSXElementName::ThisExpression(_) => {}
        }
        if name.is_some_and(|name| self.unresolved(name)) {
            self.unbound = true;
            return;
        }
        walk::walk_jsx_opening_element(self, element);
    }
}

/// Longest excerpt of a comment [`marker_excerpt`] gives, in characters.
const EXCERPT: usize = 60;

/// The comment at `span` in `text` as a host names it (W4): its source, whitespace runs folded
/// to one space, cut to [`EXCERPT`] characters with `…`; `None` when `span` does not hold a
/// comment of `text` (out of range, or a front end's text it is not in).
pub fn marker_excerpt(text: &str, span: Span) -> Option<String> {
    let raw = text.get(span.start as usize..span.end as usize)?;
    if !(raw.starts_with("//") || raw.starts_with("/*")) {
        return None;
    }
    let folded = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(match folded.char_indices().nth(EXCERPT) {
        Some((cut, _)) => format!("{}…", folded[..cut].trim_end()),
        None => folded,
    })
}

/// What a host says of a module the marker left to the rules that read syntax alone: why, and
/// how to attest it. `excerpt` is [`marker_excerpt`]'s.
pub fn marker_reason(excerpt: &str) -> String {
    format!(
        "only the rules that read syntax alone ran: `{excerpt}` sits where Solid reads a static marker, so the module means what the build's `staticMarker` says, which nothing attests (state it as \"staticMarker\" in solid-check.json, or let a Vite config solid-check reads whole pass it: see the README, \"Attest your build\")"
    )
}

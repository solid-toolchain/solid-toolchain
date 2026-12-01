//! Which nodes of a module the author wrote, for a module a front end built from another
//! language (TSRX): the side table the tools read so they never report on, or edit, code the
//! front end generated. A TSX/JSX/JS/TS module is authored throughout ([`Origin::authored`]).
//!
//! **The convention.** Every span of a front end's module is in the *original* file. A node the
//! front end generated has either an empty span (cleared to `(0, 0)`: no position at all) or a
//! non-empty span it borrowed from the authored construct it stands for, so a source map anchors
//! it there (a TSRX `<Match>` spans its `@case` block, a code block's `return` the `@{ ... }`).
//! Empty spans need no table; the borrowed ones are what [`Origin`] lists, by span and node
//! type, so a node is generated when its span is empty or `(span, type)` is listed. The table is
//! small (a handful of entries per control-flow construct) and built only when a tool asks for
//! it: the compile never does.
//!
//! An authored node whose text the front end interleaved with generated text (a TSRX function
//! whose body is a `@{ ... }` code block: the `@` is not in the projection) has no contiguous
//! authored span either, and gets `(0, 0)` like a generated one; a tool cannot point at it, which
//! is the safe answer for a node the tools cannot fix in its own language.

use oxc_ast::{AstKind, AstType};
use oxc_span::{GetSpan, Span};

/// The generated nodes of a module that carry a non-empty (borrowed) span. Empty for an authored
/// module.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    /// `(span, type)` of each generated node with a non-empty span, sorted, without duplicates.
    generated: Vec<(Span, AstType)>,
    /// The spans of `generated` that no authored node of the module also has, sorted.
    generated_only: Vec<Span>,
}

impl Origin {
    /// A module the author wrote throughout (every TSX/JSX/JS/TS module).
    pub fn authored() -> Self {
        Self::default()
    }

    /// The table of a front end's module: each generated node with a non-empty span (in any
    /// order, repeats allowed), and the spans of every authored node (to tell which borrowed
    /// spans an authored node shares).
    pub fn new(
        generated: impl IntoIterator<Item = (Span, AstType)>,
        authored_spans: impl Fn(Span) -> bool,
    ) -> Self {
        let mut generated = generated
            .into_iter()
            .filter(|(span, _)| !span.is_empty())
            .collect::<Vec<_>>();
        generated.sort_unstable_by_key(|(span, ty)| (span.start, span.end, *ty as u8));
        generated.dedup();
        let mut generated_only = generated
            .iter()
            .map(|(span, _)| *span)
            .filter(|span| !authored_spans(*span))
            .collect::<Vec<_>>();
        generated_only.dedup();
        Self {
            generated,
            generated_only,
        }
    }

    /// Whether every node is authored (a TSX/JSX/JS/TS module, or a front end's module that
    /// borrowed no span).
    pub fn is_authored(&self) -> bool {
        self.generated.is_empty()
    }

    /// Whether the front end generated the node `kind` (or it has no position, see the module
    /// documentation). For an authored module, only a node with an empty span.
    pub fn is_generated(&self, kind: AstKind<'_>) -> bool {
        let span = kind.span();
        span.is_empty()
            || self
                .generated
                .binary_search_by_key(&(span.start, span.end, kind.ty() as u8), |(s, ty)| {
                    (s.start, s.end, *ty as u8)
                })
                .is_ok()
    }

    /// Whether `span` points at generated code only: it is empty, or it is the borrowed span of a
    /// generated node that no authored node shares. What the tools filter a diagnostic's primary
    /// span by (a diagnostic carries a span, not a node).
    pub fn is_generated_span(&self, span: Span) -> bool {
        span.is_empty()
            || self
                .generated_only
                .binary_search_by_key(&(span.start, span.end), |s| (s.start, s.end))
                .is_ok()
    }

    /// The spans only generated nodes carry (no authored node shares them), sorted: what
    /// [`Origin::is_generated_span`] reads besides emptiness, and all a tool that keeps no tree
    /// (the project store) needs to keep of the table.
    pub fn generated_only(&self) -> &[Span] {
        &self.generated_only
    }

    /// The generated nodes with a non-empty span, sorted by span.
    pub fn generated(&self) -> &[(Span, AstType)] {
        &self.generated
    }
}

#[cfg(test)]
mod tests {
    use oxc_allocator::Allocator;
    use oxc_ast::ast::{Expression, Statement};
    use oxc_parser::Parser;
    use oxc_span::SourceType;

    use super::*;

    #[test]
    fn empty_spans_are_generated_and_listed_spans_by_type() {
        let allocator = Allocator::default();
        let program = Parser::new(&allocator, "abc;  defgh;", SourceType::tsx())
            .parse()
            .program;
        let references = program
            .body
            .iter()
            .map(|statement| match statement {
                Statement::ExpressionStatement(statement) => match &statement.expression {
                    Expression::Identifier(reference) => &**reference,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            })
            .collect::<Vec<_>>();
        let (abc, defgh) = (references[0].span, references[1].span);
        let origin = Origin::new(
            [
                (defgh, AstType::JSXElement),
                (defgh, AstType::JSXElement),
                (Span::default(), AstType::IdentifierReference),
            ],
            |span| span == abc,
        );
        assert_eq!(origin.generated(), &[(defgh, AstType::JSXElement)]);
        assert!(!origin.is_generated(AstKind::IdentifierReference(references[1])));
        assert!(origin.is_generated_span(defgh));
        assert!(origin.is_generated_span(Span::new(7, 7)));
        assert!(!origin.is_generated_span(abc));

        let listed = Origin::new([(abc, AstType::IdentifierReference)], |_| false);
        assert!(listed.is_generated(AstKind::IdentifierReference(references[0])));
        let shared = Origin::new([(defgh, AstType::JSXElement)], |span| span == defgh);
        assert!(
            !shared.is_generated_span(defgh),
            "an authored node has the span too"
        );
        assert!(Origin::authored().is_authored());
        assert!(!Origin::authored().is_generated_span(defgh));
    }
}

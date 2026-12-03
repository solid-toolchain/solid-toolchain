//! The origin side table of a lowered module ([`solid_syntax::origin::Origin`]): which nodes
//! the lowering generated, recorded only when a tool asks ([`crate::lower_module_with_origin`]).
//!
//! A node is authored when the scaffold parse of the authored text holds a node of its type at
//! its span: the lowering clones authored leaves out of that parse (rebased to the `.tsrx`
//! span) and builds everything else. So the recorder walks the scaffold once, right after its
//! parse and before any replacement, and keeps `(authored span, type)` of each node (the span
//! the rebasing gives it: [`LeafMap::authored_span`]); the lowered tree's nodes with a
//! non-empty span missing from that set are the generated ones that borrowed an authored span,
//! except identifiers whose span reads exactly their name (authored names the lowering rebuilt).

use std::collections::HashSet;

use oxc_ast::{AstKind, AstType, ast::Program};
use oxc_ast_visit::Visit;
use oxc_span::{GetSpan, Span};
use solid_syntax::origin::Origin;

use crate::leaf::LeafMap;

/// `(start, end, type)` of every node of the scaffold parse with a contiguous authored span.
pub(crate) struct AuthoredNodes(HashSet<(u32, u32, AstType)>);

impl AuthoredNodes {
    /// The nodes of the scaffold `program` (projected spans, before rebasing) at their authored
    /// spans.
    pub(crate) fn of_scaffold(program: &Program<'_>, map: &LeafMap) -> Self {
        struct Collect<'m> {
            map: &'m LeafMap,
            nodes: HashSet<(u32, u32, AstType)>,
        }
        impl<'a> Visit<'a> for Collect<'_> {
            fn enter_node(&mut self, kind: AstKind<'a>) {
                solid_kernel::work::tick();
                let span = kind.span();
                if span.is_empty() {
                    return;
                }
                if let Some(authored) = self.map.authored_span(span)
                    && authored.start < authored.end
                {
                    self.nodes.insert((authored.start, authored.end, kind.ty()));
                }
            }
        }
        let mut collect = Collect {
            map,
            nodes: HashSet::new(),
        };
        collect.visit_program(program);
        Self(collect.nodes)
    }

    /// The origin table of the lowered `program` (generated spans already cleared).
    pub(crate) fn origin(&self, program: &Program<'_>) -> Origin {
        struct Split<'s> {
            source: &'s str,
            authored: &'s HashSet<(u32, u32, AstType)>,
            authored_spans: HashSet<(u32, u32)>,
            generated: Vec<(Span, AstType)>,
        }
        impl<'a> Visit<'a> for Split<'_> {
            fn enter_node(&mut self, kind: AstKind<'a>) {
                solid_kernel::work::tick();
                let span = kind.span();
                if span.is_empty() {
                    return;
                }
                if self.authored.contains(&(span.start, span.end, kind.ty()))
                    || reads_its_name(&kind, self.source, span)
                {
                    self.authored_spans.insert((span.start, span.end));
                } else {
                    self.generated.push((span, kind.ty()));
                }
            }
        }
        let mut split = Split {
            source: program.source_text,
            authored: &self.0,
            authored_spans: HashSet::new(),
            generated: Vec::new(),
        };
        split.visit_program(program);
        let Split {
            authored_spans,
            generated,
            ..
        } = split;
        Origin::new(generated, |span| {
            authored_spans.contains(&(span.start, span.end))
        })
    }
}

/// Whether `kind` is an identifier whose span reads exactly its name: an authored name the
/// lowering rebuilt instead of cloning (the `i` of `@for (... ; index i)`, a `@catch` binding),
/// which the scaffold parse does not hold because the projection rewrote the TSRX syntax around
/// it.
fn reads_its_name(kind: &AstKind<'_>, source: &str, span: Span) -> bool {
    let name = match kind {
        AstKind::BindingIdentifier(node) => node.name.as_str(),
        AstKind::IdentifierReference(node) => node.name.as_str(),
        AstKind::IdentifierName(node) => node.name.as_str(),
        AstKind::JSXIdentifier(node) => node.name.as_str(),
        _ => return false,
    };
    source.get(span.start as usize..span.end as usize) == Some(name)
}

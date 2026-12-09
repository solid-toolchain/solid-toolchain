//! Load ordinary JavaScript, TypeScript, and JSX leaves from the parser's
//! legal-TSX scaffold without deserializing `FlatTape`.

use std::collections::HashMap;

use oxc_allocator::{Allocator, CloneIn, TakeIn};
use oxc_ast::ast::{BindingPattern, Expression, Program, Statement};
use oxc_ast_visit::{Visit, VisitMut, walk, walk_mut};
use oxc_span::{GetSpan, SourceType, Span};
use tsrx_syntax::{ControlContext, ProjectionSegment, project_for_parser, scan_for_parser};

use crate::FrontendError;
use crate::semantic::AuthoredSpan;

/// An Oxc program containing parser scaffolds plus all authored standard-
/// language leaves. The scaffold is temporary; direct semantic lowering
/// replaces it before the shared JSX transforms run.
pub struct LeafProgram<'a> {
    pub program: Program<'a>,
    pub map: LeafMap,
    parenthesized: HashMap<AuthoredSpan, AuthoredSpan>,
    marker_prefix: String,
    control_contexts: Vec<ControlContext>,
}

impl<'a> LeafProgram<'a> {
    pub fn parse(allocator: &'a Allocator, source: &str) -> Result<Self, FrontendError> {
        let overlay = scan_for_parser(source)
            .map_err(|error| FrontendError::new(format!("TSRX scan failed: {error:?}")))?;
        let control_contexts = overlay
            .view()
            .nodes
            .iter()
            .map(|node| node.context)
            .collect();
        let projection = project_for_parser(source, &overlay)
            .map_err(|error| FrontendError::new(format!("TSRX projection failed: {error:?}")))?;
        let marker_prefix = projection
            .parser_marker_prefix()
            .ok_or_else(|| FrontendError::new("TSRX parser projection has no marker prefix"))?
            .to_string();
        let projected = allocator.alloc_str(projection.source());
        let parsed = oxc_parser::Parser::new(allocator, projected, SourceType::tsx())
            .with_options(oxc_parser::ParseOptions {
                preserve_parens: true,
                ..oxc_parser::ParseOptions::default()
            })
            .parse();
        // Oxc reports TS 18007 for parenthesized sequences in JSX containers, which the
        // compiler accepts; every other diagnostic is a real error.
        if let Some(error) = parsed.diagnostics.iter().find_map(|diagnostic| {
            let message = diagnostic.to_string();
            (!message.contains("JSX expressions may not use the comma operator")).then_some(message)
        }) {
            return Err(FrontendError::new(error));
        }
        if let Some((_, error)) = solid_syntax::early_errors::early_error(&parsed.program) {
            return Err(FrontendError::new(error));
        }
        let map = LeafMap::new(projection.view().segments, projected);
        let mut program = parsed.program;
        let mut parentheses = ParenthesesNormalizer {
            allocator,
            map: &map,
            authored: HashMap::new(),
        };
        parentheses.visit_program(&mut program);
        let parenthesized = parentheses.authored;
        Ok(Self {
            program,
            map,
            parenthesized,
            marker_prefix,
            control_contexts,
        })
    }

    pub fn control_contexts(&self) -> &[ControlContext] {
        &self.control_contexts
    }

    pub fn wrapper_name(&self, index: usize) -> String {
        format!("{}W{index}_", self.marker_prefix)
    }

    pub fn marker_prefix(&self) -> &str {
        &self.marker_prefix
    }

    pub fn rebase(&mut self) {
        SpanRebaser { map: &self.map }.visit_program(&mut self.program);
    }

    pub fn parenthesized_starts(&self) -> HashMap<u32, u32> {
        self.parenthesized
            .iter()
            .map(|(outer, inner)| (outer.start, inner.start))
            .collect()
    }

    pub fn finish(mut self, authored_source: &'a str) -> Program<'a> {
        // Comments are not visited by SpanRebaser. Keep only verbatim authored
        // comments, then rebase both their text and their attachment before
        // switching source_text. Scaffold offsets must never index authored UTF-8.
        let starts = self.parenthesized_starts();
        let map = &self.map;
        self.program.comments.retain_mut(|comment| {
            let Some(authored) = map.authored_span(comment.span) else {
                return false;
            };
            comment.span = Span::new(authored.start, authored.end);
            let attached = map
                .authored_endpoint(comment.attached_to, true)
                .unwrap_or(authored.end);
            comment.attached_to = starts.get(&attached).copied().unwrap_or(attached);
            true
        });
        self.program.source_text = authored_source;
        self.program
    }

    /// The lookup index over the program as it is now: one walk, then each
    /// lookup a hash probe. The borrow keeps the program unchanged while the
    /// index lives.
    pub fn index(&self) -> LeafIndex<'_, 'a> {
        LeafIndex::new(self)
    }

    /// [`LeafIndex::expression`] on a fresh index.
    #[cfg(test)]
    pub fn expression(
        &self,
        allocator: &'a Allocator,
        authored: AuthoredSpan,
    ) -> Option<Expression<'a>> {
        self.index().expression(allocator, authored)
    }

    /// [`LeafIndex::statement`] on a fresh index.
    #[cfg(test)]
    pub fn statement(
        &self,
        allocator: &'a Allocator,
        authored: AuthoredSpan,
    ) -> Option<Statement<'a>> {
        self.index().statement(allocator, authored)
    }
}

/// The program's expressions, binding patterns and statements by the
/// authored span a lookup names, built in one walk. Each key holds the first
/// node in the walk's (pre-)order, the node a walk searching for that key
/// alone stopped at: an expression matches by its authored extent, or, a
/// template root (a JSX element or fragment), by its authored start; the
/// earlier of the two wins.
pub struct LeafIndex<'p, 'a> {
    leaves: &'p LeafProgram<'a>,
    expressions_by_extent: HashMap<AuthoredSpan, (usize, *const Expression<'a>)>,
    jsx_by_start: HashMap<u32, (usize, *const Expression<'a>)>,
    binding_patterns: HashMap<AuthoredSpan, *const BindingPattern<'a>>,
    statements: HashMap<AuthoredSpan, *const Statement<'a>>,
}

// SAFETY (for every dereference below): each pointer was taken from a
// reference `oxc_ast_visit`'s walk handed out while walking
// `leaves.program`. The walk only passes references to the walked nodes'
// own fields (inherited enum variants are casts of the same memory), so each
// points into the program: into `leaves` or the arena it allocates in.
// `leaves` is borrowed immutably for `'p`, so for as long as the index lives
// the program cannot move or change, and every pointer stays valid.
impl<'p, 'a> LeafIndex<'p, 'a> {
    fn new(leaves: &'p LeafProgram<'a>) -> Self {
        let mut builder = LeafIndexBuilder {
            map: &leaves.map,
            order: 0,
            expressions_by_extent: HashMap::new(),
            jsx_by_start: HashMap::new(),
            binding_patterns: HashMap::new(),
            statements: HashMap::new(),
        };
        builder.visit_program(&leaves.program);
        Self {
            leaves,
            expressions_by_extent: builder.expressions_by_extent,
            jsx_by_start: builder.jsx_by_start,
            binding_patterns: builder.binding_patterns,
            statements: builder.statements,
        }
    }

    /// Clone the expression corresponding to `authored`, including authored
    /// parentheses removed before lowering.
    pub fn expression(
        &self,
        allocator: &'a Allocator,
        authored: AuthoredSpan,
    ) -> Option<Expression<'a>> {
        let target = self
            .leaves
            .parenthesized
            .get(&authored)
            .copied()
            .unwrap_or(authored);
        let found = match (
            self.expressions_by_extent.get(&target),
            self.jsx_by_start.get(&target.start),
        ) {
            (Some(&(exact, by_extent)), Some(&(root, by_start))) => {
                if exact <= root {
                    by_extent
                } else {
                    by_start
                }
            }
            (Some(&(_, found)), None) | (None, Some(&(_, found))) => found,
            (None, None) => return None,
        };
        // SAFETY: see the impl.
        let mut expression = unsafe { &*found }.clone_in(allocator);
        SpanRebaser {
            map: &self.leaves.map,
        }
        .visit_expression(&mut expression);
        Some(expression)
    }

    pub fn binding_pattern(
        &self,
        allocator: &'a Allocator,
        authored: AuthoredSpan,
    ) -> Option<BindingPattern<'a>> {
        let found = *self.binding_patterns.get(&authored)?;
        // SAFETY: see the impl.
        let mut pattern = unsafe { &*found }.clone_in(allocator);
        SpanRebaser {
            map: &self.leaves.map,
        }
        .visit_binding_pattern(&mut pattern);
        Some(pattern)
    }

    pub fn statement(
        &self,
        allocator: &'a Allocator,
        authored: AuthoredSpan,
    ) -> Option<Statement<'a>> {
        let found = *self.statements.get(&authored)?;
        // SAFETY: see the impl.
        let mut statement = unsafe { &*found }.clone_in(allocator);
        SpanRebaser {
            map: &self.leaves.map,
        }
        .visit_statement(&mut statement);
        Some(statement)
    }
}

/// The walk [`LeafIndex`] is built by: every expression, binding pattern and
/// statement, in the order the lookup walks visited them.
struct LeafIndexBuilder<'m, 'a> {
    map: &'m LeafMap,
    order: usize,
    expressions_by_extent: HashMap<AuthoredSpan, (usize, *const Expression<'a>)>,
    jsx_by_start: HashMap<u32, (usize, *const Expression<'a>)>,
    binding_patterns: HashMap<AuthoredSpan, *const BindingPattern<'a>>,
    statements: HashMap<AuthoredSpan, *const Statement<'a>>,
}

impl<'a> Visit<'a> for LeafIndexBuilder<'_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        let order = self.order;
        self.order += 1;
        let span = expression.span();
        if let Some(extent) = self.map.authored_extent(span) {
            self.expressions_by_extent
                .entry(extent)
                .or_insert((order, std::ptr::from_ref(expression)));
        }
        if matches!(
            expression,
            Expression::JSXElement(_) | Expression::JSXFragment(_)
        ) && let Some(start) = self.map.authored_endpoint(span.start, true)
        {
            self.jsx_by_start
                .entry(start)
                .or_insert((order, std::ptr::from_ref(expression)));
        }
        walk::walk_expression(self, expression);
    }

    fn visit_binding_pattern(&mut self, pattern: &BindingPattern<'a>) {
        if let Some(authored) = self.map.authored_span(pattern.span()) {
            self.binding_patterns
                .entry(authored)
                .or_insert(std::ptr::from_ref(pattern));
        }
        walk::walk_binding_pattern(self, pattern);
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if let Some(authored) = self.map.authored_extent(statement.span()) {
            self.statements
                .entry(authored)
                .or_insert(std::ptr::from_ref(statement));
        }
        walk::walk_statement(self, statement);
    }
}

#[derive(Clone, Copy)]
struct LeafSegment {
    projected: Span,
    authored_start: u32,
}

pub struct LeafMap {
    segments: Vec<LeafSegment>,
    synthetic_statement_ends: Vec<u32>,
}

impl LeafMap {
    fn new(segments: &[ProjectionSegment], projected: &str) -> Self {
        Self {
            // The parser inserts a separator before line-leading markup. Only
            // recognize an unmapped semicolon between contiguous authored bytes.
            synthetic_statement_ends: segments
                .windows(2)
                .filter_map(|pair| {
                    let left = &pair[0];
                    let right = &pair[1];
                    (left.original_start + left.projected.end - left.projected.start
                        == right.original_start
                        && projected
                            .get(left.projected.end as usize..right.projected.start as usize)
                            == Some(";")
                        && projected.as_bytes().get(right.projected.start as usize) == Some(&b'<'))
                    .then_some(right.projected.start)
                })
                .collect(),
            segments: segments
                .iter()
                .map(|segment| LeafSegment {
                    projected: Span::new(segment.projected.start, segment.projected.end),
                    authored_start: segment.original_start,
                })
                .collect(),
        }
    }

    pub fn authored_span(&self, projected: Span) -> Option<AuthoredSpan> {
        let projected = self.without_synthetic_terminator(projected);
        let mut index = self
            .segments
            .partition_point(|segment| segment.projected.start <= projected.start)
            .checked_sub(1)?;
        let first = self.segments.get(index)?;
        if projected.start < first.projected.start || projected.start > first.projected.end {
            return None;
        }
        let start = first.authored_start + projected.start - first.projected.start;
        let mut projected_cursor = projected.start;
        let mut authored_cursor = start;
        while projected_cursor < projected.end {
            let segment = self.segments.get(index)?;
            if projected_cursor < segment.projected.start
                || projected_cursor >= segment.projected.end
                || segment.authored_start + projected_cursor - segment.projected.start
                    != authored_cursor
            {
                return None;
            }
            let end = projected.end.min(segment.projected.end);
            authored_cursor += end - projected_cursor;
            projected_cursor = end;
            index += 1;
        }
        Some(AuthoredSpan {
            start,
            end: authored_cursor,
        })
    }

    pub fn authored_extent(&self, projected: Span) -> Option<AuthoredSpan> {
        let projected = self.without_synthetic_terminator(projected);
        let start = self.authored_endpoint(projected.start, true)?;
        let end = self.authored_endpoint(projected.end, false)?;
        (start <= end).then_some(AuthoredSpan { start, end })
    }

    fn without_synthetic_terminator(&self, span: Span) -> Span {
        if span.start < span.end
            && self
                .synthetic_statement_ends
                .binary_search(&span.end)
                .is_ok()
        {
            Span::new(span.start, span.end - 1)
        } else {
            span
        }
    }

    pub fn authored_start(&self, projected: Span) -> Option<u32> {
        self.authored_endpoint(projected.start, true)
    }

    pub fn authored_endpoint(&self, offset: u32, start: bool) -> Option<u32> {
        let index = if start {
            self.segments
                .partition_point(|segment| segment.projected.start <= offset)
        } else {
            self.segments
                .partition_point(|segment| segment.projected.start < offset)
        }
        .checked_sub(1)?;
        let segment = self.segments.get(index)?;
        if offset < segment.projected.start || offset > segment.projected.end {
            return None;
        }
        Some(segment.authored_start + offset - segment.projected.start)
    }
}

/// Keep authored parenthesis spans available for leaf lookup, then unwrap
/// expression nodes before scaffold and JSX lowering.
/// Only contiguous authored spans become aliases; synthetic scaffolds must not
/// acquire an authored expression identity from their surrounding parentheses.
struct ParenthesesNormalizer<'a, 'm> {
    allocator: &'a Allocator,
    map: &'m LeafMap,
    authored: HashMap<AuthoredSpan, AuthoredSpan>,
}

impl<'a> VisitMut<'a> for ParenthesesNormalizer<'a, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstType) {
        solid_kernel::work::tick();
    }

    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        walk_mut::walk_expression(self, expression);
        if let Expression::ParenthesizedExpression(parenthesized) = expression {
            if let (Some(outer), Some(inner)) = (
                self.map.authored_span(parenthesized.span),
                self.map.authored_span(parenthesized.expression.span()),
            ) {
                self.authored.insert(outer, inner);
            }
            *expression = parenthesized.expression.take_in(&self.allocator);
        }
    }
}

#[cfg(test)]
struct ExpressionFinder<'a, 'm> {
    allocator: &'a Allocator,
    map: &'m LeafMap,
    target: AuthoredSpan,
    found: Option<Expression<'a>>,
}

#[cfg(test)]
impl<'a> Visit<'a> for ExpressionFinder<'a, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if self.found.is_some() {
            return;
        }
        let span = expression.span();
        let exact = self.map.authored_extent(span) == Some(self.target);
        let template_root = matches!(
            expression,
            Expression::JSXElement(_) | Expression::JSXFragment(_)
        ) && self.map.authored_endpoint(span.start, true)
            == Some(self.target.start);
        if exact || template_root {
            let mut expression = expression.clone_in(self.allocator);
            SpanRebaser { map: self.map }.visit_expression(&mut expression);
            self.found = Some(expression);
            return;
        }
        walk::walk_expression(self, expression);
    }
}

#[cfg(test)]
struct BindingPatternFinder<'a, 'm> {
    allocator: &'a Allocator,
    map: &'m LeafMap,
    target: AuthoredSpan,
    found: Option<BindingPattern<'a>>,
}

#[cfg(test)]
impl<'a> Visit<'a> for BindingPatternFinder<'a, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_binding_pattern(&mut self, pattern: &BindingPattern<'a>) {
        if self.found.is_some() {
            return;
        }
        if self.map.authored_span(pattern.span()) == Some(self.target) {
            let mut pattern = pattern.clone_in(self.allocator);
            SpanRebaser { map: self.map }.visit_binding_pattern(&mut pattern);
            self.found = Some(pattern);
            return;
        }
        walk::walk_binding_pattern(self, pattern);
    }
}

#[cfg(test)]
struct StatementFinder<'a, 'm> {
    allocator: &'a Allocator,
    map: &'m LeafMap,
    target: AuthoredSpan,
    found: Option<Statement<'a>>,
}

#[cfg(test)]
impl<'a> Visit<'a> for StatementFinder<'a, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if self.found.is_some() {
            return;
        }
        if self.map.authored_extent(statement.span()) == Some(self.target) {
            let mut statement = statement.clone_in(self.allocator);
            SpanRebaser { map: self.map }.visit_statement(&mut statement);
            self.found = Some(statement);
            return;
        }
        walk::walk_statement(self, statement);
    }
}

struct SpanRebaser<'m> {
    map: &'m LeafMap,
}

impl<'a> VisitMut<'a> for SpanRebaser<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstType) {
        solid_kernel::work::tick();
    }

    fn visit_span(&mut self, span: &mut Span) {
        if span.is_unspanned() {
            return;
        }
        *span = self
            .map
            .authored_span(*span)
            .map_or(Span::default(), |authored| {
                Span::new(authored.start, authored.end)
            });
        walk_mut::walk_span(self, span);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lookups as first written: a walk of the whole program per lookup,
    /// stopping at the first match.
    fn reference_expression<'a>(
        leaves: &LeafProgram<'a>,
        allocator: &'a Allocator,
        authored: AuthoredSpan,
    ) -> Option<Expression<'a>> {
        let mut finder = ExpressionFinder {
            allocator,
            map: &leaves.map,
            target: leaves
                .parenthesized
                .get(&authored)
                .copied()
                .unwrap_or(authored),
            found: None,
        };
        finder.visit_program(&leaves.program);
        finder.found
    }

    fn reference_binding_pattern<'a>(
        leaves: &LeafProgram<'a>,
        allocator: &'a Allocator,
        authored: AuthoredSpan,
    ) -> Option<BindingPattern<'a>> {
        let mut finder = BindingPatternFinder {
            allocator,
            map: &leaves.map,
            target: authored,
            found: None,
        };
        finder.visit_program(&leaves.program);
        finder.found
    }

    fn reference_statement<'a>(
        leaves: &LeafProgram<'a>,
        allocator: &'a Allocator,
        authored: AuthoredSpan,
    ) -> Option<Statement<'a>> {
        let mut finder = StatementFinder {
            allocator,
            map: &leaves.map,
            target: authored,
            found: None,
        };
        finder.visit_program(&leaves.program);
        finder.found
    }

    /// Every authored span a lookup could name in `leaves`: each node's
    /// extent and exact span, a template root's start with other ends, and
    /// the parenthesized spans.
    fn candidate_spans(leaves: &LeafProgram<'_>) -> Vec<AuthoredSpan> {
        struct Spans<'m> {
            map: &'m LeafMap,
            spans: std::collections::BTreeSet<AuthoredSpan>,
        }
        impl<'a> Visit<'a> for Spans<'_> {
            fn enter_node(&mut self, kind: oxc_ast::AstKind<'a>) {
                let span = kind.span();
                self.spans.extend(self.map.authored_extent(span));
                self.spans.extend(self.map.authored_span(span));
                if let Some(start) = self.map.authored_endpoint(span.start, true) {
                    for end in [start, start + 1, start + 3] {
                        self.spans.insert(AuthoredSpan { start, end });
                    }
                }
            }
        }
        let mut spans = Spans {
            map: &leaves.map,
            spans: std::collections::BTreeSet::new(),
        };
        spans.visit_program(&leaves.program);
        for (outer, inner) in &leaves.parenthesized {
            spans.spans.extend([*outer, *inner]);
        }
        spans.spans.into_iter().collect()
    }

    /// A found node as its printed code and its spans.
    fn shown<T: GetSpan>(node: Option<T>, print: impl Fn(&T) -> String) -> Option<(Span, String)> {
        node.map(|node| (node.span(), print(&node)))
    }

    fn assert_index_matches_reference(source: &str) -> usize {
        let allocator = Allocator::default();
        let Ok(leaves) = LeafProgram::parse(&allocator, source) else {
            return 0;
        };
        assert_leaves_match_reference(&leaves, &allocator, source)
    }

    fn assert_leaves_match_reference<'a>(
        leaves: &LeafProgram<'a>,
        allocator: &'a Allocator,
        source: &str,
    ) -> usize {
        let index = leaves.index();
        let spans = candidate_spans(leaves);
        // Debug prints every field and span of the clone.
        let print_expression = |expression: &Expression<'_>| format!("{expression:?}");
        let print_statement = |statement: &Statement<'_>| format!("{statement:?}");
        let print_pattern = |pattern: &BindingPattern<'_>| format!("{pattern:?}");
        for &span in &spans {
            assert_eq!(
                shown(index.expression(allocator, span), print_expression),
                shown(
                    reference_expression(leaves, allocator, span),
                    print_expression
                ),
                "expression at {span:?} in {source:?}"
            );
            assert_eq!(
                shown(index.statement(allocator, span), print_statement),
                shown(
                    reference_statement(leaves, allocator, span),
                    print_statement
                ),
                "statement at {span:?} in {source:?}"
            );
            assert_eq!(
                shown(index.binding_pattern(allocator, span), print_pattern),
                shown(
                    reference_binding_pattern(leaves, allocator, span),
                    print_pattern
                ),
                "binding pattern at {span:?} in {source:?}"
            );
        }
        spans.len()
    }

    /// Two nodes under one key: the index keeps the first in the walk, as the
    /// walk per lookup did. No tracked input has such a pair, so the program
    /// gets a renamed copy of its statement with every span kept.
    #[test]
    fn a_key_shared_by_two_nodes_finds_the_first() {
        struct Rename;
        impl<'a> VisitMut<'a> for Rename {
            fn visit_identifier_reference(
                &mut self,
                it: &mut oxc_ast::ast::IdentifierReference<'a>,
            ) {
                it.name = "renamed".into();
            }
            fn visit_binding_identifier(&mut self, it: &mut oxc_ast::ast::BindingIdentifier<'a>) {
                it.name = "renamed".into();
            }
        }
        let allocator = Allocator::default();
        let source = "const local = props;";
        let mut leaves = LeafProgram::parse(&allocator, source).expect("parses");
        let mut copy = leaves.program.body[0].clone_in(&allocator);
        Rename.visit_statement(&mut copy);
        leaves.program.body.push(copy);
        let index = leaves.index();
        let statement = AuthoredSpan { start: 0, end: 20 };
        let pattern = AuthoredSpan { start: 6, end: 11 };
        let init = AuthoredSpan { start: 14, end: 19 };
        let print = |node: &dyn std::fmt::Debug| format!("{node:?}");
        let statement = index.statement(&allocator, statement).expect("statement");
        assert!(print(&statement).contains("\"local\""), "{statement:?}");
        let pattern = index.binding_pattern(&allocator, pattern).expect("pattern");
        assert!(print(&pattern).contains("\"local\""), "{pattern:?}");
        let init = index.expression(&allocator, init).expect("expression");
        assert!(print(&init).contains("\"props\""), "{init:?}");
        drop(index);
        assert!(assert_leaves_match_reference(&leaves, &allocator, source) > 0);
    }

    #[test]
    fn the_index_finds_what_a_walk_per_lookup_found() {
        for source in [
            "export function F(items, ready) @{ @if ((ready && items)) { <div>{((ready ? 1 : 2) + 3) * 4}</div> } @for(const item of items; key((item.id))) { <div/> } }",
            "export function View({ ready, value }: Props) @{ const local = 1; @if (ready) { <section><p>{value + local}</p></section> } }",
            "export function F() @{ const a = () => 1\n<div>{a()}</div> }",
            "export function F(p) @{ <><b>{p.a}</b>{(<i/>)}</>\n@switch (p.k) { @case 1: { <u/> } @default: { <s/> } } }",
            "export function F(rows) @{ @for (const { id, label } of rows) { <li id={id}>{label}</li> } @empty { <p/> } }",
            // A template root that starts an expression: the expression (earlier in the walk)
            // and the root share the start, so a lookup of the expression's extent has both.
            "export function F(p) @{ const v = <a/> || p.x; @if (<b/> && p.y) { <div>{<i/> ?? v}</div> } }",
            // Nodes sharing an extent (a chain and its member, an `@if` test that is one): the
            // first in the walk is the one found.
            "export function F(p) @{ @if (p?.a) { <div>{p?.b?.c}</div> } @for (const item of p?.l; key (item?.id)) { <i/> } }",
        ] {
            assert!(assert_index_matches_reference(source) > 0, "{source}");
        }
    }

    /// The repository's tracked `.tsrx` inputs.
    #[test]
    fn the_index_finds_what_a_walk_per_lookup_found_in_every_tsrx_input() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut stack = vec![
            root.join("crates"),
            root.join("packages"),
            root.join("conformance"),
        ];
        let (mut files, mut spans) = (0, 0);
        while let Some(directory) = stack.pop() {
            for entry in std::fs::read_dir(&directory)
                .into_iter()
                .flatten()
                .flatten()
            {
                let path = entry.path();
                let name = entry.file_name();
                if path.is_dir() {
                    if name != "node_modules" && name != "target" && name != ".cache" {
                        stack.push(path);
                    }
                } else if path
                    .extension()
                    .is_some_and(|extension| extension == "tsrx")
                {
                    let source = std::fs::read_to_string(&path).expect("UTF-8 .tsrx");
                    let checked = assert_index_matches_reference(&source);
                    files += usize::from(checked > 0);
                    spans += checked;
                }
            }
        }
        assert!(files >= 50 && spans > 1000, "{files} files, {spans} spans");
    }

    #[test]
    fn finished_comments_have_authored_provenance() {
        let source = "/*! license 🚀 */ export function F(items) @{ const local = /* @__PURE__ */ factory(); @for(const item of items; key(/* key 🚀 */ item.id)) { <div>{local}</div> } }";
        let allocator = Allocator::default();
        let leaves = LeafProgram::parse(&allocator, source).unwrap();
        let expected = leaves
            .program
            .comments
            .iter()
            .filter_map(|comment| {
                leaves
                    .map
                    .authored_span(comment.span)
                    .map(|span| Span::new(span.start, span.end))
            })
            .collect::<Vec<_>>();
        assert_eq!(expected.len(), 3);
        assert!(
            leaves.program.comments[0].is_leading(),
            "{:?}",
            leaves.program.comments[0]
        );
        let program = leaves.finish(source);
        assert_eq!(
            program
                .comments
                .iter()
                .map(|comment| comment.span)
                .collect::<Vec<_>>(),
            expected
        );
        for comment in &program.comments {
            assert!(comment.span.source_text(source).starts_with("/*"));
            assert!(source.is_char_boundary(comment.attached_to as usize));
        }
    }

    #[test]
    fn loads_parenthesized_key_with_authored_inner_span() {
        for key in [
            "(item.id)",
            "(((item.id)))",
            "( /* before */ (item.id) /* after */ )",
        ] {
            let source = format!(
                "export function F(items) @{{ @for(const item of items; key{key}) {{ <div/> }} }}"
            );
            let allocator = Allocator::default();
            let leaves = LeafProgram::parse(&allocator, &source).expect("parser scaffold");
            let start = source.find(key).unwrap() as u32;
            let expression = leaves
                .expression(
                    &allocator,
                    AuthoredSpan {
                        start,
                        end: start + key.len() as u32,
                    },
                )
                .expect("parenthesized authored key");
            assert!(matches!(expression, Expression::StaticMemberExpression(_)));
            let inner = source.find("item.id").unwrap() as u32;
            assert_eq!(expression.span(), Span::new(inner, inner + 7));
        }
    }

    #[test]
    fn normalizes_parentheses_before_scaffold_lowering() {
        let source = "export function F(items, ready) @{ @if ((ready && items)) { <div>{((ready ? 1 : 2) + 3) * 4}</div> } @for(const item of items; key((item.id))) { <div/> } }";
        let allocator = Allocator::default();
        let leaves = LeafProgram::parse(&allocator, source).unwrap();
        let baseline =
            oxc_parser::Parser::new(&allocator, leaves.program.source_text, SourceType::tsx())
                .with_options(oxc_parser::ParseOptions {
                    preserve_parens: false,
                    ..oxc_parser::ParseOptions::default()
                })
                .parse();
        assert!(baseline.diagnostics.is_empty());
        // Includes scaffold parentheses and precedence-sensitive expressions.
        assert_eq!(
            oxc_codegen::Codegen::new().build(&leaves.program).code,
            oxc_codegen::Codegen::new().build(&baseline.program).code,
        );
        struct NoParentheses;
        impl<'a> Visit<'a> for NoParentheses {
            fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
                solid_kernel::work::tick();
            }

            fn visit_expression(&mut self, expression: &Expression<'a>) {
                assert!(!matches!(
                    expression,
                    Expression::ParenthesizedExpression(_)
                ));
                walk::walk_expression(self, expression);
            }
        }
        NoParentheses.visit_program(&leaves.program);
    }

    #[test]
    fn does_not_alias_parentheses_across_synthetic_segments() {
        let allocator = Allocator::default();
        let mut parsed = oxc_parser::Parser::new(&allocator, "(value)", SourceType::tsx())
            .with_options(oxc_parser::ParseOptions {
                preserve_parens: true,
                ..oxc_parser::ParseOptions::default()
            })
            .parse();
        let map = LeafMap {
            segments: vec![LeafSegment {
                projected: Span::new(1, 6),
                authored_start: 10,
            }],
            synthetic_statement_ends: Vec::new(),
        };
        let mut normalizer = ParenthesesNormalizer {
            allocator: &allocator,
            map: &map,
            authored: HashMap::new(),
        };
        normalizer.visit_program(&mut parsed.program);
        assert!(normalizer.authored.is_empty());
        assert_eq!(
            oxc_codegen::Codegen::new()
                .build(&parsed.program)
                .code
                .trim(),
            "value;"
        );
    }

    #[test]
    fn loads_authored_expressions_from_parser_scaffolds() {
        let source = "export function View({ ready, value }: Props) @{ const local = 1; @if (ready) { <section><p>{value + local}</p></section> } }";
        let allocator = Allocator::default();
        let leaves = LeafProgram::parse(&allocator, source).expect("parser scaffold");
        for (authored, start) in [
            ("ready", source.find("@if (ready)").expect("condition") + 5),
            (
                "value + local",
                source.find("value + local").expect("child expression"),
            ),
        ] {
            let start = start as u32;
            let span = AuthoredSpan {
                start,
                end: start + authored.len() as u32,
            };
            assert!(
                leaves.expression(&allocator, span).is_some(),
                "missing {authored}"
            );
        }
    }

    #[test]
    fn does_not_map_unrelated_generated_semicolons() {
        for (projected, next_authored_start) in [("a;<b/>", 3), ("a;b", 1)] {
            let segments = [
                ProjectionSegment {
                    projected: tsrx_syntax::ByteSpan { start: 0, end: 1 },
                    original_start: 0,
                    fixable: true,
                },
                ProjectionSegment {
                    projected: tsrx_syntax::ByteSpan {
                        start: 2,
                        end: projected.len() as u32,
                    },
                    original_start: next_authored_start,
                    fixable: true,
                },
            ];
            let map = LeafMap::new(&segments, projected);
            let statement = Span::new(0, 2);
            assert!(map.authored_span(statement).is_none(), "{projected}");
            assert!(map.authored_extent(statement).is_none(), "{projected}");
        }
    }

    #[test]
    fn loads_only_the_complete_statement_at_a_synthetic_boundary() {
        for suffix in ["\n", " // café 🚀\r\n", " /* comment */\n"] {
            let source =
                format!("export function F() @{{ const a = () => 1{suffix}<div>{{a()}}</div> }}");
            let allocator = Allocator::default();
            let leaves = LeafProgram::parse(&allocator, &source).expect("parser scaffold");
            let start = source.find("const a").unwrap() as u32;
            let end = source.find("<div>").unwrap() as u32;
            let statement = leaves
                .statement(&allocator, AuthoredSpan { start, end })
                .expect("statement ending at synthetic separator");
            assert_eq!(statement.span(), Span::new(start, end));
            assert!(
                leaves
                    .statement(
                        &allocator,
                        AuthoredSpan {
                            start,
                            end: end - 1
                        }
                    )
                    .is_none()
            );
            assert!(
                leaves
                    .statement(
                        &allocator,
                        AuthoredSpan {
                            start: start + 1,
                            end
                        }
                    )
                    .is_none()
            );
        }
    }

    #[test]
    fn authored_semicolons_keep_their_original_extent() {
        let source = "export function F() @{ const a = () => 1;\n<div>{a()}</div> }";
        let allocator = Allocator::default();
        let leaves = LeafProgram::parse(&allocator, source).expect("parser scaffold");
        let start = source.find("const a").unwrap() as u32;
        let end = source.find(';').unwrap() as u32 + 1;
        let statement = leaves
            .statement(&allocator, AuthoredSpan { start, end })
            .unwrap();
        assert_eq!(statement.span(), Span::new(start, end));
        assert!(
            leaves
                .statement(
                    &allocator,
                    AuthoredSpan {
                        start,
                        end: end - 1
                    }
                )
                .is_none()
        );
    }
}

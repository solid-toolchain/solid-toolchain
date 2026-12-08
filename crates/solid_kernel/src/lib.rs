//! Documents, spans, diagnostics and printing: the vocabulary every other crate shares. It knows
//! nothing about Solid.

pub mod hash;
pub mod location;
pub mod names;
pub mod stack;
pub mod work;

pub use names::{HelperRenames, Import, Imports, Names, helper, helper_local};
pub use oxc_span::{SourceType, Span};

/// One source file.
pub struct Document<'s> {
    pub source: &'s str,
    /// The name the host gave; decides the dialect and appears in diagnostics.
    pub path: &'s str,
}

impl<'s> Document<'s> {
    pub fn new(source: &'s str, path: &'s str) -> Self {
        Self { source, path }
    }

    pub fn text(&self, span: Span) -> &'s str {
        &self.source[span.start as usize..span.end as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// A compile error or warning: a stable code, a span of the source, a message, and the fixes
/// that remove it where one is mechanical. Line and column are rendered at the boundary (the
/// host), not stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// Stable identifier, such as `solid/parse`.
    pub code: &'static str,
    pub severity: Severity,
    pub span: Span,
    pub message: String,
    /// Edits that make the code compile without this diagnostic, each a complete alternative;
    /// empty where no edit is known to be correct.
    pub suggestions: Vec<Suggestion>,
}

impl Diagnostic {
    pub fn error(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Error,
            span,
            message: message.into(),
            suggestions: Vec::new(),
        }
    }

    pub fn warning(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Warning,
            span,
            message: message.into(),
            suggestions: Vec::new(),
        }
    }

    /// The diagnostic with `suggestion` added (nothing for `None`).
    #[must_use]
    pub fn with_suggestion(mut self, suggestion: Option<Suggestion>) -> Self {
        self.suggestions.extend(suggestion);
        self
    }
}

/// One way to fix a diagnostic: what it does, and the edits that do it, all applied together.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Suggestion {
    /// What the fix does, as a short imperative sentence ("Assign through a callback ref").
    pub message: String,
    /// Non-overlapping, in source order.
    pub edits: Vec<Edit>,
    /// Offered only where the edited file type-checks as the original does
    /// ([`Suggestion::verified`]): a request of the rule that made it, which `solid_check`'s
    /// context turns into a question for the host's type layer (`Ask::Verify`) and clears. A
    /// suggestion a host shows never holds it.
    pub verify: bool,
}

/// Replace the source text in `span` (byte offsets of the source) with `replacement`; an empty
/// span inserts.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Edit {
    pub span: Span,
    pub replacement: String,
}

impl Edit {
    pub fn new(span: Span, replacement: impl Into<String>) -> Self {
        Self {
            span,
            replacement: replacement.into(),
        }
    }
}

impl Suggestion {
    /// A suggestion; `edits` are sorted into source order.
    pub fn new(message: impl Into<String>, mut edits: Vec<Edit>) -> Self {
        edits.sort_by_key(|edit| (edit.span.start, edit.span.end));
        Self {
            message: message.into(),
            edits,
            verify: false,
        }
    }

    /// The suggestion, offered only where TypeScript reports nothing new in the edited file
    /// (research 2.3, T1): its semantic diagnostics with the edits applied are, as a multiset,
    /// among the original's. A file TypeScript does not check offers it unasked; one it may
    /// check asks the host's type layer, and without one (or without an answer) withholds it.
    /// It proves the fix type-checks, never that it behaves the same: that is the rule's own
    /// proof.
    #[must_use]
    pub fn verified(mut self) -> Self {
        self.verify = true;
        self
    }

    /// `source` with the edits applied.
    pub fn apply(&self, source: &str) -> String {
        let mut out = String::with_capacity(source.len());
        let mut at = 0;
        for edit in &self.edits {
            out.push_str(&source[at..edit.span.start as usize]);
            out.push_str(&edit.replacement);
            at = edit.span.end as usize;
        }
        out.push_str(&source[at..]);
        out
    }
}

#[derive(Debug, Default)]
pub struct Diagnostics(Vec<Diagnostic>);

impl Diagnostics {
    pub fn push(&mut self, diagnostic: Diagnostic) {
        self.0.push(diagnostic);
    }

    pub fn has_errors(&self) -> bool {
        self.0.iter().any(|d| d.severity == Severity::Error)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Diagnostic> {
        self.0.iter()
    }

    pub fn into_vec(self) -> Vec<Diagnostic> {
        self.0
    }
}

/// Printed code, with its source map as JSON when one was asked for.
pub struct Printed {
    pub code: String,
    pub map: Option<String>,
}

/// The deepest tree (in oxc AST nodes, nested, as [`print`] receives it) that [`print`] indents.
/// oxc's printer indents each line by its nesting, so a module `d` levels deep prints `O(d)`
/// bytes of indentation on each of its `O(d)` lines: output quadratic in the input (issue #143:
/// 16k nested classes printed past V8's string limit; the official `@solidjs/compiler` prints
/// the same bytes). A deeper tree prints without indentation: whitespace the printer adds at
/// line starts (between tokens, and before each line of a multi-line block comment it
/// re-indents), never inside a string or a template, so the code is the same program and its
/// map is the printer's own. Within the bound a line's indentation is at most a constant, so the
/// output is linear either way.
///
/// Real code stays well below it, so what it prints is unchanged: the deepest tree printed for
/// the 3,542 `.tsx`/`.jsx` files of the pinned corpus, under DOM, hydratable SSR and universal,
/// is 100 nodes. Every nesting shape of the scaling catalog (256 levels and more, each at least
/// one node) is past it at every measured size, so their output's growth has one form.
pub const MAX_INDENTED_DEPTH: u32 = 256;

/// Prints a program once. `source_map_path` names the source in the map; `None` prints no map.
///
/// First it parenthesizes the operands oxc's printer writes bare although they would not read
/// back ([`Parenthesize`]), in the same walk measuring the tree's depth: a tree deeper than
/// [`MAX_INDENTED_DEPTH`] prints without indentation.
pub fn print<'a>(
    allocator: &'a oxc_allocator::Allocator,
    program: &mut oxc_ast::ast::Program<'a>,
    source_map_path: Option<&str>,
) -> Printed {
    let mut parenthesize = Parenthesize {
        ast: oxc_ast::builder::AstBuilder::new(allocator),
        depth: 0,
        deepest: 0,
    };
    oxc_ast_visit::VisitMut::visit_program(&mut parenthesize, program);
    let defaults = oxc_codegen::CodegenOptions::default();
    #[cfg(solid_scaling)]
    {
        // The scaling gate's mutant (`work::mutant`): every tree indented, as before #143.
        if crate::work::mutant("unbounded-indentation") {
            parenthesize.deepest = 0;
        }
    }
    let indent_width = if parenthesize.deepest > MAX_INDENTED_DEPTH {
        0
    } else {
        defaults.indent_width
    };
    let build = oxc_codegen::Codegen::new()
        .with_options(oxc_codegen::CodegenOptions {
            source_map_path: source_map_path.map(std::path::PathBuf::from),
            indent_width,
            ..defaults
        })
        .build(program);
    Printed {
        code: build.code,
        map: build.map.map(|map| map.to_json_string()),
    }
}

/// The map of two transforms run one after the other: `outer` maps the final code to the code
/// `inner` produced, which `inner` maps to the sources. Each mapped position of `outer` takes
/// the source position of the `inner` segment at or before it on its line, as bundlers compose
/// a plugin chain's maps; a position `inner` does not cover is left unmapped. `None` when either
/// map is not a valid map.
pub fn compose_maps(outer: &str, inner: &str) -> Option<String> {
    let outer = oxc_sourcemap::SourceMap::from_json_string(outer).ok()?;
    let inner = oxc_sourcemap::SourceMap::from_json_string(inner).ok()?;
    let table = inner.generate_lookup_table();
    let mut builder = oxc_sourcemap::SourceMapBuilder::default();
    let sources: Vec<u32> = (0..inner.get_sources().len() as u32)
        .map(|id| {
            builder.add_source_and_content(
                inner.get_source(id).unwrap_or_default(),
                inner.get_source_content(id).unwrap_or_default(),
            )
        })
        .collect();
    for token in outer.get_tokens() {
        let (line, column) = (token.get_dst_line(), token.get_dst_col());
        let traced = token
            .get_source_id()
            .and_then(|_| inner.lookup_token(&table, token.get_src_line(), token.get_src_col()));
        let Some(traced) = traced.filter(|traced| traced.get_dst_line() == token.get_src_line())
        else {
            continue;
        };
        let name = traced
            .get_name_id()
            .and_then(|id| inner.get_name(id))
            .or_else(|| token.get_name_id().and_then(|id| outer.get_name(id)))
            .map(|name| builder.add_name(name));
        builder.add_token(
            line,
            column,
            traced.get_src_line(),
            traced.get_src_col(),
            traced.get_source_id().map(|id| sources[id as usize]),
            name,
        );
    }
    Some(builder.into_sourcemap().to_json_string())
}

/// Oxc's printer drops parentheses and decides them by precedence alone, which writes three
/// operands so they read back as something else:
///
/// - JSX as an operand of a comparison or of TypeScript's `!`: `<a /> < b` and `<a />!` do not
///   parse;
/// - `a < b` as the left operand of `>` or `>=`: `a < b > c` reads as type arguments in
///   TypeScript (other chains, `a < b <= c`, read back as they are);
/// - a TypeScript `as` or `satisfies` before `<`: `e as T < b` reads as type arguments.
///
/// Each such operand is put in a sequence of one expression, which the printer always
/// parenthesizes there: `(<a />) < b`, `(a < b) > c`, `(e as T) < b`.
///
/// The walk also measures the tree's depth for [`print`]'s indentation ([`MAX_INDENTED_DEPTH`]).
struct Parenthesize<'a> {
    ast: oxc_ast::builder::AstBuilder<'a>,
    /// The nodes entered and not yet left.
    depth: u32,
    /// The most `depth` has been.
    deepest: u32,
}

impl<'a> Parenthesize<'a> {
    fn wrap(&self, expression: &mut oxc_ast::ast::Expression<'a>) {
        use oxc_allocator::TakeIn;
        let span = oxc_span::GetSpan::span(&*expression);
        let inner = expression.take_in(&self.ast);
        *expression = oxc_ast::ast::Expression::new_sequence_expression(
            span,
            oxc_allocator::Vec::from_value_in(inner, &self.ast),
            &self.ast,
        );
    }
}

fn is_jsx(expression: &oxc_ast::ast::Expression<'_>) -> bool {
    matches!(
        expression,
        oxc_ast::ast::Expression::JSXElement(_) | oxc_ast::ast::Expression::JSXFragment(_)
    )
}

impl<'a> oxc_ast_visit::VisitMut<'a> for Parenthesize<'a> {
    fn enter_node(&mut self, _: oxc_ast::AstType) {
        crate::work::tick();
        self.depth += 1;
        self.deepest = self.deepest.max(self.depth);
    }

    fn leave_node(&mut self, _: oxc_ast::AstType) {
        self.depth -= 1;
    }

    fn visit_binary_expression(&mut self, binary: &mut oxc_ast::ast::BinaryExpression<'a>) {
        use oxc_ast::ast::Expression;
        use oxc_syntax::operator::BinaryOperator;
        oxc_ast_visit::walk_mut::walk_binary_expression(self, binary);
        if !binary.operator.is_compare() {
            return;
        }
        let left = match &binary.left {
            Expression::BinaryExpression(inner) => {
                inner.operator == BinaryOperator::LessThan
                    && matches!(
                        binary.operator,
                        BinaryOperator::GreaterThan | BinaryOperator::GreaterEqualThan
                    )
            }
            Expression::TSAsExpression(_) | Expression::TSSatisfiesExpression(_) => {
                binary.operator == BinaryOperator::LessThan
            }
            left => is_jsx(left),
        };
        if left {
            self.wrap(&mut binary.left);
        }
        if is_jsx(&binary.right) {
            self.wrap(&mut binary.right);
        }
    }

    fn visit_ts_non_null_expression(
        &mut self,
        non_null: &mut oxc_ast::ast::TSNonNullExpression<'a>,
    ) {
        oxc_ast_visit::walk_mut::walk_ts_non_null_expression(self, non_null);
        if is_jsx(&non_null.expression) {
            self.wrap(&mut non_null.expression);
        }
    }
}

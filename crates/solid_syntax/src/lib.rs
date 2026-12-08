//! Parsing: turns a document into the tree every later crate reads.
//!
//! This is the only crate that reads TSX/JSX source bytes (the TSRX frontend, `solid_tsrx`,
//! sits above it and builds a [`Module`] with [`Module::from_tsrx_program`]). Questions that
//! need the text around a node, such as "is this expression preceded by a `/*@static*/`
//! comment", are answered here.

pub mod babel;
pub mod comments;
pub mod early_errors;
pub mod head;
pub mod origin;
pub mod tokens;
pub mod trivia;

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Comment, JSXAttribute, JSXAttributeValue, JSXExpression, JSXExpressionContainer, Program,
};
use oxc_parser::{ParseOptions, Parser};
use oxc_span::{SourceType, Span};
use oxc_syntax::{identifier::is_white_space, line_terminator::is_line_terminator};
use solid_kernel::{Diagnostic, Document};

/// A parsed module. The tree is never changed while facts are computed from it.
pub struct Module<'a> {
    pub program: Program<'a>,
    pub source_type: SourceType,
    source: &'a str,
    /// Built by the TSRX frontend.
    tsrx: bool,
    /// The comments of JSX expression containers, associated when the module was built.
    jsx_trivia: trivia::JsxTrivia,
    /// The lossless token table, built on the first [`Module::tokens`] call.
    tokens: std::sync::OnceLock<Option<tokens::Tokens>>,
    /// What the comments mean, built on the first [`Module::comment_table`] call.
    comment_table: std::sync::OnceLock<comments::CommentTable>,
    /// The lexer of a module another front end built ([`Module::with_lexer`]).
    lexer: Option<Lexer>,
}

/// A front end's lossless lexer: the token table of its source, or `None` when it cannot lay
/// the source out. A plain function, so a module carries one pointer, not a per-node cost.
pub type Lexer = fn(&str) -> Option<tokens::Tokens>;

impl<'a> Module<'a> {
    /// A module whose tree another frontend built: its spans index `program.source_text`.
    pub fn from_program(program: Program<'a>) -> Self {
        Self {
            jsx_trivia: trivia::JsxTrivia::of(&program, program.source_text),
            source: program.source_text,
            source_type: program.source_type,
            program,
            tsrx: false,
            tokens: std::sync::OnceLock::new(),
            comment_table: std::sync::OnceLock::new(),
            lexer: None,
        }
    }

    /// A module the TSRX frontend lowered: TSX, its spans index `program.source_text` (the
    /// authored TSRX), and [`Module::is_tsrx`] holds.
    pub fn from_tsrx_program(program: Program<'a>) -> Self {
        Self {
            jsx_trivia: trivia::JsxTrivia::of(&program, program.source_text),
            source: program.source_text,
            program,
            source_type: SourceType::tsx(),
            tsrx: true,
            tokens: std::sync::OnceLock::new(),
            comment_table: std::sync::OnceLock::new(),
            lexer: None,
        }
    }

    /// The module with `lexer` building its token table: what a front end whose source is not
    /// TSX/JSX/JS/TS (TSRX) gives the tools, so [`Module::tokens`] answers for its source. The
    /// compile does not set one (it never asks for tokens of a TSRX module's source).
    pub fn with_lexer(mut self, lexer: Lexer) -> Self {
        self.lexer = Some(lexer);
        self
    }

    pub fn source(&self) -> &'a str {
        self.source
    }

    /// Whether the TSRX frontend built the tree (from `.tsrx` source).
    pub fn is_tsrx(&self) -> bool {
        self.tsrx
    }

    /// The lossless token table of the source ([`tokens::Tokens`]), built on the first call (a
    /// second parse with tokens on, or the front end's [`Lexer`]) and kept: a compile that never
    /// asks pays nothing. `None` for a TSRX module without a lexer (its source is not TSX; the
    /// TSRX lexer is `solid_tsrx::tokens`, set by the tools' front end) or a source that cannot
    /// be laid out.
    pub fn tokens(&self) -> Option<&tokens::Tokens> {
        self.tokens
            .get_or_init(|| match (self.tsrx, self.lexer) {
                (_, Some(lexer)) => lexer(self.source),
                (true, None) => None,
                (false, None) => tokens::Tokens::lex(self.source, self.source_type).ok(),
            })
            .as_ref()
    }

    pub fn comments(&self) -> &[Comment] {
        &self.program.comments
    }

    /// The module's comments wholly inside `span` ([`comments_in`]), `O(log n)`.
    pub fn comments_in(&self, span: Span) -> &[Comment] {
        comments_in(&self.program.comments, span)
    }

    /// The comments of JSX expression containers, associated with their containers when the
    /// module was built (recorded only when the source spells `ignore`).
    pub fn jsx_trivia(&self) -> &trivia::JsxTrivia {
        &self.jsx_trivia
    }

    /// Whether any comment's text (delimiters and surrounding whitespace removed) is `marker`:
    /// when none is, nothing is marked.
    pub fn has_marker(&self, marker: &str) -> bool {
        self.comments()
            .iter()
            .any(|comment| comment_text(self.source, comment.span) == marker)
    }

    /// Whether the comments right before `position` start with `marker`: the run of comments
    /// separated only by whitespace and `(`, ending at `position`, whose first comment's text
    /// (delimiters and surrounding whitespace removed) equals `marker`.
    pub fn is_marked(&self, position: u32, marker: &str) -> bool {
        self.marker_comment_before(position)
            .is_some_and(|span| comment_text(self.source, span) == marker)
    }

    /// Whether a run of comments ends right before `position` (only whitespace and `(` between),
    /// whatever its text: where [`Module::is_marked`] reads a marker, one that some
    /// `staticMarker` makes the marker.
    pub fn comment_before(&self, position: u32) -> bool {
        let comments = self.comments();
        let index = comments.partition_point(|comment| comment.span.end <= position);
        index > 0 && self.gap_is_trivia(comments[index - 1].span.end, position)
    }

    /// The first comment of the run that ends right before `position` (only whitespace and `(`
    /// between): the one [`Module::is_marked`] compares with a marker. `Some` exactly where
    /// [`Module::comment_before`] holds.
    pub fn marker_comment_before(&self, position: u32) -> Option<Span> {
        let comments = self.comments();
        let mut index = comments.partition_point(|comment| comment.span.end <= position);
        let mut boundary = position;
        let mut first = None;
        while index > 0 {
            let comment = &comments[index - 1];
            if !self.gap_is_trivia(comment.span.end, boundary) {
                break;
            }
            first = Some(comment.span);
            boundary = comment.span.start;
            index -= 1;
        }
        first
    }

    /// Whether the first thing after `start`, whitespace aside, is a comment that ends before
    /// `end`, whatever its text ([`Module::opens_with_marker`] under some `staticMarker`).
    pub fn opens_with_comment(&self, start: u32, end: u32) -> bool {
        self.opening_comment(start, end).is_some()
    }

    /// The comment [`Module::opens_with_comment`] finds: the first thing after `start`,
    /// whitespace aside, ending before `end`.
    pub fn opening_comment(&self, start: u32, end: u32) -> Option<Span> {
        let comments = self.comments();
        let index = comments.partition_point(|comment| comment.span.start < start);
        comments
            .get(index)
            .filter(|comment| {
                comment.span.end <= end
                    && self.source[start as usize..comment.span.start as usize]
                        .chars()
                        .all(is_js_whitespace)
            })
            .map(|comment| comment.span)
    }

    /// Whether the first thing after `start`, whitespace aside, is a comment that ends before
    /// `end` and reads `marker` (a static marker opening `{/*@static*/ ...value}`).
    pub fn opens_with_marker(&self, start: u32, end: u32, marker: &str) -> bool {
        let comments = self.comments();
        let index = comments.partition_point(|comment| comment.span.start < start);
        comments.get(index).is_some_and(|comment| {
            comment.span.end <= end
                && self.source[start as usize..comment.span.start as usize]
                    .chars()
                    .all(is_js_whitespace)
                && comment_text(self.source, comment.span) == marker
        })
    }

    /// The text of the comment spanned `comment`, without its delimiters and surrounding
    /// whitespace.
    pub fn comment_text(&self, comment: Span) -> &'a str {
        comment_text(self.source, comment)
    }

    /// The module's comments with what each means ([`comments::CommentTable`]): built on the
    /// first call and kept, so the compile's readers (`requireImportSource`, the refresh pass)
    /// and the checks share one table.
    pub fn comment_table(&self) -> comments::Comments<'_> {
        self.comment_table
            .get_or_init(|| comments::CommentTable::of(self.comments(), self.source))
            .with(self.source)
    }

    fn gap_is_trivia(&self, start: u32, end: u32) -> bool {
        self.source[start as usize..end as usize]
            .chars()
            .all(|c| c == '(' || is_js_whitespace(c))
    }
}

/// The text of a comment without its delimiters and without surrounding whitespace.
fn comment_text(source: &str, span: Span) -> &str {
    let raw = &source[span.start as usize..span.end as usize];
    let body = raw
        .strip_prefix("/*")
        .and_then(|rest| rest.strip_suffix("*/"))
        .or_else(|| raw.strip_prefix("//"))
        .unwrap_or(raw);
    body.trim_matches(is_js_whitespace)
}

fn is_js_whitespace(c: char) -> bool {
    is_white_space(c) || is_line_terminator(c)
}

/// The dialect a file name selects; TSX when there is none.
pub fn source_type(path: &str) -> Result<SourceType, Diagnostic> {
    if path.is_empty() {
        return Ok(SourceType::tsx());
    }
    SourceType::from_path(path).map_err(|error| {
        Diagnostic::error("solid/configuration", Span::default(), error.to_string())
    })
}

/// The dialect for the passes that run before or beside the JSX transform: an unknown extension
/// (`.tsrx` included) reads as TSX instead of failing.
pub fn lenient_source_type(path: &str) -> SourceType {
    SourceType::from_path(path).unwrap_or_else(|_| SourceType::tsx())
}

/// The comments wholly inside `span` (each starting at or after its start and ending at or
/// before its end), as a slice of `comments`, sorted by position as a program holds them: two
/// binary searches, `O(log n)` (comments never overlap, so their ends are sorted too).
pub fn comments_in(comments: &[Comment], span: Span) -> &[Comment] {
    let first = comments.partition_point(|comment| comment.span.start < span.start);
    let rest = &comments[first..];
    &rest[..rest.partition_point(|comment| comment.span.end <= span.end)]
}

/// Rewrites every JSX element or fragment written bare as an attribute value (`a=<b />`) as
/// the expression container it means (`a={<b />}`), for the JSX transform. A byte scan for
/// `=` then `<` skips the walk in modules without one. Whether it rewrote anything: a module
/// that has `=` then `<` elsewhere (`const a = <b />`) is walked but left as it was.
pub fn normalize_jsx_attribute_values<'a>(
    allocator: &'a Allocator,
    program: &mut Program<'a>,
) -> bool {
    if !attribute_value_candidate(program.source_text) {
        return false;
    }
    struct Normalize<'a> {
        ast: oxc_ast::builder::AstBuilder<'a>,
        changed: bool,
    }
    impl<'a> oxc_ast_visit::VisitMut<'a> for Normalize<'a> {
        fn enter_node(&mut self, _: oxc_ast::AstType) {
            solid_kernel::work::tick();
        }

        fn visit_jsx_attribute(&mut self, attribute: &mut JSXAttribute<'a>) {
            if let Some(value) = &mut attribute.value
                && matches!(
                    value,
                    JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_)
                )
            {
                let span = oxc_span::GetSpan::span(&*value);
                let placeholder =
                    JSXAttributeValue::ExpressionContainer(JSXExpressionContainer::boxed(
                        span,
                        JSXExpression::new_empty_expression(span, &self.ast),
                        &self.ast,
                    ));
                let expression = match std::mem::replace(value, placeholder) {
                    JSXAttributeValue::Element(element) => JSXExpression::JSXElement(element),
                    JSXAttributeValue::Fragment(fragment) => JSXExpression::JSXFragment(fragment),
                    _ => unreachable!(),
                };
                *value = JSXAttributeValue::ExpressionContainer(JSXExpressionContainer::boxed(
                    span, expression, &self.ast,
                ));
                self.changed = true;
            }
            oxc_ast_visit::walk_mut::walk_jsx_attribute(self, attribute);
        }
    }
    let mut normalize = Normalize {
        ast: oxc_ast::builder::AstBuilder::new(allocator),
        changed: false,
    };
    oxc_ast_visit::VisitMut::visit_program(&mut normalize, program);
    normalize.changed
}

/// Whether [`normalize_jsx_attribute_values`] would rewrite `program`: a JSX element or
/// fragment written bare as an attribute value. Read-only, for a host that reads the tree as
/// written and needs to know that the JSX transform's normalized tree is the same.
pub fn has_bare_jsx_attribute_values(program: &Program<'_>) -> bool {
    if !attribute_value_candidate(program.source_text) {
        return false;
    }
    struct Find {
        found: bool,
    }
    impl<'a> oxc_ast_visit::Visit<'a> for Find {
        fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
            solid_kernel::work::tick();
        }

        fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
            if matches!(
                attribute.value,
                Some(JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_))
            ) {
                self.found = true;
                return;
            }
            oxc_ast_visit::walk::walk_jsx_attribute(self, attribute);
        }
    }
    let mut find = Find { found: false };
    oxc_ast_visit::Visit::visit_program(&mut find, program);
    find.found
}

/// An `=` whose next non-blank character is `<`: what a bare JSX attribute value needs.
/// `str::find` looks for each `=` with `memchr`, not byte by byte.
fn attribute_value_candidate(source: &str) -> bool {
    let mut rest = source;
    loop {
        let Some(index) = rest.find('=') else {
            return false;
        };
        rest = &rest[index + 1..];
        if rest
            .trim_start_matches(|c: char| c.is_ascii_whitespace())
            .starts_with('<')
        {
            return true;
        }
    }
}

/// Parses a TSX/JSX/JS/TS document. Parentheses are not kept as nodes.
pub fn parse<'a>(
    allocator: &'a Allocator,
    document: &Document<'a>,
) -> Result<Module<'a>, Diagnostic> {
    parse_as(allocator, document, source_type(document.path)?)
}

/// Parses with an explicit dialect.
pub fn parse_as<'a>(
    allocator: &'a Allocator,
    document: &Document<'a>,
    source_type: SourceType,
) -> Result<Module<'a>, Diagnostic> {
    parse_source(allocator, document.source, source_type)
}

/// [`parse_as`] of a source without its document (the path decides nothing once the dialect
/// is known).
pub fn parse_source<'a>(
    allocator: &'a Allocator,
    source: &'a str,
    source_type: SourceType,
) -> Result<Module<'a>, Diagnostic> {
    let parsed = Parser::new(allocator, source, source_type)
        .with_options(ParseOptions {
            preserve_parens: false,
            ..ParseOptions::default()
        })
        .parse();
    // Oxc reports TS 18007 for parenthesized sequences in JSX containers, which the compiler
    // accepts; every other diagnostic is a real error.
    if let Some(error) = parsed
        .diagnostics
        .iter()
        .map(ToString::to_string)
        .find(|message| !message.contains("JSX expressions may not use the comma operator"))
    {
        return Err(Diagnostic::error("solid/parse", Span::default(), error));
    }
    if let Some((span, error)) = early_errors::early_error(&parsed.program) {
        return Err(Diagnostic::error("solid/parse", span, error));
    }
    Ok(Module {
        jsx_trivia: trivia::JsxTrivia::of(&parsed.program, source),
        program: parsed.program,
        source_type,
        source,
        tsrx: false,
        tokens: std::sync::OnceLock::new(),
        comment_table: std::sync::OnceLock::new(),
        lexer: None,
    })
}

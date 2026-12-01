//! A lossless token table beside the AST: every byte of the source belongs to exactly one entry,
//! a token (oxc's lexer kind) or trivia (whitespace, line breaks, comments, a byte order mark), so
//! the entries laid end to end are the source ([`Tokens::check_lossless`]). The AST stays as it
//! is; this is not a CST. Formatting questions (which comments sit before a node, where its
//! `export` keyword is, how many blank lines follow it) are answered here instead of by scanning
//! bytes.
//!
//! The table is built on request, never by a normal compile: [`Tokens::lex`] parses the source
//! again with oxc's token collection on (oxc decides regex against division, template pieces,
//! JSX text and `>>` in type arguments from the parser's context, which a lexer alone cannot),
//! then fills the gaps between tokens with trivia from that parse's comments.
//!
//! Offsets are UTF-8 bytes, like every [`Span`].

use oxc_allocator::Allocator;
use oxc_ast::ast::Comment;
use oxc_parser::{ParseOptions, Parser, config::TokensParserConfig};
use oxc_span::{SourceType, Span};
use oxc_syntax::{identifier::is_white_space, line_terminator::is_line_terminator};

pub use oxc_parser::Kind;

/// What one entry of the table is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// A significant token, with oxc's lexer kind (`Ident`, `Export`, `LAngle`, `JSXText`,
    /// `TemplateHead`, `RegExp`, ...).
    Token(Kind),
    /// A run of whitespace without a line break (spaces, tabs, other Unicode spaces).
    Whitespace,
    /// A run of line breaks only (`\n`, `\r\n`, `\r`, U+2028, U+2029); see
    /// [`Tokens::line_breaks`].
    Newline,
    /// A comment, delimiters included.
    Comment(CommentKind),
    /// The byte order mark opening the source.
    Bom,
}

/// The kind of a comment entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentKind {
    /// `// ...` (and HTML-like `<!--`/`-->` comments in scripts).
    Line,
    /// `/* ... */`.
    Block,
    /// `/** ... */`.
    Jsdoc,
    /// A comment that tells a tool something: a bundler or coverage annotation oxc recognizes
    /// (`@__PURE__`, `webpackChunkName`, `istanbul ignore`, legal `@license`), or a block comment
    /// whose text starts with `@` (`/*@static*/`, `/* @jsxImportSource x */`).
    Pragma,
    /// `#!...` on the first line.
    Hashbang,
}

impl EntryKind {
    /// Whether the entry is a token, not trivia.
    pub fn is_token(self) -> bool {
        matches!(self, EntryKind::Token(_))
    }

    pub fn is_comment(self) -> bool {
        matches!(self, EntryKind::Comment(_))
    }
}

/// Why a source could not be laid out as a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LexError {
    /// The parse with tokens on failed outright.
    Fatal,
    /// Two of oxc's tokens overlap, or a token is out of order or out of the source.
    Overlap { at: u32 },
    /// Bytes between two tokens that are neither whitespace, a line break nor a comment.
    Unclassified { span: Span },
}

impl std::fmt::Display for LexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LexError::Fatal => write!(f, "the source does not parse"),
            LexError::Overlap { at } => write!(f, "tokens overlap or are out of order at {at}"),
            LexError::Unclassified { span } => {
                write!(
                    f,
                    "bytes {}..{} are neither a token nor trivia",
                    span.start, span.end
                )
            }
        }
    }
}

/// The table: entries in source order, contiguous from 0 to the source's length.
///
/// Stored as parallel arrays (6 bytes an entry): an entry ends where the next starts.
#[derive(Clone, Debug, Default)]
pub struct Tokens {
    starts: Vec<u32>,
    kinds: Vec<EntryKind>,
    len: u32,
}

/// An entry's index in the table.
pub type EntryId = usize;

impl Tokens {
    /// Builds the table of `source` (TSX/JSX/JS/TS in the dialect `source_type`). Parses the
    /// source again with tokens on; the caller's tree is not touched.
    pub fn lex(source: &str, source_type: SourceType) -> Result<Self, LexError> {
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, source, source_type)
            .with_options(ParseOptions {
                preserve_parens: false,
                ..ParseOptions::default()
            })
            .with_config(TokensParserConfig)
            .parse();
        if parsed.fatal_error {
            return Err(LexError::Fatal);
        }
        let mut builder = Builder::new(source, &parsed.program.comments);
        for token in &parsed.tokens {
            let span = token.span();
            if span.start < builder.at || span.end as usize > source.len() {
                return Err(LexError::Overlap { at: span.start });
            }
            builder.trivia(span.start)?;
            if span.end > span.start {
                builder.push(span.start, EntryKind::Token(token.kind()));
                builder.at = span.end;
            }
        }
        builder.trivia(source.len() as u32)?;
        Ok(builder.tokens)
    }

    /// A table another front end laid out (the `.tsrx` lexer, `solid_tsrx::tokens`): `entries`
    /// are each entry's start and kind in source order, the first at 0, over a source of `len`
    /// bytes. Adjacent whitespace runs and adjacent line-break runs merge, as [`Tokens::lex`]
    /// merges them. Run [`Tokens::check_lossless`] on the result: nothing here checks it.
    pub fn from_entries(len: u32, entries: impl IntoIterator<Item = (u32, EntryKind)>) -> Self {
        let mut tokens = Tokens {
            starts: Vec::new(),
            kinds: Vec::new(),
            len,
        };
        for (start, kind) in entries {
            if matches!(kind, EntryKind::Whitespace | EntryKind::Newline)
                && tokens.kinds.last() == Some(&kind)
            {
                continue;
            }
            tokens.starts.push(start);
            tokens.kinds.push(kind);
        }
        tokens
    }

    /// The number of entries.
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    /// The source length the table covers.
    pub fn source_len(&self) -> u32 {
        self.len
    }

    pub fn kind(&self, entry: EntryId) -> EntryKind {
        self.kinds[entry]
    }

    pub fn span(&self, entry: EntryId) -> Span {
        let end = self.starts.get(entry + 1).copied().unwrap_or(self.len);
        Span::new(self.starts[entry], end)
    }

    /// Every entry in order, with its span.
    pub fn entries(&self) -> impl Iterator<Item = (EntryKind, Span)> + '_ {
        (0..self.len()).map(|entry| (self.kinds[entry], self.span(entry)))
    }

    /// The entry holding byte `offset` (the last entry for the source's length), or `None` past
    /// the end or in an empty source.
    pub fn entry_at(&self, offset: u32) -> Option<EntryId> {
        if self.starts.is_empty() || offset > self.len {
            return None;
        }
        Some(self.starts.partition_point(|&start| start <= offset) - 1)
    }

    /// The entry starting exactly at `offset`.
    pub fn entry_starting_at(&self, offset: u32) -> Option<EntryId> {
        self.starts.binary_search(&offset).ok()
    }

    /// The entry ending exactly at `offset`.
    pub fn entry_ending_at(&self, offset: u32) -> Option<EntryId> {
        if offset == self.len {
            return self.len().checked_sub(1);
        }
        self.entry_starting_at(offset)?.checked_sub(1)
    }

    /// The token holding byte `offset`, or `None` when trivia does.
    pub fn token_at(&self, offset: u32) -> Option<EntryId> {
        self.entry_at(offset)
            .filter(|&entry| self.kinds[entry].is_token())
    }

    /// The last token before `entry`, trivia skipped.
    pub fn previous_token(&self, entry: EntryId) -> Option<EntryId> {
        (0..entry.min(self.len()))
            .rev()
            .find(|&e| self.kinds[e].is_token())
    }

    /// The first token after `entry`, trivia skipped.
    pub fn next_token(&self, entry: EntryId) -> Option<EntryId> {
        (entry + 1..self.len()).find(|&e| self.kinds[e].is_token())
    }

    /// The tokens inside `span`, in order.
    pub fn tokens_in(&self, span: Span) -> impl Iterator<Item = EntryId> + '_ {
        let first = self.starts.partition_point(|&start| start < span.start);
        (first..self.len())
            .take_while(move |&e| self.span(e).end <= span.end)
            .filter(|&e| self.kinds[e].is_token())
    }

    /// The span of the first token of kind `kind` inside `span`: the `export` of an export
    /// declaration, the `async` of an arrow, the `=>` of an arrow, without slicing the source.
    pub fn find_token(&self, span: Span, kind: Kind) -> Option<Span> {
        self.tokens_in(span)
            .find(|&e| self.kinds[e] == EntryKind::Token(kind))
            .map(|e| self.span(e))
    }

    /// `span` extended over the whitespace and line breaks after it, up to the next token or
    /// comment: what deleting a keyword removes without touching a comment (`export /* c */
    /// const` loses `export `, keeps `/* c */ const`). `span` must end on an entry boundary.
    pub fn with_trailing_whitespace(&self, span: Span) -> Span {
        let Some(last) = self.entry_ending_at(span.end) else {
            return span;
        };
        let end = (last + 1..self.len())
            .find(|&e| !matches!(self.kinds[e], EntryKind::Whitespace | EntryKind::Newline))
            .map_or(self.len, |e| self.starts[e]);
        Span::new(span.start, end)
    }

    /// The comments right before the node spanning `span`: those between the previous token and
    /// the node, except the ones on the previous token's line when a line break separates them
    /// from the node (those trail the previous token). Every comment in a run with no line break
    /// leads (`a, /* c */ b` leads `b`).
    pub fn leading_comments(&self, span: Span) -> Vec<EntryId> {
        let Some(first) = self.entry_starting_at(span.start) else {
            return Vec::new();
        };
        let run_start = self.previous_token(first).map_or(0, |e| e + 1);
        let run = run_start..first;
        let has_break = run.clone().any(|e| self.kinds[e] == EntryKind::Newline);
        let after_break = if run_start == 0 || !has_break {
            run_start
        } else {
            run.clone()
                .find(|&e| self.kinds[e] == EntryKind::Newline)
                .unwrap_or(run_start)
        };
        (after_break..first)
            .filter(|&e| self.kinds[e].is_comment())
            .collect()
    }

    /// The comments right after the node spanning `span` on the same line, when a line break (or
    /// the end of the source) follows them: `x(); // why`.
    pub fn trailing_comments(&self, span: Span) -> Vec<EntryId> {
        let Some(last) = self.entry_ending_at(span.end) else {
            return Vec::new();
        };
        let mut comments = Vec::new();
        for (entry, kind) in self.kinds.iter().enumerate().skip(last + 1) {
            match kind {
                EntryKind::Comment(_) => comments.push(entry),
                EntryKind::Whitespace => {}
                EntryKind::Newline => return comments,
                EntryKind::Token(_) | EntryKind::Bom => return Vec::new(),
            }
        }
        comments
    }

    /// The number of line breaks in `entry` (`\r\n` counts once); 0 unless it is a
    /// [`EntryKind::Newline`].
    pub fn line_breaks(&self, entry: EntryId, source: &str) -> usize {
        if self.kinds[entry] != EntryKind::Newline {
            return 0;
        }
        let text = self.span(entry).source_text(source);
        text.chars().filter(|&c| c != '\r').count() + text.matches('\r').count()
            - text.matches("\r\n").count()
    }

    /// Checks the table against `source`: the entries are non-empty, contiguous from 0 to the
    /// source's length on character boundaries (so laid end to end they are the source), and
    /// each trivia entry holds only what its kind says.
    pub fn check_lossless(&self, source: &str) -> Result<(), String> {
        if self.len as usize != source.len() {
            return Err(format!("covers {} bytes of {}", self.len, source.len()));
        }
        let mut rebuilt = String::with_capacity(source.len());
        let mut at = 0;
        for (kind, span) in self.entries() {
            if span.start != at || span.end <= span.start {
                return Err(format!("entry {span:?} does not follow {at}"));
            }
            let Some(text) = source.get(span.start as usize..span.end as usize) else {
                return Err(format!("entry {span:?} splits a character"));
            };
            let valid = match kind {
                EntryKind::Token(_) => true,
                EntryKind::Whitespace => text.chars().all(is_white_space),
                EntryKind::Newline => text.chars().all(is_line_terminator),
                EntryKind::Comment(CommentKind::Line) => is_line_comment(text),
                EntryKind::Comment(CommentKind::Hashbang) => text.starts_with("#!"),
                EntryKind::Comment(CommentKind::Pragma) => {
                    is_line_comment(text) || is_block_comment(text)
                }
                EntryKind::Comment(_) => is_block_comment(text),
                EntryKind::Bom => text == "\u{feff}",
            };
            if !valid {
                return Err(format!("{kind:?} entry {span:?} holds {text:?}"));
            }
            rebuilt.push_str(text);
            at = span.end;
        }
        if rebuilt != source {
            return Err("the entries do not spell the source".to_owned());
        }
        Ok(())
    }
}

struct Builder<'s, 'c> {
    source: &'s str,
    comments: std::slice::Iter<'c, Comment>,
    next_comment: Option<&'c Comment>,
    at: u32,
    tokens: Tokens,
}

impl<'s, 'c> Builder<'s, 'c> {
    fn new(source: &'s str, comments: &'c [Comment]) -> Self {
        let mut comments = comments.iter();
        let next_comment = comments.next();
        // About one entry per four bytes in real code.
        let capacity = source.len() / 4 + 1;
        let mut builder = Self {
            source,
            comments,
            next_comment,
            at: 0,
            tokens: Tokens {
                starts: Vec::with_capacity(capacity),
                kinds: Vec::with_capacity(capacity),
                len: source.len() as u32,
            },
        };
        if source.starts_with('\u{feff}') {
            builder.push(0, EntryKind::Bom);
            builder.at = 3;
        }
        if source[builder.at as usize..].starts_with("#!") {
            let start = builder.at;
            let rest = &source[start as usize..];
            let end = rest
                .find(['\n', '\r', '\u{2028}', '\u{2029}'])
                .unwrap_or(rest.len());
            builder.push(start, EntryKind::Comment(CommentKind::Hashbang));
            builder.at = start + end as u32;
        }
        builder
    }

    fn push(&mut self, start: u32, kind: EntryKind) {
        // Merge runs: a line break after a line break, or whitespace after whitespace.
        if matches!(kind, EntryKind::Whitespace | EntryKind::Newline)
            && self.tokens.kinds.last() == Some(&kind)
        {
            return;
        }
        self.tokens.starts.push(start);
        self.tokens.kinds.push(kind);
    }

    /// Lays out the gap from the cursor to `end` as trivia.
    fn trivia(&mut self, end: u32) -> Result<(), LexError> {
        while self.at < end {
            // Comments the parse recorded that start in the gap.
            while let Some(comment) = self.next_comment
                && comment.span.start < self.at
            {
                self.next_comment = self.comments.next();
            }
            if let Some(comment) = self.next_comment
                && comment.span.start == self.at
            {
                if comment.span.end > end {
                    return Err(LexError::Overlap {
                        at: comment.span.start,
                    });
                }
                self.push(
                    self.at,
                    EntryKind::Comment(comment_kind(self.source, comment)),
                );
                self.at = comment.span.end;
                self.next_comment = self.comments.next();
                continue;
            }
            let rest = &self.source[self.at as usize..end as usize];
            let character = rest.chars().next().unwrap_or_default();
            let kind = if is_line_terminator(character) {
                EntryKind::Newline
            } else if is_white_space(character) {
                EntryKind::Whitespace
            } else {
                let stop = self
                    .next_comment
                    .map_or(end, |comment| comment.span.start.min(end));
                return Err(LexError::Unclassified {
                    span: Span::new(self.at, stop.max(self.at + 1)),
                });
            };
            self.push(self.at, kind);
            self.at += character.len_utf8() as u32;
        }
        Ok(())
    }
}

fn is_line_comment(text: &str) -> bool {
    (text.starts_with("//") || text.starts_with("<!--") || text.starts_with("-->"))
        && !text.contains(is_line_terminator)
}

fn is_block_comment(text: &str) -> bool {
    text.len() >= 4 && text.starts_with("/*") && text.ends_with("*/")
}

fn comment_kind(source: &str, comment: &Comment) -> CommentKind {
    if comment.is_line() {
        return if comment.is_annotation() || comment.is_legal() {
            CommentKind::Pragma
        } else {
            CommentKind::Line
        };
    }
    let text = comment.span.source_text(source);
    if comment.is_annotation()
        || comment.is_legal()
        || text[2..text.len() - 2].trim_start().starts_with('@') && !text.starts_with("/**")
    {
        CommentKind::Pragma
    } else if text.starts_with("/**") && text != "/**/" {
        CommentKind::Jsdoc
    } else {
        CommentKind::Block
    }
}

impl Tokens {
    /// The table of a document, in the dialect its path selects (TSX when it has none or an
    /// unknown extension).
    pub fn of(document: &solid_kernel::Document<'_>) -> Result<Self, LexError> {
        Self::lex(document.source, crate::lenient_source_type(document.path))
    }
}

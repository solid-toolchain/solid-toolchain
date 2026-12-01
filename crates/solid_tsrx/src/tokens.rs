//! The lossless token table of a `.tsrx` source (D7 for TSRX): the same
//! [`solid_syntax::tokens::Tokens`] a TSX module has, with the same queries, over the authored
//! TSRX bytes. Built only when a tool asks ([`solid_syntax::Module::tokens`] on a module from
//! `lower_module_with_origin`, or [`lex`]); the compile never builds it.
//!
//! **How.** TSRX is TSX plus a few constructs (`@if`, `@for`, `@switch`, `@try`, `@{ ... }`,
//! raw `<style>`/`<script>` text). The scanner's parser projection ([`project_for_parser`], the
//! one the lowering parses) is legal TSX with affine segments back to the authored bytes. So:
//!
//! 1. lay out the projection with oxc's lexer ([`Tokens::lex`], which decides regex, templates,
//!    JSX text and `>>` from the parser's context);
//! 2. carry every entry that lies inside one segment back to its authored offset with its kind
//!    (a whitespace or line-break run may be cut at a segment's edge; a token may not);
//! 3. take the raw text of each `<style>`/`<script>` element as one [`Kind::JSXText`] token
//!    (it is raw text, not TSX);
//! 4. lay out what is left, the TSRX-only bytes the projection rewrote, with a small lexer: `@`
//!    is [`Kind::At`], a word is its keyword kind or [`Kind::Ident`] (`@for` is `At`, `For`;
//!    `@pending` is `At`, `Ident`), punctuators and strings by their kinds, and trivia as
//!    [`Tokens::lex`] lays it out. Anything else is [`LexError::Unclassified`], never a silent
//!    loss.
//!
//! So every TSX token of a `.tsrx` file has the kind oxc gives it, and the TSRX constructs reuse
//! oxc's kinds; no new kind is needed. `crates/solid_tsrx/tests/tokens.rs` checks every `.tsrx`
//! input in the repository with [`Tokens::check_lossless`].

use oxc_span::{SourceType, Span};
use oxc_syntax::{
    identifier::{is_identifier_part, is_identifier_start, is_white_space},
    line_terminator::is_line_terminator,
};
use solid_syntax::tokens::{CommentKind, EntryKind, Kind, LexError, Tokens};
use tsrx_syntax::{project_for_parser, scan_for_parser};

/// The table of a `.tsrx` source. [`LexError::Fatal`] when the source does not scan or its
/// projection does not lex (a source the compile refuses too).
pub fn lex(source: &str) -> Result<Tokens, LexError> {
    let overlay = scan_for_parser(source).map_err(|_| LexError::Fatal)?;
    let projection = project_for_parser(source, &overlay).map_err(|_| LexError::Fatal)?;
    let projected = Tokens::lex(projection.source(), SourceType::tsx()).map_err(|error| {
        // The projection's offsets mean nothing to the caller.
        match error {
            LexError::Fatal | LexError::Overlap { .. } | LexError::Unclassified { .. } => {
                LexError::Fatal
            }
        }
    })?;

    // Raw text: one token per non-empty `<style>`/`<script>` body.
    let view = overlay.view();
    let mut raw = view
        .style_blocks
        .iter()
        .map(|block| block.content)
        .chain(view.script_blocks.iter().map(|block| block.content))
        .filter(|content| content.start < content.end)
        .map(|content| (content.start, content.end))
        .collect::<Vec<_>>();
    raw.sort_unstable();
    let in_raw = |start: u32, end: u32| {
        let index = raw.partition_point(|&(_, raw_end)| raw_end <= start);
        raw.get(index)
            .is_some_and(|&(raw_start, _)| raw_start < end)
    };

    // Projected entries carried back, as (authored start, authored end, kind).
    let mut pieces = Vec::with_capacity(projected.len());
    for segment in projection.view().segments {
        let (from, to) = (segment.projected.start, segment.projected.end);
        if from >= to {
            continue;
        }
        let Some(mut entry) = projected.entry_at(from) else {
            continue;
        };
        while entry < projected.len() {
            let span = projected.span(entry);
            if span.start >= to {
                break;
            }
            let (start, end) = (span.start.max(from), span.end.min(to));
            let kind = projected.kind(entry);
            let whole = start == span.start && end == span.end;
            if whole || matches!(kind, EntryKind::Whitespace | EntryKind::Newline) {
                let authored = (
                    segment.original_start + (start - from),
                    segment.original_start + (end - from),
                );
                if !in_raw(authored.0, authored.1) {
                    pieces.push((authored.0, authored.1, kind));
                }
            }
            entry += 1;
        }
    }
    pieces.extend(
        raw.iter()
            .map(|&(start, end)| (start, end, EntryKind::Token(Kind::JSXText))),
    );
    pieces.sort_unstable_by_key(|&(start, end, _)| (start, end));

    let mut layout = Layout {
        source,
        entries: Vec::with_capacity(pieces.len() + 16),
        at: 0,
    };
    for (start, end, kind) in pieces {
        if start < layout.at {
            // Two segments carried the same bytes (or overlapping runs): the first one stands.
            continue;
        }
        layout.gap(start)?;
        layout.entries.push((start, kind));
        layout.at = end;
    }
    layout.gap(source.len() as u32)?;
    Ok(Tokens::from_entries(source.len() as u32, layout.entries))
}

/// [`lex`] as a [`solid_syntax::Lexer`]: the table, or `None` when the source cannot be laid out.
pub fn lex_table(source: &str) -> Option<Tokens> {
    lex(source).ok()
}

struct Layout<'s> {
    source: &'s str,
    entries: Vec<(u32, EntryKind)>,
    at: u32,
}

impl Layout<'_> {
    /// Lays out the authored bytes from the cursor to `end` that no projected entry covers.
    fn gap(&mut self, end: u32) -> Result<(), LexError> {
        while self.at < end {
            let start = self.at;
            let rest = &self.source[start as usize..end as usize];
            let character = rest.chars().next().unwrap_or_default();
            let (kind, length) = if start == 0 && character == '\u{feff}' {
                (EntryKind::Bom, character.len_utf8())
            } else if start == 0 && rest.starts_with("#!") {
                (
                    EntryKind::Comment(CommentKind::Hashbang),
                    rest.find(is_line_terminator).unwrap_or(rest.len()),
                )
            } else if is_line_terminator(character) {
                (EntryKind::Newline, character.len_utf8())
            } else if is_white_space(character) {
                (EntryKind::Whitespace, character.len_utf8())
            } else if rest.starts_with("//") {
                let length = rest.find(is_line_terminator).unwrap_or(rest.len());
                (EntryKind::Comment(comment_kind(&rest[..length])), length)
            } else if let Some(body) = rest.strip_prefix("/*") {
                let Some(close) = body.find("*/") else {
                    return Err(self.unclassified(end));
                };
                let length = close + 4;
                (EntryKind::Comment(comment_kind(&rest[..length])), length)
            } else if is_identifier_start(character) {
                let length = rest
                    .char_indices()
                    .find(|&(_, c)| !is_identifier_part(c))
                    .map_or(rest.len(), |(index, _)| index);
                (
                    EntryKind::Token(Kind::match_keyword(&rest[..length])),
                    length,
                )
            } else if character == '"' || character == '\'' {
                let Some(length) = string_length(rest, character) else {
                    return Err(self.unclassified(end));
                };
                (EntryKind::Token(Kind::Str), length)
            } else if character.is_ascii_digit() {
                let length = rest
                    .char_indices()
                    .find(|&(_, c)| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
                    .map_or(rest.len(), |(index, _)| index);
                (EntryKind::Token(Kind::Decimal), length)
            } else if let Some((kind, length)) = punctuator(rest) {
                (EntryKind::Token(kind), length)
            } else {
                return Err(self.unclassified(end));
            };
            self.entries.push((start, kind));
            self.at = start + length as u32;
        }
        Ok(())
    }

    fn unclassified(&self, end: u32) -> LexError {
        let rest = &self.source[self.at as usize..end as usize];
        let length = rest.chars().next().map_or(1, char::len_utf8);
        LexError::Unclassified {
            span: Span::new(self.at, self.at + length as u32),
        }
    }
}

/// The kind of a comment by its text, as [`Tokens::lex`] classifies oxc's comments.
fn comment_kind(text: &str) -> CommentKind {
    if let Some(line) = text.strip_prefix("//") {
        let line = line.trim_start();
        return if line.starts_with('@') || line.starts_with('#') || line.starts_with('!') {
            CommentKind::Pragma
        } else {
            CommentKind::Line
        };
    }
    let inner = &text[2..text.len() - 2];
    if text.starts_with("/*!")
        || inner.contains("@license")
        || inner.contains("@preserve")
        || (inner.trim_start().starts_with('@') && !text.starts_with("/**"))
    {
        CommentKind::Pragma
    } else if text.starts_with("/**") && text != "/**/" {
        CommentKind::Jsdoc
    } else {
        CommentKind::Block
    }
}

/// The length of the string literal opening `rest` with `quote`, quotes included.
fn string_length(rest: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    for (index, character) in rest.char_indices().skip(1) {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            c if c == quote => return Some(index + 1),
            c if is_line_terminator(c) => return None,
            _ => {}
        }
    }
    None
}

/// The punctuator opening `rest`, longest first.
fn punctuator(rest: &str) -> Option<(Kind, usize)> {
    const PUNCTUATORS: &[(&str, Kind)] = &[
        ("...", Kind::Dot3),
        ("===", Kind::Eq3),
        ("!==", Kind::Neq2),
        ("=>", Kind::Arrow),
        ("==", Kind::Eq2),
        ("!=", Kind::Neq),
        ("&&", Kind::Amp2),
        ("||", Kind::Pipe2),
        ("??", Kind::Question2),
        ("?.", Kind::QuestionDot),
        ("@", Kind::At),
        ("(", Kind::LParen),
        (")", Kind::RParen),
        ("{", Kind::LCurly),
        ("}", Kind::RCurly),
        ("[", Kind::LBrack),
        ("]", Kind::RBrack),
        (";", Kind::Semicolon),
        (":", Kind::Colon),
        (",", Kind::Comma),
        (".", Kind::Dot),
        ("<", Kind::LAngle),
        (">", Kind::RAngle),
        ("/", Kind::Slash),
        ("=", Kind::Eq),
        ("?", Kind::Question),
        ("!", Kind::Bang),
        ("+", Kind::Plus),
        ("-", Kind::Minus),
        ("*", Kind::Star),
        ("%", Kind::Percent),
        ("&", Kind::Amp),
        ("|", Kind::Pipe),
        ("^", Kind::Caret),
        ("~", Kind::Tilde),
    ];
    PUNCTUATORS
        .iter()
        .find(|(text, _)| rest.starts_with(text))
        .map(|&(text, kind)| (kind, text.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> Vec<(EntryKind, &str)> {
        let tokens = lex(source).expect("lays out");
        tokens.check_lossless(source).expect("lossless");
        tokens
            .entries()
            .map(|(kind, span)| (kind, span.source_text(source)))
            .collect()
    }

    #[test]
    fn tsrx_constructs_reuse_oxc_kinds() {
        let source = "export function V(p) @{\n  @if (p.ok) { <b>{p.x}</b> } @else { <i /> }\n}";
        let entries = kinds(source);
        let tokens = entries
            .iter()
            .filter(|(kind, _)| kind.is_token())
            .map(|&(kind, text)| (kind, text))
            .collect::<Vec<_>>();
        assert!(
            tokens.contains(&(EntryKind::Token(Kind::At), "@")),
            "{tokens:?}"
        );
        assert!(
            tokens.contains(&(EntryKind::Token(Kind::If), "if")),
            "{tokens:?}"
        );
        assert!(
            tokens.contains(&(EntryKind::Token(Kind::Else), "else")),
            "{tokens:?}"
        );
        assert!(tokens.contains(&(EntryKind::Token(Kind::Export), "export")));
        assert!(tokens.contains(&(EntryKind::Token(Kind::LAngle), "<")));
    }

    #[test]
    fn style_text_is_one_token_and_comments_are_trivia() {
        let source = "// lead\nexport function V() @{ /* c */ <div><style>.a { color: red; }</style></div> }";
        let entries = kinds(source);
        assert!(entries.contains(&(EntryKind::Token(Kind::JSXText), ".a { color: red; }")));
        assert!(entries.contains(&(EntryKind::Comment(CommentKind::Line), "// lead")));
        assert!(entries.contains(&(EntryKind::Comment(CommentKind::Block), "/* c */")));
    }

    #[test]
    fn the_queries_answer_on_tsrx() {
        let source = "export const a = 1; // why\nexport function V() @{ <p /> }";
        let tokens = lex(source).unwrap();
        let first = Span::new(0, 19);
        assert_eq!(
            tokens.find_token(first, Kind::Export),
            Some(Span::new(0, 6))
        );
        assert_eq!(
            tokens.with_trailing_whitespace(Span::new(0, 6)),
            Span::new(0, 7)
        );
        let trailing = tokens.trailing_comments(first);
        assert_eq!(trailing.len(), 1);
        assert_eq!(tokens.span(trailing[0]).source_text(source), "// why");
    }

    #[test]
    fn a_source_that_does_not_scan_is_fatal() {
        assert_eq!(
            lex("export function V() @{ <p>").err(),
            Some(LexError::Fatal)
        );
    }
}

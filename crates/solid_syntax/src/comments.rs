//! What the module's comments mean (FACTS2 K): one classifier for every comment that tells a
//! tool something, and a side table of the module's comments answering "which comments lie in
//! this span" and "does any of them mean something" by binary search.
//!
//! **The classifier is the readers' own code.** Each comment reader of the compiler and the
//! facts calls the function here that decides its kind ([`jsx_import_source`],
//! [`refresh_file_mode`], [`is_refresh_component`], [`ts_check_pragma`], [`is_coverage_ignore`]),
//! and [`classify`] calls the same functions, so the two cannot drift: a comment the compiler
//! reads as a pragma is never [`Kinds::PLAIN`].
//!
//! **Confident core.** [`Meaning::None`] only when no comment starts inside the span. A comment
//! no known reader takes is plain only when its text gives no sign of a tool: one opening with `@`
//! or `#` (`/* @foo */`, an unknown tool's annotation, a custom static marker spelled that way) is
//! [`Kinds::ANNOTATION`], meaningful. Each kind is a superset of what its reader accepts (any
//! `@jsx` is [`Kinds::JSX_PRAGMA`] although the compiler reads one exact form), so an edit that
//! refuses meaningful comments refuses at least every comment a tool reads. A configured static
//! marker that neither opens with `@` nor is `@once`/`@static` is not known here: the static
//! marker is an option, not a fact of the text.
//!
//! **Lossless and once.** The table ([`CommentTable`]) holds every comment of the module, in
//! source order, with its span: built once per document on first use (`Module::comment_table`),
//! one pass that also reads what the compile asks of comments (the import source, the refresh
//! pragmas: the cost of main's own two scans); each comment's kinds are classified once, on the
//! first question about meaning. Then O(log n) per query. Spans only: the table never holds a
//! node, and the compile's later re-attachment of coverage pragmas (which changes a comment's
//! `attached_to`, never its span or text) leaves it valid.

use std::ops::Range;

use oxc_ast::ast::{Comment, CommentContent};
use oxc_span::Span;
use oxc_syntax::{identifier::is_white_space, line_terminator::is_line_terminator};

/// What a comment means, as a bit set. Empty is a plain comment ([`Kinds::PLAIN`]).
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Kinds(u16);

impl Kinds {
    /// User prose: no tool reads it.
    pub const PLAIN: Kinds = Kinds(0);
    /// `@jsxImportSource <source>` as the compiler reads it for `requireImportSource`
    /// ([`jsx_import_source`]).
    pub const JSX_IMPORT_SOURCE: Kinds = Kinds(1 << 0);
    /// Any `@jsx` (`@jsx`, `@jsxFrag`, `@jsxRuntime`, `@jsxImportSource` in any form): Babel,
    /// TypeScript and esbuild read them, and the call facts treat a module with one as not
    /// rendering through Solid.
    pub const JSX_PRAGMA: Kinds = Kinds(1 << 1);
    /// Any `@refresh` (`skip`, `reload`, `component`): the refresh pass.
    pub const REFRESH: Kinds = Kinds(1 << 2);
    /// `@once` or `@static`, the compiler's static markers (the default and Legacy's).
    pub const STATIC_MARKER: Kinds = Kinds(1 << 3);
    /// TypeScript: `@ts-check`/`@ts-nocheck` ([`ts_check_pragma`]), any other `@ts-`
    /// (`@ts-ignore`, `@ts-expect-error`), a `/// <reference .../>` or `/// <amd-...>` directive.
    pub const TS_DIRECTIVE: Kinds = Kinds(1 << 4);
    /// A JSDoc comment (`/** ... */`) holding a tag (`@type`, `@param`, `@typedef`,
    /// `@deprecated`, ...): `checkJs` types from it.
    pub const JSDOC: Kinds = Kinds(1 << 5);
    /// A coverage annotation: `istanbul`/`c8`/`v8 ignore ...`, `node:coverage` or
    /// `deno-coverage-ignore`.
    pub const COVERAGE: Kinds = Kinds(1 << 6);
    /// A minifier annotation: `@__PURE__`/`#__PURE__`, `__NO_SIDE_EFFECTS__`, `__KEY__`.
    pub const PURE: Kinds = Kinds(1 << 7);
    /// A bundler's magic comment: `webpackChunkName` and the other `webpack*`/`turbopack*`
    /// options, `@vite-ignore`.
    pub const BUNDLER_MAGIC: Kinds = Kinds(1 << 8);
    /// A legal comment minifiers keep: `/*!`, `//!`, `@license`, `@preserve`.
    pub const LEGAL: Kinds = Kinds(1 << 9);
    /// A linter or formatter directive: `eslint-*`, `eslint ...` configuration, `global(s)`,
    /// `exported`, `jshint`, `tslint:`, `prettier-ignore`, `biome-ignore` (and Rome's
    /// `rome-ignore`), `oxlint-*`, `deno-lint-ignore`, `deno-fmt-ignore`, `dprint-ignore`,
    /// `stylelint-*`, JetBrains' `noinspection`, Flow's `$FlowFixMe` family.
    pub const LINT_DIRECTIVE: Kinds = Kinds(1 << 10);
    /// No known reader, but the text opens with `@` or `#`: an annotation of a tool not listed
    /// here.
    pub const ANNOTATION: Kinds = Kinds(1 << 11);

    const NAMES: [(Kinds, &'static str); 12] = [
        (Kinds::JSX_IMPORT_SOURCE, "jsx-import-source"),
        (Kinds::JSX_PRAGMA, "jsx-pragma"),
        (Kinds::REFRESH, "refresh"),
        (Kinds::STATIC_MARKER, "static-marker"),
        (Kinds::TS_DIRECTIVE, "ts-directive"),
        (Kinds::JSDOC, "jsdoc"),
        (Kinds::COVERAGE, "coverage"),
        (Kinds::PURE, "pure"),
        (Kinds::BUNDLER_MAGIC, "bundler-magic"),
        (Kinds::LEGAL, "legal"),
        (Kinds::LINT_DIRECTIVE, "lint-directive"),
        (Kinds::ANNOTATION, "annotation"),
    ];

    pub fn is_plain(self) -> bool {
        self.0 == 0
    }

    pub fn contains(self, other: Kinds) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn intersects(self, other: Kinds) -> bool {
        self.0 & other.0 != 0
    }

    /// The names of the kinds set, in a fixed order (for messages and tests).
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        Kinds::NAMES
            .into_iter()
            .filter(move |(kind, _)| self.contains(*kind))
            .map(|(_, name)| name)
    }
}

impl std::ops::BitOr for Kinds {
    type Output = Kinds;
    fn bitor(self, other: Kinds) -> Kinds {
        Kinds(self.0 | other.0)
    }
}

impl std::ops::BitOrAssign for Kinds {
    fn bitor_assign(&mut self, other: Kinds) {
        self.0 |= other.0;
    }
}

impl std::fmt::Debug for Kinds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_plain() {
            return f.write_str("Kinds(plain)");
        }
        f.debug_tuple("Kinds")
            .field(&self.names().collect::<Vec<_>>().join("|"))
            .finish()
    }
}

/// What the comments inside a span mean together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meaning {
    /// No comment starts inside the span.
    None,
    /// Comments, every one plain.
    Plain,
    /// At least one comment means something; the union of their kinds.
    Some(Kinds),
}

/// The file's refresh mode from its comments: the first `@refresh skip` or `@refresh reload`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileRefresh {
    Skip,
    Reload,
}

/// One comment of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Delimiters included; a line comment's span ends before its line break.
    pub span: Span,
    /// A `//` comment (it ends at a line break, which an edit must keep).
    pub line: bool,
    /// oxc's annotation kind ([`classify`] adds it to the text's kinds).
    pub content: CommentContent,
}

/// The module's comments with their meaning, in source order (see the module documentation):
/// owned by the module (`Module::comment_table`), read through [`Comments`], the view that pairs
/// it with its source.
///
/// Built in one pass that answers what the compile asks before any check (the declared import
/// sources, the refresh pragmas) with the same functions [`classify`] uses, cheaper than main's
/// own two scans; the kinds of every comment are classified once, on the first question about
/// meaning ([`Comments::kinds`]), so a compile that never asks never pays for them.
#[derive(Clone, Debug, Default)]
pub struct CommentTable {
    entries: Vec<Entry>,
    /// Each entry's kinds, and their union.
    kinds: std::sync::OnceLock<(Box<[Kinds]>, Kinds)>,
    /// The spans of the sources `@jsxImportSource` declares, as the compiler reads them.
    import_sources: Vec<Span>,
    refresh: Option<FileRefresh>,
    /// The entries [`is_refresh_component`] accepts (indices, as in the program's comments).
    refresh_components: Vec<u32>,
}

impl CommentTable {
    /// The table of `comments` (sorted by position, as a program holds them) over `source`.
    pub fn of(comments: &[Comment], source: &str) -> Self {
        let mut table = CommentTable {
            entries: Vec::with_capacity(comments.len()),
            ..CommentTable::default()
        };
        for (index, comment) in comments.iter().enumerate() {
            solid_kernel::work::tick();
            let line = comment.is_line();
            table.entries.push(Entry {
                span: comment.span,
                line,
                content: comment.content,
            });
            let Some(text) = text_of(source, comment.span) else {
                continue;
            };
            let body = body(text, line);
            if body.contains("@jsxImportSource")
                && let Some(declared) = jsx_import_source(body)
            {
                let start = declared.as_ptr() as usize - source.as_ptr() as usize;
                table
                    .import_sources
                    .push(Span::sized(start as u32, declared.len() as u32));
            }
            if body.contains("@refresh") {
                if table.refresh.is_none() {
                    table.refresh = refresh_file_mode(body);
                }
                if is_refresh_component(text, line) {
                    table.refresh_components.push(index as u32);
                }
            }
        }
        table
    }

    /// The table read over `source`, the text it was built from.
    pub fn with<'t>(&'t self, source: &'t str) -> Comments<'t> {
        Comments {
            table: self,
            source,
        }
    }
}

/// A [`CommentTable`] with its source: every query.
#[derive(Clone, Copy, Debug)]
pub struct Comments<'t> {
    table: &'t CommentTable,
    source: &'t str,
}

impl<'t> Comments<'t> {
    pub fn entries(self) -> &'t [Entry] {
        &self.table.entries
    }

    /// Each entry's kinds ([`classify`]), computed for every comment on the first call.
    pub fn kinds(self) -> &'t [Kinds] {
        &self.classified().0
    }

    /// The union of every comment's kinds.
    pub fn all(self) -> Kinds {
        self.classified().1
    }

    fn classified(self) -> &'t (Box<[Kinds]>, Kinds) {
        self.table.kinds.get_or_init(|| {
            let mut all = Kinds::PLAIN;
            let kinds = self
                .table
                .entries
                .iter()
                .map(|entry| {
                    // A span that is not this source's (a tree rewritten since) is not read: it
                    // counts as an annotation, never plain.
                    let kinds = text_of(self.source, entry.span)
                        .map_or(Kinds::ANNOTATION, |text| {
                            classify(text, entry.line, entry.content)
                        });
                    all |= kinds;
                    kinds
                })
                .collect();
            (kinds, all)
        })
    }

    /// The indices of the comments starting inside `span` (O(log n)).
    pub fn in_span(self, span: Span) -> Range<usize> {
        solid_kernel::work::tick();
        let entries = &self.table.entries;
        let first = entries.partition_point(|entry| entry.span.start < span.start);
        let end = entries[first..].partition_point(|entry| entry.span.start < span.end);
        first..first + end
    }

    /// What the comments starting inside `span` mean.
    pub fn meaning(self, span: Span) -> Meaning {
        let range = self.in_span(span);
        if range.is_empty() {
            return Meaning::None;
        }
        let mut kinds = Kinds::PLAIN;
        for &entry in &self.kinds()[range] {
            solid_kernel::work::tick();
            kinds |= entry;
        }
        if kinds.is_plain() {
            Meaning::Plain
        } else {
            Meaning::Some(kinds)
        }
    }

    /// The comment starting exactly at `offset`.
    pub fn starting_at(self, offset: u32) -> Option<&'t Entry> {
        let entries = &self.table.entries;
        let index = entries.partition_point(|entry| entry.span.start < offset);
        entries
            .get(index)
            .filter(|entry| entry.span.start == offset)
    }

    /// [`ending_at`] on the table.
    pub fn ending_at(self, end: u32) -> Option<&'t Entry> {
        let entries = &self.table.entries;
        let index = entries.partition_point(|entry| entry.span.start < end);
        let entry = entries.get(index.checked_sub(1)?)?;
        (entry.span.end >= end).then_some(entry)
    }

    /// [`Comments::ending_at`] with the comment's kinds (O(log n)).
    pub fn kinds_ending_at(self, end: u32) -> Option<(&'t Entry, Kinds)> {
        let entries = &self.table.entries;
        let index = entries.partition_point(|entry| entry.span.start < end);
        let index = index.checked_sub(1)?;
        let entry = &entries[index];
        (entry.span.end >= end).then(|| (entry, self.kinds()[index]))
    }

    /// Whether a comment declares `@jsxImportSource <source>` as the compiler reads it
    /// ([`jsx_import_source`]): `requireImportSource`'s test.
    pub fn declares_jsx_import_source(self, source: &str) -> bool {
        self.table
            .import_sources
            .iter()
            .any(|&span| text_of(self.source, span) == Some(source))
    }

    /// The file's refresh mode: the first comment that reads `@refresh skip` or `@refresh
    /// reload` ([`refresh_file_mode`]), `None` without one.
    pub fn refresh(self) -> Option<FileRefresh> {
        self.table.refresh
    }

    /// The comments that read `@refresh component` ([`is_refresh_component`]), as indices into
    /// the program's comments (the table's order).
    pub fn refresh_components(self) -> &'t [u32] {
        &self.table.refresh_components
    }
}

fn text_of(source: &str, span: Span) -> Option<&str> {
    source.get(span.start as usize..span.end as usize)
}

/// The comment whose text ends at `end`, an offset with the whitespace before it trimmed (the
/// end of `source[..at].trim_end()`): the last comment starting before `end` when it reaches
/// it. A line comment's span runs to the line break, so it can reach past `end` by whitespace
/// ending the line (`// note   ⏎`): looking for a comment whose span ends exactly at `end`
/// misses it. `comments` sorted by position, as a program holds them.
pub fn ending_at(comments: &[Comment], end: u32) -> Option<&Comment> {
    let index = comments.partition_point(|comment| comment.span.start < end);
    let comment = comments.get(index.checked_sub(1)?)?;
    (comment.span.end >= end).then_some(comment)
}

/// The comment's text without its delimiters (oxc's `content_span`: after `//`, or between
/// `/*` and `*/`).
pub fn body(text: &str, line: bool) -> &str {
    if line {
        text.get(2..).unwrap_or("")
    } else {
        text.get(2..text.len().saturating_sub(2)).unwrap_or("")
    }
}

/// What the comment spelled `text` (delimiters included) means. `content` is oxc's annotation
/// kind, which oxc sets from the comment's position as well as its text: it only adds kinds.
pub fn classify(text: &str, line: bool, content: CommentContent) -> Kinds {
    // Each scan below reads the text once.
    solid_kernel::work::add(text.len());
    let body = body(text, line);
    let trimmed = body.trim_matches(is_js_whitespace);
    let mut kinds = Kinds::PLAIN;
    if body.contains("@jsx") {
        kinds |= Kinds::JSX_PRAGMA;
        if jsx_import_source(body).is_some() {
            kinds |= Kinds::JSX_IMPORT_SOURCE;
        }
    }
    if body.contains("@refresh") {
        kinds |= Kinds::REFRESH;
    }
    if trimmed == "@once" || trimmed == "@static" {
        kinds |= Kinds::STATIC_MARKER;
    }
    if (line && ts_check_pragma(body).is_some())
        || contains_ignore_ascii_case(body, "@ts-")
        || (line && is_triple_slash_directive(body))
    {
        kinds |= Kinds::TS_DIRECTIVE;
    }
    if !line && text.starts_with("/**") && text != "/**/" && has_jsdoc_tag(body) {
        kinds |= Kinds::JSDOC;
    }
    if is_coverage_ignore(trimmed)
        || is_tool_ignore(trimmed, "v8")
        || body.contains("node:coverage")
        || trimmed.starts_with("deno-coverage-ignore")
        || matches!(
            content,
            CommentContent::CoverageIgnore | CommentContent::CoverageIgnoreFile
        )
    {
        kinds |= Kinds::COVERAGE;
    }
    if body.contains("__PURE__")
        || body.contains("__NO_SIDE_EFFECTS__")
        || body.contains("__KEY__")
        || matches!(
            content,
            CommentContent::Pure
                | CommentContent::PureNotApplied
                | CommentContent::NoSideEffects
                | CommentContent::NoSideEffectsNotApplied
                | CommentContent::PropertyKey
        )
    {
        kinds |= Kinds::PURE;
    }
    if has_option(body, "webpack")
        || has_option(body, "turbopack")
        || body.contains("@vite-ignore")
        || matches!(
            content,
            CommentContent::Webpack | CommentContent::Vite | CommentContent::Turbopack
        )
    {
        kinds |= Kinds::BUNDLER_MAGIC;
    }
    if text.starts_with("/*!")
        || text.starts_with("//!")
        || body.contains("@license")
        || body.contains("@preserve")
        || matches!(content, CommentContent::Legal | CommentContent::JsdocLegal)
    {
        kinds |= Kinds::LEGAL;
    }
    if is_lint_directive(trimmed) {
        kinds |= Kinds::LINT_DIRECTIVE;
    }
    if kinds.is_plain() {
        // `/** @x */` and `/*# x */` open with `*`/`#` after the JSDoc star.
        let opening = trimmed
            .trim_start_matches('*')
            .trim_start_matches(is_js_whitespace);
        if opening.starts_with('@') || opening.starts_with('#') {
            kinds |= Kinds::ANNOTATION;
        }
    }
    kinds
}

/// The source `@jsxImportSource` declares, as the compiler reads it (`requireImportSource`):
/// exactly one occurrence of the pragma in the comment's body (delimiters removed), the
/// declared source being the rest with whitespace trimmed.
pub fn jsx_import_source(body: &str) -> Option<&str> {
    let mut pieces = body.split("@jsxImportSource");
    pieces.next();
    match (pieces.next(), pieces.next()) {
        (Some(rest), None) => Some(rest.trim()),
        _ => None,
    }
}

/// The import source Solid 2.0.4's JSX runtime is named by (its `jsxImportSource`, and the
/// compiler's default `moduleName`).
pub const SOLID_JSX_IMPORT_SOURCE: &str = "@solidjs/web";

/// Whether a comment's body (delimiters removed) names a JSX transform or runtime other than
/// Solid's own: any `@jsx…` pragma (`@jsx`, `@jsxFrag`, `@jsxRuntime`, `@jsxImportSource`
/// with any other source, or more than once), unless the comment's one `@jsx` is
/// `@jsxImportSource @solidjs/web` ([`SOLID_JSX_IMPORT_SOURCE`]), its source read as the next
/// JSX transform reads it: the first word after the pragma (Babel's `@jsxImportSource\s+(\S+)`
/// per line, TypeScript's the same), whatever follows on the next lines (review 4 B4: a
/// JSDoc block with `@vitest-environment jsdom` under the pragma names Solid's runtime). A
/// configured `moduleName` does not reach the facts, so any other source names another
/// runtime here (conservative). Wherever the comment sits: Babel and the compiler read a
/// pragma in any comment.
pub fn names_other_jsx(body: &str) -> bool {
    if !body.contains("@jsx") {
        return false;
    }
    let Some((before, rest)) = body.split_once("@jsxImportSource") else {
        return true;
    };
    before.contains("@jsx")
        || rest.contains("@jsx")
        || rest.split_whitespace().next() != Some(SOLID_JSX_IMPORT_SOURCE)
}

/// Whether any of `comments` (sorted by position, as a program holds them) names another JSX
/// transform or runtime than Solid's ([`names_other_jsx`]): Solid's transform is then not
/// taken to compile the module's JSX. The one reading of the facts (`Calls::solid_jsx`), the
/// constants and the module summaries share.
pub fn other_jsx_runtime(comments: &[Comment], source: &str) -> bool {
    comments.iter().any(|comment| {
        text_of(source, comment.span)
            .is_some_and(|text| names_other_jsx(body(text, comment.is_line())))
    })
}

/// The refresh pass's file pragma in a comment's body (delimiters removed): `@refresh skip` or
/// `@refresh reload`, the whole body with whitespace trimmed.
pub fn refresh_file_mode(body: &str) -> Option<FileRefresh> {
    match body.trim() {
        "@refresh skip" => Some(FileRefresh::Skip),
        "@refresh reload" => Some(FileRefresh::Reload),
        _ => None,
    }
}

/// Whether the comment spelled `text` (delimiters included) reads `@refresh component`, as the
/// refresh pass reads a declaration's pragma: a line comment without its leading slashes, a
/// block comment without its `/*` and `*/` runs, whitespace trimmed.
pub fn is_refresh_component(text: &str, line: bool) -> bool {
    let content = if line {
        text.trim_start_matches("//")
    } else {
        text.trim_start_matches("/*").trim_end_matches("*/")
    };
    content.trim() == "@refresh component"
}

/// TypeScript's `@ts-check` (`Some(true)`) or `@ts-nocheck` (`Some(false)`) in a line
/// comment's body (after `//`), as TypeScript 7's scanner reads it: an optional third `/`, ASCII
/// spaces and tabs only, `@`, then the longest run of ASCII letters and `-`, compared without
/// ASCII case. Where the comment must sit (before the first token, a line comment) is the
/// caller's: `solid_semantic::pragmas`.
pub fn ts_check_pragma(body: &str) -> Option<bool> {
    let content = body.strip_prefix('/').unwrap_or(body);
    let rest = content.trim_start_matches([' ', '\t']).strip_prefix('@')?;
    let end = rest
        .find(|c: char| !(c.is_ascii_alphabetic() || c == '-'))
        .unwrap_or(rest.len());
    let name = &rest[..end];
    if name.eq_ignore_ascii_case("ts-check") {
        Some(true)
    } else if name.eq_ignore_ascii_case("ts-nocheck") {
        Some(false)
    } else {
        None
    }
}

/// The canonical spelling of [`ts_check_pragma`], which every TypeScript reads alike: an
/// optional third `/`, ASCII spaces and tabs, `@`, then `ts-check` or `ts-nocheck` (ASCII case
/// aside) ending the comment or followed by an ASCII space, a tab or `:`. TypeScript 6
/// (`/^\/\/\/?\s*@([^\s:]+)/`, the name lower-cased) and 7 (the name a run of ASCII letters and
/// `-`) read it the same.
pub fn ts_check_canonical(body: &str) -> Option<bool> {
    let content = body.strip_prefix('/').unwrap_or(body);
    let rest = content.trim_start_matches([' ', '\t']).strip_prefix('@')?;
    let end = rest.find([' ', '\t', ':']).unwrap_or(rest.len());
    let name = &rest[..end];
    if name.eq_ignore_ascii_case("ts-check") {
        Some(true)
    } else if name.eq_ignore_ascii_case("ts-nocheck") {
        Some(false)
    } else {
        None
    }
}

/// Whether a line comment's body is, as a whole, a directive line naming `@ts-check` or
/// `@ts-nocheck` in some spelling: an optional third `/`, whitespace of any kind, `@`, then a
/// name (up to whitespace or `:`) that begins with `ts-check` or `ts-nocheck`, lower-cased by
/// Unicode rules (`@ts-nocheck2`, `@TS-Checked`, `\u{a0}@ts-nocheck`): every comment TypeScript
/// 6 (`/^\/\/\/?\s*@([^\s:]+)/`) or 7 ([`ts_check_pragma`]) takes as a pragma, and its near
/// misses. Prose that mentions the pragma (`// see ts-check`,
/// `// TODO @ts-nocheck`) is no directive line. Where such a line is not
/// [`ts_check_canonical`], the TypeScript versions may disagree on it.
pub fn ts_check_like(body: &str) -> bool {
    let separator = |c: char| is_js_whitespace(c) || c == '\u{feff}';
    let content = body.strip_prefix('/').unwrap_or(body);
    let Some(rest) = content.trim_start_matches(separator).strip_prefix('@') else {
        return false;
    };
    let end = rest
        .find(|c: char| separator(c) || c == ':')
        .unwrap_or(rest.len());
    // Lower-cased by Unicode rules, as TypeScript 6 does (U+212A is a `k`); TypeScript 7's
    // name, a run of ASCII letters and `-` from the same start, begins this one.
    let name = rest[..end].to_lowercase();
    name.starts_with("ts-check") || name.starts_with("ts-nocheck")
}

/// A coverage pragma as Babel's coverage handling reads it, `/^\s*(istanbul|c8)\s+ignore\b/`
/// (`\b` ASCII-word based as in JS), on the comment's text without delimiters.
pub fn is_coverage_ignore(comment: &str) -> bool {
    is_tool_ignore(comment, "istanbul") || is_tool_ignore(comment, "c8")
}

fn is_tool_ignore(comment: &str, tool: &str) -> bool {
    let comment = comment.trim_start();
    let Some(rest) = comment.strip_prefix(tool) else {
        return false;
    };
    if !rest.chars().next().is_some_and(char::is_whitespace) {
        return false;
    }
    let Some(rest) = rest.trim_start().strip_prefix("ignore") else {
        return false;
    };
    !rest
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_alphanumeric() || character == '_')
}

/// `/// <reference .../>`, `/// <amd-module .../>`, `/// <amd-dependency .../>`: the body after
/// `//` starts with the third `/`.
pub(crate) fn is_triple_slash_directive(body: &str) -> bool {
    body.strip_prefix('/').is_some_and(|rest| {
        let rest = rest.trim_start_matches(is_js_whitespace);
        rest.starts_with("<reference") || rest.starts_with("<amd-")
    })
}

/// A JSDoc tag: `@` then an ASCII letter.
fn has_jsdoc_tag(body: &str) -> bool {
    body.match_indices('@').any(|(at, _)| {
        solid_kernel::work::tick();
        body[at + 1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
    })
}

/// `prefix` followed by an ASCII uppercase letter: `webpackChunkName`, `turbopackOptional`.
fn has_option(body: &str, prefix: &str) -> bool {
    body.match_indices(prefix).any(|(at, _)| {
        solid_kernel::work::tick();
        body[at + prefix.len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_uppercase())
    })
}

fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    let needle = needle.as_bytes();
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

fn is_lint_directive(trimmed: &str) -> bool {
    let word_end = trimmed
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == ':' || c == '_'))
        .unwrap_or(trimmed.len());
    let word = &trimmed[..word_end];
    word == "eslint"
        || word.starts_with("eslint-")
        || word == "global"
        || word == "globals"
        || word == "exported"
        || word == "jshint"
        || word == "prettier-ignore"
        || word.starts_with("biome-ignore")
        || word.starts_with("oxlint-")
        || word == "oxlint"
        || word.starts_with("deno-lint-ignore")
        || word.starts_with("deno-fmt-ignore")
        || word.starts_with("dprint-ignore")
        || word.starts_with("rome-ignore")
        || word.starts_with("stylelint-")
        || word == "noinspection"
        || word.starts_with("tslint:")
        || trimmed.starts_with("$Flow")
}

/// Whether the comment spelled `text` (delimiters included), of `kinds` ([`classify`]), means
/// something for the node after it rather than for the file: a TypeScript directive other than
/// a `// @ts-check` / `// @ts-nocheck` pragma (`@ts-ignore`, `@ts-expect-error`), a minifier,
/// coverage, lint, formatter or refresh annotation, a JSDoc type, an unknown tool's
/// annotation. An edit that removes the node after one moves it onto the next node: the
/// removals refuse (`solid_check::fix`), and the fix check fails such a fix by the tools' own
/// spellings (`solid_fuzz::fixes::moved_directive`).
pub fn applies_to_next(text: &str, line: bool, kinds: Kinds) -> bool {
    let next = Kinds::PURE
        | Kinds::COVERAGE
        | Kinds::JSDOC
        | Kinds::LINT_DIRECTIVE
        | Kinds::REFRESH
        | Kinds::ANNOTATION;
    if kinds.intersects(next) {
        return true;
    }
    kinds.contains(Kinds::TS_DIRECTIVE) && !(line && ts_check_pragma(body(text, true)).is_some())
}

/// A linter or formatter directive about the whole file that its tool reads only before the
/// file's first statement (`solid_syntax::head`): `deno-lint-ignore-file`,
/// `deno-fmt-ignore-file`, `dprint-ignore-file`, `biome-ignore-all`, `rome-ignore-all`. A
/// superset: any comment opening with one of them.
pub fn is_file_directive(body: &str) -> bool {
    let trimmed = body.trim_start_matches(is_js_whitespace);
    [
        "deno-lint-ignore-file",
        "deno-fmt-ignore-file",
        "dprint-ignore-file",
        "biome-ignore-all",
        "rome-ignore-all",
    ]
    .iter()
    .any(|directive| trimmed.starts_with(directive))
}

fn is_js_whitespace(c: char) -> bool {
    is_white_space(c) || is_line_terminator(c)
}

//! Edits that remove one node from a list (FACTS2 K): an attribute from its element, an
//! argument from its call, a property from its object literal, a named import from its braces, a
//! statement from its block. A rule asks for a [`Removal`] instead of cutting text itself, so every
//! fix that deletes a node keeps the same guarantees:
//!
//! - **The rest of the file parses as before.** The text deleted around the node is whitespace
//!   only, never a line break ending a `//` comment (a later `>` or `}` would land in the comment:
//!   rev-facts-pr28 B1), and two tokens the node separated never meet (a space stays between
//!   them).
//! - **Comments outside the node stay where they are**; one inside the deleted text is deleted
//!   with the node only when it is plain ([`PlainComments::Drop`]), and a comment that means
//!   something ([`solid_syntax::comments::Kinds`]: a pragma, a directive, an annotation) refuses
//!   the edit ([`Refusal::Meaningful`]) instead of being deleted or moved (rev2-facts-pr28 B3,
//!   sol-facts-pr28 #3). So does a comment right before the node that applies to the next node
//!   (`@__PURE__`, `@ts-ignore`, `eslint-disable-next-line`, ...): it would apply to the node
//!   after the removed one (fable-pr50 K2).
//! - **An argument is cut only between its separators**: the parse keeps no parentheses, so a
//!   parenthesized argument (`f((a))`) is refused ([`Refusal::Layout`], fable-pr50 K1).
//! - **A property goes with its own comma**: the comma after it when there is one (a trailing
//!   comma included), else the one before it, unless a comment stands between that comma and
//!   the property: then the comma stays, as a trailing comma, and the comment with it (it may
//!   end the line of the property before).
//! - **A named import goes with its own comma**: the comma after it when there is one (a
//!   trailing comma included), else the one before it, unless a comment stands between that
//!   comma and the specifier: then the comma stays, as a trailing comma, and the comment with it
//!   (it may end the line of the specifier before: gate-pr34 C). The only one leaves `{ }`,
//!   which is still an import of the module (its evaluation stays).
//! - **Statements keep their boundaries.** When the statement before relied on automatic
//!   semicolon insertion and the one after starts with a token that would continue it (`(`, `[`,
//!   a template, `+`, `/`, ...), the edit writes the `;` the line break stood for (sol-pr13:
//!   `const n = seed()` then `(() => {})` must not become a call). Removing the first statement
//!   of a body whose next one is a string would make that string a directive: refused.
//!
//! Each answer is local: whitespace scans around the node and O(log n) lookups in the module's
//! comment table (`Module::comment_table`), so a rule may ask once per report.
//!
//! What is not checked here is what the node's absence means (a removed argument changes the
//! call's arity, a removed declaration its bindings): the rule's proof.

use oxc_ast::ast::{
    Argument, Directive, ExportDefaultDeclarationKind, ImportDeclarationSpecifier,
    JSXAttributeItem, ObjectPropertyKind, Statement,
};
use oxc_span::{GetSpan, Span};
use oxc_syntax::{identifier::is_white_space, line_terminator::is_line_terminator};
use solid_kernel::Edit;
use solid_syntax::Module;
use solid_syntax::comments::{self, Entry, Kinds, Meaning};
use solid_syntax::head;

/// What to do with a plain comment inside the deleted text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlainComments {
    /// Delete it with the node (it is part of the node's text).
    #[default]
    Drop,
    /// Refuse the edit ([`Refusal::Comment`]).
    Refuse,
}

/// The edit that removes a node, or why there is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Removal {
    /// The edits, in source order (one deletion, and the `;` an ASI boundary needs).
    Edits(Vec<Edit>),
    Refused(Refusal),
}

impl Removal {
    /// The edits, when the removal is not refused.
    pub fn edits(self) -> Option<Vec<Edit>> {
        match self {
            Removal::Edits(edits) => Some(edits),
            Removal::Refused(_) => None,
        }
    }
}

/// Why a node cannot be removed safely.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The deleted text holds a comment that means something (these kinds).
    Meaningful(Kinds),
    /// The deleted text holds a plain comment and the caller keeps them.
    Comment,
    /// Removing the statement makes the next one, a string, a directive (`"use strict"`).
    Directive,
    /// The text around the node is not what its list says (no index, or a separator missing:
    /// a tree whose spans are not this source's).
    Layout,
}

/// Removes `attributes[index]` from its element.
pub fn remove_attribute(
    module: &Module<'_>,
    attributes: &[JSXAttributeItem<'_>],
    index: usize,
    plain: PlainComments,
) -> Removal {
    let Some(attribute) = attributes.get(index) else {
        return Removal::Refused(Refusal::Layout);
    };
    let text = Text::new(module);
    let deleted = text.node_with_space(attribute.span());
    text.finish(attribute.span(), deleted, plain, Vec::new())
}

/// Removes `arguments[index]` from its call (or `new`), with the comma that separates it.
pub fn remove_argument(
    module: &Module<'_>,
    arguments: &[Argument<'_>],
    index: usize,
    plain: PlainComments,
) -> Removal {
    let Some(argument) = arguments.get(index) else {
        return Removal::Refused(Refusal::Layout);
    };
    let text = Text::new(module);
    let span = argument.span();
    // The parse keeps no parentheses: the argument's span is inside them, so `(a)` must be
    // seen around it (fable-pr50 K1). Only whitespace and comments between it and the call's
    // `(` or `)`, or a comma.
    let closes = text.next_significant(span.end);
    if !matches!(text.byte(closes), Some(b',' | b')')) {
        return Removal::Refused(Refusal::Layout);
    }
    let opens = text.previous_significant(span.start);
    let previous = |at: u32| at.checked_sub(1).and_then(|at| text.byte(at));
    let parenthesized = match previous(opens) {
        Some(b',') => index == 0,
        // The call's `(` comes before the first argument, after its callee or type arguments,
        // never after another `(` or a `,`: those mean the argument's own.
        Some(b'(') => {
            index > 0
                || previous(text.previous_significant(opens - 1))
                    .is_none_or(|byte| matches!(byte, b'(' | b','))
        }
        _ => true,
    };
    if parenthesized {
        return Removal::Refused(Refusal::Layout);
    }
    let deleted = if index + 1 < arguments.len() {
        // `a, b` → `b`: the argument, its comma and the whitespace after the comma (a comment
        // after the comma stays, before `b`).
        let comma = text.next_significant(span.end);
        if text.byte(comma) != Some(b',') {
            return Removal::Refused(Refusal::Layout);
        }
        Span::new(span.start, text.whitespace_after(comma + 1))
    } else if index > 0 {
        // `a, b` → `a`: from the comma before `b` (a comment between `a` and its comma stays).
        Span::new(opens - 1, span.end)
    } else {
        // The only argument, and its trailing comma when it has one.
        let after = text.next_significant(span.end);
        Span::new(
            span.start,
            if text.byte(after) == Some(b',') {
                after + 1
            } else {
                span.end
            },
        )
    };
    text.finish(span, deleted, plain, Vec::new())
}

/// Removes `properties[index]` from its object literal, with the comma that separates it.
pub fn remove_property(
    module: &Module<'_>,
    properties: &[ObjectPropertyKind<'_>],
    index: usize,
    plain: PlainComments,
) -> Removal {
    let Some(property) = properties.get(index) else {
        return Removal::Refused(Refusal::Layout);
    };
    remove_separated(&Text::new(module), property.span(), index == 0, plain)
}

/// Removes `specifiers[index]`, a named import (`{ a }`, `{ a as b }`), from its braces, with
/// the comma that separates it. A default or namespace specifier is refused
/// ([`Refusal::Layout`]): removing it is no edit inside the braces.
pub fn remove_specifier(
    module: &Module<'_>,
    specifiers: &[ImportDeclarationSpecifier<'_>],
    index: usize,
    plain: PlainComments,
) -> Removal {
    let Some(ImportDeclarationSpecifier::ImportSpecifier(specifier)) = specifiers.get(index) else {
        return Removal::Refused(Refusal::Layout);
    };
    // The first in the braces: a default import before it is separated by the comma outside.
    let first = index == 0
        || !matches!(
            specifiers[index - 1],
            ImportDeclarationSpecifier::ImportSpecifier(_)
        );
    remove_separated(&Text::new(module), specifier.span, first, plain)
}

/// Removes the item at `span` from a comma-separated list (`first`: no item before it in the
/// list): with the comma after it when there is one, else the one before it, unless a comment
/// stands between that comma and the item (then the comma stays, a trailing one).
fn remove_separated(text: &Text<'_, '_>, span: Span, first: bool, plain: PlainComments) -> Removal {
    let after = text.next_significant(span.end);
    let deleted = if text.byte(after) == Some(b',') {
        // `a, b` → `b`, `a,⏎` → nothing: the item and its comma, as one node.
        text.node_with_space(Span::new(span.start, after + 1))
    } else if !first {
        let comma = text.previous_significant(span.start);
        if comma == 0 || text.byte(comma - 1) != Some(b',') {
            return Removal::Refused(Refusal::Layout);
        }
        if text.whitespace_after(comma) == span.start {
            // `a, b` → `a`: from the comma before.
            Span::new(comma - 1, span.end)
        } else {
            // A comment between: the comma stays, a trailing one (`a, // c⏎ b` → `a, // c⏎`).
            text.node_with_space(span)
        }
    } else {
        // The only item: `{ a }` → `{ }`.
        text.node_with_space(span)
    };
    text.finish(span, deleted, plain, Vec::new())
}

/// Removes `statements[index]` from its list. `directives` is the prologue of a program or
/// function body holding the list (`None` for a block, a `switch` case or a static block, where
/// no string becomes a directive).
pub fn remove_statement(
    module: &Module<'_>,
    directives: Option<&[Directive<'_>]>,
    statements: &[Statement<'_>],
    index: usize,
    plain: PlainComments,
) -> Removal {
    let Some(statement) = statements.get(index) else {
        return Removal::Refused(Refusal::Layout);
    };
    let text = Text::new(module);
    let next = statements.get(index + 1);
    // The first statement after the prologue: a string after it would join the prologue.
    if index == 0
        && directives.is_some()
        && let Some(Statement::ExpressionStatement(next)) = next
        && matches!(text.byte(next.span.start), Some(b'"' | b'\''))
    {
        return Removal::Refused(Refusal::Directive);
    }
    // The statement before, when it ends where automatic semicolon insertion put the end.
    let previous = match index.checked_sub(1) {
        Some(previous) => {
            let previous = &statements[previous];
            needs_terminator(previous).then(|| previous.span())
        }
        None => directives
            .and_then(<[Directive<'_>]>::last)
            .map(|directive| directive.span),
    };
    let mut inserted = Vec::new();
    if let (Some(previous), Some(next)) = (previous, next)
        && text.byte(previous.end.saturating_sub(1)) != Some(b';')
        && text
            .byte(next.span().start)
            .is_some_and(continues_expression)
    {
        inserted.push(Edit::new(Span::empty(previous.end), ";"));
    }
    let deleted = text.node_with_space(statement.span());
    text.finish(statement.span(), deleted, plain, inserted)
}

/// Whether a statement ends where a line break (or the next token) ends it, not with `;` or
/// a block: what automatic semicolon insertion closes, so a token after it may continue it.
fn needs_terminator(mut statement: &Statement<'_>) -> bool {
    // A loop, not a recursion: an `else if` chain or nested loops are as deep as the source.
    loop {
        statement = match statement {
            Statement::IfStatement(statement) => statement
                .alternate
                .as_ref()
                .unwrap_or(&statement.consequent),
            Statement::ForStatement(statement) => &statement.body,
            Statement::ForInStatement(statement) => &statement.body,
            Statement::ForOfStatement(statement) => &statement.body,
            Statement::WhileStatement(statement) => &statement.body,
            Statement::WithStatement(statement) => &statement.body,
            Statement::LabeledStatement(statement) => &statement.body,
            _ => break,
        };
    }
    match statement {
        Statement::BlockStatement(_)
        | Statement::ClassDeclaration(_)
        | Statement::EmptyStatement(_)
        | Statement::SwitchStatement(_)
        | Statement::TryStatement(_)
        | Statement::DoWhileStatement(_)
        | Statement::TSInterfaceDeclaration(_)
        | Statement::TSEnumDeclaration(_)
        | Statement::TSNamespaceDeclaration(_)
        | Statement::TSGlobalDeclaration(_) => false,
        Statement::FunctionDeclaration(function) => function.body.is_none(),
        Statement::TSExternalModuleDeclaration(module) => module.body.is_none(),
        Statement::ExportDeclaration(export) => declaration_needs_terminator(&export.declaration),
        Statement::ExportDefaultDeclaration(export) => {
            !matches!(
                &export.declaration,
                ExportDefaultDeclarationKind::FunctionDeclaration(function)
                    if function.body.is_some()
            ) && !matches!(
                &export.declaration,
                ExportDefaultDeclarationKind::ClassDeclaration(_)
                    | ExportDefaultDeclarationKind::TSInterfaceDeclaration(_)
            )
        }
        // Expressions, declarations of variables, jumps, imports, type aliases and every other
        // kind: a following token may continue them.
        _ => true,
    }
}

fn declaration_needs_terminator(declaration: &oxc_ast::ast::Declaration<'_>) -> bool {
    use oxc_ast::ast::Declaration;
    match declaration {
        Declaration::FunctionDeclaration(function) => function.body.is_none(),
        Declaration::ClassDeclaration(_)
        | Declaration::TSInterfaceDeclaration(_)
        | Declaration::TSEnumDeclaration(_)
        | Declaration::TSNamespaceDeclaration(_)
        | Declaration::TSGlobalDeclaration(_) => false,
        Declaration::TSExternalModuleDeclaration(module) => module.body.is_none(),
        _ => true,
    }
}

/// A first character that continues an expression after a line break: the statement before
/// would take it (`a⏎(b)` is a call, `a⏎[b]` an index, `` a⏎`b` `` a tagged template, `a⏎/b/g`
/// a division, `a⏎<T>b` a comparison).
fn continues_expression(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b'['
            | b'`'
            | b'+'
            | b'-'
            | b'/'
            | b'*'
            | b'%'
            | b','
            | b'.'
            | b'?'
            | b'<'
            | b'>'
            | b'='
            | b'&'
            | b'|'
            | b'^'
            | b'!'
            | b':'
    )
}

struct Text<'m, 'a> {
    source: &'a str,
    module: &'m Module<'a>,
}

impl<'m, 'a> Text<'m, 'a> {
    fn new(module: &'m Module<'a>) -> Self {
        Self {
            source: module.source(),
            module,
        }
    }

    fn byte(&self, at: u32) -> Option<u8> {
        self.source.as_bytes().get(at as usize).copied()
    }

    /// The offset after the whitespace (line breaks included) from `at`.
    fn whitespace_after(&self, at: u32) -> u32 {
        let rest = &self.source[at as usize..];
        let skipped = rest.len() - rest.trim_start_matches(is_js_whitespace).len();
        solid_kernel::work::add(skipped + 1);
        at + skipped as u32
    }

    /// The offset of the whitespace (line breaks included) ending at `at`.
    fn whitespace_before(&self, at: u32) -> u32 {
        let kept = self.source[..at as usize]
            .trim_end_matches(is_js_whitespace)
            .len();
        solid_kernel::work::add(at as usize - kept + 1);
        kept as u32
    }

    /// Whether a comment ends at `at` (a space after it reads better than `*//>`).
    fn ends_comment(&self, at: u32) -> bool {
        self.module
            .comment_table()
            .ending_at(at)
            .is_some_and(|comment| comment.span.end == at)
    }

    /// The offset after the last character before `at` that is neither whitespace nor inside
    /// a comment (0 at the start of the source).
    fn previous_significant(&self, mut at: u32) -> u32 {
        let table = self.module.comment_table();
        loop {
            at = self.whitespace_before(at);
            // A line comment's span holds the spaces before its line break.
            match table.ending_at(at) {
                Some(comment) => at = comment.span.start,
                None => return at,
            }
        }
    }

    /// Whether only whitespace, comments and a `#!` line come before `at`, the start of a run
    /// of comments (or of the node).
    fn first_in_file(&self, at: u32) -> bool {
        at == 0
            || (self.source.starts_with("#!")
                && !self.source[..at as usize].contains(is_line_terminator))
    }

    /// The kinds of a comment that means something only before the file's first token
    /// (`solid_syntax::head::is_positional`: a `// @ts-check` / `// @ts-nocheck` pragma, a `///`
    /// directive, a `@jsx` pragma) among the comments between `at` and the next token.
    fn pragma_after(&self, at: u32) -> Option<Kinds> {
        let table = self.module.comment_table();
        let range = table.in_span(Span::new(at, self.next_significant(at)));
        let entries = &table.entries()[range.clone()];
        entries
            .iter()
            .zip(&table.kinds()[range])
            .find(|(comment, kinds)| {
                self.source
                    .get(comment.span.start as usize..comment.span.end as usize)
                    .is_some_and(|text| head::is_positional(text, comment.line, **kinds))
            })
            .map(|(_, kinds)| *kinds)
    }

    /// The first offset from `at` that is neither whitespace nor inside a comment.
    fn next_significant(&self, mut at: u32) -> u32 {
        let table = self.module.comment_table();
        loop {
            at = self.whitespace_after(at);
            match table.starting_at(at) {
                Some(comment) => at = comment.span.end,
                None => return at,
            }
        }
    }

    /// `node` with the whitespace on one side of it, so the list reads as if the node had never
    /// been written:
    ///
    /// - alone on its line: the whole line, its line break included (`⏎··b⏎` → `⏎`);
    /// - spaces before it on its line: with those spaces (`a b` → `a`), unless a comment ends
    ///   right before them and the node is last (`/* c */ b/>` → `/* c */ />`);
    /// - otherwise with the spaces after it, up to a line break.
    ///
    /// No line break is deleted but the node's own line's, so the one ending a `//` comment
    /// before the node always stays.
    fn node_with_space(&self, node: Span) -> Span {
        let before = self.whitespace_before(node.start);
        let after = self.whitespace_after(node.end);
        let leading = &self.source[before as usize..node.start as usize];
        let trailing = &self.source[node.end as usize..after as usize];
        // The start and end of the source count as line breaks.
        let break_before = before == 0 || leading.contains(is_line_terminator);
        let break_after =
            after as usize == self.source.len() || trailing.contains(is_line_terminator);
        if break_before && break_after {
            Span::new(
                before + last_break_end(leading),
                node.end + first_break_end(trailing),
            )
        } else if !break_before
            && !leading.is_empty()
            && !(trailing.is_empty() && self.ends_comment(before))
        {
            Span::new(before, node.end)
        } else {
            // Up to a line break after the node, never through it.
            let end = trailing.find(is_line_terminator).unwrap_or(trailing.len());
            Span::new(node.start, node.end + end as u32)
        }
    }

    /// The removal of `deleted` (which holds `node`, plus `inserted`), after the comment
    /// checks; a space stays where two tokens would otherwise meet.
    fn finish(
        &self,
        node: Span,
        deleted: Span,
        plain: PlainComments,
        mut inserted: Vec<Edit>,
    ) -> Removal {
        let table = self.module.comment_table();
        match table.meaning(deleted) {
            Meaning::None => {}
            Meaning::Plain if plain == PlainComments::Drop => {}
            Meaning::Plain => return Removal::Refused(Refusal::Comment),
            Meaning::Some(kinds) => return Removal::Refused(Refusal::Meaningful(kinds)),
        }
        // A comment before the node that applies to the next node (`@__PURE__`, `@ts-ignore`,
        // `eslint-disable-next-line`, ...) stays and would apply to the node after the removed
        // one (fable-pr50 K2): the whole run of comments before it, since `tsc` skips `//`
        // lines after a directive and a minifier reads `@__PURE__` through any comment (K2b).
        // Each node walks only its own run.
        let mut before = self.whitespace_before(node.start);
        while let Some((comment, kinds)) = table.kinds_ending_at(before) {
            solid_kernel::work::tick();
            if applies_to_next(kinds, comment, self.source) {
                return Removal::Refused(Refusal::Meaningful(kinds));
            }
            before = self.whitespace_before(comment.span.start);
        }
        // Removing the file's first statement makes the comments after it the file's leading
        // ones: a `// @ts-check` / `// @ts-nocheck`, a `///` directive or a `@jsx` pragma there
        // would become the file's (`solid_syntax::head`). Fixes applied together are checked
        // again on their combined result (`solid_syntax::head::keep_head`, issue #57).
        if self.first_in_file(before)
            && let Some(kinds) = self.pragma_after(node.end)
        {
            return Removal::Refused(Refusal::Meaningful(kinds));
        }
        let before = self.source[..deleted.start as usize].chars().next_back();
        let after = self.source[deleted.end as usize..].chars().next();
        let replacement = match (before, after) {
            (Some(before), Some(after)) if may_join(before, after) => " ",
            _ => "",
        };
        inserted.push(Edit::new(deleted, replacement));
        inserted.sort_by_key(|edit| (edit.span.start, edit.span.end));
        Removal::Edits(inserted)
    }
}

/// Whether `comment` (of `kinds`) means something for the node after it rather than for the
/// file: a TypeScript directive other than a `// @ts-check` / `// @ts-nocheck` pragma, a
/// minifier, coverage, lint or refresh annotation, a JSDoc type, an unknown tool's annotation.
fn applies_to_next(kinds: Kinds, comment: &Entry, source: &str) -> bool {
    let next = Kinds::PURE
        | Kinds::COVERAGE
        | Kinds::JSDOC
        | Kinds::LINT_DIRECTIVE
        | Kinds::REFRESH
        | Kinds::ANNOTATION;
    if kinds.intersects(next) {
        return true;
    }
    kinds.contains(Kinds::TS_DIRECTIVE)
        && !(comment.line
            && source
                .get(comment.span.start as usize..comment.span.end as usize)
                .and_then(|text| comments::ts_check_pragma(comments::body(text, true)))
                .is_some())
}

/// Whether `before` then `after`, with nothing between, could lex differently than with a space
/// between: two word characters (`a b`), a word and a `.` (`a .5`), or two operator characters
/// (`+ +`, `/ /`, `< !`). Brackets, quotes, `;` and `,` never join.
fn may_join(before: char, after: char) -> bool {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '\\') || !c.is_ascii();
    let operator = |c: char| "+-*/%&|^!=<>?.:~#@".contains(c);
    if is_js_whitespace(before) || is_js_whitespace(after) {
        return false;
    }
    (word(before) && word(after))
        || (operator(before) && operator(after))
        || (word(before) && after == '.')
        || (before == '.' && word(after))
}

/// The length of `text` up to and including its last line break.
fn last_break_end(text: &str) -> u32 {
    text.rfind(is_line_terminator).map_or(0, |at| {
        (at + text[at..].chars().next().map_or(1, char::len_utf8)) as u32
    })
}

/// The length of `text` up to and including its first line break (`\r\n` is one), all of
/// `text` when it has none (the end of the source).
fn first_break_end(text: &str) -> u32 {
    let Some(at) = text.find(is_line_terminator) else {
        return text.len() as u32;
    };
    let rest = &text[at..];
    let length = if rest.starts_with("\r\n") {
        2
    } else {
        rest.chars().next().map_or(1, char::len_utf8)
    };
    (at + length) as u32
}

fn is_js_whitespace(c: char) -> bool {
    is_white_space(c) || is_line_terminator(c)
}

//! The origin audit (ARCHITECTURE.md D11): over every `.tsrx` input, the lowered module's spans
//! are in the `.tsrx` file and the origin table tells authored nodes from generated ones.
//!
//! - every non-empty span lies inside the source, on character boundaries;
//! - every node the table calls authored reads, at its span, the text its kind spells (an
//!   identifier its name, a string its quotes, an element its `<...>`, a `return` its keyword,
//!   ...), and starts and ends on token boundaries of the `.tsrx` token table: a generated node
//!   that borrowed an authored span (`<Match>` over an `@case` block, a code block's `return`
//!   over `@{ ... }`) fails both, so none is misread as authored;
//! - every node the table calls generated with a non-empty span is one the lowering built (it
//!   does not read as its own text, or it is one of the shapes the lowering builds);
//! - recording changes nothing: the tree is the one `lower_module` builds.

mod common;

use std::collections::BTreeMap;

use oxc_allocator::Allocator;
use oxc_ast::{AstKind, ast::JSXElementName};
use oxc_ast_visit::Visit;
use oxc_codegen::Codegen;
use oxc_span::{GetSpan, Span};
use solid_syntax::{origin::Origin, tokens::Tokens};

#[derive(Default)]
struct Totals {
    files: usize,
    refused: Vec<String>,
    nodes: usize,
    authored: usize,
    unspanned: usize,
    borrowed: BTreeMap<String, usize>,
    trailing_trivia: usize,
    failures: Vec<String>,
}

/// What an authored node of `kind` must read at its span, or `None` when nothing short is known.
fn reads_as_itself(kind: &AstKind<'_>, text: &str) -> Option<bool> {
    let quoted = |text: &str| {
        text.len() >= 2
            && (text.starts_with('"') && text.ends_with('"')
                || text.starts_with('\'') && text.ends_with('\''))
    };
    Some(match kind {
        AstKind::IdentifierReference(node) => text == node.name.as_str(),
        AstKind::BindingIdentifier(node) => text == node.name.as_str(),
        AstKind::IdentifierName(node) => text == node.name.as_str(),
        AstKind::LabelIdentifier(node) => text == node.name.as_str(),
        AstKind::JSXIdentifier(node) => text == node.name.as_str(),
        AstKind::PrivateIdentifier(node) => text.strip_prefix('#') == Some(node.name.as_str()),
        AstKind::StringLiteral(_) => quoted(text),
        AstKind::BooleanLiteral(node) => text == if node.value { "true" } else { "false" },
        AstKind::NullLiteral(_) => text == "null",
        AstKind::NumericLiteral(node) => node.raw.is_none_or(|raw| raw.as_str() == text),
        AstKind::TemplateLiteral(_) => text.starts_with('`') && text.ends_with('`'),
        AstKind::JSXText(node) => text == node.raw.unwrap_or(node.value).as_str(),
        AstKind::JSXElement(_) | AstKind::JSXOpeningElement(_) | AstKind::JSXClosingElement(_) => {
            text.starts_with('<') && text.ends_with('>')
        }
        AstKind::JSXFragment(_) => text.starts_with("<>") && text.ends_with("</>"),
        AstKind::JSXExpressionContainer(_) => text.starts_with('{') && text.ends_with('}'),
        AstKind::ObjectExpression(_) => text.starts_with('{') && text.ends_with('}'),
        AstKind::ArrayExpression(_) => text.starts_with('[') && text.ends_with(']'),
        AstKind::ReturnStatement(_) => text.starts_with("return"),
        AstKind::IfStatement(_) => text.starts_with("if"),
        AstKind::ImportDeclaration(_) => text.starts_with("import"),
        AstKind::ExportNamedDeclaration(_) | AstKind::ExportDefaultDeclaration(_) => {
            text.starts_with("export")
        }
        AstKind::VariableDeclaration(_) => ["const", "let", "var", "using", "await"]
            .iter()
            .any(|keyword| text.starts_with(keyword)),
        AstKind::CallExpression(_) | AstKind::NewExpression(_) => text.ends_with(')'),
        AstKind::BinaryExpression(node) => text.contains(node.operator.as_str()),
        AstKind::ArrowFunctionExpression(_) => text.contains("=>"),
        _ => return None,
    })
}

/// Whether the generated node `kind` is a shape the lowering builds over a borrowed span.
fn lowering_shape(kind: &AstKind<'_>, text: &str) -> bool {
    const BUILT_INS: [&str; 7] = [
        "Show", "For", "Switch", "Match", "Errored", "Loading", "Dynamic",
    ];
    // A built-in, or the alias the lowering writes it under where the module binds its name
    // (`_Match`, `_Match2`).
    let is_built_in = |name: &str| {
        let alias = name
            .strip_prefix('_')
            .map(|alias| alias.trim_end_matches(|ch: char| ch.is_ascii_digit()));
        BUILT_INS.contains(&name) || alias.is_some_and(|alias| BUILT_INS.contains(&alias))
    };
    let built_in = |name: &JSXElementName<'_>| is_built_in(name.to_string().as_str());
    match kind {
        AstKind::JSXElement(element) => built_in(&element.opening_element.name),
        AstKind::JSXOpeningElement(element) => built_in(&element.name),
        AstKind::JSXClosingElement(element) => built_in(&element.name),
        AstKind::IdentifierReference(node) => is_built_in(node.name.as_str()),
        AstKind::JSXIdentifier(node) => {
            ["when", "each", "keyed", "fallback", "component"].contains(&node.name.as_str())
        }
        // The lowering's own wrappers and callbacks, and the strings JSX text becomes.
        AstKind::JSXAttribute(_)
        | AstKind::JSXExpressionContainer(_)
        | AstKind::ArrowFunctionExpression(_)
        | AstKind::FormalParameters(_)
        | AstKind::FormalParameter(_)
        | AstKind::FunctionBody(_)
        | AstKind::ExpressionStatement(_)
        | AstKind::ReturnStatement(_)
        | AstKind::CallExpression(_)
        | AstKind::BinaryExpression(_)
        | AstKind::StringLiteral(_)
        | AstKind::JSXText(_) => true,
        _ => reads_as_itself(kind, text) == Some(false),
    }
}

struct Audit<'s> {
    name: &'s str,
    source: &'s str,
    origin: &'s Origin,
    tokens: &'s Tokens,
    totals: &'s mut Totals,
}

impl Audit<'_> {
    fn fail(&mut self, what: &str, kind: &AstKind<'_>, span: Span) {
        let text = self
            .source
            .get(span.start as usize..span.end as usize)
            .unwrap_or("<not a slice>");
        let text = text.chars().take(60).collect::<String>();
        self.totals.failures.push(format!(
            "{}: {what}: {} {span:?} {text:?}",
            self.name,
            kind.debug_name()
        ));
    }

    fn on_token_boundaries(&self, span: Span) -> bool {
        let starts = self
            .tokens
            .entry_starting_at(span.start)
            .is_some_and(|entry| self.tokens.kind(entry).is_token());
        let ends = self
            .tokens
            .entry_ending_at(span.end)
            .is_some_and(|entry| self.tokens.kind(entry).is_token());
        starts && ends
    }
}

impl<'a> Visit<'a> for Audit<'_> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        self.totals.nodes += 1;
        let span = kind.span();
        if span.is_empty() {
            self.totals.unspanned += 1;
            if !self.origin.is_generated(kind) {
                self.fail("an unspanned node is not generated", &kind, span);
            }
            return;
        }
        let Some(text) = self.source.get(span.start as usize..span.end as usize) else {
            self.fail(
                "span outside the source or splitting a character",
                &kind,
                span,
            );
            return;
        };
        if self.origin.is_generated(kind) {
            *self
                .totals
                .borrowed
                .entry(kind.debug_name().into_owned())
                .or_default() += 1;
            if !lowering_shape(&kind, text) {
                self.fail("a generated node the lowering does not build", &kind, span);
            }
            return;
        }
        self.totals.authored += 1;
        if reads_as_itself(&kind, text) == Some(false) {
            self.fail("an authored node does not read as itself", &kind, span);
        }
        let inside_one_token = matches!(
            kind,
            AstKind::Program(_) | AstKind::TemplateElement(_) | AstKind::JSXEmptyExpression(_)
        );
        if !inside_one_token && !self.on_token_boundaries(span) {
            // Known: a statement the scanner ended with a `;` before line-leading markup keeps
            // the line break and indentation before that `;` in its span (`b++\n  ` for `b++`).
            let trimmed = text.trim_end().len() as u32;
            let statement = matches!(
                kind,
                AstKind::ExpressionStatement(_) | AstKind::VariableDeclaration(_)
            );
            if statement
                && trimmed < text.len() as u32
                && self.on_token_boundaries(Span::new(span.start, span.start + trimmed))
            {
                self.totals.trailing_trivia += 1;
            } else {
                self.fail("an authored node is not on token boundaries", &kind, span);
            }
        }
    }
}

/// Every non-empty span of the tree, in visit order, and its print.
fn shape(program: &oxc_ast::ast::Program<'_>) -> (Vec<(String, Span)>, String) {
    struct Spans(Vec<(String, Span)>);
    impl<'a> Visit<'a> for Spans {
        fn enter_node(&mut self, kind: AstKind<'a>) {
            self.0.push((kind.debug_name().into_owned(), kind.span()));
        }
    }
    let mut spans = Spans(Vec::new());
    spans.visit_program(program);
    (spans.0, Codegen::new().build(program).code)
}

#[test]
fn lowered_tsrx_spans_are_authored_or_marked_generated() {
    let mut totals = Totals::default();
    for (name, source) in common::inputs() {
        let allocator = Allocator::default();
        let Ok((lowered, origin)) = solid_tsrx::lower_module_with_origin(
            &allocator,
            &source,
            Some(&name),
            solid_tsrx::DEFAULT_MODULE_NAME,
        ) else {
            totals.refused.push(name);
            continue;
        };
        totals.files += 1;
        let tokens = lowered
            .module
            .tokens()
            .unwrap_or_else(|| panic!("{name}: no token table"));
        let mut audit = Audit {
            name: &name,
            source: &source,
            origin: &origin,
            tokens,
            totals: &mut totals,
        };
        audit.visit_program(&lowered.module.program);

        let plain_allocator = Allocator::default();
        let plain = solid_tsrx::lower_module(
            &plain_allocator,
            &source,
            Some(&name),
            solid_tsrx::DEFAULT_MODULE_NAME,
        )
        .expect("lowers without recording too");
        assert!(
            shape(&plain.module.program) == shape(&lowered.module.program),
            "{name}: recording the origin changed the tree"
        );
        assert!(
            plain.module.tokens().is_none(),
            "{name}: the compile's module has no lexer"
        );
    }
    eprintln!(
        "origin: {} files ({} refused: {:?}), {} nodes: {} authored ({} statements ending on trivia), {} unspanned, borrowed {:?}",
        totals.files,
        totals.refused.len(),
        totals.refused,
        totals.nodes,
        totals.authored,
        totals.trailing_trivia,
        totals.unspanned,
        totals.borrowed,
    );
    assert!(
        totals.failures.is_empty(),
        "{} failures:\n{}",
        totals.failures.len(),
        totals.failures.join("\n")
    );
    assert!(totals.files >= 75, "{} lowered", totals.files);
    assert!(!totals.borrowed.is_empty(), "the borrowed spans are found");
}

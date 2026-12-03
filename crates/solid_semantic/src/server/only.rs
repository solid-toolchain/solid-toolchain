//! Server-only code: which functions and scopes run only on the server. Computed from the tree
//! and its scopes, on demand (no `Needs` flag: the JSX transform does not read it, so a compile
//! never computes it). The lint rules (`solid_check`) report nothing there: JSX in it is
//! rendered once, on the server, and nothing in it is reactive.
//!
//! What it shares with the server-function pass ([`super::analyze`]): the directive and its
//! test ([`super::has_directive`]: the same directive text, the module's own directives or a
//! function body's). What it adds: a function of the module that is not exported and is
//! referenced only from server code runs only there too (a markup helper or a component only a
//! server function renders). The pass's sites are not that set: they leave out object methods
//! (never extracted) and functions nested in an extracted one, which still run only on the
//! server; and its client dead-code removal ([`crate::dce`]) describes what the client build
//! drops, by name, after extraction.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use solid_syntax::Module;

use super::has_directive;

/// The code that runs only on the server: the bodies of functions whose directives hold the
/// server directive (`"use server"`, `ServerOptions::directive`), or the whole module when its
/// own directives do; and, to a fixed point, every function of the module that is not exported
/// and is referenced only from server code (or from itself).
#[derive(Debug, Default)]
pub struct ServerOnly {
    module: bool,
    spans: Vec<Span>,
    /// The spans no other span holds, by start: [`ServerOnly::holds`]'s binary search.
    outer: Outer,
}

/// Spans with every span another one holds dropped, sorted by start. Their ends then rise with
/// their starts, so of the spans starting at or before a span's start the last one reaches
/// furthest: it holds the span if any does.
#[derive(Debug, Default)]
struct Outer(Vec<Span>);

impl Outer {
    fn new(spans: &[Span]) -> Self {
        let mut sorted = spans.to_vec();
        sorted.sort_unstable_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
        let mut outer: Vec<Span> = Vec::with_capacity(sorted.len());
        for span in sorted {
            if outer.last().is_none_or(|last| span.end > last.end) {
                outer.push(span);
            }
        }
        Self(outer)
    }

    fn holds(&self, span: Span) -> bool {
        match self.0.partition_point(|outer| outer.start <= span.start) {
            0 => false,
            index => span.end <= self.0[index - 1].end,
        }
    }
}

/// A function bound to a name: its symbol, its node's span, whether the module exports it.
struct Named {
    symbol: SymbolId,
    span: Span,
    exported: bool,
}

struct Find<'d> {
    directive: &'d str,
    scoping: &'d Scoping,
    directives: Vec<Span>,
    named: Vec<Named>,
    references: FxHashMap<SymbolId, Vec<Span>>,
    exporting: bool,
}

impl<'a> Visit<'a> for Find<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_export_declaration(&mut self, declaration: &ExportDeclaration<'a>) {
        self.exporting = true;
        walk::walk_export_declaration(self, declaration);
        self.exporting = false;
    }

    fn visit_export_default_declaration(&mut self, declaration: &ExportDefaultDeclaration<'a>) {
        self.exporting = true;
        walk::walk_export_default_declaration(self, declaration);
        self.exporting = false;
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if function.is_declaration()
            && let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
        {
            self.named.push(Named {
                symbol,
                span: function.span,
                exported: self.exporting,
            });
        }
        let exporting = std::mem::take(&mut self.exporting);
        walk::walk_function(self, function, flags);
        self.exporting = exporting;
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) =
            (&declarator.id, &declarator.init)
            && matches!(
                init.without_parentheses(),
                Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
            )
            && let Some(symbol) = id.symbol_id.get()
        {
            self.named.push(Named {
                symbol,
                span: init.span(),
                exported: self.exporting,
            });
        }
        let exporting = std::mem::take(&mut self.exporting);
        walk::walk_variable_declarator(self, declarator);
        self.exporting = exporting;
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        if has_directive(&body.directives, self.directive) {
            self.directives.push(body.span);
        }
        walk::walk_function_body(self, body);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(symbol) = identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        {
            self.references
                .entry(symbol)
                .or_default()
                .push(identifier.span);
        }
    }
}

fn within(spans: &[Span], span: Span) -> bool {
    spans
        .iter()
        .any(|outer| outer.start <= span.start && span.end <= outer.end)
}

impl ServerOnly {
    /// The server-only code of `module`, scoped into `scoping`, for the server directive
    /// `directive` (none when it is empty).
    pub fn find(module: &Module<'_>, scoping: &Scoping, directive: &str) -> Self {
        // The pass's own gate for the capture check: the directive's literal text.
        if directive.is_empty() || !module.source().contains(directive) {
            return Self::default();
        }
        if has_directive(&module.program.directives, directive) {
            return Self {
                module: true,
                ..Self::default()
            };
        }
        let mut find = Find {
            directive,
            scoping,
            directives: Vec::new(),
            named: Vec::new(),
            references: FxHashMap::default(),
            exporting: false,
        };
        find.visit_program(&module.program);
        let mut spans = find.directives;
        if spans.is_empty() {
            return Self::default();
        }
        let mut pending: Vec<&Named> = find.named.iter().filter(|named| !named.exported).collect();
        loop {
            let before = pending.len();
            let outer = Outer::new(&spans);
            let mut added = Vec::new();
            pending.retain(|named| {
                let references = find
                    .references
                    .get(&named.symbol)
                    .map_or(&[][..], Vec::as_slice);
                let server = !references.is_empty()
                    && references.iter().all(|reference| {
                        outer.holds(*reference) || within(&[named.span], *reference)
                    });
                if server {
                    added.push(named.span);
                }
                !server
            });
            spans.append(&mut added);
            if pending.len() == before {
                break;
            }
        }
        Self {
            module: false,
            outer: Outer::new(&spans),
            spans,
        }
    }

    /// Whether the whole module is server code (its own directives hold the directive).
    pub fn is_module(&self) -> bool {
        self.module
    }

    /// The server-only functions' bodies and the functions only server code references: a
    /// span may hold another.
    pub fn spans(&self) -> &[Span] {
        &self.spans
    }

    /// Whether `span` lies in server-only code.
    pub fn holds(&self, span: Span) -> bool {
        self.module || self.outer.holds(span)
    }
}

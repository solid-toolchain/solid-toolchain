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
        solid_kernel::work::tick();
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
    /// The named function it is written in, if any.
    parent: Option<u32>,
}

/// A reference to a binding that server code does not already hold where it is written.
struct Reference {
    symbol: SymbolId,
    /// The innermost named function it is written in: server code once that one is (or one
    /// around it).
    inside: Option<u32>,
}

struct Find<'d> {
    directive: &'d str,
    scoping: &'d Scoping,
    directives: Vec<Span>,
    named: Vec<Named>,
    /// The named functions the walk is in, innermost last.
    open: Vec<u32>,
    /// How many of the named functions the walk is in each symbol names: a reference to one of
    /// them is the function's own.
    own: FxHashMap<SymbolId, u32>,
    /// The directive bodies the walk is in.
    in_directive: u32,
    /// How many value or type references each symbol has.
    counts: FxHashMap<SymbolId, u32>,
    /// Those neither in a directive body nor in the function they name.
    outside: Vec<Reference>,
    exporting: bool,
}

impl Find<'_> {
    /// Walks a function bound to `symbol` (its node at `span`) as the named function it is.
    fn named(&mut self, symbol: SymbolId, span: Span, walk: impl FnOnce(&mut Self)) {
        let index = self.named.len() as u32;
        self.named.push(Named {
            symbol,
            span,
            exported: self.exporting,
            parent: self.open.last().copied(),
        });
        self.open.push(index);
        *self.own.entry(symbol).or_default() += 1;
        let exporting = std::mem::take(&mut self.exporting);
        walk(self);
        self.exporting = exporting;
        if let Some(count) = self.own.get_mut(&symbol) {
            *count -= 1;
        }
        self.open.pop();
    }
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
            self.named(symbol, function.span, |find| {
                walk::walk_function(find, function, flags);
            });
            return;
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
            // The declarator's own walk, the initializer as the named function.
            solid_kernel::work::tick();
            self.visit_binding_pattern(&declarator.id);
            if let Some(annotation) = &declarator.type_annotation {
                self.visit_ts_type_annotation(annotation);
            }
            self.named(symbol, init.span(), |find| find.visit_expression(init));
            return;
        }
        let exporting = std::mem::take(&mut self.exporting);
        walk::walk_variable_declarator(self, declarator);
        self.exporting = exporting;
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        let directive = has_directive(&body.directives, self.directive);
        if directive {
            self.directives.push(body.span);
            self.in_directive += 1;
        }
        walk::walk_function_body(self, body);
        if directive {
            self.in_directive -= 1;
        }
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(symbol) = identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        {
            *self.counts.entry(symbol).or_default() += 1;
            let own = self.own.get(&symbol).is_some_and(|count| *count > 0);
            if self.in_directive == 0 && !own {
                self.outside.push(Reference {
                    symbol,
                    inside: self.open.last().copied(),
                });
            }
        }
    }
}

impl ServerOnly {
    /// The server-only code of `module`, scoped into `scoping`, for the server directive
    /// `directive` (none when it is empty).
    ///
    /// One walk, then each named function and each reference entered once: a function is
    /// server code once every reference to its name is in a directive body, in itself, or in a
    /// named function that is server code (or written in one), so each function that turns
    /// server code settles the references written directly in it and in the named functions
    /// it holds. Functions that share a name (a redeclared `function` or `var`) are one
    /// binding: they turn server code together, and a reference in any of them is their own.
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
            open: Vec::new(),
            own: FxHashMap::default(),
            in_directive: 0,
            counts: FxHashMap::default(),
            outside: Vec::new(),
            exporting: false,
        };
        find.visit_program(&module.program);
        let mut spans = find.directives;
        if spans.is_empty() {
            return Self::default();
        }
        let named = &find.named;
        // Each name's functions, and the references still outside server code.
        let mut functions: FxHashMap<SymbolId, Vec<u32>> = FxHashMap::default();
        for (index, function) in named.iter().enumerate() {
            functions
                .entry(function.symbol)
                .or_default()
                .push(index as u32);
        }
        let mut left: FxHashMap<SymbolId, u32> = FxHashMap::default();
        // The names referenced directly in each named function, and the named functions
        // written directly in it.
        let mut referenced: Vec<Vec<SymbolId>> = vec![Vec::new(); named.len()];
        let mut children: Vec<Vec<u32>> = vec![Vec::new(); named.len()];
        for reference in &find.outside {
            if !functions.contains_key(&reference.symbol) {
                continue;
            }
            *left.entry(reference.symbol).or_default() += 1;
            if let Some(inside) = reference.inside {
                referenced[inside as usize].push(reference.symbol);
            }
        }
        for (index, function) in named.iter().enumerate() {
            if let Some(parent) = function.parent {
                children[parent as usize].push(index as u32);
            }
        }
        // Names all of whose references server code holds already.
        let mut server: Vec<SymbolId> = functions
            .keys()
            .filter(|symbol| find.counts.contains_key(symbol) && !left.contains_key(symbol))
            .copied()
            .collect();
        // In source order, whatever the table's.
        server.sort_unstable_by_key(|symbol| functions[symbol][0]);
        let mut held = vec![false; named.len()];
        let mut added = vec![false; named.len()];
        let mut work: Vec<u32> = Vec::new();
        while let Some(symbol) = server.pop() {
            for &index in &functions[&symbol] {
                if !named[index as usize].exported && !added[index as usize] {
                    added[index as usize] = true;
                    work.push(index);
                }
            }
            // Everything written in a server function is server code.
            while let Some(index) = work.pop() {
                solid_kernel::work::tick();
                if std::mem::replace(&mut held[index as usize], true) {
                    continue;
                }
                for name in &referenced[index as usize] {
                    let count = left.get_mut(name).expect("counted");
                    *count -= 1;
                    if *count == 0 {
                        server.push(*name);
                    }
                }
                work.extend(children[index as usize].iter().copied());
            }
        }
        spans.extend(
            named
                .iter()
                .zip(&added)
                .filter(|(_, added)| **added)
                .map(|(function, _)| function.span),
        );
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

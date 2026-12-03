//! A module's import and re-export specifiers, read from `solid_syntax`'s parse.

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Expression, ImportExpression, ImportOrExportKind, Program, Statement, TSModuleReference,
};
use oxc_ast_visit::Visit;
use solid_kernel::{Diagnostic, Span};

/// How a module refers to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImportKind {
    /// `import … from "x"`, `import "x"`, `import x = require("x")`.
    Import,
    /// `export … from "x"`, `export * from "x"`.
    ReExport,
    /// `import("x")` with a literal specifier.
    Dynamic,
    /// `import type …`, `export type … from`, `import type x = require("x")`: erased from the
    /// output, but a checker still reads the target.
    TypeOnly,
}

/// One specifier of a module, in source order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRecord {
    pub specifier: String,
    pub kind: ImportKind,
    /// The specifier's string literal (UTF-8 bytes), for diagnostics on the import.
    pub span: Span,
}

impl ImportRecord {
    pub fn new(specifier: impl Into<String>, kind: ImportKind) -> Self {
        Self {
            specifier: specifier.into(),
            kind,
            span: Span::default(),
        }
    }
}

/// Two records lists name the same edges: equal specifiers and kinds in the same order. Spans
/// are not compared (an edit above the imports moves them without changing an edge).
pub fn same_edges(a: &[ImportRecord], b: &[ImportRecord]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| a.specifier == b.specifier && a.kind == b.kind)
}

/// Scans a TSX/JSX/JS/TS source for its specifiers. The dialect comes from `path`; an unknown
/// extension (`.tsrx`, `.css`) is an error, and its frontend supplies the records instead
/// ([`crate::ModuleGraph::set_imports`]). `allocator` is reset by the caller between scans.
pub fn scan_imports(
    allocator: &Allocator,
    path: &str,
    source: &str,
) -> Result<Vec<ImportRecord>, Diagnostic> {
    let source_type = solid_syntax::source_type(path)?;
    let source = allocator.alloc_str(source);
    let module = solid_syntax::parse_source(allocator, source, source_type)?;
    Ok(scan_program(&module.program, source))
}

/// [`scan_imports`] on a module the caller parsed from `source` (a host that parses a file once
/// for its scan, its summary and its checks).
pub fn scan_program(program: &Program<'_>, source: &str) -> Vec<ImportRecord> {
    let mut records = Vec::new();
    // A specifier holding a lone surrogate (`"\uD800"`) names no file: skipped.
    let mut push = |specifier: Option<&str>, kind: ImportKind, span: Span| {
        if let Some(specifier) = specifier {
            records.push(ImportRecord {
                specifier: specifier.to_owned(),
                kind,
                span,
            });
        }
    };
    let kind_of = |kind: ImportOrExportKind, value: ImportKind| {
        if kind.is_type() {
            ImportKind::TypeOnly
        } else {
            value
        }
    };
    for statement in &program.body {
        match statement {
            Statement::ImportDeclaration(import) => push(
                import.source.value.as_str(),
                kind_of(import.import_kind, ImportKind::Import),
                import.source.span,
            ),
            Statement::ExportFromDeclaration(export) => push(
                export.source.value.as_str(),
                kind_of(export.export_kind, ImportKind::ReExport),
                export.source.span,
            ),
            Statement::ExportAllDeclaration(export) => push(
                export.source.value.as_str(),
                kind_of(export.export_kind, ImportKind::ReExport),
                export.source.span,
            ),
            Statement::TSImportEqualsDeclaration(import) => {
                if let TSModuleReference::ExternalModuleReference(reference) =
                    &import.module_reference
                {
                    push(
                        reference.expression.value.as_str(),
                        kind_of(import.import_kind, ImportKind::Import),
                        reference.expression.span,
                    );
                }
            }
            _ => {}
        }
    }
    // Dynamic imports can sit anywhere; a byte scan for `import` before `(` skips the walk in
    // modules without one.
    if has_dynamic_import(source) {
        let mut dynamic = Dynamic { found: Vec::new() };
        dynamic.visit_program(program);
        for (specifier, span) in dynamic.found {
            push(Some(&specifier), ImportKind::Dynamic, span);
        }
    }
    records
}

fn has_dynamic_import(source: &str) -> bool {
    source.match_indices("import").any(|(index, _)| {
        source[index + "import".len()..]
            .trim_start()
            .starts_with('(')
    })
}

struct Dynamic {
    found: Vec<(String, Span)>,
}

impl<'a> Visit<'a> for Dynamic {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        match &it.source {
            Expression::StringLiteral(literal) => {
                if let Some(value) = literal.value.as_str() {
                    self.found.push((value.to_owned(), literal.span));
                }
            }
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                if let Some(quasi) = template.quasis.first()
                    && let Some(cooked) = &quasi.value.cooked
                    && let Some(value) = cooked.as_str()
                {
                    self.found.push((value.to_owned(), template.span));
                }
            }
            _ => {}
        }
        oxc_ast_visit::walk::walk_import_expression(self, it);
    }
}

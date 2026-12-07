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
    // `/`: a comment may sit before the parenthesis (`import /* c */ ("x")`).
    source.match_indices("import").any(|(index, _)| {
        source[index + "import".len()..]
            .trim_start()
            .starts_with(['(', '/'])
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

/// For each record [`scan_program`] gives `program` (in its order), whether every bundler
/// keeps the import in the module it builds, so the module it names is loaded with it (the
/// build fact, `crate::builds`): what a TypeScript transform (esbuild, `tsc`) drops is an
/// import declaration whose bindings no value position uses, and what dead-code elimination
/// may drop is one only unused top-level declarations use. So, under-approximated:
///
/// - an import with bindings (`import { a } from`, `import a = require()`): kept when a top-level
///   unit that is live uses one of its bindings as a value (a type position, `typeof` in a
///   type included, is no use). A unit is a top-level statement, or one declarator of a
///   top-level `const`/`let`/`var`. Live: a statement that is no declaration (an expression, a
///   control statement, an `export`), and a declaration a live unit uses (a fixpoint). An
///   unused function, class, variable, enum or namespace is not live, nor what only it uses;
/// - `import "x"` (no bindings): kept. `import {} from "x"`: not proven;
/// - a value re-export (`export … from`): kept (an isolated-modules transform cannot tell a
///   type from a value there);
/// - a dynamic `import("x")`: kept only when the module's own evaluation runs it, unconditionally:
///   it is a top-level statement's whole expression, or a top-level declarator's initializer
///   (each through parentheses and `await`), in a live unit. One inside a function (a
///   callback, a handler, `lazy(() => import(…))`) or a branch (`if (isServer)`,
///   `import.meta.env.SSR`, `&&`, `?:`) is not proven to run in any build;
/// - a type-only import or re-export: never.
///
/// One walk of the program (every binding and identifier reference of the root scope's
/// symbols, each charged to the unit the walk is in: no search), then a worklist over the
/// units: linear.
pub fn live_imports(
    program: &Program<'_>,
    source: &str,
    scoping: &oxc_semantic::Scoping,
) -> Vec<bool> {
    use oxc_ast::ast::ImportDeclarationSpecifier;

    // `declaration[unit]`: whether the unit is live only when used. The walk visits the units in
    // order: a top-level statement, or each declarator of a variable declaration.
    let mut declaration: Vec<bool> = Vec::with_capacity(program.body.len());
    // The unit of each top-level statement (a variable declaration: its first declarator's).
    let mut statement_unit: Vec<usize> = Vec::with_capacity(program.body.len());
    let mut walk = Uses {
        scoping,
        root: scoping.root_scope_id(),
        declared: vec![u32::MAX; scoping.symbols_len()],
        used: Vec::new(),
        dynamic: Vec::new(),
        dynamic_wanted: has_dynamic_import(source),
        unconditional: rustc_hash::FxHashSet::default(),
        current: 0,
    };
    for statement in &program.body {
        solid_kernel::work::tick();
        statement_unit.push(declaration.len());
        // The dynamic imports the module's evaluation runs unconditionally.
        match statement {
            Statement::ExpressionStatement(expression) => {
                if let Some(span) = evaluated_import(&expression.expression) {
                    walk.unconditional.insert(span.start);
                }
            }
            Statement::VariableDeclaration(variables) => {
                for declarator in &variables.declarations {
                    if let Some(span) = declarator.init.as_ref().and_then(evaluated_import) {
                        walk.unconditional.insert(span.start);
                    }
                }
            }
            _ => {}
        }
        match statement {
            Statement::VariableDeclaration(variables) if !variables.declarations.is_empty() => {
                for declarator in &variables.declarations {
                    walk.current = declaration.len();
                    declaration.push(true);
                    walk.visit_variable_declarator(declarator);
                }
                continue;
            }
            Statement::VariableDeclaration(_)
            | Statement::FunctionDeclaration(_)
            | Statement::ClassDeclaration(_)
            | Statement::TSEnumDeclaration(_)
            | Statement::TSNamespaceDeclaration(_)
            | Statement::TSExternalModuleDeclaration(_)
            | Statement::TSGlobalDeclaration(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_) => declaration.push(true),
            Statement::TSImportEqualsDeclaration(import) => {
                declaration.push(!import.import_kind.is_type());
            }
            // `import "x"`: evaluated for its effects whatever is used.
            Statement::ImportDeclaration(import) => declaration.push(import.specifiers.is_some()),
            _ => declaration.push(false),
        }
        walk.current = declaration.len() - 1;
        walk.visit_statement(statement);
    }
    // Each unit's uses of the root scope's declarations, as units.
    let mut uses: Vec<Vec<usize>> = vec![Vec::new(); declaration.len()];
    for &(unit, symbol) in &walk.used {
        solid_kernel::work::tick();
        let declared = walk.declared[symbol as usize];
        if declared != u32::MAX && declared as usize != unit {
            uses[unit].push(declared as usize);
        }
    }
    let dynamic = walk.dynamic;
    // The fixpoint: from the units live by themselves, what they use.
    let mut live = vec![false; declaration.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (unit, &waits) in declaration.iter().enumerate() {
        if !waits {
            live[unit] = true;
            stack.push(unit);
        }
    }
    while let Some(unit) = stack.pop() {
        for &used in &uses[unit] {
            solid_kernel::work::tick();
            if !live[used] {
                live[used] = true;
                stack.push(used);
            }
        }
    }
    // The records, in `scan_program`'s order and with its skips.
    let mut records = Vec::new();
    for (index, statement) in program.body.iter().enumerate() {
        let unit = statement_unit[index];
        match statement {
            Statement::ImportDeclaration(import) => {
                if import.source.value.as_str().is_some() {
                    let kept = !import.import_kind.is_type()
                        && match &import.specifiers {
                            None => true,
                            Some(specifiers) => {
                                live[unit]
                                    && specifiers.iter().any(|specifier| match specifier {
                                        ImportDeclarationSpecifier::ImportSpecifier(named) => {
                                            !named.import_kind.is_type()
                                        }
                                        _ => true,
                                    })
                            }
                        };
                    records.push(kept);
                }
            }
            Statement::ExportFromDeclaration(export) => {
                if export.source.value.as_str().is_some() {
                    records.push(!export.export_kind.is_type());
                }
            }
            Statement::ExportAllDeclaration(export) => {
                if export.source.value.as_str().is_some() {
                    records.push(!export.export_kind.is_type());
                }
            }
            Statement::TSImportEqualsDeclaration(import) => {
                if let TSModuleReference::ExternalModuleReference(reference) =
                    &import.module_reference
                    && reference.expression.value.as_str().is_some()
                {
                    records.push(!import.import_kind.is_type() && live[unit]);
                }
            }
            _ => {}
        }
    }
    records.extend(
        dynamic
            .into_iter()
            .map(|(unit, unconditional)| unconditional && live[unit]),
    );
    records
}

/// [`live_imports`]' walk: the unit that declares each root-scope symbol, each value use of one
/// with the unit it is in, and the unit of each dynamic import [`scan_program`] records.
struct Uses<'s> {
    scoping: &'s oxc_semantic::Scoping,
    root: oxc_syntax::scope::ScopeId,
    /// By symbol: the unit its binding is in (`u32::MAX`: none, or not the root scope's).
    declared: Vec<u32>,
    /// (unit, symbol): a value use of a root-scope symbol.
    used: Vec<(usize, u32)>,
    /// (unit, whether the module's evaluation runs it unconditionally).
    dynamic: Vec<(usize, bool)>,
    dynamic_wanted: bool,
    /// The spans of the dynamic imports a top-level statement or declarator evaluates as its
    /// whole value ([`evaluated_import`]).
    unconditional: rustc_hash::FxHashSet<u32>,
    current: usize,
}

impl<'a> Visit<'a> for Uses<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    // A type is no use of a value (`typeof a` in a type included).
    fn visit_ts_type(&mut self, _: &oxc_ast::ast::TSType<'a>) {}

    fn visit_binding_identifier(&mut self, it: &oxc_ast::ast::BindingIdentifier<'a>) {
        if let Some(symbol) = it.symbol_id.get()
            && self.scoping.symbol_scope_id(symbol) == self.root
            && let Some(slot) = self.declared.get_mut(symbol.index())
            && *slot == u32::MAX
        {
            *slot = self.current as u32;
        }
    }

    fn visit_identifier_reference(&mut self, it: &oxc_ast::ast::IdentifierReference<'a>) {
        let Some(reference) = it.reference_id.get() else {
            return;
        };
        let reference = self.scoping.get_reference(reference);
        if !reference.is_value() {
            return;
        }
        let Some(symbol) = reference.symbol_id() else {
            return;
        };
        if self.scoping.symbol_scope_id(symbol) == self.root {
            self.used.push((self.current, symbol.index() as u32));
        }
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        if self.dynamic_wanted {
            let literal = match &it.source {
                Expression::StringLiteral(literal) => literal.value.as_str().is_some(),
                Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                    template.quasis.first().is_some_and(|quasi| {
                        quasi
                            .value
                            .cooked
                            .as_ref()
                            .is_some_and(|cooked| cooked.as_str().is_some())
                    })
                }
                _ => false,
            };
            if literal {
                let unconditional = self.unconditional.contains(&it.span.start);
                self.dynamic.push((self.current, unconditional));
            }
        }
        oxc_ast_visit::walk::walk_import_expression(self, it);
    }
}

/// The span of the `import()` that `expression` is, through parentheses and `await`: what a
/// top-level statement or declarator evaluates as its whole value.
fn evaluated_import(expression: &Expression<'_>) -> Option<oxc_span::Span> {
    let mut expression = expression.without_parentheses();
    while let Expression::AwaitExpression(awaited) = expression {
        expression = awaited.argument.without_parentheses();
    }
    match expression {
        Expression::ImportExpression(import) => Some(import.span),
        _ => None,
    }
}

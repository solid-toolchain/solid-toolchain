//! What an importer's read of a binding rests on, beyond the binding's kind (research F1, the
//! "reading an import completes" step; [`Summary::esm`], [`Summary::hidden`],
//! [`Summary::hoisted`], [`Summary::snapshot_default`]): a project host decides from these, over
//! its graph, whether a module's import is initialized wherever the importer's code runs.
//!
//! - **ES module** ([`Shape::esm`]): every host compiles the module as an ES module, so an
//!   importer's read of its export is a read of the binding (Vite's dev server serves it as one,
//!   Rolldown and esbuild link it as one). Its extension is none of `.cjs`, `.cts` (and it is no
//!   declaration file), it has an `import` or `export` (it is no classic script), it names none
//!   of `require`, `module` and `exports` (Rolldown and esbuild read a module that references
//!   them as CommonJS, and compile an importer's read of it to a member read of its `exports`,
//!   which may run a getter), and it has no `export =` or `import … = require(…)`.
//! - **Hidden imports** ([`Shape::hidden`]): the module may load a module its import list does
//!   not name (a host's graph lacks the edge): a reference to `require` (`require.context`
//!   included), `import.meta.glob…` (Vite's glob imports, which become imports) or
//!   `import.meta.webpackContext`, an `import()` whose specifier is not a literal.
//! - **Hoisted** ([`Shape::hoisted`]): the declared exports bound to a function declaration with
//!   a body (`export function f`, `export default function`, `function f() {}` exported by
//!   `export { f }` under any name): initialized when the module is instantiated, before any
//!   module of its graph runs. `export default f` is not one (below).
//! - **Snapshot default** ([`Shape::snapshot_default`]): the default export is written `export
//!   default <expression>` (an identifier included): its binding is the module's own, set when
//!   that statement runs, though the summary records `export default x` of an import as the
//!   import's re-export (a value-level fact).
//!
//! Conservative throughout: a name spelled `require` anywhere (a local, a property key
//! shorthand) counts.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use rustc_hash::FxHashSet;

/// The module's shape (module documentation).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub esm: bool,
    pub hidden: bool,
    pub snapshot_default: bool,
    /// Exported names, unsorted.
    pub hoisted: Vec<String>,
}

/// The shape of `program`, the module at `path`.
pub fn shape(program: &Program<'_>, path: &str) -> Shape {
    let mut scan = Scan::default();
    // A byte scan first: a module that spells none of the words, escapes no identifier, and
    // writes `import` only as a declaration's keyword (never followed by `(`, `.` or a
    // comment: no `import()`, no `import.meta`) needs no walk.
    // Each word's `str::contains` first (SIMD where the target has it; `match_indices` is a
    // scalar search): every module's summary runs these, and most spell none of them.
    // `import` past the import declarations alone ([`spells_import_expression`]).
    let text = program.source_text;
    if text.contains("\\u")
        || ["require", "module", "exports"]
            .iter()
            .any(|word| text.contains(word) && spells_reference(text, word))
        || spells_import_expression(program, &['(', '.', '/'])
    {
        scan.visit_program(program);
    }
    let mut module_syntax = false;
    let mut equals = false;
    let mut snapshot_default = false;
    let mut functions: FxHashSet<&str> = FxHashSet::default();
    for statement in &program.body {
        if let Statement::FunctionDeclaration(function) = statement
            && let Some(id) = &function.id
            && function.body.is_some()
            && !function.declare
        {
            functions.insert(id.name.as_str());
        }
        if let Some(declaration) = statement.as_module_declaration() {
            module_syntax = true;
            match declaration {
                ModuleDeclaration::TSExportAssignment(_) => equals = true,
                ModuleDeclaration::ExportDefaultDeclaration(export) => {
                    snapshot_default = export.declaration.as_expression().is_some();
                }
                _ => {}
            }
        }
        if let Statement::TSImportEqualsDeclaration(import) = statement
            && matches!(
                import.module_reference,
                TSModuleReference::ExternalModuleReference(_)
            )
        {
            equals = true;
        }
    }
    let mut hoisted = Vec::new();
    for statement in &program.body {
        match statement {
            Statement::ExportDeclaration(export) => {
                if let Declaration::FunctionDeclaration(function) = &export.declaration
                    && function.body.is_some()
                    && !function.declare
                    && let Some(id) = &function.id
                {
                    hoisted.push(id.name.to_string());
                }
            }
            Statement::ExportNamedDeclaration(export) if export.export_kind.is_value() => {
                for specifier in &export.specifiers {
                    if specifier.export_kind.is_value()
                        && let ModuleExportName::IdentifierReference(local) = &specifier.local
                        && functions.contains(local.name.as_str())
                    {
                        hoisted.push(specifier.exported.name().to_string());
                    }
                }
            }
            Statement::ExportDefaultDeclaration(export) => {
                if let ExportDefaultDeclarationKind::FunctionDeclaration(function) =
                    &export.declaration
                    && function.body.is_some()
                    && !function.declare
                {
                    hoisted.push("default".to_owned());
                }
            }
            _ => {}
        }
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    let commonjs_extension = name.ends_with(".cjs") || name.ends_with(".cts");
    Shape {
        esm: module_syntax
            && !equals
            && !scan.commonjs
            && !commonjs_extension
            && !crate::constants::is_declaration_file(path)
            && !program.source_type.is_typescript_definition(),
        hidden: scan.hidden || equals,
        snapshot_default,
        hoisted,
    }
}

/// Whether the text of `program` spells `import` followed, past white space, by one of `next`,
/// outside its top-level import declarations: where an `import(…)` or an `import.meta` may be
/// (neither sits in an import declaration, whose parts are names and string literals). The
/// gate of a walk that finds them: over-approximated (a comment, a string, `import /* c */`),
/// never under. Each stretch between the declarations is searched with `str::contains` first
/// (SIMD where the target has it; `match_indices` is a scalar search): the declarations hold
/// most of a module's `import`s, and most modules spell no other.
pub fn spells_import_expression(program: &Program<'_>, next: &[char]) -> bool {
    let text = program.source_text;
    let spells = |from: usize, to: usize| {
        let stretch = &text[from..to];
        stretch.contains("import")
            && stretch.match_indices("import").any(|(at, word)| {
                text[from + at + word.len()..]
                    .trim_start()
                    .starts_with(next)
            })
    };
    let mut from = 0;
    for statement in &program.body {
        if let Statement::ImportDeclaration(declaration) = statement {
            let start = (declaration.span.start as usize).max(from);
            if spells(from, start) {
                return true;
            }
            from = (declaration.span.end as usize).max(from);
        }
    }
    spells(from, text.len())
}

/// Whether `text` spells `word` where it may be a reference: a whole identifier (no identifier
/// character on either side) that is no member name (not after a lone `.`; a spread's `...`
/// counts). Over-approximated: in a comment or a string too.
fn spells_reference(text: &str, word: &str) -> bool {
    let bytes = text.as_bytes();
    let identifier =
        |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80;
    text.match_indices(word).any(|(at, _)| {
        let end = at + word.len();
        let before = at.checked_sub(1).map(|index| bytes[index]);
        let member = before == Some(b'.') && (at < 2 || bytes[at - 2] != b'.');
        !before.is_some_and(identifier)
            && !member
            && !bytes.get(end).copied().is_some_and(identifier)
    })
}

#[derive(Default)]
struct Scan {
    commonjs: bool,
    hidden: bool,
}

impl<'a> Visit<'a> for Scan {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        match it.name.as_str() {
            "require" => {
                self.commonjs = true;
                self.hidden = true;
            }
            "module" | "exports" => self.commonjs = true,
            _ => {}
        }
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        // A local named so: shadowing is not tracked, a later reference counts as the global.
        if it.name == "require" {
            self.hidden = true;
        }
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if matches!(it.object, Expression::ImportMeta(_)) {
            let name = it.property.name.as_str();
            if name.starts_with("glob") || name == "webpackContext" {
                self.hidden = true;
            }
        }
        walk::walk_static_member_expression(self, it);
    }

    fn visit_computed_member_expression(&mut self, it: &ComputedMemberExpression<'a>) {
        if matches!(it.object, Expression::ImportMeta(_)) {
            self.hidden = true;
        }
        walk::walk_computed_member_expression(self, it);
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        let literal = match &it.source {
            Expression::StringLiteral(_) => true,
            Expression::TemplateLiteral(template) => template.expressions.is_empty(),
            _ => false,
        };
        if !literal || it.phase.is_some() {
            self.hidden = true;
        }
        walk::walk_import_expression(self, it);
    }
}

//! What the server reads from a file's syntax on request (a hover, a diagnostic's related
//! information): the binding under the cursor and the import it comes from, and where a module
//! declares an export. Each loads the file (`solid_frontend::load`, so a `.tsrx` file reads as
//! its lowered tree, whose spans are the `.tsrx` text's); the store keeps no tree. What a hover
//! reads is kept per document version as a table ([`Bindings`]), so hovering again does not
//! load (lower) the file again. A node the front end generated is never found: an empty span,
//! or one only generated nodes carry.

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::GetSpan;
use solid_frontend::LoadOptions;
use solid_project::Imported;

/// A module-scope binding under the cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingAt {
    /// The name as written there.
    pub local: String,
    /// The range to highlight: the identifier, or `ns.member`.
    pub start: u32,
    pub end: u32,
    pub kind: BindingKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindingKind {
    /// An import: its specifier and what it takes (a namespace member read as `ns.member` is
    /// that member).
    Import {
        specifier: String,
        imported: Imported,
    },
    /// Declared in the module itself, at its top level.
    Local,
}

#[derive(Clone, Copy)]
enum Found {
    Reference(oxc_syntax::reference::ReferenceId),
    Symbol(oxc_syntax::symbol::SymbolId),
}

/// A node a hover can land on, in the order the tree is walked.
struct Candidate<'a> {
    /// Where the cursor finds it: the identifier, or a member expression's property.
    holds: Span,
    found: Found,
    /// The range it answers with: the identifier, or `ns.member`.
    span: Span,
    member: Option<&'a str>,
}

/// Every node a hover can land on: the identifier references and bindings, and the member
/// expressions on an identifier (the cursor on the property), in walk order.
struct Candidates<'a> {
    found: Vec<Candidate<'a>>,
}

impl<'a> Visit<'a> for Candidates<'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.push(it.span, Found::Reference(it.reference_id()), it.span, None);
    }

    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.push(it.span, Found::Symbol(it.symbol_id()), it.span, None);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(object) = &it.object {
            self.push(
                it.property.span,
                Found::Reference(object.reference_id()),
                it.span,
                Some(it.property.name.as_str()),
            );
        }
        walk::walk_static_member_expression(self, it);
    }

    fn visit_jsx_member_expression(&mut self, it: &JSXMemberExpression<'a>) {
        if let JSXMemberExpressionObject::IdentifierReference(object) = &it.object {
            self.push(
                it.property.span,
                Found::Reference(object.reference_id()),
                it.span,
                Some(it.property.name.as_str()),
            );
        }
        walk::walk_jsx_member_expression(self, it);
    }
}

impl<'a> Candidates<'a> {
    fn push(&mut self, holds: Span, found: Found, span: Span, member: Option<&'a str>) {
        // A node no cursor reaches (a generated one with no span) is never the answer.
        if !holds.is_empty() {
            self.found.push(Candidate {
                holds,
                found,
                span,
                member,
            });
        }
    }
}

fn holds(span: Span, offset: u32) -> bool {
    !span.is_empty() && span.start <= offset && offset <= span.end
}

/// What a hover and a diagnostic's related information ask of one text, from one load
/// (ARCHITECTURE.md D11): every place the cursor can find a module-scope binding, with its
/// answer, and where the module declares each export. A server keeps it per document version,
/// so asking again does not load (for a `.tsrx` file: lower) the file again. The import table
/// is the module's one (`solid_semantic::Imports`, its view with the type-only imports), on scopes built as every host builds them
/// (`solid_semantic::build_scoping`).
#[derive(Debug, Default)]
pub struct Bindings {
    /// In walk order: the last one holding an offset is the node under it (an identifier inside
    /// a member expression comes after the member expression).
    entries: Vec<Entry>,
    /// The module-scope bindings the entries name.
    bindings: Vec<(String, Option<(String, Imported)>)>,
    /// Each export's name and where it is declared ([`Bindings::export`]), in source order; not
    /// one the front end generated.
    exports: Vec<(String, Span)>,
}

#[derive(Debug)]
struct Entry {
    holds: Span,
    span: Span,
    /// The module-scope binding it reads or declares, and the member it reads of it; `None`
    /// when the node is no answer (a nested scope's binding, a generated node).
    binding: Option<(u32, Option<String>)>,
}

impl Bindings {
    /// The table of `text`, the file at `path`; `None` when it does not load.
    pub fn of(path: &str, text: &str) -> Option<Self> {
        let allocator = Allocator::default();
        let front = solid_frontend::load(&allocator, path, text, &LoadOptions::default()).ok()?;
        let program = &front.module.program;
        let scoping = solid_semantic::build_scoping(&front.module);
        let scoping = &scoping;
        let mut candidates = Candidates { found: Vec::new() };
        candidates.visit_program(program);
        // Type-only imports too: a hover names where a type comes from as it does a value.
        let imports = solid_semantic::Imports::declared(program);

        let mut table = Bindings {
            exports: exports(program)
                .into_iter()
                .filter(|(_, span)| front.admits_span(*span))
                .collect(),
            ..Bindings::default()
        };
        let mut index = rustc_hash::FxHashMap::default();
        for candidate in candidates.found {
            let symbol = match candidate.found {
                Found::Reference(reference) => scoping.get_reference(reference).symbol_id(),
                Found::Symbol(symbol) => Some(symbol),
            };
            let binding = symbol
                .filter(|_| front.admits_span(candidate.span))
                .filter(|symbol| scoping.symbol_scope_id(*symbol) == scoping.root_scope_id())
                .map(|symbol| {
                    let at = *index.entry(symbol).or_insert_with(|| {
                        table.bindings.push((
                            scoping.symbol_name(symbol).to_owned(),
                            imports.get(symbol).map(|import| {
                                let imported = if import.is_namespace() {
                                    Imported::Namespace
                                } else {
                                    Imported::Name(import.imported.clone())
                                };
                                (import.source.to_string(), imported)
                            }),
                        ));
                        table.bindings.len() as u32 - 1
                    });
                    (at, candidate.member.map(str::to_owned))
                });
            table.entries.push(Entry {
                holds: candidate.holds,
                span: candidate.span,
                binding,
            });
        }
        Some(table)
    }

    /// The module-scope binding (an import, or a top-level declaration) under `offset`, through
    /// a reference or at its declaration; `None` for anything else.
    pub fn at(&self, offset: u32) -> Option<BindingAt> {
        let entry = self
            .entries
            .iter()
            .rev()
            .find(|entry| holds(entry.holds, offset))?;
        let (binding, member) = entry.binding.as_ref()?;
        let (local, import) = &self.bindings[*binding as usize];
        let (start, end) = (entry.span.start, entry.span.end);
        match import {
            Some((specifier, imported)) => {
                let imported = match (imported, member) {
                    (Imported::Namespace, Some(member)) => Imported::Name(member.clone()),
                    (imported, _) => imported.clone(),
                };
                Some(BindingAt {
                    local: local.clone(),
                    start,
                    end,
                    kind: BindingKind::Import {
                        specifier: specifier.clone(),
                        imported,
                    },
                })
            }
            None => member.is_none().then(|| BindingAt {
                local: local.clone(),
                start,
                end,
                kind: BindingKind::Local,
            }),
        }
    }
}

/// The module-scope binding (an import, or a top-level declaration) under `offset`, through a
/// reference or at its declaration; `None` for anything else or a text that does not parse.
/// One load: a server asking more than once of a text keeps its [`Bindings`].
pub fn binding_at(path: &str, text: &str, offset: u32) -> Option<BindingAt> {
    Bindings::of(path, text)?.at(offset)
}

impl Bindings {
    /// Where the module declares its export `name`: the declared identifier, the export
    /// specifier, or the default export (the first, in source order); `None` when it has no
    /// such export, or only one the front end generated (a TSRX component's `export` keyword is
    /// interleaved with generated code).
    pub fn export(&self, name: &str) -> Option<(u32, u32)> {
        self.exports
            .iter()
            .find(|(exported, _)| exported == name)
            .map(|(_, span)| (span.start, span.end))
    }
}

/// Every export `program` declares, with where: the declared identifier, the export specifier,
/// or the default export, in source order.
fn exports(program: &Program<'_>) -> Vec<(String, Span)> {
    let mut found = Vec::new();
    for statement in &program.body {
        match statement {
            Statement::ExportDeclaration(export) => {
                let identifiers: Vec<&BindingIdentifier<'_>> = match &export.declaration {
                    Declaration::VariableDeclaration(variables) => variables
                        .declarations
                        .iter()
                        .flat_map(|declarator| declarator.id.get_binding_identifiers())
                        .collect(),
                    Declaration::FunctionDeclaration(function) => function.id.iter().collect(),
                    Declaration::ClassDeclaration(class) => class.id.iter().collect(),
                    Declaration::TSEnumDeclaration(declaration) => vec![&declaration.id],
                    _ => Vec::new(),
                };
                found.extend(
                    identifiers
                        .iter()
                        .map(|identifier| (identifier.name.to_string(), identifier.span)),
                );
            }
            Statement::ExportNamedDeclaration(export) => {
                found.extend(
                    export
                        .specifiers
                        .iter()
                        .map(|specifier| (specifier.exported.name().to_string(), specifier.span)),
                );
            }
            Statement::ExportFromDeclaration(export) => {
                found.extend(
                    export
                        .specifiers
                        .iter()
                        .map(|specifier| (specifier.exported.name().to_string(), specifier.span)),
                );
            }
            Statement::ExportDefaultDeclaration(export) => {
                found.push(("default".to_owned(), export.span()));
            }
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, marker: &str) -> Option<BindingAt> {
        let offset = text.find(marker).unwrap() as u32;
        binding_at("/a.tsx", text, offset)
    }

    #[test]
    fn finds_imports_through_references_members_and_tags() {
        let text = "import { count as c } from './s';\nimport * as ns from './n';\nimport Def from './d';\nconst local = 1;\nexport const App = () => <div title={c} x={ns.total} y={local}><Def /></div>;\n";
        let found = at(text, "c}").unwrap();
        assert_eq!(found.local, "c");
        assert_eq!(
            found.kind,
            BindingKind::Import {
                specifier: "./s".into(),
                imported: Imported::Name("count".into())
            }
        );
        let found = at(text, "total").unwrap();
        assert_eq!(&text[found.start as usize..found.end as usize], "ns.total");
        assert_eq!(
            found.kind,
            BindingKind::Import {
                specifier: "./n".into(),
                imported: Imported::Name("total".into())
            }
        );
        let found = at(text, "Def />").unwrap();
        assert_eq!(
            found.kind,
            BindingKind::Import {
                specifier: "./d".into(),
                imported: Imported::Name("default".into())
            }
        );
        assert_eq!(at(text, "local}").unwrap().kind, BindingKind::Local);
        assert_eq!(at(text, "App").unwrap().kind, BindingKind::Local);
        assert_eq!(at(text, "div"), None);
    }

    /// The answer before the table: one load and one walk per request, the last node walked
    /// that holds the offset (a member expression's property stops the walk under it).
    fn reference(path: &str, text: &str, offset: u32) -> Option<BindingAt> {
        struct Finder<'s> {
            offset: u32,
            found: Option<(Found, Span, Option<&'s str>)>,
        }
        impl<'a> Visit<'a> for Finder<'a> {
            fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
                solid_kernel::work::tick();
            }

            fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
                if holds(it.span, self.offset) {
                    self.found = Some((Found::Reference(it.reference_id()), it.span, None));
                }
            }
            fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
                if holds(it.span, self.offset) {
                    self.found = Some((Found::Symbol(it.symbol_id()), it.span, None));
                }
            }
            fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
                if let Expression::Identifier(object) = &it.object
                    && holds(it.property.span, self.offset)
                {
                    let found = Found::Reference(object.reference_id());
                    self.found = Some((found, it.span, Some(it.property.name.as_str())));
                    return;
                }
                walk::walk_static_member_expression(self, it);
            }
            fn visit_jsx_member_expression(&mut self, it: &JSXMemberExpression<'a>) {
                if let JSXMemberExpressionObject::IdentifierReference(object) = &it.object
                    && holds(it.property.span, self.offset)
                {
                    let found = Found::Reference(object.reference_id());
                    self.found = Some((found, it.span, Some(it.property.name.as_str())));
                    return;
                }
                walk::walk_jsx_member_expression(self, it);
            }
        }
        let allocator = Allocator::default();
        let front = solid_frontend::load(&allocator, path, text, &LoadOptions::default()).ok()?;
        let program = &front.module.program;
        let semantic = oxc_semantic::SemanticBuilder::new().build(program).semantic;
        let scoping = semantic.scoping();
        let mut finder = Finder {
            offset,
            found: None,
        };
        finder.visit_program(program);
        let (found, span, member) = finder.found?;
        if !front.admits_span(span) {
            return None;
        }
        let symbol = match found {
            Found::Reference(reference) => scoping.get_reference(reference).symbol_id()?,
            Found::Symbol(symbol) => symbol,
        };
        if scoping.symbol_scope_id(symbol) != scoping.root_scope_id() {
            return None;
        }
        let local = scoping.symbol_name(symbol).to_owned();
        let (start, end) = (span.start, span.end);
        for statement in &program.body {
            let Statement::ImportDeclaration(import) = statement else {
                continue;
            };
            let Some(specifier) = import.source.value.as_str() else {
                continue;
            };
            for found in import.specifiers.iter().flatten() {
                let (binding, imported) = match found {
                    ImportDeclarationSpecifier::ImportSpecifier(it) => (
                        &it.local,
                        Imported::Name(it.imported.name().as_str().to_owned()),
                    ),
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(it) => {
                        (&it.local, Imported::Name("default".to_owned()))
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(it) => {
                        (&it.local, Imported::Namespace)
                    }
                };
                if binding.symbol_id() != symbol {
                    continue;
                }
                let imported = match (imported, member) {
                    (Imported::Namespace, Some(member)) => Imported::Name(member.to_owned()),
                    (imported, _) => imported,
                };
                let specifier = specifier.to_owned();
                let kind = BindingKind::Import {
                    specifier,
                    imported,
                };
                return Some(BindingAt {
                    local,
                    start,
                    end,
                    kind,
                });
            }
        }
        member.is_none().then_some(BindingAt {
            local,
            start,
            end,
            kind: BindingKind::Local,
        })
    }

    /// The table answers as one load per request did, at every offset: the repository's
    /// `.tsrx` inputs (with TSRX) and the scripts beside them.
    #[test]
    fn the_table_answers_as_a_load_per_request() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if path.is_dir() {
                    if !name.starts_with('.')
                        && !matches!(name.as_str(), "node_modules" | "dist" | "target")
                    {
                        walk(&path, out);
                    }
                } else if name.ends_with(".tsrx") {
                    out.push(path);
                }
            }
        }
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let mut paths = Vec::new();
        for dir in [
            "crates/solid_diff/probes",
            "packages/tsrx-mapper/test/fixtures",
        ] {
            walk(&root.join(dir), &mut paths);
        }
        let mut inputs: Vec<(String, String)> = paths
            .into_iter()
            .map(|path| {
                let text = std::fs::read_to_string(&path).unwrap();
                (path.to_string_lossy().into_owned(), text)
            })
            .collect();
        inputs.push((
            "/a.tsx".into(),
            "import { count as c } from './s';\nimport * as ns from './n';\nimport Def from './d';\nconst local = 1;\nexport const App = () => <div title={c} x={ns.total} y={local}><Def /><ns.Icon a={ns.x.y} /></div>;\n".into(),
        ));
        // Type-only imports answer as value imports do (sol-pr76 §8).
        inputs.push((
            "/b.ts".into(),
            "import type { Thing } from './a';\nimport { type Other, value } from './o';\nimport type * as types from './t';\nimport type Def from './d';\nexport const x: Thing | Other | types.T | Def = value;\n".into(),
        ));
        let mut answers = 0;
        for (path, text) in &inputs {
            let table = Bindings::of(path, text);
            // Where an answer can change: each word's edges and its inside (the reference
            // loads per offset).
            let word = |at: usize| {
                text.as_bytes()
                    .get(at)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
            };
            let offsets = (0..=text.len())
                .filter(|&at| at == 0 || word(at) != word(at - 1) || (word(at) && !word(at + 1)));
            for offset in offsets.map(|at| at as u32) {
                let expected = reference(path, text, offset);
                let found = table.as_ref().and_then(|table| table.at(offset));
                assert_eq!(found, expected, "{path} at {offset}");
                answers += usize::from(found.is_some());
            }
        }
        // Without TSRX only the script loads (a `.tsrx` file answers nothing, both ways).
        let least = if cfg!(feature = "tsrx") { 100 } else { 5 };
        assert!(answers > least, "{answers}");
    }

    /// A type-only import is an import under the cursor, at its declaration and at a use
    /// (sol-pr76 §8: the shared value-import table alone answered nothing there).
    #[test]
    fn type_only_imports_are_imports() {
        let text = "import type { Thing } from './a';\nimport { type Other as O } from './o';\nexport const x: Thing | O = null!;\n";
        let table = Bindings::of("/b.ts", text).unwrap();
        let import = |specifier: &str, name: &str| BindingKind::Import {
            specifier: specifier.to_owned(),
            imported: Imported::Name(name.to_owned()),
        };
        for (needle, kind) in [
            ("Thing }", import("./a", "Thing")),
            ("Thing |", import("./a", "Thing")),
            ("O }", import("./o", "Other")),
            ("O =", import("./o", "Other")),
        ] {
            let offset = text.find(needle).unwrap() as u32;
            let found = table.at(offset).unwrap_or_else(|| panic!("{needle}"));
            assert_eq!(found.kind, kind, "{needle}");
        }
    }

    #[test]
    fn finds_export_declarations() {
        let text = "const a = 1;\nexport const [count, setCount] = x;\nexport { a as b };\nexport default function F() {}\n";
        let table = Bindings::of("/a.ts", text).unwrap();
        let range = |name| {
            table
                .export(name)
                .map(|(s, e)| &text[s as usize..e as usize])
        };
        assert_eq!(range("count"), Some("count"));
        assert_eq!(range("b"), Some("a as b"));
        assert!(range("default").unwrap().starts_with("export default"));
        assert_eq!(range("a"), None);
    }
}

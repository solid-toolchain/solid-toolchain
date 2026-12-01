//! What the server reads from a file's syntax on request (a hover, a diagnostic's related
//! information): the binding under the cursor and the import it comes from, and where a module
//! declares an export. One load per request (`solid_frontend::load`, so a `.tsrx` file reads
//! as its lowered tree, whose spans are the `.tsrx` text's); the store keeps no tree. A node
//! the front end generated is never found: an empty span, or one only generated nodes carry.

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::SemanticBuilder;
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

struct Finder<'s> {
    offset: u32,
    found: Option<(Found, Span, Option<&'s str>)>,
}

impl<'a> Visit<'a> for Finder<'a> {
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
            self.found = Some((
                Found::Reference(object.reference_id()),
                it.span,
                Some(it.property.name.as_str()),
            ));
            return;
        }
        walk::walk_static_member_expression(self, it);
    }

    fn visit_jsx_member_expression(&mut self, it: &JSXMemberExpression<'a>) {
        if let JSXMemberExpressionObject::IdentifierReference(object) = &it.object
            && holds(it.property.span, self.offset)
        {
            self.found = Some((
                Found::Reference(object.reference_id()),
                it.span,
                Some(it.property.name.as_str()),
            ));
            return;
        }
        walk::walk_jsx_member_expression(self, it);
    }
}

fn holds(span: Span, offset: u32) -> bool {
    !span.is_empty() && span.start <= offset && offset <= span.end
}

/// The module-scope binding (an import, or a top-level declaration) under `offset`, through a
/// reference or at its declaration; `None` for anything else or a text that does not parse.
pub fn binding_at(path: &str, text: &str, offset: u32) -> Option<BindingAt> {
    let allocator = Allocator::default();
    let front = solid_frontend::load(&allocator, path, text, &LoadOptions::default()).ok()?;
    let program = &front.module.program;
    let semantic = SemanticBuilder::new().build(program).semantic;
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
            return Some(BindingAt {
                local,
                start,
                end,
                kind: BindingKind::Import {
                    specifier: specifier.to_owned(),
                    imported,
                },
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

/// Where the module at `path` declares its export `name`: the declared identifier, the export
/// specifier, or the default export; `None` when the text does not parse or has no such export.
pub fn export_range(path: &str, text: &str, name: &str) -> Option<(u32, u32)> {
    let allocator = Allocator::default();
    let front = solid_frontend::load(&allocator, path, text, &LoadOptions::default()).ok()?;
    let found = export_span(&front.module.program, name)?;
    // A TSRX component's `export` keyword is interleaved with generated code (no span).
    front.admits_span(found).then_some((found.start, found.end))
}

fn export_span(program: &Program<'_>, name: &str) -> Option<Span> {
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
                if let Some(identifier) = identifiers
                    .iter()
                    .find(|identifier| identifier.name == name)
                {
                    return Some(identifier.span);
                }
            }
            Statement::ExportNamedDeclaration(export) => {
                if let Some(specifier) = export
                    .specifiers
                    .iter()
                    .find(|specifier| specifier.exported.name() == name)
                {
                    return Some(specifier.span);
                }
            }
            Statement::ExportFromDeclaration(export) => {
                if let Some(specifier) = export
                    .specifiers
                    .iter()
                    .find(|specifier| specifier.exported.name() == name)
                {
                    return Some(specifier.span);
                }
            }
            Statement::ExportDefaultDeclaration(export) if name == "default" => {
                return Some(export.span());
            }
            _ => {}
        }
    }
    None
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

    #[test]
    fn finds_export_declarations() {
        let text = "const a = 1;\nexport const [count, setCount] = x;\nexport { a as b };\nexport default function F() {}\n";
        let range =
            |name| export_range("/a.ts", text, name).map(|(s, e)| &text[s as usize..e as usize]);
        assert_eq!(range("count"), Some("count"));
        assert_eq!(range("b"), Some("a as b"));
        assert!(range("default").unwrap().starts_with("export default"));
        assert_eq!(range("a"), None);
    }
}

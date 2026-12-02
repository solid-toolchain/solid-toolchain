//! The module's value imports, by the local binding's symbol: which module and which exported
//! name each one binds. Computed from the import declarations alone (type-only imports left
//! out), resolved by symbol, never by name, so a local that shadows an import is not it.
//!
//! The lint rules (`solid_check`), the project host's cross-module rule (`solid_project`) and
//! the value origins ([`crate::origins`]) read the same table.

use oxc_ast::ast::{ImportDeclarationSpecifier, Program, Statement};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

/// What an import binds: the module as written and the name imported there (`default` for a
/// default import, `*` for a namespace).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub source: String,
    pub imported: String,
}

impl Import {
    /// Whether it binds a namespace object (`import * as ns`).
    pub fn is_namespace(&self) -> bool {
        self.imported == "*"
    }
}

/// The module's value imports, by local symbol.
#[derive(Debug, Default)]
pub struct Imports(FxHashMap<SymbolId, Import>);

impl Imports {
    /// The value imports `program` declares (its scopes built: the locals carry symbols).
    pub fn find(program: &Program<'_>) -> Self {
        let mut found = FxHashMap::default();
        for statement in &program.body {
            let Statement::ImportDeclaration(declaration) = statement else {
                continue;
            };
            if declaration.import_kind.is_type() {
                continue;
            }
            for specifier in declaration.specifiers.iter().flatten() {
                let (local, imported) = match specifier {
                    ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                        if specifier.import_kind.is_type() {
                            continue;
                        }
                        (&specifier.local, specifier.imported.name().to_string())
                    }
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier) => {
                        (&specifier.local, "default".to_owned())
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier) => {
                        (&specifier.local, "*".to_owned())
                    }
                };
                if let Some(symbol) = local.symbol_id.get() {
                    found.insert(
                        symbol,
                        Import {
                            source: declaration.source.value.display().to_string(),
                            imported,
                        },
                    );
                }
            }
        }
        Self(found)
    }

    pub fn get(&self, symbol: SymbolId) -> Option<&Import> {
        self.0.get(&symbol)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Every value import, by local symbol, in no promised order.
    pub fn iter(&self) -> impl Iterator<Item = (SymbolId, &Import)> + '_ {
        self.0.iter().map(|(symbol, import)| (*symbol, import))
    }

    /// Whether `symbol` is `name` imported from one of Solid's runtime modules
    /// ([`is_solid_module`]).
    pub fn is_solid(&self, symbol: SymbolId, name: &str) -> bool {
        self.get(symbol)
            .is_some_and(|import| import.imported == name && is_solid_module(&import.source))
    }

    /// Whether `symbol` is any import from one of Solid's runtime modules.
    pub fn from_solid(&self, symbol: SymbolId) -> bool {
        self.get(symbol)
            .is_some_and(|import| is_solid_module(&import.source))
    }

    /// Whether the module imports any of `names` from one of Solid's runtime modules.
    pub fn imports_solid(&self, names: &[&str]) -> bool {
        self.0.values().any(|import| {
            names.contains(&import.imported.as_str()) && is_solid_module(&import.source)
        })
    }
}

/// The modules Solid's primitives and control flow are imported from.
pub fn is_solid_module(source: &str) -> bool {
    matches!(
        source,
        "solid-js" | "solid-js/web" | "solid-js/store" | "@solidjs/web" | "@solidjs/signals"
    )
}

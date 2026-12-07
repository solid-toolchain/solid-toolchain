//! The module's value imports, by the local binding's symbol: which module and which exported
//! name each one binds, and what kind of module the specifier names ([`ImportKind`]). Computed
//! from the import declarations alone (type-only imports left out), resolved by symbol, never by
//! name, so a local that shadows an import is not it.
//!
//! Each declaration is read once: its specifier is copied once and shared by every binding it
//! declares ([`Import::source`]), and its kind is classified once, so the table costs the
//! module's text, not bindings × specifier length (FACTS2 §5 debt 5).
//!
//! The lint rules (`solid_check`), the project host's cross-module rule (`solid_project`) and
//! the value origins ([`crate::origins`]) read the same table.
//!
//! [`Declarations`] is the other view of the same statements: each import declaration in
//! source order, with its named specifiers (spans, imported names, type-only or not), indexed
//! by module: what a rule that reads or edits the declarations themselves needs (which module a
//! name is written from, the declaration a specifier can move into). One pass over the top-level
//! statements; every specifier copied once.

use std::sync::Arc;

use oxc_ast::ast::{ImportDeclarationSpecifier, Program, Statement};
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

/// What a declaration's specifier names, by the bundler conventions every Solid host's bundler
/// (Vite, Rsbuild, webpack's `css-loader`) applies. A premise about the bundler, never about the
/// module's text alone: a reader that relies on it states so (`Calls::data`'s stylesheet
/// premise is gated on the host knowing its bundler). By the specifier's extension only: Vite
/// resolves `./theme.css` to `./theme.css.ts` where no `theme.css` exists (a module exporting
/// a shadow root's styles is often so named), a directory named `x.css` to its `index.ts`, and
/// an alias may send `./logo.svg` anywhere: no reader takes it to say what the import loads
/// (the dead-code fact counts such an import as a module of the project).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImportKind {
    /// A JavaScript or TypeScript module (or anything not classified below).
    Value,
    /// A stylesheet (`.css`, `.scss`, `.sass`, `.less`, `.styl`, `.stylus`, `.pcss`, `.postcss`,
    /// `.sss`, by the path before any `?` or `#`): its default or namespace import is a static
    /// object of class names (a CSS module), or a string (`?inline`, `?url`, `?raw`, a plain
    /// stylesheet's deprecated default): either way a value nothing writes and nothing tracks.
    Stylesheet,
    /// An asset (an image, a font, a media file, by the same rule): its default import is the
    /// asset's URL, a string.
    Asset,
}

const STYLESHEETS: [&str; 9] = [
    ".css", ".scss", ".sass", ".less", ".styl", ".stylus", ".pcss", ".postcss", ".sss",
];

const ASSETS: [&str; 20] = [
    ".svg", ".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif", ".ico", ".bmp", ".apng", ".woff",
    ".woff2", ".ttf", ".otf", ".eot", ".mp4", ".webm", ".mp3", ".wav", ".ogg",
];

impl ImportKind {
    /// The kind of a specifier (read once per declaration).
    pub fn of(specifier: &str) -> ImportKind {
        let path = specifier
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .as_bytes();
        // By bytes: a specifier may hold any character, and an extension is ASCII.
        let ends = |extensions: &[&str]| {
            extensions.iter().any(|extension| {
                path.len() >= extension.len()
                    && path[path.len() - extension.len()..]
                        .eq_ignore_ascii_case(extension.as_bytes())
            })
        };
        if ends(&STYLESHEETS) {
            ImportKind::Stylesheet
        } else if ends(&ASSETS) {
            ImportKind::Asset
        } else {
            ImportKind::Value
        }
    }
}

/// What an import binds: the module as written (shared by every binding of its declaration),
/// the name imported there (`default` for a default import, `*` for a namespace) and the
/// declaration's [`ImportKind`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub source: Arc<str>,
    pub imported: String,
    pub kind: ImportKind,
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
        Self::collect(program, false)
    }

    /// Every import `program` declares, the type-only ones included (`import type { T }`,
    /// `import { type T }`), in the same shape: for a reader that names where a binding comes
    /// from (a hover), never for one that asks what a value is (those read [`Imports::find`],
    /// which a type-only import is no part of).
    pub fn declared(program: &Program<'_>) -> Self {
        Self::collect(program, true)
    }

    fn collect(program: &Program<'_>, types: bool) -> Self {
        let mut found = FxHashMap::default();
        for statement in &program.body {
            let Statement::ImportDeclaration(declaration) = statement else {
                continue;
            };
            if !types && declaration.import_kind.is_type() {
                continue;
            }
            // Once per declaration: the specifier's copy and its kind.
            let mut shared: Option<(Arc<str>, ImportKind)> = None;
            for specifier in declaration.specifiers.iter().flatten() {
                let (local, imported) = match specifier {
                    ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                        if !types && specifier.import_kind.is_type() {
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
                    let (source, kind) = shared.get_or_insert_with(|| {
                        let source = declaration.source.value.display().to_string();
                        let kind = ImportKind::of(&source);
                        (Arc::from(source), kind)
                    });
                    found.insert(
                        symbol,
                        Import {
                            source: Arc::clone(source),
                            imported,
                            kind: *kind,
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

    /// The kind of the module `symbol` is imported from; `None` when it is no value import.
    pub fn kind(&self, symbol: SymbolId) -> Option<ImportKind> {
        self.get(symbol).map(|import| import.kind)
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

/// Whether the module is in no import cycle, so that no module evaluates before its body with
/// access to its bindings: every module it depends on statically (an import declaration,
/// `export … from`, `import x = require(…)`, none erased as a type) is one `never_imports`
/// proves never imports a module of the project, and its text holds none of
/// `import.meta.glob` (Vite turns it into static imports), `require` (webpack and Rspack load
/// a `require(…)` of an ES module at once, and `require.context`; Rollup's
/// `transformMixedEsModules` turns it into an import) and `webpackContext`. A dynamic
/// `import()` is no dependency: the module it loads waits on this one's body. In a cycle,
/// another module of it evaluates first and may call a hoisted function before the body
/// throws, or defer a call (a timer, a listener) past a declaration the body evaluates before
/// it. Only the module's own text is read: what a compiler or a plugin adds (Solid's runtime
/// import under a custom `moduleName`, an auto-import), and whether a loader hands a later
/// import the exports of a module that threw, are the caller's premises (research D2,
/// `crate::called`).
pub fn acyclic(program: &Program<'_>, never_imports: impl Fn(&str) -> bool) -> bool {
    use oxc_ast::ast::TSModuleReference;
    let text = program.source_text;
    if ["import.meta.glob", "require", "webpackContext"]
        .iter()
        .any(|word| text.contains(word))
    {
        return false;
    }
    program.body.iter().all(|statement| {
        solid_kernel::work::tick();
        let (source, type_only) = match statement {
            Statement::ImportDeclaration(declaration) => {
                (Some(&declaration.source), declaration.import_kind.is_type())
            }
            Statement::ExportAllDeclaration(export) => {
                (Some(&export.source), export.export_kind.is_type())
            }
            Statement::ExportFromDeclaration(export) => {
                (Some(&export.source), export.export_kind.is_type())
            }
            Statement::TSImportEqualsDeclaration(declaration) => {
                match &declaration.module_reference {
                    TSModuleReference::ExternalModuleReference(reference) => (
                        Some(&reference.expression),
                        declaration.import_kind.is_type(),
                    ),
                    _ => (None, true),
                }
            }
            _ => (None, true),
        };
        match source {
            Some(source) => type_only || never_imports(&source.value.display().to_string()),
            None => true,
        }
    })
}

/// One import declaration ([`Declarations`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    /// Its index in the program's top-level statements.
    pub statement: u32,
    pub span: Span,
    /// The module as written (its value: escapes decoded), shared by every declaration of it.
    pub source: Arc<str>,
    /// The string literal naming the module, quotes included.
    pub source_span: Span,
    pub kind: ImportKind,
    /// `import type …`: erased whole.
    pub type_only: bool,
    /// It has a default import (`import D, …`).
    pub default: bool,
    /// It has a namespace import (`import * as N`).
    pub namespace: bool,
    /// Its specifiers, default and namespace included (0 for `import "x"` and `import {} from`).
    pub specifiers: u32,
    named: std::ops::Range<u32>,
}

/// One `{ name }` or `{ name as local }` of a declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// Its index among the declaration's specifiers (a default import before the braces counts).
    pub index: u32,
    /// The name imported (a string name's value).
    pub imported: Arc<str>,
    /// The imported name's token (what TypeScript reports a missing export at).
    pub token: Span,
    /// The whole specifier (`name as local`, `type name`).
    pub span: Span,
    /// `{ type name }`.
    pub type_only: bool,
    /// The binding it declares (the program's scopes built), for the facts kept by symbol
    /// ([`Imports`], [`crate::retained`]).
    pub local: Option<SymbolId>,
}

/// The module's import declarations, in source order, with their named specifiers, and the
/// first one of each module ([`Declarations::first`]). Computed once per document (`solid_check`
/// keeps it in `CheckCx`'s shared cells).
#[derive(Debug, Default)]
pub struct Declarations {
    list: Vec<Declaration>,
    named: Vec<Named>,
    /// By module: the first declaration that is not `import type`, and the first of those with
    /// a named specifier.
    first: FxHashMap<Arc<str>, (u32, Option<u32>)>,
}

impl Declarations {
    pub fn find(program: &Program<'_>) -> Self {
        let mut out = Declarations::default();
        for (statement, item) in program.body.iter().enumerate() {
            let Statement::ImportDeclaration(declaration) = item else {
                continue;
            };
            let text = declaration.source.value.display().to_string();
            // One copy per module, shared by its declarations.
            let source = match out.first.get_key_value(text.as_str()) {
                Some((source, _)) => Arc::clone(source),
                None => Arc::from(text),
            };
            let start = out.named.len() as u32;
            let (mut default, mut namespace) = (false, false);
            let specifiers: &[ImportDeclarationSpecifier<'_>] =
                declaration.specifiers.as_deref().map_or(&[], |list| list);
            for (index, specifier) in specifiers.iter().enumerate() {
                match specifier {
                    ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                        out.named.push(Named {
                            index: index as u32,
                            imported: Arc::from(specifier.imported.name().as_str()),
                            token: specifier.imported.span(),
                            span: specifier.span,
                            type_only: specifier.import_kind.is_type(),
                            local: specifier.local.symbol_id.get(),
                        });
                    }
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => default = true,
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => namespace = true,
                }
            }
            let named = start..out.named.len() as u32;
            let at = out.list.len() as u32;
            let type_only = declaration.import_kind.is_type();
            if !type_only {
                let entry = out.first.entry(Arc::clone(&source)).or_insert((at, None));
                if entry.1.is_none() && !named.is_empty() {
                    entry.1 = Some(at);
                }
            }
            out.list.push(Declaration {
                statement: statement as u32,
                span: declaration.span,
                kind: ImportKind::of(&source),
                source,
                source_span: declaration.source.span,
                type_only,
                default,
                namespace,
                specifiers: specifiers.len() as u32,
                named,
            });
        }
        out
    }

    /// Every declaration, in source order.
    pub fn iter(&self) -> std::slice::Iter<'_, Declaration> {
        self.list.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// `declaration`'s named specifiers, in source order.
    pub fn named(&self, declaration: &Declaration) -> &[Named] {
        &self.named[declaration.named.start as usize..declaration.named.end as usize]
    }

    /// Whether some declaration of `source` is not `import type` (O(1)).
    pub fn imports(&self, source: &str) -> bool {
        self.first.contains_key(source)
    }

    /// The first declaration of `source` that is not `import type` (`import "x"` included).
    pub fn first(&self, source: &str) -> Option<&Declaration> {
        self.first
            .get(source)
            .map(|(at, _)| &self.list[*at as usize])
    }

    /// The first declaration of `source` that is not `import type` and has a named specifier
    /// (a name can be added after its last one).
    pub fn first_named(&self, source: &str) -> Option<&Declaration> {
        self.first
            .get(source)
            .and_then(|(_, named)| *named)
            .map(|at| &self.list[at as usize])
    }
}

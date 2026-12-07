//! [`summarize`]: a module's exports and their kinds, from its syntax and the compiler's public
//! facts.
//!
//! Every rule reads the module alone; a binding imported from another module is never
//! classified here (it is a [`Binding::ReExport`] when exported, and [`ExportKind::Unknown`]
//! when only used), so a summary depends on its module's text and nothing else.
//!
//! - **Components** come from the refresh pass's registrations, read through D4
//!   ([`solid_compile::analyze`] with `refresh`: the same decision `transform` makes) and from
//!   D4's element table (a binding the module renders as a component tag). The function-shape
//!   rule the refresh pass applies is applied here too, so a module the pass leaves alone
//!   (`@refresh skip`, `@refresh reload`, a document shell) or one the compiler refuses still
//!   classifies its components.
//! - **Signals, stores, contexts, `lazy`** are calls of the primitives imported from Solid's
//!   packages ([`SOURCES`]), by imported name, through any local alias or a namespace import.
//! - **Server functions**: the `"use server"` directive, as the server-functions pass reads it.

use std::cell::{Cell, RefCell};

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_compile::CheckAnalysis;
use solid_compile::facts::{ComponentDeclaration, ComponentFact, ElementKind};
use solid_compile::{AnalyzeOptions, DomOptions, Generate, Passes, RefreshPass, TransformOptions};
use solid_kernel::Diagnostic;

use crate::constants::exported_constants;
use crate::in_place::exported_in_place;
use crate::{Binding, Export, ExportKind, Imported, Summary};
use oxc_semantic::Scoping;

/// How deep function bodies (and binding chains) are followed before the rules give up.
const MAX_NESTING: u32 = 16;

/// The modules whose primitives the rules recognize.
pub const SOURCES: [&str; 7] = [
    "solid-js",
    "solid-js/store",
    "solid-js/web",
    "@solidjs/signals",
    "@solidjs/web",
    "@solidjs/router",
    "@solidjs/start",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Primitive {
    /// Returns an accessor or `[accessor, setter]`.
    Signal,
    /// `createResource`: `[resource, { mutate, refetch }]`.
    Resource,
    /// Returns a store or `[store, setter]`.
    Store,
    Context,
    Lazy,
}

fn primitive(name: &str) -> Option<Primitive> {
    Some(match name {
        "createSignal" | "createMemo" | "createAsync" | "createOptimistic" | "createSelector"
        | "createDeferred" => Primitive::Signal,
        "createResource" => Primitive::Resource,
        "createStore"
        | "createMutable"
        | "createProjection"
        | "createOptimisticStore"
        | "createAsyncStore" => Primitive::Store,
        "createContext" => Primitive::Context,
        "lazy" => Primitive::Lazy,
        _ => return None,
    })
}

/// Summarizes the module at `path` (its dialect comes from the extension, as for `transform`).
/// A module that does not parse is the parser's error; a module the JSX transform refuses still
/// has a summary (its components then come from the shape rule alone).
pub fn summarize(source: &str, path: &str) -> Result<Summary, Diagnostic> {
    let allocator = Allocator::default();
    let source_type = solid_syntax::source_type(path)?;
    let text = allocator.alloc_str(source);
    let module = solid_syntax::parse_source(&allocator, text, source_type)?;
    let analysis = if wants_analysis(source, path) {
        let built_ins = solid_compile::default_built_ins();
        let transform = analysis_options(path, &built_ins);
        let options = AnalyzeOptions::new(&transform).with_refresh(true);
        solid_compile::analyze(source, &options).ok()
    } else {
        None
    };
    Ok(summarize_parsed(
        &module.program,
        source,
        path,
        analysis.as_ref(),
        None,
    ))
}

/// Whether [`summarize_parsed`] reads D4's analysis of the module: it does when it can add
/// something the syntax rules do not already decide, that is when the module holds a JSX tag
/// (call-shaped registrations and tag evidence need one) or a `@refresh component` pragma. A
/// `.tsrx` module (its front end lowers it to JSX) reads as a JSX one.
pub fn wants_analysis(source: &str, path: &str) -> bool {
    let jsx = path.ends_with(".tsrx")
        || solid_syntax::source_type(path).is_ok_and(|source_type| source_type.is_jsx());
    (jsx && source.contains('<')) || source.contains("@refresh component")
}

/// [`summarize`] on a module the caller parsed (a host that parses a file once for its import
/// scan, its summary and its checks). `analysis` is D4's [`solid_compile::analyze`] of the same
/// source under [`analysis_options`] with `refresh` (default built-ins), or `None` when that
/// analysis failed or was not run; it is read only when [`wants_analysis`] says so, so a
/// summary depends on the text and the path alone. `program` may have gone through the
/// analysis's attribute-value normalization (`a=<b />` read as `a={<b />}`), which no rule here
/// reads. `scoping`: the program's scopes, when the caller built them; otherwise they are built
/// here for a module that exports a candidate constant ([`crate::constants`]), which sets the
/// tree's scope cells (pass them when the tree's cells are read afterwards).
pub fn summarize_parsed(
    program: &Program<'_>,
    source: &str,
    path: &str,
    analysis: Option<&solid_compile::facts::Analysis>,
    scoping: Option<&Scoping>,
) -> Summary {
    let evidence = match analysis {
        Some(analysis) if wants_analysis(source, path) => Evidence::of(
            &analysis.components,
            analysis
                .elements
                .iter()
                .filter(|element| {
                    element.kind == ElementKind::Component && !element.tag.contains(['.', ':'])
                })
                .map(|element| &element.tag),
        ),
        _ => Evidence::default(),
    };
    with_constants(
        Classifier::new(program, evidence).summary(),
        program,
        path,
        scoping,
    )
}

/// [`summarize_parsed`] from the check-only analysis (`solid_compile::analyze_for_checks`, under
/// [`analysis_options`] with `refresh`) instead of D4's: the same summary, from the part of the
/// analysis a summary reads ([`CheckAnalysis::of`] of the full one).
pub fn summarize_checked(
    program: &Program<'_>,
    source: &str,
    path: &str,
    analysis: Option<&CheckAnalysis>,
    scoping: Option<&Scoping>,
) -> Summary {
    let evidence = match analysis {
        Some(analysis) if wants_analysis(source, path) => {
            Evidence::of(&analysis.components, analysis.component_tags.iter())
        }
        _ => Evidence::default(),
    };
    with_constants(
        Classifier::new(program, evidence).summary(),
        program,
        path,
        scoping,
    )
}

/// `summary` with its exported constants and the props its components insert in place
/// ([`crate::in_place`]): none in a `"use server"` module, whose every export is a server
/// reference on the client (a function) and a server function on the server.
fn with_constants(
    summary: Summary,
    program: &Program<'_>,
    path: &str,
    scoping: Option<&Scoping>,
) -> Summary {
    let summary = summary.with_shape(crate::shape::shape(program, path));
    if summary.server() {
        return summary;
    }
    // One scope build for both, when the caller has none and either reads them (it sets the
    // tree's scope cells, as either would alone).
    let built;
    let scoping = match scoping {
        Some(scoping) => Some(scoping),
        None if crate::constants::wants_scopes(program, path)
            || crate::in_place::wants_scopes(program, path) =>
        {
            built = oxc_semantic::SemanticBuilder::new()
                .with_build_nodes(false)
                .build(program)
                .semantic
                .into_scoping();
            Some(&built)
        }
        None => None,
    };
    let summary = summary.with_constants(exported_constants(program, path, scoping));
    let summary = summary.with_in_place(exported_in_place(program, path, scoping));
    with_hooks(summary, program, path, scoping)
}

/// `summary` with ruling UC's context hooks and provider tags
/// ([`solid_semantic::hooks`]): none in a declaration file.
fn with_hooks(
    summary: Summary,
    program: &Program<'_>,
    path: &str,
    scoping: Option<&Scoping>,
) -> Summary {
    let source = program.source_text;
    let hooks = solid_semantic::hooks::wants_hooks(source);
    let providers = solid_semantic::hooks::wants_providers(source)
        && (program.source_type.is_jsx() || path.ends_with(".tsrx"));
    if !(hooks || providers)
        || crate::constants::is_declaration_file(path)
        || program.source_type.is_typescript_definition()
    {
        return summary;
    }
    let built;
    let scoping = match scoping {
        Some(scoping) => scoping,
        None => {
            built = oxc_semantic::SemanticBuilder::new()
                .with_build_nodes(false)
                .build(program)
                .semantic
                .into_scoping();
            &built
        }
    };
    let found: Vec<crate::Hook> = if hooks {
        solid_semantic::hooks::context_hooks(program, scoping)
            .into_iter()
            .flat_map(|hook| {
                hook.contexts
                    .into_iter()
                    .map(move |(context, exported)| crate::Hook {
                        name: hook.name.clone(),
                        context,
                        exported,
                    })
            })
            .collect()
    } else {
        Vec::new()
    };
    let provided = if providers {
        solid_semantic::hooks::providers(program, scoping)
    } else {
        Vec::new()
    };
    summary.with_hooks(found, provided)
}

/// What D4's facts add to the syntax: the refresh pass's registrations and the component tags.
#[derive(Default)]
struct Evidence {
    components: FxHashSet<String>,
    contexts: FxHashSet<String>,
    tags: FxHashSet<String>,
}

impl Evidence {
    /// From the registered components and the identifier tags rendered as components (D4's
    /// element table also lists `<this>`, which the check-only analysis leaves out: no binding
    /// has that name, so the summary is the same).
    fn of<'t>(components: &[ComponentFact], tags: impl Iterator<Item = &'t String>) -> Evidence {
        let mut evidence = Evidence::default();
        for component in components {
            match component.declaration {
                ComponentDeclaration::Context => {
                    evidence.contexts.insert(component.name.clone());
                }
                _ => {
                    evidence.components.insert(component.name.clone());
                }
            }
        }
        evidence.tags.extend(tags.cloned());
        evidence
    }
}

/// The options a summary's analysis runs with: a default DOM compile with the refresh pass (no
/// signatures: the registrations are all a summary reads), `path` its file name. A host that
/// analyzes under options whose `analysis()` equals these (with the default built-ins) can hand
/// its [`solid_compile::analyze`] result to [`summarize_parsed`].
pub fn analysis_options<'o>(path: &'o str, built_ins: &'o [String]) -> TransformOptions<'o> {
    TransformOptions {
        host: Default::default(),
        server_directive: Some("use server"),
        filename: Some(path),
        require_import_source: None,
        tsrx: false,
        source_map: false,
        static_marker: "@static",
        built_ins,
        lower_show: false,
        generate: Generate::Dom(DomOptions {
            module_name: "@solidjs/web",
            hydratable: false,
            context_to_custom_elements: true,
            omit_quotes: true,
            omit_attribute_spacing: true,
            inline_styles: true,
            omit_nested_closing_tags: false,
            omit_last_closing_tag: true,
            validate: true,
            wrap_conditionals: true,
            effect_wrapper: Some("effect"),
            dev: false,
            delegate_events: true,
            delegated_events: &[],
            memo_wrapper: Some("memo"),
            binding_names: false,
            location_base: None,
            component_names: false,
        }),
        passes: Passes {
            refresh: Some(RefreshPass {
                bundler: solid_compile::Bundler::Vite,
                fix_render: false,
                granular: false,
                import_source: None,
            }),
            ..Passes::default()
        },
    }
}

/// A declaration of a binding, module-level or function-local.
#[derive(Clone, Copy)]
enum Decl<'p, 'a> {
    Function(&'p Function<'a>),
    /// `const x = init`.
    Init(&'p Expression<'a>),
    /// `const [a, b] = init`: the element's index; `None` for any other pattern position.
    Element(&'p Expression<'a>, Option<usize>),
    /// A binding with no initializer the rules can read (`let x;`, a parameter-like pattern).
    Opaque,
    Value,
    Type,
    Import {
        source: &'p str,
        imported: Option<&'p str>,
    },
    Namespace {
        source: &'p str,
    },
}

type Scope<'p, 'a> = FxHashMap<&'p str, Decl<'p, 'a>>;

/// A function or arrow node's address, and the name it is read under.
type FunctionKey = (usize, Option<String>);

struct Classifier<'p, 'a> {
    program: &'p Program<'a>,
    module: Scope<'p, 'a>,
    /// The module-level names whose type is their declaration's own ([`plain_names`]).
    plain: FxHashSet<&'p str>,
    evidence: Evidence,
    server: bool,
    /// Module-level kinds, memoized; `None` while one is being decided (a cycle: unknown).
    kinds: RefCell<FxHashMap<&'p str, Option<ExportKind>>>,
    /// How many function bodies are being read: local functions may call each other.
    nesting: Cell<u32>,
    /// Function and arrow kinds by node (and the name they are read under), memoized; `None`
    /// while one is being decided (a recursion: a plain function). Without it, local functions
    /// returning calls of each other were read once per path to them: exponential up to
    /// [`MAX_NESTING`] (a 55 KB bundled module took 4.6 s).
    functions: RefCell<FxHashMap<FunctionKey, Option<ExportKind>>>,
}

impl<'p, 'a> Classifier<'p, 'a> {
    fn new(program: &'p Program<'a>, evidence: Evidence) -> Self {
        let mut module = Scope::default();
        for statement in &program.body {
            declare_statement(statement, &mut module);
        }
        let server = has_use_server(&program.directives);
        let plain = plain_names(program);
        Self {
            program,
            module,
            plain,
            evidence,
            server,
            kinds: RefCell::default(),
            nesting: Cell::new(0),
            functions: RefCell::default(),
        }
    }

    fn summary(&self) -> Summary {
        let mut exports = Exports::default();
        let mut stars: Vec<String> = Vec::new();
        // Whether each exported name's value is plain, the last export of a name winning.
        let mut plain: FxHashMap<String, bool> = FxHashMap::default();
        let local = |exports: &mut Exports, name: &str, kind: ExportKind| {
            exports.push(name.to_owned(), Binding::Local(self.server_kind(kind)));
        };
        for statement in &self.program.body {
            match statement {
                Statement::ExportDeclaration(export) => {
                    let mut names = Vec::new();
                    declaration_names(&export.declaration, &mut names);
                    for name in names {
                        let kind = self.binding_kind(name);
                        local(&mut exports, name, kind);
                        plain.insert(name.to_owned(), self.plain.contains(name));
                    }
                }
                Statement::ExportNamedDeclaration(export) => {
                    for specifier in &export.specifiers {
                        let exported = specifier.exported.name().as_str().to_owned();
                        let local_name = specifier.local.name();
                        let local_name = local_name.as_str();
                        if export.export_kind.is_type() || specifier.export_kind.is_type() {
                            match self.module.get(local_name) {
                                Some(Decl::Import { .. } | Decl::Namespace { .. }) => {}
                                _ => {
                                    plain.insert(exported.clone(), false);
                                    exports.push(exported, Binding::Local(ExportKind::Type));
                                    continue;
                                }
                            }
                        }
                        plain.insert(exported.clone(), self.plain.contains(local_name));
                        let binding = self.local_export(local_name);
                        let binding = match binding {
                            Binding::Local(kind) => Binding::Local(self.server_kind(kind)),
                            other => other,
                        };
                        exports.push(exported, binding);
                    }
                }
                Statement::ExportFromDeclaration(export) => {
                    let Some(source) = export.source.value.as_str() else {
                        continue;
                    };
                    for specifier in &export.specifiers {
                        // `export type { A } from` / `export { type A } from`: TypeScript erases
                        // it, so it provides no value (#141 B2). It still holds the name, as the
                        // local form does: in TypeScript's view it shadows an `export *` that
                        // provides `A`, whose value then reaches importers at run time, so no
                        // answer may come through either.
                        if export.export_kind.is_type() || specifier.export_kind.is_type() {
                            exports.push(
                                specifier.exported.name().as_str().to_owned(),
                                Binding::Local(ExportKind::Type),
                            );
                            continue;
                        }
                        exports.push(
                            specifier.exported.name().as_str().to_owned(),
                            Binding::ReExport {
                                specifier: source.to_owned(),
                                imported: Imported::Name(
                                    specifier.local.name().as_str().to_owned(),
                                ),
                            },
                        );
                    }
                }
                Statement::ExportAllDeclaration(export) => {
                    let Some(source) = export.source.value.as_str() else {
                        continue;
                    };
                    match &export.exported {
                        Some(name) => exports.push(
                            name.name().as_str().to_owned(),
                            Binding::ReExport {
                                specifier: source.to_owned(),
                                imported: Imported::Namespace,
                            },
                        ),
                        None => stars.push(source.to_owned()),
                    }
                }
                Statement::ExportDefaultDeclaration(export) => {
                    let is_plain = match &export.declaration {
                        ExportDefaultDeclarationKind::FunctionDeclaration(_)
                        | ExportDefaultDeclarationKind::ClassDeclaration(_) => true,
                        declaration => declaration.as_expression().is_some_and(|expression| {
                            match without_values(expression) {
                                Expression::Identifier(identifier) => {
                                    self.plain.contains(identifier.name.as_str())
                                }
                                expression => plain_shape(expression),
                            }
                        }),
                    };
                    plain.insert("default".to_owned(), is_plain);
                    let binding = match &export.declaration {
                        ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                            Binding::Local(match &function.id {
                                Some(id) => self.binding_kind(id.name.as_str()),
                                None => self.function_kind(function, None, &[]),
                            })
                        }
                        ExportDefaultDeclarationKind::ClassDeclaration(_) => {
                            Binding::Local(ExportKind::Value)
                        }
                        ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => {
                            Binding::Local(ExportKind::Type)
                        }
                        declaration => match declaration.as_expression() {
                            Some(expression) => match unwrap(expression) {
                                Expression::Identifier(identifier) => {
                                    self.local_export(identifier.name.as_str())
                                }
                                expression => {
                                    Binding::Local(self.expression_kind(expression, None, &[]))
                                }
                            },
                            None => Binding::Local(ExportKind::Unknown),
                        },
                    };
                    let binding = match binding {
                        Binding::Local(kind) if kind != ExportKind::Type => {
                            Binding::Local(self.server_kind(kind))
                        }
                        other => other,
                    };
                    exports.push("default".to_owned(), binding);
                }
                _ => {}
            }
        }
        let exports = exports.list;
        let local_plain: Vec<String> = exports
            .iter()
            .filter(|export| {
                matches!(export.binding, Binding::Local(kind) if kind != ExportKind::Type)
                    && plain.get(&export.name).copied().unwrap_or(false)
            })
            .map(|export| export.name.clone())
            .collect();
        Summary::new(self.server, exports, stars).with_plain(local_plain)
    }

    /// In a `"use server"` module, every exported value is a server function.
    fn server_kind(&self, kind: ExportKind) -> ExportKind {
        if self.server && kind != ExportKind::Type {
            ExportKind::ServerFunction
        } else {
            kind
        }
    }

    /// `export { name }` / `export default name`: a re-export when `name` is an import.
    fn local_export(&self, name: &str) -> Binding {
        match self.module.get(name) {
            Some(Decl::Import { source, imported }) => Binding::ReExport {
                specifier: (*source).to_owned(),
                imported: Imported::Name(imported.unwrap_or("default").to_owned()),
            },
            Some(Decl::Namespace { source }) => Binding::ReExport {
                specifier: (*source).to_owned(),
                imported: Imported::Namespace,
            },
            _ => Binding::Local(self.binding_kind(name)),
        }
    }

    /// The kind of a module-level binding.
    fn binding_kind(&self, name: &str) -> ExportKind {
        if let Some(known) = self.kinds.borrow().get(name) {
            return known.unwrap_or(ExportKind::Unknown);
        }
        let Some((&key, &decl)) = self.module.get_key_value(name) else {
            return ExportKind::Unknown;
        };
        self.kinds.borrow_mut().insert(key, None);
        let mut kind = self.decl_kind(name, decl, &[]);
        if self.evidence.contexts.contains(name) {
            kind = ExportKind::Context;
        } else if (self.evidence.components.contains(name)
            && !matches!(kind, ExportKind::ServerFunction | ExportKind::Context))
            || (kind == ExportKind::Unknown && self.evidence.tags.contains(name))
        {
            // The refresh pass registers it, or the module renders it as a component tag.
            kind = ExportKind::Component;
        }
        self.kinds.borrow_mut().insert(key, Some(kind));
        kind
    }

    fn decl_kind(&self, name: &str, decl: Decl<'p, 'a>, locals: &[&Scope<'p, 'a>]) -> ExportKind {
        match decl {
            Decl::Function(function) => self.function_kind(function, Some(name), locals),
            Decl::Init(init) => self.expression_kind(init, Some(name), locals),
            Decl::Element(init, index) => self.element_kind(init, index, locals),
            Decl::Value => ExportKind::Value,
            Decl::Type => ExportKind::Type,
            Decl::Opaque | Decl::Import { .. } | Decl::Namespace { .. } => ExportKind::Unknown,
        }
    }

    /// The kind of `name` as seen from inside functions with these local scopes (innermost
    /// last), then the module.
    fn name_kind(&self, name: &str, locals: &[&Scope<'p, 'a>], depth: u32) -> ExportKind {
        for scope in locals.iter().rev() {
            if let Some(&decl) = scope.get(name) {
                if depth > MAX_NESTING {
                    return ExportKind::Unknown;
                }
                return match decl {
                    Decl::Init(init) => {
                        self.expression_kind_at(init, Some(name), locals, depth + 1)
                    }
                    other => self.decl_kind(name, other, locals),
                };
            }
        }
        self.binding_kind(name)
    }

    /// `compute`'s kind for the function or arrow at `node`, memoized.
    fn memoized(
        &self,
        node: usize,
        name: Option<&str>,
        compute: impl FnOnce() -> ExportKind,
    ) -> ExportKind {
        solid_kernel::work::tick();
        let key = (node, name.map(str::to_owned));
        if let Some(known) = self.functions.borrow().get(&key) {
            return known.unwrap_or(ExportKind::Function);
        }
        self.functions.borrow_mut().insert(key.clone(), None);
        let kind = compute();
        self.functions.borrow_mut().insert(key, Some(kind));
        kind
    }

    fn function_kind(
        &self,
        function: &'p Function<'a>,
        name: Option<&str>,
        locals: &[&Scope<'p, 'a>],
    ) -> ExportKind {
        self.memoized(std::ptr::from_ref(function) as usize, name, || {
            self.function_kind_uncached(function, name, locals)
        })
    }

    fn function_kind_uncached(
        &self,
        function: &'p Function<'a>,
        name: Option<&str>,
        locals: &[&Scope<'p, 'a>],
    ) -> ExportKind {
        let Some(body) = &function.body else {
            return ExportKind::Function;
        };
        if has_use_server(&body.directives) {
            return ExportKind::ServerFunction;
        }
        let shaped =
            !function.r#async && !function.generator && parameter_count(&function.params) < 2;
        if shaped && component_named(name, || holds_jsx_function(function)) {
            return ExportKind::Component;
        }
        self.returns_kind(&body.statements, None, locals)
    }

    fn arrow_kind(
        &self,
        arrow: &'p ArrowFunctionExpression<'a>,
        name: Option<&str>,
        locals: &[&Scope<'p, 'a>],
    ) -> ExportKind {
        self.memoized(std::ptr::from_ref(arrow) as usize, name, || {
            self.arrow_kind_uncached(arrow, name, locals)
        })
    }

    fn arrow_kind_uncached(
        &self,
        arrow: &'p ArrowFunctionExpression<'a>,
        name: Option<&str>,
        locals: &[&Scope<'p, 'a>],
    ) -> ExportKind {
        if let ArrowFunctionBody::FunctionBody(body) = &arrow.body
            && has_use_server(&body.directives)
        {
            return ExportKind::ServerFunction;
        }
        let shaped = !arrow.r#async && parameter_count(&arrow.params) < 2;
        if shaped && component_named(name, || holds_jsx_arrow(arrow)) {
            return ExportKind::Component;
        }
        match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => {
                self.returns_kind(&body.statements, None, locals)
            }
            body => match body.as_expression() {
                Some(expression) => self.returns_kind(&[], Some(expression), locals),
                None => ExportKind::Function,
            },
        }
    }

    /// A function's kind from what it returns: a signal or a store makes it a signal or store
    /// function, anything else a plain function.
    fn returns_kind(
        &self,
        statements: &'p [Statement<'a>],
        expression_body: Option<&'p Expression<'a>>,
        outer: &[&Scope<'p, 'a>],
    ) -> ExportKind {
        if self.nesting.get() >= MAX_NESTING {
            return ExportKind::Function;
        }
        self.nesting.set(self.nesting.get() + 1);
        let kind = self.returns_kind_inner(statements, expression_body, outer);
        self.nesting.set(self.nesting.get() - 1);
        kind
    }

    fn returns_kind_inner(
        &self,
        statements: &'p [Statement<'a>],
        expression_body: Option<&'p Expression<'a>>,
        outer: &[&Scope<'p, 'a>],
    ) -> ExportKind {
        let mut body = Body::default();
        match expression_body {
            Some(expression) => body.returns.push(expression),
            None => {
                for statement in statements {
                    body.visit_statement(statement);
                }
            }
        }
        let mut locals: Vec<&Scope<'p, 'a>> = outer.to_vec();
        locals.push(&body.scope);
        let mut result = ExportKind::Function;
        for returned in body.returns {
            match self.reactive(returned, &locals, 0) {
                Some(ExportKind::Store) => return ExportKind::StoreFunction,
                Some(_) => result = ExportKind::SignalFunction,
                None => {}
            }
        }
        result
    }

    /// `Signal` or `Store` when `expression` is one, holds one (array elements, object property
    /// values), or names one.
    fn reactive(
        &self,
        expression: &'p Expression<'a>,
        locals: &[&Scope<'p, 'a>],
        depth: u32,
    ) -> Option<ExportKind> {
        if depth > MAX_NESTING {
            return None;
        }
        let reactive = |kind: ExportKind| match kind {
            ExportKind::Signal | ExportKind::Store => Some(kind),
            _ => None,
        };
        match unwrap(expression) {
            Expression::Identifier(identifier) => {
                reactive(self.name_kind(identifier.name.as_str(), locals, depth + 1))
            }
            Expression::CallExpression(_) => {
                reactive(self.expression_kind_at(expression, None, locals, depth + 1))
            }
            Expression::ArrayExpression(array) => {
                let mut found = None;
                for element in &array.elements {
                    let kind = match element {
                        ArrayExpressionElement::SpreadElement(spread) => {
                            self.reactive(&spread.argument, locals, depth + 1)
                        }
                        ArrayExpressionElement::Elision(_) => None,
                        element => element
                            .as_expression()
                            .and_then(|element| self.reactive(element, locals, depth + 1)),
                    };
                    found = strongest(found, kind);
                }
                found
            }
            Expression::ObjectExpression(object) => {
                let mut found = None;
                for property in &object.properties {
                    let kind = match property {
                        ObjectPropertyKind::ObjectProperty(property) => {
                            self.reactive(&property.value, locals, depth + 1)
                        }
                        ObjectPropertyKind::MethodProperty(_) => None,
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            self.reactive(&spread.argument, locals, depth + 1)
                        }
                    };
                    found = strongest(found, kind);
                }
                found
            }
            _ => None,
        }
    }

    fn expression_kind(
        &self,
        expression: &'p Expression<'a>,
        name: Option<&str>,
        locals: &[&Scope<'p, 'a>],
    ) -> ExportKind {
        self.expression_kind_at(expression, name, locals, 0)
    }

    fn expression_kind_at(
        &self,
        expression: &'p Expression<'a>,
        name: Option<&str>,
        locals: &[&Scope<'p, 'a>],
        depth: u32,
    ) -> ExportKind {
        match unwrap(expression) {
            Expression::ArrowFunctionExpression(arrow) => self.arrow_kind(arrow, name, locals),
            Expression::FunctionExpression(function) => self.function_kind(function, name, locals),
            Expression::CallExpression(call) => {
                if let Some(primitive) = self.callee_primitive(&call.callee, locals) {
                    return match primitive {
                        Primitive::Signal | Primitive::Resource => ExportKind::Signal,
                        Primitive::Store => ExportKind::Store,
                        Primitive::Context => ExportKind::Context,
                        Primitive::Lazy => ExportKind::Component,
                    };
                }
                if let Expression::Identifier(callee) = unwrap(&call.callee) {
                    match self.name_kind(callee.name.as_str(), locals, depth + 1) {
                        ExportKind::SignalFunction => return ExportKind::Signal,
                        ExportKind::StoreFunction => return ExportKind::Store,
                        _ => {}
                    }
                }
                ExportKind::Unknown
            }
            Expression::Identifier(identifier) => {
                if depth > MAX_NESTING {
                    return ExportKind::Unknown;
                }
                self.name_kind(identifier.name.as_str(), locals, depth + 1)
            }
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::ArrayExpression(_)
            | Expression::ObjectExpression(_)
            | Expression::ClassExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UpdateExpression(_) => ExportKind::Value,
            Expression::JSXElement(_) | Expression::JSXFragment(_) => ExportKind::Value,
            _ => ExportKind::Unknown,
        }
    }

    /// `const [a, b] = init`: the element at `index`.
    fn element_kind(
        &self,
        init: &'p Expression<'a>,
        index: Option<usize>,
        locals: &[&Scope<'p, 'a>],
    ) -> ExportKind {
        let Expression::CallExpression(call) = unwrap(init) else {
            return ExportKind::Unknown;
        };
        let Some(primitive) = self.callee_primitive(&call.callee, locals) else {
            return ExportKind::Unknown;
        };
        match (primitive, index) {
            (Primitive::Signal | Primitive::Resource, Some(0)) => ExportKind::Signal,
            (Primitive::Store, Some(0)) => ExportKind::Store,
            (Primitive::Signal | Primitive::Store, Some(_)) => ExportKind::Function,
            (Primitive::Resource, Some(_)) => ExportKind::Value,
            _ => ExportKind::Unknown,
        }
    }

    /// The Solid primitive `callee` names: an identifier imported from [`SOURCES`] (by its
    /// imported name) or a member of a namespace import of one.
    fn callee_primitive(
        &self,
        callee: &'p Expression<'a>,
        locals: &[&Scope<'p, 'a>],
    ) -> Option<Primitive> {
        let lookup = |name: &str| {
            locals
                .iter()
                .rev()
                .find_map(|scope| scope.get(name))
                .or_else(|| self.module.get(name))
                .copied()
        };
        match unwrap(callee) {
            Expression::Identifier(identifier) => match lookup(identifier.name.as_str())? {
                Decl::Import {
                    source,
                    imported: Some(imported),
                } if SOURCES.contains(&source) => primitive(imported),
                _ => None,
            },
            Expression::StaticMemberExpression(member) => {
                let Expression::Identifier(object) = unwrap(&member.object) else {
                    return None;
                };
                match lookup(object.name.as_str())? {
                    Decl::Namespace { source } if SOURCES.contains(&source) => {
                        primitive(member.property.name.as_str())
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// The module-level names whose value's type is its declaration's own, never an alias
/// ([`Summary::plain`]): function and class declarations, enums, and a `const` with no type
/// annotation initialized by a function, arrow or class expression or by a literal, template,
/// object, array, regular expression, JSX or an operator's result ([`plain_shape`]).
fn plain_names<'p>(program: &'p Program<'_>) -> FxHashSet<&'p str> {
    let mut names = FxHashSet::default();
    for statement in &program.body {
        match statement {
            Statement::ExportDeclaration(export) => {
                plain_declaration(&export.declaration, &mut names);
            }
            Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                    names.extend(function.id.as_ref().map(|id| id.name.as_str()));
                }
                ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                    names.extend(class.id.as_ref().map(|id| id.name.as_str()));
                }
                _ => {}
            },
            other => {
                if let Some(other) = other.as_declaration() {
                    plain_declaration(other, &mut names);
                }
            }
        }
    }
    names
}

fn plain_declaration<'p>(declaration: &'p Declaration<'_>, names: &mut FxHashSet<&'p str>) {
    match declaration {
        Declaration::VariableDeclaration(declaration)
            if declaration.kind == VariableDeclarationKind::Const =>
        {
            for declarator in &declaration.declarations {
                if let (BindingPattern::BindingIdentifier(id), None, Some(init)) = (
                    &declarator.id,
                    &declarator.type_annotation,
                    &declarator.init,
                ) && plain_shape(without_values(init))
                {
                    names.insert(id.name.as_str());
                }
            }
        }
        Declaration::FunctionDeclaration(function) => {
            names.extend(function.id.as_ref().map(|id| id.name.as_str()));
        }
        Declaration::ClassDeclaration(class) => {
            names.extend(class.id.as_ref().map(|id| id.name.as_str()));
        }
        Declaration::TSEnumDeclaration(declaration) => {
            names.insert(declaration.id.name.as_str());
        }
        _ => {}
    }
}

/// An initializer whose value is a function or a value of its own type: a function, arrow or
/// class expression, a literal, a template, an object, an array, a regular expression, JSX, an
/// operator's result.
fn plain_shape(expression: &Expression<'_>) -> bool {
    matches!(
        expression,
        Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::ClassExpression(_)
            | Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::ObjectExpression(_)
            | Expression::ArrayExpression(_)
            | Expression::JSXElement(_)
            | Expression::JSXFragment(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UpdateExpression(_)
    )
}

/// Through what keeps a value and its type: parentheses, `satisfies`, `!` (never an
/// assertion, which gives the value another type).
fn without_values<'p, 'a>(expression: &'p Expression<'a>) -> &'p Expression<'a> {
    match expression {
        Expression::ParenthesizedExpression(inner) => without_values(&inner.expression),
        Expression::TSSatisfiesExpression(inner) => without_values(&inner.expression),
        Expression::TSNonNullExpression(inner) => without_values(&inner.expression),
        other => other,
    }
}

fn strongest(a: Option<ExportKind>, b: Option<ExportKind>) -> Option<ExportKind> {
    match (a, b) {
        (Some(ExportKind::Store), _) | (_, Some(ExportKind::Store)) => Some(ExportKind::Store),
        (Some(kind), _) | (None, Some(kind)) => Some(kind),
        (None, None) => None,
    }
}

/// The module's exports in order, each name once, with each name's position: a name's earlier
/// export is found by its key, not by a scan of the list (a module of n exports costs O(n)).
#[derive(Default)]
struct Exports {
    list: Vec<Export>,
    index: FxHashMap<String, usize>,
}

impl Exports {
    fn push(&mut self, name: String, binding: Binding) {
        match self.index.get(&name) {
            // TypeScript allows a value and a type under one name: the value is what an
            // importer reads, so a type never replaces another binding of the name.
            Some(_) if binding == Binding::Local(ExportKind::Type) => {}
            Some(&at) => self.list[at].binding = binding,
            None => {
                self.index.insert(name.clone(), self.list.len());
                self.list.push(Export { name, binding });
            }
        }
    }
}

/// A component by name: capitalized (the refresh pass's rule), or an anonymous default export
/// that holds JSX.
fn component_named(name: Option<&str>, holds_jsx: impl FnOnce() -> bool) -> bool {
    match name {
        Some(name) => name.starts_with(|c: char| c.is_ascii_uppercase()),
        None => holds_jsx(),
    }
}

fn parameter_count(params: &FormalParameters<'_>) -> usize {
    params.items.len() + usize::from(params.rest.is_some())
}

fn has_use_server(directives: &[Directive<'_>]) -> bool {
    directives
        .iter()
        .any(|directive| directive.expression.value.as_str() == Some("use server"))
}

/// Through parentheses and TypeScript's expression wrappers.
fn unwrap<'p, 'a>(expression: &'p Expression<'a>) -> &'p Expression<'a> {
    match expression {
        Expression::ParenthesizedExpression(inner) => unwrap(&inner.expression),
        Expression::TSAsExpression(inner) => unwrap(&inner.expression),
        Expression::TSSatisfiesExpression(inner) => unwrap(&inner.expression),
        Expression::TSNonNullExpression(inner) => unwrap(&inner.expression),
        Expression::TSTypeAssertion(inner) => unwrap(&inner.expression),
        Expression::TSInstantiationExpression(inner) => unwrap(&inner.expression),
        other => other,
    }
}

/// The names a module-level statement declares.
fn declare_statement<'p, 'a>(statement: &'p Statement<'a>, scope: &mut Scope<'p, 'a>) {
    match statement {
        Statement::ImportDeclaration(import) => {
            if import.import_kind.is_type() {
                return;
            }
            let Some(source) = import.source.value.as_str() else {
                return;
            };
            for specifier in import.specifiers.iter().flatten() {
                match specifier {
                    ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                        if specifier.import_kind.is_type() {
                            continue;
                        }
                        let imported = specifier.imported.name();
                        scope.insert(
                            specifier.local.name.as_str(),
                            Decl::Import {
                                source,
                                imported: Some(imported.as_str()),
                            },
                        );
                    }
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier) => {
                        scope.insert(
                            specifier.local.name.as_str(),
                            Decl::Import {
                                source,
                                imported: None,
                            },
                        );
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier) => {
                        scope.insert(specifier.local.name.as_str(), Decl::Namespace { source });
                    }
                }
            }
        }
        Statement::ExportDeclaration(export) => declare(&export.declaration, scope),
        Statement::ExportDefaultDeclaration(export) => match &export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                if let Some(id) = &function.id {
                    insert_value(scope, id.name.as_str(), Decl::Function(function));
                }
            }
            ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                if let Some(id) = &class.id {
                    insert_value(scope, id.name.as_str(), Decl::Value);
                }
            }
            _ => {}
        },
        other => {
            if let Some(declaration) = other.as_declaration() {
                declare(declaration, scope);
            }
        }
    }
}

fn declare<'p, 'a>(declaration: &'p Declaration<'a>, scope: &mut Scope<'p, 'a>) {
    match declaration {
        Declaration::VariableDeclaration(declaration) => {
            for declarator in &declaration.declarations {
                declare_pattern(&declarator.id, declarator.init.as_ref(), None, scope);
            }
        }
        Declaration::FunctionDeclaration(function) => {
            if let Some(id) = &function.id {
                // An overload signature never replaces the implementation.
                if function.body.is_some()
                    || !matches!(scope.get(id.name.as_str()), Some(Decl::Function(_)))
                {
                    insert_value(scope, id.name.as_str(), Decl::Function(function));
                }
            }
        }
        Declaration::ClassDeclaration(class) => {
            if let Some(id) = &class.id {
                insert_value(scope, id.name.as_str(), Decl::Value);
            }
        }
        Declaration::TSEnumDeclaration(declaration) => {
            insert_value(scope, declaration.id.name.as_str(), Decl::Value);
        }
        Declaration::TSTypeAliasDeclaration(declaration) => {
            scope
                .entry(declaration.id.name.as_str())
                .or_insert(Decl::Type);
        }
        Declaration::TSInterfaceDeclaration(declaration) => {
            scope
                .entry(declaration.id.name.as_str())
                .or_insert(Decl::Type);
        }
        _ => {}
    }
}

/// A value binding replaces a type of the same name (TypeScript merges them; importers read
/// the value).
fn insert_value<'p, 'a>(scope: &mut Scope<'p, 'a>, name: &'p str, decl: Decl<'p, 'a>) {
    scope.insert(name, decl);
}

/// `index`: the position in the declarator's top-level array pattern, if that is where the
/// binding sits.
fn declare_pattern<'p, 'a>(
    pattern: &'p BindingPattern<'a>,
    init: Option<&'p Expression<'a>>,
    index: Option<usize>,
    scope: &mut Scope<'p, 'a>,
) {
    match pattern {
        BindingPattern::BindingIdentifier(id) => {
            let decl = match (init, index) {
                (Some(init), None) => Decl::Init(init),
                (Some(init), Some(index)) => Decl::Element(init, Some(index)),
                (None, _) => Decl::Opaque,
            };
            insert_value(scope, id.name.as_str(), decl);
        }
        BindingPattern::ArrayPattern(array) if index.is_none() => {
            for (position, element) in array.elements.iter().enumerate() {
                if let Some(element) = element {
                    declare_pattern(element, init, Some(position), scope);
                }
            }
            if let Some(rest) = &array.rest {
                declare_nested(&rest.argument, init, scope);
            }
        }
        other => declare_nested(other, init, scope),
    }
}

/// Every name in a pattern position the rules do not read: [`Decl::Element`] with no index.
fn declare_nested<'p, 'a>(
    pattern: &'p BindingPattern<'a>,
    init: Option<&'p Expression<'a>>,
    scope: &mut Scope<'p, 'a>,
) {
    let mut names = Vec::new();
    pattern_names(pattern, &mut names);
    for name in names {
        let decl = match init {
            Some(init) => Decl::Element(init, None),
            None => Decl::Opaque,
        };
        insert_value(scope, name, decl);
    }
}

fn pattern_names<'p>(pattern: &'p BindingPattern<'_>, names: &mut Vec<&'p str>) {
    match pattern {
        BindingPattern::BindingIdentifier(id) => names.push(id.name.as_str()),
        BindingPattern::ObjectPattern(object) => {
            for property in &object.properties {
                pattern_names(&property.value, names);
            }
            if let Some(rest) = &object.rest {
                pattern_names(&rest.argument, names);
            }
        }
        BindingPattern::ArrayPattern(array) => {
            for element in array.elements.iter().flatten() {
                pattern_names(element, names);
            }
            if let Some(rest) = &array.rest {
                pattern_names(&rest.argument, names);
            }
        }
        BindingPattern::AssignmentPattern(assignment) => pattern_names(&assignment.left, names),
    }
}

/// The value names an exported declaration declares (types included, as `Type`).
fn declaration_names<'p>(declaration: &'p Declaration<'_>, names: &mut Vec<&'p str>) {
    match declaration {
        Declaration::VariableDeclaration(declaration) => {
            for declarator in &declaration.declarations {
                pattern_names(&declarator.id, names);
            }
        }
        Declaration::FunctionDeclaration(function) => {
            names.extend(function.id.as_ref().map(|id| id.name.as_str()))
        }
        Declaration::ClassDeclaration(class) => {
            names.extend(class.id.as_ref().map(|id| id.name.as_str()))
        }
        Declaration::TSEnumDeclaration(declaration) => names.push(declaration.id.name.as_str()),
        Declaration::TSTypeAliasDeclaration(declaration) => {
            names.push(declaration.id.name.as_str())
        }
        Declaration::TSInterfaceDeclaration(declaration) => {
            names.push(declaration.id.name.as_str())
        }
        _ => {}
    }
}

/// A function body's `return` arguments and local declarations, nested functions excluded.
#[derive(Default)]
struct Body<'p, 'a> {
    returns: Vec<&'p Expression<'a>>,
    scope: Scope<'p, 'a>,
}

impl<'p, 'a> Body<'p, 'a> {
    fn visit_statement(&mut self, statement: &'p Statement<'a>) {
        match statement {
            Statement::ReturnStatement(statement) => {
                if let Some(argument) = &statement.argument {
                    self.returns.push(argument);
                }
            }
            Statement::VariableDeclaration(declaration) => {
                for declarator in &declaration.declarations {
                    declare_pattern(
                        &declarator.id,
                        declarator.init.as_ref(),
                        None,
                        &mut self.scope,
                    );
                }
            }
            Statement::FunctionDeclaration(function) => {
                if let Some(id) = &function.id {
                    self.scope
                        .insert(id.name.as_str(), Decl::Function(function));
                }
            }
            Statement::BlockStatement(block) => {
                for statement in &block.body {
                    self.visit_statement(statement);
                }
            }
            Statement::IfStatement(statement) => {
                self.visit_statement(&statement.consequent);
                if let Some(alternate) = &statement.alternate {
                    self.visit_statement(alternate);
                }
            }
            Statement::TryStatement(statement) => {
                for statement in &statement.block.body {
                    self.visit_statement(statement);
                }
                if let Some(handler) = &statement.handler {
                    for statement in &handler.body.body {
                        self.visit_statement(statement);
                    }
                }
                if let Some(finalizer) = &statement.finalizer {
                    for statement in &finalizer.body {
                        self.visit_statement(statement);
                    }
                }
            }
            Statement::SwitchStatement(statement) => {
                for case in &statement.cases {
                    for statement in &case.consequent {
                        self.visit_statement(statement);
                    }
                }
            }
            Statement::LabeledStatement(statement) => self.visit_statement(&statement.body),
            Statement::ForStatement(statement) => self.visit_statement(&statement.body),
            Statement::ForInStatement(statement) => self.visit_statement(&statement.body),
            Statement::ForOfStatement(statement) => self.visit_statement(&statement.body),
            Statement::WhileStatement(statement) => self.visit_statement(&statement.body),
            Statement::DoWhileStatement(statement) => self.visit_statement(&statement.body),
            _ => {}
        }
    }
}

/// Whether a function holds JSX anywhere (nested functions included: a component may return
/// it from a callback).
fn holds_jsx_function(function: &Function<'_>) -> bool {
    let mut find = FindJsx(false);
    find.visit_function(function, ScopeFlags::Function);
    find.0
}

fn holds_jsx_arrow(arrow: &ArrowFunctionExpression<'_>) -> bool {
    let mut find = FindJsx(false);
    find.visit_arrow_function_expression(arrow);
    find.0
}

struct FindJsx(bool);

impl<'a> Visit<'a> for FindJsx {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_element(&mut self, _: &JSXElement<'a>) {
        self.0 = true;
    }

    fn visit_jsx_fragment(&mut self, _: &JSXFragment<'a>) {
        self.0 = true;
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if !self.0 {
            walk::walk_expression(self, expression);
        }
    }
}

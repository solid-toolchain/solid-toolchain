//! Which builds load each module of the project (the build fact, `facts-gaps.md` F10): the
//! answer to `solid_check`'s `Ask::Loaded` gate, asked by the rules whose premise is the build a
//! module runs in where the project host does not know it otherwise
//! (`solid_semantic::host::Host::asks_loaded`: no `render.serverRender: false`, or a server
//! render): `solid/no-single-arg-create-effect` (the client build runs `solid-js`'s browser
//! entry, which throws) and `solid/no-module-scope-reactive-primitive` (a server build that
//! renders evaluates the module once for every request).
//!
//! # The answer
//!
//! For each module and build ([`Build::Client`], [`Build::Server`]): [`Answer::Yes`] when proven
//! that the build loads it, [`Answer::Unknown`] otherwise. "Not loaded" (a client-only or a
//! server-only module) is never answered: it needs every entry of the other build known and
//! every import edge of its closure resolved, and nothing read here proves an entry set
//! complete (a Vite plugin may add any module, a custom server any entry). No rule needs it:
//! each reports only where a build that throws, or leaks, is proven to load the module. So an
//! unresolved import (a dynamic `import()` of a template, a bare specifier to a workspace
//! package, an alias no host is proven to share) never adds a module: a module only such an
//! edge reaches is unknown, and its rules are silent.
//!
//! For the server build, yes also says the build renders on the server: its entry calls
//! `@solidjs/web`'s `renderToString` or `renderToStream` (Solid 2.0.4's server renderers),
//! `no-module-scope-reactive-primitive`'s premise.
//!
//! # Entries (the builds' roots, read from a Vite app's own configuration)
//!
//! A Vite app is a directory holding a `vite.config.*` the project holds and a `package.json`
//! with no `sideEffects` field other than `true` (a production bundle may drop a module whose
//! exports are unused). Its config is read as written, never run: its default export must be an
//! object literal, alone or as `defineConfig`'s one argument, and every property read on the
//! way an object literal with static keys and no spread. Anything else (a function config, a
//! variable, a spread, a computed key) proves no entry.
//!
//! - **The client build**: each `<script type="module" src="…">` of the app's `index.html`
//!   (outside comments) whose `src` names a project file, as Vite serves the page. Not when the
//!   config names `root` (the page may be another), an `appType` other than `spa`/`mpa`,
//!   `server.middlewareMode`, an `environments.client`, or client build inputs
//!   (`build.rollupOptions`/`rolldownOptions` with `input`, `build.ssr` unset).
//! - **The server build**: the SSR entries the config names, relative to the app's directory:
//!   `build.ssr: "<entry>"`; `build.ssr: true` with `build.rollupOptions.input` (or
//!   `rolldownOptions.input`) a string, an array of strings or an object of strings; and the
//!   same under `environments.ssr.build` (Vite 6 and later). An entry counts only when it calls
//!   `renderToString` or `renderToStream` imported from `@solidjs/web`: the build renders.
//!   Unknown when the config moves Solid's resolution on the server (`ssr.resolve`,
//!   `environments.ssr.resolve`), or names `root`. An SSR entry given only on the command line
//!   (`vite build --ssr <entry>`) or by a custom server (`ssrLoadModule`) is not read.
//!
//! Test files (`solid_semantic::host::test_module`) never ask (`Unbuilt::TestRunner`). The Vite
//! plugin needs none of this: its compiles know their environment (a `dom` compile is the
//! client build, an `ssr` compile the server build), and both rules run there.
//!
//! # Propagation
//!
//! From the entries, through every import a module keeps in every bundler: a static import or a
//! value re-export, or a literal dynamic `import()` (the target joins the same build), that
//!
//! - the module keeps ([`crate::store::FileChecks::live_imports`], [`crate::scan::live_imports`]:
//!   a binding used in a live value position, a side-effect import, a re-export; not an import
//!   TypeScript elides or tree-shaking drops);
//! - names its target under every host: a relative specifier that names exactly one file
//!   ([`crate::resolve::names_one_file`]), or an alias every host maps alike to exactly one file,
//!   the graph's target ([`crate::Resolver::alias_targets`], [`crate::resolve::one_file`]: an
//!   alias whose conditions pick different files for different builds is not followed);
//! - and is a project file outside `node_modules`.
//!
//! The client build does not enter a `"use server"` module (the server-function pass leaves the
//! client references to its functions, not its body).
//!
//! Proof obligations:
//!
//! - yes for a build only on a chain of such edges from one of its entries: each module on it
//!   is evaluated when the module before it is (a kept import, or a dynamic import that runs
//!   when its unit runs), with the target every host names;
//! - "client-only" or "server-only" is never claimed (above), so no unknown edge can make a
//!   claim wrong: it only leaves its target unknown.
//!
//! # Cost
//!
//! One walk of the graph per build per app (linear in the edges: each module expanded once per
//! build), the files' paths matched once to find the apps, one parse of each app's config and
//! SSR entries, and a few small reads on disk per app (its `package.json` and `index.html`).
//! Computed only when a rule asked (`crate::Project`'s `builds`), once per graph change.

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrayExpressionElement, Expression, ImportDeclarationSpecifier, ObjectExpression,
    ObjectPropertyKind, PropertyKey, Statement,
};
use oxc_ast_visit::Visit;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_check::types::Answer;
use solid_semantic::host::Build;
use solid_summary::Summary;

use crate::graph::{FileId, ModuleGraph, Target};
use crate::query::relative_specifier;
use crate::resolve::Resolver;
use crate::scan::ImportKind;

/// What the fact reads of one project file.
pub(crate) struct FileFacts<'f> {
    pub summary: Option<&'f Summary>,
    /// Parallel to the file's imports ([`crate::store::FileChecks::live_imports`]); empty: none
    /// is proven kept.
    pub live_imports: &'f [bool],
    /// The file's text, when the project holds it read already (a file loaded unread from the
    /// cache is not read for this: the disk's is read instead, through the resolver).
    pub text: Option<&'f str>,
}

/// Which builds are proven to load each module ([`Builds::answer`]).
#[derive(Debug, Default)]
pub struct Builds {
    client: FxHashSet<FileId>,
    server: FxHashSet<FileId>,
}

impl Builds {
    /// [`Answer::Yes`] when `build` is proven to load `file` (for the server build, one that
    /// renders on the server), [`Answer::Unknown`] otherwise (never no: see the module
    /// documentation).
    pub fn answer(&self, file: FileId, build: Build) -> Answer {
        let loaded = match build {
            Build::Client => &self.client,
            Build::Server => &self.server,
        };
        if loaded.contains(&file) {
            Answer::Yes
        } else {
            Answer::Unknown
        }
    }
}

/// One app's entries per build (the server's: those proven to render).
#[derive(Default)]
struct Entries {
    client: Vec<FileId>,
    server: Vec<FileId>,
}

/// The fact for the project: each app's entries ([`apps`]), then a walk per build.
pub(crate) fn compute<'f, R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: impl Fn(FileId) -> FileFacts<'f>,
) -> Builds {
    let mut builds = Builds::default();
    let mut walk = Walk {
        graph,
        facts: &facts,
        one_files: FxHashMap::default(),
    };
    for app in apps(graph, &facts) {
        walk.closure(&app.client, Build::Client, &mut builds.client);
        walk.closure(&app.server, Build::Server, &mut builds.server);
    }
    builds
}

/// The walk from a build's entries (see the module documentation, *Propagation*).
struct Walk<'w, R, F> {
    graph: &'w ModuleGraph<R>,
    facts: &'w F,
    /// [`crate::resolve::one_file`] per alias target, asked on disk once per computation.
    one_files: FxHashMap<String, Option<String>>,
}

impl<'f, R: Resolver, F: Fn(FileId) -> FileFacts<'f>> Walk<'_, R, F> {
    /// Adds to `loaded` every module `entries` reach for `build` (the client build does not
    /// enter a `"use server"` module).
    fn closure(&mut self, entries: &[FileId], build: Build, loaded: &mut FxHashSet<FileId>) {
        let mut stack: Vec<FileId> = entries.to_vec();
        let mut seen: FxHashSet<FileId> = FxHashSet::default();
        while let Some(file) = stack.pop() {
            solid_kernel::work::tick();
            if !seen.insert(file) {
                continue;
            }
            let Some(path) = self.graph.path(file) else {
                continue;
            };
            if path.split('/').any(|segment| segment == "node_modules") {
                continue;
            }
            let facts = (self.facts)(file);
            // The client holds a `"use server"` module's references, not its body.
            if build == Build::Client && facts.summary.is_some_and(Summary::server) {
                continue;
            }
            loaded.insert(file);
            let imports: Vec<_> = self.graph.imports(file).collect();
            // The liveness is the scan of the same text, so the lists match; else none is kept.
            if facts.live_imports.len() != imports.len() {
                continue;
            }
            for ((record, target), &live) in imports.into_iter().zip(facts.live_imports) {
                solid_kernel::work::tick();
                let Target::File(next) = target else {
                    continue;
                };
                if !live
                    || !matches!(
                        record.kind,
                        ImportKind::Import | ImportKind::ReExport | ImportKind::Dynamic
                    )
                    || seen.contains(&next)
                {
                    continue;
                }
                if self.names(path, &record.specifier, next) {
                    stack.push(next);
                }
            }
        }
    }

    /// Whether `specifier`, written in the file at `importer`, names the project file `target`
    /// under every host (see the module documentation).
    fn names(&mut self, importer: &str, specifier: &str, target: FileId) -> bool {
        let graph = self.graph;
        let Some(target) = graph.path(target) else {
            return false;
        };
        let exists = |path: &str| {
            solid_kernel::work::tick();
            graph.file(path).is_some() || graph.resolver().exists_beyond_project(path)
        };
        if relative_specifier(specifier) {
            return crate::resolve::names_one_file(importer, specifier, target, exists);
        }
        let Some(targets) = graph.resolver().alias_targets(importer, specifier) else {
            return false;
        };
        let mut files: Vec<String> = Vec::new();
        for alias in targets {
            let found = self
                .one_files
                .entry(alias.clone())
                .or_insert_with(|| crate::resolve::one_file(&alias, exists))
                .clone();
            match found {
                Some(found) if !files.contains(&found) => files.push(found),
                Some(_) => {}
                None => return false,
            }
        }
        files.len() == 1 && files[0] == target
    }
}

/// The Vite apps the project's configuration proves, with their entries (see the module
/// documentation, *Entries*).
fn apps<'f, R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: &impl Fn(FileId) -> FileFacts<'f>,
) -> Vec<Entries> {
    let mut vites: Vec<(String, FileId)> = Vec::new();
    for file in graph.files() {
        solid_kernel::work::tick();
        let Some(path) = graph.path(file) else {
            continue;
        };
        let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
        if name.starts_with("vite.config.") {
            vites.push((directory.to_owned(), file));
        }
    }
    vites.sort_unstable();
    vites
        .iter()
        .filter_map(|(directory, config)| vite_app(graph, facts, directory, *config))
        .collect()
}

/// The project's text of the file at `path`, else the disk's.
fn read<'f, R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: &impl Fn(FileId) -> FileFacts<'f>,
    path: &str,
) -> Option<std::borrow::Cow<'f, str>> {
    if let Some(file) = graph.file(path)
        && let Some(text) = facts(file).text
    {
        return Some(std::borrow::Cow::Borrowed(text));
    }
    graph
        .resolver()
        .read_beyond_project(path)
        .map(std::borrow::Cow::Owned)
}

/// The app's `package.json`, when it can be read and has no `sideEffects` field other than
/// `true` (a production bundle may drop a module of a package that declares it).
fn manifest<'f, R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: &impl Fn(FileId) -> FileFacts<'f>,
    root: &str,
) -> Option<serde_json::Value> {
    let text = read(graph, facts, &format!("{root}/package.json"))?;
    let manifest: serde_json::Value = serde_json::from_str(&text).ok()?;
    match manifest.get("sideEffects") {
        None | Some(serde_json::Value::Bool(true)) => Some(manifest),
        Some(_) => None,
    }
}

/// A Vite app at `directory`, configured by `config` (see the module documentation,
/// *Entries*).
fn vite_app<'f, R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: &impl Fn(FileId) -> FileFacts<'f>,
    directory: &str,
    config: FileId,
) -> Option<Entries> {
    let path = graph.path(config)?;
    let text = read(graph, facts, path)?;
    manifest(graph, facts, directory)?;
    let read = vite_config(path, &text)?;
    let in_app = |source: &str| {
        let mut path = String::new();
        crate::resolve::normalize_into(&mut path, &[directory, source.trim_start_matches('/')]);
        graph.file(&path)
    };
    let mut entries = Entries::default();
    if read.page {
        let html = read_html(graph, facts, directory);
        for source in html.as_deref().map(module_scripts).unwrap_or_default() {
            // A URL path from the page's directory (Vite's root); no other origin.
            if source.contains("://") || source.starts_with("//") {
                continue;
            }
            if let Some(file) = in_app(source.split(['?', '#']).next().unwrap_or("")) {
                entries.client.push(file);
            }
        }
    }
    for source in read.ssr.iter().flatten() {
        if let Some(file) = in_app(source)
            && graph
                .path(file)
                .and_then(|path| Some((path, read_text(graph, facts, path)?)))
                .is_some_and(|(path, text)| renders(path, &text))
        {
            entries.server.push(file);
        }
    }
    (!entries.client.is_empty() || !entries.server.is_empty()).then_some(entries)
}

/// The app's `index.html`.
fn read_html<'f, R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: &impl Fn(FileId) -> FileFacts<'f>,
    directory: &str,
) -> Option<std::borrow::Cow<'f, str>> {
    read(graph, facts, &format!("{directory}/index.html"))
}

/// [`read`], for a path the caller holds.
fn read_text<'f, R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: &impl Fn(FileId) -> FileFacts<'f>,
    path: &str,
) -> Option<std::borrow::Cow<'f, str>> {
    read(graph, facts, path)
}

/// What a Vite config proves ([`vite_config`]).
#[derive(Debug, Default, PartialEq, Eq)]
struct ViteConfig {
    /// The app's `index.html` is the page Vite serves the client build from.
    page: bool,
    /// The SSR entries it names, as written; `None`: not proven (a form not read).
    ssr: Option<Vec<String>>,
}

/// A property of an object literal, as written.
enum Property<'b, 'a> {
    Absent,
    Value(&'b Expression<'a>),
    /// A spread, a computed key, a method or an accessor: anything may be there.
    Unknown,
}

/// A property key's static name: `Ok(None)` for a numeric, big-integer or private key, `Err(())`
/// for a computed one.
fn key_name<'a>(key: &PropertyKey<'a>) -> Result<Option<&'a str>, ()> {
    match key {
        PropertyKey::StaticIdentifier(key) => Ok(Some(key.name.as_str())),
        PropertyKey::StaticStringLiteral(key) => key.value.as_str().map(Some).ok_or(()),
        PropertyKey::StaticNumericLiteral(_)
        | PropertyKey::StaticBigIntLiteral(_)
        | PropertyKey::PrivateIdentifier(_) => Ok(None),
        _ => Err(()),
    }
}

/// The value of the static key `name` in `object` (the last one written; [`Property::Unknown`]
/// when the object has a spread, a computed key, or `name` as a method or an accessor).
fn property<'b, 'a>(object: &'b ObjectExpression<'a>, name: &str) -> Property<'b, 'a> {
    let mut found = Property::Absent;
    for item in &object.properties {
        solid_kernel::work::tick();
        match item {
            ObjectPropertyKind::SpreadProperty(_) => return Property::Unknown,
            ObjectPropertyKind::MethodProperty(method) => match key_name(&method.key) {
                Ok(Some(key)) if key != name => {}
                Ok(None) => {}
                _ => return Property::Unknown,
            },
            ObjectPropertyKind::ObjectProperty(item) => match key_name(&item.key) {
                Ok(Some(key)) if key == name => found = Property::Value(&item.value),
                Ok(_) => {}
                Err(()) => return Property::Unknown,
            },
        }
    }
    found
}

/// [`property`]'s value as an object literal: `Ok(None)` when absent, `Err(())` when not an
/// object literal (or unknown).
fn object<'b, 'a>(
    object: &'b ObjectExpression<'a>,
    name: &str,
) -> Result<Option<&'b ObjectExpression<'a>>, ()> {
    match property(object, name) {
        Property::Absent => Ok(None),
        Property::Value(Expression::ObjectExpression(value)) => Ok(Some(value)),
        _ => Err(()),
    }
}

/// A string literal's value.
fn string<'a>(expression: &Expression<'a>) -> Option<&'a str> {
    match expression {
        Expression::StringLiteral(literal) => literal.value.as_str(),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => template
            .quasis
            .first()
            .and_then(|quasi| quasi.value.cooked.as_ref())
            .and_then(|cooked| cooked.as_str()),
        _ => None,
    }
}

/// A build `input` as written: a string, an array of strings, an object of strings.
fn inputs(input: &Expression<'_>) -> Option<Vec<String>> {
    match input {
        Expression::ArrayExpression(array) => array
            .elements
            .iter()
            .map(|element| match element {
                ArrayExpressionElement::SpreadElement(_) | ArrayExpressionElement::Elision(_) => {
                    None
                }
                element => string(element.to_expression()).map(str::to_owned),
            })
            .collect(),
        Expression::ObjectExpression(object) => object
            .properties
            .iter()
            .map(|item| match item {
                ObjectPropertyKind::ObjectProperty(item) if key_name(&item.key).is_ok() => {
                    string(&item.value).map(str::to_owned)
                }
                _ => None,
            })
            .collect(),
        input => string(input).map(|input| vec![input.to_owned()]),
    }
}

/// The SSR entries a `build` object names: `ssr: "<entry>"`, or `ssr: true` with a literal
/// `rollupOptions.input`/`rolldownOptions.input`. `Ok(empty)` when it names none (no `ssr`);
/// `Err(())` when not read.
fn ssr_inputs(build: &ObjectExpression<'_>) -> Result<Vec<String>, ()> {
    match property(build, "ssr") {
        Property::Absent => Ok(Vec::new()),
        Property::Value(Expression::BooleanLiteral(flag)) if !flag.value => Ok(Vec::new()),
        Property::Value(Expression::BooleanLiteral(_)) => {
            let mut found = Vec::new();
            for options in ["rollupOptions", "rolldownOptions"] {
                if let Some(options) = object(build, options)?
                    && let Property::Value(input) = property(options, "input")
                {
                    found.extend(inputs(input).ok_or(())?);
                } else if let Some(options) = object(build, options)?
                    && matches!(property(options, "input"), Property::Unknown)
                {
                    return Err(());
                }
            }
            Ok(found)
        }
        Property::Value(entry) => string(entry).map(|entry| vec![entry.to_owned()]).ok_or(()),
        Property::Unknown => Err(()),
    }
}

/// What the Vite config at `path` (`text`) proves of its app's entries, read as written (see the
/// module documentation, *Entries*); `None` when its default export is no object literal.
fn vite_config(path: &str, text: &str) -> Option<ViteConfig> {
    let allocator = Allocator::default();
    let source_type = solid_syntax::source_type(path).ok()?;
    let module = solid_syntax::parse_source(&allocator, text, source_type).ok()?;
    let config = module.program.body.iter().find_map(|statement| {
        let Statement::ExportDefaultDeclaration(export) = statement else {
            return None;
        };
        let expression = export.declaration.as_expression()?.without_parentheses();
        match expression {
            Expression::ObjectExpression(config) => Some(&**config),
            Expression::CallExpression(call)
                if matches!(&call.callee, Expression::Identifier(callee) if callee.name == "defineConfig") =>
            {
                match call.arguments.as_slice() {
                    [argument] => match argument.as_expression()?.without_parentheses() {
                        Expression::ObjectExpression(config) => Some(&**config),
                        _ => None,
                    },
                    _ => None,
                }
            }
            _ => None,
        }
    })?;
    let mut read = ViteConfig::default();
    let root = property(config, "root");
    if !matches!(root, Property::Absent) {
        return Some(read);
    }
    let build = object(config, "build");
    let environments = object(config, "environments");
    // The page: Vite's own, with no other client inputs.
    let app_type = match property(config, "appType") {
        Property::Absent => true,
        Property::Value(kind) => matches!(string(kind), Some("spa" | "mpa")),
        Property::Unknown => false,
    };
    let middleware = match object(config, "server") {
        Ok(None) => false,
        Ok(Some(server)) => !matches!(property(server, "middlewareMode"), Property::Absent),
        Err(()) => true,
    };
    let client_inputs = match build {
        Ok(None) => false,
        Ok(Some(build)) => {
            matches!(property(build, "ssr"), Property::Absent)
                && ["rollupOptions", "rolldownOptions"].iter().any(|options| {
                    match object(build, options) {
                        Ok(None) => false,
                        Ok(Some(options)) => {
                            !matches!(property(options, "input"), Property::Absent)
                        }
                        Err(()) => true,
                    }
                })
        }
        Err(()) => true,
    };
    let client_environment = match environments {
        Ok(None) => false,
        Ok(Some(environments)) => !matches!(property(environments, "client"), Property::Absent),
        Err(()) => true,
    };
    read.page = app_type && !middleware && !client_inputs && !client_environment;
    // The SSR entries, under Solid's own resolution on the server.
    read.ssr = (|| {
        let resolved = |holder: &ObjectExpression<'_>| match object(holder, "ssr") {
            Ok(None) => Ok(()),
            Ok(Some(ssr)) => match property(ssr, "resolve") {
                Property::Absent => Ok(()),
                _ => Err(()),
            },
            Err(()) => Err(()),
        };
        resolved(config)?;
        let mut found = match build? {
            Some(build) => ssr_inputs(build)?,
            None => Vec::new(),
        };
        if let Some(environments) = environments?
            && let Some(ssr) = object(environments, "ssr")?
        {
            if !matches!(property(ssr, "resolve"), Property::Absent) {
                return Err(());
            }
            if let Some(build) = object(ssr, "build")? {
                match ssr_inputs(build)? {
                    entries if !entries.is_empty() => found.extend(entries),
                    _ => {
                        for options in ["rollupOptions", "rolldownOptions"] {
                            if let Some(options) = object(build, options)? {
                                match property(options, "input") {
                                    Property::Absent => {}
                                    Property::Value(input) => {
                                        found.extend(inputs(input).ok_or(())?)
                                    }
                                    Property::Unknown => return Err(()),
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok::<_, ()>(found)
    })()
    .ok();
    Some(read)
}

/// Whether the module at `path` (`text`) renders with Solid 2.0.4's server renderers: it imports
/// `renderToString` or `renderToStream` from `@solidjs/web` and calls the binding.
fn renders(path: &str, text: &str) -> bool {
    let allocator = Allocator::default();
    let Ok(source_type) = solid_syntax::source_type(path) else {
        return false;
    };
    let Ok(module) = solid_syntax::parse_source(&allocator, text, source_type) else {
        return false;
    };
    let mut locals: Vec<&str> = Vec::new();
    for statement in &module.program.body {
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        if import.import_kind.is_type() || import.source.value.as_str() != Some("@solidjs/web") {
            continue;
        }
        for specifier in import.specifiers.iter().flatten() {
            if let ImportDeclarationSpecifier::ImportSpecifier(named) = specifier
                && !named.import_kind.is_type()
                && matches!(
                    named.imported.name().as_str(),
                    "renderToString" | "renderToStream"
                )
            {
                locals.push(named.local.name.as_str());
            }
        }
    }
    if locals.is_empty() {
        return false;
    }
    let mut calls = Calls {
        locals: &locals,
        found: false,
    };
    calls.visit_program(&module.program);
    calls.found
}

/// [`renders`]' walk: a call of one of `locals` by name.
struct Calls<'l> {
    locals: &'l [&'l str],
    found: bool,
}

impl<'a> Visit<'a> for Calls<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
        if let Expression::Identifier(callee) = call.callee.without_parentheses()
            && self.locals.contains(&callee.name.as_str())
        {
            self.found = true;
        }
        oxc_ast_visit::walk::walk_call_expression(self, call);
    }
}

/// The `src` of each `<script type="module" src="…">` of an HTML page, outside comments.
fn module_scripts(html: &str) -> Vec<&str> {
    let mut sources = Vec::new();
    let mut rest = html;
    loop {
        solid_kernel::work::tick();
        let comment = rest.find("<!--");
        let script = find_ascii_case(rest, "<script");
        match (comment, script) {
            (Some(comment), Some(script)) if comment < script => {
                let Some(end) = rest[comment..].find("-->") else {
                    break;
                };
                rest = &rest[comment + end + 3..];
            }
            (_, Some(script)) => {
                let tag = &rest[script + "<script".len()..];
                let Some(end) = tag.find('>') else {
                    break;
                };
                let attributes = &tag[..end];
                if attribute(attributes, "type").is_some_and(|kind| kind == "module")
                    && let Some(source) = attribute(attributes, "src")
                {
                    sources.push(source);
                }
                rest = &tag[end..];
            }
            (_, None) => break,
        }
    }
    sources
}

/// The byte offset of `needle` (ASCII, lowercase) in `haystack`, matched ignoring ASCII case.
fn find_ascii_case(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

/// The quoted value of the attribute `name` in a tag's attribute text (`type="module"`), when it
/// is written once with quotes; `None` otherwise.
fn attribute<'h>(attributes: &'h str, name: &str) -> Option<&'h str> {
    let mut found = None;
    let bytes = attributes.as_bytes();
    let mut at = 0;
    while let Some(offset) = find_ascii_case(&attributes[at..], name) {
        let start = at + offset;
        at = start + name.len();
        // A whole attribute name: preceded by whitespace.
        if start == 0 || !bytes[start - 1].is_ascii_whitespace() {
            continue;
        }
        let after = attributes[at..].trim_start();
        let Some(value) = after.strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let quote = value.chars().next()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        let end = value[1..].find(quote)?;
        if found.is_some() {
            return None;
        }
        found = Some(&value[1..1 + end]);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_module_scripts() {
        let html = r#"<!doctype html><html><head>
            <!-- <script type="module" src="/src/old.tsx"></script> -->
            <SCRIPT TYPE="module" SRC="/src/index.tsx"></SCRIPT>
            <script src="/src/classic.js"></script>
            <script type="module">import "./inline.js"</script>
            <script type='module' src='./src/other.ts?v=1'></script>
        </head></html>"#;
        assert_eq!(
            module_scripts(html),
            vec!["/src/index.tsx", "./src/other.ts?v=1"]
        );
    }

    fn config(text: &str) -> Option<ViteConfig> {
        vite_config("/app/vite.config.ts", text)
    }

    fn entries(list: &[&str]) -> Option<Vec<String>> {
        Some(list.iter().map(|entry| (*entry).to_owned()).collect())
    }

    #[test]
    fn reads_a_vite_config_as_written() {
        let spa = config("export default defineConfig({ plugins: [solid()] });").unwrap();
        assert_eq!(
            spa,
            ViteConfig {
                page: true,
                ssr: entries(&[])
            }
        );
        assert_eq!(
            config("export default { build: { ssr: 'src/entry-server.tsx' } };").unwrap(),
            ViteConfig {
                page: true,
                ssr: entries(&["src/entry-server.tsx"])
            }
        );
        assert_eq!(
            config("export default defineConfig({ build: { ssr: true, rollupOptions: { input: { server: './src/server.ts' } } } });").unwrap(),
            ViteConfig { page: true, ssr: entries(&["./src/server.ts"]) }
        );
        assert_eq!(
            config("export default defineConfig({ environments: { ssr: { build: { rollupOptions: { input: ['src/a.tsx', 'src/b.tsx'] } } } } });").unwrap(),
            ViteConfig { page: true, ssr: entries(&["src/a.tsx", "src/b.tsx"]) }
        );
        // Not read: a function config, a spread, an input built elsewhere, Solid's server
        // resolution moved.
        assert_eq!(
            config("export default defineConfig(({ command }) => ({}));"),
            None
        );
        assert_eq!(config("const c = {}; export default c;"), None);
        assert_eq!(
            config("export default { ...base, build: { ssr: 'x.ts' } };")
                .unwrap()
                .ssr,
            None
        );
        assert_eq!(
            config("export default { build: { ssr: true, rollupOptions: { input } } };")
                .unwrap()
                .ssr,
            None
        );
        assert_eq!(
            config("export default { build: { ssr: 'x.ts' }, ssr: { resolve: { conditions: ['browser'] } } };").unwrap().ssr,
            None
        );
        // The page: not when the config may serve or build another.
        for text in [
            "export default { root: 'web' };",
            "export default { appType: 'custom' };",
            "export default { server: { middlewareMode: true } };",
            "export default { build: { rollupOptions: { input: 'other.html' } } };",
            "export default { environments: { client: {} } };",
        ] {
            assert!(!config(text).unwrap().page, "{text}");
        }
    }

    #[test]
    fn renders_with_solid_2_s_server_renderers() {
        let path = "/app/src/entry-server.tsx";
        assert!(renders(
            path,
            "import { renderToString } from '@solidjs/web';\nexport function render() { return renderToString(() => <App />); }"
        ));
        assert!(renders(
            path,
            "import { renderToStream as stream } from '@solidjs/web';\nexport const render = (req) => stream(() => <App />);"
        ));
        // Not called, another package (Solid 1's `solid-js/web`), a type import.
        assert!(!renders(
            path,
            "import { renderToString } from '@solidjs/web';\nexport { renderToString };"
        ));
        assert!(!renders(
            path,
            "import { renderToString } from 'solid-js/web';\nrenderToString(() => 1);"
        ));
        assert!(!renders(
            path,
            "import type { renderToString } from '@solidjs/web';\nrenderToString(() => 1);"
        ));
    }
}

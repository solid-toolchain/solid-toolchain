//! The runtime link fact (`solid_project::Resolver::runtime_export`): whether a named import
//! links when the module runs, read from the installed packages themselves.
//!
//! The graph's edges are resolved for analysis: one condition set (`solid` first), TypeScript's
//! `paths` and `.js` → `.ts` mapping, workspace packages read as their sources. Node, Vite and a
//! server build each load a file by their own rules, so an answer read through the graph can be
//! about a file none of them loads (sol-pr34 1). This module answers for **every** file a
//! loader can pick instead, and only where they all agree:
//!
//! - **Every installed copy.** A bare specifier is looked up in the `node_modules` of every
//!   ancestor of the importer (its path as written and its real path) and in every other
//!   `node_modules` directory of the workspace (`crate::programs::Programs::modules`, the
//!   search's own walk): Node takes the nearest; a bundler resolves from its own root when it
//!   dedupes the package (Vite's `resolve.dedupe`), and that root may be any directory of the
//!   workspace, a sibling app's with its own copy (sol-pr32 2); a workspace package linked into
//!   an app is resolved from the link when links are preserved. All of them are answered, and
//!   copies that disagree are [`RuntimeUnknown::Conditions`]. What no file of the workspace
//!   holds (a bundler's alias the host did not forward) is the host's to say
//!   (`CheckCx::solid_host`).
//! - **Every condition set.** A package's `exports` entry is expanded to every file some set of
//!   conditions selects ([`leaves`]): `browser`, `node`, `worker`, `development`, a custom one.
//!   `types` (no loader sets it) and `require` (an `import` never matches it) are left out.
//! - **No rule only some loaders have.** A package without `exports` (`main`, `module` and
//!   `browser` differ by tool), an `exports` pattern or array, a `browser` field object, an
//!   `#imports` map, a relative specifier that is not a file as written, a package outside
//!   `node_modules` (a workspace's sources), a module that is not provably an ES module (its
//!   names would come by CommonJS interop, sol-pr34 2): each is [`RuntimeExport::Unknown`]
//!   with its reason.
//!
//! A name is then exported or missing only when every file agrees; a module that cannot be
//! read behind an `export *` makes the name unknown, whatever the other stars provide.
//!
//! Cost: each module is read and summarized once (`solid_summary`, D8), each (module,
//! specifier) is resolved once and each (module, name) is answered once, over an explicit stack
//! (no recursion: a chain of any depth). A query costs the modules and re-exports it reaches
//! for the first time (sol-pr34 3: the graph's query walked a shared `export *` once per path
//! to it). [`Linker::work`] counts the steps, for the scaling test.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustc_hash::FxHashMap;
use solid_project::{
    Binding, ExportKind, Imported, RuntimeExport, RuntimeModule, RuntimeUnknown, Summary,
};

use crate::resolver::in_node_modules;

/// The modules a specifier can load (by index), or why that is not known.
type Targets = Result<Arc<[u32]>, RuntimeUnknown>;

/// A `package.json`, as far as a loader reads it.
struct Manifest {
    name: Option<String>,
    /// `"type": "module"`.
    module: bool,
    /// A `browser` field object: a browser build may replace files and packages.
    browser_map: bool,
    exports: Option<serde_json::Value>,
}

/// A package's module: its summary, or why it has none.
struct Module {
    /// Its real path.
    path: PathBuf,
    summary: Result<Summary, RuntimeUnknown>,
    /// The `package.json` of its package (the nearest above it).
    scope: Option<Arc<Manifest>>,
    /// What each specifier it forwards from can load, resolved once.
    targets: FxHashMap<String, Targets>,
}

/// One (module, name) question, or a group of them that must agree.
enum Node {
    /// Not looked at yet.
    Fresh {
        module: u32,
        name: Box<str>,
    },
    /// It rests on its children: `started` once it is on the stack, being answered.
    Open {
        join: Join,
        children: Vec<u32>,
        next: usize,
        started: bool,
    },
    Done(RuntimeExport),
}

#[derive(Clone, Copy)]
enum Join {
    /// The files one specifier can load: all export the name, or none.
    Agree,
    /// The `export *` of one module: at most one provides the name.
    Stars,
}

/// The memo of the runtime link fact: everything read from `node_modules`, until the resolver's
/// caches are dropped (`NodeResolver::clear`).
#[derive(Default)]
pub(crate) struct Linker {
    /// Per directory: its own `package.json`.
    manifests: FxHashMap<PathBuf, Option<Arc<Manifest>>>,
    modules: Vec<Module>,
    by_path: FxHashMap<PathBuf, u32>,
    nodes: Vec<Node>,
    by_name: FxHashMap<(u32, Box<str>), u32>,
    /// Per (importer's directory, specifier): what a project file's import can load.
    entries: FxHashMap<(PathBuf, String), Targets>,
    /// Per (importer's directory, specifier): whether it loads a module at all ([`Linker::loads`]).
    loaded: FxHashMap<(PathBuf, String), RuntimeModule>,
    /// Every `node_modules` directory of the workspace (the caller's, [`Linker::within`]).
    workspace: Arc<[PathBuf]>,
    /// Per package name: its copies in [`Linker::workspace`], by real path, looked up once.
    copies: FxHashMap<String, Arc<[PathBuf]>>,
    work: u64,
}

impl Linker {
    /// Whether `import { name } from "specifier"` written in the project file at `importer`
    /// links (the module documentation).
    pub(crate) fn export(
        &mut self,
        importer: &Path,
        specifier: &str,
        name: &str,
        workspace: &Arc<[PathBuf]>,
    ) -> RuntimeExport {
        self.within(workspace);
        let Some(directory) = importer.parent() else {
            return RuntimeExport::Unknown(RuntimeUnknown::Specifier);
        };
        let key = (directory.to_owned(), specifier.to_owned());
        let targets = match self.entries.get(&key) {
            Some(targets) => targets.clone(),
            None => {
                let targets = self.entry(directory, specifier);
                self.entries.insert(key, targets.clone());
                targets
            }
        };
        let modules = match targets {
            Ok(modules) => modules,
            Err(reason) => return RuntimeExport::Unknown(reason),
        };
        let mut answers = Vec::with_capacity(modules.len());
        for &module in modules.iter() {
            let node = self.node(module, name);
            answers.push(self.answer(node));
        }
        agree(answers.into_iter())
    }

    /// Answers from here on are for a workspace whose `node_modules` directories are
    /// `workspace`: what was answered for another list of them is dropped (the modules read
    /// stay: a file's summary does not depend on who can reach it).
    fn within(&mut self, workspace: &Arc<[PathBuf]>) {
        if Arc::ptr_eq(&self.workspace, workspace) || self.workspace == *workspace {
            return;
        }
        self.workspace = Arc::clone(workspace);
        self.copies.clear();
        self.entries.clear();
        self.loaded.clear();
        for module in &mut self.modules {
            module.targets.clear();
        }
        // The questions rest on the targets: asked again.
        self.nodes.clear();
        self.by_name.clear();
    }

    /// The copies of `package` the workspace's `node_modules` directories hold, by real path
    /// (one lookup per directory, once per package).
    fn copies(&mut self, package: &str) -> Arc<[PathBuf]> {
        if let Some(found) = self.copies.get(package) {
            return Arc::clone(found);
        }
        self.work += self.workspace.len() as u64;
        let mut found: Vec<PathBuf> = Vec::new();
        for modules in self.workspace.iter() {
            if let Ok(real) = std::fs::canonicalize(modules.join(package))
                && real.is_dir()
                && !found.contains(&real)
            {
                found.push(real);
            }
        }
        let found: Arc<[PathBuf]> = found.into();
        self.copies.insert(package.to_owned(), Arc::clone(&found));
        found
    }

    /// How many steps the answers took so far (a module read, a specifier resolved, a question
    /// opened, a child read): what must grow linearly with the graph.
    pub(crate) fn work(&self) -> u64 {
        self.work
    }

    /// What `specifier` in a project file of `directory` can load: a package's entry only (a
    /// relative import names a project file, which a build transforms).
    fn entry(&mut self, directory: &Path, specifier: &str) -> Targets {
        let scope = self.scope(directory);
        if scope.as_ref().is_some_and(|scope| scope.browser_map) {
            return Err(RuntimeUnknown::BrowserField);
        }
        let mut directories = vec![directory.to_owned()];
        if let Ok(real) = std::fs::canonicalize(directory)
            && real != directory
        {
            directories.push(real);
        }
        self.package(&directories, scope.as_deref(), specifier)
    }

    /// The modules a bare `specifier` can load from `directories` (each with its ancestors).
    fn package(
        &mut self,
        directories: &[PathBuf],
        scope: Option<&Manifest>,
        specifier: &str,
    ) -> Targets {
        let (installs, subpath) = self.installs(directories, scope, specifier)?;
        let mut modules: Vec<u32> = Vec::new();
        for (install, manifest) in installs {
            let exports = manifest.exports.as_ref().ok_or(RuntimeUnknown::Manifest)?;
            let entry = entry_of(exports, &subpath)?.ok_or(RuntimeUnknown::Manifest)?;
            for module in self.leaf_modules(&install, entry)? {
                if !modules.contains(&module) {
                    modules.push(module);
                }
            }
        }
        Ok(modules.into())
    }

    /// Every installed copy of the package a bare `specifier` names that `directories` (each
    /// with its ancestors) can reach or that the workspace holds elsewhere
    /// ([`Linker::copies`]), by real path, with its manifest, and the subpath (`.`, `./web`).
    /// An error when none is, or one cannot be read alike by every loader.
    #[allow(clippy::type_complexity)]
    fn installs(
        &mut self,
        directories: &[PathBuf],
        scope: Option<&Manifest>,
        specifier: &str,
    ) -> Result<(Vec<(PathBuf, Arc<Manifest>)>, String), RuntimeUnknown> {
        self.work += 1;
        let (package, subpath) = package_name(specifier).ok_or(RuntimeUnknown::Specifier)?;
        // A package importing its own name is answered from its own `exports` by Node, from
        // `node_modules` by others.
        if scope.is_some_and(|scope| scope.name.as_deref() == Some(package)) {
            return Err(RuntimeUnknown::Specifier);
        }
        // Every installed copy an ancestor's `node_modules` holds, by real path.
        let mut installs: Vec<PathBuf> = Vec::new();
        for directory in directories {
            for ancestor in directory.ancestors() {
                if ancestor
                    .file_name()
                    .is_some_and(|name| name == "node_modules")
                {
                    continue;
                }
                let candidate = ancestor.join("node_modules").join(package);
                if let Ok(real) = std::fs::canonicalize(&candidate)
                    && real.is_dir()
                    && !installs.contains(&real)
                {
                    installs.push(real);
                }
            }
        }
        // And every other copy the workspace holds: a build may resolve from another root.
        for copy in self.copies(package).iter() {
            if !installs.contains(copy) {
                installs.push(copy.clone());
            }
        }
        if installs.is_empty() {
            return Err(RuntimeUnknown::NotInstalled);
        }
        let mut found = Vec::with_capacity(installs.len());
        for install in installs {
            if !in_node_modules(&install.to_string_lossy()) {
                return Err(RuntimeUnknown::WorkspacePackage);
            }
            let manifest = self.manifest(&install).ok_or(RuntimeUnknown::Manifest)?;
            if manifest.browser_map {
                return Err(RuntimeUnknown::BrowserField);
            }
            found.push((install, manifest));
        }
        Ok((found, subpath))
    }

    /// The modules every condition set of the `exports` target `entry` of the package at
    /// `install` selects (each must exist as written).
    fn leaf_modules(
        &mut self,
        install: &Path,
        entry: &serde_json::Value,
    ) -> Result<Vec<u32>, RuntimeUnknown> {
        let mut files = Vec::new();
        let total = leaves(entry, &mut files)?;
        if !total || files.is_empty() {
            return Err(RuntimeUnknown::Manifest);
        }
        let mut modules = Vec::with_capacity(files.len());
        for file in files {
            let path = leaf_path(install, file).ok_or(RuntimeUnknown::Manifest)?;
            modules.push(self.module(&path)?);
        }
        Ok(modules)
    }

    /// Whether `import … from "specifier"` written in the project file at `importer` loads a
    /// module ([`RuntimeModule`]): every installed copy's `exports` decides the subpath alike
    /// (each selects existing files under every condition set, or each names no such subpath
    /// and has no pattern that could match it). A relative specifier names a project file,
    /// which a build transforms: unknown.
    pub(crate) fn loads(
        &mut self,
        importer: &Path,
        specifier: &str,
        workspace: &Arc<[PathBuf]>,
    ) -> RuntimeModule {
        self.within(workspace);
        let Some(directory) = importer.parent() else {
            return RuntimeModule::Unknown(RuntimeUnknown::Specifier);
        };
        let key = (directory.to_owned(), specifier.to_owned());
        if let Some(&found) = self.loaded.get(&key) {
            return found;
        }
        let found = self.read_loads(directory, specifier);
        self.loaded.insert(key, found);
        found
    }

    fn read_loads(&mut self, directory: &Path, specifier: &str) -> RuntimeModule {
        let scope = self.scope(directory);
        if scope.as_ref().is_some_and(|scope| scope.browser_map) {
            return RuntimeModule::Unknown(RuntimeUnknown::BrowserField);
        }
        let mut directories = vec![directory.to_owned()];
        if let Ok(real) = std::fs::canonicalize(directory)
            && real != directory
        {
            directories.push(real);
        }
        let (installs, subpath) = match self.installs(&directories, scope.as_deref(), specifier) {
            Ok(found) => found,
            Err(reason) => return RuntimeModule::Unknown(reason),
        };
        let mut answer: Option<RuntimeModule> = None;
        for (install, manifest) in installs {
            let Some(exports) = manifest.exports.as_ref() else {
                return RuntimeModule::Unknown(RuntimeUnknown::Manifest);
            };
            let this = match entry_of(exports, &subpath) {
                Err(reason) => return RuntimeModule::Unknown(reason),
                Ok(None) => RuntimeModule::NotExported,
                Ok(Some(entry)) => match self.leaf_modules(&install, entry) {
                    Ok(_) => RuntimeModule::Loads,
                    Err(reason) => return RuntimeModule::Unknown(reason),
                },
            };
            match answer {
                Some(previous) if previous != this => {
                    return RuntimeModule::Unknown(RuntimeUnknown::Conditions);
                }
                _ => answer = Some(this),
            }
        }
        answer.unwrap_or(RuntimeModule::Unknown(RuntimeUnknown::NotInstalled))
    }

    /// What `specifier`, written in the package module `from`, can load (resolved once).
    fn targets(&mut self, from: u32, specifier: &str) -> Targets {
        if let Some(found) = self.modules[from as usize].targets.get(specifier) {
            return found.clone();
        }
        let found = self.resolve(from, specifier);
        self.modules[from as usize]
            .targets
            .insert(specifier.to_owned(), found.clone());
        found
    }

    fn resolve(&mut self, from: u32, specifier: &str) -> Targets {
        let scope = self.modules[from as usize].scope.clone();
        if scope.as_ref().is_some_and(|scope| scope.browser_map) {
            return Err(RuntimeUnknown::BrowserField);
        }
        let directory = self.modules[from as usize]
            .path
            .parent()
            .ok_or(RuntimeUnknown::Specifier)?
            .to_owned();
        if specifier.starts_with("./") || specifier.starts_with("../") {
            self.work += 1;
            // The file as written: no loader searches extensions or directories for an ES
            // module's import.
            let path = directory.join(specifier);
            return Ok([self.module(&path)?].into());
        }
        self.package(&[directory], scope.as_deref(), specifier)
    }

    /// The module at `path` (a file, by its real path), read and summarized once.
    fn module(&mut self, path: &Path) -> Result<u32, RuntimeUnknown> {
        let real = std::fs::canonicalize(path).map_err(|_| RuntimeUnknown::File)?;
        if let Some(&module) = self.by_path.get(&real) {
            return Ok(module);
        }
        if !real.is_file() {
            return Err(RuntimeUnknown::File);
        }
        self.work += 1;
        let scope = real.parent().and_then(|directory| self.scope(directory));
        let summary = self.summarize(&real, scope.as_deref());
        let module = self.modules.len() as u32;
        self.modules.push(Module {
            path: real.clone(),
            summary,
            scope,
            targets: FxHashMap::default(),
        });
        self.by_path.insert(real, module);
        Ok(module)
    }

    fn summarize(&self, path: &Path, scope: Option<&Manifest>) -> Result<Summary, RuntimeUnknown> {
        let text = path.to_string_lossy();
        if !in_node_modules(&text) {
            return Err(RuntimeUnknown::WorkspacePackage);
        }
        // An ES module by the rule every loader shares: `.mjs`, or `.js` in a `"type":
        // "module"` package. Anything else may be CommonJS.
        let module = match path.extension().and_then(|extension| extension.to_str()) {
            Some("mjs") => true,
            Some("js") => scope.is_some_and(|scope| scope.module),
            _ => false,
        };
        if !module {
            return Err(RuntimeUnknown::Format);
        }
        let size = std::fs::metadata(path).map_err(|_| RuntimeUnknown::Unreadable)?;
        if size.len() > crate::MAX_LIBRARY_BYTES {
            return Err(RuntimeUnknown::Unreadable);
        }
        let source = std::fs::read_to_string(path).map_err(|_| RuntimeUnknown::Unreadable)?;
        solid_summary::summarize(&source, &text).map_err(|_| RuntimeUnknown::Unreadable)
    }

    /// The `package.json` of `directory` itself.
    fn manifest(&mut self, directory: &Path) -> Option<Arc<Manifest>> {
        if let Some(found) = self.manifests.get(directory) {
            return found.clone();
        }
        let found = read_manifest(&directory.join("package.json")).map(Arc::new);
        self.manifests.insert(directory.to_owned(), found.clone());
        found
    }

    /// The nearest `package.json` at or above `directory` (a package's scope).
    fn scope(&mut self, directory: &Path) -> Option<Arc<Manifest>> {
        directory
            .ancestors()
            .find(|ancestor| ancestor.join("package.json").is_file())
            .and_then(|ancestor| self.manifest(ancestor))
    }

    fn node(&mut self, module: u32, name: &str) -> u32 {
        if let Some(&node) = self.by_name.get(&(module, Box::from(name))) {
            return node;
        }
        let node = self.push(Node::Fresh {
            module,
            name: name.into(),
        });
        self.by_name.insert((module, name.into()), node);
        node
    }

    fn push(&mut self, node: Node) -> u32 {
        self.nodes.push(node);
        (self.nodes.len() - 1) as u32
    }

    /// The answer of `root`, each node below it answered once.
    fn answer(&mut self, root: u32) -> RuntimeExport {
        let mut stack = vec![root];
        while let Some(&at) = stack.last() {
            self.work += 1;
            match &mut self.nodes[at as usize] {
                Node::Done(_) => {
                    stack.pop();
                }
                Node::Fresh { module, name } => {
                    let (module, name) = (*module, std::mem::take(name));
                    self.nodes[at as usize] = self.open(module, &name);
                }
                Node::Open { children, next, .. } => {
                    if let Some(&child) = children.get(*next) {
                        *next += 1;
                        // A child on the stack is a cycle: read as unknown when this node
                        // closes, never waited for.
                        match &mut self.nodes[child as usize] {
                            Node::Fresh { .. } => stack.push(child),
                            Node::Open { started, .. } if !*started => {
                                *started = true;
                                stack.push(child);
                            }
                            _ => {}
                        }
                        continue;
                    }
                    let Node::Open { join, children, .. } =
                        std::mem::replace(&mut self.nodes[at as usize], Node::Done(CYCLE))
                    else {
                        unreachable!("matched open");
                    };
                    let answers = children
                        .iter()
                        .map(|&child| match &self.nodes[child as usize] {
                            Node::Done(answer) => *answer,
                            _ => CYCLE,
                        });
                    let answer = match join {
                        Join::Agree => agree(answers),
                        Join::Stars => stars(answers),
                    };
                    self.nodes[at as usize] = Node::Done(answer);
                    stack.pop();
                }
            }
        }
        match &self.nodes[root as usize] {
            Node::Done(answer) => *answer,
            _ => CYCLE,
        }
    }

    /// The question "does `module` export `name`", as its answer or the questions it rests on.
    fn open(&mut self, module: u32, name: &str) -> Node {
        let unknown = |reason| Node::Done(RuntimeExport::Unknown(reason));
        let (binding, star_list) = match &self.modules[module as usize].summary {
            Err(reason) => return unknown(*reason),
            Ok(summary) => (
                summary.export(name).map(|export| export.binding.clone()),
                summary.stars().to_vec(),
            ),
        };
        match binding {
            Some(Binding::Local(kind)) => Node::Done(if kind == ExportKind::Type {
                RuntimeExport::Missing
            } else {
                RuntimeExport::Exported
            }),
            Some(Binding::ReExport {
                specifier,
                imported,
            }) => match (self.targets(module, &specifier), imported) {
                (Err(reason), _) => unknown(reason),
                // The namespace of a module that loads.
                (Ok(_), Imported::Namespace) => Node::Done(RuntimeExport::Exported),
                (Ok(modules), Imported::Name(imported)) => Node::Open {
                    join: Join::Agree,
                    children: modules
                        .iter()
                        .map(|&next| self.node(next, &imported))
                        .collect(),
                    next: 0,
                    started: true,
                },
            },
            // `export *` never provides `default`.
            None if name == "default" || star_list.is_empty() => Node::Done(RuntimeExport::Missing),
            None => {
                let mut children = Vec::with_capacity(star_list.len());
                for star in &star_list {
                    let child = match self.targets(module, star) {
                        Err(reason) => self.push(unknown(reason)),
                        Ok(modules) if modules.len() == 1 => self.node(modules[0], name),
                        Ok(modules) => {
                            let children =
                                modules.iter().map(|&next| self.node(next, name)).collect();
                            self.push(Node::Open {
                                join: Join::Agree,
                                children,
                                next: 0,
                                started: false,
                            })
                        }
                    };
                    children.push(child);
                }
                Node::Open {
                    join: Join::Stars,
                    children,
                    next: 0,
                    started: true,
                }
            }
        }
    }
}

const CYCLE: RuntimeExport = RuntimeExport::Unknown(RuntimeUnknown::Cycle);

/// The files one specifier can load: exported when all export the name, missing when none
/// does, unknown when one is or when they differ.
fn agree(answers: impl Iterator<Item = RuntimeExport>) -> RuntimeExport {
    let mut found: Option<RuntimeExport> = None;
    for answer in answers {
        match (found, answer) {
            (_, RuntimeExport::Unknown(_)) => return answer,
            (None, _) => found = Some(answer),
            (Some(previous), _) if previous != answer => {
                return RuntimeExport::Unknown(RuntimeUnknown::Conditions);
            }
            _ => {}
        }
    }
    found.unwrap_or(RuntimeExport::Unknown(RuntimeUnknown::Manifest))
}

/// The `export *` of one module: missing when none provides the name, exported when exactly
/// one does and every other is known not to; two providers may be one binding or an error.
fn stars(answers: impl Iterator<Item = RuntimeExport>) -> RuntimeExport {
    let mut exported = 0;
    for answer in answers {
        match answer {
            RuntimeExport::Unknown(_) => return answer,
            RuntimeExport::Exported => exported += 1,
            RuntimeExport::Missing => {}
        }
    }
    match exported {
        0 => RuntimeExport::Missing,
        1 => RuntimeExport::Exported,
        _ => RuntimeExport::Unknown(RuntimeUnknown::AmbiguousStar),
    }
}

/// The package a bare specifier names and the subpath in it (`"."`, `"./web"`); `None` for
/// what is no package by every loader's rule: a relative or absolute path, `#imports`, a scheme
/// (`node:`, `data:`, a URL), a Node builtin's name, a malformed name.
pub(crate) fn package_name(specifier: &str) -> Option<(&str, String)> {
    if specifier.is_empty()
        || specifier.starts_with(['.', '/', '#'])
        || specifier.contains([':', '\\', '%', '\0'])
    {
        return None;
    }
    let mut segments = specifier.splitn(3, '/');
    let first = segments.next()?;
    let end = if first.starts_with('@') {
        let second = segments.next().filter(|second| !second.is_empty())?;
        first.len() + 1 + second.len()
    } else {
        first.len()
    };
    let (name, rest) = specifier.split_at(end);
    if BUILTINS.contains(&first) {
        return None;
    }
    Some((
        name,
        match rest {
            "" => ".".to_owned(),
            rest => format!(".{rest}"),
        },
    ))
}

/// Node's builtin modules that load without the `node:` prefix (their first segment).
const BUILTINS: &[&str] = &[
    "assert",
    "async_hooks",
    "buffer",
    "child_process",
    "cluster",
    "console",
    "constants",
    "crypto",
    "dgram",
    "diagnostics_channel",
    "dns",
    "domain",
    "events",
    "fs",
    "http",
    "http2",
    "https",
    "inspector",
    "module",
    "net",
    "os",
    "path",
    "perf_hooks",
    "process",
    "punycode",
    "querystring",
    "readline",
    "repl",
    "stream",
    "string_decoder",
    "sys",
    "timers",
    "tls",
    "trace_events",
    "tty",
    "url",
    "util",
    "v8",
    "vm",
    "wasi",
    "worker_threads",
    "zlib",
];

/// The `exports` target of `subpath`: the exact key of a subpath map, or the whole field for
/// `"."` when it is a target itself. `None` when the field provably exports no such subpath
/// (no key of the map is the subpath, and none is a pattern, `./*`, or a directory mapping,
/// `./`, that could match it; or the field is one target and the subpath is not `"."`). A
/// pattern or directory key, an array field, or a map mixing subpaths and conditions is not
/// decided here.
fn entry_of<'e>(
    exports: &'e serde_json::Value,
    subpath: &str,
) -> Result<Option<&'e serde_json::Value>, RuntimeUnknown> {
    match exports {
        serde_json::Value::Object(map) => {
            let dotted = map.keys().filter(|key| key.starts_with('.')).count();
            if dotted != 0 && dotted != map.len() {
                return Err(RuntimeUnknown::Manifest);
            }
            if dotted == 0 {
                // Conditions for `"."` alone.
                return Ok((subpath == ".").then_some(exports));
            }
            if let Some(entry) = map.get(subpath) {
                return Ok(Some(entry));
            }
            if map
                .keys()
                .any(|key| key.contains('*') || key.ends_with('/'))
            {
                return Err(RuntimeUnknown::Manifest);
            }
            Ok(None)
        }
        serde_json::Value::String(_) => Ok((subpath == ".").then_some(exports)),
        // An array: its fallbacks are read by `leaves` (for `"."` only).
        _ if subpath == "." => Ok(Some(exports)),
        _ => Err(RuntimeUnknown::Manifest),
    }
}

/// Every file some condition set selects from `target` (pushed to `files`), and whether every
/// set selects one (a `default` that does). Keys are read whatever their order (a superset of
/// what the package's order can select: more files to agree, never fewer). `types` and
/// `require` select nothing an `import` loads.
fn leaves<'e>(
    target: &'e serde_json::Value,
    files: &mut Vec<&'e str>,
) -> Result<bool, RuntimeUnknown> {
    // An explicit stack: a manifest nests as deep as it likes.
    let mut total = true;
    let mut stack = vec![(target, true)];
    while let Some((target, always)) = stack.pop() {
        match target {
            serde_json::Value::String(file) => files.push(file),
            serde_json::Value::Object(conditions) => {
                // Selected under every set only through `default`, at every level.
                if always && !conditions.contains_key("default") {
                    total = false;
                }
                for (condition, target) in conditions {
                    if condition.starts_with('.') {
                        return Err(RuntimeUnknown::Manifest);
                    }
                    if condition == "types"
                        || condition.starts_with("types@")
                        || condition == "require"
                    {
                        continue;
                    }
                    stack.push((target, always && condition == "default"));
                }
            }
            // `null` (not exported under a condition), an array of fallbacks, anything else.
            _ => return Err(RuntimeUnknown::Manifest),
        }
    }
    Ok(total)
}

/// The file an `exports` target names inside `package`: `./` and plain segments only.
fn leaf_path(package: &Path, file: &str) -> Option<PathBuf> {
    let inner = file.strip_prefix("./")?;
    let plain = !inner.is_empty()
        && !inner.contains(['*', '\\', '%'])
        && inner
            .split('/')
            .all(|segment| !matches!(segment, "" | "." | ".." | "node_modules"));
    plain.then(|| package.join(inner))
}

fn read_manifest(path: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(path).ok()?;
    let serde_json::Value::Object(mut manifest) = serde_json::from_str(&text).ok()? else {
        return None;
    };
    Some(Manifest {
        name: manifest
            .get("name")
            .and_then(|name| name.as_str())
            .map(str::to_owned),
        module: manifest.get("type").and_then(|kind| kind.as_str()) == Some("module"),
        browser_map: manifest
            .get("browser")
            .is_some_and(|browser| !browser.is_string()),
        exports: manifest.remove("exports"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(exports: &str, subpath: &str) -> Result<(Vec<String>, bool), RuntimeUnknown> {
        let exports: serde_json::Value = serde_json::from_str(exports).unwrap();
        let mut found = Vec::new();
        let entry = entry_of(&exports, subpath)?.ok_or(RuntimeUnknown::Manifest)?;
        let total = leaves(entry, &mut found)?;
        let mut found: Vec<String> = found.into_iter().map(str::to_owned).collect();
        found.sort();
        Ok((found, total))
    }

    /// `solid/removed-api`'s module fact: a subpath the field names nowhere is not exported,
    /// unless a pattern or a directory mapping could match it.
    #[test]
    fn a_subpath_the_exports_name_nowhere() {
        let entry = |exports: &str, subpath: &str| {
            let exports: serde_json::Value = serde_json::from_str(exports).unwrap();
            entry_of(&exports, subpath).map(|entry| entry.is_some())
        };
        // Solid 2.0.4's `solid-js`: no `./web`, `./store`, `./h`, ...
        let solid = r#"{ ".": { "browser": "./dist/solid.js", "default": "./dist/server.js" }, "./internal": "./dist/internal.js", "./package.json": "./package.json" }"#;
        assert_eq!(entry(solid, "./web"), Ok(false));
        assert_eq!(entry(solid, "./store"), Ok(false));
        assert_eq!(entry(solid, "./internal"), Ok(true));
        assert_eq!(entry(solid, "."), Ok(true));
        // One target, or conditions for `"."` alone: no other subpath.
        assert_eq!(entry(r#""./index.js""#, "./web"), Ok(false));
        assert_eq!(entry(r#"{ "import": "./a.js" }"#, "./web"), Ok(false));
        assert_eq!(entry(r#"{ "import": "./a.js" }"#, "."), Ok(true));
        // A pattern or a directory mapping may match: not decided.
        for exports in [
            r#"{ ".": "./a.js", "./*": "./dist/*.js" }"#,
            r#"{ ".": "./a.js", "./w*b": "./dist/*.js" }"#,
            r#"{ ".": "./a.js", "./": "./dist/" }"#,
            r#"{ ".": "./a.js", "import": "./b.js" }"#,
            r#"["./a.js"]"#,
        ] {
            assert_eq!(
                entry(exports, "./web"),
                Err(RuntimeUnknown::Manifest),
                "{exports}"
            );
        }
    }

    #[test]
    fn every_condition_set_of_an_exports_entry() {
        // Solid's own shape: every build, `types` aside.
        assert_eq!(
            files(
                r#"{ ".": { "worker": { "development": { "types": "./t.d.ts", "default": "./server.dev.js" }, "types": "./t.d.ts", "default": "./server.js" }, "browser": { "types": "./t.d.ts", "default": "./solid.js" }, "types": "./t.d.ts", "default": "./solid.js" }, "./web": "./web.js" }"#,
                "."
            ),
            Ok((
                vec![
                    "./server.dev.js".to_owned(),
                    "./server.js".to_owned(),
                    "./solid.js".to_owned(),
                    "./solid.js".to_owned(),
                ],
                true
            ))
        );
        assert_eq!(
            files(r#"{ ".": "./a.js", "./web": "./web.js" }"#, "./web"),
            Ok((vec!["./web.js".to_owned()], true))
        );
        // The field as the entry itself; `require` is never an `import`'s.
        assert_eq!(
            files(r#""./a.js""#, "."),
            Ok((vec!["./a.js".to_owned()], true))
        );
        assert_eq!(
            files(r#"{ "require": "./a.cjs", "default": "./a.js" }"#, "."),
            Ok((vec!["./a.js".to_owned()], true))
        );
        // A set that selects nothing: not total.
        assert_eq!(
            files(r#"{ "browser": "./a.js" }"#, "."),
            Ok((vec!["./a.js".to_owned()], false))
        );
        assert_eq!(
            files(
                r#"{ "import": { "node": "./a.js" }, "default": "./b.js" }"#,
                "."
            ),
            Ok((vec!["./a.js".to_owned(), "./b.js".to_owned()], true))
        );
        // Not decided: no entry, a pattern's, `null`, an array, mixed keys.
        for (exports, subpath) in [
            (r#"{ ".": "./a.js" }"#, "./web"),
            (r#"{ "./*": "./*.js" }"#, "./web"),
            (r#"{ ".": null }"#, "."),
            (r#"{ ".": ["./a.js", "./b.js"] }"#, "."),
            (r#"{ ".": "./a.js", "default": "./b.js" }"#, "."),
            (r#"{ "default": { "./x": "./b.js" } }"#, "."),
            (r#""./a.js""#, "./web"),
        ] {
            assert_eq!(
                files(exports, subpath),
                Err(RuntimeUnknown::Manifest),
                "{exports} {subpath}"
            );
        }
    }

    #[test]
    fn package_names() {
        assert_eq!(package_name("solid-js"), Some(("solid-js", ".".to_owned())));
        assert_eq!(
            package_name("solid-js/internal/x"),
            Some(("solid-js", "./internal/x".to_owned()))
        );
        assert_eq!(
            package_name("@solidjs/web"),
            Some(("@solidjs/web", ".".to_owned()))
        );
        assert_eq!(
            package_name("@solidjs/web/storage"),
            Some(("@solidjs/web", "./storage".to_owned()))
        );
        for specifier in [
            "",
            "./a",
            "../a",
            "/a",
            "#internal",
            "node:fs",
            "fs",
            "fs/promises",
            "data:text/javascript,",
            "https://esm.sh/solid-js",
            "@solidjs",
            "@solidjs/",
            "a\\b",
        ] {
            assert_eq!(package_name(specifier), None, "{specifier}");
        }
    }

    #[test]
    fn leaf_paths_stay_in_the_package() {
        let package = Path::new("/p");
        assert_eq!(
            leaf_path(package, "./dist/a.js"),
            Some(PathBuf::from("/p/dist/a.js"))
        );
        for file in [
            "dist/a.js",
            "./",
            "./../a.js",
            "./a/../b.js",
            "./node_modules/x/a.js",
            "./*.js",
            "/a.js",
        ] {
            assert_eq!(leaf_path(package, file), None, "{file}");
        }
    }
}

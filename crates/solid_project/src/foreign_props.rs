//! Cross-module prop constancy (PR2 X1): the project host's answer to `solid_check`'s
//! [`Ask::PropsConstant`] and [`Ask::PropsThisFree`], asked by a component its module renders
//! alone but for its export (`solid_semantic::prop_constancy::PropConstancy::foreign`), whose
//! prop is constant (or whose method of the props is free of `this`) at every site of its own
//! module.
//!
//! [`Answer::Yes`] only when every other place that can render the component is a project
//! file the graph holds that renders it by name in JSX, and every such site passes the prop the
//! way asked. Constant: absent, a string, a bare attribute, or an expression the compiler
//! passes as it is (`solid_semantic::jsx::is_static_expression`). Free of `this`: an arrow, a
//! primitive, a function expression naming no `this`, `super` or `arguments`, or a binding
//! proven to hold such a function (a declared function never written, a `const` arrow, a
//! project module's free function imported or read off its namespace, a Solid getter or
//! setter, a bare test-runner mock, an element of a project function's returned array that is
//! one). Anything this fact cannot see answers [`Answer::Unknown`] (the report stands):
//!
//! - *The world is closed.* The module sits in a git repository (the walk's root) that no
//!   directory above holds in another repository or a workspace (`.git`, `pnpm-workspace.yaml`,
//!   `lerna.json`, `nx.json`, `turbo.json`, `rush.json`, a `package.json` or `deno.json` naming
//!   a workspace), and every file under it but `node_modules` and `.git` is walked on disk. A
//!   symlink out of the root, or one whose target holds the module, opens it; so does one named
//!   as a config, a manifest or a page (its target is not read as one), a file another compiler
//!   reads imports from (`.mdx`, `.astro`, `.vue`, `.svelte`, `.marko`), and any Babel config
//!   or mention (`.babelrc*`, `babel.config.*`, the word in a config, a manifest outside its
//!   dependency lists, or a script: Babel is detected, never modelled). Any other file a tool
//!   may find by its name (a dotfile, a `*config*`, `*conf.*` or `*rc` name, `bunfig.toml`,
//!   `vitest.workspace.json`, …) opens it unless known inert (linters, formatters, editors, CI,
//!   release and deploy tools, environment files: [`unread_config`], review 5 P2).
//!
//!   The closed world is *default-deny* (review 3): every code file nothing imports (a root:
//!   a graph file no graph file imports, every code file the graph does not hold, every file of
//!   a cycle no root reaches) must be recognised, or the world is open. Recognised: a
//!   TypeScript declaration file; a test or a story by the runners' default globs; a module an
//!   HTML page's `<script src>` loads, or an inline script imports (tags case aside; each inline
//!   script is read as code: [`page_part`], review 5 P1); a config
//!   read in full (`*.config.*`, a bundler's driver, every file one imports, at any depth:
//!   [`crate::foreign_config`]); and a script no
//!   tool reads as its config ([`configurable`]: no default export, no CommonJS export, no
//!   loader hook, no hook registration, no Bun runtime, no Babel; not in `.storybook`, not a
//!   gulp, Grunt or Jake file). A config is read in full and by value
//!   ([`crate::foreign_config`]): every plugin modelled (resolved through its binding), every
//!   string it builds evaluated and read for the module's name, nothing from outside its text
//!   (no `fs`, no `JSON` but `stringify`, no call of an unmodelled function, the environment
//!   only as a boolean), every import placed, no computed load, no key naming a config it does
//!   not read (`projects` but inline ones, `extends` but `true`, `root`, `configFile`,
//!   `viteFinal`). A `package.json` script handing a tool a config (`--config`, `-c`,
//!   `--config-dir`) or a runtime a preload (`node --import`, …) names a config the walk reads
//!   in full whatever its name, or the world is open; each such path is a dependency, there or
//!   not. A package's module (under `node_modules`, held only with `--eager-packages`) is not
//!   read: its imports count as the lazy load's externals do.
//!
//!   A file the graph does not hold is judged by the literal specifiers it names (code), or by
//!   its text (a config, `package.json`, `tsconfig*.json` and every config its `extends` chain
//!   names, an HTML page with a script, code that does not parse or runs strings): neither may
//!   name the module's stem (the file name
//!   without its extension; the directory's name for an `index` file, which `.` and `..` also
//!   name), case aside, after a path delimiter, a quote, `#`, `~`, `@` or `:` ([`Index`]). In
//!   the graph's files, a load by a computed name opens the world unless traced to a pattern of
//!   the last segment that cannot match the module (`import.meta.glob` likewise); an untraced
//!   one in a browser driver or a config only watches its text; `require.context` and an HMR
//!   callback (`import.meta.hot.accept` with an argument, `acceptExports`) open it; `eval` and
//!   `Function` watch the text. Each config's text is watched and its aliases read, held by
//!   the graph or not. A deferred import of a graph file
//!   outside `node_modules` (a bare specifier `paths`, `baseUrl` or a self-reference may map to a
//!   project file) opens it until the host's `Project::take_demand` works it out (loading
//!   nothing), which asks again. An import the resolver left unresolved opens it (a root-relative
//!   path, a query, an alias it does not read); one it left outside the project may not name the
//!   stem or the module's own package, and must be a valid package name (`#…`, `~/…`, `@/…`,
//!   `virtual:…` open it) unless a declared string alias, `paths` or `imports` key covers it (a
//!   prefix replaced: the rest names the file). A build tool that may add an import the graph
//!   never sees opens it (`crate::foreign_config`: a plugin not modelled, a Babel plugin, a
//!   `RegExp` alias or one with its own resolver, Jest's `moduleNameMapper`), and so does a name
//!   some code file reads with no binding equal to one of the component's export names (an
//!   auto-import plugin's).
//! - *The package does not publish it.* The nearest `package.json` is `private`, or has an
//!   `exports` map with no pattern and no target (nor `main`, `module`, `browser`) named like
//!   the module.
//! - *Its importers only render it.* The component's export names exclude `default` (and
//!   `export =`); no importer is a `.tsrx` file, re-exports the component (`export *`
//!   included) or uses `import x = require()`; a namespace (static or awaited) is read only
//!   for other members or as `<ns.C>`; a dynamic import is destructured by static keys without
//!   the component's; every value reference to an imported binding of it is a JSX element's
//!   name; and no such element spreads attributes, writes a namespaced one or a `ref`.
//! - *Some site renders it.* Its module or an importer renders it at least once: a component
//!   nothing renders keeps its report (owner decision 5, ruled 2026-12-10).
//!
//! A function is free of `this` only as proven from one declaration: a binding declared twice
//! (`var`), a generator's or an `async` function's returns, a name its module only has through
//! `export *`, and a mock something may give an implementation (any use but an assertion's
//! argument or one tag's attribute) are not.
//!
//! The project's files are read once, when each is checked: what these tests need of each
//! ([`FileFacts`]) is kept with its results in the store, so a warm load reads none of them
//! again. Files the graph does not hold are read from disk by the walk. Answered when a check
//! asks, kept until the next propagation or disk change ([`Cache::reset`]); each watched
//! text's names are read once per version of the text ([`Index`]), so settling every answer
//! again costs work linear in the questions and the texts. The walk's
//! listing of the repository and the files it read from disk stay across edits: only a file
//! added, removed or renamed, a link changed, or a change in the files the graph holds walks
//! the directories again, and only a file changed on disk is read again
//! ([`Cache::disk_changed`]); a change at nothing the walk read settles no answer again.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Argument, BindingPattern, CallExpression, Declaration, ExportDefaultDeclarationKind,
    Expression, IdentifierReference, ImportDeclarationSpecifier, ImportExpression,
    JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXElement, JSXElementName,
    JSXMemberExpression, JSXMemberExpressionObject, ModuleExportName, Program, Statement,
    StaticMemberExpression, TSModuleReference,
};
use oxc_ast_visit::Visit;
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_span::GetSpan;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_check::types::{Answer, Ask};
use solid_kernel::Span;

use crate::graph::{FileId, ModuleGraph, Target};
use crate::resolve::Resolver;
use crate::scan::ImportKind;

/// Each graph file's [`FileFacts`], as its checks hold them (`None`: not checked).
pub(crate) type FactsOf<'f> = &'f dyn Fn(FileId) -> Option<Arc<FileFacts>>;

/// The text the project holds at a path (normalized), which the walk reads instead of the
/// disk's: an edit not saved yet (a config the language server has open).
pub(crate) type TextOf<'t> = &'t dyn Fn(&str) -> Option<String>;

/// The answers and the walked repositories, until the next reset; what the disk holds, until
/// it changes.
#[derive(Default)]
pub(crate) struct Cache {
    worlds: Mutex<FxHashMap<PathBuf, Option<Arc<World>>>>,
    answers: Mutex<FxHashMap<(FileId, Span, Want), Answer>>,
    disk: Mutex<Disk>,
    /// The deferred imports a walk found left ([`World::walk`]): worked out by the host's
    /// next `Project::take_demand`, which asks again.
    wanted: Mutex<Vec<(FileId, String)>>,
}

/// What a question asks of the importers' sites at one key (its hash).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Want {
    /// [`Ask::PropsConstant`].
    Constant(u128),
    /// [`Ask::PropsThisFree`].
    ThisFree(u128),
}

impl Want {
    pub(crate) fn of(ask: Ask) -> Option<Self> {
        match ask {
            Ask::PropsConstant(key) => Some(Want::Constant(key)),
            Ask::PropsThisFree(key) => Some(Want::ThisFree(key)),
            _ => None,
        }
    }

    fn key(self) -> u128 {
        match self {
            Want::Constant(key) | Want::ThisFree(key) => key,
        }
    }
}

impl Cache {
    /// Drops the answers and the worlds: any edit may open the world or add a site. What the
    /// disk holds stays ([`Disk`]): an edit of a graph file moves only its stored facts.
    pub(crate) fn reset(&mut self) {
        self.worlds.get_mut().unwrap().clear();
        self.answers.get_mut().unwrap().clear();
    }

    /// The deferred imports the walks found left since the last call.
    pub(crate) fn take_wanted(&mut self) -> Vec<(FileId, String)> {
        std::mem::take(self.wanted.get_mut().unwrap())
    }

    /// The project's texts at `paths` edited (files it holds): what the walk read of them as
    /// texts is read again ([`Disk::forget`]).
    pub(crate) fn texts_changed(&mut self, paths: &[&str]) {
        self.disk.get_mut().unwrap().forget(paths);
    }

    /// Files created, edited or removed on disk at `paths` ([`Disk::changed`]), and a
    /// [`Cache::reset`] when that dropped anything the walk read.
    /// Whether it dropped anything the walk read: when not, no answer can move, and none is
    /// dropped.
    pub(crate) fn disk_changed(&mut self, paths: &[&str]) -> bool {
        let moved = self.disk.get_mut().unwrap().changed(paths);
        if moved {
            self.reset();
        }
        moved
    }

    /// [`Ask::PropsConstant`] or [`Ask::PropsThisFree`] (`want`) asked by `file` of the
    /// component whose function spans `span`, from the graph's files' stored facts (`facts`)
    /// and the repository's files on disk the graph does not hold.
    pub(crate) fn answer<R: Resolver>(
        &self,
        graph: &ModuleGraph<R>,
        facts: FactsOf<'_>,
        texts: TextOf<'_>,
        file: FileId,
        span: Span,
        want: Want,
    ) -> Answer {
        if let Some(&answer) = self.answers.lock().unwrap().get(&(file, span, want)) {
            return answer;
        }
        let answer = if self.holds(graph, facts, texts, file, span, want) {
            Answer::Yes
        } else {
            Answer::Unknown
        };
        self.answers
            .lock()
            .unwrap()
            .insert((file, span, want), answer);
        answer
    }

    fn holds<R: Resolver>(
        &self,
        graph: &ModuleGraph<R>,
        facts: FactsOf<'_>,
        texts: TextOf<'_>,
        file: FileId,
        span: Span,
        want: Want,
    ) -> bool {
        let Some(path) = graph.path(file) else {
            return false;
        };
        let path = Path::new(path);
        let Some(root) = repository_root(path) else {
            return false;
        };
        let world = {
            let mut worlds = self.worlds.lock().unwrap();
            worlds
                .entry(root.clone())
                .or_insert_with(|| {
                    let mut disk = self.disk.lock().unwrap();
                    let mut wanted = Vec::new();
                    let world = World::walk(graph, facts, texts, &root, &mut disk, &mut wanted)
                        .map(Arc::new);
                    self.wanted.lock().unwrap().extend(wanted);
                    world
                })
                .clone()
        };
        let Some(world) = world else {
            return false;
        };
        let Some(names) = Names::of(path) else {
            return false;
        };
        let manifest = manifest(path, &root);
        // The module's own package: an import by its name (a self-reference) may reach it.
        let own = manifest
            .as_ref()
            .and_then(|manifest| manifest.get("name"))
            .and_then(serde_json::Value::as_str);
        let Some(module) = facts(file) else {
            return false;
        };
        let Some(exported) = module
            .exports
            .iter()
            .find(|(at, _)| *at == span)
            .map(|(_, names)| names.as_slice())
        else {
            return false;
        };
        let importers = graph.importers(file);
        world.closed_for(&names, path, own, exported)
            && unpublished(manifest.as_ref(), &names)
            // Some site renders it: its module, or an importer. With none, nothing here says
            // how it is rendered: it reports, as an unreached module's component does (owner
            // decision 5, ruled 2026-12-10).
            && (module.rendered_here.contains(&span)
                || importers.iter().any(|&importer| {
                    importer != file && renders(graph, facts, importer, file, exported)
                }))
            && importers.iter().all(|&importer| {
                importer == file || renders_constant(graph, facts, importer, file, exported, want)
            })
    }
}

/// What the host reads of one graph file to answer the props questions, from that file
/// alone: computed when the file is checked ([`FileFacts::of`], from the tree the checks
/// parsed) and kept with its results in the store, so that an answer reads no project file
/// again (a warm store reads none).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FileFacts {
    /// Past the depth the walks take: the world is open, nothing is proven.
    pub(crate) opaque: bool,
    /// How the file loads modules outside its imports ([`World`]).
    pub(crate) loads: LoadFacts,
    /// The text, where the world watches it: the file runs code from a string, or loads a
    /// module by a name not traced.
    pub(crate) watched: Option<String>,
    /// Its top-level functions exported under names none of them `default`: the function's
    /// span, and the names.
    pub(crate) exports: Vec<(Span, Vec<String>)>,
    /// The names it exports a function naming no `this` under (a top-level `function` never
    /// written, or a `const` arrow or function expression naming none).
    pub(crate) free_exports: Vec<String>,
    /// The (name, index) pairs where it exports under the name a top-level `function`, never
    /// written, whose every own `return` gives an array literal holding at the index a
    /// function naming no `this`.
    pub(crate) returns_free: Vec<(String, u32)>,
    /// What it does with each module it imports, by specifier.
    pub(crate) imports: Vec<ImportFacts>,
    /// Some `import(…)` of no literal.
    pub(crate) computed_import: bool,
    /// The names it reads as values with no binding: an import a build tool adds (an
    /// auto-import plugin) may bind one ([`World::globals`]).
    pub(crate) globals: Vec<String>,
    /// The spans of its [`FileFacts::exports`] it renders itself (a JSX element naming the
    /// function's binding).
    pub(crate) rendered_here: Vec<Span>,
    /// It drives a bundler whose plugins or aliases may add a way to a module the graph does
    /// not see ([`crate::foreign_config`]): the world is open.
    pub(crate) bundler_open: bool,
    /// A tool may read it as its configuration ([`configurable`]): a root of the graph that is
    /// no test, story, entry nor config read opens the world.
    pub(crate) configurable: bool,
}

/// How a file loads modules by name outside its imports ([`World::dynamic`]'s walk).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LoadFacts {
    /// Every load by a computed name traced to a pattern of its last segment, and no
    /// `require.context` nor glob of no literal.
    pub(crate) closed: bool,
    /// It runs code from a string (`eval`, `Function`).
    pub(crate) evaluates: bool,
    /// Its `import.meta.glob` patterns, and the patterns its computed loads were traced to.
    pub(crate) globs: Vec<String>,
    /// The specifiers it loads by name outside the graph's imports (`require`, mocks).
    pub(crate) loaded: Vec<String>,
}

/// What a file does with one module it imports (`specifier`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ImportFacts {
    pub(crate) specifier: String,
    /// It may hand on any export: `export *`, `import x = require()`, an `import()` neither
    /// destructured by static keys without a rest nor bound whole to a name, a namespace read
    /// otherwise than by a static member.
    pub(crate) whole: bool,
    /// Its named value imports: the imported name, and whether every value reference of the
    /// binding is a JSX element's name.
    pub(crate) named: Vec<(String, bool)>,
    /// The names it may hand on: re-exported, destructured from an `import()`, read off a
    /// namespace as a value.
    pub(crate) handed: Vec<String>,
    /// The elements rendering one of its exports, by name.
    pub(crate) rendered: Vec<RenderFacts>,
}

/// The elements of one file that render one export of a module (`<C>`, `<ns.C>`), together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RenderFacts {
    pub(crate) name: String,
    /// One spreads attributes or writes a namespaced one: its keys are not known.
    pub(crate) opaque: bool,
    /// One passes children the compiler keeps.
    pub(crate) children: bool,
    /// Each key some element writes: whether every last writer of it is a value the compiler
    /// passes as it is, and what decides whether each is a function naming no `this` (none:
    /// each is one).
    pub(crate) keys: Vec<(String, bool, Vec<Free>)>,
}

/// Whether a value names no `this` when called as a method of the props.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Free {
    No,
    /// An import of the named export of the module `specifier` names.
    Import(String, String),
    /// The element at the index of the array a direct call of an imported function returns.
    Returns(String, String, u32),
}

impl FileFacts {
    /// The facts of the module at `path`, its text `text`, parsed as `program` with `scoping`.
    pub(crate) fn of(text: &str, program: &Program<'_>, scoping: &Scoping) -> Self {
        if !solid_semantic::depth::within(program, solid_check::depth::MAX_PLANNED_DEPTH) {
            return Self {
                opaque: true,
                ..Self::default()
            };
        }
        let loads = loads_of(text, program, scoping);
        let watched = (!loads.closed || loads.evaluates).then(|| text.to_owned());
        let (frees, namespaces) = free_bindings(program, scoping, text);
        let exported = exported_locals(program);
        let (imports, computed_import) = importer_facts(program, scoping, &frees, &namespaces);
        let (exports, rendered_here) = export_facts(program, scoping);
        Self {
            opaque: false,
            loads,
            watched,
            exports,
            free_exports: free_exports(program, scoping, &exported),
            returns_free: returns_free(program, scoping, &frees, &exported),
            imports,
            computed_import,
            globals: globals_of(scoping),
            rendered_here,
            bundler_open: crate::foreign_config::drives_bundler(program)
                && crate::foreign_config::program_opens(program, scoping),
            configurable: configurable(text, program, scoping),
        }
    }
}

/// The nearest directory at or above `path`'s holding `.git`.
fn repository_root(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .skip(1)
        .find(|directory| directory.join(".git").exists())
        .map(Path::to_path_buf)
}

/// What names the module in a specifier: its stem, and for an `index` file its directory's.
struct Names {
    /// Lowercased.
    names: Vec<String>,
    /// An `index` file: a specifier `.` or `..` may name it too.
    index: bool,
    /// The file name, for glob patterns.
    file_name: String,
}

/// A character a name may follow (a path delimiter, a quote, or what starts a specifier a
/// bundler rewrites: `#` subpath imports, `~` and `@` aliases, `virtual:` modules).
fn before(c: char) -> bool {
    matches!(c, '/' | '\\' | '\'' | '"' | '`' | '#' | '~' | '@' | ':')
}

/// A character a name may end at (an extension, a delimiter, a query, a hash).
fn after(c: char) -> bool {
    matches!(c, '.' | '/' | '\\' | '\'' | '"' | '`' | '?' | '#')
}

/// A character no name holds ([`Names::of`] refuses one that does): a text's run of
/// characters is cut there ([`Index`]).
fn stop(c: char) -> bool {
    c != '.' && (before(c) || after(c) || c == '\n')
}

/// The longest name [`Index`] reads: no file name is longer.
const LONGEST: usize = 255;

impl Names {
    /// `None` (the world is open) when a name holds a character [`Index`] cuts runs at.
    fn of(path: &Path) -> Option<Self> {
        let file_name = path.file_name()?.to_str()?.to_owned();
        let stem = match file_name.rfind('.') {
            Some(dot) if dot > 0 => &file_name[..dot],
            _ => file_name.as_str(),
        };
        let index = stem == "index" || stem.starts_with("index.");
        let mut names = vec![stem.to_lowercase()];
        if index {
            names.push(path.parent()?.file_name()?.to_str()?.to_lowercase());
        }
        if names
            .iter()
            .any(|name| name.is_empty() || name.len() > LONGEST || name.chars().any(stop))
        {
            return None;
        }
        Some(Self {
            names,
            index,
            file_name,
        })
    }

    /// Whether `text` may name the module (case-insensitive: a case-insensitive file system
    /// resolves any spelling).
    /// A name counts between path delimiters (`./Row'`, `/Row.tsx`, `"Row"`, `#Row`), not
    /// inside a longer word (`__ROWS__`).
    fn named_in(&self, text: &str) -> bool {
        Index::of(text).names(self)
    }
}

/// What a text may name a module by ([`Names::named_in`]), read once per text: every run of
/// characters that follows a [`before`] character (or starts the text) and ends at an
/// [`after`] character (or the text's end), holding no [`stop`] character, lowercased. A name
/// is in the text exactly when it is one of these runs (no name holds a [`stop`] character, nor
/// is longer than [`LONGEST`]): asking costs a lookup, whatever the text's length.
#[derive(Default, Debug)]
pub(crate) struct Index {
    runs: FxHashSet<Box<str>>,
    /// It holds `'.'`, `"./"`, `'..'`, …: a specifier naming an `index` file by its directory.
    dots: bool,
}

impl Index {
    pub(crate) fn of(text: &str) -> Self {
        solid_kernel::work::add(text.len());
        let mut index = Index {
            runs: FxHashSet::default(),
            dots: [
                "'.'", "\".\"", "'..'", "\"..\"", "'./'", "\"./\"", "'../'", "\"../\"",
            ]
            .iter()
            .any(|specifier| text.contains(specifier)),
        };
        index.add(text);
        index
    }

    /// [`Index::of`] `text`, and of each of `strings` (what a text builds or decodes, as a
    /// quoted specifier: a name at its start counts).
    pub(crate) fn with_strings(text: &str, strings: &[String]) -> Self {
        let mut index = Index::of(text);
        for string in strings {
            solid_kernel::work::add(string.len());
            index.add(&format!("\"{string}\""));
            let last = string.rsplit('/').next().unwrap_or(string);
            index.dots |= matches!(last, "." | "..");
        }
        index
    }

    /// The runs of `text`, added.
    fn add(&mut self, text: &str) {
        let lower = text.to_lowercase();
        let mut previous: Option<char> = None;
        for (start, c) in lower.char_indices() {
            if previous.is_none_or(before) {
                let rest = &lower[start..];
                // Whether the run reaches the text's end (no stop, not too long).
                let mut to_end = true;
                for (offset, next) in rest.char_indices() {
                    if offset > LONGEST {
                        to_end = false;
                        break;
                    }
                    if after(next) && offset > 0 {
                        self.runs.insert(Box::from(&rest[..offset]));
                    }
                    if stop(next) {
                        to_end = false;
                        break;
                    }
                }
                if to_end && rest.len() <= LONGEST {
                    self.runs.insert(Box::from(rest));
                }
            }
            previous = Some(c);
        }
    }

    /// Several texts' runs together.
    fn merge(&mut self, other: &Index) {
        self.dots |= other.dots;
        self.runs.extend(other.runs.iter().cloned());
    }

    fn names(&self, names: &Names) -> bool {
        names
            .names
            .iter()
            .any(|name| self.runs.contains(name.as_str()))
            || (names.index && self.dots)
    }
}

/// What the disk holds for the walk, kept across edits ([`Cache::disk_changed`] drops what a
/// change on disk moves): each repository's [`Listing`], each file read's [`Part`], and each
/// module held summaries only read from disk ([`Module`]).
#[derive(Default)]
struct Disk {
    /// By repository root; `None`: the listing opens the world.
    listings: FxHashMap<PathBuf, Option<Arc<Listing>>>,
    /// By path and the kind it was read as (code that drives a bundler is read both ways);
    /// `None`: the file opens the world.
    parts: FxHashMap<(PathBuf, Kind), Option<Arc<Part>>>,
    /// By path, with the metadata it was read under; `None`: the module opens the world.
    modules: FxHashMap<PathBuf, (Stamp, Option<Arc<Module>>)>,
    /// The [`Index`] of each graph file's watched text, by its facts (the `Arc` kept, so the
    /// address names these facts until dropped): read once per version of the text.
    indexes: FxHashMap<usize, (Arc<FileFacts>, Arc<Index>)>,
    /// Each repository's watched texts merged, with the indexes merged (in order, the `Arc`s
    /// kept: an address names one index until dropped, review 5 N1): merged again only when
    /// one of them changes.
    merged: FxHashMap<PathBuf, (Vec<Arc<Index>>, Arc<Index>)>,
    /// The paths the walk asked the disk about outside its listing (a config's import, a
    /// TypeScript config's `extends`, found or not): a change at one moves the walk.
    probed: FxHashSet<PathBuf>,
}

/// A file's length and modification time, as `std::fs::metadata` gives them.
type Stamp = Option<(u64, std::time::SystemTime)>;

fn stamp(path: &Path) -> Stamp {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.len(), metadata.modified().ok()?))
}

/// One repository's files the walk may read, from one walk of its directories: what only an
/// add, a removal, a rename or a link change moves (and the graph's files, which decide which
/// code files are read: [`Listing::held`]).
struct Listing {
    /// The graph's files when walked ([`held_stamp`]): a file the project starts or stops
    /// holding is read, or no longer, so the listing is walked again.
    held: u64,
    /// Each regular file the walk may read, by kind.
    files: FxHashMap<PathBuf, Kind>,
    /// [`Listing::files`] in path order (sorted once, when walked).
    sorted: Vec<(PathBuf, Kind)>,
    /// Each directory walked, and each symbolic link (a change at one is an add or a
    /// removal).
    entries: FxHashSet<PathBuf>,
    /// The targets of the symbolic links under the root, canonical (all within it).
    links: Vec<PathBuf>,
}

/// What a listed file is to the walk ([`World::disk_file`]'s cases).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Kind {
    /// Code the graph may not hold: read when it does not.
    Code,
    /// A build tool's config (code named `*.config.*`; read so too: code that drives a
    /// bundler, and code a config imports): its text is watched, its aliases read.
    Config,
    /// A config a `package.json` script hands a tool by name (`--config`, `-c`): read in full
    /// whatever its name ([`Kind::Config`] but an inert tool's name read too).
    Selected,
    /// A manifest (`package.json`, `tsconfig*.json`, …): its text is watched.
    Manifest,
    /// A TypeScript config another extends (any name): its text is watched, its `paths` read.
    Extends,
    /// A file a config imports that is no code (JSON): its text is watched.
    Data,
    /// An HTML page: its text is watched when it holds a script.
    Page,
    /// A CI service's config ([`ci_file`]): the files its jobs' commands hand their tools are
    /// read as a `package.json` script's ([`crate::foreign_config::ci_read`], review 7 B2); its
    /// text is watched (review 8 B2').
    Ci,
    /// A shell script a command runs (`sh scripts/test.sh`): read as commands
    /// ([`crate::foreign_config::script_read`], review 8 Q1); its text is watched.
    Script,
    /// A Makefile a `make` run reads: its recipes are read as commands
    /// ([`crate::foreign_config::Makefile`], review 8 Q1); its text is watched.
    Make,
    /// A module a page loads, or one it imports at any depth, read for the HTML it may insert
    /// ([`Part::inserts_html`], review 8 B8, review 9 O5).
    Entry,
    /// A JSON file of no other kind ([`loose_json`]): a tool any repository command hands it to
    /// (a `justfile`'s recipe, a Taskfile's, a compose service's, a Dockerfile's, a hook's, a
    /// script's `execSync`) reads it as its config, so the text of one holding a key a resolver
    /// reads ([`resolution_keys`]) is watched: a config that maps a specifier to the module names
    /// it or its directory (review 9 Q2).
    Loose,
}

/// What one file the walk reads from disk adds to the world.
#[derive(Default)]
struct Part {
    /// The runs of its text, where watched.
    watched: Option<Arc<Index>>,
    loaded: Vec<String>,
    globs: Vec<String>,
    /// The names its code reads with no binding ([`FileFacts::globals`]).
    globals: Vec<String>,
    /// The alias keys and path patterns it declares (a config's `alias`, a manifest's `paths`
    /// or `imports`): what explains a specifier no package can have
    /// ([`crate::foreign_config::alias_covers`]).
    aliases: Vec<String>,
    /// A config's literal specifiers: the files it imports are read as configs too.
    imports: Vec<String>,
    /// A TypeScript config's `extends`, as written: each is read too ([`Kind::Extends`]).
    extends: Vec<String>,
    /// Code that names a bundler's package ([`crate::foreign_config::is_bundler`]): read as a
    /// config too.
    driver: bool,
    /// A `package.json`'s `name`: a config importing it imports a project file.
    package: Option<String>,
    /// Code a tool may read as its configuration ([`configurable`]).
    configurable: bool,
    /// An HTML page's scripts' `src`, as written: the modules it loads are entries.
    scripts: Vec<String>,
    /// The files a `package.json`'s scripts (or a CI config's jobs) hand a tool as its config or
    /// a runtime to run first ([`crate::foreign_config::Commands::configs`]), as written: each
    /// must be a config the walk reads.
    named: Vec<String>,
    /// The TypeScript configs its commands hand a tool ([`crate::foreign_config::Commands::tsconfigs`]),
    /// as written (from where [`Part::named`]'s are).
    named_tsconfigs: Vec<String>,
    /// The TypeScript configs a config hands a runner (Playwright's `tsconfig`), as written from
    /// its directory: each is read as one ([`Kind::Extends`], review 7 N2).
    tsconfigs: Vec<String>,
    /// The Jest presets it names by a package's name: the repository must hold no such package
    /// ([`World::walk`], review 7 N1).
    presets: Vec<String>,
    /// A CI config's directories its jobs change to, and the files it includes, as written from
    /// the root ([`crate::foreign_config::CiRead`]).
    directories: Vec<String>,
    includes: Vec<String>,
    /// The shell scripts and `make` runs its commands name, as written from where
    /// [`Part::named`]'s are ([`crate::foreign_config::Commands::scripts`], `makes`).
    scripts_run: Vec<String>,
    /// [`crate::foreign_config::Commands::maybe_scripts`]: read where found.
    maybe_scripts: Vec<String>,
    makes: Vec<crate::foreign_config::Make>,
    /// A Makefile's rules ([`Kind::Make`]).
    makefile: Option<Arc<crate::foreign_config::Makefile>>,
    /// A page (or a module it loads) whose text spells a dynamic `import` once decoded
    /// ([`spells_import`]): a module the page loads that inserts HTML opens the world (review 8
    /// B8).
    page_imports: bool,
    /// A module a page loads ([`Kind::Entry`]) that runs the scripts of the HTML it writes
    /// (`document.write`, `createContextualFragment`); or that inserts HTML (the `innerHTML`
    /// family), whose handlers run what the markup spells ([`html_sinks`]).
    writes_html: bool,
    inserts_html: bool,
    /// A module a page loads the graph does not hold ([`Kind::Entry`]): the specifiers it names,
    /// whose files it loads in turn (review 9 O5).
    entry_imports: Vec<String>,
}

/// A module the graph holds summaries only (no checks), read from disk.
struct Module {
    facts: Arc<FileFacts>,
    /// The specifiers it names (as for a file the graph does not hold).
    loaded: Vec<String>,
}

/// The graph's files a listing of `root` may hold (under it, outside `node_modules` and
/// `.git`), as a hash of their paths in order: a package's module the graph loads later moves
/// nothing the listing holds.
fn held_stamp<R: Resolver>(graph: &ModuleGraph<R>, root: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    for file in graph.files() {
        let Some(path) = graph.path(file) else {
            continue;
        };
        let Ok(below) = Path::new(path).strip_prefix(root) else {
            continue;
        };
        if below
            .components()
            .any(|part| matches!(part.as_os_str().to_str(), Some("node_modules" | ".git")))
        {
            continue;
        }
        path.hash(&mut hasher);
    }
    hasher.finish()
}

impl Disk {
    /// A change on disk at each of `paths`: the parts read there are read again; one that adds,
    /// removes or renames a file the walk may read, a directory or a link walks its repository
    /// again. A change below `node_modules` or `.git`, which the walk skips, walks nothing
    /// again; one under no repository walked walks them all again. Whether it dropped anything
    /// the walk read (a part, a module, a listing, a path it asked about): when not, no answer
    /// can move.
    fn changed(&mut self, paths: &[&str]) -> bool {
        let mut moved = false;
        {
            // Case aside: on a case-insensitive file system (macOS's, Windows') a command's
            // `makefile` or `Scripts/T.sh` reads the file the event names `Makefile` or
            // `scripts/t.sh` (review 9 R5). On a case-sensitive one, a part read again too many.
            let paths: FxHashSet<String> = paths.iter().map(|path| path.to_lowercase()).collect();
            let hit = |at: &Path| {
                at.to_str()
                    .is_none_or(|at| paths.contains(&at.to_lowercase()))
            };
            let before = self.parts.len();
            // A JSON file of no other kind that held no key a resolver reads and still holds
            // none (a table of data edited) moves nothing: its part stays (review 3's LSP cost).
            self.parts.retain(|(at, kind), part| {
                !hit(at)
                    || (*kind == Kind::Loose
                        && part.as_ref().is_some_and(|part| part.watched.is_none())
                        && Part::read(at, Kind::Loose, None)
                            .is_some_and(|part| part.watched.is_none()))
            });
            moved |= self.parts.len() != before;
            let before = self.probed.len();
            self.probed.retain(|at| !hit(at));
            moved |= self.probed.len() != before;
        }
        for &path in paths {
            let path = Path::new(path);
            moved |= self.modules.remove(path).is_some();
            // A path under no repository walked may name one of them another way (a link to
            // it, `/tmp` for `/private/tmp`): every repository is walked and read again.
            if !self.listings.keys().any(|root| path.starts_with(root)) {
                moved |= !self.listings.is_empty() || !self.parts.is_empty();
                self.listings.clear();
                self.parts.clear();
                continue;
            }
            let before = self.listings.len();
            self.listings.retain(|root, listing| {
                let Ok(below) = path.strip_prefix(root) else {
                    return true;
                };
                if below
                    .components()
                    .any(|part| matches!(part.as_os_str().to_str(), Some("node_modules" | ".git")))
                {
                    return true;
                }
                let Some(listing) = listing else {
                    // An open listing is walked again on any change.
                    return false;
                };
                let kind = std::fs::symlink_metadata(path).ok().map(|m| m.file_type());
                match kind {
                    // An edit of a file listed, or of one the walk never reads (but a file
                    // another compiler reads imports from, which opens the world, a JSON file,
                    // and a page by its text, which the walk now lists: the same test as the
                    // walk's, its whole text read, review 7 B1, review 9 R4).
                    Some(kind) if kind.is_file() => {
                        listing.files.contains_key(path)
                            || (Listing::kind(path).is_none()
                                && !Listing::opens(path, Some(root))
                                && !loose_json(path)
                                && markup_page(path) == Some(false))
                    }
                    // Gone: nothing listed was there.
                    None => {
                        !listing.files.contains_key(path)
                            && !listing.entries.contains(path)
                            && !listing.files.keys().any(|file| file.starts_with(path))
                    }
                    // A directory or a link, added or changed.
                    Some(_) => false,
                }
            });
            moved |= self.listings.len() != before;
        }
        moved
    }

    /// The part of the file at `path` of `kind`, read once (from the project's text when it
    /// holds one, `texts`).
    fn part(&mut self, path: &Path, kind: Kind, texts: TextOf<'_>) -> Option<Arc<Part>> {
        let key = (path.to_path_buf(), kind);
        if let Some(part) = self.parts.get(&key) {
            return part.clone();
        }
        let held = path
            .to_str()
            .and_then(|path| texts(&crate::resolve::normalize_path(path)));
        let part = Part::read(path, kind, held).map(Arc::new);
        self.parts.insert(key, part.clone());
        part
    }

    /// The project's text at each of `paths` edited (a file it holds): what the walk read of
    /// them is read again.
    fn forget(&mut self, paths: &[&str]) {
        if self.parts.is_empty() {
            return;
        }
        let paths: FxHashSet<&Path> = paths.iter().map(|path| Path::new(*path)).collect();
        self.parts
            .retain(|(at, _), _| !paths.contains(at.as_path()));
    }

    /// The module the graph holds summaries only at `path`, read once while its metadata
    /// stays.
    fn module(&mut self, path: &str) -> Option<Arc<Module>> {
        let key = Path::new(path);
        let now = stamp(key);
        if let Some((at, module)) = self.modules.get(key)
            && *at == now
            && now.is_some()
        {
            return module.clone();
        }
        let module = Module::read(path).map(Arc::new);
        self.modules
            .insert(key.to_path_buf(), (now, module.clone()));
        module
    }
}

impl Module {
    /// `None` when it does not parse or cannot be read: the world is open.
    fn read(path: &str) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let loaded = specifiers(path, &text)?;
        let read = disk_loads(path, &text)?;
        Some(Module {
            facts: Arc::new(FileFacts {
                watched: (!read.loads.closed || read.loads.evaluates).then_some(text),
                loads: read.loads,
                globals: read.globals,
                bundler_open: read.bundler_open,
                configurable: read.configurable,
                ..FileFacts::default()
            }),
            loaded,
        })
    }
}

/// Whether the cross-module props fact reads the file at `path` from disk when the project
/// does not hold it (a module, a config, a manifest, a page): a host reports an edit of one in
/// place to [`crate::Project::disk_changed`].
/// That includes a file that opens the world by its name (a Babel config), and any JSON file (a
/// TypeScript config another extends, a table a config imports).
/// And any file the walk may read as a page by its text ([`markup_page`]'s candidates: the
/// walk decides by reading it, review 7 B1).
pub fn reads_on_disk(path: &str) -> bool {
    let path = Path::new(path);
    // A shell script a command may run (review 8 Q1).
    let script = path
        .extension()
        .is_some_and(|extension| extension == "sh" || extension == "bash" || extension == "zsh");
    script
        || Listing::kind(path).is_some()
        || Listing::opens(path, None)
        || path
            .extension()
            .is_some_and(|extension| extension == "json" || extension == "jsonc")
        || path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| !markup_exempt(&name.to_ascii_lowercase()))
}

/// Whether the walk reads the file at `path` as a text (a config, a manifest, a page), even
/// when the project holds it: an edit of one moves what the walk read
/// ([`Cache::disk_changed`]).
pub(crate) fn reads_as_text(path: &str) -> bool {
    Listing::kind(Path::new(path)).is_some_and(|kind| kind != Kind::Code)
}

impl Listing {
    /// What the walk is to a file named as `path` is: `None` when it never reads it.
    fn kind(path: &Path) -> Option<Kind> {
        let name = path.file_name()?.to_str()?;
        let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
        let code = matches!(
            extension,
            "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts" | "tsrx"
        );
        if code && name.contains(".config.") {
            Some(Kind::Config)
        } else if code {
            Some(Kind::Code)
        } else if name == "package.json"
            || name == "deno.json"
            || name == "deno.jsonc"
            || name == "import_map.json"
            || ((name.starts_with("tsconfig") || name.starts_with("jsconfig"))
                && name.ends_with(".json"))
        {
            Some(Kind::Manifest)
        } else if PAGE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()) {
            Some(Kind::Page)
        } else if ci_file(path) {
            Some(Kind::Ci)
        } else {
            None
        }
    }

    /// Whether the file at `path` opens the world by its name: one another compiler reads
    /// imports from (`.mdx`, `.astro`, `.vue`, `.svelte`, `.marko`), or a Babel config
    /// (`.babelrc`, `.babelrc.*`, `babel.config.*`: Babel is detected, never modelled; checked
    /// before the code extensions, so `.babelrc.js` is one).
    fn opens(path: &Path, root: Option<&Path>) -> bool {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return false;
        };
        let below = root.map(|root| path.strip_prefix(root).unwrap_or(path));
        name == ".babelrc"
            || name.starts_with(".babelrc.")
            || name.starts_with("babel.config.")
            || name.rsplit_once('.').is_some_and(|(_, extension)| {
                matches!(
                    extension.to_ascii_lowercase().as_str(),
                    "mdx" | "astro" | "vue" | "svelte" | "marko"
                    // Page templates that write no `<script` tag (review 6 B4).
                    | "pug" | "jade" | "haml" | "slim"
                )
            })
            || (Listing::kind(path).is_none()
                && (unread_config(below, name)
                    || unrecognised_ci(path, &name.to_ascii_lowercase())))
    }

    /// One walk of the directories under `root` (but `node_modules` and `.git`), reading
    /// none of its files; `None` when the world is open whatever the module.
    fn walk(root: &Path, held: u64) -> Option<Self> {
        let mut listing = Listing {
            held,
            files: FxHashMap::default(),
            sorted: Vec::new(),
            entries: FxHashSet::default(),
            links: Vec::new(),
        };
        let canonical = std::fs::canonicalize(root).ok()?;
        if nested(root) || nested(&canonical) {
            return None;
        }
        // The directories are read on every core (the listing is the walk's largest cost on a
        // cold run): each entry decides the same as it would read alone, and any entry that
        // opens the world opens it whatever the others give, so the listing (sorted below) and
        // `None` are the same as one thread's walk.
        let found = Listing::read_directories(root, &canonical, crate::store::threads())?;
        let Found {
            files,
            entries,
            mut links,
        } = found;
        links.sort_unstable();
        listing.links = links;
        listing.entries = entries.into_iter().collect();
        listing.files = files.into_iter().collect();
        listing.sorted = listing
            .files
            .iter()
            .map(|(path, &kind)| (path.clone(), kind))
            .collect();
        listing.sorted.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        Some(listing)
    }
}

/// The entries the walk's threads found ([`Listing::walk`]), in no order.
#[derive(Default)]
struct Found {
    files: Vec<(PathBuf, Kind)>,
    entries: Vec<PathBuf>,
    links: Vec<PathBuf>,
}

/// The directories left to read by [`Listing::read_directories`]'s threads.
struct Queue {
    directories: Vec<PathBuf>,
    /// The directories being read.
    reading: usize,
    /// An entry opened the world: every thread stops.
    open: bool,
    found: Found,
}

impl Listing {
    /// Reads every directory under `root` (canonical: `canonical`) but `node_modules` and
    /// `.git`, on `threads` threads; `None` when an entry opens the world. The entries come in
    /// no order (the caller sorts what it keeps in order).
    fn read_directories(root: &Path, canonical: &Path, threads: usize) -> Option<Found> {
        let queue = Mutex::new(Queue {
            directories: vec![root.to_path_buf()],
            reading: 0,
            open: false,
            found: Found::default(),
        });
        let more = std::sync::Condvar::new();
        let work = || {
            solid_kernel::work::counted(|| {
                loop {
                    let directory = {
                        let mut queue = queue
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        loop {
                            if queue.open || (queue.directories.is_empty() && queue.reading == 0) {
                                more.notify_all();
                                return;
                            }
                            if let Some(directory) = queue.directories.pop() {
                                queue.reading += 1;
                                break directory;
                            }
                            queue = more
                                .wait(queue)
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                        }
                    };
                    // A panic stops every thread (none waits for a directory that never comes) and
                    // goes on to the caller.
                    let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        Listing::directory(root, canonical, &directory)
                    }));
                    let mut queue = queue
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    queue.reading -= 1;
                    let read = match read {
                        Ok(read) => read,
                        Err(panic) => {
                            queue.open = true;
                            more.notify_all();
                            drop(queue);
                            std::panic::resume_unwind(panic);
                        }
                    };
                    match read {
                        Some((found, directories)) => {
                            queue.directories.extend(directories);
                            queue.found.files.extend(found.files);
                            queue.found.entries.extend(found.entries);
                            queue.found.links.extend(found.links);
                        }
                        None => queue.open = true,
                    }
                    more.notify_all();
                }
            })
            .0
        };
        let units: u64 = if threads <= 1 {
            work()
        } else {
            std::thread::scope(|scope| {
                let workers: Vec<_> = (1..threads)
                    .map(|_| {
                        std::thread::Builder::new()
                            .spawn_scoped(scope, work)
                            .expect("a worker thread")
                    })
                    .collect();
                let here = work();
                here + workers
                    .into_iter()
                    .map(|worker| {
                        worker
                            .join()
                            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                    })
                    .sum::<u64>()
            })
        };
        solid_kernel::work::add(units as usize);
        let queue = queue
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (!queue.open).then_some(queue.found)
    }

    /// One directory's entries (and the directories under it to read); `None` when one opens
    /// the world.
    fn directory(root: &Path, canonical: &Path, directory: &Path) -> Option<(Found, Vec<PathBuf>)> {
        let mut found = Found::default();
        let mut directories = Vec::new();
        for entry in std::fs::read_dir(directory).ok()? {
            solid_kernel::work::tick();
            let entry = entry.ok()?;
            let kind = entry.file_type().ok()?;
            let name = entry.file_name();
            let name = name.to_str()?;
            if kind.is_symlink() {
                // A link named as a text the walk reads (a config, a manifest, a page) or as
                // one that opens the world: its target, read under its own name, is not read
                // as one. Open.
                if Listing::opens(&entry.path(), Some(root))
                    || Listing::kind(&entry.path()).is_some_and(|kind| kind != Kind::Code)
                {
                    return None;
                }
                // A link within the repository names what the walk reads anyway, under a
                // second path: the module must not be under it. One out of it may bring in
                // anything.
                let target = std::fs::canonicalize(entry.path()).ok()?;
                if !target.starts_with(canonical) {
                    return None;
                }
                found.links.push(target);
                found.entries.push(entry.path());
                continue;
            }
            if kind.is_dir() {
                if name != "node_modules" && name != ".git" {
                    found.entries.push(entry.path());
                    directories.push(entry.path());
                }
                continue;
            }
            let path = entry.path();
            if Listing::opens(&path, Some(root)) {
                return None;
            }
            if let Some(kind) = Listing::kind(&path) {
                found.files.push((path, kind));
            } else if loose_json(&path) {
                found.files.push((path, Kind::Loose));
            } else if markup_page(&path)? {
                found.files.push((path, Kind::Page));
            }
        }
        Some((found, directories))
    }
}

/// Whether the file at `path` is a CI service's config, by its name: GitLab's, Travis's, Azure
/// Pipelines', Bitbucket's, Drone's, Woodpecker's, AppVeyor's, Cirrus's, Codemagic's, Cloud
/// Build's, CodeBuild's, Bitrise's, Gitpod's tasks, a Jenkinsfile (`Jenkinsfile`,
/// `Jenkinsfile.*`, `*.jenkinsfile`), and any YAML file under a directory CI services read
/// ([`CI_DIRECTORIES`]: GitHub's, Gitea's and Forgejo's `workflows` and actions, CircleCI's,
/// Buildkite's, Tekton's, …). Its jobs run the repository's tools, and may hand them a config
/// (review 7 B2, review 8 B3).
fn ci_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    let yaml = lower.ends_with(".yml") || lower.ends_with(".yaml");
    matches!(
        lower.as_str(),
        ".gitlab-ci.yml"
            | ".gitlab-ci.yaml"
            | ".travis.yml"
            | "azure-pipelines.yml"
            | "azure-pipelines.yaml"
            | "bitbucket-pipelines.yml"
            | ".drone.yml"
            | ".drone.yaml"
            | ".woodpecker.yml"
            | ".woodpecker.yaml"
            | "appveyor.yml"
            | ".appveyor.yml"
            | ".cirrus.yml"
            | "codemagic.yaml"
            | "codemagic.yml"
            | "cloudbuild.yaml"
            | "cloudbuild.yml"
            | "buildspec.yml"
            | "buildspec.yaml"
            | "bitrise.yml"
            | ".gitpod.yml"
            | "wercker.yml"
            | ".semaphore.yml"
    ) || jenkinsfile(&lower)
        || (yaml && in_ci_directory(path))
}

/// The directories whose YAML files CI services read as jobs: workflows (GitHub's, Gitea's,
/// Forgejo's, any `workflows`), actions' metadata, and the services' own directories.
const CI_DIRECTORIES: [&str; 18] = [
    "workflows",
    ".github",
    ".gitea",
    ".forgejo",
    ".gitlab",
    ".circleci",
    ".buildkite",
    ".woodpecker",
    ".drone",
    ".tekton",
    "tekton",
    ".semaphore",
    ".azure-pipelines",
    ".azuredevops",
    ".pipelines",
    "pipelines",
    ".ci",
    ".harness",
];

/// Whether `path` is under a directory CI services read ([`CI_DIRECTORIES`]).
fn in_ci_directory(path: &Path) -> bool {
    path.parent().is_some_and(|directory| {
        directory.components().any(|part| {
            part.as_os_str()
                .to_str()
                .is_some_and(|part| CI_DIRECTORIES.contains(&part.to_ascii_lowercase().as_str()))
        })
    })
}

/// Whether a file named `lower` (lowercase) is Jenkins' pipeline: `Jenkinsfile`,
/// `Jenkinsfile.<variant>`, `<variant>.jenkinsfile`.
fn jenkinsfile(lower: &str) -> bool {
    lower == "jenkinsfile" || lower.starts_with("jenkinsfile.") || lower.ends_with(".jenkinsfile")
}

/// Whether a file the walk does not read (at `path`, named `lower`, lowercase) looks like a CI
/// service's config it does not recognise ([`ci_file`]): a Groovy file (Jenkins' shared
/// pipelines), a file whose name speaks of Jenkins or a pipeline, or one in a `workflows`
/// directory that is no YAML. Its jobs may hand a tool a config: the world is open (review 8
/// B3).
fn unrecognised_ci(path: &Path, lower: &str) -> bool {
    let extension = lower
        .rsplit_once('.')
        .map_or("", |(_, extension)| extension);
    if INERT_EXTENSIONS.contains(&extension) {
        return false;
    }
    extension == "groovy"
        || extension == "gvy"
        || lower.contains("jenkins")
        || lower.contains("pipeline")
        || path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|directory| directory.eq_ignore_ascii_case("workflows"))
}

/// The extensions of the files the walk reads as pages ([`Kind::Page`]): HTML, and the
/// templates a server renders as HTML (a backend's page that loads the dev server's modules:
/// Vite's backend integration, review 6 B4).
const PAGE_EXTENSIONS: [&str; 41] = [
    "html",
    "htm",
    "shtml",
    "shtm",
    "xhtml",
    "xht",
    "php",
    "phtml",
    "php3",
    "php4",
    "php5",
    "erb",
    "rhtml",
    "gohtml",
    "tmpl",
    "tpl",
    "twig",
    "njk",
    "nunjucks",
    "hbs",
    "handlebars",
    "mustache",
    "ejs",
    "eta",
    "liquid",
    "jinja",
    "jinja2",
    "j2",
    "cshtml",
    "vbhtml",
    "razor",
    "jsp",
    "jspx",
    "aspx",
    "ascx",
    "vm",
    "ftl",
    "eex",
    "heex",
    "edge",
    "cfm",
];

/// Whether a file of no kind the walk lists (at `path`) is a page by its text: it holds a
/// `<script` tag (case aside) and its extension is neither inert ([`INERT_EXTENSIONS`]) nor
/// a data format's (JSON, YAML, TOML), which no server renders as a page (review 6 B4: a page
/// of any other extension may load the module), and it is text: a NUL byte in its first 8 KiB
/// marks a binary file (git's test: audio samples, archives), which is no page. `None` when it
/// cannot be read (open).
///
/// A text that mentions Babel and holds markup (a tag or a comment: `<!-- Babel -->`) is a page
/// too, which opens the world as a listed page that mentions Babel does (review 7).
fn markup_page(path: &Path) -> Option<bool> {
    use std::io::Read;
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    if markup_exempt(&name) {
        return Some(false);
    }
    let mut file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.by_ref().take(8192).read_to_end(&mut bytes).ok()?;
    if bytes.contains(&0) {
        return Some(false);
    }
    file.read_to_end(&mut bytes).ok()?;
    Some(
        holds_script_tag(&bytes)
            || (bytes
                .windows(5)
                .any(|window| window.eq_ignore_ascii_case(b"babel"))
                && holds_markup(&bytes)),
    )
}

/// Whether a file named `lower` (lowercase) is never a page by its text ([`markup_page`]): its
/// extension is inert ([`INERT_EXTENSIONS`]), a data format's (JSON, YAML, TOML) or a binary
/// format's.
fn markup_exempt(lower: &str) -> bool {
    let extension = lower
        .rsplit_once('.')
        .map_or("", |(_, extension)| extension);
    INERT_EXTENSIONS.contains(&extension)
        || matches!(
            extension,
            "json" | "jsonc" | "json5" | "yaml" | "yml" | "toml"
                // Binary formats (read no further than their name).
                | "flac" | "aif" | "aiff" | "opus" | "aac" | "wma" | "mkv" | "avi" | "bin"
                | "exe" | "dll" | "so" | "dylib" | "a" | "o" | "jar" | "class" | "db"
                | "sqlite" | "psd" | "glb" | "7z" | "rar" | "xz" | "bz2" | "zst" | "br"
        )
}

/// Whether `bytes` hold HTML markup: a comment (`<!--`) or a tag (`<` then a letter, or `</`).
fn holds_markup(bytes: &[u8]) -> bool {
    bytes.windows(2).any(|pair| {
        pair[0] == b'<' && (pair[1].is_ascii_alphabetic() || pair[1] == b'/' || pair[1] == b'!')
    })
}

/// Whether `bytes` spell `<script` (case aside).
fn holds_script_tag(bytes: &[u8]) -> bool {
    bytes.iter().enumerate().any(|(at, &byte)| {
        byte == b'<'
            && bytes
                .get(at + 1..at + 7)
                .is_some_and(|tag| tag.eq_ignore_ascii_case(b"script"))
    })
}

impl Part {
    /// The part of a listed file (`path`, of `kind`, its text `held` when the project holds
    /// one); `None` when it opens the world.
    fn read(path: &Path, kind: Kind, held: Option<String>) -> Option<Self> {
        let project_holds = held.is_some();
        let Some(text) = held.or_else(|| std::fs::read_to_string(path).ok()) else {
            // A file the walk cannot read may name the module.
            return None;
        };
        let name = path.file_name()?.to_str()?;
        let typescript = name.starts_with("tsconfig") || name.starts_with("jsconfig");
        match kind {
            Kind::Page => page_part(&text),
            Kind::Code => Part::code(path.to_str()?, text),
            // A config whose plugins or aliases may add a way to the module the graph does not
            // see ([`crate::foreign_config`]): `None`. What it imports is a config too (an
            // inert tool's aside: its imports never reach the app's build).
            Kind::Config | Kind::Selected => {
                let read = crate::foreign_config::config_read(
                    path.to_str()?,
                    &text,
                    kind == Kind::Selected,
                )?;
                Some(Part {
                    aliases: read.keys,
                    presets: read.presets,
                    tsconfigs: read.tsconfigs,
                    imports: if kind == Kind::Config && crate::foreign_config::inert(name) {
                        Vec::new()
                    } else {
                        specifiers(path.to_str()?, &text)?
                    },
                    watched: Some(Arc::new(Index::with_strings(&text, &read.strings))),
                    ..Part::default()
                })
            }
            Kind::Manifest if crate::foreign_config::manifest_opens(name, &text) => None,
            Kind::Manifest => {
                let mut commands = crate::foreign_config::Commands::default();
                if name == "package.json" {
                    commands = crate::foreign_config::manifest_named_configs(&text);
                    commands
                        .presets
                        .extend(crate::foreign_config::manifest_presets(&text));
                }
                // A config handed inline is not read; one whose path is not known is not found.
                if commands.inline || commands.unknown {
                    return None;
                }
                let (scripts_run, maybe_scripts) = unwritten(&mut commands)?;
                Some(Part {
                    named: commands.configs,
                    named_tsconfigs: commands.tsconfigs,
                    presets: commands.presets,
                    scripts_run,
                    maybe_scripts,
                    makes: commands.makes,
                    aliases: crate::foreign_config::manifest_aliases(name, &text),
                    extends: if typescript {
                        crate::foreign_config::tsconfig_extends(&text)
                    } else {
                        Vec::new()
                    },
                    package: (name == "package.json")
                        .then(|| serde_json::from_str::<serde_json::Value>(&text).ok())
                        .flatten()
                        .and_then(|manifest| {
                            manifest
                                .get("name")
                                .and_then(serde_json::Value::as_str)
                                .map(str::to_owned)
                        }),
                    watched: Some(Arc::new(json_index(&text)?)),
                    ..Part::default()
                })
            }
            Kind::Ci => {
                let mut read = crate::foreign_config::ci_read(&text)?;
                if read.commands.inline || read.commands.unknown {
                    return None;
                }
                let (scripts_run, maybe_scripts) = unwritten(&mut read.commands)?;
                Some(Part {
                    named: read.commands.configs,
                    named_tsconfigs: read.commands.tsconfigs,
                    presets: read.commands.presets,
                    scripts_run,
                    maybe_scripts,
                    makes: read.commands.makes,
                    directories: read.directories,
                    includes: read.includes,
                    // What its jobs hand a tool inline may name the module (review 8 B2').
                    watched: Some(Arc::new(Index::of(&text))),
                    ..Part::default()
                })
            }
            Kind::Script => {
                // A file run by its path whose first line names no shell (`#!/usr/bin/env
                // node`, a binary): its code is not read. Open.
                if let Some(interpreter) =
                    text.lines().next().and_then(|line| line.strip_prefix("#!"))
                    && !interpreter
                        .split(['/', ' ', '\t'])
                        .any(|word| matches!(word, "sh" | "bash" | "zsh" | "dash" | "ksh" | "ash"))
                {
                    return None;
                }
                if text.contains('\0') {
                    return None;
                }
                let mut commands = crate::foreign_config::script_read(&text)?;
                if commands.inline || commands.unknown {
                    return None;
                }
                let (scripts_run, maybe_scripts) = unwritten(&mut commands)?;
                Some(Part {
                    named: commands.configs,
                    named_tsconfigs: commands.tsconfigs,
                    presets: commands.presets,
                    scripts_run,
                    maybe_scripts,
                    makes: commands.makes,
                    watched: Some(Arc::new(Index::of(&text))),
                    ..Part::default()
                })
            }
            Kind::Make => Some(Part {
                makefile: Some(Arc::new(crate::foreign_config::Makefile::read(&text)?)),
                watched: Some(Arc::new(Index::of(&text))),
                ..Part::default()
            }),
            Kind::Entry => {
                let (writes_html, inserts_html) = html_sinks(&text);
                Some(Part {
                    writes_html,
                    inserts_html,
                    page_imports: inserts_html && spells_import(&text),
                    // A module the graph holds: its imports are the graph's.
                    entry_imports: if project_holds {
                        Vec::new()
                    } else {
                        specifiers(path.to_str()?, &text)?
                    },
                    ..Part::default()
                })
            }
            Kind::Loose
                if !name.to_ascii_lowercase().ends_with(".json5") && !resolution_keys(&text) =>
            {
                Some(Part::default())
            }
            // A capture (`$1`) or a wildcard (`*`) inside a name may build the module's name
            // from a specifier that does not spell it (`"^ui-(o)$": "<rootDir>/src/R$1w.jsx"`):
            // no name to watch for. Open.
            Kind::Loose
                if (text.contains('*') || text.contains('$'))
                    && crate::foreign_config::parse_jsonc(&text)
                        .is_none_or(|value| builds_names(&value)) =>
            {
                None
            }
            Kind::Loose => Some(Part {
                watched: Some(Arc::new(json_index(&text)?)),
                ..Part::default()
            }),
            Kind::Extends => Some(Part {
                aliases: crate::foreign_config::manifest_aliases("tsconfig.json", &text),
                extends: crate::foreign_config::tsconfig_extends(&text),
                watched: Some(Arc::new(json_index(&text)?)),
                ..Part::default()
            }),
            Kind::Data => Some(Part {
                watched: Some(Arc::new(json_index(&text)?)),
                ..Part::default()
            }),
        }
    }

    /// A code file the walk reads from disk (`path`, `text`): what it names as modules must not
    /// be the module (its text may hold another copy of the module's code: a bundle). Where
    /// that is not read whole (a computed name, code run from a string, no parse), its text.
    fn code(path: &str, text: String) -> Option<Self> {
        let mut part = Part {
            configurable: true,
            ..Part::default()
        };
        let read = specifiers(path, &text).map(|named| part.loaded.extend(named));
        part.driver = part
            .loaded
            .iter()
            .any(|specifier| crate::foreign_config::is_bundler(specifier));
        match read.and_then(|()| disk_loads(path, &text)) {
            Some(read) => {
                if read.bundler_open {
                    return None;
                }
                part.globs.extend(read.loads.globs.iter().cloned());
                part.loaded.extend(read.loads.loaded.iter().cloned());
                part.globals = read.globals;
                part.configurable = read.configurable;
                if read.loads.closed && !read.loads.evaluates {
                    return Some(part);
                }
            }
            // Not parsed: what it reads with no binding is not known; every word of its text
            // may be one ([`World::globals`]).
            None => part.globals = words(&text),
        }
        part.watched = Some(Arc::new(Index::of(&text)));
        Some(part)
    }
}

/// The scripts a text's commands run ([`crate::foreign_config::Commands::scripts`], and the
/// ones read where found: `maybe_scripts`) but the ones its commands write from a text the walk
/// reads (`written`: `cat > run.sh <<EOF`, `echo "…" > run.sh`): the text written is the text's
/// own, read with it. `None` (open) when one runs a file its commands write from a text the walk
/// does not read (`cp`, `cat a > run.sh`: `written_opaque`, review 9 R3).
fn unwritten(commands: &mut crate::foreign_config::Commands) -> Option<(Vec<String>, Vec<String>)> {
    let cleaned = |path: &str| clean(Path::new(path));
    let written: Vec<PathBuf> = commands.written.iter().map(|path| cleaned(path)).collect();
    let opaque: Vec<PathBuf> = commands
        .written_opaque
        .iter()
        .map(|path| cleaned(path))
        .collect();
    let keep = |scripts: Vec<String>| -> Option<Vec<String>> {
        let mut kept = Vec::new();
        for script in scripts {
            let at = cleaned(&script);
            if opaque.contains(&at) {
                return None;
            }
            if !written.contains(&at) {
                kept.push(script);
            }
        }
        Some(kept)
    };
    Some((
        keep(std::mem::take(&mut commands.scripts))?,
        keep(std::mem::take(&mut commands.maybe_scripts))?,
    ))
}

/// Whether a JSON file of no other kind ([`Kind::Loose`]) is a file a tool may read as its
/// config whose keys may move a module: one names a key a resolver, a transform or a runner
/// reads (Jest's `moduleNameMapper`, `roots`, `transform`, `preset`, `projects`, setup files;
/// TypeScript's `compilerOptions`, `paths`, `extends`; a bundler's `resolve`, `alias`,
/// `entry`, `plugins`; an import map's `imports`, `scopes`; SWC's `jsc`) as a key of its
/// top-level object, where each tool reads its options (a JSON5 text: any). A table of data with
/// none of them there moves no module, whatever tool reads it.
fn resolution_keys(text: &str) -> bool {
    const KEYS: [&str; 31] = [
        "moduleNameMapper",
        "modulePaths",
        "moduleDirectories",
        "roots",
        "rootDir",
        "resolver",
        "transform",
        "preset",
        "projects",
        "setupFiles",
        "setupFilesAfterEnv",
        "globalSetup",
        "globalTeardown",
        "testEnvironment",
        "snapshotResolver",
        "haste",
        "compilerOptions",
        "paths",
        "baseUrl",
        "extends",
        "rootDirs",
        "references",
        "resolve",
        "alias",
        "entry",
        "plugins",
        "presets",
        "imports",
        "scopes",
        "jsc",
        "overrides",
    ];
    // One pass: a key of the top-level object (depth 1, a string followed by a `:`); a key
    // nested deeper is data's (`{ "items": [{ "preset": … }] }`), no tool's option.
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            b'"' => {
                let start = at + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end] != b'"' {
                    end += if bytes[end] == b'\\' { 2 } else { 1 };
                }
                if depth == 1
                    && let Some(key) = bytes.get(start..end)
                    && KEYS.iter().any(|name| name.as_bytes() == key)
                    && bytes
                        .get(end + 1..)
                        .and_then(|rest| rest.iter().find(|byte| !byte.is_ascii_whitespace()))
                        == Some(&b':')
                {
                    return true;
                }
                at = end;
            }
            _ => {}
        }
        at += 1;
    }
    false
}

/// Whether a JSON value's strings (not its keys: a mapper's regular expressions) hold a
/// capture (`$1`) or a wildcard (`*`, `**`) inside a name: one not a whole path segment, or a
/// segment's stem (`<rootDir>/src/$1`, `../lib/*`, `src/*.ts` spell no name; `R$1w.jsx` does).
fn builds_names(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::String(text) => {
            let bytes = text.as_bytes();
            let mut at = 0;
            while at < bytes.len() {
                let width = match bytes[at] {
                    b'$' if bytes.get(at + 1).is_some_and(u8::is_ascii_digit) => {
                        1 + bytes[at + 1..]
                            .iter()
                            .take_while(|byte| byte.is_ascii_digit())
                            .count()
                    }
                    b'*' => bytes[at..].iter().take_while(|byte| **byte == b'*').count(),
                    _ => {
                        at += 1;
                        continue;
                    }
                };
                let before = at.checked_sub(1).map(|before| bytes[before]);
                let after = bytes.get(at + width).copied();
                if !matches!(before, None | Some(b'/' | b'\\'))
                    || !matches!(after, None | Some(b'/' | b'\\' | b'.'))
                {
                    return true;
                }
                at += width;
            }
            false
        }
        serde_json::Value::Array(items) => items.iter().any(builds_names),
        serde_json::Value::Object(map) => map.values().any(builds_names),
        _ => false,
    }
}

/// Whether the file at `path` (of no other kind) is a JSON file the walk lists as
/// [`Kind::Loose`]: `.json`, `.jsonc`, `.json5`, but a package manager's lockfile (written by
/// it, read as no tool's config).
fn loose_json(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    (lower.ends_with(".json") || lower.ends_with(".jsonc") || lower.ends_with(".json5"))
        && !matches!(
            lower.as_str(),
            "package-lock.json" | "npm-shrinkwrap.json" | "bun.lock.json" | "deno.lock"
        )
}

/// The [`Index`] of a JSON text the walk watches (a manifest, a TypeScript config, a table a
/// config imports): a `\u` escape spells a name the raw text does not (`"\u0052ow"`), so a
/// text holding one is indexed with its strings decoded (keys and values); `None` (open) when
/// such a text does not parse (review 5 N2).
fn json_index(text: &str) -> Option<Index> {
    if !text.contains("\\u") {
        return Some(Index::of(text));
    }
    let value = crate::foreign_config::parse_jsonc(text)?;
    let mut found = Vec::new();
    json_strings(&value, &mut found);
    Some(Index::with_strings(text, &found))
}

/// Every string of a JSON value, keys and values, decoded.
fn json_strings(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(string) => out.push(string.clone()),
        serde_json::Value::Array(items) => {
            for item in items {
                json_strings(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                out.push(key.clone());
                json_strings(item, out);
            }
        }
        _ => {}
    }
}

/// Whether a file the walk does not read (no code, manifest or page: at `path`, named `name`)
/// may be a tool's configuration: *default-deny* for every other file (review 5 P2: a
/// `jest.config.json`'s `moduleNameMapper` maps a specifier to the module, and no text the walk
/// reads names it). A file a tool may find by its name (a dotfile, a name holding `config` or
/// `conf.` or whose stem ends in `rc`, or one of [`TOOL_FILES`]) opens the world, unless it is
/// a known inert one ([`inert_other`]) or sits in a directory only editors, CI services and
/// release tools read ([`INERT_DIRECTORIES`]). Any other file (an asset, a document, another
/// language's source, a table of data, a lockfile) is no tool's config by its name: a config
/// that imports it is read ([`Kind::Data`]), and a `package.json` script naming it as a config
/// opens the world. `below` is the file's path under the walk's root: a directory above the root
/// is no part of the repository (a checkout under `~/.cargo` or `…/test-results`, review 6 B5);
/// `None` (no root known) reads no directory as inert.
fn unread_config(below: Option<&Path>, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let (stem, extension) = match lower.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, extension),
        _ => (lower.as_str(), ""),
    };
    if INERT_EXTENSIONS.contains(&extension) {
        return false;
    }
    let named = lower.starts_with('.')
        || lower.contains("config")
        || lower.contains("conf.")
        || stem.ends_with("rc")
        || TOOL_FILES.contains(&lower.as_str());
    named
        && !inert_other(&lower, stem)
        && !below.and_then(Path::parent).is_some_and(|directory| {
            directory.components().any(|part| {
                part.as_os_str()
                    .to_str()
                    .is_some_and(|part| INERT_DIRECTORIES.contains(&part))
            })
        })
}

/// The extensions of files no tool reads as a configuration that may move a module: images,
/// fonts, media, documents, stylesheets, archives, source maps, lockfiles, logs, shaders,
/// shell scripts (read where a command the walk reads runs one, review 8 Q1), markup data and
/// other languages' sources.
const INERT_EXTENSIONS: [&str; 74] = [
    "png",
    "jpg",
    "jpeg",
    "gif",
    "webp",
    "avif",
    "ico",
    "bmp",
    "tif",
    "tiff",
    "svg",
    "icns",
    "woff",
    "woff2",
    "ttf",
    "otf",
    "eot",
    "mp3",
    "mp4",
    "webm",
    "wav",
    "ogg",
    "m4a",
    "mov",
    "pdf",
    "zip",
    "gz",
    "tgz",
    "age",
    "md",
    "markdown",
    "txt",
    "rst",
    "adoc",
    "css",
    "scss",
    "sass",
    "less",
    "styl",
    "map",
    "lock",
    "lockb",
    "snap",
    "csv",
    "tsv",
    "jsonl",
    "xml",
    "wasm",
    "glsl",
    "frag",
    "vert",
    "sh",
    "ps1",
    "bat",
    "log",
    "patch",
    "diff",
    "tsbuildinfo",
    "rs",
    "go",
    "py",
    "rb",
    "java",
    "kt",
    "swift",
    "c",
    "h",
    "cc",
    "cpp",
    "hpp",
    "cs",
    "zig",
    "jl",
    "nix",
];

/// The names of files a tool reads by name that hold no `config`, `conf.` or `rc`: Vitest's
/// workspace, Bun's, Cloudflare's, Nx's, Angular's, nodemon's and Cypress's configs, Jest's preset.
const TOOL_FILES: [&str; 19] = [
    // A package's Jest preset (`preset: "@org/jest"` reads `jest-preset.json` at its root: a
    // workspace package's is under the repository, review 6 B2).
    "jest-preset.json",
    "vitest.workspace.json",
    "vitest.workspace.jsonc",
    "vitest.workspace.yaml",
    "vitest.workspace.yml",
    "vitest.projects.json",
    "bunfig.toml",
    "wrangler.toml",
    "wrangler.json",
    "wrangler.jsonc",
    "project.json",
    "workspace.json",
    "angular.json",
    "nodemon.json",
    "cypress.json",
    "parcel.json",
    "snowpack.json",
    "rspack.json",
    "rsbuild.json",
];

/// The directories whose files only editors, CI services, version control, Cargo and release
/// tools read (a hidden one: no build tool's config is looked for there).
const INERT_DIRECTORIES: [&str; 14] = [
    ".github",
    ".gitlab",
    ".circleci",
    ".idea",
    ".vscode",
    ".fleet",
    ".zed",
    ".devcontainer",
    ".changeset",
    ".husky",
    ".cargo",
    ".turbo",
    ".vercel",
    "test-results",
];

/// Whether a file found by a tool's name (`lower`, its stem `stem`) is a tool's known to move
/// no module: version control, editors, package managers' settings, environment files (read
/// by code as strings), linters, formatters, commit, review and release tools, deploy hosts
/// (their build command is an accepted premise) and app shells (Tauri, Capacitor).
fn inert_other(lower: &str, stem: &str) -> bool {
    const DOTFILES: [&str; 40] = [
        // A `.git` file: a worktree's or a submodule's pointer to its repository (review 6 N6).
        ".git",
        ".eslintcache",
        ".firebaserc",
        ".sentryclirc",
        ".gitignore",
        ".gitattributes",
        ".gitkeep",
        ".gitmodules",
        ".keep",
        ".mailmap",
        ".npmignore",
        ".prettierignore",
        ".eslintignore",
        ".stylelintignore",
        ".dockerignore",
        ".vercelignore",
        ".gcloudignore",
        ".assetsignore",
        ".editorconfig",
        ".nvmrc",
        ".node-version",
        ".tool-versions",
        ".python-version",
        ".ruby-version",
        ".npmrc",
        ".yarnrc",
        ".yarnrc.yml",
        ".ds_store",
        ".nojekyll",
        ".htaccess",
        ".browserslistrc",
        ".watchmanconfig",
        ".flowconfig",
        ".gitpod.yml",
        ".envrc",
        ".mcp.json",
        ".cargo_vcs_info.json",
        ".last-run.json",
        ".corpus-complete",
        ".stackblitzrc",
    ];
    // Tools whose configs (`.<tool>rc*`, `<tool>.config.json`, `.<tool>.json`, `<tool>.*`)
    // lint, format, spell-check, review, release, deploy or wrap the app: none resolves a
    // module for a build or a test.
    const TOOLS: [&str; 33] = [
        "prettier",
        "eslint",
        "stylelint",
        "markdownlint",
        "lintstaged",
        "lint-staged",
        "commitlint",
        "cspell",
        "renovate",
        "biome",
        "dprint",
        "oxlint",
        "oxfmt",
        "rustfmt",
        "release-it",
        "release-please",
        "release-please-config",
        "versionrc",
        "czrc",
        "huskyrc",
        "all-contributorsrc",
        "remarkrc",
        "textlintrc",
        "ncurc",
        "coderabbit",
        "codecov",
        "pre-commit-config",
        "lighthouserc",
        "clean-package",
        "tauri",
        "capacitor",
        "vercel",
        "netlify",
    ];
    let bare = stem.trim_start_matches('.');
    DOTFILES.contains(&lower)
        || lower == ".env"
        || lower.starts_with(".env.")
        || lower.starts_with(".dev.vars")
        || TOOLS.iter().any(|tool| {
            bare == *tool
                || bare.starts_with(&format!("{tool}rc"))
                || bare.starts_with(&format!("{tool}."))
                || bare.starts_with(&format!("{tool}-"))
        })
}

/// What the walk of one repository found, for any module in it.
struct World {
    /// The runs of the texts that must not name the module ([`Index`]): files the graph does
    /// not hold, configs and manifests, and project files that may load a module by a name the
    /// graph does not see; and of the specifiers project files load by name outside their
    /// imports (`require`, mocks) or the resolver left outside the project.
    index: Arc<Index>,
    /// The specifiers' runs ([`World::index`]'s second part, built with each world).
    specifiers: Index,
    /// Every `import.meta.glob` pattern of a project file.
    globs: Vec<String>,
    /// The packages the value imports the resolver left outside the project name.
    packages: FxHashSet<String>,
    /// The names some code file reads with no binding: an import a build tool adds (an
    /// auto-import plugin) may bind one to the module's export.
    globals: FxHashSet<String>,
    /// The targets of the symbolic links under the root, canonical (all within it).
    links: Vec<PathBuf>,
    /// [`World::closed_for`]'s answers, by module.
    closed: Mutex<FxHashMap<PathBuf, bool>>,
}

/// What a [`Kind::Code`] file read from disk ([`disk_loads`]) gives the world.
struct DiskRead {
    loads: LoadFacts,
    globals: Vec<String>,
    bundler_open: bool,
    configurable: bool,
}

/// Whether a directory above `root` holds a repository or a workspace root: code there may
/// import the module by a path the walk of `root` never reads.
fn nested(root: &Path) -> bool {
    root.ancestors().skip(1).any(|directory| {
        solid_kernel::work::tick();
        directory.join(".git").exists()
            || [
                "pnpm-workspace.yaml",
                "lerna.json",
                "nx.json",
                "turbo.json",
                "rush.json",
            ]
            .iter()
            .any(|marker| directory.join(marker).exists())
            || ["package.json", "deno.json", "deno.jsonc"]
                .iter()
                .any(|manifest| {
                    std::fs::read_to_string(directory.join(manifest))
                        .is_ok_and(|text| text.contains("workspace"))
                })
    })
}

/// Every word of `text` that may be an identifier (a run of letters, digits, `_` and `$`).
fn words(text: &str) -> Vec<String> {
    let mut found: FxHashSet<&str> = FxHashSet::default();
    for word in text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')) {
        if !word.is_empty() {
            found.insert(word);
        }
    }
    found.into_iter().map(str::to_owned).collect()
}

impl World {
    /// `None` when the world is open whatever the module. The repository's listing and the
    /// files read from disk come from `disk`, kept across edits: an edit of a graph file walks
    /// no directory and reads no file again ([`Disk::changed`]).
    /// The deferred imports of the graph's files outside `node_modules` (a bare specifier
    /// `paths`, `baseUrl` or a self-reference may map to a project file) are worked out first:
    /// while one is left, the world is open and the import is in `wanted`
    /// ([`Cache::take_wanted`]).
    fn walk<R: Resolver>(
        graph: &ModuleGraph<R>,
        facts: FactsOf<'_>,
        texts: TextOf<'_>,
        root: &Path,
        disk: &mut Disk,
        wanted: &mut Vec<(FileId, String)>,
    ) -> Option<Self> {
        let held = held_stamp(graph, root);
        let listing = match disk.listings.get(root) {
            Some(Some(listing)) if listing.held == held => listing.clone(),
            Some(None) => return None,
            _ => {
                let listing = Listing::walk(root, held).map(Arc::new);
                disk.listings.insert(root.to_path_buf(), listing.clone());
                listing?
            }
        };
        // The watched texts' indexes, in order: merged into one unless the same as last time.
        let mut watched: Vec<Arc<Index>> = Vec::new();
        // The alias keys and path patterns declared, and the specifiers only one can explain.
        let mut aliases: Vec<String> = Vec::new();
        let mut unexplained: FxHashSet<String> = FxHashSet::default();
        let mut specifiers: FxHashSet<String> = FxHashSet::default();
        let mut world = World {
            index: Arc::default(),
            specifiers: Index::default(),
            globs: Vec::new(),
            packages: FxHashSet::default(),
            globals: FxHashSet::default(),
            links: listing.links.clone(),
            closed: Mutex::default(),
        };
        // In path order: the world is the same whatever order the walk met them.
        let files = &listing.sorted;
        // The configs read, whose imports are configs too; the TypeScript configs read, whose
        // `extends` are read too; the project's package names (a config importing one imports
        // a project file).
        let mut configs: Vec<(PathBuf, Arc<Part>)> = Vec::new();
        let mut typescript: Vec<(PathBuf, Arc<Part>)> = Vec::new();
        let mut own: FxHashSet<String> = FxHashSet::default();
        let mut gathered = Gathered {
            world: &mut world,
            specifiers: &mut specifiers,
            aliases: &mut aliases,
            watched: &mut watched,
        };
        // The code files the graph does not hold, and whether a tool may read each as its
        // config: roots, each recognised or the world is open. The modules the pages load, and
        // the files the manifests' scripts hand a tool as its config.
        let mut disk_roots: Vec<(&PathBuf, bool)> = Vec::new();
        let mut drivers: FxHashSet<FileId> = FxHashSet::default();
        let mut entries: FxHashSet<PathBuf> = FxHashSet::default();
        let mut targets = Targets::default();
        // The modules each page loads, and whether the page spells a dynamic import.
        let mut page_modules: Vec<(PathBuf, bool)> = Vec::new();
        // What each listed file is read as: none for a graph file (its facts are read below),
        // a config for a bundler's driver.
        let read_as = |path: &Path, kind: Kind| -> Option<(Kind, Option<FileId>)> {
            if kind == Kind::Code
                && let Some(file) = path
                    .to_str()
                    .and_then(|path| graph.file(&crate::resolve::normalize_path(path)))
            {
                return drives(graph, facts, file).then_some((Kind::Config, Some(file)));
            }
            Some((kind, None))
        };
        // The listed files not read yet, read on every core first; the loop below takes them
        // in path order, as it would read them (a part the loop never reaches, the world open
        // before it, is dropped unread: the disk holds what the walk read).
        let mut prefetched = {
            let unread: Vec<(PathBuf, Kind, Option<String>)> = files
                .iter()
                .filter_map(|(path, kind)| {
                    let (kind, _) = read_as(path, *kind)?;
                    if disk.parts.contains_key(&(path.clone(), kind)) {
                        return None;
                    }
                    let held = path
                        .to_str()
                        .and_then(|path| texts(&crate::resolve::normalize_path(path)));
                    Some((path.clone(), kind, held))
                })
                .collect();
            let read = crate::store::parallel_map(&unread, |(path, kind, held)| {
                solid_kernel::work::counted(|| Part::read(path, *kind, held.clone()).map(Arc::new))
            });
            unread
                .into_iter()
                .zip(read)
                .map(|((path, kind, _), (units, part))| {
                    solid_kernel::work::add(units as usize);
                    ((path, kind), part)
                })
                .collect::<FxHashMap<_, _>>()
        };
        for (path, kind) in files {
            solid_kernel::work::tick();
            let Some((mut kind, file)) = read_as(path, *kind) else {
                continue;
            };
            if let Some(file) = file {
                drivers.insert(file);
            }
            let part = match prefetched.remove(&(path.clone(), kind)) {
                Some(part) => {
                    disk.parts.insert((path.clone(), kind), part.clone());
                    part?
                }
                None => disk.part(path, kind, texts)?,
            };
            gathered.add(&part);
            own.extend(part.package.iter().cloned());
            let directory = path.parent().unwrap_or(root);
            for script in &part.scripts {
                let loaded = page_entries(directory, root, script);
                if kind == Kind::Page {
                    page_modules
                        .extend(loaded.iter().map(|path| (path.clone(), part.page_imports)));
                }
                entries.extend(loaded);
            }
            targets.take(&part, path, kind, root);
            if kind == Kind::Code && !part.driver {
                disk_roots.push((path, part.configurable));
            }
            if kind == Kind::Code && part.driver {
                kind = Kind::Config;
                let config = disk.part(path, kind, texts)?;
                gathered.add(&config);
                configs.push((path.clone(), config));
            } else if kind == Kind::Config {
                configs.push((path.clone(), part));
            } else if !part.extends.is_empty() {
                typescript.push((path.clone(), part));
            }
        }
        // A module a page loads that writes HTML whose scripts run, or inserts HTML while the
        // page or the module spells a dynamic import once decoded (a data block's handler):
        // the markup's code is not read, so the world is open, as for the page's own script
        // (review 8 B8).
        // So does a module one of them imports, at any depth within the repository (review 9
        // O5): the graph's edges for a module it holds, the specifiers read for one it does not
        // (a relative or root path tried as Vite and Node try it; one no package can have,
        // which a bundler's alias may map anywhere, opens).
        page_modules.sort_unstable();
        page_modules.dedup();
        // Read level by level, each level's unread modules on every core first. A module the
        // graph holds is followed by its file (no path made per import), one it does not by
        // its path; a module reached with the page's dynamic import already is not again.
        let mut visited_files: FxHashSet<(FileId, bool)> = FxHashSet::default();
        let mut visited_paths: FxHashSet<(PathBuf, bool)> = FxHashSet::default();
        let mut file_modules: Vec<(FileId, bool)> = Vec::new();
        let below_root = |at: &Path| {
            at.starts_with(root)
                && !at
                    .components()
                    .any(|part| part.as_os_str() == "node_modules")
        };
        while !page_modules.is_empty() || !file_modules.is_empty() {
            // Each module with the graph's file for it, if it holds it (a file it holds is
            // there; one it does not is looked for on disk).
            let mut level: Vec<(PathBuf, bool, Option<FileId>)> = Vec::new();
            for (path, page_imports) in std::mem::take(&mut page_modules) {
                solid_kernel::work::tick();
                if !below_root(&path) {
                    continue;
                }
                if let Some(file) = path
                    .to_str()
                    .and_then(|at| graph.file(&crate::resolve::normalize_path(at)))
                {
                    file_modules.push((file, page_imports));
                    continue;
                }
                if visited_paths.contains(&(path.clone(), true))
                    || !visited_paths.insert((path.clone(), page_imports))
                    || !path.is_file()
                {
                    continue;
                }
                level.push((path, page_imports, None));
            }
            for (file, page_imports) in std::mem::take(&mut file_modules) {
                solid_kernel::work::tick();
                if visited_files.contains(&(file, true))
                    || !visited_files.insert((file, page_imports))
                {
                    continue;
                }
                let Some(at) = graph.path(file) else {
                    continue;
                };
                let path = PathBuf::from(at);
                if !below_root(&path) {
                    continue;
                }
                level.push((path, page_imports, Some(file)));
            }
            let unread: Vec<(PathBuf, std::sync::Mutex<Option<String>>)> = level
                .iter()
                .filter(|(path, ..)| !disk.parts.contains_key(&(path.clone(), Kind::Entry)))
                .map(|(path, ..)| {
                    let held = path
                        .to_str()
                        .and_then(|at| texts(&crate::resolve::normalize_path(at)));
                    (path.clone(), held)
                })
                .collect::<FxHashMap<_, _>>()
                .into_iter()
                .map(|(path, held)| (path, std::sync::Mutex::new(held)))
                .collect();
            // Each text taken by the one read of it, not copied.
            let read = crate::store::parallel_map(&unread, |(path, held)| {
                let held = held.lock().unwrap().take();
                solid_kernel::work::counted(|| Part::read(path, Kind::Entry, held).map(Arc::new))
            });
            for ((path, _), (units, part)) in unread.into_iter().zip(read) {
                solid_kernel::work::add(units as usize);
                disk.parts.insert((path, Kind::Entry), part);
            }
            for (path, page_imports, held) in level {
                let module = disk.part(&path, Kind::Entry, texts)?;
                if module.writes_html
                    || (module.inserts_html && (page_imports || module.page_imports))
                {
                    return None;
                }
                if let Some(file) = held {
                    for (record, target) in graph.imports(file) {
                        if record.kind == ImportKind::TypeOnly {
                            continue;
                        }
                        if let Target::File(to) = target {
                            file_modules.push((to, page_imports));
                        }
                    }
                    continue;
                }
                let directory = path.parent().unwrap_or(root);
                for specifier in &module.entry_imports {
                    if specifier.starts_with('.') || specifier.starts_with('/') {
                        for base in page_entries(directory, root, specifier) {
                            let found = std::iter::once(base.clone())
                                .chain(
                                    CODE_EXTENSIONS
                                        .iter()
                                        .map(|extension| base.with_extension(extension)),
                                )
                                .chain(
                                    CODE_EXTENSIONS
                                        .iter()
                                        .map(|extension| base.join(format!("index.{extension}"))),
                                )
                                .find(|candidate| candidate.is_file());
                            if let Some(found) = found {
                                page_modules.push((found, page_imports));
                            }
                        }
                    } else if !valid_package_name(package_name(specifier)) {
                        return None;
                    }
                }
            }
        }
        // Each YAML file a CI config includes is read as one (GitLab's `include: local:`, review 7
        // B2), at any depth; one outside the repository includes nothing it may hold.
        let mut included: FxHashSet<PathBuf> = FxHashSet::default();
        while let Some(path) = targets.includes.pop() {
            solid_kernel::work::tick();
            if !path.starts_with(root) {
                continue;
            }
            disk.probed.insert(path.clone());
            if !path.is_file()
                || listing.files.get(&path) == Some(&Kind::Ci)
                || !included.insert(path.clone())
            {
                continue;
            }
            let part = disk.part(&path, Kind::Ci, texts)?;
            gathered.add(&part);
            targets.take(&part, &path, Kind::Ci, root);
        }
        // Each shell script and Makefile a command runs (`sh scripts/test.sh`, `make test`) is
        // read as commands, run where its caller's run, at any depth: a script or a makefile
        // found nowhere, or a target with no rule, opens the world (review 8 Q1). A file a
        // command may run as a script (`script/test`, one a quoted word or a heredoc names) is
        // read where found under the root (review 9 O4, R2).
        let mut followed: FxHashSet<(PathBuf, Vec<String>)> = FxHashSet::default();
        while !targets.scripts.is_empty()
            || !targets.maybe_scripts.is_empty()
            || !targets.makes.is_empty()
        {
            solid_kernel::work::tick();
            let (bases, written, required) = if let Some((bases, written)) = targets.scripts.pop() {
                (bases, written, true)
            } else if let Some((bases, written)) = targets.maybe_scripts.pop() {
                (bases, written, false)
            } else if let Some((bases, make)) = targets.makes.pop() {
                let mut found = false;
                for base in &bases {
                    let directory = clean(&base.join(&make.directory));
                    let names: Vec<&str> = match &make.file {
                        Some(file) => vec![file.as_str()],
                        None => vec!["GNUmakefile", "makefile", "Makefile"],
                    };
                    let Some(path) =
                        names
                            .iter()
                            .map(|name| clean(&directory.join(name)))
                            .find(|path| {
                                disk.probed.insert(path.clone());
                                path.is_file()
                            })
                    else {
                        continue;
                    };
                    found = true;
                    if !followed.insert((path.clone(), make.targets.clone())) {
                        continue;
                    }
                    let makefile = makefile_read(disk, &path, &directory, texts, &mut gathered, 0)?;
                    let recipes = makefile.recipes(&make.targets)?;
                    // Each recipe line runs in its own shell, in the run's directory.
                    for line in recipes {
                        let mut commands = crate::foreign_config::Commands::default();
                        crate::foreign_config::command_targets(&line, &mut commands);
                        if commands.inline || commands.unknown {
                            return None;
                        }
                        let (scripts_run, maybe_scripts) = unwritten(&mut commands)?;
                        let read = Part {
                            named: commands.configs,
                            named_tsconfigs: commands.tsconfigs,
                            presets: commands.presets,
                            scripts_run,
                            maybe_scripts,
                            makes: commands.makes,
                            ..Part::default()
                        };
                        targets.take_from(&read, std::slice::from_ref(&directory));
                    }
                }
                if !found && !make.speculative {
                    return None;
                }
                continue;
            } else {
                break;
            };
            let mut found = false;
            for base in &bases {
                let path = clean(&base.join(&written));
                disk.probed.insert(path.clone());
                if (!required && !path.starts_with(root)) || !path.is_file() {
                    continue;
                }
                found = true;
                if !followed.insert((path.clone(), Vec::new())) {
                    continue;
                }
                let part = disk.part(&path, Kind::Script, texts)?;
                gathered.add(&part);
                targets.take_from(&part, std::slice::from_ref(base));
            }
            if !found && required {
                return None;
            }
        }
        // Each file a manifest's script or a CI job hands a tool as its config is a config the
        // walk reads in full, whatever its name (an explicit `--config release.config.mjs`
        // overrides the inert tools' names, review 4); a directory (Storybook's `-c`) holds
        // configs the walk does not read; one found from no directory it may be written from
        // may be any file (a path the walk worked out wrong): the world is open (review 8). Each
        // path asked about is a dependency, there or not (a preload created or deleted moves
        // the walk, review 4).
        let named = std::mem::take(&mut targets.named);
        for candidates in &named {
            let mut found = false;
            for path in candidates {
                solid_kernel::work::tick();
                disk.probed.insert(path.clone());
                if path.is_dir() {
                    return None;
                }
                if !path.is_file() {
                    continue;
                }
                found = true;
                if listing.files.get(path) != Some(&Kind::Config) {
                    return None;
                }
                // A config of an inert tool's name was read by its name only: read it in full.
                if path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(crate::foreign_config::inert)
                {
                    let part = disk.part(path, Kind::Selected, texts)?;
                    gathered.add(&part);
                    targets.take(&part, path, Kind::Selected, root);
                    configs.push((path.clone(), part));
                }
            }
            if !found {
                return None;
            }
        }
        // Every file a config imports, at any depth, is read as a config: a `mergeConfig` base,
        // an alias table. One the walk cannot place opens the world.
        let mut seen: FxHashSet<PathBuf> = configs.iter().map(|(path, _)| path.clone()).collect();
        while let Some((from, part)) = configs.pop() {
            for specifier in &part.imports {
                solid_kernel::work::tick();
                let placed =
                    config_import(&from, specifier, &listing, root, &own, &mut disk.probed);
                for (path, kind) in placed? {
                    if !seen.insert(path.clone()) {
                        continue;
                    }
                    let part = disk.part(&path, kind, texts)?;
                    gathered.add(&part);
                    targets.take(&part, &path, kind, root);
                    if kind == Kind::Config {
                        configs.push((path, part));
                    }
                }
            }
        }
        // Each TypeScript config a config or a command hands a tool (Playwright's `tsconfig`,
        // `tsc -p`): read as one, unless read already as a manifest (a directory names its
        // `tsconfig.json`). One outside the repository may map anything (review 7 N2).
        // One found from no directory it may be written from opens the world (review 8).
        for candidates in std::mem::take(&mut targets.tsconfigs) {
            let mut found = false;
            for path in candidates {
                solid_kernel::work::tick();
                disk.probed.insert(path.clone());
                let path = if path.is_dir() {
                    let path = path.join("tsconfig.json");
                    disk.probed.insert(path.clone());
                    path
                } else {
                    path
                };
                if !path.is_file() {
                    continue;
                }
                found = true;
                if listing.files.get(&path) == Some(&Kind::Manifest) {
                    continue;
                }
                if !path.starts_with(root) {
                    return None;
                }
                if !seen.insert(path.clone()) {
                    continue;
                }
                let part = disk.part(&path, Kind::Extends, texts)?;
                gathered.add(&part);
                typescript.push((path, part));
            }
            if !found {
                return None;
            }
        }
        // Each TypeScript config's `extends` chain: its `paths` are aliases, its text watched.
        while let Some((from, part)) = typescript.pop() {
            for extended in &part.extends {
                solid_kernel::work::tick();
                for path in extended_config(&from, extended, &mut disk.probed) {
                    if listing.files.get(&path) == Some(&Kind::Manifest)
                        || !seen.insert(path.clone())
                    {
                        continue;
                    }
                    let part = disk.part(&path, Kind::Extends, texts)?;
                    gathered.add(&part);
                    typescript.push((path, part));
                }
            }
        }
        // A Jest preset named by a package's name the repository holds (a workspace package, by
        // its `package.json`'s name or installed as a link into the repository): Jest resolves
        // its file through the package's `exports` (any name, any directory), which the walk
        // does not read (review 7 N1). An installed package's preset is out of the premise.
        if !targets.presets.is_empty() {
            let canonical = std::fs::canonicalize(root).ok()?;
            for (directory, preset) in &targets.presets {
                solid_kernel::work::tick();
                let package = package_name(preset);
                if own.contains(package) {
                    return None;
                }
                for above in directory
                    .ancestors()
                    .take_while(|above| above.starts_with(root))
                {
                    if std::fs::canonicalize(above.join("node_modules").join(package)).is_ok_and(
                        |target| {
                            target.strip_prefix(&canonical).is_ok_and(|below| {
                                !below
                                    .components()
                                    .any(|part| part.as_os_str() == "node_modules")
                            })
                        },
                    ) {
                        return None;
                    }
                }
            }
        }
        // The deferred imports worked out before answering.
        let mut deferred_left: Vec<(FileId, String)> = Vec::new();
        let mut indexes: FxHashMap<usize, (Arc<FileFacts>, Arc<Index>)> = FxHashMap::default();
        // The graph's code files under the root (but its configs and drivers, read as configs)
        // and whether a tool may read each as its config; the edges between graph files.
        let mut candidates: FxHashMap<FileId, (&str, bool)> = FxHashMap::default();
        let mut edges: Vec<(FileId, FileId)> = Vec::new();
        for file in graph.files() {
            solid_kernel::work::tick();
            // A package's module (under `node_modules`): the default lazy load never holds one
            // (its imports stay outside the project, read below as external), and `--eager-packages`
            // promises the same diagnostics, so its own loads are not read either (review 4:
            // `@solidjs/web`'s hydration `import(entryUrl)` opened the eager world only).
            if graph.path(file).is_some_and(in_packages) {
                continue;
            }
            let found = match facts(file) {
                Some(found) => found,
                // A module held summaries only (a package's, an ignored or outside file, no
                // checks): its facts read from disk, as the walk reads files the graph does not
                // hold; the module loads as any other graph file. One that does not parse:
                // open.
                None => {
                    let module = disk.module(graph.path(file)?)?;
                    specifiers.extend(module.loaded.iter().cloned());
                    module.facts.clone()
                }
            };
            if found.opaque || found.bundler_open {
                return None;
            }
            if let Some(at) = graph.path(file)
                && let Ok(below) = Path::new(at).strip_prefix(root)
                && !below
                    .components()
                    .any(|part| matches!(part.as_os_str().to_str(), Some("node_modules" | ".git")))
                && Listing::kind(Path::new(at)) == Some(Kind::Code)
                && !drivers.contains(&file)
            {
                candidates.insert(file, (at, found.configurable));
            }
            // A browser driver's code runs in the page, not in the app's graph: it reaches the
            // module by a URL, which its text names unless computed from elsewhere. A config
            // runs in the build's own process: whatever it loads renders nothing in the app.
            let config = graph
                .path(file)
                .and_then(|path| path.rsplit('/').next())
                .is_some_and(|name| name.contains(".config."));
            let driver = config
                || graph.imports(file).any(|(record, _)| {
                    matches!(
                        package_name(&record.specifier),
                        "@playwright/test"
                            | "playwright"
                            | "playwright-core"
                            | "puppeteer"
                            | "puppeteer-core"
                    )
                });
            world.globs.extend(found.loads.globs.iter().cloned());
            specifiers.extend(found.loads.loaded.iter().cloned());
            world.globals.extend(found.globals.iter().cloned());
            let watch = if found.loads.closed {
                found.loads.evaluates
            } else if driver {
                true
            } else {
                return None;
            };
            if watch {
                let text = found.watched.as_deref()?;
                let key = Arc::as_ptr(&found) as usize;
                let index = match disk.indexes.get(&key) {
                    Some((_, index)) => index.clone(),
                    None => Arc::new(Index::of(text)),
                };
                indexes.insert(key, (found.clone(), index.clone()));
                watched.push(index);
            }
            // The imports the resolver left outside the project (or deferred: a package's),
            // by specifier. One it left unresolved naming no file may name a project file the
            // graph does not resolve (a root-relative path, a query, an alias the resolver does
            // not read): the world is open. One naming a file the project does not hold loads
            // that file: a package's (under `node_modules`), or one under the root, which the
            // walk reads like any other; one elsewhere may import anything: the world is open.
            let deferred: FxHashSet<*const crate::scan::ImportRecord> =
                graph.deferred(file).map(std::ptr::from_ref).collect();
            let unloaded: FxHashMap<*const crate::scan::ImportRecord, &str> = graph
                .unloaded(file)
                .map(|(record, answer)| (std::ptr::from_ref(record), answer))
                .collect();
            for (record, target) in graph.imports(file) {
                if record.kind == ImportKind::TypeOnly {
                    continue;
                }
                if let Target::File(to) = target
                    && to != file
                {
                    edges.push((file, to));
                }
                let key = std::ptr::from_ref(record);
                if deferred.contains(&key) {
                    deferred_left.push((file, record.specifier.clone()));
                    continue;
                }
                if target == Target::Unresolved && !deferred.contains(&key) {
                    let &answer = unloaded.get(&key)?;
                    let package = Path::new(answer)
                        .components()
                        .any(|part| part.as_os_str() == "node_modules");
                    if !package && !Path::new(answer).starts_with(root) {
                        return None;
                    }
                }
                match target {
                    // A package's module (`--eager-packages`): named as the lazy load names an
                    // import it leaves outside the project.
                    Target::File(to) if graph.path(to).is_some_and(in_packages) => {
                        let package = package_name(&record.specifier);
                        if valid_package_name(package) {
                            world.packages.insert(package.to_owned());
                        }
                        specifiers.insert(record.specifier.clone());
                    }
                    Target::File(_) => {}
                    Target::External | Target::Unresolved
                        if record.specifier.starts_with('.')
                            || record.specifier.starts_with('/') =>
                    {
                        // A file on disk that is no module (a stylesheet, an asset): named
                        // by its path.
                        specifiers.insert(record.specifier.clone());
                    }
                    Target::External | Target::Unresolved => {
                        // A specifier no package can have (`#…`, `~/…`, `@/…`, `virtual:…`):
                        // a bundler's alias or a plugin's module, which may hand the module on.
                        // Open, unless a declared alias key or path pattern covers it: a string
                        // alias replaces a prefix, so the rest names the file (the plugins and
                        // the patterns that map otherwise open the world:
                        // `crate::foreign_config`).
                        let package = package_name(&record.specifier);
                        if valid_package_name(package) {
                            world.packages.insert(package.to_owned());
                        } else {
                            unexplained.insert(record.specifier.clone());
                        }
                        specifiers.insert(record.specifier.clone());
                    }
                }
            }
        }
        disk.indexes = indexes;
        if !deferred_left.is_empty() {
            wanted.extend(deferred_left);
            return None;
        }
        // Default-deny: every code file nothing imports is recognised, or the world is open.
        if !recognised_roots(&candidates, &edges, &disk_roots, &entries, &seen) {
            return None;
        }
        if !unexplained.iter().all(|specifier| {
            aliases
                .iter()
                .any(|key| crate::foreign_config::alias_covers(key, specifier))
        }) {
            return None;
        }
        // The specifiers' runs, and the texts' merged (again only when one changed).
        for specifier in &specifiers {
            world.specifiers.add(specifier);
            // `.`, `..`, `./`, `lib/..`: a directory, which names its `index` file.
            let last = specifier.split(['?', '#']).next().unwrap_or(specifier);
            let last = last.rsplit('/').next().unwrap_or(last);
            world.specifiers.dots |= matches!(last, "" | "." | "..");
        }
        world.index = match disk.merged.get(root) {
            Some((at, merged))
                if at.len() == watched.len()
                    && at.iter().zip(&watched).all(|(a, b)| Arc::ptr_eq(a, b)) =>
            {
                merged.clone()
            }
            _ => {
                let mut merged = Index::default();
                for index in &watched {
                    solid_kernel::work::add(index.runs.len());
                    merged.merge(index);
                }
                let merged = Arc::new(merged);
                disk.merged
                    .insert(root.to_path_buf(), (watched, merged.clone()));
                merged
            }
        };
        Some(world)
    }

    /// Whether the world is closed for the module at `path` (named `names`, its package's name
    /// `own`), whose exports `exported` render it: once per module.
    fn closed_for(
        &self,
        names: &Names,
        path: &Path,
        own: Option<&str>,
        exported: &[String],
    ) -> bool {
        if exported.iter().any(|name| self.globals.contains(name)) {
            return false;
        }
        if let Some(&closed) = self.closed.lock().unwrap().get(path) {
            return closed;
        }
        let closed = self.closed_at(names, path, own);
        self.closed
            .lock()
            .unwrap()
            .insert(path.to_path_buf(), closed);
        closed
    }

    fn closed_at(&self, names: &Names, path: &Path, own: Option<&str>) -> bool {
        let Ok(canonical) = std::fs::canonicalize(path) else {
            return false;
        };
        !self
            .links
            .iter()
            .any(|target| canonical.starts_with(target))
            && !self.index.names(names)
            && !self.specifiers.names(names)
            && !self.globs.iter().any(|pattern| {
                let segment = pattern.rsplit('/').next().unwrap_or(pattern);
                !pattern.starts_with('!')
                    && (glob_matches(segment, &names.file_name)
                        || names.names.iter().any(|name| glob_matches(segment, name)))
            })
            && !own.is_some_and(|own| self.packages.contains(own))
    }
}

/// The Makefile at `path` a `make` run in `directory` reads, its `include` lines' files read
/// in turn (from `directory`, as `make` reads them) and their rules spliced where each line is
/// (review 9 O2); each file's text watched (`gathered`). `None` (open) when an included file
/// is named by a variable or a pattern, or is found nowhere (`make` may build it with a rule).
fn makefile_read(
    disk: &mut Disk,
    path: &Path,
    directory: &Path,
    texts: TextOf<'_>,
    gathered: &mut Gathered<'_>,
    depth: usize,
) -> Option<Arc<crate::foreign_config::Makefile>> {
    let part = disk.part(path, Kind::Make, texts)?;
    gathered.add(&part);
    let makefile = part.makefile.clone()?;
    let names: Vec<String> = makefile.included().map(str::to_owned).collect();
    if names.is_empty() {
        return Some(makefile);
    }
    if depth > 8 {
        return None;
    }
    let mut included = Vec::new();
    for name in names {
        solid_kernel::work::tick();
        if name.contains(['$', '*', '?', '[', '%']) {
            return None;
        }
        let file = clean(&directory.join(&name));
        disk.probed.insert(file.clone());
        if !file.is_file() {
            return None;
        }
        included.push(makefile_read(
            disk,
            &file,
            directory,
            texts,
            gathered,
            depth + 1,
        )?);
    }
    Some(Arc::new(makefile.spliced(&included)))
}

/// Whether every root is recognised (default-deny): each code file under the root that no
/// graph file imports, a graph file or not (`candidates`, with the graph's `edges`;
/// `disk_roots`), and each graph file only such files reach (a cycle no root imports) is one
/// of:
///
/// - a TypeScript declaration file (no code runs from it);
/// - a test or a story by the runners' default globs ([`test_or_story`]): a module whose
///   imports the graph resolves (or, off the graph, whose specifiers the walk reads);
/// - a module an HTML page's `<script src>` loads (`entries`);
/// - code no tool reads as its config ([`configurable`], [`tool_named`]): a script.
///
/// Configs (`*.config.*`, every file a config imports: `configs`) and bundlers' drivers are
/// read as configs ([`crate::foreign_config`]).
fn recognised_roots(
    candidates: &FxHashMap<FileId, (&str, bool)>,
    edges: &[(FileId, FileId)],
    disk_roots: &[(&PathBuf, bool)],
    entries: &FxHashSet<PathBuf>,
    configs: &FxHashSet<PathBuf>,
) -> bool {
    let recognised = |path: &Path, configurable: bool| {
        configs.contains(path)
            || declaration_file(path)
            || test_or_story(path)
            || entries.contains(path)
            || (!configurable && !tool_named(path))
    };
    for &(path, configurable) in disk_roots {
        if !recognised(path, configurable) {
            return false;
        }
    }
    let mut imported: FxHashSet<FileId> = FxHashSet::default();
    let mut forward: FxHashMap<FileId, Vec<FileId>> = FxHashMap::default();
    for &(from, to) in edges {
        imported.insert(to);
        forward.entry(from).or_default().push(to);
    }
    // The roots, then every file they reach.
    let mut reached: FxHashSet<FileId> = FxHashSet::default();
    let mut stack: Vec<FileId> = Vec::new();
    let mut ids: Vec<&FileId> = candidates.keys().collect();
    ids.sort_unstable();
    for &id in &ids {
        let (path, configurable) = candidates[id];
        if imported.contains(id) {
            continue;
        }
        if !recognised(Path::new(path), configurable) {
            return false;
        }
        stack.push(*id);
    }
    // Files outside the candidates (configs, drivers, packages) reach what they import too.
    for &(from, _) in edges {
        if !candidates.contains_key(&from) {
            stack.push(from);
        }
    }
    while let Some(file) = stack.pop() {
        solid_kernel::work::tick();
        if !reached.insert(file) {
            continue;
        }
        stack.extend(forward.get(&file).into_iter().flatten().copied());
    }
    // A cycle no root reaches: each of its files is a root.
    ids.iter().all(|id| {
        reached.contains(*id) || {
            let (path, configurable) = candidates[*id];
            recognised(Path::new(path), configurable)
        }
    })
}

/// The files an HTML page in `directory` loads as `src` (a path from the page, or from the
/// server's root: the page's directory or any above it up to `root`); a URL or an empty `src`
/// loads none.
fn page_entries(directory: &Path, root: &Path, src: &str) -> Vec<PathBuf> {
    let src = src.split(['?', '#']).next().unwrap_or(src);
    if src.is_empty() || src.contains("://") || src.starts_with("//") || src.starts_with("data:") {
        return Vec::new();
    }
    match src.strip_prefix('/') {
        Some(rest) => directory
            .ancestors()
            .take_while(|above| above.starts_with(root))
            .map(|above| clean(&above.join(rest)))
            .collect(),
        None => vec![clean(&directory.join(src))],
    }
}

/// The files the parts read name for the walk to read next ([`Targets::take`]).
#[derive(Default)]
struct Targets {
    /// [`Part::named`]: each one's paths from every directory it may be written from (one must
    /// be found, review 8).
    named: Vec<Vec<PathBuf>>,
    /// [`Part::named_tsconfigs`] and [`Part::tsconfigs`], so too.
    tsconfigs: Vec<Vec<PathBuf>>,
    /// [`Part::presets`], with the directory of the file naming each.
    presets: Vec<(PathBuf, String)>,
    /// [`Part::includes`].
    includes: Vec<PathBuf>,
    /// [`Part::scripts_run`]: the directories its commands run from, and the script as written.
    scripts: Vec<(Vec<PathBuf>, String)>,
    /// [`Part::maybe_scripts`], so too.
    maybe_scripts: Vec<(Vec<PathBuf>, String)>,
    /// [`Part::makes`]: the directories the `make` runs from, and the run.
    makes: Vec<(Vec<PathBuf>, crate::foreign_config::Make)>,
}

impl Targets {
    /// What `part` (of the file at `path`, read as `kind`) names. A CI config's commands run
    /// from the repository's `root`, or from a directory a job changes to (each tried).
    fn take(&mut self, part: &Part, path: &Path, kind: Kind, root: &Path) {
        let directory = path.parent().unwrap_or(root);
        let bases: Vec<PathBuf> = if kind == Kind::Ci {
            std::iter::once(root.to_path_buf())
                .chain(
                    part.directories
                        .iter()
                        .map(|written| clean(&root.join(written))),
                )
                .collect()
        } else {
            vec![directory.to_path_buf()]
        };
        self.take_from(part, &bases);
        self.tsconfigs.extend(
            part.tsconfigs
                .iter()
                .map(|written| vec![clean(&directory.join(written))]),
        );
        self.includes.extend(
            part.includes
                .iter()
                .map(|written| clean(&root.join(written))),
        );
    }

    /// What `part`'s commands name, written from each of `bases` (a script's commands run
    /// where its caller's do).
    fn take_from(&mut self, part: &Part, bases: &[PathBuf]) {
        let from = |written: &String| -> Vec<PathBuf> {
            bases
                .iter()
                .map(|base| clean(&base.join(written)))
                .collect()
        };
        self.named.extend(part.named.iter().map(from));
        self.tsconfigs.extend(part.named_tsconfigs.iter().map(from));
        if let Some(first) = bases.first() {
            self.presets.extend(
                part.presets
                    .iter()
                    .map(|preset| (first.clone(), preset.clone())),
            );
        }
        self.scripts.extend(
            part.scripts_run
                .iter()
                .map(|written| (bases.to_vec(), written.clone())),
        );
        self.maybe_scripts.extend(
            part.maybe_scripts
                .iter()
                .map(|written| (bases.to_vec(), written.clone())),
        );
        self.makes
            .extend(part.makes.iter().map(|make| (bases.to_vec(), make.clone())));
    }
}

/// What the walk gathers of the parts it reads.
struct Gathered<'w> {
    world: &'w mut World,
    specifiers: &'w mut FxHashSet<String>,
    aliases: &'w mut Vec<String>,
    watched: &'w mut Vec<Arc<Index>>,
}

impl Gathered<'_> {
    fn add(&mut self, part: &Part) {
        self.world.globs.extend(part.globs.iter().cloned());
        self.specifiers.extend(part.loaded.iter().cloned());
        self.world.globals.extend(part.globals.iter().cloned());
        self.aliases.extend(part.aliases.iter().cloned());
        if let Some(index) = &part.watched {
            self.watched.push(index.clone());
        }
    }
}

/// Whether the graph's `file` names a bundler's package as a value (an import, a `require`): a
/// driver, read as a config.
fn drives<R: Resolver>(graph: &ModuleGraph<R>, facts: FactsOf<'_>, file: FileId) -> bool {
    graph.imports(file).any(|(record, _)| {
        record.kind != ImportKind::TypeOnly && crate::foreign_config::is_bundler(&record.specifier)
    }) || facts(file).is_some_and(|found| {
        found
            .loads
            .loaded
            .iter()
            .any(|specifier| crate::foreign_config::is_bundler(specifier))
    })
}

/// Whether `path` is a package's module (under a `node_modules` directory).
fn in_packages(path: &str) -> bool {
    path.split('/').any(|part| part == "node_modules")
}

/// `path` with its `.` and `..` segments worked out as written.
fn clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// The code extensions a config's import may leave out.
const CODE_EXTENSIONS: [&str; 8] = ["js", "mjs", "cjs", "ts", "mts", "cts", "jsx", "tsx"];

/// The files a config at `from` imports as `specifier` (each as the kind it is read as: code is
/// a config), every file a bundler or Node may pick; `None` when the walk cannot place it (no
/// such file, one outside the repository or of another kind, a specifier no package can have,
/// the project's own package). A package's module adds nothing.
fn config_import(
    from: &Path,
    specifier: &str,
    listing: &Listing,
    root: &Path,
    own: &FxHashSet<String>,
    probed: &mut FxHashSet<PathBuf>,
) -> Option<Vec<(PathBuf, Kind)>> {
    if !(specifier.starts_with('.') || specifier.starts_with('/')) {
        let package = package_name(specifier);
        return (valid_package_name(package) && !own.contains(package)).then(Vec::new);
    }
    let written = specifier.split('?').next().unwrap_or(specifier);
    let base = if written.starts_with('/') {
        clean(Path::new(written))
    } else {
        clean(&from.parent()?.join(written))
    };
    let mut candidates = vec![base.clone()];
    let text = base.to_str()?;
    for extension in CODE_EXTENSIONS.iter().chain(&["json"]) {
        candidates.push(PathBuf::from(format!("{text}.{extension}")));
        candidates.push(base.join(format!("index.{extension}")));
    }
    // TypeScript's: `./base.js` names `./base.ts`.
    for (written, typed) in [("js", "ts"), ("jsx", "tsx"), ("mjs", "mts"), ("cjs", "cts")] {
        if let Some(stem) = text.strip_suffix(&format!(".{written}")) {
            candidates.push(PathBuf::from(format!("{stem}.{typed}")));
        }
    }
    let mut found = Vec::new();
    for candidate in candidates {
        match listing.files.get(&candidate) {
            Some(Kind::Code | Kind::Config) => found.push((candidate, Kind::Config)),
            // Read already, as a whole text.
            Some(_) => found.push((candidate, Kind::Data)),
            None if {
                probed.insert(candidate.clone());
                candidate.is_file()
            } =>
            {
                if !candidate.starts_with(root)
                    || !candidate
                        .extension()
                        .is_some_and(|extension| extension == "json")
                {
                    return None;
                }
                if !candidate
                    .components()
                    .any(|part| part.as_os_str() == "node_modules")
                {
                    found.push((candidate, Kind::Data));
                }
            }
            None => {}
        }
    }
    (!found.is_empty()).then_some(found)
}

/// The files a TypeScript config at `from` may extend as `extended`: a path (with `.json`
/// added), or a package's config under a `node_modules` above.
fn extended_config(from: &Path, extended: &str, probed: &mut FxHashSet<PathBuf>) -> Vec<PathBuf> {
    let Some(directory) = from.parent() else {
        return Vec::new();
    };
    let bases: Vec<PathBuf> = if extended.starts_with('.') || extended.starts_with('/') {
        vec![clean(&directory.join(extended))]
    } else {
        directory
            .ancestors()
            .map(|above| above.join("node_modules").join(extended))
            .collect()
    };
    let mut found = Vec::new();
    for base in bases {
        let mut candidates = vec![base.clone(), base.join("tsconfig.json")];
        if let Some(text) = base.to_str() {
            candidates.push(PathBuf::from(format!("{text}.json")));
        }
        found.extend(candidates.into_iter().filter(|candidate| {
            probed.insert(candidate.clone());
            candidate.is_file()
        }));
    }
    found
}

/// Whether a tool may read the module (`text`, `program`, `scoping`) as its configuration, or
/// run it to change how modules resolve: it exports a default (ESM, `export =`), assigns or
/// reads CommonJS's `module` or `exports`, exports a Node loader hook by name (`resolve`,
/// `load`, `initialize`, `globalPreload`), registers hooks (`register` or `registerHooks` of
/// `node:module`, or the module whole), names Bun's runtime (`Bun.plugin`), or mentions Babel.
///
/// What is left (no default, no CommonJS export, named exports only) is no tool's
/// configuration: Vite, Vitest, Rollup, Rolldown, webpack, Rspack, Rsbuild, esbuild's hosts,
/// tsup, tsdown, Jest, Playwright, Astro and SolidStart read a config's default export (or
/// `module.exports`), and the tools that read named exports read them from files they find by
/// name (Storybook's `.storybook/main.*`, gulp's `gulpfile.*`: [`tool_named`]) or are handed them as
/// loader hooks (the names above). A tool whose config names the file (`--config`, `projects`,
/// `configFile`) opens the world by that config.
fn configurable(text: &str, program: &Program<'_>, scoping: &Scoping) -> bool {
    const HOOKS: [&str; 7] = [
        "resolve",
        "load",
        "initialize",
        "globalPreload",
        "getFormat",
        "getSource",
        "transformSource",
    ];
    if crate::foreign_config::mentions_babel(text) {
        return true;
    }
    if ["module", "exports", "Bun"]
        .iter()
        .any(|name| scoping.root_unresolved_references().contains_key(*name))
    {
        return true;
    }
    program.body.iter().any(|statement| match statement {
        Statement::ExportDefaultDeclaration(_) | Statement::TSExportAssignment(_) => true,
        Statement::ExportAllDeclaration(all) => all.exported.as_ref().is_some_and(|exported| {
            HOOKS.contains(&exported.name().as_str()) || exported.name() == "default"
        }),
        Statement::ExportNamedDeclaration(named) => named.specifiers.iter().any(|specifier| {
            let name = specifier.exported.name();
            name == "default" || HOOKS.contains(&name.as_str())
        }),
        Statement::ExportDeclaration(export) => {
            let declaration = &export.declaration;
            {
                let mut names = Vec::new();
                match declaration {
                    Declaration::FunctionDeclaration(function) => {
                        names.extend(function.id.as_ref().map(|id| id.name.as_str()));
                    }
                    Declaration::VariableDeclaration(variables) => {
                        for declarator in &variables.declarations {
                            names.extend(
                                declarator
                                    .id
                                    .get_binding_identifiers()
                                    .iter()
                                    .map(|id| id.name.as_str()),
                            );
                        }
                    }
                    Declaration::ClassDeclaration(class) => {
                        names.extend(class.id.as_ref().map(|id| id.name.as_str()));
                    }
                    _ => {}
                }
                names.iter().any(|name| HOOKS.contains(name))
            }
        }
        Statement::ImportDeclaration(import) => {
            import.import_kind.is_value()
                && import.source.value.as_str().is_some_and(|source| {
                    matches!(source.strip_prefix("node:").unwrap_or(source), "module")
                })
                && import.specifiers.as_ref().is_none_or(|specifiers| {
                    specifiers.iter().any(|specifier| match specifier {
                        ImportDeclarationSpecifier::ImportSpecifier(named) => {
                            matches!(named.imported.name().as_str(), "register" | "registerHooks")
                        }
                        _ => true,
                    })
                })
        }
        _ => false,
    })
}

/// Whether a tool finds the file at `path` by its name and reads its named exports (anything in
/// Storybook's default `.storybook` directory; another one a script names with `-c` opens the
/// world by the script; gulp's, Grunt's and Jake's files): never a plain script.
fn tool_named(path: &Path) -> bool {
    let stem = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.split('.').next())
        .unwrap_or("");
    matches!(
        stem,
        "gulpfile" | "Gulpfile" | "gruntfile" | "Gruntfile" | "jakefile" | "Jakefile"
    ) || path
        .components()
        .any(|part| part.as_os_str() == ".storybook")
}

/// Whether the file at `path` is a test or a story by the default globs of the test runners
/// and Storybook (Vitest's and Playwright's `*.{test,spec}.*`, Jest's `__tests__/**` and
/// `*.{test,spec}.*`, Storybook's `*.stories.*`): each runner loads it as a module, whose imports
/// the graph resolves as any other's.
fn test_or_story(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let last = stem.rsplit('.').next().unwrap_or(stem);
    (stem.contains('.') && matches!(last, "test" | "spec" | "stories" | "story"))
        || matches!(stem, "test" | "spec")
        || path
            .components()
            .any(|part| part.as_os_str() == "__tests__")
}

/// Whether the file at `path` is a TypeScript declaration file (`.d.ts`, `.d.mts`, `.d.cts`,
/// `*.d.*.ts`): no code runs from it.
fn declaration_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            (name.ends_with(".ts") || name.ends_with(".mts") || name.ends_with(".cts"))
                && name.contains(".d.")
        })
}

/// What an HTML page (`text`) adds to the world: the `src` of each `<script>`, as written, and
/// each literal specifier an inline script (one with no `src`) imports (`import
/// "/src/App.jsx"`): the modules the page loads (tag and attribute names case aside, as HTML
/// reads them; `<SCRIPT>` is a script, review 4). Its text is watched when it holds a script.
///
/// Each inline script is read as a code file the walk reads from disk ([`disk_loads`], review 5
/// P1): one that does not parse, loads a module by a computed name not traced, or drives a
/// bundler opens the world; its globs, the specifiers it loads by name and the names it reads
/// with no binding count as a code file's. An inline import map's strings are read decoded
/// ([`json_index`]); a data block of a known type (JSON, a template, a shader, speculation
/// rules) runs nothing; a script of a type a runtime compiles (`text/babel`, `text/typescript`)
/// opens the world; one of any other type (`text/x-dc`, run by code reading its text, as
/// `eval` runs a string) is read as code too, and every word of it is a name the module must
/// not have. A dynamic `import` in the page's markup outside its scripts (an event handler's
/// attribute, a `javascript:` URL) opens it too.
fn page_part(text: &str) -> Option<Part> {
    // A page that mentions Babel (its standalone build, `Babel.registerPlugin`, a `text/babel`
    // script) may compile any module it loads with any plugin: Babel is detected, never
    // modelled (review 6 B3).
    if crate::foreign_config::mentions_babel(text) {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    let mut part = Part::default();
    // The decoded strings of the import maps, indexed with the text.
    let mut strings: Vec<String> = Vec::new();
    // The page's markup outside its scripts' bodies.
    let mut markup = String::new();
    let mut from = 0;
    let mut scripts = false;
    while let Some(found_at) = lower[from..].find("<script") {
        solid_kernel::work::tick();
        scripts = true;
        let at = from + found_at;
        let Some(end) = lower[at..].find('>') else {
            markup.push_str(&text[from..]);
            from = text.len();
            break;
        };
        let open = at + end + 1;
        let tag = &text[at..open - 1];
        let tag_lower = &lower[at..open - 1];
        let close = lower[open..]
            .find("</script")
            .map_or(text.len(), |close| open + close);
        markup.push_str(&text[from..open]);
        from = close;
        let body = &text[open..close];
        let kind = tag_attribute(tag_lower, tag_lower, "type")
            .map(|kind| kind.trim().to_owned())
            .unwrap_or_default();
        let module = kind == "module";
        let classic = matches!(
            kind.split(';').next().unwrap_or("").trim(),
            "" | "text/javascript"
                | "application/javascript"
                | "text/ecmascript"
                | "application/ecmascript"
                | "application/x-javascript"
                | "application/x-ecmascript"
                | "text/x-javascript"
                | "text/x-ecmascript"
                | "text/jscript"
                | "text/livescript"
                | "text/javascript1.0"
                | "text/javascript1.1"
                | "text/javascript1.2"
                | "text/javascript1.3"
                | "text/javascript1.4"
                | "text/javascript1.5"
        );
        let data = matches!(
            kind.as_str(),
            "application/json"
                | "application/ld+json"
                | "speculationrules"
                | "text/template"
                | "text/x-template"
                | "text/html"
                | "text/plain"
                | "text/markdown"
        ) || kind.starts_with("x-shader/");
        // A type naming a language a runtime compiles to JavaScript (Babel's standalone
        // `text/babel`, JSX, TypeScript, CoffeeScript): what it adds is not read. Open.
        let compiled = [
            "babel",
            "jsx",
            "tsx",
            "typescript",
            "coffee",
            "sucrase",
            "esbuild",
            "swc",
        ]
        .iter()
        .any(|language| kind.contains(language))
            || matches!(kind.rsplit(['/', '-']).next(), Some("ts"));
        // Checked before `src`: a compiled script loaded by `src` is compiled too (review 6 B3).
        if compiled {
            return None;
        }
        if let Some(src) = tag_attribute(tag, tag_lower, "src") {
            part.scripts.push(src.to_owned());
            continue;
        }
        if module || classic || (!data && kind != "importmap") {
            // An inline script; or one of a type the browser does not run, which only code
            // reading its text can (a runner evaluating it, as `eval` does): read as code too,
            // and every word of it may name the module (a runner may read it as anything).
            let names: &[&str] = if module {
                &["inline.mjs"]
            } else if classic {
                &["inline.cjs"]
            } else {
                strings.extend(words(body));
                &["inline.mjs", "inline.cjs"]
            };
            let read = names
                .iter()
                .find_map(|name| Some((specifiers(name, body)?, disk_loads(name, body)?)));
            let (named, read) = read?;
            if read.bundler_open || !read.loads.closed {
                return None;
            }
            // The page's own script inserting HTML it builds or parses (from a data block, a
            // string): the markup's handlers run code no markup of the page holds (review 7 N4).
            if inserts_html(body, text) {
                return None;
            }
            // The specifiers as the browser decodes them (`'./src/\u0052ow.jsx'`) name the
            // module where the raw text does not (review 6 B1); a module or classic script's
            // are the page's entries too.
            if module || classic {
                part.scripts.extend(named.iter().cloned());
            }
            part.loaded.extend(named);
            part.globs.extend(read.loads.globs);
            part.loaded.extend(read.loads.loaded);
            part.globals.extend(read.globals);
        } else if data && !kind.contains("json") && markup_imports(&decode_references(body)) {
            // A template's markup, injected, runs its handlers' `import(…)` (review 6 N5).
            return None;
        } else if kind == "importmap" && body.contains("\\u") {
            let value = crate::foreign_config::parse_jsonc(body)?;
            json_strings(&value, &mut strings);
        }
    }
    markup.push_str(&text[from.min(text.len())..]);
    // As the browser reads an attribute: `import&#40;` is `import(` (review 7 N4), and a
    // `javascript:` URL's `import%28` too (review 8 B9).
    let decoded = decode_references(&markup);
    if markup_imports(&decoded)
        || (decoded.contains('%') && markup_imports(&percent_decode(&decoded)))
    {
        return None;
    }
    // A module the page loads that inserts HTML runs the handlers it holds: when the page
    // spells a dynamic import (a data block's markup), the world is open (review 8 B8).
    part.page_imports = spells_import(text);
    if scripts {
        part.watched = Some(Arc::new(Index::with_strings(text, &strings)));
    }
    Some(part)
}

/// Whether a page's markup outside its scripts (`markup`) spells a dynamic `import` (`import(`,
/// `import (`, `import /* … */ (`): code an event handler's attribute or a `javascript:` URL
/// runs, which no script of the page holds.
fn markup_imports(markup: &str) -> bool {
    markup.match_indices("import").any(|(at, _)| {
        let rest = markup[at + "import".len()..].trim_start();
        rest.starts_with('(') || rest.starts_with("/*") || rest.starts_with("//")
    })
}

/// Whether a page's script (`body`, of the page `page`) inserts HTML whose code the walk does
/// not read (review 7 N4): `document.write` and `createContextualFragment` run the scripts they
/// insert, so either one does; `innerHTML`, `outerHTML`, `insertAdjacentHTML`, `DOMParser`,
/// `setHTMLUnsafe` and `parseHTMLUnsafe` insert markup whose handlers (`onclick`, a
/// `javascript:` URL) run, so one does where the page's text spells a dynamic `import` once its
/// JavaScript escapes (`\u0028`, `\x28`) and HTML references (`&#40;`) are decoded: a data
/// block's HTML parsed and inserted. Markup built of the page's own literals and no `import`
/// (a marketing page's counters) runs nothing that loads a module, under the ordinary-JS
/// premise (no keyword built from pieces, no `eval`).
fn inserts_html(body: &str, page: &str) -> bool {
    let (writes, inserts) = html_sinks(body);
    writes || (inserts && spells_import(page))
}

/// Whether code (`body`) writes HTML whose scripts run (`document.write`,
/// `createContextualFragment`, a frame's `srcdoc`), and whether it inserts HTML whose handlers run (`innerHTML`,
/// `outerHTML`, `insertAdjacentHTML`, `DOMParser`, `setHTMLUnsafe`, `parseHTMLUnsafe`).
fn html_sinks(body: &str) -> (bool, bool) {
    // `document.write`, `contentDocument.write`, `writeln`; a frame's `srcdoc` (its document
    // runs its scripts with the page's origin and base URL, review 9 O5).
    let writes = [
        "ocument.write",
        "createContextualFragment",
        "srcdoc",
        "srcDoc",
    ]
    .iter()
    .any(|sink| body.contains(sink));
    // Each sink but `DOMParser` spells `HTML`: the others are looked for only where it is.
    let inserts = body.contains("DOMParser")
        || (body.contains("HTML")
            && [
                "innerHTML",
                "outerHTML",
                "insertAdjacentHTML",
                "setHTMLUnsafe",
                "parseHTMLUnsafe",
            ]
            .iter()
            .any(|sink| body.contains(sink)));
    (writes, inserts)
}

/// Whether `text` spells a dynamic `import` ([`markup_imports`]) once its JavaScript escapes
/// (`\u0028`, `\x28`), its HTML references (`&#40;`) and then its percent-encoding (`%28`, as
/// a `javascript:` URL is decoded, review 8 B9) are decoded.
fn spells_import(text: &str) -> bool {
    let decoded = decode_references(&decode_escapes(text)).into_owned();
    markup_imports(&decoded) || (decoded.contains('%') && markup_imports(&percent_decode(&decoded)))
}

/// `text` with its percent-encoding decoded (`%28` is `(`), as a `javascript:` URL is before it
/// runs; an invalid UTF-8 sequence becomes U+FFFD.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        solid_kernel::work::tick();
        if bytes[at] == b'%'
            && let Some(hex) = bytes.get(at + 1..at + 3)
            && let Ok(hex) = std::str::from_utf8(hex)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            at += 3;
            continue;
        }
        out.push(bytes[at]);
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `text` with its JavaScript escapes decoded (`\u0028`, `\u{28}`, `\x28`), as `JSON.parse` or
/// a string literal gives them: what a data block's string spells once parsed. Other escapes
/// are kept as written.
fn decode_escapes(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('\\') {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        solid_kernel::work::tick();
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let (digits, used) = if let Some(braced) = after.strip_prefix("u{") {
            match braced.find('}') {
                Some(end) => (&braced[..end], 3 + end),
                None => ("", 0),
            }
        } else if let Some(four) = after.strip_prefix('u') {
            (four.get(..4).unwrap_or(""), 5)
        } else if let Some(two) = after.strip_prefix('x') {
            (two.get(..2).unwrap_or(""), 3)
        } else {
            ("", 0)
        };
        match u32::from_str_radix(digits, 16)
            .ok()
            .and_then(char::from_u32)
        {
            Some(decoded) if !digits.is_empty() => {
                out.push(decoded);
                rest = &after[used..];
            }
            _ => {
                out.push('\\');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    std::borrow::Cow::Owned(out)
}

/// `text` with its HTML character references decoded, as the browser decodes an attribute's
/// value before running it as a handler: decimal and hexadecimal (`&#40;`, `&#x28;`, the `;`
/// optional) and the named ones that spell JavaScript's punctuation and white space
/// (`&lpar;`, `&sol;`, `&ast;`, `&Tab;`, `&NewLine;`, …). Decoded once (`&amp;#40;` is
/// `&#40;`, as the browser reads it).
fn decode_references(text: &str) -> std::borrow::Cow<'_, str> {
    const NAMED: [(&str, char); 22] = [
        ("lpar", '('),
        ("rpar", ')'),
        ("sol", '/'),
        ("ast", '*'),
        ("midast", '*'),
        ("Tab", '\t'),
        ("NewLine", '\n'),
        ("nbsp", '\u{a0}'),
        ("NonBreakingSpace", '\u{a0}'),
        ("period", '.'),
        ("colon", ':'),
        ("semi", ';'),
        ("comma", ','),
        ("quot", '"'),
        ("QUOT", '"'),
        ("apos", '\''),
        ("amp", '&'),
        ("AMP", '&'),
        ("lt", '<'),
        ("gt", '>'),
        ("plus", '+'),
        ("equals", '='),
    ];
    if !text.contains('&') {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        solid_kernel::work::tick();
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let decoded = if let Some(number) = after.strip_prefix('#') {
            let (hex, digits) = match number.strip_prefix(['x', 'X']) {
                Some(digits) => (true, digits),
                None => (false, number),
            };
            let length = digits
                .find(|c: char| {
                    !(if hex {
                        c.is_ascii_hexdigit()
                    } else {
                        c.is_ascii_digit()
                    })
                })
                .unwrap_or(digits.len());
            (length > 0)
                .then(|| u32::from_str_radix(&digits[..length], if hex { 16 } else { 10 }).ok())
                .flatten()
                .map(|code| {
                    let used = 1 + usize::from(hex) + length;
                    let used = used + usize::from(after[used..].starts_with(';'));
                    (char::from_u32(code).unwrap_or('\u{fffd}'), used)
                })
        } else {
            NAMED.iter().find_map(|(name, decoded)| {
                after
                    .strip_prefix(name)
                    .map(|tail| (*decoded, name.len() + usize::from(tail.starts_with(';'))))
            })
        };
        match decoded {
            Some((decoded, used)) => {
                out.push(decoded);
                rest = &after[used..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    std::borrow::Cow::Owned(out)
}

/// The value of the attribute `name` (lowercase) of one tag (`tag`, `tag_lower` its lowercase),
/// if written, as written.
fn tag_attribute<'t>(tag: &'t str, tag_lower: &str, name: &str) -> Option<&'t str> {
    let mut from = 0;
    while let Some(found_at) = tag_lower[from..].find(name) {
        let start = from + found_at;
        from = start + name.len();
        if tag_lower[..start]
            .chars()
            .next_back()
            .is_some_and(|before| !before.is_whitespace())
        {
            continue;
        }
        let rest = tag[start + name.len()..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim_start();
        return Some(match rest.chars().next() {
            Some(quote @ ('"' | '\'')) => rest[1..].split(quote).next().unwrap_or(""),
            _ => rest
                .split(|c: char| c.is_whitespace() || c == '>')
                .next()
                .unwrap_or(""),
        });
    }
    None
}

/// The names `scoping`'s program reads as values with no binding, sorted.
fn globals_of(scoping: &Scoping) -> Vec<String> {
    let mut names: Vec<String> = scoping
        .root_unresolved_references()
        .iter()
        .filter(|(_, references)| {
            references
                .iter()
                .any(|&id| !scoping.get_reference(id).flags().is_type_only())
        })
        .map(|(name, _)| name.to_string())
        .collect();
    names.sort_unstable();
    names
}

/// How the file a non-graph walk reads (`path`, `text`) loads modules, the names it reads with
/// no binding, and whether it drives a bundler the world cannot model; `None` when it does not
/// parse or is too deep.
fn disk_loads(path: &str, text: &str) -> Option<DiskRead> {
    let allocator = Allocator::default();
    let source_type = solid_syntax::lenient_source_type(path);
    let module = solid_syntax::parse_source(&allocator, text, source_type).ok()?;
    if !solid_semantic::depth::within(&module.program, solid_check::depth::MAX_PLANNED_DEPTH) {
        return None;
    }
    let semantic = SemanticBuilder::new()
        .with_build_nodes(false)
        .build(&module.program)
        .semantic;
    Some(DiskRead {
        loads: loads_of(text, &module.program, semantic.scoping()),
        globals: globals_of(semantic.scoping()),
        bundler_open: crate::foreign_config::drives_bundler(&module.program)
            && crate::foreign_config::program_opens(&module.program, semantic.scoping()),
        configurable: configurable(text, &module.program, semantic.scoping()),
    })
}

/// How `program` (`text`) loads modules outside its imports: not closed when by a computed
/// name not traced (`import(` or `require(` of no literal, `require.context`), with its glob
/// patterns and the specifiers it loads by name outside the graph's imports (`require`, a
/// test runner's mocks); evaluating when it runs code from a string (`eval`, `Function`): that
/// code can load the module only by a name the file's text holds, so the text is watched.
/// Walked only when a word of these appears.
fn loads_of(text: &str, program: &Program<'_>, scoping: &Scoping) -> LoadFacts {
    let mut facts = LoadFacts {
        closed: true,
        ..LoadFacts::default()
    };
    let needles = [
        "eval",
        "Function",
        "require",
        "ock",
        "Actual",
        "import.meta",
    ];
    // The graph's own prefilter (`crate::scan`): a comment may sit between `import` and its
    // `(` (`import /* c */ (…)`, review 4).
    let dynamic_import = solid_summary::shape::spells_import_expression(program, &['(', '/']);
    if !dynamic_import && !needles.iter().any(|needle| text.contains(needle)) {
        return facts;
    }
    // Linear in the text, as the parse is.
    solid_kernel::work::add(text.len());
    let mut constants = Constants::default();
    constants.visit_program(program);
    let mut loads = Loads {
        facts: &mut facts,
        scoping,
        constants: std::mem::take(&mut constants.literals),
        computed: Vec::new(),
        open: false,
        evaluates: false,
        hot_inert: FxHashSet::default(),
    };
    loads.visit_program(program);
    let (open, evaluates, computed) = (loads.open, loads.evaluates, loads.computed);
    if open {
        facts.closed = false;
        return facts;
    }
    // A computed specifier: the pattern of its last path segment, where traced.
    for span in computed {
        match segment_at(program, scoping, &constants, span, 0) {
            Some(pattern) => facts.globs.push(pattern),
            None => {
                facts.closed = false;
                return facts;
            }
        }
    }
    facts.evaluates = evaluates;
    facts
}

/// Whether the glob `pattern` (one path segment: `*`, `?`, `{a,b}`, `[…]` and `**`) may match
/// `name`. Classes match any character (it may match more, never less).
fn glob_matches(pattern: &str, name: &str) -> bool {
    if let Some(open) = pattern.find('{')
        && let Some(close) = pattern[open..].find('}')
    {
        let close = open + close;
        return pattern[open + 1..close].split(',').any(|choice| {
            glob_matches(
                &format!("{}{choice}{}", &pattern[..open], &pattern[close + 1..]),
                name,
            )
        });
    }
    fn matches(pattern: &[char], name: &[char]) -> bool {
        match pattern.split_first() {
            None => name.is_empty(),
            Some(('*', rest)) => (0..=name.len()).any(|skip| matches(rest, &name[skip..])),
            Some(('?', rest)) => !name.is_empty() && matches(rest, &name[1..]),
            Some(('[', rest)) => match rest.iter().position(|&c| c == ']') {
                Some(end) => !name.is_empty() && matches(&rest[end + 1..], &name[1..]),
                None => false,
            },
            Some((&c, rest)) => {
                name.first()
                    .is_some_and(|&first| first.eq_ignore_ascii_case(&c))
                    && matches(rest, &name[1..])
            }
        }
    }
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    matches(&pattern, &name)
}

/// The package a bare specifier names (`@scope/name` or `name`).
fn package_name(specifier: &str) -> &str {
    let mut segments = specifier.splitn(3, '/');
    let first = segments.next().unwrap_or("");
    match (first.starts_with('@'), segments.next()) {
        (true, Some(second)) => &specifier[..first.len() + 1 + second.len()],
        _ => first,
    }
}

/// Whether npm accepts `name` as a package's (a `node:` builtin included).
fn valid_package_name(name: &str) -> bool {
    if name.starts_with("node:") {
        return true;
    }
    let part = |part: &str| {
        !part.is_empty()
            && !part.starts_with(['.', '_'])
            && part.chars().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.' | '_' | '~')
            })
            && !part.starts_with('~')
    };
    match name.strip_prefix('@') {
        Some(scoped) => scoped
            .split_once('/')
            .is_some_and(|(scope, name)| part(scope) && part(name)),
        None => part(name),
    }
}

/// Whether the module's package keeps it from outside importers: `private`, or an `exports`
/// map with no pattern and nothing named like the module.
/// The nearest `package.json` above `path`, within `root`, read.
fn manifest(path: &Path, root: &Path) -> Option<serde_json::Value> {
    let manifest = path
        .ancestors()
        .skip(1)
        .take_while(|directory| directory.starts_with(root))
        .map(|directory| directory.join("package.json"))
        .find(|manifest| manifest.is_file())?;
    serde_json::from_str(&std::fs::read_to_string(manifest).ok()?).ok()
}

fn unpublished(manifest: Option<&serde_json::Value>, names: &Names) -> bool {
    let Some(manifest) = manifest else {
        return false;
    };
    if manifest.get("private") == Some(&serde_json::Value::Bool(true)) {
        return true;
    }
    let Some(exports) = manifest.get("exports") else {
        return false;
    };
    let mut strings = Vec::new();
    collect_strings(exports, &mut strings);
    for field in ["main", "module", "browser"] {
        match manifest.get(field) {
            Some(serde_json::Value::String(target)) => strings.push(target.clone()),
            Some(serde_json::Value::Object(_)) => return false,
            _ => {}
        }
    }
    strings
        .iter()
        .all(|target| !target.contains('*') && !names.named_in(target))
}

/// Every key and string value under `value`.
fn collect_strings(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(string) => out.push(string.clone()),
        serde_json::Value::Array(items) => {
            for item in items {
                collect_strings(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                out.push(key.clone());
                collect_strings(item, out);
            }
        }
        _ => {}
    }
}

/// The top-level functions `program` exports under names none of them `default` (nor by
/// `export =`): each function's span (a `function` declaration's, or the arrow's or function
/// expression's a declarator binds), and its export names.
fn export_facts(program: &Program<'_>, scoping: &Scoping) -> (Vec<(Span, Vec<String>)>, Vec<Span>) {
    // Each top-level function: its span, binding and whether exported where declared.
    let mut functions: Vec<(Span, String, bool, Option<SymbolId>)> = Vec::new();
    for statement in &program.body {
        solid_kernel::work::tick();
        let (declaration, exported) = match statement {
            Statement::ExportDeclaration(export) => (&export.declaration, true),
            _ => match statement.as_declaration() {
                Some(declaration) => (declaration, false),
                None => continue,
            },
        };
        match declaration {
            Declaration::FunctionDeclaration(function) => {
                if let Some(id) = &function.id {
                    functions.push((
                        function.span,
                        id.name.to_string(),
                        exported,
                        id.symbol_id.get(),
                    ));
                }
            }
            Declaration::VariableDeclaration(variables) => {
                for declarator in &variables.declarations {
                    if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                        (&declarator.id, &declarator.init)
                    {
                        let span = match init.without_parentheses() {
                            Expression::ArrowFunctionExpression(arrow) => arrow.span,
                            Expression::FunctionExpression(function) => function.span,
                            _ => continue,
                        };
                        functions.push((span, id.name.to_string(), exported, id.symbol_id.get()));
                    }
                }
            }
            _ => {}
        }
    }
    // The names `export { local as name }` gives each local, and the locals exported as the
    // default.
    let mut renamed: FxHashMap<&str, Vec<String>> = FxHashMap::default();
    let mut defaults: FxHashSet<&str> = FxHashSet::default();
    for statement in &program.body {
        solid_kernel::work::tick();
        match statement {
            Statement::ExportNamedDeclaration(export) => {
                for specifier in &export.specifiers {
                    if let Some(local) = export_local(&specifier.local) {
                        renamed
                            .entry(local)
                            .or_default()
                            .push(specifier.exported.name().to_string());
                    }
                }
            }
            Statement::ExportDefaultDeclaration(export) => {
                if let ExportDefaultDeclarationKind::Identifier(identifier) = &export.declaration {
                    defaults.insert(identifier.name.as_str());
                }
            }
            Statement::TSExportAssignment(_) => return (Vec::new(), Vec::new()),
            _ => {}
        }
    }
    // The references that are an element's name (`<C>`): the module renders the binding.
    struct Tags(FxHashSet<ReferenceId>);
    impl<'a> Visit<'a> for Tags {
        fn visit_jsx_opening_element(&mut self, it: &oxc_ast::ast::JSXOpeningElement<'a>) {
            solid_kernel::work::tick();
            if let JSXElementName::IdentifierReference(identifier) = &it.name
                && let Some(reference) = identifier.reference_id.get()
            {
                self.0.insert(reference);
            }
            oxc_ast_visit::walk::walk_jsx_opening_element(self, it);
        }
    }
    let mut tags: Option<Tags> = None;
    let mut exports = Vec::new();
    let mut rendered = Vec::new();
    for (span, local, exported, symbol) in functions {
        if defaults.contains(local.as_str()) {
            continue;
        }
        let mut names = Vec::new();
        if exported {
            names.push(local.clone());
        }
        names.extend(renamed.get(local.as_str()).into_iter().flatten().cloned());
        if names.is_empty() || names.iter().any(|name| name == "default") {
            continue;
        }
        let tags = tags.get_or_insert_with(|| {
            let mut tags = Tags(FxHashSet::default());
            tags.visit_program(program);
            tags
        });
        if symbol.is_some_and(|symbol| {
            scoping
                .get_resolved_reference_ids(symbol)
                .iter()
                .any(|id| tags.0.contains(id))
        }) {
            rendered.push(span);
        }
        exports.push((span, names));
    }
    (exports, rendered)
}

fn export_local<'a>(name: &'a ModuleExportName<'_>) -> Option<&'a str> {
    match name {
        ModuleExportName::IdentifierReference(identifier) => Some(identifier.name.as_str()),
        ModuleExportName::IdentifierName(identifier) => Some(identifier.name.as_str()),
        ModuleExportName::StringLiteral(_) => None,
    }
}

/// The names each top-level local is exported under (value exports): its own name where an
/// `export` declares it, and each `export { local as name }`. A name the module exports only
/// through `export *`, or not at all, is no local's: what an import of it reaches is not known
/// here.
fn exported_locals(program: &Program<'_>) -> FxHashMap<String, Vec<String>> {
    let mut exported: FxHashMap<String, Vec<String>> = FxHashMap::default();
    for statement in &program.body {
        solid_kernel::work::tick();
        match statement {
            Statement::ExportDeclaration(export) => {
                let mut add = |name: &str| {
                    exported
                        .entry(name.to_owned())
                        .or_default()
                        .push(name.to_owned());
                };
                match &export.declaration {
                    Declaration::FunctionDeclaration(function) => {
                        if let Some(id) = &function.id {
                            add(id.name.as_str());
                        }
                    }
                    Declaration::VariableDeclaration(variables) => {
                        for declarator in &variables.declarations {
                            for id in declarator.id.get_binding_identifiers() {
                                add(id.name.as_str());
                            }
                        }
                    }
                    Declaration::ClassDeclaration(class) => {
                        if let Some(id) = &class.id {
                            add(id.name.as_str());
                        }
                    }
                    _ => {}
                }
            }
            Statement::ExportNamedDeclaration(export) if !export.export_kind.is_type() => {
                for specifier in &export.specifiers {
                    if specifier.export_kind.is_type() {
                        continue;
                    }
                    if let Some(local) = export_local(&specifier.local) {
                        exported
                            .entry(local.to_owned())
                            .or_default()
                            .push(specifier.exported.name().to_string());
                    }
                }
            }
            _ => {}
        }
    }
    exported
}

/// Whether the top-level binding `id` (a module's `function` or `const`: a second declaration
/// of either is a syntax error in a module) is never written.
fn declared_once_unwritten(scoping: &Scoping, id: &oxc_ast::ast::BindingIdentifier<'_>) -> bool {
    id.symbol_id.get().is_some_and(|symbol| {
        scoping
            .get_resolved_references(symbol)
            .all(|reference| !reference.is_write())
    })
}

/// [`FileFacts::free_exports`]: the names the module exports ([`exported_locals`]) a
/// top-level `function` (with a body) or `const` binding, declared once and never written,
/// free when a `function` naming no `this` ([`names_this`]), or a `const` arrow or function
/// expression naming none.
fn free_exports(
    program: &Program<'_>,
    scoping: &Scoping,
    exported: &FxHashMap<String, Vec<String>>,
) -> Vec<String> {
    // Declared twice at the top: not proven.
    let set = |name: &str, holds: bool, found: &mut FxHashMap<String, bool>| {
        found
            .entry(name.to_owned())
            .and_modify(|seen| *seen = false)
            .or_insert(holds);
    };
    let mut found: FxHashMap<String, bool> = FxHashMap::default();
    for statement in &program.body {
        solid_kernel::work::tick();
        let declaration = match statement {
            Statement::ExportDeclaration(export) => Some(&export.declaration),
            _ => statement.as_declaration(),
        };
        match declaration {
            Some(Declaration::FunctionDeclaration(function)) if function.body.is_some() => {
                if let Some(id) = &function.id {
                    set(
                        id.name.as_str(),
                        !names_this(function) && declared_once_unwritten(scoping, id),
                        &mut found,
                    );
                }
            }
            Some(Declaration::VariableDeclaration(variables))
                if variables.kind == oxc_ast::ast::VariableDeclarationKind::Const =>
            {
                for declarator in &variables.declarations {
                    if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                        (&declarator.id, &declarator.init)
                    {
                        let holds = declared_once_unwritten(scoping, id)
                            && match init.without_parentheses() {
                                Expression::ArrowFunctionExpression(_) => true,
                                Expression::FunctionExpression(function) => !names_this(function),
                                _ => false,
                            };
                        set(id.name.as_str(), holds, &mut found);
                    }
                }
            }
            _ => {}
        }
    }
    let mut names: Vec<String> = found
        .iter()
        .filter(|(_, holds)| **holds)
        .flat_map(|(local, _)| exported.get(local).into_iter().flatten().cloned())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// [`FileFacts::returns_free`]: each top-level `function` the module exports
/// ([`exported_locals`]), declared once, never written, neither `async` nor a generator (its
/// call gives a promise or an iterator, not what it returns), whose every own `return` gives
/// an array literal: the indices where each holds a function naming no `this` (an arrow, or a
/// binding [`free_bindings`] proves free from this module alone).
fn returns_free(
    program: &Program<'_>,
    scoping: &Scoping,
    frees: &FxHashMap<SymbolId, Free2>,
    exported: &FxHashMap<String, Vec<String>>,
) -> Vec<(String, u32)> {
    let mut pairs = Vec::new();
    for statement in &program.body {
        solid_kernel::work::tick();
        let declaration = match statement {
            Statement::ExportDeclaration(export) => Some(&export.declaration),
            _ => statement.as_declaration(),
        };
        let Some(Declaration::FunctionDeclaration(function)) = declaration else {
            continue;
        };
        let (Some(id), Some(body)) = (&function.id, &function.body) else {
            continue;
        };
        if function.generator || function.r#async || !declared_once_unwritten(scoping, id) {
            continue;
        }
        let Some(names) = exported.get(id.name.as_str()) else {
            continue;
        };
        let mut returns = Returns {
            scoping,
            frees,
            arrays: Vec::new(),
        };
        returns.visit_function_body(body);
        let Some(arrays) = returns
            .arrays
            .into_iter()
            .collect::<Option<Vec<Vec<bool>>>>()
        else {
            continue;
        };
        let Some(length) = arrays.iter().map(Vec::len).min() else {
            continue;
        };
        for index in 0..length {
            if arrays.iter().all(|array| array[index]) {
                for name in names {
                    pairs.push((name.clone(), u32::try_from(index).unwrap_or(u32::MAX)));
                }
            }
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    pairs
}

/// The own `return`s of one function body ([`returns_free`]): for each, the freedom of each
/// element of the array literal it gives (`None`: no array literal).
struct Returns<'s> {
    scoping: &'s Scoping,
    frees: &'s FxHashMap<SymbolId, Free2>,
    arrays: Vec<Option<Vec<bool>>>,
}

impl<'a> Visit<'a> for Returns<'_> {
    fn visit_return_statement(&mut self, it: &oxc_ast::ast::ReturnStatement<'a>) {
        solid_kernel::work::tick();
        let array = match it.argument.as_ref().map(Expression::get_inner_expression) {
            Some(Expression::ArrayExpression(array)) => Some(
                array
                    .elements
                    .iter()
                    .map(|element| {
                        match element
                            .as_expression()
                            .map(Expression::get_inner_expression)
                        {
                            Some(Expression::ArrowFunctionExpression(_)) => true,
                            Some(Expression::Identifier(identifier)) => identifier
                                .reference_id
                                .get()
                                .and_then(|reference| {
                                    self.scoping.get_reference(reference).symbol_id()
                                })
                                .is_some_and(|symbol| self.frees.get(&symbol) == Some(&Free2::Yes)),
                            _ => false,
                        }
                    })
                    .collect(),
            ),
            _ => None,
        };
        self.arrays.push(array);
        oxc_ast_visit::walk::walk_return_statement(self, it);
    }

    fn visit_function(&mut self, _: &oxc_ast::ast::Function<'a>, _: oxc_syntax::scope::ScopeFlags) {
    }

    fn visit_arrow_function_expression(&mut self, _: &oxc_ast::ast::ArrowFunctionExpression<'a>) {}
}

/// A binding's freedom as [`free_bindings`] finds it: free, not, or as the module it imports
/// decides.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Free2 {
    Yes,
    No,
    Deferred(Free),
}

/// What `program` does with each module it imports ([`ImportFacts`]), and whether some
/// `import(…)` has no literal. `frees` and `namespaces` ([`free_bindings`]) decide whether
/// a value passed is a function naming no `this`.
fn importer_facts(
    program: &Program<'_>,
    scoping: &Scoping,
    frees: &FxHashMap<SymbolId, Free2>,
    namespaces: &FxHashMap<SymbolId, String>,
) -> (Vec<ImportFacts>, bool) {
    let mut facts: Vec<ImportFacts> = Vec::new();
    let mut index: FxHashMap<String, usize> = FxHashMap::default();
    let mut entry = |specifier: &str, facts: &mut Vec<ImportFacts>| -> usize {
        *index.entry(specifier.to_owned()).or_insert_with(|| {
            facts.push(ImportFacts {
                specifier: specifier.to_owned(),
                ..ImportFacts::default()
            });
            facts.len() - 1
        })
    };
    // Named value imports and namespaces, by binding: the module's entry and the name.
    let mut named: FxHashMap<SymbolId, (usize, String)> = FxHashMap::default();
    let mut spaces: FxHashMap<SymbolId, usize> = FxHashMap::default();
    for statement in &program.body {
        solid_kernel::work::tick();
        match statement {
            Statement::ImportDeclaration(import) if !import.import_kind.is_type() => {
                let Some(specifier) = import.source.value.as_str() else {
                    continue;
                };
                let at = entry(specifier, &mut facts);
                for item in import.specifiers.iter().flatten() {
                    match item {
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(namespace) => {
                            if let Some(symbol) = namespace.local.symbol_id.get() {
                                spaces.insert(symbol, at);
                            }
                        }
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => {}
                        ImportDeclarationSpecifier::ImportSpecifier(item) => {
                            if !item.import_kind.is_type()
                                && let Some(symbol) = item.local.symbol_id.get()
                            {
                                named.insert(symbol, (at, item.imported.name().to_string()));
                            }
                        }
                    }
                }
            }
            Statement::ExportFromDeclaration(export) if !export.export_kind.is_type() => {
                let Some(specifier) = export.source.value.as_str() else {
                    continue;
                };
                let at = entry(specifier, &mut facts);
                for item in &export.specifiers {
                    if !item.export_kind.is_type() {
                        facts[at].handed.push(item.local.name().to_string());
                    }
                }
            }
            Statement::ExportAllDeclaration(export) if !export.export_kind.is_type() => {
                if let Some(specifier) = export.source.value.as_str() {
                    let at = entry(specifier, &mut facts);
                    facts[at].whole = true;
                }
            }
            Statement::TSImportEqualsDeclaration(import) if !import.import_kind.is_type() => {
                if let TSModuleReference::ExternalModuleReference(external) =
                    &import.module_reference
                    && let Some(specifier) = external.expression.value.as_str()
                {
                    let at = entry(specifier, &mut facts);
                    facts[at].whole = true;
                }
            }
            _ => {}
        }
    }
    // `import(…)`: destructured by static keys, or bound whole to a namespace.
    let mut dynamic = DynamicImports {
        accounted: FxHashSet::default(),
        namespaces: Vec::new(),
        handed: Vec::new(),
        whole: Vec::new(),
        computed: false,
    };
    dynamic.visit_program(program);
    for (specifier, key) in dynamic.handed {
        let at = entry(&specifier, &mut facts);
        facts[at].handed.push(key);
    }
    for specifier in dynamic.whole {
        let at = entry(&specifier, &mut facts);
        facts[at].whole = true;
    }
    for (symbol, specifier) in dynamic.namespaces {
        let at = entry(&specifier, &mut facts);
        spaces.insert(symbol, at);
    }
    // The elements naming an import, and every reference at an element's name.
    let mut elements = Elements {
        scoping,
        named: &named,
        spaces: &spaces,
        frees,
        namespaces,
        names: FxHashSet::default(),
        members: FxHashMap::default(),
        deep: FxHashMap::default(),
        rendered: FxHashMap::default(),
    };
    elements.visit_program(program);
    let Elements {
        names,
        members,
        deep,
        rendered,
        ..
    } = elements;
    // Static member reads of a namespace outside JSX.
    let mut reads = MemberReads {
        scoping,
        spaces: &spaces,
        reads: FxHashMap::default(),
    };
    reads.visit_program(program);
    let reads = reads.reads;
    for (&symbol, (at, name)) in &named {
        solid_kernel::work::tick();
        let only = scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .filter(|&&id| scoping.get_reference(id).flags().is_value())
            .all(|id| names.contains(id));
        facts[*at].named.push((name.clone(), only));
    }
    for (&symbol, &at) in &spaces {
        for &id in scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .filter(|&&id| scoping.get_reference(id).flags().is_value())
        {
            solid_kernel::work::tick();
            if members.contains_key(&id) {
                continue;
            }
            match reads.get(&id).or_else(|| deep.get(&id)) {
                Some(member) => facts[at].handed.push(member.clone()),
                None => facts[at].whole = true,
            }
        }
    }
    for ((at, name), render) in rendered {
        facts[at].rendered.push(RenderFacts {
            name,
            opaque: render.opaque,
            children: render.children,
            keys: render
                .keys
                .into_iter()
                .map(|(key, (constant, mut frees))| {
                    frees.sort_unstable();
                    frees.dedup();
                    if frees.contains(&Free::No) {
                        frees = vec![Free::No];
                    }
                    (key, constant, frees)
                })
                .collect(),
        });
    }
    for import in &mut facts {
        import.named.sort_unstable();
        import.named.dedup();
        import.handed.sort_unstable();
        import.handed.dedup();
        import.rendered.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        for render in &mut import.rendered {
            render.keys.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        }
    }
    (facts, dynamic.computed)
}

/// The elements one file renders an import's export with, gathered ([`RenderFacts`]).
#[derive(Default)]
struct Render {
    opaque: bool,
    children: bool,
    keys: FxHashMap<String, (bool, Vec<Free>)>,
}

/// The JSX elements of a file: those naming a named import or a namespace's member, and the
/// references at element names.
struct Elements<'s> {
    scoping: &'s Scoping,
    named: &'s FxHashMap<SymbolId, (usize, String)>,
    spaces: &'s FxHashMap<SymbolId, usize>,
    frees: &'s FxHashMap<SymbolId, Free2>,
    namespaces: &'s FxHashMap<SymbolId, String>,
    /// The references that are an element's name (`<C>`, `</C>`).
    names: FxHashSet<ReferenceId>,
    /// The namespace references that are the object of an element's name (`<ns.C>`).
    members: FxHashMap<ReferenceId, String>,
    /// The namespace references deeper in an element's name (`<ns.C.Item>`): `C` read as a
    /// value.
    deep: FxHashMap<ReferenceId, String>,
    rendered: FxHashMap<(usize, String), Render>,
}

impl Elements<'_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
    }

    /// The import an element's name renders, recording the references in it.
    fn name(&mut self, name: &JSXElementName<'_>) -> Option<(usize, String)> {
        match name {
            JSXElementName::IdentifierReference(identifier) => {
                if let Some(reference) = identifier.reference_id.get() {
                    self.names.insert(reference);
                }
                let symbol = self.symbol(identifier)?;
                self.named.get(&symbol).cloned()
            }
            JSXElementName::MemberExpression(member) => self.member(member),
            _ => None,
        }
    }

    fn member(&mut self, member: &JSXMemberExpression<'_>) -> Option<(usize, String)> {
        match &member.object {
            JSXMemberExpressionObject::IdentifierReference(object) => {
                let property = member.property.name.to_string();
                if let Some(reference) = object.reference_id.get() {
                    self.members.insert(reference, property.clone());
                }
                let symbol = self.symbol(object)?;
                let &at = self.spaces.get(&symbol)?;
                Some((at, property))
            }
            JSXMemberExpressionObject::MemberExpression(inner) => {
                // `<ns.C.Item>`: the innermost object's member is read as a value.
                let mut inner: &JSXMemberExpression<'_> = inner;
                loop {
                    match &inner.object {
                        JSXMemberExpressionObject::IdentifierReference(object) => {
                            if let Some(reference) = object.reference_id.get() {
                                self.deep.insert(reference, inner.property.name.to_string());
                            }
                            return None;
                        }
                        JSXMemberExpressionObject::MemberExpression(next) => inner = next,
                        JSXMemberExpressionObject::ThisExpression(_) => return None,
                    }
                }
            }
            JSXMemberExpressionObject::ThisExpression(_) => None,
        }
    }

    /// Whether a value passed names no `this` when called as the props' method.
    fn free(&self, expression: &Expression<'_>) -> Option<Free> {
        match expression.without_parentheses() {
            Expression::ArrowFunctionExpression(_)
            | Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => None,
            Expression::FunctionExpression(function) => names_this(function).then_some(Free::No),
            Expression::Identifier(identifier) => {
                match self
                    .symbol(identifier)
                    .and_then(|symbol| self.frees.get(&symbol))
                {
                    Some(Free2::Yes) => None,
                    Some(Free2::Deferred(free)) => Some(free.clone()),
                    Some(Free2::No) | None => Some(Free::No),
                }
            }
            // `A.f`, `A` a namespace import: its export `f`.
            Expression::StaticMemberExpression(member) => match &member.object {
                Expression::Identifier(object) => Some(
                    self.symbol(object)
                        .and_then(|symbol| self.namespaces.get(&symbol))
                        .map_or(Free::No, |specifier| {
                            Free::Import(specifier.clone(), member.property.name.to_string())
                        }),
                ),
                _ => Some(Free::No),
            },
            _ => Some(Free::No),
        }
    }

    fn element(&self, element: &JSXElement<'_>, render: &mut Render) {
        // Each key's last writer at this element.
        let mut last: FxHashMap<&str, (bool, Option<Free>)> = FxHashMap::default();
        for item in &element.opening_element.attributes {
            match item {
                JSXAttributeItem::SpreadAttribute(_) => render.opaque = true,
                JSXAttributeItem::Attribute(attribute) => {
                    let JSXAttributeName::Identifier(name) = &attribute.name else {
                        render.opaque = true;
                        continue;
                    };
                    let key = name.name.as_str();
                    let value = if key == "ref" {
                        (false, Some(Free::No))
                    } else {
                        match &attribute.value {
                            None | Some(JSXAttributeValue::StringLiteral(_)) => (true, None),
                            Some(JSXAttributeValue::ExpressionContainer(container)) => {
                                match container.expression.as_expression() {
                                    Some(expression) => (
                                        solid_semantic::jsx::is_static_expression(expression),
                                        self.free(expression),
                                    ),
                                    None => (false, Some(Free::No)),
                                }
                            }
                            Some(_) => (false, Some(Free::No)),
                        }
                    };
                    last.insert(key, value);
                }
            }
        }
        for (key, (constant, free)) in last {
            let entry = render
                .keys
                .entry(key.to_owned())
                .or_insert((true, Vec::new()));
            entry.0 &= constant;
            entry.1.extend(free);
        }
        if element
            .children
            .iter()
            .any(solid_semantic::jsx::component_child_kept)
        {
            render.children = true;
        }
    }
}

impl<'a> Visit<'a> for Elements<'_> {
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        solid_kernel::work::tick();
        let renders = self.name(&element.opening_element.name);
        if let Some(closing) = &element.closing_element {
            self.name(&closing.name);
        }
        if let Some(renders) = renders {
            let mut render = self.rendered.remove(&renders).unwrap_or_default();
            self.element(element, &mut render);
            self.rendered.insert(renders, render);
        }
        oxc_ast_visit::walk::walk_jsx_element(self, element);
    }
}

/// The static member reads of a namespace outside JSX (`ns.f`), by reference.
struct MemberReads<'s> {
    scoping: &'s Scoping,
    spaces: &'s FxHashMap<SymbolId, usize>,
    reads: FxHashMap<ReferenceId, String>,
}

impl<'a> Visit<'a> for MemberReads<'_> {
    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(object) = &it.object
            && let Some(reference) = object.reference_id.get()
            && self
                .scoping
                .get_reference(reference)
                .symbol_id()
                .is_some_and(|symbol| self.spaces.contains_key(&symbol))
        {
            self.reads.insert(reference, it.property.name.to_string());
        }
        oxc_ast_visit::walk::walk_static_member_expression(self, it);
    }
}

/// Whether `importer` only renders the module's component (`exported` names) in JSX, each
/// element passing the prop [`Want`] asks as it asks, from the importer's stored facts.
fn renders_constant<R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: FactsOf<'_>,
    importer: FileId,
    module: FileId,
    exported: &[String],
    want: Want,
) -> bool {
    let Some(path) = graph.path(importer) else {
        return false;
    };
    if path.ends_with(".tsrx") {
        return false;
    }
    let mut specifiers: FxHashSet<&str> = FxHashSet::default();
    let mut dynamic = false;
    for (record, target) in graph.imports(importer) {
        if target == Target::File(module) && record.kind != ImportKind::TypeOnly {
            dynamic |= record.kind == ImportKind::Dynamic;
            specifiers.insert(record.specifier.as_str());
        }
    }
    if specifiers.is_empty() {
        return true;
    }
    let Some(found) = facts(importer) else {
        return false;
    };
    if found.opaque || (dynamic && found.computed_import) {
        return false;
    }
    let component = |name: &str| exported.iter().any(|export| export == name);
    found
        .imports
        .iter()
        .filter(|import| specifiers.contains(import.specifier.as_str()))
        .all(|import| {
            !import.whole
                && !import.handed.iter().any(|name| component(name))
                && !import
                    .named
                    .iter()
                    .any(|(name, only)| !only && component(name))
                && import
                    .rendered
                    .iter()
                    .filter(|render| component(&render.name))
                    .all(|render| {
                        !render.opaque
                            && !(render.children && Ask::props_key("children") == want.key())
                            && render
                                .keys
                                .iter()
                                .filter(|(key, ..)| Ask::props_key(key) == want.key())
                                .all(|(_, constant, frees)| match want {
                                    Want::Constant(_) => *constant,
                                    Want::ThisFree(_) => frees
                                        .iter()
                                        .all(|free| free_holds(graph, facts, importer, free)),
                                })
                    })
        })
}

/// Whether `importer` renders the module's component (`exported` names) in JSX at least once.
fn renders<R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: FactsOf<'_>,
    importer: FileId,
    module: FileId,
    exported: &[String],
) -> bool {
    let specifiers: FxHashSet<&str> = graph
        .imports(importer)
        .filter(|(record, target)| {
            *target == Target::File(module) && record.kind != ImportKind::TypeOnly
        })
        .map(|(record, _)| record.specifier.as_str())
        .collect();
    !specifiers.is_empty()
        && facts(importer).is_some_and(|found| {
            found
                .imports
                .iter()
                .filter(|import| specifiers.contains(import.specifier.as_str()))
                .any(|import| {
                    import
                        .rendered
                        .iter()
                        .any(|render| exported.contains(&render.name))
                })
        })
}

/// Whether `free`, deferred to the module an import of `importer` names, holds there.
fn free_holds<R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: FactsOf<'_>,
    importer: FileId,
    free: &Free,
) -> bool {
    let specifier = match free {
        Free::No => return false,
        Free::Import(specifier, _) | Free::Returns(specifier, ..) => specifier,
    };
    let check = |module: &FileFacts| match free {
        Free::No => false,
        Free::Import(_, name) => module.free_exports.iter().any(|free| free == name),
        Free::Returns(_, name, index) => module
            .returns_free
            .iter()
            .any(|(free, at)| free == name && at == index),
    };
    graph.imports(importer).any(|(record, target)| {
        record.specifier == *specifier
            && record.kind != ImportKind::TypeOnly
            && matches!(target, Target::File(file) if facts(file).is_some_and(|module| !module.opaque && check(&module)))
    })
}

/// The loads of one file ([`loads_of`]).
struct Loads<'w> {
    facts: &'w mut LoadFacts,
    scoping: &'w Scoping,
    /// The `const` bindings holding a literal.
    constants: FxHashMap<SymbolId, String>,
    /// The specifiers computed otherwise, by span: [`segment_at`]'s to trace.
    computed: Vec<Span>,
    /// Something loads a module by a computed name.
    open: bool,
    /// Something runs code from a string.
    evaluates: bool,
    /// The `import.meta.hot` reads (by span start) that load nothing: a test, a member that
    /// loads no module (`dispose`, `data`, `on`, …), a self-accept with no callback.
    hot_inert: FxHashSet<u32>,
}

/// `import.meta.hot`.
fn is_hot(expression: &Expression<'_>) -> bool {
    matches!(expression.without_parentheses(), Expression::StaticMemberExpression(member)
        if member.property.name == "hot" && matches!(member.object, Expression::ImportMeta(_)))
}

impl Loads<'_> {
    /// `expression`'s `import.meta.hot`, when it is one, counted as loading nothing.
    fn hot_inert(&mut self, expression: &Expression<'_>) {
        if is_hot(expression) {
            self.hot_inert
                .insert(expression.without_parentheses().span().start);
        }
    }
    /// A literal specifier or pattern: a string, a template with no substitution, or a
    /// `const` binding holding one.
    fn literal(&self, expression: &Expression<'_>) -> Option<String> {
        match expression.without_parentheses() {
            Expression::Identifier(identifier) => identifier
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                .and_then(|symbol| self.constants.get(&symbol))
                .cloned(),
            expression => literal(expression),
        }
    }

    /// The first argument's literal (a glob's: or an array of them), recorded; open when
    /// there is none.
    fn first_literal(&mut self, call: &CallExpression<'_>, glob: bool) {
        let Some(argument) = call.arguments.first().and_then(Argument::as_expression) else {
            self.open = true;
            return;
        };
        let literals: Option<Vec<String>> = match argument.without_parentheses() {
            Expression::ArrayExpression(array) if glob => array
                .elements
                .iter()
                .map(|element| {
                    element
                        .as_expression()
                        .and_then(|element| self.literal(element))
                })
                .collect(),
            expression => self.literal(expression).map(|literal| vec![literal]),
        };
        match literals {
            Some(literals) if glob => self.facts.globs.extend(literals),
            Some(literals) => self.facts.loaded.extend(literals),
            None if glob => self.open = true,
            None => self.computed.push(argument.span()),
        }
    }
}

impl<'a> Visit<'a> for Loads<'_> {
    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        if literal(&it.source).is_none() {
            // A name holding the literal: the graph did not see that import.
            match self.literal(&it.source) {
                Some(specifier) => self.facts.loaded.push(specifier),
                None => self.computed.push(it.source.span()),
            }
        }
        oxc_ast_visit::walk::walk_import_expression(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        // Any reference: `(0, eval)(…)` runs it too.
        if it.name == "eval" {
            self.evaluates = true;
        }
    }

    fn visit_new_expression(&mut self, it: &oxc_ast::ast::NewExpression<'a>) {
        if constructs_code(&it.callee) {
            self.evaluates = true;
        }
        oxc_ast_visit::walk::walk_new_expression(self, it);
    }

    // Types run nothing.
    fn visit_ts_type(&mut self, _: &oxc_ast::ast::TSType<'a>) {}

    // A test of `import.meta.hot` loads nothing.
    fn visit_if_statement(&mut self, it: &oxc_ast::ast::IfStatement<'a>) {
        self.hot_inert(&it.test);
        oxc_ast_visit::walk::walk_if_statement(self, it);
    }

    fn visit_logical_expression(&mut self, it: &oxc_ast::ast::LogicalExpression<'a>) {
        self.hot_inert(&it.left);
        oxc_ast_visit::walk::walk_logical_expression(self, it);
    }

    fn visit_conditional_expression(&mut self, it: &oxc_ast::ast::ConditionalExpression<'a>) {
        self.hot_inert(&it.test);
        oxc_ast_visit::walk::walk_conditional_expression(self, it);
    }

    fn visit_unary_expression(&mut self, it: &oxc_ast::ast::UnaryExpression<'a>) {
        self.hot_inert(&it.argument);
        oxc_ast_visit::walk::walk_unary_expression(self, it);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        let property = it.property.name.as_str();
        if property == "eval" {
            self.evaluates = true;
        }
        // HMR: `accept(deps, cb)` and `acceptExports(…, cb)` hand the callback a module (its
        // own new version, or another's) that may render the component where the graph cannot
        // see; only these members are known to load nothing.
        if matches!(
            property,
            "dispose" | "prune" | "data" | "on" | "off" | "send" | "invalidate" | "decline"
        ) {
            self.hot_inert(&it.object);
        }
        if property == "hot"
            && matches!(it.object, Expression::ImportMeta(_))
            && !self.hot_inert.contains(&it.span.start)
        {
            self.open = true;
        }
        if property == "context"
            && matches!(&it.object, Expression::Identifier(object) if object.name == "require")
        {
            self.open = true;
        }
        oxc_ast_visit::walk::walk_static_member_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        solid_kernel::work::tick();
        if constructs_code(&it.callee) {
            self.evaluates = true;
        }
        if it.arguments.is_empty()
            && let Expression::StaticMemberExpression(member) = it.callee.without_parentheses()
            && member.property.name == "accept"
        {
            self.hot_inert(&member.object);
        }
        match it.callee.without_parentheses() {
            Expression::Identifier(callee) if callee.name == "require" => {
                self.first_literal(it, false);
            }
            Expression::StaticMemberExpression(member) => {
                let property = member.property.name.as_str();
                if matches!(member.object, Expression::ImportMeta(_))
                    && property.starts_with("glob")
                {
                    self.first_literal(it, true);
                } else if matches!(
                    property,
                    "mock"
                        | "doMock"
                        | "unmock"
                        | "importActual"
                        | "requireActual"
                        | "importMock"
                        | "requireMock"
                        | "createMockFromModule"
                ) {
                    self.first_literal(it, false);
                }
            }
            _ => {}
        }
        oxc_ast_visit::walk::walk_call_expression(self, it);
    }
}

/// A string, or a template with no substitution.
fn literal(expression: &Expression<'_>) -> Option<String> {
    match expression.without_parentheses() {
        Expression::StringLiteral(literal) => literal.value.as_str().map(str::to_owned),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => template
            .quasis
            .first()
            .and_then(|quasi| quasi.value.cooked.as_ref())
            .and_then(|cooked| cooked.as_str())
            .map(str::to_owned),
        _ => None,
    }
}

/// The `const` bindings holding a literal, every `const` binding's initializer (by span), and
/// every imported binding's module and imported name (`default`, `*` for a namespace).
#[derive(Default)]
struct Constants {
    literals: FxHashMap<SymbolId, String>,
    inits: FxHashMap<SymbolId, Span>,
    /// A `const x = require("…")` namespace: the `require` reference, which must have no
    /// binding.
    imports: FxHashMap<SymbolId, (String, String, Option<ReferenceId>)>,
}

impl Constants {
    /// The module and imported name of `symbol`'s import, if it is one.
    fn import(&self, scoping: &Scoping, symbol: SymbolId) -> Option<(&str, &str)> {
        let (source, name, require) = self.imports.get(&symbol)?;
        if let Some(require) = require
            && scoping.get_reference(*require).symbol_id().is_some()
        {
            return None;
        }
        Some((source, name))
    }

    /// The function of Node's `path` or `url` module `callee` names (`join`, `path.join`,
    /// `path.posix.join`, `posix.join`), resolved through its binding (a local `resolve` is
    /// none, review 5 P3); the global `String` (no binding) too.
    fn path_function(&self, scoping: &Scoping, callee: &Expression<'_>) -> Option<String> {
        let symbol = |identifier: &IdentifierReference<'_>| {
            identifier
                .reference_id
                .get()
                .map(|reference| scoping.get_reference(reference).symbol_id())
        };
        let path_module = |source: &str| {
            matches!(
                source.strip_prefix("node:").unwrap_or(source),
                "path" | "path/posix" | "path/win32" | "url"
            )
        };
        match callee.get_inner_expression() {
            Expression::Identifier(identifier) => match symbol(identifier)? {
                None => (identifier.name == "String").then(|| "String".to_owned()),
                Some(bound) => {
                    let (source, name) = self.import(scoping, bound)?;
                    path_module(source).then(|| name.to_owned())
                }
            },
            Expression::StaticMemberExpression(member) => {
                let mut object = member.object.get_inner_expression();
                let mut posix = false;
                if let Expression::StaticMemberExpression(inner) = object
                    && matches!(inner.property.name.as_str(), "posix" | "win32")
                {
                    object = inner.object.get_inner_expression();
                    posix = true;
                }
                let Expression::Identifier(object) = object else {
                    return None;
                };
                let (source, name) = self.import(scoping, symbol(object)??)?;
                (path_module(source)
                    && (matches!(name, "default" | "*")
                        || (!posix && matches!(name, "posix" | "win32"))))
                .then(|| member.property.name.to_string())
            }
            _ => None,
        }
    }

    /// Whether `callee` is the global `URL` or `URL` imported from Node's `url` module.
    fn url_class(&self, scoping: &Scoping, callee: &Expression<'_>) -> bool {
        let Expression::Identifier(identifier) = callee.get_inner_expression() else {
            return false;
        };
        let Some(reference) = identifier.reference_id.get() else {
            return false;
        };
        match scoping.get_reference(reference).symbol_id() {
            None => identifier.name == "URL",
            Some(bound) => self.import(scoping, bound).is_some_and(|(source, name)| {
                source.strip_prefix("node:").unwrap_or(source) == "url" && name == "URL"
            }),
        }
    }
}

impl<'a> Visit<'a> for Constants {
    fn visit_import_declaration(&mut self, it: &oxc_ast::ast::ImportDeclaration<'a>) {
        let Some(source) = it.source.value.as_str() else {
            return;
        };
        for specifier in it.specifiers.iter().flatten() {
            let (local, imported) = match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(named) => {
                    (&named.local, named.imported.name().as_str().to_owned())
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => {
                    (&default.local, "default".to_owned())
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(namespace) => {
                    (&namespace.local, "*".to_owned())
                }
            };
            if let Some(symbol) = local.symbol_id.get() {
                self.imports
                    .insert(symbol, (source.to_owned(), imported, None));
            }
        }
    }

    fn visit_variable_declaration(&mut self, it: &oxc_ast::ast::VariableDeclaration<'a>) {
        if it.kind == oxc_ast::ast::VariableDeclarationKind::Const {
            for declarator in &it.declarations {
                if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                    && let Some(symbol) = id.symbol_id.get()
                {
                    self.inits.insert(symbol, init.span());
                    if let Some(value) = literal(init) {
                        self.literals.insert(symbol, value);
                    }
                    // `const path = require("node:path")`: the module's namespace (a `require`
                    // a local binding shadows is no import: its callee has a binding).
                    if let Expression::CallExpression(call) = init.get_inner_expression()
                        && let Expression::Identifier(callee) = call.callee.get_inner_expression()
                        && callee.name == "require"
                        && let Some(reference) = callee.reference_id.get()
                        && call.arguments.len() == 1
                        && let Some(source) = call.arguments[0].as_expression().and_then(literal)
                    {
                        self.imports
                            .insert(symbol, (source, "*".to_owned(), Some(reference)));
                    }
                }
            }
        }
        oxc_ast_visit::walk::walk_variable_declaration(self, it);
    }
}

/// The `import(…)` expressions of a file: `const { a, b } = await import(…)` (static keys,
/// no rest: those keys handed), `const ns = await import(…)` (a namespace); any other of a
/// literal hands on the module whole.
struct DynamicImports {
    /// The imports read so (by span start).
    accounted: FxHashSet<u32>,
    namespaces: Vec<(SymbolId, String)>,
    handed: Vec<(String, String)>,
    whole: Vec<String>,
    /// Some `import(…)` of no literal.
    computed: bool,
}

impl<'a> Visit<'a> for DynamicImports {
    fn visit_variable_declarator(&mut self, it: &oxc_ast::ast::VariableDeclarator<'a>) {
        if let Some(init) = &it.init
            && let Expression::AwaitExpression(awaited) = init.without_parentheses()
            && let Expression::ImportExpression(import) = awaited.argument.without_parentheses()
            && let Some(specifier) = literal(&import.source)
        {
            match &it.id {
                BindingPattern::ObjectPattern(pattern) if pattern.rest.is_none() => {
                    let keys: Option<Vec<String>> = pattern
                        .properties
                        .iter()
                        .map(|property| {
                            property
                                .key
                                .static_name()
                                .and_then(|key| key.as_str().map(str::to_owned))
                        })
                        .collect();
                    if let Some(keys) = keys {
                        self.accounted.insert(import.span.start);
                        self.handed
                            .extend(keys.into_iter().map(|key| (specifier.clone(), key)));
                    }
                }
                BindingPattern::BindingIdentifier(binding) => {
                    if let Some(symbol) = binding.symbol_id.get() {
                        self.accounted.insert(import.span.start);
                        self.namespaces.push((symbol, specifier));
                    }
                }
                _ => {}
            }
        }
        oxc_ast_visit::walk::walk_variable_declarator(self, it);
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        match literal(&it.source) {
            None => self.computed = true,
            Some(specifier) => {
                if !self.accounted.contains(&it.span.start) {
                    self.whole.push(specifier);
                }
            }
        }
        oxc_ast_visit::walk::walk_import_expression(self, it);
    }
}

/// Whether a non-arrow function's own code names `this`, `super` or `arguments` (a nested
/// non-arrow function's are its own).
fn names_this(function: &oxc_ast::ast::Function<'_>) -> bool {
    let mut finder = ThisFinder { found: false };
    if let Some(body) = &function.body {
        finder.visit_function_body(body);
    }
    finder.visit_formal_parameters(&function.params);
    finder.found
}

struct ThisFinder {
    found: bool,
}

impl<'a> Visit<'a> for ThisFinder {
    fn visit_this_expression(&mut self, _: &oxc_ast::ast::ThisExpression) {
        self.found = true;
    }

    fn visit_super(&mut self, _: &oxc_ast::ast::Super) {
        self.found = true;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if it.name == "arguments" {
            self.found = true;
        }
    }

    fn visit_function(&mut self, _: &oxc_ast::ast::Function<'a>, _: oxc_syntax::scope::ScopeFlags) {
    }

    fn visit_class(&mut self, _: &oxc_ast::ast::Class<'a>) {
        // A class's field initializers and methods have their own `this`; its `extends`
        // expression is the enclosing one's: counted, to be safe.
        self.found = true;
    }
}

/// The file's bindings of a function no reference writes, and whether it names no `this`: a
/// `function` declaration or a declarator initialized by an arrow or a function expression
/// ([`names_this`]; an arrow never does); a value import of another module's export (as that
/// module decides, [`Free::Import`]); an array-destructured `const` of a direct call of an
/// imported function ([`Free::Returns`]); the accessors and setters `solid-js`'s
/// `createSignal`, `createMemo` and `createStore` give (Solid's own functions, which read no
/// `this`); a test runner's mock (`vi.fn()`, `jest.fn()`, with no implementation or an
/// arrow), unless the file names `contexts` or `instances` (the mock's records of `this`) or
/// uses the binding otherwise than as an assertion's argument or one tag's attribute, or as
/// a key's value a local function returns to callers holding that key the same way
/// ([`MockUses`]). A binding declared twice (`var`) is not free.
/// With the namespace imports, by binding: the specifier.
fn free_bindings(
    program: &Program<'_>,
    scoping: &Scoping,
    source: &str,
) -> (FxHashMap<SymbolId, Free2>, FxHashMap<SymbolId, String>) {
    struct Bindings<'s> {
        scoping: &'s Scoping,
        /// Value imports of other modules, by binding: the specifier and the imported name.
        project: FxHashMap<SymbolId, (String, String)>,
        /// The file reads a mock's records of `this`.
        records: bool,
        found: FxHashMap<SymbolId, Free2>,
        modules: FxHashMap<SymbolId, String>,
        /// Value imports from `solid-js` and the test runners, by binding: the imported name.
        named: FxHashMap<SymbolId, (bool, String)>,
        /// The bindings of the mocks found free.
        mocks: Vec<SymbolId>,
    }
    impl Bindings<'_> {
        fn add(&mut self, id: &oxc_ast::ast::BindingIdentifier<'_>, free: Free2) {
            let Some(symbol) = id.symbol_id.get() else {
                return;
            };
            // Declared twice (`var f = …; var f = …`): the last declarator run wins, and one
            // declarator with no initializer, or another kind, adds nothing here.
            let unwritten = self.scoping.symbol_redeclarations(symbol).is_empty()
                && self
                    .scoping
                    .get_resolved_references(symbol)
                    .all(|reference| !reference.is_write());
            self.found
                .insert(symbol, if unwritten { free } else { Free2::No });
        }

        fn add_free(&mut self, id: &oxc_ast::ast::BindingIdentifier<'_>, free: bool) {
            self.add(id, if free { Free2::Yes } else { Free2::No });
        }

        /// The imported name `identifier` binds from `solid-js` (`true`) or a test runner.
        fn imported(&self, identifier: &IdentifierReference<'_>) -> Option<&(bool, String)> {
            let symbol = identifier
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())?;
            self.named.get(&symbol)
        }

        /// `vi.fn()`/`jest.fn()` with no implementation or an arrow: `vi`/`jest` imported
        /// from the runner, or the runner's global (no binding).
        fn mock(&self, call: &CallExpression<'_>) -> bool {
            let Expression::StaticMemberExpression(member) = call.callee.without_parentheses()
            else {
                return false;
            };
            let Expression::Identifier(runner) = &member.object else {
                return false;
            };
            let global = runner.reference_id.get().is_some_and(|reference| {
                self.scoping.get_reference(reference).symbol_id().is_none()
            });
            member.property.name == "fn"
                && ((global && matches!(runner.name.as_str(), "vi" | "jest"))
                    || self.imported(runner).is_some_and(|(solid, name)| {
                        !solid && matches!(name.as_str(), "vi" | "jest")
                    }))
                && !self.records
                && match call.arguments.as_slice() {
                    [] => true,
                    [argument] => matches!(
                        argument
                            .as_expression()
                            .map(Expression::without_parentheses),
                        Some(Expression::ArrowFunctionExpression(_))
                    ),
                    _ => false,
                }
        }

        /// A direct call of `solid-js`'s `names`.
        fn solid_call(&self, init: &Expression<'_>, names: &[&str]) -> bool {
            let Expression::CallExpression(call) = init.get_inner_expression() else {
                return false;
            };
            let Expression::Identifier(callee) = call.callee.get_inner_expression() else {
                return false;
            };
            self.imported(callee)
                .is_some_and(|(solid, name)| *solid && names.contains(&name.as_str()))
        }

        /// A direct call of another module's function, imported: the specifier and the name.
        fn project_call(&self, init: &Expression<'_>) -> Option<(String, String)> {
            let Expression::CallExpression(call) = init.get_inner_expression() else {
                return None;
            };
            let Expression::Identifier(callee) = call.callee.get_inner_expression() else {
                return None;
            };
            let symbol = callee
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())?;
            self.project.get(&symbol).cloned()
        }
    }
    impl<'a> Visit<'a> for Bindings<'_> {
        fn visit_import_declaration(&mut self, it: &oxc_ast::ast::ImportDeclaration<'a>) {
            if it.import_kind.is_type() {
                return;
            }
            let Some(specifier) = it.source.value.as_str() else {
                return;
            };
            let solid = specifier == "solid-js";
            let runner = matches!(specifier, "vitest" | "@jest/globals");
            for item in it.specifiers.iter().flatten() {
                match item {
                    ImportDeclarationSpecifier::ImportSpecifier(named) => {
                        if named.import_kind.is_type() {
                            continue;
                        }
                        let imported = named.imported.name().to_string();
                        if solid || runner {
                            if let Some(symbol) = named.local.symbol_id.get() {
                                self.named.insert(symbol, (solid, imported));
                            }
                        } else {
                            self.add(
                                &named.local,
                                Free2::Deferred(Free::Import(
                                    specifier.to_owned(),
                                    imported.clone(),
                                )),
                            );
                            if let Some(symbol) = named.local.symbol_id.get() {
                                self.project
                                    .insert(symbol, (specifier.to_owned(), imported));
                            }
                        }
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(namespace) => {
                        if !solid
                            && !runner
                            && let Some(symbol) = namespace.local.symbol_id.get()
                        {
                            self.modules.insert(symbol, specifier.to_owned());
                        }
                    }
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => {}
                }
            }
        }

        fn visit_variable_declarator(&mut self, it: &oxc_ast::ast::VariableDeclarator<'a>) {
            match (&it.id, &it.init) {
                (BindingPattern::BindingIdentifier(id), Some(init)) => {
                    match init.without_parentheses() {
                        Expression::ArrowFunctionExpression(_) => self.add_free(id, true),
                        Expression::FunctionExpression(function) => {
                            self.add_free(id, !names_this(function));
                        }
                        Expression::CallExpression(call) if self.mock(call) => {
                            self.add_free(id, true);
                            if let Some(symbol) = id.symbol_id.get() {
                                self.mocks.push(symbol);
                            }
                        }
                        init if self.solid_call(init, &["createMemo"]) => self.add_free(id, true),
                        _ => {}
                    }
                }
                (BindingPattern::ArrayPattern(pattern), Some(init))
                    if self.solid_call(init, &["createSignal", "createStore"]) =>
                {
                    for element in &pattern.elements {
                        if let oxc_ast::ast::ArrayPatternElement::BindingIdentifier(id) = element {
                            self.add_free(id, true);
                        }
                    }
                }
                // `const [get, set] = make(…)`, `make` an imported function whose every own
                // `return` gives an array literal holding a free function there.
                (BindingPattern::ArrayPattern(pattern), Some(init)) => {
                    if let Some((specifier, name)) = self.project_call(init) {
                        for (index, element) in pattern.elements.iter().enumerate() {
                            if let oxc_ast::ast::ArrayPatternElement::BindingIdentifier(id) =
                                element
                            {
                                self.add(
                                    id,
                                    Free2::Deferred(Free::Returns(
                                        specifier.clone(),
                                        name.clone(),
                                        u32::try_from(index).unwrap_or(u32::MAX),
                                    )),
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
            oxc_ast_visit::walk::walk_variable_declarator(self, it);
        }

        fn visit_function(
            &mut self,
            it: &oxc_ast::ast::Function<'a>,
            flags: oxc_syntax::scope::ScopeFlags,
        ) {
            if it.is_declaration()
                && let Some(id) = &it.id
            {
                self.add_free(id, !names_this(it));
            }
            oxc_ast_visit::walk::walk_function(self, it, flags);
        }
    }
    let mut bindings = Bindings {
        scoping,
        project: FxHashMap::default(),
        records: source.contains("contexts") || source.contains("instances"),
        found: FxHashMap::default(),
        modules: FxHashMap::default(),
        named: FxHashMap::default(),
        mocks: Vec::new(),
    };
    bindings.visit_program(program);
    if !bindings.mocks.is_empty() {
        // A mock is free only while nothing can set its implementation
        // (`mockImplementation(function () { this… })`, `mockReturnThis`, a helper handed the
        // mock): every reference is an assertion's argument (`expect(f)`, `expect` the runner's)
        // or an attribute's value on elements of one tag (the component asked).
        // A reference may also be a key's value in an object a local function returns
        // (`return { onChange }`), when every call of that function binds its result to a name
        // read only by other keys or by an assertion of that key (`expect(b.onChange)`), or
        // destructures that key to a binding held the same way.
        let mut uses = MockUses {
            scoping,
            named: &bindings.named,
            allowed: FxHashSet::default(),
            tags: FxHashMap::default(),
            functions: FxHashMap::default(),
            current: Vec::new(),
            carried: FxHashMap::default(),
            calls: FxHashMap::default(),
            members: FxHashMap::default(),
            expected: FxHashSet::default(),
            exported: FxHashSet::default(),
        };
        uses.visit_program(program);
        for statement in &program.body {
            let function = match statement {
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::FunctionDeclaration(function) => function.id.as_ref(),
                    Declaration::VariableDeclaration(variables) => {
                        for declarator in &variables.declarations {
                            for id in declarator.id.get_binding_identifiers() {
                                uses.exported.extend(id.symbol_id.get());
                            }
                        }
                        None
                    }
                    _ => None,
                },
                Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                        function.id.as_ref()
                    }
                    _ => None,
                },
                _ => None,
            };
            uses.exported
                .extend(function.and_then(|id| id.symbol_id.get()));
        }
        for symbol in std::mem::take(&mut bindings.mocks) {
            let mut tags: FxHashSet<&str> = FxHashSet::default();
            // An exported mock (`export const f = vi.fn()`): an importer the file never sees
            // may set its implementation (ATTACKS.md: exported bindings, every export form).
            let held = !uses.exported.contains(&symbol)
                && uses.held(symbol, &mut tags, 0)
                && tags.len() <= 1;
            if !held {
                bindings.found.insert(symbol, Free2::No);
            }
        }
    }
    (bindings.found, bindings.modules)
}

/// The references of a file that only pass a value to an assertion (`expect(f)`, `expect` a
/// test runner's: the global or an import of one) or to one element's attribute (`<C k={f} />`,
/// by the element's tag as written).
struct MockUses<'s> {
    scoping: &'s Scoping,
    /// Value imports from `solid-js` and the test runners ([`free_bindings`]'s).
    named: &'s FxHashMap<SymbolId, (bool, String)>,
    allowed: FxHashSet<ReferenceId>,
    tags: FxHashMap<ReferenceId, String>,
    /// The functions a `const` names (an arrow or a function expression), by start.
    functions: FxHashMap<u32, SymbolId>,
    /// The function whose body is being visited, when a declaration or a `const` names it.
    current: Vec<Option<SymbolId>>,
    /// References that are a key's value in an object a named function returns: the function
    /// and the key.
    carried: FxHashMap<ReferenceId, (SymbolId, String)>,
    /// Callees whose call initializes a declarator, by reference: what the result binds.
    calls: FxHashMap<ReferenceId, Bound>,
    /// References that are the object of a static member: the property and the member.
    members: FxHashMap<ReferenceId, (String, oxc_span::Span)>,
    /// The static members that are an assertion's argument.
    expected: FxHashSet<oxc_span::Span>,
    /// The functions and variables the module exports (another module may call them, or set
    /// a mock's implementation).
    exported: FxHashSet<SymbolId>,
}

/// What a declarator binds the result of a call to.
enum Bound {
    /// `const x = f()`.
    Name(SymbolId),
    /// `const { k: x } = f()`: the keys' bindings (`None` for a nested pattern), and whether a
    /// rest element or a computed key may take any key.
    Keys(FxHashMap<String, Option<SymbolId>>, bool),
}

impl MockUses<'_> {
    /// Whether every reference of `symbol` passes the value only to an assertion or to an
    /// attribute (collecting the tags), or returns it under a key held the same way.
    fn held<'t>(&'t self, symbol: SymbolId, tags: &mut FxHashSet<&'t str>, depth: u32) -> bool {
        if depth > 4 {
            return false;
        }
        self.scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .all(|id| {
                if let Some(tag) = self.tags.get(id) {
                    tags.insert(tag);
                    return true;
                }
                if self.allowed.contains(id) {
                    return true;
                }
                let Some((function, key)) = self.carried.get(id) else {
                    return false;
                };
                !self.exported.contains(function)
                    && self
                        .scoping
                        .get_resolved_references(*function)
                        .all(|reference| !reference.is_write())
                    && self
                        .scoping
                        .get_resolved_reference_ids(*function)
                        .iter()
                        .all(|call| match self.calls.get(call) {
                            Some(Bound::Name(name)) => {
                                self.scoping.symbol_redeclarations(*name).is_empty()
                                    && self.scoping.get_resolved_reference_ids(*name).iter().all(
                                        |read| {
                                            !self.scoping.get_reference(*read).is_write()
                                                && self.members.get(read).is_some_and(
                                                    |(property, member)| {
                                                        property != key
                                                            || self.expected.contains(member)
                                                    },
                                                )
                                        },
                                    )
                            }
                            Some(Bound::Keys(keys, open)) => {
                                !open
                                    && match keys.get(key) {
                                        None => true,
                                        Some(None) => false,
                                        Some(Some(binding)) => self.held(*binding, tags, depth + 1),
                                    }
                            }
                            None => false,
                        })
            })
    }

    /// Notes the references `value` returns under a key, from `function`.
    fn carry(&mut self, value: &Expression<'_>) {
        let Some(Some(function)) = self.current.last().copied() else {
            return;
        };
        let Expression::ObjectExpression(object) = value.without_parentheses() else {
            return;
        };
        for item in &object.properties {
            if let oxc_ast::ast::ObjectPropertyKind::ObjectProperty(property) = item
                && let Ok(Some(key)) = crate::builds::key_name(&property.key)
                && let Expression::Identifier(value) = property.value.without_parentheses()
                && let Some(reference) = value.reference_id.get()
            {
                self.carried.insert(reference, (function, key.to_owned()));
            }
        }
    }
}

impl<'a> Visit<'a> for MockUses<'_> {
    fn visit_variable_declarator(&mut self, it: &oxc_ast::ast::VariableDeclarator<'a>) {
        if let Some(init) = &it.init {
            match (init.without_parentheses(), &it.id) {
                (
                    Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_),
                    BindingPattern::BindingIdentifier(id),
                ) => {
                    if let Some(symbol) = id.symbol_id.get() {
                        self.functions
                            .insert(init.without_parentheses().span().start, symbol);
                    }
                }
                (Expression::CallExpression(call), pattern) => {
                    if let Expression::Identifier(callee) = call.callee.without_parentheses()
                        && let Some(reference) = callee.reference_id.get()
                    {
                        let bound = match pattern {
                            BindingPattern::BindingIdentifier(id) => {
                                id.symbol_id.get().map(Bound::Name)
                            }
                            BindingPattern::ObjectPattern(pattern) => {
                                let mut keys = FxHashMap::default();
                                let mut open = pattern.rest.is_some();
                                for property in &pattern.properties {
                                    let binding = match &property.value {
                                        BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
                                        BindingPattern::AssignmentPattern(assigned) => {
                                            match &assigned.left {
                                                BindingPattern::BindingIdentifier(id) => {
                                                    id.symbol_id.get()
                                                }
                                                _ => None,
                                            }
                                        }
                                        _ => None,
                                    };
                                    match crate::builds::key_name(&property.key) {
                                        Ok(Some(key)) => {
                                            keys.insert(key.to_owned(), binding);
                                        }
                                        Ok(None) => {}
                                        Err(()) => open = true,
                                    }
                                }
                                Some(Bound::Keys(keys, open))
                            }
                            _ => None,
                        };
                        if let Some(bound) = bound {
                            self.calls.insert(reference, bound);
                        }
                    }
                }
                _ => {}
            }
        }
        oxc_ast_visit::walk::walk_variable_declarator(self, it);
    }

    fn visit_function(
        &mut self,
        it: &oxc_ast::ast::Function<'a>,
        flags: oxc_syntax::scope::ScopeFlags,
    ) {
        let symbol = if it.is_declaration() {
            it.id.as_ref().and_then(|id| id.symbol_id.get())
        } else {
            self.functions.get(&it.span.start).copied()
        };
        self.current.push(symbol);
        oxc_ast_visit::walk::walk_function(self, it, flags);
        self.current.pop();
    }

    fn visit_arrow_function_expression(&mut self, it: &oxc_ast::ast::ArrowFunctionExpression<'a>) {
        self.current
            .push(self.functions.get(&it.span.start).copied());
        if let Some(body) = it.body.as_expression() {
            self.carry(body);
        }
        oxc_ast_visit::walk::walk_arrow_function_expression(self, it);
        self.current.pop();
    }

    fn visit_return_statement(&mut self, it: &oxc_ast::ast::ReturnStatement<'a>) {
        if let Some(argument) = &it.argument {
            self.carry(argument);
        }
        oxc_ast_visit::walk::walk_return_statement(self, it);
    }

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(object) = &it.object
            && let Some(reference) = object.reference_id.get()
        {
            self.members
                .insert(reference, (it.property.name.to_string(), it.span));
        }
        oxc_ast_visit::walk::walk_static_member_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        solid_kernel::work::tick();
        if let Expression::Identifier(callee) = it.callee.without_parentheses()
            && callee.name == "expect"
            && callee.reference_id.get().is_some_and(|reference| {
                match self.scoping.get_reference(reference).symbol_id() {
                    None => true,
                    Some(symbol) => self
                        .named
                        .get(&symbol)
                        .is_some_and(|(solid, name)| !solid && name == "expect"),
                }
            })
            && let [argument] = it.arguments.as_slice()
        {
            match argument
                .as_expression()
                .map(Expression::without_parentheses)
            {
                Some(Expression::Identifier(value)) => {
                    if let Some(reference) = value.reference_id.get() {
                        self.allowed.insert(reference);
                    }
                }
                Some(Expression::StaticMemberExpression(member)) => {
                    self.expected.insert(member.span);
                }
                _ => {}
            }
        }
        oxc_ast_visit::walk::walk_call_expression(self, it);
    }

    fn visit_jsx_element(&mut self, it: &JSXElement<'a>) {
        solid_kernel::work::tick();
        let tag = it.opening_element.name.to_string();
        for item in &it.opening_element.attributes {
            if let JSXAttributeItem::Attribute(attribute) = item
                && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                && let Some(Expression::Identifier(value)) = container
                    .expression
                    .as_expression()
                    .map(Expression::without_parentheses)
                && let Some(reference) = value.reference_id.get()
            {
                self.tags.insert(reference, tag.clone());
            }
        }
        oxc_ast_visit::walk::walk_jsx_element(self, it);
    }
}

/// The pattern of the last path segment of the specifier spanning `span` in `program`
/// ([`segment_of`]); `None` when not traced.
fn segment_at(
    program: &oxc_ast::ast::Program<'_>,
    scoping: &Scoping,
    constants: &Constants,
    span: Span,
    depth: u32,
) -> Option<String> {
    struct Find<'f> {
        scoping: &'f Scoping,
        constants: &'f Constants,
        span: Span,
        depth: u32,
        found: Option<Option<String>>,
        program: &'f oxc_ast::ast::Program<'f>,
    }
    impl<'a> Visit<'a> for Find<'_> {
        fn visit_expression(&mut self, it: &Expression<'a>) {
            if self.found.is_some() {
                return;
            }
            if it.span() == self.span {
                self.found = Some(segment_of(
                    self.program,
                    self.scoping,
                    self.constants,
                    it,
                    self.depth,
                ));
                return;
            }
            oxc_ast_visit::walk::walk_expression(self, it);
        }
    }
    if depth > 8 {
        return None;
    }
    let mut find = Find {
        scoping,
        constants,
        span,
        depth,
        found: None,
        program,
    };
    find.visit_program(program);
    find.found.flatten()
}

/// A glob of the last path segment a specifier expression gives: a string's or a template's
/// (each substitution `*`), through a `const` binding, `join`/`resolve`'s last argument,
/// `pathToFileURL`/`fileURLToPath`/`String`/`normalize`'s first (Node's `path` and `url`
/// functions and the global `String`, each through its binding: [`Constants::path_function`]),
/// `new URL(x, …)`'s `x` (the global or `url`'s `URL`),
/// and `.href`/`.pathname`. `None` when it is none of these, or the segment is empty, `.` or
/// `..` (named by what comes before).
fn segment_of(
    program: &oxc_ast::ast::Program<'_>,
    scoping: &Scoping,
    constants: &Constants,
    expression: &Expression<'_>,
    depth: u32,
) -> Option<String> {
    let last = |path: String| {
        let segment = path.rsplit('/').next().unwrap_or(&path).to_owned();
        (!matches!(segment.as_str(), "" | "." | "..")).then_some(segment)
    };
    let argument = |call_arguments: &[Argument<'_>], last_one: bool| {
        let argument = if last_one {
            call_arguments.last()
        } else {
            call_arguments.first()
        }?;
        segment_of(
            program,
            scoping,
            constants,
            argument.as_expression()?,
            depth + 1,
        )
    };
    match expression.get_inner_expression() {
        Expression::StringLiteral(string) => last(string.value.as_str()?.to_owned()),
        Expression::TemplateLiteral(template) => {
            let parts: Option<Vec<&str>> = template
                .quasis
                .iter()
                .map(|quasi| {
                    quasi
                        .value
                        .cooked
                        .as_ref()
                        .and_then(|cooked| cooked.as_str())
                })
                .collect();
            last(parts?.join("*"))
        }
        Expression::Identifier(identifier) => {
            let symbol = identifier
                .reference_id
                .get()
                .and_then(|reference| scoping.get_reference(reference).symbol_id())?;
            segment_at(
                program,
                scoping,
                constants,
                *constants.inits.get(&symbol)?,
                depth + 1,
            )
        }
        Expression::CallExpression(call) => {
            // Through its binding: a local helper named `resolve` is none (review 5 P3).
            let name = constants.path_function(scoping, &call.callee)?;
            if call.arguments.iter().any(Argument::is_spread) {
                return None;
            }
            match name.as_str() {
                "join" | "resolve" => argument(&call.arguments, true),
                "pathToFileURL" | "fileURLToPath" | "String" | "normalize" => {
                    argument(&call.arguments, false)
                }
                _ => None,
            }
        }
        Expression::NewExpression(new)
            if constants.url_class(scoping, &new.callee)
                && !new.arguments.iter().any(Argument::is_spread) =>
        {
            argument(&new.arguments, false)
        }
        Expression::StaticMemberExpression(member)
            if matches!(member.property.name.as_str(), "href" | "pathname") =>
        {
            segment_of(program, scoping, constants, &member.object, depth + 1)
        }
        _ => None,
    }
}

/// `Function` or `x.Function` as a callee: code built from strings.
fn constructs_code(callee: &Expression<'_>) -> bool {
    match callee.get_inner_expression() {
        Expression::Identifier(identifier) => identifier.name == "Function",
        Expression::StaticMemberExpression(member) => member.property.name == "Function",
        _ => false,
    }
}

/// Every module specifier written as a literal in the file at `path` (`text`): its imports and
/// re-exports, `import(…)` and `require(…)`. `None` when it does not parse.
fn specifiers(path: &str, text: &str) -> Option<Vec<String>> {
    struct Named(Vec<String>);
    impl<'a> Visit<'a> for Named {
        fn visit_import_declaration(&mut self, it: &oxc_ast::ast::ImportDeclaration<'a>) {
            self.0.extend(it.source.value.as_str().map(str::to_owned));
        }
        fn visit_export_all_declaration(&mut self, it: &oxc_ast::ast::ExportAllDeclaration<'a>) {
            self.0.extend(it.source.value.as_str().map(str::to_owned));
        }
        fn visit_export_from_declaration(&mut self, it: &oxc_ast::ast::ExportFromDeclaration<'a>) {
            self.0.extend(it.source.value.as_str().map(str::to_owned));
        }
        fn visit_ts_external_module_reference(
            &mut self,
            it: &oxc_ast::ast::TSExternalModuleReference<'a>,
        ) {
            self.0
                .extend(it.expression.value.as_str().map(str::to_owned));
        }
        fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
            self.0.extend(literal(&it.source));
            oxc_ast_visit::walk::walk_import_expression(self, it);
        }
        fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
            if matches!(it.callee.get_inner_expression(), Expression::Identifier(callee) if callee.name == "require")
            {
                self.0.extend(
                    it.arguments
                        .first()
                        .and_then(Argument::as_expression)
                        .and_then(literal),
                );
            }
            oxc_ast_visit::walk::walk_call_expression(self, it);
        }
    }
    solid_kernel::work::add(text.len());
    let allocator = Allocator::default();
    let module =
        solid_syntax::parse_source(&allocator, text, solid_syntax::lenient_source_type(path))
            .ok()?;
    if !solid_semantic::depth::within(&module.program, solid_check::depth::MAX_PLANNED_DEPTH) {
        return None;
    }
    let mut named = Named(Vec::new());
    named.visit_program(&module.program);
    Some(named.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree under the system's temporary directory, removed on drop.
    struct Tree(PathBuf);

    impl Tree {
        fn new(name: &str) -> Tree {
            let root = std::env::temp_dir().join(format!(
                "solid-foreign-listing-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            Tree(std::fs::canonicalize(&root).unwrap())
        }

        fn write(&self, relative: &str, bytes: &[u8]) {
            let path = self.0.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    type Sorted = (Vec<(PathBuf, Kind)>, Vec<PathBuf>, Vec<PathBuf>);

    fn sorted(found: Option<Found>) -> Option<Sorted> {
        let mut found = found?;
        found.files.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        found.entries.sort_unstable();
        found.links.sort_unstable();
        Some((found.files, found.entries, found.links))
    }

    /// The directories read on many threads list what one thread lists: every file, directory
    /// and link, `node_modules` and `.git` left out, and an entry that opens the world opens it
    /// on any thread count.
    #[test]
    fn the_listing_on_many_threads_is_the_listing_on_one() {
        let tree = Tree::new("threads");
        for directory in 0..24 {
            for depth in 0..4 {
                let at = format!("d{directory}/{}", "n/".repeat(depth));
                tree.write(&format!("{at}m{depth}.ts"), b"export const a = 1;\n");
                tree.write(&format!("{at}vite.config.ts"), b"export default {};\n");
                tree.write(&format!("{at}notes.view"), b"<SCRIPT src=x.js></script>");
                tree.write(&format!("{at}sample.raw"), b"<script\0");
                tree.write(&format!("{at}page.html"), b"<p></p>");
            }
        }
        tree.write("package.json", b"{}");
        tree.write("node_modules/p/index.js", b"export {};\n");
        tree.write("d3/node_modules/q/App.vue", b"<template/>");
        tree.write(".git/HEAD", b"ref: x\n");
        tree.write("d4/.git", b"gitdir: x\n");
        #[cfg(unix)]
        std::os::unix::fs::symlink(tree.0.join("d1/n"), tree.0.join("d2/link")).unwrap();
        let one = sorted(Listing::read_directories(&tree.0, &tree.0, 1)).unwrap();
        assert!(one.0.len() > 24 * 4 * 3, "{} files", one.0.len());
        assert!(one.0.iter().all(|(path, _)| {
            !path
                .components()
                .any(|part| part.as_os_str() == "node_modules")
        }));
        assert!(
            one.0
                .iter()
                .any(|(path, kind)| *kind == Kind::Page && path.ends_with("notes.view"))
        );
        assert!(!one.0.iter().any(|(path, _)| path.ends_with("sample.raw")));
        #[cfg(unix)]
        assert_eq!(one.2, vec![tree.0.join("d1/n")]);
        for threads in [2, 3, 8, 32] {
            assert_eq!(
                sorted(Listing::read_directories(&tree.0, &tree.0, threads)),
                Some(one.clone()),
                "{threads} threads"
            );
        }
        // A file another compiler reads imports from, deep in the tree: open on any count.
        tree.write("d17/n/n/n/Widget.svelte", b"<script></script>");
        for threads in [1, 2, 8, 32] {
            assert!(
                Listing::read_directories(&tree.0, &tree.0, threads).is_none(),
                "{threads} threads"
            );
        }
    }
}

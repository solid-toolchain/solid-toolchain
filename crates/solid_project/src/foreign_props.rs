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
//! - *The world is closed.* The module sits in a git repository (the walk's root), and every
//!   file under it but `node_modules` and `.git` is walked on disk. A symlink out of the root,
//!   or one whose target holds the module, opens it; so does a file another compiler reads
//!   imports from (`.mdx`, `.astro`, `.vue`, `.svelte`, `.marko`). A file the graph does not
//!   hold is judged by the literal specifiers it names (code), or by its text (a config,
//!   `package.json`, `tsconfig*.json`, `.babelrc`, an HTML page with a script, code that does
//!   not parse or runs strings): neither may name the module's stem (the file name without its
//!   extension; the directory's name for an `index` file, which `.` and `..` also name), case
//!   aside, between path delimiters. In the graph's files, a load by a computed name opens the
//!   world unless traced to a pattern of the last segment that cannot match the module
//!   (`import.meta.glob` likewise); an untraced one in a browser driver or a config only
//!   watches its text; `require.context` opens it; `eval` and `Function` watch the text. No
//!   import the resolver left outside the project names the stem or the module's own package.
//! - *The package does not publish it.* The nearest `package.json` is `private`, or has an
//!   `exports` map with no pattern and no target (nor `main`, `module`, `browser`) named like
//!   the module.
//! - *Its importers only render it.* The component's export names exclude `default` (and
//!   `export =`); no importer is a `.tsrx` file, re-exports the component (`export *`
//!   included) or uses `import x = require()`; a namespace (static or awaited) is read only
//!   for other members or as `<ns.C>`; a dynamic import is destructured by static keys without
//!   the component's; every value reference to an imported binding of it is a JSX element's
//!   name; and no such element spreads attributes, writes a namespaced one or a `ref`.
//!
//! The project's files are read once, when each is checked: what these tests need of each
//! ([`FileFacts`]) is kept with its results in the store, so a warm load reads none of them
//! again. Files the graph does not hold are read from disk by the walk. Answered when a check
//! asks, kept until the next propagation or disk change ([`Cache::reset`]). The walk's
//! listing of the repository and the files it read from disk stay across edits: only a file
//! added, removed or renamed, a link changed, or a change in the files the graph holds walks
//! the directories again, and only a file changed on disk is read again
//! ([`Cache::disk_changed`]).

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

/// The answers and the walked repositories, until the next reset; what the disk holds, until
/// it changes.
#[derive(Default)]
pub(crate) struct Cache {
    worlds: Mutex<FxHashMap<PathBuf, Option<Arc<World>>>>,
    answers: Mutex<FxHashMap<(FileId, Span, Want), Answer>>,
    disk: Mutex<Disk>,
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

    /// Files created, edited or removed on disk at `paths` ([`Disk::changed`]), and a
    /// [`Cache::reset`].
    pub(crate) fn disk_changed(&mut self, paths: &[&str]) {
        self.disk.get_mut().unwrap().changed(paths);
        self.reset();
    }

    /// [`Ask::PropsConstant`] or [`Ask::PropsThisFree`] (`want`) asked by `file` of the
    /// component whose function spans `span`, from the graph's files' stored facts (`facts`)
    /// and the repository's files on disk the graph does not hold.
    pub(crate) fn answer<R: Resolver>(
        &self,
        graph: &ModuleGraph<R>,
        facts: FactsOf<'_>,
        file: FileId,
        span: Span,
        want: Want,
    ) -> Answer {
        if let Some(&answer) = self.answers.lock().unwrap().get(&(file, span, want)) {
            return answer;
        }
        let answer = if self.holds(graph, facts, file, span, want) {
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
                    World::walk(graph, facts, &root, &mut disk).map(Arc::new)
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
        let exported = facts(file).and_then(|own| {
            own.exports
                .iter()
                .find(|(at, _)| *at == span)
                .map(|(_, names)| names.clone())
        });
        world.closed_for(&names, path, own)
            && unpublished(manifest.as_ref(), &names)
            && match exported {
                Some(exported) => graph.importers(file).iter().all(|&importer| {
                    importer == file
                        || renders_constant(graph, facts, importer, file, &exported, want)
                }),
                None => false,
            }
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
        let aliases = export_aliases(program);
        let (imports, computed_import) = importer_facts(program, scoping, &frees, &namespaces);
        Self {
            opaque: false,
            loads,
            watched,
            exports: export_facts(program),
            free_exports: free_exports(program, scoping, &aliases),
            returns_free: returns_free(program, scoping, &frees, &aliases),
            imports,
            computed_import,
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

impl Names {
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
        Some(Self {
            names,
            index,
            file_name,
        })
    }

    /// Whether `text` may name the module (case-insensitive: a case-insensitive file system
    /// resolves any spelling).
    /// A name counts between path delimiters (`./Row'`, `/Row.tsx`, `"Row"`), not inside a
    /// longer word (`__ROWS__`).
    fn named_in(&self, text: &str) -> bool {
        let lower = text.to_lowercase();
        let before = |c: char| matches!(c, '/' | '\\' | '\'' | '"' | '`');
        let after = |c: char| matches!(c, '.' | '/' | '\\' | '\'' | '"' | '`' | '?' | '#');
        self.names.iter().any(|name| {
            lower.match_indices(name.as_str()).any(|(at, _)| {
                lower[..at].chars().next_back().is_none_or(before)
                    && lower[at + name.len()..].chars().next().is_none_or(after)
            })
        }) || (self.index
            && [
                "'.'", "\".\"", "'..'", "\"..\"", "'./'", "\"./\"", "'../'", "\"../\"",
            ]
            .iter()
            .any(|specifier| text.contains(specifier)))
    }
}

/// What the disk holds for the walk, kept across edits ([`Cache::disk_changed`] drops what a
/// change on disk moves): each repository's [`Listing`], each file read's [`Part`], and each
/// module held summaries only read from disk ([`Module`]).
#[derive(Default)]
struct Disk {
    /// By repository root; `None`: the listing opens the world.
    listings: FxHashMap<PathBuf, Option<Arc<Listing>>>,
    /// By path; `None`: the file opens the world.
    parts: FxHashMap<PathBuf, Option<Arc<Part>>>,
    /// By path, with the metadata it was read under; `None`: the module opens the world.
    modules: FxHashMap<PathBuf, (Stamp, Option<Arc<Module>>)>,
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
    /// Each directory walked, and each symbolic link (a change at one is an add or a
    /// removal).
    entries: FxHashSet<PathBuf>,
    /// The targets of the symbolic links under the root, canonical (all within it).
    links: Vec<PathBuf>,
}

/// What a listed file is to the walk ([`World::disk_file`]'s cases).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// Code the graph may not hold: read when it does not.
    Code,
    /// A build tool's config (code named `*.config.*`): its text is watched.
    Config,
    /// A manifest (`package.json`, `tsconfig*.json`, …): its text is watched.
    Manifest,
    /// An HTML page: its text is watched when it holds a script.
    Page,
}

/// What one file the walk reads from disk adds to the world.
#[derive(Default)]
struct Part {
    watched: Option<Arc<str>>,
    loaded: Vec<String>,
    globs: Vec<String>,
}

/// A module the graph holds summaries only (no checks), read from disk.
struct Module {
    facts: Arc<FileFacts>,
    /// The specifiers it names (as for a file the graph does not hold).
    loaded: Vec<String>,
}

/// The graph's files, as a hash of their paths in order.
fn held_stamp<R: Resolver>(graph: &ModuleGraph<R>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    for file in graph.files() {
        graph.path(file).hash(&mut hasher);
    }
    hasher.finish()
}

impl Disk {
    /// A change on disk at each of `paths`: the parts read there are read again; one that adds,
    /// removes or renames a file the walk may read, a directory or a link walks its repository
    /// again. A change below `node_modules` or `.git`, which the walk skips, walks nothing
    /// again; one under no repository walked walks them all again.
    fn changed(&mut self, paths: &[&str]) {
        for &path in paths {
            let path = Path::new(path);
            self.parts.remove(path);
            self.modules.remove(path);
            // A path under no repository walked may name one of them another way (a link to
            // it, `/tmp` for `/private/tmp`): every repository is walked and read again.
            if !self.listings.keys().any(|root| path.starts_with(root)) {
                self.listings.clear();
                self.parts.clear();
                continue;
            }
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
                    // another compiler reads imports from, which opens the world).
                    Some(kind) if kind.is_file() => {
                        listing.files.contains_key(path)
                            || (Listing::kind(path).is_none() && !Listing::opens(path))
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
        }
    }

    /// The part of the file at `path` of `kind`, read once.
    fn part(&mut self, path: &Path, kind: Kind) -> Option<Arc<Part>> {
        if let Some(part) = self.parts.get(path) {
            return part.clone();
        }
        let part = Part::read(path, kind).map(Arc::new);
        self.parts.insert(path.to_path_buf(), part.clone());
        part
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
        let loads = disk_loads(path, &text)?;
        Some(Module {
            facts: Arc::new(FileFacts {
                watched: (!loads.closed || loads.evaluates).then_some(text),
                loads,
                ..FileFacts::default()
            }),
            loaded,
        })
    }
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
            || name == ".babelrc"
            || name.starts_with(".babelrc.")
            || name == "deno.json"
            || name == "deno.jsonc"
            || name == "import_map.json"
            || ((name.starts_with("tsconfig") || name.starts_with("jsconfig"))
                && name.ends_with(".json"))
        {
            Some(Kind::Manifest)
        } else if matches!(extension, "html" | "htm") {
            Some(Kind::Page)
        } else {
            None
        }
    }

    /// Whether the file at `path` is one another compiler reads imports from (`.mdx`,
    /// `.astro`, `.vue`, `.svelte`, `.marko`): the world is open.
    fn opens(path: &Path) -> bool {
        path.file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.rsplit_once('.'))
            .is_some_and(|(_, extension)| {
                matches!(extension, "mdx" | "astro" | "vue" | "svelte" | "marko")
            })
    }

    /// One walk of the directories under `root` (but `node_modules` and `.git`), reading
    /// none of its files; `None` when the world is open whatever the module.
    fn walk(root: &Path, held: u64) -> Option<Self> {
        let mut listing = Listing {
            held,
            files: FxHashMap::default(),
            entries: FxHashSet::default(),
            links: Vec::new(),
        };
        let canonical = std::fs::canonicalize(root).ok()?;
        let mut directories = vec![root.to_path_buf()];
        while let Some(directory) = directories.pop() {
            for entry in std::fs::read_dir(&directory).ok()? {
                solid_kernel::work::tick();
                let entry = entry.ok()?;
                let kind = entry.file_type().ok()?;
                let name = entry.file_name();
                let name = name.to_str()?;
                if kind.is_symlink() {
                    // A link within the repository names what the walk reads anyway, under a
                    // second path: the module must not be under it. One out of it may bring
                    // in anything.
                    let target = std::fs::canonicalize(entry.path()).ok()?;
                    if !target.starts_with(&canonical) {
                        return None;
                    }
                    listing.links.push(target);
                    listing.entries.insert(entry.path());
                    continue;
                }
                if kind.is_dir() {
                    if name != "node_modules" && name != ".git" {
                        listing.entries.insert(entry.path());
                        directories.push(entry.path());
                    }
                    continue;
                }
                let path = entry.path();
                if Listing::opens(&path) {
                    return None;
                }
                if let Some(kind) = Listing::kind(&path) {
                    listing.files.insert(path, kind);
                }
            }
        }
        Some(listing)
    }
}

impl Part {
    /// The part of a listed file (`path`, of `kind`); `None` when it opens the world.
    fn read(path: &Path, kind: Kind) -> Option<Self> {
        let Ok(text) = std::fs::read_to_string(path) else {
            // A file the walk cannot read may name the module.
            return None;
        };
        match kind {
            Kind::Page if !text.contains("<script") => Some(Part::default()),
            Kind::Code => Part::code(path.to_str()?, text),
            Kind::Config | Kind::Manifest | Kind::Page => Some(Part {
                watched: Some(Arc::from(text)),
                ..Part::default()
            }),
        }
    }

    /// A code file the walk reads from disk (`path`, `text`): what it names as modules must not
    /// be the module (its text may hold another copy of the module's code: a bundle). Where
    /// that is not read whole (a computed name, code run from a string, no parse), its text.
    fn code(path: &str, text: String) -> Option<Self> {
        let mut part = Part::default();
        let read = specifiers(path, &text).map(|named| part.loaded.extend(named));
        if read.is_some()
            && let Some(loads) = disk_loads(path, &text)
        {
            part.globs.extend(loads.globs.iter().cloned());
            part.loaded.extend(loads.loaded.iter().cloned());
            if loads.closed && !loads.evaluates {
                return Some(part);
            }
        }
        part.watched = Some(Arc::from(text));
        Some(part)
    }
}

/// What the walk of one repository found, for any module in it.
struct World {
    /// Texts that must not name the module: files the graph does not hold, configs and
    /// manifests, and project files that may load a module by a name the graph does not see.
    watched: Vec<Arc<str>>,
    /// Every `import.meta.glob` pattern of a project file.
    globs: Vec<String>,
    /// The specifiers project files load by name outside their imports (`require`, mocks).
    loaded: Vec<String>,
    /// The specifiers the resolver left outside the project, in value imports.
    externals: FxHashSet<String>,
    /// The targets of the symbolic links under the root, canonical (all within it).
    links: Vec<PathBuf>,
}

impl World {
    /// `None` when the world is open whatever the module. The repository's listing and the
    /// files read from disk come from `disk`, kept across edits: an edit of a graph file walks
    /// no directory and reads no file again ([`Disk::changed`]).
    fn walk<R: Resolver>(
        graph: &ModuleGraph<R>,
        facts: FactsOf<'_>,
        root: &Path,
        disk: &mut Disk,
    ) -> Option<Self> {
        let held = held_stamp(graph);
        let listing = match disk.listings.get(root) {
            Some(Some(listing)) if listing.held == held => listing.clone(),
            Some(None) => return None,
            _ => {
                let listing = Listing::walk(root, held).map(Arc::new);
                disk.listings.insert(root.to_path_buf(), listing.clone());
                listing?
            }
        };
        let mut world = World {
            watched: Vec::new(),
            globs: Vec::new(),
            loaded: Vec::new(),
            externals: FxHashSet::default(),
            links: listing.links.clone(),
        };
        // In path order: the world is the same whatever order the walk met them.
        let mut files: Vec<(&PathBuf, &Kind)> = listing.files.iter().collect();
        files.sort_unstable_by_key(|(path, _)| *path);
        for (path, &kind) in files {
            solid_kernel::work::tick();
            if kind == Kind::Code
                && path
                    .to_str()
                    .is_some_and(|path| graph.file(&crate::resolve::normalize_path(path)).is_some())
            {
                continue;
            }
            let part = disk.part(path, kind)?;
            world.globs.extend(part.globs.iter().cloned());
            world.loaded.extend(part.loaded.iter().cloned());
            if let Some(text) = &part.watched {
                world.watched.push(text.clone());
            }
        }
        for file in graph.files() {
            solid_kernel::work::tick();
            let found = match facts(file) {
                Some(found) => found,
                // A module held summaries only (a package's, an ignored or outside file, no
                // checks): its facts read from disk, as the walk reads files the graph does not
                // hold; the module loads as any other graph file. One that does not parse:
                // open.
                None => {
                    let module = disk.module(graph.path(file)?)?;
                    world.loaded.extend(module.loaded.iter().cloned());
                    module.facts.clone()
                }
            };
            if found.opaque {
                return None;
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
            world.loaded.extend(found.loads.loaded.iter().cloned());
            let watch = if found.loads.closed {
                found.loads.evaluates
            } else if driver {
                true
            } else {
                return None;
            };
            if watch {
                world.watched.push(Arc::from(found.watched.as_deref()?));
            }
            for (record, target) in graph.imports(file) {
                if target == Target::External && record.kind != ImportKind::TypeOnly {
                    world.externals.insert(record.specifier.clone());
                }
            }
        }
        Some(world)
    }

    /// Whether the world is closed for the module at `path`.
    fn closed_for(&self, names: &Names, path: &Path, own: Option<&str>) -> bool {
        let Ok(canonical) = std::fs::canonicalize(path) else {
            return false;
        };
        !self
            .links
            .iter()
            .any(|target| canonical.starts_with(target))
            && !self.watched.iter().any(|text| names.named_in(text))
            && !self
                .loaded
                .iter()
                .any(|specifier| names.named_in(specifier))
            && !self.globs.iter().any(|pattern| {
                let segment = pattern.rsplit('/').next().unwrap_or(pattern);
                !pattern.starts_with('!')
                    && (glob_matches(segment, &names.file_name)
                        || names.names.iter().any(|name| glob_matches(segment, name)))
            })
            && !self.externals.iter().any(|specifier| {
                names.named_in(specifier)
                    || own == Some(package_name(specifier))
                    || (names.index && !valid_package_name(package_name(specifier)))
            })
    }
}

/// How the file a non-graph walk reads (`path`, `text`) loads modules; `None` when it does
/// not parse or is too deep.
fn disk_loads(path: &str, text: &str) -> Option<LoadFacts> {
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
    Some(loads_of(text, &module.program, semantic.scoping()))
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
    let dynamic_import = occurrences(text, "import")
        .any(|at| skip_space(&text[at + "import".len()..]).starts_with('('));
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
        constants: constants.literals,
        computed: Vec::new(),
        open: false,
        evaluates: false,
    };
    loads.visit_program(program);
    let (open, evaluates, computed) = (loads.open, loads.evaluates, loads.computed);
    if open {
        facts.closed = false;
        return facts;
    }
    // A computed specifier: the pattern of its last path segment, where traced.
    for span in computed {
        match segment_at(program, scoping, &constants.inits, span, 0) {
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

/// The byte offsets of `needle` in `text` not preceded by an identifier character or a `.`.
fn occurrences<'a>(text: &'a str, needle: &'a str) -> impl Iterator<Item = usize> + 'a {
    text.match_indices(needle)
        .map(|(at, _)| at)
        .filter(move |&at| {
            !text[..at]
                .chars()
                .next_back()
                .is_some_and(|before| before.is_alphanumeric() || matches!(before, '_' | '$' | '.'))
        })
}

fn skip_space(text: &str) -> &str {
    text.trim_start()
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
fn export_facts(program: &Program<'_>) -> Vec<(Span, Vec<String>)> {
    // Each top-level function: its span, binding and whether exported where declared.
    let mut functions: Vec<(Span, String, bool)> = Vec::new();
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
                    functions.push((function.span, id.name.to_string(), exported));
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
                        functions.push((span, id.name.to_string(), exported));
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
            Statement::TSExportAssignment(_) => return Vec::new(),
            _ => {}
        }
    }
    functions
        .into_iter()
        .filter_map(|(span, local, exported)| {
            if defaults.contains(local.as_str()) {
                return None;
            }
            let mut names = Vec::new();
            if exported {
                names.push(local.clone());
            }
            names.extend(renamed.get(local.as_str()).into_iter().flatten().cloned());
            (!names.is_empty() && !names.iter().any(|name| name == "default"))
                .then_some((span, names))
        })
        .collect()
}

fn export_local<'a>(name: &'a ModuleExportName<'_>) -> Option<&'a str> {
    match name {
        ModuleExportName::IdentifierReference(identifier) => Some(identifier.name.as_str()),
        ModuleExportName::IdentifierName(identifier) => Some(identifier.name.as_str()),
        ModuleExportName::StringLiteral(_) => None,
    }
}

/// The local each `export { local as name }` (a value export) names, by export name, the
/// last one written; a string local names none (`""`).
fn export_aliases(program: &Program<'_>) -> FxHashMap<String, String> {
    let mut aliases = FxHashMap::default();
    for statement in &program.body {
        if let Statement::ExportNamedDeclaration(export) = statement
            && !export.export_kind.is_type()
        {
            for specifier in &export.specifiers {
                aliases.insert(
                    specifier.exported.name().to_string(),
                    export_local(&specifier.local).unwrap_or("").to_owned(),
                );
            }
        }
    }
    aliases
}

/// The names a top-level `local` is exported under, read as an import resolves them: an
/// alias names its local; any other name names the binding of that name.
fn names_of<'a>(aliases: &'a FxHashMap<String, String>, local: &'a str) -> Vec<&'a str> {
    let mut names: Vec<&str> = aliases
        .iter()
        .filter(|(_, aliased)| aliased.as_str() == local)
        .map(|(name, _)| name.as_str())
        .collect();
    if !aliases.contains_key(local) {
        names.push(local);
    }
    names
}

/// [`FileFacts::free_exports`]: each top-level `function` (with a body) or `const` binding,
/// declared once, free when a `function` naming no `this` ([`names_this`]) never written, or a
/// `const` arrow or function expression naming none.
fn free_exports(
    program: &Program<'_>,
    scoping: &Scoping,
    aliases: &FxHashMap<String, String>,
) -> Vec<String> {
    let unwritten = |id: &oxc_ast::ast::BindingIdentifier<'_>| {
        id.symbol_id.get().is_some_and(|symbol| {
            scoping
                .get_resolved_references(symbol)
                .all(|reference| !reference.is_write())
        })
    };
    // Declared twice: not proven.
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
                        !names_this(function) && unwritten(id),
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
                        let holds = match init.without_parentheses() {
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
        .flat_map(|(local, _)| names_of(aliases, local))
        .map(str::to_owned)
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// [`FileFacts::returns_free`]: each top-level `function` (the first with a body of its name),
/// never written, whose every own `return` gives an array literal: the indices where each
/// holds a function naming no `this` (an arrow, or a binding [`free_bindings`] proves free
/// from this module alone).
fn returns_free(
    program: &Program<'_>,
    scoping: &Scoping,
    frees: &FxHashMap<SymbolId, Free2>,
    aliases: &FxHashMap<String, String>,
) -> Vec<(String, u32)> {
    let mut seen: FxHashSet<&str> = FxHashSet::default();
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
        if !seen.insert(id.name.as_str()) {
            continue;
        }
        let unwritten = id.symbol_id.get().is_some_and(|symbol| {
            scoping
                .get_resolved_references(symbol)
                .all(|reference| !reference.is_write())
        });
        if !unwritten {
            continue;
        }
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
                for name in names_of(aliases, id.name.as_str()) {
                    pairs.push((name.to_owned(), u32::try_from(index).unwrap_or(u32::MAX)));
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
}

impl Loads<'_> {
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

    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        let property = it.property.name.as_str();
        if property == "eval" {
            self.evaluates = true;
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

/// The `const` bindings holding a literal, and every `const` binding's initializer (by span).
#[derive(Default)]
struct Constants {
    literals: FxHashMap<SymbolId, String>,
    inits: FxHashMap<SymbolId, Span>,
}

impl<'a> Visit<'a> for Constants {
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
/// arrow), unless the file names `contexts` or `instances` (the mock's records of `this`).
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
    }
    impl Bindings<'_> {
        fn add(&mut self, id: &oxc_ast::ast::BindingIdentifier<'_>, free: Free2) {
            let Some(symbol) = id.symbol_id.get() else {
                return;
            };
            let unwritten = self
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
    };
    bindings.visit_program(program);
    (bindings.found, bindings.modules)
}

/// The pattern of the last path segment of the specifier spanning `span` in `program`
/// ([`segment_of`]); `None` when not traced.
fn segment_at(
    program: &oxc_ast::ast::Program<'_>,
    scoping: &Scoping,
    inits: &FxHashMap<SymbolId, Span>,
    span: Span,
    depth: u32,
) -> Option<String> {
    struct Find<'f> {
        scoping: &'f Scoping,
        inits: &'f FxHashMap<SymbolId, Span>,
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
                    self.inits,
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
        inits,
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
/// `pathToFileURL`/`fileURLToPath`/`String`/`normalize`'s first, `new URL(x, …)`'s `x`,
/// and `.href`/`.pathname`. `None` when it is none of these, or the segment is empty, `.` or
/// `..` (named by what comes before).
fn segment_of(
    program: &oxc_ast::ast::Program<'_>,
    scoping: &Scoping,
    inits: &FxHashMap<SymbolId, Span>,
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
            inits,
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
            segment_at(program, scoping, inits, *inits.get(&symbol)?, depth + 1)
        }
        Expression::CallExpression(call) => {
            let name = match call.callee.get_inner_expression() {
                Expression::Identifier(callee) => callee.name.as_str(),
                Expression::StaticMemberExpression(member) => member.property.name.as_str(),
                _ => return None,
            };
            if call.arguments.iter().any(Argument::is_spread) {
                return None;
            }
            match name {
                "join" | "resolve" => argument(&call.arguments, true),
                "pathToFileURL" | "fileURLToPath" | "String" | "normalize" => {
                    argument(&call.arguments, false)
                }
                _ => None,
            }
        }
        Expression::NewExpression(new) => match new.callee.get_inner_expression() {
            Expression::Identifier(callee) if callee.name == "URL" => {
                argument(&new.arguments, false)
            }
            _ => None,
        },
        Expression::StaticMemberExpression(member)
            if matches!(member.property.name.as_str(), "href" | "pathname") =>
        {
            segment_of(program, scoping, inits, &member.object, depth + 1)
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

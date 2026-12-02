//! The TypeScript programs of a workspace that may check JavaScript, for the coverage fact
//! (`solid_project::JsPrograms`, ARCHITECTURE.md D12).
//!
//! **Known unchecked** is a proof a rule reports on, so it rests on the simplest rule that can be
//! proven, with no per-file reasoning: no config of the workspace can check JavaScript at all.
//! TypeScript checks a JavaScript file with no pragma only under an effective `checkJs`, and
//! every effective `checkJs` is written as `"checkJs": true` in some JSON file of a config's
//! `extends` chain (a `--checkJs` on a command line aside: see below). So [`discover`] reads
//! every `*.json` file of the searched roots, whatever its name (`tsc -p project.json` opens any
//! name), in hidden and gitignored directories too (`invisible/tsconfig.json`), and the files
//! their `extends` and `references` reach outside them (a relative base elsewhere, a package's
//! configs under `node_modules`). It reads the configs the ignore rules leave first
//! (`tsconfig*.json`, `jsconfig*.json`, then any JSON file) and walks the ignored and hidden
//! directories only when those set no `checkJs`: once one does, nothing can be proven unchecked.
//! JavaScript is known unchecked only when no file read sets `checkJs` and the search was
//! complete ([`Programs::none_check`]):
//! - the searched root ([`search_root`]) is a repository's root (`.git`), and no ancestor holds
//!   another repository or a package manager's workspace (`pnpm-workspace.yaml`, `lerna.json`,
//!   a `package.json` with `workspaces`) whose sibling package's config may include its files;
//! - no symbolic link leads out of the searched roots (a config the walk does not reach);
//! - a live host ([`Observed`]) watches the searched roots, so it hears of every edit there,
//!   and what lies outside them is stamped ([`Programs::fresh`]);
//! - the files the chains reach number fewer than [`MAX_FOLLOWED`].
//!
//! A JSON file that does not parse but names `checkJs`, or whose `extends`/`references` cannot be
//! read, counts as checking. Not read by design: a `--checkJs` outside JSON (a shell script),
//! configs outside the repository, under `node_modules` (a dependency's own), or in a cache
//! directory (`CACHEDIR.TAG`: Cargo's `target`, the compiler corpus's fetched sources), nor
//! behind a symbolic link to one; a file there is never known unchecked
//! ([`Programs::in_cache`]), since its own configs are not read.
//!
//! **Known checked** is a proof too, kept from the configs' own semantics: a program with an
//! effective `checkJs` (and so `allowJs`, which defaults to it: [`crate::js_config`]) whose
//! `include`/`files` hold the file ([`Programs::includes`]), or that holds it through imports
//! (the project's closure from [`Programs::includes`]'s roots). A program is a `tsconfig*.json`
//! or `jsconfig*.json` of the search, less the bases: a config another one `extends` and none
//! references (`tsconfig.base.json`), which TypeScript builds only when named on the command
//! line; a `tsconfig.json` or `jsconfig.json` is never a base (`tsc -p <dir>` opens it). A config
//! whose `extends` chain is deeper than [`MAX_DEPTH`] is not read as a program (`oxc_resolver`
//! reads a chain recursively), a file matched against more than [`MAX_ASKED`] overlapping
//! programs is not proven a root, and a workspace where some config of the programs sets
//! `noCheck` claims no checked file ([`Programs::no_check`]). Everything between is unknown.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use oxc_resolver::{ExtendsField, ResolverGeneric, TsConfig};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::js_config;
use crate::resolver::WorkspaceFs;

/// How many files the `extends` and `references` of the searched configs may reach outside the
/// walk (packages' configs included) before the search counts as incomplete.
pub(crate) const MAX_FOLLOWED: usize = 10_000;

/// The largest JSON file parsed; a larger one that names an option counts as setting it.
const MAX_PARSED: usize = 4 << 20;

/// How deep an `extends` chain a program is read through (`oxc_resolver` reads it recursively);
/// a deeper one makes no program, so it proves nothing checked.
pub(crate) const MAX_DEPTH: usize = 64;

/// How many programs one file is matched against ([`Programs::includes`]); past it the file is
/// not proven a program's root, which leaves its coverage unknown, never wrong.
const MAX_ASKED: usize = 64;

/// The directories a live host hears every file event under (the CLI's `--watch` root, the
/// language server's folders, a Vite dev server's root): the coverage is then kept current by
/// its events inside them and [`Programs::fresh`]'s stamps outside them.
pub(crate) type Observed = Option<Vec<PathBuf>>;

/// What [`discover`] found.
pub(crate) struct Programs {
    /// The programs that check JavaScript: effective `checkJs` and `allowJs`, not a solution
    /// (which includes no file itself).
    pub checking: Vec<Arc<TsConfig>>,
    /// Per directory (or `files` entry) a checking program's files can lie in ([`bases`]),
    /// folded as paths compare ([`js_config::fold`]): the programs to ask, so a file asks only
    /// the programs whose bases are among its ancestors.
    index: FxHashMap<String, Vec<usize>>,
    /// Whether every checking program's files (its `include` patterns' fixed prefixes, its
    /// `files`, or its directory) lie under the roots: then a host holding the roots' files
    /// holds every file such a program can start from.
    pub held: bool,
    /// Whether no JavaScript file with no pragma is checked: no config read sets `checkJs` and
    /// the search was complete (see the module documentation).
    pub none_check: bool,
    /// The cache directories the search skipped, and the links to one with their targets
    /// (normalized, with a trailing `/`): a file there is never known unchecked, its configs
    /// unread ([`Programs::in_cache`]).
    caches: Vec<String>,
    /// Whether some config the programs are read from (a `tsconfig*.json` or `jsconfig*.json`,
    /// or a file its chain reaches) sets `noCheck`: a program may then check no file it holds,
    /// so no file is claimed checked.
    pub no_check: bool,
    /// Every JSON file the answer was read from (normalized), existing or not.
    inputs: FxHashSet<String>,
    /// The packages' directories whose configs were read (normalized, with a trailing `/`): a
    /// file created there may be one.
    packages: Vec<String>,
    /// For a live host, what lies outside the directories it observes, as read.
    stamps: Vec<Stamp>,
}

/// What [`Programs::fresh`] compares for a live host.
#[derive(PartialEq, Eq)]
enum Stamp {
    /// A file read, with its modification time (`None`: missing).
    File(PathBuf, Option<SystemTime>),
    /// An ancestor directory's entries that can change the answer: its configs and workspace
    /// markers ([`ancestor_entries`]). Its own modification time would change on any entry.
    Entries(PathBuf, Vec<String>),
}

/// The names in `directory` that matter to [`discover`] from below it: configs and workspace
/// markers, sorted.
fn ancestor_entries(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| {
            is_config_name(name)
                || matches!(
                    name.as_str(),
                    ".git" | "package.json" | "pnpm-workspace.yaml" | "lerna.json"
                )
        })
        .collect();
    names.sort();
    names
}

/// Whether `name` is the name of a config file TypeScript or an editor opens as a program
/// (`tsconfig*.json`, `jsconfig*.json`), as names compare on this platform.
pub fn is_config_name(name: &str) -> bool {
    let name = js_config::fold(name.into());
    (name.starts_with("tsconfig") || name.starts_with("jsconfig")) && ends_with_json(&name)
}

/// Whether a file event at `path` can change [`discover`]'s answer whatever was read: a JSON
/// file outside `node_modules` (any may be a config), or a workspace marker.
pub fn is_program_input(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    (ends_with_json(name) && !crate::in_node_modules(path))
        || name == "pnpm-workspace.yaml"
        || name == ".git"
}

fn ends_with_json(name: &str) -> bool {
    // Bytes: a name may end in any character (`국가.json`, `데이터`).
    let name = name.as_bytes();
    name.len() > 5 && name[name.len() - 5..].eq_ignore_ascii_case(b".json")
}

/// Where the configs of a workspace at `root` are searched, and whether that search can be
/// complete: the nearest ancestor (or `root`) that is a repository's root (`.git`), complete
/// when no ancestor above it is a repository or a package manager's workspace; else the nearest
/// workspace root, else `root`, neither complete (a sibling's config elsewhere may include the
/// root's files). Vite's `searchForWorkspaceRoot` widens the same way.
pub(crate) fn search_root(root: &Path) -> (PathBuf, bool) {
    let mut workspace = None;
    for directory in root.ancestors() {
        if directory.join(".git").exists() {
            let complete = directory
                .ancestors()
                .skip(1)
                .all(|above| !above.join(".git").exists() && !is_workspace_root(above));
            return (directory.to_owned(), complete);
        }
        if workspace.is_none() && is_workspace_root(directory) {
            workspace = Some(directory.to_owned());
        }
    }
    (workspace.unwrap_or_else(|| root.to_owned()), false)
}

fn is_workspace_root(directory: &Path) -> bool {
    directory.join("pnpm-workspace.yaml").is_file()
        || directory.join("lerna.json").is_file()
        || std::fs::read_to_string(directory.join("package.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .is_some_and(|manifest| manifest.get("workspaces").is_some())
}

/// What [`walk_json`] met.
#[derive(Default)]
struct WalkedFiles {
    /// The `*.json` files.
    json: Vec<PathBuf>,
    /// The symbolic links to directories (not followed: [`escapes`]), less those to a cache
    /// directory.
    linked: Vec<PathBuf>,
    /// The cache directories skipped ([`is_cache_directory`]), and the links to one (each with
    /// its target).
    caches: Vec<PathBuf>,
}

/// Every `*.json` file under `roots` (less `skip`, `node_modules`, `.git` and cache
/// directories): with `everything`, in ignored and hidden directories too, else as the ignore
/// rules (`.gitignore`, `.ignore`, hidden names) leave them; with the symbolic links to
/// directories and the cache directories met ([`WalkedFiles`]).
fn walk_json(roots: &[PathBuf], skip: Option<&Path>, everything: bool) -> WalkedFiles {
    let Some((first, rest)) = roots.split_first() else {
        return WalkedFiles::default();
    };
    let mut builder = ignore::WalkBuilder::new(first);
    for root in rest {
        builder.add(root);
    }
    let found = Mutex::new(Vec::new());
    let linked = Mutex::new(Vec::new());
    let caches = Arc::new(Mutex::new(Vec::new()));
    let skipped = Arc::clone(&caches);
    let skip = skip.map(Path::to_owned);
    builder
        .require_git(false)
        .standard_filters(!everything)
        .follow_links(false)
        .filter_entry(move |entry| {
            let name = entry.file_name();
            if name == "node_modules"
                || name == ".git"
                || skip.as_deref().is_some_and(|skip| entry.path() == skip)
            {
                return false;
            }
            let cache = entry.file_type().is_some_and(|kind| kind.is_dir())
                && is_cache_directory(entry.path());
            if cache {
                skipped
                    .lock()
                    .expect("not poisoned")
                    .push(entry.path().to_owned());
            }
            !cache
        })
        .threads(
            std::thread::available_parallelism()
                .map_or(1, |threads| threads.get())
                .min(2),
        )
        .build_parallel()
        .run(|| {
            Box::new(|entry| {
                let Ok(entry) = entry else {
                    return ignore::WalkState::Continue;
                };
                let Some(kind) = entry.file_type() else {
                    return ignore::WalkState::Continue;
                };
                let json = entry.file_name().to_str().is_some_and(ends_with_json);
                if kind.is_file() && json {
                    found.lock().expect("not poisoned").push(entry.into_path());
                } else if kind.is_symlink() {
                    let path = entry.path();
                    if json && path.is_file() {
                        found.lock().expect("not poisoned").push(path.to_owned());
                    } else if path.is_dir() && is_cache_directory(path) {
                        // A cache, as a directory there would be: skipped, not an escape.
                        let mut caches = caches.lock().expect("not poisoned");
                        caches.push(path.to_owned());
                        caches.extend(std::fs::canonicalize(path));
                    } else if path.is_dir() {
                        linked.lock().expect("not poisoned").push(path.to_owned());
                    }
                }
                ignore::WalkState::Continue
            })
        });
    WalkedFiles {
        json: found.into_inner().expect("not poisoned"),
        linked: linked.into_inner().expect("not poisoned"),
        caches: std::mem::take(&mut *caches.lock().expect("not poisoned")),
    }
}

/// Whether a symbolic link among `linked` (to a directory) leads out of `roots`: its target
/// is not walked.
fn escapes(linked: &[PathBuf], roots: &[PathBuf]) -> bool {
    if linked.is_empty() {
        return false;
    }
    let real: Vec<PathBuf> = roots
        .iter()
        .map(|root| std::fs::canonicalize(root).unwrap_or_else(|_| root.clone()))
        .collect();
    linked.iter().any(|link| {
        !std::fs::canonicalize(link)
            .is_ok_and(|target| real.iter().any(|root| target.starts_with(root)))
    })
}

/// What a host's own walk of its root found for [`discover`] (`solid-check`'s): every `*.json`
/// file under the root its ignore rules leave (`.gitignore`, `.ignore`, hidden names), less
/// `node_modules`. [`discover`] walks the rest itself only when it must.
#[derive(Clone, Debug, Default)]
pub struct WalkedJson {
    pub root: PathBuf,
    pub json: Vec<PathBuf>,
}

/// A directory [`discover`]'s walk skips: a cache directory (`CACHEDIR.TAG`, Cargo's `target`)
/// holds no config one runs.
pub fn is_cache_directory(directory: &Path) -> bool {
    directory.join("CACHEDIR.TAG").is_file()
}

/// Whether a file name is a JSON file's that [`discover`] reads (`*.json`, whatever the case).
pub fn is_json_name(name: &str) -> bool {
    ends_with_json(name)
}

/// What one JSON file says that matters to the programs.
#[derive(Default)]
struct Scan {
    /// It sets `checkJs` (or may: it does not parse and names it, or names `--checkJs`).
    checks: bool,
    /// It sets `noCheck` (or may).
    no_check: bool,
    /// Its `extends` specifiers.
    extends: Vec<String>,
    /// Its `references` paths.
    references: Vec<String>,
}

/// Reads the file at `path` ([`Scan`]); `None` when it cannot be read.
fn scan(path: &Path) -> Option<Scan> {
    let mut text = std::fs::read_to_string(path).ok()?;
    let lower = text.to_ascii_lowercase();
    // TypeScript reads option names whatever their case (`"CheckJs"` checks), and a `\u` escape
    // can spell one: only a file naming none of them is skipped unparsed.
    let escaped = text.contains("\\u");
    let names = |name: &str| escaped || lower.contains(name);
    let (checks, no_check) = (names("checkjs"), names("nocheck"));
    let chained = names("extends") || names("references");
    if !(checks || no_check || chained) {
        return Some(Scan::default());
    }
    let parsed = (text.len() <= MAX_PARSED)
        .then(|| {
            json_strip_comments::strip(&mut text)
                .ok()
                .and_then(|()| serde_json::from_str::<serde_json::Value>(&text).ok())
        })
        .flatten();
    let Some(serde_json::Value::Object(top)) = parsed else {
        // TypeScript's own parser may still read it: whatever it may set or reach counts.
        return Some(Scan {
            checks: checks || chained,
            no_check,
            ..Scan::default()
        });
    };
    let mut found = Scan::default();
    for options in field(&top, "compilerOptions") {
        let Some(options) = options.as_object() else {
            continue;
        };
        found.checks |= field(options, "checkJs")
            .iter()
            .any(|value| value.as_bool() == Some(true));
        found.no_check |= field(options, "noCheck")
            .iter()
            .any(|value| value.as_bool() == Some(true));
    }
    // A script that runs `tsc --checkJs` (a `package.json`).
    found.checks |= lower.contains("--checkjs");
    for extends in field(&top, "extends") {
        match extends {
            serde_json::Value::String(one) => found.extends.push(one.clone()),
            serde_json::Value::Array(many) => found.extends.extend(
                many.iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_owned),
            ),
            _ => {}
        }
    }
    for references in field(&top, "references") {
        for reference in references.as_array().into_iter().flatten() {
            if let Some(reference) = reference.as_object() {
                found.references.extend(
                    field(reference, "path")
                        .into_iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::to_owned),
                );
            }
        }
    }
    Some(found)
}

/// The values of `object`'s keys equal to `name` whatever their case (TypeScript reads
/// `"CompilerOptions"` and `"CheckJs"` too).
fn field<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    name: &str,
) -> Vec<&'a serde_json::Value> {
    object
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value)
        .collect()
}

/// What [`discover`] read of one file.
struct Read {
    scan: Option<Scan>,
    /// The files its `extends` name (a relative base, or a package's configs).
    extended: Vec<PathBuf>,
}

/// The programs of the workspace at `roots` (see the module documentation), for a host that
/// observes `observed` when it is live.
pub(crate) fn discover(
    oxc: &ResolverGeneric<WorkspaceFs>,
    roots: &[PathBuf],
    observed: &Observed,
    walked: Option<&WalkedJson>,
) -> Programs {
    let mut complete = true;
    let mut searched: Vec<PathBuf> = Vec::new();
    for root in roots {
        let (search, whole) = search_root(root);
        complete &= whole;
        if let Some(observed) = observed {
            // Edits in the searched root outside what the host observes are never heard.
            complete &= observed
                .iter()
                .any(|directory| js_config::path_starts_with(&search, directory));
        }
        searched.push(search);
    }
    searched.sort();
    searched.dedup();
    // First what the ignore rules leave (the host's walk of its root, when it gave one, and the
    // rest of the search): the configs one ordinarily runs. Ignored and hidden directories are
    // walked only when those set no `checkJs` (below), for the unchecked proof alone.
    let walked = walked.filter(|walked| searched.len() == 1 && roots == [walked.root.clone()]);
    let mut found = match walked {
        Some(walked) if searched[0] == walked.root => Vec::new(),
        Some(walked) => walk_json(&searched, Some(&walked.root), false).json,
        None => walk_json(&searched, None, false).json,
    };
    if let Some(walked) = walked {
        found.extend(walked.json.iter().cloned());
    }
    let mut walked = found;
    let mut stamped: Vec<PathBuf> = Vec::new();
    // The searched roots' ancestors: a monorepo's config above the checked directory.
    let mut ancestors: Vec<&Path> = searched
        .iter()
        .flat_map(|search| search.ancestors().skip(1))
        .collect();
    ancestors.sort();
    ancestors.dedup();
    let mut listed: Vec<Stamp> = Vec::new();
    for directory in ancestors {
        let entries = ancestor_entries(directory);
        for name in &entries {
            let path = directory.join(name);
            if is_config_name(name) && path.is_file() {
                walked.push(path);
            } else if name == "package.json" {
                stamped.push(path);
            }
        }
        listed.push(Stamp::Entries(directory.to_owned(), entries));
    }
    walked.sort();
    walked.dedup();
    // The configs a program can be read from first (`tsconfig*.json`, `jsconfig*.json`), with
    // what their `extends` and `references` reach: what the checked answers need. Only when none
    // of them sets `checkJs` is every other JSON file read, for the unchecked proof.
    let (named, others): (Vec<PathBuf>, Vec<PathBuf>) = walked.into_iter().partition(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(is_config_name)
    });
    let mut read = Reading::default();
    let mut caches: Vec<PathBuf> = Vec::new();
    complete &= read.follow(named);
    let no_check = read.any(|scan| scan.no_check);
    let mut checks = read.any(|scan| scan.checks);
    let unread: Vec<PathBuf> = if checks {
        others
    } else {
        complete &= read.follow(others);
        checks = read.any(|scan| scan.checks);
        if !checks {
            // Everything else: ignored and hidden directories (`invisible/tsconfig.json`), and
            // the symbolic links that lead out of the search.
            let all = walk_json(&searched, None, true);
            complete &= !escapes(&all.linked, &searched);
            caches = all.caches;
            let rest: Vec<PathBuf> = all
                .json
                .into_iter()
                .filter(|path| !read.known.contains_key(path))
                .collect();
            complete &= read.follow(rest);
            checks = read.any(|scan| scan.checks);
        }
        Vec::new()
    };
    let Reading {
        files,
        known,
        reads,
        packages,
    } = read;
    let normalized = |path: &Path| solid_project::normalize_path(&path.to_string_lossy());
    let inputs: FxHashSet<String> = files
        .iter()
        .chain(&unread)
        .map(|path| normalized(path))
        .collect();
    let mut programs = Programs {
        checking: Vec::new(),
        index: FxHashMap::default(),
        held: true,
        none_check: complete && !checks,
        no_check,
        caches: caches
            .iter()
            .map(|cache| format!("{}/", normalized(cache)))
            .collect(),
        inputs,
        packages: packages
            .iter()
            .map(|package| format!("{}/", normalized(package)))
            .collect(),
        stamps: Vec::new(),
    };
    if let Some(observed) = observed {
        stamped.extend(
            files
                .iter()
                .filter(|file| {
                    crate::in_node_modules(&file.to_string_lossy())
                        || !observed
                            .iter()
                            .any(|directory| js_config::path_starts_with(file, directory))
                })
                .cloned(),
        );
        programs.stamps = listed;
        programs.stamps.extend(stamped.into_iter().map(|path| {
            let time = modified(&path);
            Stamp::File(path, time)
        }));
    }
    if checks {
        read_programs(oxc, roots, &files, &known, &reads, &mut programs);
    }
    programs
}

/// The JSON files [`discover`] read, in order, and what each says.
#[derive(Default)]
struct Reading {
    files: Vec<PathBuf>,
    /// Each file's index in `files`.
    known: FxHashMap<PathBuf, usize>,
    reads: Vec<Read>,
    /// The packages' directories whose configs were read.
    packages: Vec<PathBuf>,
}

impl Reading {
    /// Reads `start`, then what their `extends` and `references` reach, breadth first
    /// (iterative: a chain of any depth costs no stack); `false` when they reach more than
    /// [`MAX_FOLLOWED`] files or a package with more configs.
    fn follow(&mut self, start: Vec<PathBuf>) -> bool {
        let mut complete = true;
        let budget = self.files.len() + start.len() + MAX_FOLLOWED;
        let mut next = start;
        while !next.is_empty() {
            if self.files.len() > budget {
                return false;
            }
            let batch: Vec<PathBuf> = std::mem::take(&mut next)
                .into_iter()
                .filter(|path| !self.known.contains_key(path))
                .collect::<FxHashSet<_>>()
                .into_iter()
                .collect();
            let scanned = scan_all(&batch);
            for (path, scan) in batch.into_iter().zip(scanned) {
                let directory = path.parent().unwrap_or(Path::new("/")).to_owned();
                let mut extended = Vec::new();
                for specifier in scan.iter().flat_map(|scan| &scan.extends) {
                    if is_path_specifier(specifier) {
                        extended.push(extended_path(&directory, specifier));
                    } else if let Some(package) = package_directory(&directory, specifier) {
                        // TypeScript resolves it to one of the package's files: all are read.
                        if !self.packages.contains(&package) {
                            let mut configs = Vec::new();
                            complete &= package_configs(&package, &mut configs);
                            self.packages.push(package);
                            extended.extend(configs);
                        }
                    }
                    // A package not installed: TypeScript reads nothing from it either.
                }
                next.extend(extended.iter().cloned());
                next.extend(
                    scan.iter()
                        .flat_map(|scan| &scan.references)
                        .map(|reference| referenced_path(&directory, reference)),
                );
                self.known.insert(path.clone(), self.files.len());
                self.files.push(path);
                self.reads.push(Read { scan, extended });
            }
        }
        complete
    }

    /// Whether some file read says `test`.
    fn any(&self, test: impl Fn(&Scan) -> bool) -> bool {
        self.reads
            .iter()
            .any(|read| read.scan.as_ref().is_some_and(&test))
    }
}

/// [`scan`] on a few threads: the host's load runs beside it on every core.
fn scan_all(paths: &[PathBuf]) -> Vec<Option<Scan>> {
    const THREADS: usize = 2;
    if paths.len() < 64 {
        return paths.iter().map(|path| scan(path)).collect();
    }
    let chunk = paths.len().div_ceil(THREADS);
    std::thread::scope(|scope| {
        let handles: Vec<_> = paths
            .chunks(chunk)
            .map(|chunk| {
                scope.spawn(move || chunk.iter().map(|path| scan(path)).collect::<Vec<_>>())
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().expect("scan does not panic"))
            .collect()
    })
}

/// The programs that check JavaScript (for the checked answers), from the files read.
fn read_programs(
    oxc: &ResolverGeneric<WorkspaceFs>,
    roots: &[PathBuf],
    files: &[PathBuf],
    known: &FxHashMap<PathBuf, usize>,
    reads: &[Read],
    programs: &mut Programs,
) {
    // A config whose chain may set `checkJs` and is shallow enough to read.
    let candidates: Vec<&PathBuf> = files
        .iter()
        .enumerate()
        .filter(|(at, path)| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_config_name)
                && !crate::in_node_modules(&path.to_string_lossy())
                && chain_checks(*at, known, reads) == Some(true)
        })
        .map(|(_, path)| path)
        .collect();
    let loaded = crate::parallel_map(&candidates, |path| oxc.resolve_tsconfig(path).ok());
    let mut seen: FxHashSet<PathBuf> = FxHashSet::default();
    let mut configs: Vec<Arc<TsConfig>> = Vec::new();
    let mut queue: Vec<Arc<TsConfig>> = loaded.into_iter().flatten().collect();
    while let Some(config) = queue.pop() {
        if !seen.insert(config.path().to_owned()) {
            continue;
        }
        queue.extend(config.references_resolved.iter().cloned());
        configs.push(config);
    }
    configs.sort_by(|a, b| a.path().cmp(b.path()));
    let normalized = |path: &Path| solid_project::normalize_path(&path.to_string_lossy());
    let mut extended: FxHashSet<String> = FxHashSet::default();
    for config in &configs {
        let specifiers: Vec<&str> = match &config.extends {
            Some(ExtendsField::Single(specifier)) => vec![specifier.as_str()],
            Some(ExtendsField::Multiple(specifiers)) => {
                specifiers.iter().map(String::as_str).collect()
            }
            None => Vec::new(),
        };
        for specifier in specifiers {
            if is_path_specifier(specifier) {
                extended.insert(normalized(&extended_path(config.directory(), specifier)));
            }
        }
    }
    let referenced: FxHashSet<String> = configs
        .iter()
        .flat_map(|config| config.references_resolved.iter())
        .map(|reference| normalized(reference.path()))
        .collect();
    for config in configs {
        let checks = config.compiler_options.check_js == Some(true)
            && js_config::allows_js(&config)
            && !js_config::is_solution(&config);
        let path = normalized(config.path());
        let default_name = config.path().file_name().is_some_and(|name| {
            let name = js_config::fold(name.to_string_lossy());
            name == "tsconfig.json" || name == "jsconfig.json"
        });
        if checks && (!extended.contains(&path) || referenced.contains(&path) || default_name) {
            programs.checking.push(config);
        }
    }
    let bases: Vec<Vec<PathBuf>> = programs
        .checking
        .iter()
        .map(|config| bases(config))
        .collect();
    programs.held = bases
        .iter()
        .all(|bases| bases.iter().all(|base| under(base, roots)));
    for (program, bases) in bases.iter().enumerate() {
        for base in bases {
            let programs = programs.index.entry(key(base)).or_default();
            if programs.last() != Some(&program) {
                programs.push(program);
            }
        }
    }
}

/// Whether some file of the `extends` chain from file `at` sets `checkJs`, walked iteratively;
/// `None` when the chain is deeper than [`MAX_DEPTH`] (no program is read through it).
fn chain_checks(at: usize, known: &FxHashMap<PathBuf, usize>, reads: &[Read]) -> Option<bool> {
    let mut checks = false;
    let mut level = vec![at];
    let mut seen: FxHashSet<usize> = FxHashSet::from_iter([at]);
    for _ in 0..=MAX_DEPTH {
        let mut deeper = Vec::new();
        for &file in &level {
            let read = &reads[file];
            checks |= read.scan.as_ref().is_some_and(|scan| scan.checks);
            for path in &read.extended {
                if let Some(&next) = known.get(path)
                    && seen.insert(next)
                {
                    deeper.push(next);
                }
            }
        }
        if deeper.is_empty() {
            return Some(checks);
        }
        level = deeper;
    }
    None
}

impl Programs {
    /// Whether a checking program includes `path` itself (a root of it): the programs whose
    /// files can lie there (a [`bases`] entry among `path` and its ancestors) asked, each by
    /// its `include`/`exclude` globs, up to [`MAX_ASKED`] of them. One map lookup per
    /// ancestor, whatever the programs.
    pub(crate) fn includes(&self, path: &Path) -> bool {
        if self.checking.is_empty() {
            return false;
        }
        let mut asked: FxHashSet<usize> = FxHashSet::default();
        for ancestor in path.ancestors() {
            let Some(programs) = self.index.get(&key(ancestor)) else {
                continue;
            };
            for &program in programs {
                if !asked.insert(program) {
                    continue;
                }
                if asked.len() > MAX_ASKED {
                    // Overlapping programs past the bound: not proven, so unknown.
                    return false;
                }
                if js_config::includes(&self.checking[program], path) {
                    return true;
                }
            }
        }
        false
    }

    /// Whether `path` lies in a cache directory the search skipped ([`is_cache_directory`]):
    /// the configs there were not read, so [`Programs::none_check`] says nothing of it.
    pub(crate) fn in_cache(&self, path: &str) -> bool {
        !self.caches.is_empty() && {
            let path = solid_project::normalize_path(path);
            self.caches
                .iter()
                .any(|cache| path.starts_with(cache.as_str()))
        }
    }

    /// Whether a file event at `path` (normalized) can change the programs: a file they were
    /// read from, existing or not, or one in a package directory they read.
    pub(crate) fn reads(&self, path: &str) -> bool {
        self.inputs.contains(path)
            || self
                .packages
                .iter()
                .any(|package| path.starts_with(package.as_str()))
    }

    /// Whether what lies outside a live host's observed directories is as it was read (see
    /// [`Observed`]): each file read has the same modification time, and each ancestor
    /// directory the same configs and markers.
    pub(crate) fn fresh(&self) -> bool {
        self.stamps.iter().all(|stamp| match stamp {
            Stamp::File(path, time) => modified(path) == *time,
            Stamp::Entries(directory, entries) => ancestor_entries(directory) == *entries,
        })
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

/// Whether an `extends` specifier names a path (TypeScript: rooted, or starting with `./` or
/// `../`), not a package.
fn is_path_specifier(specifier: &str) -> bool {
    specifier.starts_with('.') || Path::new(specifier).is_absolute() || specifier.starts_with('/')
}

/// The directory of the package an `extends` specifier names, as Node looks for it from
/// `directory`: `node_modules/<name>` in it or an ancestor.
fn package_directory(directory: &Path, specifier: &str) -> Option<PathBuf> {
    let mut segments = specifier.split('/');
    let first = segments.next()?;
    let name = if first.starts_with('@') {
        format!("{first}/{}", segments.next()?)
    } else {
        first.to_owned()
    };
    directory
        .ancestors()
        .map(|ancestor| ancestor.join("node_modules").join(&name))
        .find(|package| package.is_dir())
}

/// The JSON files of the package at `package` (not its own `node_modules`), into `found`;
/// `false` when there are more than [`MAX_FOLLOWED`].
fn package_configs(package: &Path, found: &mut Vec<PathBuf>) -> bool {
    let walk = ignore::WalkBuilder::new(package)
        .standard_filters(false)
        .follow_links(true)
        .filter_entry(|entry| entry.depth() == 0 || entry.file_name() != "node_modules")
        .build();
    for entry in walk.flatten() {
        if entry.file_type().is_some_and(|kind| kind.is_file())
            && entry.file_name().to_str().is_some_and(ends_with_json)
        {
            if found.len() >= MAX_FOLLOWED {
                return false;
            }
            found.push(entry.into_path());
        }
    }
    true
}

/// The config a `references` path names: the path, or its `tsconfig.json` when a directory.
fn referenced_path(directory: &Path, reference: &str) -> PathBuf {
    let path = lexical(&directory.join(reference));
    if path.is_dir() {
        path.join("tsconfig.json")
    } else {
        path
    }
}

/// The index key of a path: lexically normalized, folded as paths compare.
fn key(path: &Path) -> String {
    js_config::fold(lexical(path).to_string_lossy())
        .trim_end_matches(['/', '\\'])
        .to_owned()
}

/// `path` with its `.` and `..` segments resolved lexically (an `include` of `../shared`).
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The file an `extends` specifier relative to `directory` names: as written when it ends in
/// `.json` or exists, else with `.json` added.
fn extended_path(directory: &Path, specifier: &str) -> PathBuf {
    let path = lexical(&directory.join(specifier));
    if path
        .extension()
        .is_some_and(|extension| extension == "json")
        || path.is_file()
    {
        path
    } else {
        path.with_added_extension("json")
    }
}

/// The directories (or files) a config's files can lie in: each `include` pattern up to its
/// first wildcard segment, each `files` entry, or the config's directory when it has neither.
fn bases(config: &TsConfig) -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = config
        .files
        .iter()
        .flatten()
        .map(|file| lexical(file))
        .collect();
    match &config.include {
        Some(patterns) => bases.extend(
            patterns
                .iter()
                .map(|pattern| lexical(&fixed_prefix(pattern))),
        ),
        None if config.files.is_none() => bases.push(config.directory().to_owned()),
        None => {}
    }
    bases
}

/// `pattern` up to (not including) its first segment with a wildcard.
fn fixed_prefix(pattern: &Path) -> PathBuf {
    let mut prefix = PathBuf::new();
    for component in pattern.components() {
        if component
            .as_os_str()
            .to_str()
            .is_some_and(|segment| segment.contains(['*', '?', '[', '{']))
        {
            break;
        }
        prefix.push(component);
    }
    prefix
}

fn under(path: &Path, roots: &[PathBuf]) -> bool {
    roots
        .iter()
        .any(|root| js_config::path_starts_with(path, root))
}

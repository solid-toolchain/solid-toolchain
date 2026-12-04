//! The TypeScript programs of a workspace that may check JavaScript, for the coverage fact
//! (`solid_project::JsPrograms`, ARCHITECTURE.md D12).
//!
//! **Known unchecked** is a proof a rule reports on, so it rests on the simplest rule that can be
//! proven, with no per-file reasoning: no config of the workspace can check JavaScript at all.
//! TypeScript checks a JavaScript file with no pragma only under an effective `checkJs`, and
//! every effective `checkJs` is written as `"checkJs": true` in some config file of a config's
//! `extends` chain (a `--checkJs` on a command line aside: see below). So [`discover`] reads
//! every file of the searched roots `tsc -p` may open ([`is_json_name`]: any `*.json`, `*.jsonc`
//! or `*.json5`, whatever its name, as `tsc -p project.json` opens any; any `tsconfig*` or
//! `jsconfig*`, extensionless included), in hidden and gitignored directories too
//! (`invisible/tsconfig.json`), and the files their `extends` and `references`, and the
//! `-p`/`--project`/`-b` paths and response files of a `package.json`'s scripts, reach outside
//! them (a relative
//! base elsewhere, a package's configs under `node_modules`, resolved from the real path as
//! TypeScript does: pnpm's `.pnpm` siblings). It reads the configs the ignore rules leave first
//! (`tsconfig*`, `jsconfig*`, then any other file) and walks the ignored and hidden directories
//! only when those set no `checkJs`: once one does, nothing can be proven unchecked.
//! JavaScript is known unchecked only when no file read sets `checkJs` and the search was
//! complete ([`Programs::none_check`]):
//! - the searched root ([`search_root`]) is a repository's root (`.git`), and no ancestor holds
//!   another repository or a package manager's workspace (`pnpm-workspace.yaml`, `lerna.json`,
//!   a `package.json` with `workspaces`) whose sibling package's config may include its files,
//!   and the root is not reached through a symbolic link. With no repository there is no
//!   boundary (where the project ends cannot be known: a `package.json` is as often one package
//!   of a repository whose root holds none). Otherwise the host is told why, and what lifts it
//!   ([`Programs::unbounded`], #148);
//! - no symbolic link leads out of the searched roots (a config the walk does not reach), and
//!   every directory of the search could be read;
//! - a live host ([`Observed`]) watches the searched roots, so it hears of every edit there,
//!   and what lies outside them is stamped ([`Programs::fresh`]), `node_modules` included,
//!   whose events no host hears: each `extends` package lookup (a pnpm link retargeted, a
//!   package installed), and the packages' files and directories. The stamps are compared at
//!   most once per refresh window (`REFRESH_WINDOW`), off the host's thread while it asks, and
//!   an ancestor directory is listed only when its times moved ([`DirectoryTimes`]);
//! - the files the chains reach number fewer than [`MAX_FOLLOWED`].
//!
//! The proof fails closed: a file not read with certainty counts as checking
//! ([`Scan::uncertain`]): any file that is not UTF-8 (TypeScript decodes UTF-16 by its BOM, and
//! a stray byte lossily) or cannot be read; and, among the files that name an option,
//! `extends` or `references` (or are a `package.json`), one with a duplicate key at any level
//! (keys compared whatever their ASCII case: TypeScript merges two `compilerOptions`), one that
//! is not clean JSONC (TypeScript's parser recovers; an escape JSON lacks, `\x4A`, `\s` or a line
//! continuation, which TypeScript 7 decodes in a key, fails it too), one larger than
//! [`MAX_PARSED`], a script path that is not plain (`tsc -p $CONFIG`, `ts\ cfg`), or an existing
//! response file a script passes (`tsc @args`). A UTF-8 file naming none of them, with no
//! backslash, cannot set one, so it is not parsed. A command line's `-checkJs` (TypeScript
//! takes one dash or two) in any string value of a parsed file counts as setting it, and
//! `-p`/`-project`/`-b`/`-build` are read with any number of dashes. An `extends` package that
//! is not installed makes the search incomplete when a config or a reached file names it (no
//! host hears it arrive under `node_modules`). Paths
//! in `extends` and `references` are read with backslashes as slashes, as TypeScript does. Not
//! read by design: a `--checkJs` outside JSON (a shell script), configs outside the repository
//! no file reaches, under `node_modules` (a dependency's own), or in a cache directory the
//! ignore rules leave out (a `CACHEDIR.TAG` starting with the specification's signature:
//! Cargo's `target`, the compiler corpus's fetched sources), nor behind a symbolic link to one;
//! a file there is never known unchecked ([`Programs::in_cache`]), since its own configs are not
//! read. A cache the ignore rules leave is read like any directory, as `solid-check`'s own walk
//! reads it: every host answers alike.
//!
//! Known limits, each answering unchecked where `tsc` checks (rev5-pr38): a JSON file with no
//! config name that the walk reads before a script or another such file reaches it is not
//! marked reached, so a missing package only it `extends` leaves the search complete (T1); and
//! a script that changes directory before `tsc` (`cd sub && tsc -p ts.cfg`, `pnpm --dir sub
//! exec tsc …`, `cd tools && tsc @args.txt`) has its non-JSON `-p` path or response file read
//! from the `package.json`'s directory (T2). JSON-named configs are read wherever they lie.
//!
//! A live host passes each file event on only when it can change the answer
//! ([`Programs::changed_by`]): an event at a file read that can change it, a config of any name,
//! a marker (`.git`, a workspace's, an ignore file, a cache tag), a file that now names an
//! option, a directory created or moved in that holds one of those, or a removed directory
//! that held one. A JSON write that says nothing before and after (a build's output in a
//! gitignored `.next`) reads that file alone, and nothing is decided again.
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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime};

use oxc_resolver::{ExtendsField, ResolverGeneric, TsConfig};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_project::cache::{Digest, OnDisk, Store};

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
    /// Whether some file read may make a TypeScript program emit JavaScript files
    /// ([`Scan::emits_js`]). Every file of the search was read only under
    /// [`Programs::none_check`]: with it and without this, no TypeScript program holds a
    /// JavaScript file at all, so none emits one (as CommonJS, or with imports erased) and a
    /// JavaScript file runs as written (the runtime link fact, `crate::runtime`).
    pub may_emit_js: bool,
    /// The cache directories the search skipped, and the links to one with their targets
    /// (normalized, with a trailing `/`): a file there is never known unchecked, its configs
    /// unread ([`Programs::in_cache`]).
    caches: Vec<String>,
    /// Every `node_modules` directory of the searched roots (outside another `node_modules`,
    /// `.git` and the cache directories), sorted: where any build rooted in the workspace can
    /// look a package up, whatever directory it resolves from (a bundler's `root` and
    /// `dedupe`, a linked workspace package kept by its link; sol-pr32 2). All of them only
    /// under [`Programs::none_check`], whose proof walked everything; the runtime link fact
    /// (`crate::runtime`) reads it only then.
    pub modules: Arc<[PathBuf]>,
    /// Read with every file of the search ([`discover`]'s `everything`, the type layer's
    /// universe): every JSON file a config's chain may set `checkJs` from was read, whatever
    /// the others say. Otherwise the read stops once one sets it.
    pub everything: bool,
    /// Whether the search was complete (see the module documentation), whatever the files
    /// say.
    pub complete: bool,
    /// Read with [`Programs::everything`]: whether [`Programs::digest`] holds every file a
    /// program of the workspace can read but the host's files and `node_modules` (#158): the
    /// walk saw every file of the search (no symbolic link out of it, every directory read),
    /// every program config lies in it, and every directory a config's path options name
    /// ([`Reach`]) does too, outside the cache directories. A file appearing anywhere a program
    /// may take it then changes the digest.
    pub listed: bool,
    /// Why the search could not be complete for want of a boundary ([`search_root`]): no
    /// repository holds the workspace, the repository lies inside another one, or the root is
    /// reached through a symbolic link; with what lifts it. What a host tells its user once
    /// ([`crate::NodeResolver::coverage_notice`]): the proofs that rest on a complete search
    /// are then never made.
    pub unbounded: Option<Unbounded>,
    /// Whether every file read was read with certainty ([`Scan::uncertain`]), sets `checkJs`
    /// only in its `compilerOptions` (no command line's `-checkJs`), and every chain is shallow
    /// enough to read ([`MAX_DEPTH`]).
    pub certain: bool,
    /// The files read whose `extends` chain may set `checkJs` ([`chain_checks`]), whatever
    /// their name (`tsc -p` opens any), packages' included: the configs a program checking
    /// JavaScript can be opened from. Complete only with [`Programs::everything`].
    pub checking_configs: Vec<PathBuf>,
    /// Of [`Programs::checking_configs`], the bases: a config another one `extends` and none
    /// references (nor a script names), other than a `tsconfig.json` or `jsconfig.json`, which
    /// TypeScript builds only when named on a command line (as the checked proof reads them,
    /// [`read_programs`]). Its program can make a file's answer unknown, never checked.
    pub base_configs: Vec<PathBuf>,
    /// Every file read a program can be opened from, whatever it checks: a `tsconfig*` or
    /// `jsconfig*`, one a `references` or a script names, or one naming `compilerOptions` (`tsc
    /// -p` opens any), outside `node_modules`. Read only with [`Programs::everything`].
    pub program_configs: Vec<PathBuf>,
    /// Whether some command line read runs a TypeScript compiler with an option that changes
    /// what it reports ([`Scan::reporting_option`]): a program none of
    /// [`Programs::program_configs`] describes.
    pub reporting_option: bool,
    /// Of [`Programs::program_configs`], those the workspace's builds type-check
    /// ([`run_configs`]): what the `package.json` scripts' compilers run, with every config
    /// their references reach. `None` when that cannot be told. Read only with
    /// [`Programs::everything`].
    pub run_configs: Option<Vec<PathBuf>>,
    /// A hash of every file read (its path and its bytes), the search's completeness and
    /// certainty: what the configs are, as read. With [`Programs::everything`], also of every
    /// other file of the search: its path, and a declaration file's bytes
    /// ([`WalkedFiles::sources`]); and of [`Programs::listed`].
    pub digest: u128,
    /// Whether some config the programs are read from (a `tsconfig*.json` or `jsconfig*.json`,
    /// or a file its chain reaches) sets `noCheck`: a program may then check no file it holds,
    /// so no file is claimed checked.
    pub no_check: bool,
    /// The files read whose edit can change the answer (normalized), existing or not: a config
    /// (`tsconfig*`, `jsconfig*`), one an `extends`, `references` or script reaches, and any
    /// other that said something ([`Scan::inert`]). An edit of any other leaves it as it was
    /// when the file stays inert ([`Programs::changed_by`]).
    active: FxHashSet<String>,
    /// The symbolic links to directories met (normalized, with a trailing `/`): removing one
    /// may complete the search.
    linked: Vec<String>,
    /// The searched roots (normalized, with a trailing `/`): an event elsewhere changes the
    /// answer only at a file read ([`Programs::active`], a package's), what lies above them
    /// being stamped ([`Programs::fresh`]).
    searched: Vec<String>,
    /// The packages' directories whose configs were read (normalized, with a trailing `/`): a
    /// file created there may be one.
    packages: Vec<String>,
    /// For a live host, what lies outside the directories it observes, as read.
    stamps: Vec<Stamp>,
    /// When the stamps were last found as read (the read's start at first): within the
    /// refresh window of it, [`Programs::fresh`] compares nothing.
    checked: Mutex<Instant>,
    /// A comparison a host started at its batch's start ([`Programs::begin_check`]), with when.
    pending: Mutex<Option<(Instant, std::thread::JoinHandle<bool>)>>,
    /// A comparison off the host's thread found a stamp changed: every later
    /// [`Programs::fresh`] answers `false`.
    changed: AtomicBool,
    /// When a host last asked ([`Programs::fresh`]): the keeper stops after [`KEEP_IDLE`].
    asked: Mutex<Instant>,
    /// Whether the keeper runs ([`Programs::keep`]).
    keeping: AtomicBool,
}

/// How long after a live host's last question the keeper ([`Programs::keep`]) goes on comparing
/// in the background: an idle host costs nothing, and its first question after that compares
/// on its own thread.
const KEEP_IDLE: Duration = Duration::from_secs(10);

/// What [`Programs::fresh`] compares for a live host.
enum Stamp {
    /// A file read, with its modification time (`None`: missing).
    File(PathBuf, Option<SystemTime>),
    /// An ancestor directory's entries that can change the answer: its configs and workspace
    /// markers ([`ancestor_entries`]), with the directory's own times when they were settled
    /// at the listing ([`DirectoryTimes`]): equal times mean equal entries, so it is listed
    /// again only when they moved.
    Entries(PathBuf, Mutex<Option<DirectoryTimes>>, Vec<String>),
    /// An `extends` package looked up from a directory, with the real directories found
    /// ([`package_directories`]): a package installed, removed, shadowed or retargeted (pnpm
    /// relinks `node_modules/<name>` on an update) with no event a host hears.
    Package(PathBuf, String, Vec<PathBuf>),
}

/// A directory's identity and times, read before listing it: any entry created, removed or
/// renamed in it moves its modification time and, on Unix, its status-change time (which no
/// `utimes` can set back). Times this close to the clock may still move within the file
/// system's granularity ([`SETTLED`]), so they are not kept ([`directory_times`]).
#[derive(PartialEq, Eq, Clone, Copy)]
struct DirectoryTimes {
    modified: SystemTime,
    #[cfg(unix)]
    changed: (i64, i64),
    #[cfg(unix)]
    id: (u64, u64),
}

/// How old a directory's times must be to be trusted as a stamp: coarser than any file
/// system's time granularity (FAT's two seconds), so an entry created in the same tick as the
/// stamp is never missed.
const SETTLED: Duration = Duration::from_secs(3);

/// `directory`'s times ([`DirectoryTimes`]) when they are settled ([`SETTLED`]); `None` when
/// they are not, or cannot be read: the directory is then listed on every check.
fn directory_times(directory: &Path) -> Option<DirectoryTimes> {
    let meta = std::fs::metadata(directory).ok()?;
    let modified = meta.modified().ok()?;
    #[cfg(unix)]
    let (changed, id) = {
        use std::os::unix::fs::MetadataExt;
        ((meta.ctime(), meta.ctime_nsec()), (meta.dev(), meta.ino()))
    };
    let now = SystemTime::now();
    let settled = |time: SystemTime| now.duration_since(time).is_ok_and(|age| age >= SETTLED);
    #[cfg(unix)]
    let settled = settled(modified)
        && u64::try_from(changed.0)
            .is_ok_and(|seconds| settled(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)));
    #[cfg(not(unix))]
    let settled = settled(modified);
    settled.then_some(DirectoryTimes {
        modified,
        #[cfg(unix)]
        changed,
        #[cfg(unix)]
        id,
    })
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
            is_config_like(name.as_bytes())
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

/// Whether a file named `name` may be a config `tsc -p` opens: a `tsconfig*` or `jsconfig*`
/// file of any extension or none (`tsconfig.jsonc`, `tsconfig`), whatever the case.
fn is_config_like(name: &[u8]) -> bool {
    name.len() >= 8
        && (name[..8].eq_ignore_ascii_case(b"tsconfig")
            || name[..8].eq_ignore_ascii_case(b"jsconfig"))
}

/// Whether a file event at `path` can change [`discover`]'s answer whatever was read: a file
/// [`discover`] reads ([`is_json_name`]) outside `node_modules`, a workspace marker, an ignore
/// file, a cache tag, or a directory (moved in, created: it may hold any of them).
pub fn is_program_input(path: &str) -> bool {
    is_program_input_name(path) || (!crate::in_node_modules(path) && Path::new(path).is_dir())
}

/// [`is_program_input`] by the name alone (no directory looked at).
pub(crate) fn is_program_input_name(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    (is_json_name(std::ffi::OsStr::new(name)) || is_marker(name)) && !crate::in_node_modules(path)
}

/// The names whose creation, edit or removal changes what [`discover`] searches: a repository
/// or workspace marker, an ignore file (the first walk's order), a cache tag, or a lockfile (an
/// install or update moves the `extends` packages, whose own events no host hears).
fn is_marker(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | "pnpm-workspace.yaml"
            | "lerna.json"
            | ".gitignore"
            | ".ignore"
            | "CACHEDIR.TAG"
            | "pnpm-lock.yaml"
            | "package-lock.json"
            | "yarn.lock"
            | "bun.lock"
            | "bun.lockb"
    )
}

fn ends_with_json(name: &str) -> bool {
    ends_with_ignoring_case(name.as_bytes(), b".json")
}

fn ends_with_ignoring_case(name: &[u8], suffix: &[u8]) -> bool {
    name.len() > suffix.len() && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

/// Where the configs of a workspace at `root` are searched ([`SearchRoot`]), and whether that
/// search can be complete: the nearest ancestor (or `root`) that is a repository's root
/// (`.git`), complete when no ancestor above it is a repository or a package manager's
/// workspace; else the nearest workspace root, else `root`, neither complete (a sibling's config
/// elsewhere may include the root's files, and with no repository where its project ends cannot
/// be known: a `package.json` is as often one of several packages of a repository whose root
/// holds none, #148). Vite's `searchForWorkspaceRoot` widens the same way.
///
/// A root reached through a symbolic link (its real path another) is never complete: the search
/// walks the link's ancestors, while a config of the real path's repository may include its
/// files (and one of the link's own, through the link).
///
/// `standalone`: the host attests that nothing above the repository includes its files
/// ([`crate::NodeResolver::set_standalone_workspace`]), so a repository's root is complete
/// whatever its ancestors hold. `tsc` itself stops at no `.git` (an enclosing directory's
/// `tsconfig.json` includes a nested repository's files, a submodule's or a nested worktree's,
/// whose `.git` is a file), so without that attestation the ancestors are looked at.
///
/// When the search cannot be complete, [`SearchRoot::unbounded`] says why and what lifts it,
/// for the host's notice.
pub(crate) fn search_root(root: &Path, standalone: bool) -> SearchRoot {
    let linked = std::fs::canonicalize(root).ok().filter(|real| {
        js_config::fold(real.to_string_lossy()) != js_config::fold(root.to_string_lossy())
    });
    let mut found = None;
    let mut workspace = None;
    for directory in root.ancestors() {
        if directory.join(".git").exists() {
            found = Some(directory);
            break;
        }
        if workspace.is_none() && is_workspace_root(directory) {
            workspace = Some(directory.to_owned());
        }
    }
    let (directory, unbounded) = match found {
        Some(repository) => {
            // The outermost repository or workspace above it: checking from there lifts it.
            let outer = (!standalone)
                .then(|| {
                    repository
                        .ancestors()
                        .skip(1)
                        .filter(|above| above.join(".git").exists() || is_workspace_root(above))
                        .last()
                })
                .flatten();
            let unbounded = outer.map(|outer| {
                let remedy = if outer.join(".git").exists() {
                    format!(
                        "check from the outer repository's root, {}",
                        outer.display()
                    )
                } else {
                    format!(
                        "check from the outer workspace's root, {}, once it is a repository's \
                         (`git init` there)",
                        outer.display()
                    )
                };
                Unbounded {
                    why: format!(
                        "the repository at {} lies inside another repository or workspace ({}), \
                         whose configs may include its files",
                        repository.display(),
                        outer.display()
                    ),
                    remedy,
                }
            });
            (repository.to_owned(), unbounded)
        }
        None => {
            let directory = workspace.unwrap_or_else(|| root.to_owned());
            let unbounded = Unbounded {
                why: format!(
                    "no repository (`.git`) holds {}, so where its project ends, and which \
                     configs may include its files, cannot be known",
                    directory.display()
                ),
                remedy: "check from inside the project's repository (a checkout with its \
                         `.git`), or run `git init` at the project's root and check from there"
                    .to_owned(),
            };
            (directory, Some(unbounded))
        }
    };
    // Through a link: whatever else holds, the real path's configs are not searched.
    let unbounded = match linked {
        Some(real) => Some(Unbounded {
            why: format!(
                "{} is reached through a symbolic link (its real path is {}), and the configs of \
                 the real path's repository may include its files",
                root.display(),
                real.display()
            ),
            remedy: format!("check, or open, its real path {}", real.display()),
        }),
        None => unbounded,
    };
    SearchRoot {
        directory,
        complete: unbounded.is_none(),
        unbounded,
    }
}

/// What [`search_root`] found.
pub(crate) struct SearchRoot {
    /// Where the configs are searched.
    pub directory: PathBuf,
    /// Whether nothing outside it can include its files (see [`search_root`]).
    pub complete: bool,
    /// Why not, and what lifts it, for the host's notice ([`Programs::unbounded`]).
    pub unbounded: Option<Unbounded>,
}

/// Why the configs' search has no boundary ([`search_root`]), and what the user can do to give
/// it one: what a host's notice says ([`crate::NodeResolver::coverage_notice`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unbounded {
    pub why: String,
    pub remedy: String,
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
    /// Whether a directory or entry could not be read (permissions): it may hold a config.
    unreadable: bool,
    /// The `node_modules` directories met (never entered): with `everything`, every one under
    /// the roots outside another `node_modules`, `.git` and the cache directories.
    modules: Vec<PathBuf>,
    /// With `everything`: every other file met, as a sum of one hash per file (in any order):
    /// its path, and a declaration file's bytes ([`source_hash`]). What a TypeScript program
    /// can take from the search besides the JSON files: an `include` glob's matches, a
    /// resolution's candidates.
    sources: u128,
}

/// A walker thread's share of [`WalkedFiles::sources`], added to the total when the thread is
/// done with it.
struct SourceSum {
    sum: u128,
    total: Arc<Mutex<u128>>,
}

impl SourceSum {
    /// Adds a file's hash. A method: a closure calling it holds the whole sum, so its share
    /// is added when the closure is dropped (a closure writing the field would hold that field
    /// alone).
    fn add(&mut self, hash: u128) {
        self.sum = self.sum.wrapping_add(hash);
    }
}

impl Drop for SourceSum {
    fn drop(&mut self) {
        let mut total = self.total.lock().expect("not poisoned");
        *total = total.wrapping_add(self.sum);
    }
}

/// One file's share of [`WalkedFiles::sources`]: its path, and a declaration file's bytes
/// ([`solid_project::is_declaration_name`], the rule the type layer reads them by); `None`
/// when a declaration file cannot be read. The bytes' digest comes from `store` when it can
/// tell the file unchanged since it last read it (`solid_cache`: its metadata, #164 S2), so a
/// warm walk stats a built tree's declaration files instead of reading them.
fn source_hash(path: &Path, store: Option<&dyn Store>) -> Option<u128> {
    let bytes = path.as_os_str().as_encoded_bytes();
    if !path
        .file_name()
        .is_some_and(|name| solid_project::is_declaration_name(&name.to_string_lossy()))
    {
        return Some(xxhash_rust::xxh3::xxh3_128(bytes));
    }
    let known = path
        .to_str()
        .and_then(|path| store?.disk(path, None))
        .and_then(|state| match state {
            OnDisk::File(digest) => Some(digest),
            _ => None,
        });
    let digest = match known {
        Some(digest) => digest,
        None => {
            let text = std::fs::read(path).ok()?;
            Digest {
                len: text.len() as u64,
                hash: xxhash_rust::xxh3::xxh3_128(&text),
            }
        }
    };
    Some(xxhash_rust::xxh3::xxh3_128_with_seed(
        bytes,
        (digest.hash as u64) ^ ((digest.hash >> 64) as u64) ^ digest.len,
    ))
}

/// Every `*.json` file under `roots` (less `skip`, `node_modules`, `.git` and cache
/// directories): with `everything`, in ignored and hidden directories too, else as the ignore
/// rules (`.gitignore`, `.ignore`, hidden names) leave them; with the symbolic links to
/// directories and the cache directories met ([`WalkedFiles`]).
fn walk_json(
    roots: &[PathBuf],
    skip: Option<&Path>,
    everything: bool,
    store: Option<&dyn Store>,
) -> WalkedFiles {
    let Some((first, rest)) = roots.split_first() else {
        return WalkedFiles::default();
    };
    let mut builder = ignore::WalkBuilder::new(first);
    for root in rest {
        builder.add(root);
    }
    let found = Mutex::new(Vec::new());
    let linked = Mutex::new(Vec::new());
    let unreadable = std::sync::atomic::AtomicBool::new(false);
    let caches = Arc::new(Mutex::new(Vec::new()));
    let skipped = Arc::clone(&caches);
    let modules = Arc::new(Mutex::new(Vec::new()));
    let met = Arc::clone(&modules);
    let sources = Arc::new(Mutex::new(0u128));
    let skip = skip.map(Path::to_owned);
    builder
        .require_git(false)
        .standard_filters(!everything)
        .follow_links(false)
        .filter_entry(move |entry| {
            let name = entry.file_name();
            if name == "node_modules" {
                // Where a loader looks packages up: kept for the runtime link fact
                // ([`Programs::modules`]), a link to one included.
                met.lock()
                    .expect("not poisoned")
                    .push(entry.path().to_owned());
                return false;
            }
            if name == ".git" || skip.as_deref().is_some_and(|skip| entry.path() == skip) {
                return false;
            }
            // The first walk reads a cache the ignore rules leave, as `solid-check`'s own walk
            // does: both hosts answer alike. The second skips it ([`Programs::in_cache`]).
            let cache = everything
                && entry.file_type().is_some_and(|kind| kind.is_dir())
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
            let (found, linked, unreadable, caches) = (&found, &linked, &unreadable, &caches);
            let mut sum = SourceSum {
                sum: 0,
                total: Arc::clone(&sources),
            };
            Box::new(move |entry| {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        // An I/O error (not an ignore file's bad glob): unread, it may hold a
                        // config.
                        if error.io_error().is_some() {
                            unreadable.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        return ignore::WalkState::Continue;
                    }
                };
                let Some(kind) = entry.file_type() else {
                    return ignore::WalkState::Continue;
                };
                let json = is_json_name(entry.file_name());
                // Any other file a program may take (an untracked module, a declaration file):
                // its name, and a declaration's text, are part of what was read.
                let source = everything
                    && !json
                    && (kind.is_file() || (kind.is_symlink() && entry.path().is_file()));
                if source {
                    match source_hash(entry.path(), store) {
                        Some(hash) => sum.add(hash),
                        None => unreadable.store(true, std::sync::atomic::Ordering::Relaxed),
                    }
                }
                if kind.is_file() && json {
                    found.lock().expect("not poisoned").push(entry.into_path());
                } else if kind.is_symlink() {
                    let path = entry.path();
                    if json && path.is_file() {
                        found.lock().expect("not poisoned").push(path.to_owned());
                    } else if everything && path.is_dir() && is_cache_directory(path) {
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
        unreadable: unreadable.into_inner(),
        modules: std::mem::take(&mut *modules.lock().expect("not poisoned")),
        sources: *sources.lock().expect("not poisoned"),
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

/// A directory [`discover`]'s walk of ignored and hidden directories skips: a cache directory
/// (Cargo's `target`) holds no config one runs. It is one when it holds a `CACHEDIR.TAG` file
/// starting with the specification's signature (<https://bford.info/cachedir/>): a file of that
/// name alone (empty, or another text) does not make one.
pub fn is_cache_directory(directory: &Path) -> bool {
    use std::io::Read as _;
    const SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";
    let Ok(mut tag) = std::fs::File::open(directory.join("CACHEDIR.TAG")) else {
        return false;
    };
    let mut head = [0; SIGNATURE.len()];
    tag.read_exact(&mut head).is_ok() && head == SIGNATURE
}

/// Whether [`discover`] reads a file of this name: any `*.json`, `*.jsonc` or `*.json5`, and
/// any `tsconfig*` or `jsconfig*` file of any extension or none (`tsc -p` opens any name),
/// whatever the case. Bytes: a name need not be UTF-8.
pub fn is_json_name(name: &std::ffi::OsStr) -> bool {
    let name = name.as_encoded_bytes();
    ends_with_ignoring_case(name, b".json")
        || ends_with_ignoring_case(name, b".jsonc")
        || ends_with_ignoring_case(name, b".json5")
        || is_config_like(name)
}

/// What one JSON file says that matters to the programs.
#[derive(Default)]
struct Scan {
    /// It sets `checkJs` (or may: it does not parse and names it, names `--checkJs`, or it
    /// cannot be read with certainty: [`Scan::uncertain`]).
    checks: bool,
    /// It sets `noCheck` (or may).
    no_check: bool,
    /// It was not read with certainty: not UTF-8 (TypeScript decodes a UTF-16 file by its BOM,
    /// and a stray byte lossily), duplicate keys (TypeScript merges two `compilerOptions`),
    /// not clean JSONC (TypeScript's parser recovers), too large to parse, or unreadable.
    uncertain: bool,
    /// A command line in it names `-checkJs` (a script's `tsc --checkJs`): it checks
    /// JavaScript with no config saying so.
    flag: bool,
    /// It may make a TypeScript program hold JavaScript files and emit them: it names
    /// `allowJs` anywhere but beside a `noEmit: true` (an option, a command line's
    /// `--allowJs`), or a `compilerOptions` of it sets `noEmit` to anything but `true` (a
    /// `jsconfig.json` allows JavaScript and emits nothing by default: only `noEmit` off makes
    /// it emit), or it was not read with certainty ([`may_emit_js`]). By name, as `checkJs` is
    /// read: no chain is followed, so a base alone counts.
    emits_js: bool,
    /// A hash of its bytes (0: missing).
    hash: u64,
    /// Its `extends` specifiers.
    extends: Vec<String>,
    /// Its `references` paths.
    references: Vec<String>,
    /// The paths its `package.json` scripts pass to `tsc -p`/`--project`/`-b`/`--build`.
    projects: Vec<String>,
    /// The programs its `package.json` scripts' compilers type-check ([`crate::scripts`]).
    runs: Vec<crate::scripts::Run>,
    /// What some command line of it type-checks cannot be told: a script's compiler run
    /// elsewhere or with what may expand ([`crate::scripts::Script::runs_unsure`]), a
    /// `package.json` that names a compiler and does not parse, or a task runner's file
    /// ([`is_task_file`]) that names a compiler.
    runs_unsure: bool,
    /// It names `compilerOptions`: `tsc -p` can open it as a program, whatever its name.
    compiler_options: bool,
    /// A command line in it runs a TypeScript compiler (`tsc`, `tsgo`, `vue-tsc`) with an
    /// option that can change what it reports (`--strict`, any but the output and project
    /// options [`names_reporting_option`] leaves): a program no config describes.
    reporting_option: bool,
    /// Where a program it describes (or a config extending it) may take files from ([`Reach`]):
    /// read of a file that can be a program or a base.
    reach: Reach,
}

/// The directories a config's path options name ([`reach_of`]): a program's files are taken
/// there, and its imports looked up there. [`discover`] checks that they lie in the search
/// ([`Programs::listed`]).
#[derive(Default)]
struct Reach {
    /// The fixed directories (absolute, lexical, up to the first wildcard) of its `include` and
    /// `files` entries and of its `baseUrl`, `rootDir`, `rootDirs` and `typeRoots`.
    directories: Vec<PathBuf>,
    /// Its `paths` mappings' targets, as written: relative to a `baseUrl` of the chain (or to
    /// its own directory), which a file of the chain may set.
    mapped: Vec<String>,
    /// Its `baseUrl`, resolved.
    base_url: Option<PathBuf>,
    /// Some value could not be placed: the file did not parse, or a `${configDir}` template
    /// climbs out of the directory it stands for.
    unknown: bool,
}

impl Scan {
    /// A file not read with certainty: it may set anything, so it counts as setting `checkJs`.
    fn uncertain() -> Scan {
        Scan {
            checks: true,
            uncertain: true,
            emits_js: true,
            ..Scan::default()
        }
    }

    /// Whether it says nothing the programs read: an event that leaves a file inert changes
    /// nothing [`discover`] found ([`Programs::changed_by`]).
    fn inert(&self) -> bool {
        !(self.checks || self.no_check || self.uncertain || self.emits_js)
            && self.extends.is_empty()
            && self.references.is_empty()
            && self.projects.is_empty()
            && self.runs.is_empty()
            && !self.runs_unsure
    }
}

/// Reads the file at `path` ([`Scan`]): a missing one says nothing (TypeScript reads nothing
/// from it either), one that cannot be read with certainty is [`Scan::uncertain`].
fn scan(path: &Path) -> Scan {
    let mut bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Scan::default(),
        Err(_) => return Scan::uncertain(),
    };
    let hash = xxhash_rust::xxh3::xxh3_64(&bytes) | 1;
    let mut found = scan_bytes(path, &mut bytes);
    found.hash = hash;
    found
}

/// [`scan`] of the bytes read.
fn scan_bytes(path: &Path, bytes: &mut Vec<u8>) -> Scan {
    if bytes.starts_with(b"\xEF\xBB\xBF") {
        bytes.drain(..3);
    }
    let Ok(text) = String::from_utf8(std::mem::take(bytes)) else {
        // Not placed when it may be a program: a config's name, or a NUL (perhaps UTF-16,
        // which TypeScript decodes by its BOM).
        let named = is_config_like(path.file_name().unwrap_or_default().as_encoded_bytes());
        return Scan {
            reach: Reach {
                unknown: named || bytes.contains(&0),
                ..Reach::default()
            },
            ..Scan::uncertain()
        };
    };
    let lower = text.to_ascii_lowercase();
    scan_text(path, text, &lower)
}

/// The path options [`Reach`] reads, lower-cased.
const PATH_OPTIONS: [&str; 6] = [
    "include",
    "files",
    "baseurl",
    "rootdir",
    "typeroots",
    "paths",
];

/// [`reach_of`] a file [`scan_text`] does not parse: parsed here (leniently: only the values
/// are read). One that does not parse is not placed.
fn reach_parsed(path: &Path, text: &str, named: bool) -> Reach {
    let mut text = text.to_owned();
    let parsed = if text.len() > MAX_PARSED || json_strip_comments::strip(&mut text).is_err() {
        None
    } else {
        serde_json::from_str::<serde_json::Value>(&text).ok()
    };
    match parsed {
        Some(serde_json::Value::Object(top)) => reach_of(path, &top, named),
        _ => Reach {
            unknown: true,
            ..Reach::default()
        },
    }
}

/// Where the programs a file may describe take files from ([`Reach`]), from its parsed object:
/// read of a file that can be a program or a base, by its name (`named`: a
/// `tsconfig*`/`jsconfig*`) or its `compilerOptions` (not a `package.json`'s `files`).
fn reach_of(path: &Path, top: &serde_json::Map<String, serde_json::Value>, named: bool) -> Reach {
    if !named && field(top, "compilerOptions").is_empty() {
        return Reach::default();
    }
    let directory = path.parent().unwrap_or(Path::new("/"));
    let mut reach = Reach::default();
    // A value's directory, or `None` when a `${configDir}` template climbs out of the config
    // it stands for (that config is a program of the search, checked as one).
    let place = |reach: &mut Reach, value: &str| {
        let value = slashes(value);
        if let Some(rest) = value.strip_prefix("${configDir}") {
            if Path::new(rest)
                .components()
                .any(|component| component == Component::ParentDir)
            {
                reach.unknown = true;
            }
            return;
        }
        reach
            .directories
            .push(lexical(&directory.join(fixed_prefix(Path::new(&*value)))));
    };
    let strings = |value: &serde_json::Value| -> Vec<String> {
        match value {
            serde_json::Value::String(one) => vec![one.clone()],
            serde_json::Value::Array(many) => many
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect(),
            _ => Vec::new(),
        }
    };
    for key in ["include", "files"] {
        for value in field(top, key) {
            for value in strings(value) {
                place(&mut reach, &value);
            }
        }
    }
    for options in field(top, "compilerOptions") {
        let Some(options) = options.as_object() else {
            continue;
        };
        for key in ["baseUrl", "rootDir", "rootDirs", "typeRoots"] {
            for value in field(options, key) {
                for value in strings(value) {
                    place(&mut reach, &value);
                    if key == "baseUrl" && !value.starts_with("${configDir}") {
                        reach.base_url = reach.directories.last().cloned();
                    }
                }
            }
        }
        for paths in field(options, "paths") {
            for targets in paths
                .as_object()
                .into_iter()
                .flat_map(|paths| paths.values())
            {
                reach.mapped.extend(strings(targets));
            }
        }
    }
    reach
}

/// What a file says of the options and commands [`discover`] reads ([`scan_bytes`]), from its
/// text and its text lower-cased.
fn scan_text(path: &Path, mut text: String, lower: &str) -> Scan {
    // Option names are read whatever their ASCII case: TypeScript 7.0.2 rejects `"CheckJs"`
    // (TS5025) and ignores `"CompilerOptions"`, but a file naming one so only becomes unknown
    // where it could have been unchecked, never wrong, so the safe reading is kept. An escape
    // can spell one (TypeScript 7's scanner decodes `\u004A`, `\x4A`, `\s`, a line continuation):
    // only a file naming none of them, with no backslash, is skipped unparsed. One with an
    // escape JSON lacks fails the strict parse below, so it is uncertain. A `package.json` is
    // parsed when a script may name a project, a build or a response file.
    let escaped = text.contains('\\');
    let names = |name: &str| escaped || lower.contains(name);
    let mut compiler_options = names("compileroptions");
    let reporting_option = names_reporting_option(lower);
    let name = path.file_name().unwrap_or_default();
    let is_manifest = name.eq_ignore_ascii_case("package.json");
    let manifest = is_manifest && (escaped || names_project_flag(lower));
    // A `package.json` naming a compiler is parsed for what its scripts run (the type layer's
    // judges); one parsed for that alone is never uncertain for the coverage proof, only unsure
    // of what it runs.
    let runner = is_manifest && crate::scripts::names_compiler(lower);
    let runs_unsure = is_task_file(name) && crate::scripts::names_compiler(lower);
    let emits_js = (names("allowjs") || names("noemit")) && may_emit_js(&text, lower);
    let strict =
        names("checkjs") || names("nocheck") || names("extends") || names("references") || manifest;
    // Where its programs take files from ([`Reach`]): of a file that may be a program or a base
    // and names a path option, from the parse below when there is one.
    let named = is_config_like(name.as_encoded_bytes());
    let placed = (named || compiler_options) && PATH_OPTIONS.iter().any(|option| names(option));
    if !(strict || runner) {
        return Scan {
            compiler_options,
            reporting_option,
            emits_js,
            runs_unsure,
            reach: if placed {
                reach_parsed(path, &text, named)
            } else {
                Reach::default()
            },
            ..Scan::default()
        };
    }
    let uncertain = || {
        let reach = Reach {
            unknown: placed,
            ..Reach::default()
        };
        if strict {
            Scan {
                compiler_options,
                reporting_option,
                runs_unsure: true,
                reach,
                ..Scan::uncertain()
            }
        } else {
            Scan {
                compiler_options,
                reporting_option,
                emits_js,
                runs_unsure: true,
                reach,
                ..Scan::default()
            }
        }
    };
    if text.len() > MAX_PARSED {
        return uncertain();
    }
    if json_strip_comments::strip(&mut text).is_err() {
        return uncertain();
    }
    // Strictly: no duplicate key at any level (keys compared whatever their case).
    let Ok(Strict(serde_json::Value::Object(top))) = serde_json::from_str::<Strict>(&text) else {
        return uncertain();
    };
    if escaped {
        // An escape made every name count as written; parsed, only a key says it (decoded:
        // `"compiler\u004Fptions"` is one). TypeScript reads no option from a value.
        compiler_options = !field(&top, "compilerOptions").is_empty();
    }
    let directory = path.parent().unwrap_or(Path::new("/"));
    let mut found = Scan {
        compiler_options,
        reporting_option,
        emits_js,
        runs_unsure,
        reach: if placed {
            reach_of(path, &top, named)
        } else {
            Reach::default()
        },
        ..Scan::default()
    };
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
    // A command line that runs `tsc --checkJs` or `-checkJs` (TypeScript takes long options
    // with one dash): any string value naming it, decoded (a `package.json`'s script, an nx
    // `project.json`'s command).
    found.flag = top.values().any(names_check_js_flag);
    found.checks |= found.flag;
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
    if manifest || runner {
        for scripts in field(&top, "scripts") {
            let Some(scripts) = scripts.as_object() else {
                found.runs_unsure |= runner;
                continue;
            };
            for script in scripts.values() {
                let Some(script) = script.as_str() else {
                    found.runs_unsure |= runner;
                    continue;
                };
                let read = crate::scripts::read(script, directory);
                found.runs_unsure |= read.runs_unsure;
                found.runs.extend(read.runs);
                if manifest {
                    found.projects.extend(read.projects);
                    if !read.certain {
                        found.uncertain = true;
                        found.flag = true;
                        found.checks = true;
                        found.runs_unsure = true;
                    }
                }
            }
        }
    }
    found
}

/// Whether a file of this name may hold a task runner's commands, which may run a compiler on a
/// config of their choosing (nx's `project.json`, a VS Code `tasks.json`, `turbo.json`, a Deno
/// config's tasks): one that names a compiler leaves what the workspace's builds type-check
/// unsure ([`Scan::runs_unsure`]).
fn is_task_file(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    matches!(
        name.as_str(),
        "project.json"
            | "nx.json"
            | "workspace.json"
            | "angular.json"
            | "turbo.json"
            | "tasks.json"
            | "deno.json"
            | "deno.jsonc"
            | "lerna.json"
            | "rush.json"
            | "moon.json"
    )
}

/// Whether the file at `text` (`lower`: lower-cased), which names `allowJs` or `noEmit`, may
/// make a TypeScript program emit JavaScript files ([`Scan::emits_js`]). It does not when it
/// parses as JSONC and
/// - every `noEmit` a `compilerOptions` of it sets is `true` (a base or a `jsconfig.json` that
///   turns it off emits), and no command line names `noEmit false`;
/// - every `allowJs` it names is an option of a `compilerOptions` that sets `noEmit: true`
///   itself (an `allowJs` on a command line, or beside no `noEmit`, may emit; a config that
///   extends this one and turns `noEmit` off names it, and counts by itself).
fn may_emit_js(text: &str, lower: &str) -> bool {
    if lower.contains("noemit false") || lower.contains("noemit=false") {
        return true;
    }
    let mut text = text.to_owned();
    if json_strip_comments::strip(&mut text).is_err() {
        return true;
    }
    let Ok(serde_json::Value::Object(top)) = serde_json::from_str::<serde_json::Value>(&text)
    else {
        return true;
    };
    let mut allowed = 0;
    for options in field(&top, "compilerOptions") {
        let Some(options) = options.as_object() else {
            continue;
        };
        let no_emit = field(options, "noEmit");
        if !no_emit.iter().all(|value| value.as_bool() == Some(true)) {
            return true;
        }
        let allows = field(options, "allowJs").len();
        if allows != 0 && no_emit.is_empty() {
            return true;
        }
        allowed += allows;
    }
    // Every `allowJs` the text names is one of those options (none in a script, none escaped
    // out of sight).
    lower.matches("allowjs").count() != allowed
}

/// Whether `lower` (a file's text, lower-cased) may hold a script token [`crate::scripts::read`]
/// reads: `-project`, `-build` (any number of dashes), `-p`/`-b` ending where a token does
/// (whitespace, a shell separator, a string's end, an escape such as `\t`), or a response file
/// (`@args` after whitespace). A `package.json` that holds none is not parsed for its scripts.
fn names_project_flag(lower: &str) -> bool {
    if lower.contains("-project") || lower.contains("-build") {
        return true;
    }
    let bytes = lower.as_bytes();
    bytes.windows(2).enumerate().any(|(at, pair)| {
        (pair[0].is_ascii_whitespace() && pair[1] == b'@')
            || (pair[0] == b'-'
                && matches!(pair[1], b'p' | b'b')
                && bytes.get(at + 2).is_none_or(|next| {
                    next.is_ascii_whitespace() || matches!(next, b';' | b'&' | b'|' | b'"' | b'\\')
                }))
    })
}

/// Whether `lower` (a file's text, lower-cased) may run a TypeScript compiler with an option that
/// changes what it reports: a `tsc`, `tsgo` or `vue-tsc` token followed, in the same command
/// of the same JSON string (an unescaped `"` ends one: the next script is another command
/// line), by an option other than those that only pick the project or the output, or skip the
/// declaration files' own check (`--skipLibCheck`: a source file reports the same). Read
/// loosely (any such token anywhere in the text): a doubt, never a proof.
fn names_reporting_option(lower: &str) -> bool {
    // Options that change no diagnostic of a source file's semantic check.
    const NEUTRAL: [&str; 26] = [
        "p",
        "project",
        "b",
        "build",
        "noemit",
        "w",
        "watch",
        "pretty",
        "v",
        "verbose",
        "f",
        "force",
        "clean",
        "dry",
        "listfiles",
        "diagnostics",
        "extendeddiagnostics",
        "incremental",
        "tsbuildinfofile",
        "outdir",
        "declaration",
        "emitdeclarationonly",
        "sourcemap",
        "preservewatchoutput",
        "skiplibcheck",
        "skipdefaultlibcheck",
    ];
    if !(lower.contains("tsc") || lower.contains("tsgo")) {
        return false;
    }
    // An escaped quote is inside a string: only an unescaped one ends it.
    let text = lower.replace(r"\\", "  ").replace(r#"\""#, "  ");
    for string in text.split('"') {
        let mut compiler = false;
        for token in string
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | '[' | ']' | '{' | '}'))
            .filter(|token| !token.is_empty())
        {
            if matches!(token, "&&" | "||" | "|" | ";" | "&") || token.ends_with([';', '&', '|']) {
                compiler = false;
                continue;
            }
            let name = token.rsplit('/').next().unwrap_or(token);
            if matches!(name, "tsc" | "tsgo" | "vue-tsc") {
                compiler = true;
                continue;
            }
            if compiler && let Some(flag) = token.strip_prefix('-') {
                let flag = flag.trim_start_matches('-');
                let flag = flag.split('=').next().unwrap_or(flag);
                if !flag.is_empty() && !NEUTRAL.contains(&flag) {
                    return true;
                }
            }
        }
    }
    false
}

/// Whether a string in `value` (keys aside) names `-checkJs`, whatever its case and dashes.
fn names_check_js_flag(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::String(text) => text.to_ascii_lowercase().contains("-checkjs"),
        serde_json::Value::Array(values) => values.iter().any(names_check_js_flag),
        serde_json::Value::Object(object) => object.values().any(names_check_js_flag),
        _ => false,
    }
}

/// A JSON value parsed strictly: a duplicate key in any object (keys compared whatever their
/// ASCII case, as TypeScript reads option names) fails it.
struct Strict(serde_json::Value);

impl<'de> serde::Deserialize<'de> for Strict {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Strict, D::Error> {
        deserializer.deserialize_any(StrictVisitor).map(Strict)
    }
}

struct StrictVisitor;

impl<'de> serde::de::Visitor<'de> for StrictVisitor {
    type Value = serde_json::Value;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a JSON value with no duplicate key")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
        Ok(value.into())
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
        Ok(value.into())
    }

    fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E> {
        Ok(value.into())
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
        Ok(value.into())
    }

    fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
        Ok(value.into())
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(serde_json::Value::Null)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut values = Vec::new();
        while let Some(Strict(value)) = seq.next_element()? {
            values.push(value);
        }
        Ok(serde_json::Value::Array(values))
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut object = serde_json::Map::new();
        // Small objects compare keys in place; larger ones through a set.
        let mut seen: FxHashSet<String> = FxHashSet::default();
        while let Some(key) = map.next_key::<String>()? {
            let duplicate = if object.len() < 16 {
                object.keys().any(|known| known.eq_ignore_ascii_case(&key))
            } else {
                if seen.is_empty() {
                    seen.extend(object.keys().map(|known| known.to_ascii_lowercase()));
                }
                !seen.insert(key.to_ascii_lowercase())
            };
            if duplicate {
                return Err(serde::de::Error::custom("duplicate key"));
            }
            let Strict(value) = map.next_value()?;
            object.insert(key, value);
        }
        Ok(serde_json::Value::Object(object))
    }
}

/// The values of `object`'s keys equal to `name` whatever their ASCII case. TypeScript 7.0.2
/// rejects `"CheckJs"` (TS5025) and ignores `"CompilerOptions"`; reading them is the safe side
/// (a file that names one is never proven unchecked), so it is kept.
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
    scan: Scan,
    /// Whether an `extends`, `references` or script reached it (not a walk alone).
    reached: bool,
    /// The files its `extends` name (a relative base).
    extended: Vec<PathBuf>,
    /// The packages its `extends` name (indices in [`Reading::package_configs`]): any of their
    /// configs may be the base TypeScript resolves. An edge to the package, not to each of its
    /// configs, so every config extending a shared package keeps its edge at the cost of one.
    packages: Vec<usize>,
    /// The configs its `references` and scripts' `-p`/`-b` name.
    referenced: Vec<PathBuf>,
}

/// The programs of the workspace at `roots` (see the module documentation), for a host that
/// observes `observed` when it is live.
///
/// With `everything` (the type layer's universe, [`Programs::checking_configs`]), every file of
/// the search is read even once a config sets `checkJs`.
pub(crate) fn discover(
    oxc: &ResolverGeneric<WorkspaceFs>,
    roots: &[PathBuf],
    observed: &Observed,
    walked: Option<&WalkedJson>,
    everything: bool,
    standalone: bool,
    store: Option<&dyn Store>,
) -> Programs {
    // A live host's stamps are compared from a refresh window after the read's start.
    let started = Instant::now();
    let mut complete = true;
    let mut unbounded: Option<Unbounded> = None;
    let mut searched: Vec<PathBuf> = Vec::new();
    for root in roots {
        let SearchRoot {
            directory: search,
            complete: whole,
            unbounded: why,
        } = search_root(root, standalone);
        complete &= whole;
        if unbounded.is_none() {
            unbounded = why;
        }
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
        Some(walked) => walk_json(&searched, Some(&walked.root), false, None).json,
        None => walk_json(&searched, None, false, None).json,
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
        // Its times first: an entry created while it is listed moves them.
        let times = observed
            .is_some()
            .then(|| directory_times(directory))
            .flatten();
        let entries = ancestor_entries(directory);
        for name in &entries {
            let path = directory.join(name);
            if is_config_like(name.as_bytes()) && path.is_file() {
                walked.push(path);
            } else if name == "package.json" {
                stamped.push(path);
            }
        }
        listed.push(Stamp::Entries(
            directory.to_owned(),
            Mutex::new(times),
            entries,
        ));
    }
    walked.sort();
    walked.dedup();
    // The configs a program can be read from first (`tsconfig*.json`, `jsconfig*.json`), with
    // what their `extends` and `references` reach: what the checked answers need. Only when none
    // of them sets `checkJs` is every other JSON file read, for the unchecked proof.
    let (named, others): (Vec<PathBuf>, Vec<PathBuf>) = walked.into_iter().partition(|path| {
        path.file_name()
            .is_some_and(|name| is_config_like(name.as_encoded_bytes()))
    });
    let mut read = Reading::default();
    let mut caches: Vec<PathBuf> = Vec::new();
    let mut linked: Vec<PathBuf> = Vec::new();
    let mut modules: Vec<PathBuf> = Vec::new();
    // With `everything`: the walk's sum of the other files ([`WalkedFiles::sources`]), and
    // whether it saw every one (no symbolic link out of the search, every directory read).
    let mut sources = 0u128;
    let mut walked_all = false;
    complete &= read.follow(named);
    let no_check = read.any(|scan| scan.no_check);
    let mut checks = read.any(|scan| scan.checks);
    let unread: Vec<PathBuf> = if checks && !everything {
        others
    } else {
        complete &= read.follow(others);
        checks = read.any(|scan| scan.checks);
        if !checks || everything {
            // Everything else: ignored and hidden directories (`invisible/tsconfig.json`), and
            // the symbolic links that lead out of the search.
            let all = walk_json(&searched, None, true, store);
            walked_all = !escapes(&all.linked, &searched) && !all.unreadable;
            complete &= walked_all;
            sources = all.sources;
            caches = all.caches;
            linked = all.linked;
            modules = all.modules;
            modules.sort();
            modules.dedup();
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
    let may_emit_js = read.any(|scan| scan.emits_js);
    let Reading {
        files,
        known,
        reads,
        packages,
        package_configs,
        package_listed,
        lookups,
        ..
    } = read;
    // The universe: what a config's chain may set `checkJs` from, read with certainty.
    let mut certain = !reads
        .iter()
        .any(|read| read.scan.uncertain || read.scan.flag);
    let mut checking_configs = Vec::new();
    let mut base_configs = Vec::new();
    let mut program_configs = Vec::new();
    if everything {
        let referenced: FxHashSet<&PathBuf> =
            reads.iter().flat_map(|read| &read.referenced).collect();
        program_configs = files
            .iter()
            .zip(&reads)
            .filter(|(path, read)| {
                !crate::in_node_modules(&path.to_string_lossy())
                    && (read.scan.compiler_options
                        || referenced.contains(path)
                        || path
                            .file_name()
                            .is_some_and(|name| is_config_like(name.as_encoded_bytes())))
                    // A path a reference or a script names that is no file opens no program
                    // (`tsc -p missing.json` fails): its creation is heard all the same.
                    && path.is_file()
            })
            .map(|(path, _)| path.clone())
            .collect();
    }
    let run_configs = everything
        .then(|| run_configs(&files, &known, &reads, &program_configs))
        .flatten();
    let reporting_option = reads.iter().any(|read| read.scan.reporting_option);
    if everything && checks {
        let extended: FxHashSet<&PathBuf> = reads
            .iter()
            .flat_map(|read| &read.extended)
            .chain(package_configs.iter().flatten())
            .collect();
        let referenced: FxHashSet<&PathBuf> =
            reads.iter().flat_map(|read| &read.referenced).collect();
        let chains = chains_check(&known, &reads, &package_configs);
        for (at, path) in files.iter().enumerate() {
            match chains[at] {
                Some(true) => {
                    let default_name = path.file_name().is_some_and(|name| {
                        let name = js_config::fold(name.to_string_lossy());
                        name == "tsconfig.json" || name == "jsconfig.json"
                    });
                    if extended.contains(path) && !referenced.contains(path) && !default_name {
                        base_configs.push(path.clone());
                    }
                    checking_configs.push(path.clone());
                }
                Some(false) => {}
                None => certain = false,
            }
        }
    }
    let sources_listed = everything
        && walked_all
        && configs_listed(&searched, &files, &reads, &program_configs, &caches);
    let digest = {
        let mut hasher = xxhash_rust::xxh3::Xxh3::new();
        hasher.update(&[
            u8::from(complete),
            u8::from(certain),
            u8::from(everything),
            u8::from(sources_listed),
        ]);
        hasher.update(&sources.to_le_bytes());
        let mut read: Vec<(&PathBuf, u64)> = files
            .iter()
            .zip(&reads)
            .map(|(path, read)| (path, read.scan.hash))
            .collect();
        read.sort_unstable();
        for (path, hash) in read {
            hasher.update(path.as_os_str().as_encoded_bytes());
            hasher.update(&[0]);
            hasher.update(&hash.to_le_bytes());
        }
        hasher.digest128()
    };
    let normalized = |path: &Path| solid_project::normalize_path(&path.to_string_lossy());
    // `unread` (a config already checks): none of them can change the answer but by naming
    // something, which [`Programs::changed_by`] reads at its event.
    drop(unread);
    let active: FxHashSet<String> = files
        .iter()
        .zip(&reads)
        .filter(|(path, read)| {
            read.reached
                || !read.scan.inert()
                || path
                    .file_name()
                    .is_some_and(|name| is_config_like(name.as_encoded_bytes()))
        })
        .map(|(path, _)| normalized(path))
        .collect();
    let mut programs = Programs {
        checking: Vec::new(),
        index: FxHashMap::default(),
        held: true,
        none_check: complete && !checks,
        may_emit_js,
        everything,
        complete,
        listed: sources_listed,
        unbounded,
        certain,
        checking_configs,
        base_configs,
        program_configs,
        reporting_option,
        run_configs,
        digest,
        no_check,
        caches: caches
            .iter()
            .map(|cache| format!("{}/", normalized(cache)))
            .collect(),
        modules: modules.into(),
        active,
        searched: searched
            .iter()
            .map(|search| format!("{}/", normalized(search).trim_end_matches('/')))
            .collect(),
        linked: linked
            .iter()
            .map(|link| format!("{}/", normalized(link)))
            .collect(),
        packages: packages
            .iter()
            .map(|package| format!("{}/", normalized(package)))
            .collect(),
        stamps: Vec::new(),
        checked: Mutex::new(started),
        pending: Mutex::new(None),
        changed: AtomicBool::new(false),
        asked: Mutex::new(started),
        keeping: AtomicBool::new(false),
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
        // A package's files and directories by their modification times, and each lookup by
        // what it finds: no host hears events under `node_modules`, so each is compared before
        // every update or question ([`Programs::fresh`]).
        stamped.extend(package_listed);
        programs.stamps = listed;
        programs.stamps.extend(stamped.into_iter().map(|path| {
            let time = modified(&path);
            Stamp::File(path, time)
        }));
        programs.stamps.extend(
            lookups
                .into_iter()
                .map(|(directory, specifier, found)| Stamp::Package(directory, specifier, found)),
        );
    }
    if checks {
        let chains = chains_check(&known, &reads, &package_configs);
        read_programs(oxc, roots, &files, &chains, &mut programs);
    }
    programs
}

/// The configs the workspace's builds type-check: each program a `package.json` script's
/// compiler runs ([`crate::scripts::Run`], from the `package.json`'s directory), and every
/// config their `references` reach (`tsc -b` builds them; for `tsc -p`, more judges are only
/// more cautious). `None` when that cannot be told: no script runs a compiler, a command line
/// is unsure of what it runs ([`Scan::runs_unsure`]), a compiler's config does not exist where
/// it was read, or a config run that is not among `programs` (one the search did not read,
/// under `node_modules` or beyond its roots), whose program the type layer cannot open.
///
/// Only these configs, with the default project, may veto a file, so a run read wrong takes a
/// judge away and turns a rejected file into a wrong "accepted". Every compiler run that is
/// not resolved to an existing config in a known directory makes the answer `None`, never a
/// narrower set: a `-p` path missing from the `package.json`'s directory means the compiler
/// ran elsewhere (`yarn workspace web tsc -p …`, `lerna exec`, `nx exec`, a runner nobody
/// listed) or the path was spelled for another shell (`cmd.exe`'s `x.json^`).
fn run_configs(
    files: &[PathBuf],
    known: &FxHashMap<PathBuf, usize>,
    reads: &[Read],
    programs: &[PathBuf],
) -> Option<Vec<PathBuf>> {
    // No script running a compiler tells nothing of what the build checks (a `tsc -b` typed
    // by hand, a CI step): every program judges.
    if reads.iter().any(|read| read.scan.runs_unsure)
        || reads.iter().all(|read| read.scan.runs.is_empty())
    {
        return None;
    }
    let mut queue: Vec<PathBuf> = Vec::new();
    for (path, read) in files.iter().zip(reads) {
        let directory = path.parent().unwrap_or(Path::new("/"));
        for run in &read.scan.runs {
            solid_kernel::work::tick();
            let config = match run {
                crate::scripts::Run::Config(spec) => Some(referenced_path(directory, spec)),
                // As `tsc` finds it: the first `tsconfig.json` from the directory upward.
                crate::scripts::Run::Nearest => directory
                    .ancestors()
                    .map(|directory| directory.join("tsconfig.json"))
                    .find(|config| config.is_file()),
            };
            // A run whose config is not there: the compiler ran elsewhere, or read another
            // path. What it checks cannot be told.
            queue.push(config.filter(|config| config.is_file())?);
        }
    }
    let programs: FxHashSet<&PathBuf> = programs.iter().collect();
    let mut seen: FxHashSet<PathBuf> = FxHashSet::default();
    let mut found = Vec::new();
    while let Some(config) = queue.pop() {
        solid_kernel::work::tick();
        if !seen.insert(config.clone()) || !config.is_file() {
            // A reference that is no file builds nothing (`tsc` reports it); the runs
            // themselves were checked above.
            continue;
        }
        if !programs.contains(&config) {
            return None;
        }
        if let Some(&at) = known.get(&config) {
            queue.extend(reads[at].referenced.iter().cloned());
        }
        found.push(config);
    }
    found.sort();
    Some(found)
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
    /// Each of those packages' configs (in the order of `packages`), listed once.
    package_configs: Vec<Vec<PathBuf>>,
    /// Each package's index in `packages`.
    package_index: FxHashMap<PathBuf, usize>,
    /// The directories of those packages walked: a file created in one may be a config.
    package_listed: Vec<PathBuf>,
    /// Each `extends` package looked up: from where, its specifier, and what was found.
    lookups: Vec<(PathBuf, String, Vec<PathBuf>)>,
}

impl Reading {
    /// Reads `start`, then what their `extends` and `references` reach, breadth first
    /// (iterative: a chain of any depth costs no stack); `false` when they reach more than
    /// [`MAX_FOLLOWED`] files or a package with more configs.
    fn follow(&mut self, start: Vec<PathBuf>) -> bool {
        let mut complete = true;
        let budget = self.files.len() + start.len() + MAX_FOLLOWED;
        let mut next = start;
        let mut reached = false;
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
                let mut packages = Vec::new();
                for specifier in &scan.extends {
                    if is_path_specifier(specifier) {
                        let path = extended_path(&directory, specifier);
                        // `./base` while missing: TypeScript reads `base.json`, then `base` once
                        // it exists. Both are read (a missing one says nothing), so either's
                        // creation is heard.
                        let bare = lexical(&directory.join(&*slashes(specifier)));
                        if bare != path && std::fs::symlink_metadata(&bare).is_err() {
                            extended.push(bare);
                        }
                        extended.push(path);
                        continue;
                    }
                    // TypeScript resolves it to one of the package's files: all are read.
                    let found = package_directories(&directory, specifier);
                    // A package not installed (a fresh clone): TypeScript reads nothing from
                    // it now, but no host hears it arrive under `node_modules`, so the search
                    // is incomplete. Named by a JSON file nothing reaches and no config's name
                    // (`.eslintrc.json`'s `"airbnb"`), it is no config's.
                    if found.is_empty()
                        && (reached
                            || path
                                .file_name()
                                .is_some_and(|name| is_config_like(name.as_encoded_bytes())))
                    {
                        complete = false;
                    }
                    // Each package is listed and followed once; every config extending it keeps
                    // its edge (a second consumer of a shared base still reaches its chain).
                    for package in &found {
                        let at = match self.package_index.get(package) {
                            Some(&at) => at,
                            None => {
                                let mut configs = Vec::new();
                                complete &= package_configs(
                                    package,
                                    &mut configs,
                                    &mut self.package_listed,
                                );
                                next.extend(configs.iter().cloned());
                                let at = self.packages.len();
                                self.package_index.insert(package.clone(), at);
                                self.packages.push(package.clone());
                                self.package_configs.push(configs);
                                at
                            }
                        };
                        if !packages.contains(&at) {
                            packages.push(at);
                        }
                    }
                    self.lookups
                        .push((directory.clone(), specifier.clone(), found));
                }
                next.extend(extended.iter().cloned());
                let referenced: Vec<PathBuf> = scan
                    .references
                    .iter()
                    .chain(&scan.projects)
                    .map(|reference| referenced_path(&directory, reference))
                    .collect();
                next.extend(referenced.iter().cloned());
                self.known.insert(path.clone(), self.files.len());
                self.files.push(path);
                self.reads.push(Read {
                    scan,
                    reached,
                    extended,
                    packages,
                    referenced,
                });
            }
            reached = true;
        }
        complete
    }

    /// Whether some file read says `test`.
    fn any(&self, test: impl Fn(&Scan) -> bool) -> bool {
        self.reads.iter().any(|read| test(&read.scan))
    }
}

/// [`scan`] on a few threads: the host's load runs beside it on every core.
fn scan_all(paths: &[PathBuf]) -> Vec<Scan> {
    const THREADS: usize = 2;
    // One read of each config (on whichever thread: charged here, on the caller's).
    solid_kernel::work::add(paths.len());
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
    chains: &[Option<bool>],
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
                && chains[*at] == Some(true)
        })
        .map(|(_, path)| path)
        .collect();
    let loaded = crate::parallel_map(&candidates, |path| oxc.resolve_tsconfig(path).ok());
    let mut seen: FxHashSet<PathBuf> = FxHashSet::default();
    let mut configs: Vec<Arc<TsConfig>> = Vec::new();
    let mut queue: Vec<Arc<TsConfig>> = loaded.into_iter().flatten().collect();
    while let Some(config) = queue.pop() {
        solid_kernel::work::tick();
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
        solid_kernel::work::tick();
        let specifiers: Vec<&str> = match &config.extends {
            Some(ExtendsField::Single(specifier)) => vec![specifier.as_str()],
            Some(ExtendsField::Multiple(specifiers)) => {
                specifiers.iter().map(String::as_str).collect()
            }
            None => Vec::new(),
        };
        for specifier in specifiers {
            solid_kernel::work::tick();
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
        solid_kernel::work::tick();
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
        solid_kernel::work::tick();
        for base in bases {
            solid_kernel::work::tick();
            let programs = programs.index.entry(key(base)).or_default();
            if programs.last() != Some(&program) {
                programs.push(program);
            }
        }
    }
}

/// For every file read, whether some file of its `extends` chain sets `checkJs`: one pass over
/// the `extends` graph (an iterative depth-first walk, each file, package and edge once, so a
/// chain of any length costs what it holds, not its square). A package is a node of its own,
/// whose edges are its configs: a config extending it reaches all of them through one edge.
/// `None` for a file whose chain is deeper than [`MAX_DEPTH`] or runs into a cycle (TypeScript
/// reports one: TS18000), and so for every file extending one.
fn chains_check(
    known: &FxHashMap<PathBuf, usize>,
    reads: &[Read],
    package_configs: &[Vec<PathBuf>],
) -> Vec<Option<bool>> {
    const UNSEEN: u8 = 0;
    const OPEN: u8 = 1;
    const DONE: u8 = 2;
    let files = reads.len();
    let nodes = files + package_configs.len();
    // A node's edges: a file's relative bases then its packages; a package's configs.
    let edge_count = |node: usize| {
        if node < files {
            reads[node].extended.len() + reads[node].packages.len()
        } else {
            package_configs[node - files].len()
        }
    };
    let edge = |node: usize, at: usize| -> Option<usize> {
        if node < files {
            let read = &reads[node];
            match read.extended.get(at) {
                Some(path) => known.get(path).copied(),
                None => Some(files + read.packages[at - read.extended.len()]),
            }
        } else {
            known.get(&package_configs[node - files][at]).copied()
        }
    };
    let mut state = vec![UNSEEN; nodes];
    let mut cyclic = vec![false; nodes];
    // Per node: whether its chain sets `checkJs`, and the chain's depth.
    let mut found: Vec<Option<(bool, usize)>> = vec![None; nodes];
    for root in 0..nodes {
        solid_kernel::work::tick();
        if state[root] != UNSEEN {
            continue;
        }
        state[root] = OPEN;
        let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
        while let Some((node, at)) = stack.last().copied() {
            solid_kernel::work::tick();
            if at < edge_count(node) {
                stack.last_mut().expect("non-empty").1 += 1;
                if let Some(next) = edge(node, at) {
                    match state[next] {
                        UNSEEN => {
                            state[next] = OPEN;
                            stack.push((next, 0));
                        }
                        OPEN => cyclic[node] = true,
                        _ => {}
                    }
                }
                continue;
            }
            let package = node >= files;
            let mut checks = !package && reads[node].scan.checks;
            let mut depth = 0;
            let mut unknown = cyclic[node];
            for at in 0..edge_count(node) {
                solid_kernel::work::tick();
                if let Some(next) = edge(node, at) {
                    match found[next] {
                        // A package is no level of the chain: its config is.
                        Some((next_checks, next_depth)) => {
                            checks |= next_checks;
                            depth = depth.max(next_depth + usize::from(!package));
                        }
                        None => unknown = true,
                    }
                }
            }
            found[node] = (!unknown && depth <= MAX_DEPTH).then_some((checks, depth));
            state[node] = DONE;
            stack.pop();
        }
    }
    found.truncate(files);
    found
        .into_iter()
        .map(|chain| chain.map(|(checks, _)| checks))
        .collect()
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
            solid_kernel::work::tick();
            let Some(programs) = self.index.get(&key(ancestor)) else {
                continue;
            };
            for &program in programs {
                solid_kernel::work::tick();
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

    /// The cache directories the search skipped (normalized, with a trailing `/`).
    pub(crate) fn caches(&self) -> &[String] {
        &self.caches
    }

    /// The searched roots (normalized, with a trailing `/`).
    pub(crate) fn searched(&self) -> &[String] {
        &self.searched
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

    /// Whether a file event at `path` (normalized) can change the programs: one at a file they
    /// were read from that can change them ([`Programs::active`]), existing or not, in a package
    /// directory they read, at a marker ([`is_program_input`]), at a file [`discover`] would
    /// read that now says something ([`Scan::inert`]; a JSON file a build writes says nothing,
    /// so its writes are not heard), at a directory that holds something it would read, or at
    /// a removed directory that held what it read. Events inside a cache directory the search
    /// skipped (its tag aside) change nothing.
    ///
    /// With `look: false` (a file the graph loads), a source file's name (`*.ts`, `*.js`, …) is
    /// taken for a file, not looked at on disk: a host's event goes through
    /// `Resolver::reads_config` first, which looks.
    pub(crate) fn changed_by(&self, path: &str, look: bool) -> bool {
        if self.active.contains(path)
            || self
                .packages
                .iter()
                .any(|package| path.starts_with(package.as_str()))
        {
            return true;
        }
        if crate::in_node_modules(path)
            || !self
                .searched
                .iter()
                .any(|search| path.starts_with(search.as_str()))
        {
            return false;
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        if is_marker(name) {
            return true;
        }
        if self.in_cache(path) || (!look && is_source_name(name)) {
            return false;
        }
        let at = Path::new(path);
        match std::fs::symlink_metadata(at) {
            Ok(meta) if meta.is_symlink() => is_json_name(at.as_os_str()) || at.is_dir(),
            Ok(meta) if meta.is_dir() => directory_matters(at),
            Ok(_) => {
                let name = std::ffi::OsStr::new(name);
                is_json_name(name) && (is_config_like(name.as_encoded_bytes()) || !scan(at).inert())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // Removed: a directory that held what was read.
                let directory = format!("{path}/");
                self.active
                    .iter()
                    .chain(&self.caches)
                    .chain(&self.linked)
                    .any(|read| read.starts_with(&directory))
            }
            Err(_) => true,
        }
    }

    /// Whether what lies outside a live host's observed directories is as it was read (see
    /// [`Observed`]): each file read has the same modification time, each ancestor directory
    /// the same configs and markers (listed only when its times moved: [`DirectoryTimes`]),
    /// and each package lookup finds the same directories.
    ///
    /// Compared at most once per `window`: within it of the last comparison (or of the read),
    /// or while another thread compares, the answer is the last one's. None of these files
    /// sends the host an event, so an edit there is not ordered against the host's questions
    /// anyway; it is seen by the first question after the window. While the host asks, a
    /// keeper compares every half window off its thread ([`Programs::keep`]), so a question
    /// rarely compares on its own; a comparison the host began at its batch's start
    /// ([`Programs::begin_check`]) is waited for and answers instead, when it began within the
    /// window (else it is compared again: the batch that began it may have been skipped long
    /// ago). A zero `window` compares
    /// on every call, on the caller's thread.
    pub(crate) fn fresh(self: &Arc<Self>, window: Duration) -> bool {
        if self.stamps.is_empty() {
            return true;
        }
        if self.changed.load(Ordering::Acquire) {
            return false;
        }
        if !window.is_zero() {
            *lock(&self.asked) = Instant::now();
            if !self.keeping.swap(true, Ordering::AcqRel) {
                let programs = Arc::downgrade(self);
                let spawned = std::thread::Builder::new()
                    .name("solid-coverage-keeper".to_owned())
                    .spawn(move || Programs::keep(&programs, window));
                if spawned.is_err() {
                    self.keeping.store(false, Ordering::Release);
                }
            }
        }
        let mut checked = match self.checked.try_lock() {
            Ok(checked) => checked,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return true,
        };
        let begun = lock(&self.pending).take();
        let (started, fresh) = match begun {
            // A comparison that failed (panicked) proves nothing: read again. One begun longer
            // than the window ago (at a batch the host then skipped) is too old to answer
            // "unchanged" now (rev6-pr38 W1); a change it found stays found.
            Some((started, check)) => {
                let fresh = check.join().unwrap_or(false);
                if fresh && started.elapsed() >= window {
                    (Instant::now(), self.compare())
                } else {
                    (started, fresh)
                }
            }
            None if checked.elapsed() < window => return true,
            None => (Instant::now(), self.compare()),
        };
        if fresh {
            *checked = (*checked).max(started);
        } else {
            self.changed.store(true, Ordering::Release);
        }
        fresh
    }

    /// The keeper: while the host asks (until [`KEEP_IDLE`] after its last question) and the
    /// programs are kept, compares every half `window`, so [`Programs::fresh`] finds a
    /// comparison within the window and answers without one. A change it finds makes every
    /// later answer `false`.
    fn keep(programs: &Weak<Programs>, window: Duration) {
        loop {
            std::thread::sleep(window / 2);
            let Some(programs) = programs.upgrade() else {
                return;
            };
            if programs.changed.load(Ordering::Acquire)
                || lock(&programs.asked).elapsed() > KEEP_IDLE
            {
                programs.keeping.store(false, Ordering::Release);
                return;
            }
            let started = Instant::now();
            if programs.compare() {
                let mut checked = lock(&programs.checked);
                *checked = (*checked).max(started);
            } else {
                programs.changed.store(true, Ordering::Release);
                programs.keeping.store(false, Ordering::Release);
                return;
            }
        }
    }

    /// Starts [`Programs::fresh`]'s comparison on a thread of its own, at a host's batch's
    /// start (`--watch`'s first event of a batch): the next [`Programs::fresh`] waits for it and
    /// answers with it, the state of the batch's start, so the update pays only for what is
    /// left of it (a start older than the window is compared again there). Nothing within the
    /// window of the last comparison or with one under way.
    pub(crate) fn begin_check(self: &Arc<Self>, window: Duration) {
        if self.stamps.is_empty() || self.changed.load(Ordering::Acquire) {
            return;
        }
        let Ok(checked) = self.checked.try_lock() else {
            return;
        };
        let mut pending = lock(&self.pending);
        if pending.is_some() || checked.elapsed() < window {
            return;
        }
        let programs = Arc::clone(self);
        if let Ok(check) = std::thread::Builder::new()
            .name("solid-coverage-fresh".to_owned())
            .spawn(move || programs.compare())
        {
            *pending = Some((Instant::now(), check));
        }
    }

    /// [`Programs::fresh`]'s comparison of every stamp, now.
    fn compare(&self) -> bool {
        self.stamps.iter().all(|stamp| match stamp {
            Stamp::File(path, time) => modified(path) == *time,
            Stamp::Entries(directory, times, entries) => {
                let now = directory_times(directory);
                let mut kept = lock(times);
                if now.is_some() && *kept == now {
                    return true;
                }
                let same = ancestor_entries(directory) == *entries;
                if same {
                    *kept = now;
                }
                same
            }
            Stamp::Package(directory, specifier, found) => {
                package_directories(directory, specifier) == *found
            }
        })
    }
}

/// Whether `name` is a source file's (`*.js`, `*.jsx`, `*.mjs`, `*.cjs`, `*.ts`, `*.tsx`,
/// `*.mts`, `*.cts`, `*.tsrx`), whatever the case.
fn is_source_name(name: &str) -> bool {
    [
        ".js", ".jsx", ".mjs", ".cjs", ".ts", ".tsx", ".mts", ".cts", ".tsrx",
    ]
    .iter()
    .any(|extension| ends_with_ignoring_case(name.as_bytes(), extension.as_bytes()))
}

/// How many entries of a directory a file event names [`directory_matters`] reads before it
/// counts the directory as mattering.
const MAX_DIRECTORY_EVENT: usize = 2_000;

/// Whether the directory at `directory` (created, or moved in) holds what [`discover`] reads
/// and changes its answer: a config, a file that says something, a cache directory, a symbolic
/// link, or more entries than [`MAX_DIRECTORY_EVENT`]. A directory a build creates empty, or
/// fills with JSON that says nothing, does not.
fn directory_matters(directory: &Path) -> bool {
    let walk = ignore::WalkBuilder::new(directory)
        .standard_filters(false)
        .follow_links(false)
        .filter_entry(|entry| entry.file_name() != "node_modules" && entry.file_name() != ".git")
        .build();
    for (count, entry) in walk.enumerate() {
        let Ok(entry) = entry else {
            return true;
        };
        if count > MAX_DIRECTORY_EVENT {
            return true;
        }
        let Some(kind) = entry.file_type() else {
            return true;
        };
        let name = entry.file_name();
        if kind.is_symlink()
            || is_marker(&name.to_string_lossy())
            || (kind.is_file()
                && is_json_name(name)
                && (is_config_like(name.as_encoded_bytes()) || !scan(entry.path()).inert()))
        {
            return true;
        }
    }
    false
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

/// A specifier with its backslashes as slashes: TypeScript normalizes an `extends` or
/// `references` path so (`"..\\out\\base.json"`), on every platform.
fn slashes(specifier: &str) -> std::borrow::Cow<'_, str> {
    if specifier.contains('\\') {
        specifier.replace('\\', "/").into()
    } else {
        specifier.into()
    }
}

/// Whether an `extends` specifier names a path (TypeScript: rooted, or starting with `./` or
/// `../`), not a package.
fn is_path_specifier(specifier: &str) -> bool {
    let specifier = slashes(specifier);
    specifier.starts_with('.') || Path::new(&*specifier).is_absolute() || specifier.starts_with('/')
}

/// The directories (real paths) of the package an `extends` specifier names, as Node looks
/// for it: `node_modules/<name>` in `directory` or an ancestor, from `directory` as written and
/// from its real path (TypeScript resolves from the real path: in pnpm's layout, a package's
/// own dependencies lie beside its real directory under `.pnpm`). Both are read when they
/// differ.
pub(crate) fn package_directories(directory: &Path, specifier: &str) -> Vec<PathBuf> {
    let specifier = slashes(specifier);
    let mut segments = specifier.split('/');
    let Some(first) = segments.next() else {
        return Vec::new();
    };
    let name = if first.starts_with('@') {
        let Some(second) = segments.next() else {
            return Vec::new();
        };
        format!("{first}/{second}")
    } else {
        first.to_owned()
    };
    let find = |directory: &Path| {
        directory
            .ancestors()
            .map(|ancestor| ancestor.join("node_modules").join(&name))
            .find(|package| package.is_dir())
            .map(|package| std::fs::canonicalize(&package).unwrap_or(package))
    };
    let mut found: Vec<PathBuf> = find(directory).into_iter().collect();
    if let Ok(real) = std::fs::canonicalize(directory)
        && real != directory
        && let Some(package) = find(&real)
        && !found.contains(&package)
    {
        found.push(package);
    }
    found
}

/// The JSON files of the package at `package` (not its own `node_modules`), into `found`;
/// `false` when there are more than [`MAX_FOLLOWED`].
fn package_configs(package: &Path, found: &mut Vec<PathBuf>, listed: &mut Vec<PathBuf>) -> bool {
    let walk = ignore::WalkBuilder::new(package)
        .standard_filters(false)
        .follow_links(true)
        .filter_entry(|entry| entry.depth() == 0 || entry.file_name() != "node_modules")
        .build();
    for entry in walk.flatten() {
        if entry.file_type().is_some_and(|kind| kind.is_dir()) {
            listed.push(entry.path().to_owned());
            continue;
        }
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
    let path = lexical(&directory.join(&*slashes(reference)));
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
    let path = lexical(&directory.join(&*slashes(specifier)));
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

/// [`Programs::listed`]'s check of the configs read: every program config lies under the
/// searched roots, and every directory a file read names in a path option ([`Reach`]) lies
/// there or under `node_modules` (what a program reads there is keyed apart, by its state on
/// disk: `solid_project::types`, *Outside inputs*), outside the cache directories the walk
/// skipped.
///
/// A `paths` target is relative to a `baseUrl` of its chain, or to its file's directory, which
/// one TypeScript takes depending on the configs extending it: it is checked against all of
/// them at once, in one pass. Each of those bases must be seen; a target climbing `k`
/// directories (`../../x`) stays in the search when every base lies at least `k` below its
/// searched root; and it reaches no cache directory when no cache's path ends with a prefix of
/// what it names after climbing (a base is never in a cache, so neither is its ancestor).
fn configs_listed(
    searched: &[PathBuf],
    files: &[PathBuf],
    reads: &[Read],
    program_configs: &[PathBuf],
    caches: &[PathBuf],
) -> bool {
    let seen = |directory: &Path| {
        crate::in_node_modules(&directory.to_string_lossy())
            || (under(directory, searched) && !under(directory, caches))
    };
    if !program_configs.iter().all(|config| under(config, searched)) {
        return false;
    }
    // The bases `paths` targets may be relative to, and the relative targets: how many
    // directories each climbs, and what it names after that.
    let mut bases: Vec<&Path> = Vec::new();
    let mut targets: Vec<(usize, Vec<std::ffi::OsString>)> = Vec::new();
    for (path, read) in files.iter().zip(reads) {
        solid_kernel::work::tick();
        let reach = &read.scan.reach;
        if reach.unknown || !reach.directories.iter().all(|directory| seen(directory)) {
            return false;
        }
        bases.extend(reach.base_url.as_deref());
        if reach.mapped.is_empty() {
            continue;
        }
        let directory = path.parent().unwrap_or(Path::new("/"));
        bases.push(directory);
        for target in &reach.mapped {
            solid_kernel::work::tick();
            let target = fixed_prefix(Path::new(&*slashes(target)));
            if target.has_root() {
                if !seen(&lexical(&target)) {
                    return false;
                }
                continue;
            }
            let mut climbs = 0;
            let mut names: Vec<std::ffi::OsString> = Vec::new();
            for component in target.components() {
                match component {
                    Component::ParentDir if names.pop().is_none() => climbs += 1,
                    Component::Normal(name) => names.push(name.to_owned()),
                    _ => {}
                }
            }
            targets.push((climbs, names));
        }
    }
    if targets.is_empty() {
        return true;
    }
    targets.sort_unstable();
    targets.dedup();
    let climbs = targets.iter().map(|(climbs, _)| *climbs).max().unwrap_or(0);
    let deep_enough = |base: &Path| {
        solid_kernel::work::tick();
        seen(base)
            && searched.iter().any(|root| {
                js_config::path_starts_with(base, root)
                    && base.components().count() >= root.components().count() + climbs
            })
    };
    if !bases.iter().all(|base| deep_enough(base)) {
        return false;
    }
    // A cache `…/c1/c2` is reached when a target names `c1/c2/…` (or `c2/…`) after climbing.
    !caches.iter().any(|cache| {
        let cache: Vec<Component<'_>> = cache.components().collect();
        targets.iter().any(|(_, names)| {
            solid_kernel::work::tick();
            (1..=names.len().min(cache.len())).any(|length| {
                cache[cache.len() - length..]
                    .iter()
                    .zip(&names[..length])
                    .all(|(component, name)| component.as_os_str() == name.as_os_str())
            })
        })
    })
}

/// The files the `extends` chains of `configs` reach (of the paths given, those named as
/// configs, [`is_config_name`]: the `tsconfig*.json`/`jsconfig*.json` a host walked), beyond
/// `configs` themselves: the configs TypeScript merges into a program's
/// options, whatever their name (`"extends": "./base.json"`). The type layer's answers depend on
/// their content (`strict: false` over a strict base is TypeScript's merge, so an edit to the
/// base changes them), so a host hashes them into the environment (`solid_types::environment`)
/// and hears their edits. Read as [`discover`] follows them: a path specifier both as written
/// and with `.json` added; a package's specifier by every JSON file of the package, for a
/// package whose real directory is outside `node_modules` (a workspace package). An installed
/// one is not read here: the lockfile in the environment stands for its installs, the
/// membership key's universe reads it, but a hand edit of it is not seen by the other answers
/// (#164). Walked iteratively, up to [`MAX_FOLLOWED`] files; sorted.
pub fn extended_configs(configs: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen: FxHashSet<PathBuf> = configs.iter().cloned().collect();
    let mut found: Vec<PathBuf> = Vec::new();
    let mut next: Vec<PathBuf> = configs
        .iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_config_name)
        })
        .cloned()
        .collect();
    while let Some(config) = next.pop() {
        let directory = config.parent().unwrap_or(Path::new("/")).to_owned();
        let mut reached: Vec<PathBuf> = Vec::new();
        for specifier in scan(&config).extends {
            if is_path_specifier(&specifier) {
                let bare = lexical(&directory.join(&*slashes(&specifier)));
                reached.push(extended_path(&directory, &specifier));
                reached.push(bare);
                continue;
            }
            for package in package_directories(&directory, &specifier) {
                if crate::in_node_modules(&solid_project::normalize_path(
                    &package.to_string_lossy(),
                )) {
                    continue;
                }
                let mut listed = Vec::new();
                package_configs(&package, &mut reached, &mut listed);
            }
        }
        for path in reached {
            if found.len() >= MAX_FOLLOWED {
                break;
            }
            if path.is_file() && seen.insert(path.clone()) {
                found.push(path.clone());
                next.push(path);
            }
        }
    }
    found.sort_unstable();
    found
}

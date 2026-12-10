//! What the project's own files at `projectRoot` say beyond the compile, read as the command
//! line and the language server read them (`solid_project::config::Config::with_root_facts`,
//! the one reader): whether the pages' browser checks spelling (a VS Code extension's
//! manifest), the packages another JSX runtime owns, and the program scan (the pages, the
//! marks the program may write around a mount point, whether the builds render the same tree). Read once per root and kept until
//! [`invalidate_project_facts`].
//!
//! Without a `projectRoot` none is read and each fact is unknown, as in a host without a root:
//! a rule whose report one of them could silence is silent (never the working directory: it
//! need not be the project's).

use std::sync::{Arc, Mutex};

use napi_derive::napi;
use rustc_hash::FxHashMap;
use solid_compile::host::{Known, RenderConfig};
use solid_compile::program::ProgramScan;

/// One root's facts.
pub(crate) struct RootFacts {
    /// `Known(false)` where the manifests at and above the root make the project a VS Code
    /// extension; else unknown (never attested `true`).
    pub spell_checker: Known<bool>,
    /// The packages under and above the root, sorted, with whether another JSX runtime owns
    /// each (`solid_project::installs::jsx_packages`).
    pub jsx_packages: Vec<(String, bool)>,
    /// What the program under the root says beyond each module
    /// (`solid_project::installs::program_scan`).
    pub program: Arc<ProgramScan>,
}

impl RootFacts {
    fn read(root: &str) -> Self {
        let mut config = solid_project::config::Config::default();
        config.with_root_facts(std::path::Path::new(root));
        Self {
            spell_checker: config.render.0.spell_checker,
            jsx_packages: config.jsx_packages,
            program: Arc::new(config.program.unwrap_or_else(|| ProgramScan::unknown(root))),
        }
    }

    /// Whether another JSX runtime compiles the module at `filename` (`Checks::jsx_elsewhere`
    /// over the same packages); `false` without a filename (no package is known to hold it).
    pub fn jsx_elsewhere(&self, filename: Option<&str>) -> bool {
        filename.is_some_and(|filename| {
            solid_project::jsx_elsewhere(&self.jsx_packages, &absolute(filename))
        })
    }

    /// `render` with the root's spell-checker fact over it: the manifests' `false` wins over
    /// what the host says, as the command line's `with_spell_checker` does over its
    /// configuration's `render.spellChecker`.
    pub fn apply(&self, render: &mut RenderConfig) {
        if self.spell_checker == Known::Known(false) {
            render.spell_checker = Known::Known(false);
        }
    }
}

static ROOTS: Mutex<Option<FxHashMap<String, Arc<RootFacts>>>> = Mutex::new(None);

/// Bumped by every invalidation ([`invalidate_project_facts`], [`project_file_changed`]): a
/// read that ran across one may have read the files before the event, and is not kept (review
/// 6 N2).
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The reads running outside the lock ([`of`]): a file event while one runs moves what it
/// returns ([`project_file_changed`] says so).
static READING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn roots() -> std::sync::MutexGuard<'static, Option<FxHashMap<String, Arc<RootFacts>>>> {
    ROOTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `path` against the binding's working directory (what its reads resolve a relative path
/// against), normalized as the store normalizes paths: the root and a module's filename in one
/// frame, so a package directory under the root is a prefix of the modules it holds.
pub(crate) fn absolute(path: &str) -> String {
    let absolute = std::path::absolute(path);
    let path = absolute
        .as_ref()
        .ok()
        .and_then(|absolute| absolute.to_str())
        .unwrap_or(path);
    solid_project::normalize_path(path)
}

/// The facts of the project at `root` ([`absolute`]), read on the first call for it. The read
/// runs outside the lock: two first calls may both read, and one result is kept; a read an
/// invalidation ran across is returned but not kept (review 6 N2).
pub(crate) fn of(root: &str) -> Arc<RootFacts> {
    use std::sync::atomic::Ordering;
    let root = absolute(root);
    let generation = {
        let mut guard = roots();
        if let Some(facts) = guard.get_or_insert_default().get(&root) {
            return facts.clone();
        }
        READING.fetch_add(1, Ordering::SeqCst);
        GENERATION.load(Ordering::SeqCst)
    };
    let facts = Arc::new(RootFacts::read(&root));
    let mut guard = roots();
    READING.fetch_sub(1, Ordering::SeqCst);
    // A read an invalidation ran across may have read the files before the event: its
    // program scan is not this request's either (review 7 note), so nothing of it is known.
    if GENERATION.load(Ordering::SeqCst) != generation {
        return Arc::new(RootFacts {
            spell_checker: Known::Unknown,
            jsx_packages: facts.jsx_packages.clone(),
            program: Arc::new(ProgramScan::unknown(&root)),
        });
    }
    guard
        .get_or_insert_default()
        .entry(root)
        .or_insert(facts)
        .clone()
}

/// Drops every root's facts read for `projectRoot`: the next compile with one reads the
/// project's manifests, pages and modules again (a dev server calls it when a `package.json`,
/// a page or a module is added, changed or removed).
#[napi(js_name = "invalidateProjectFacts")]
pub fn invalidate_project_facts() {
    let mut guard = roots();
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    *guard = None;
}

/// A file event at `file` (`createdOrRemoved`: created, removed or renamed to or from): drops
/// the facts of each root read whose program scan it may move
/// (`solid_project::installs::program_moved`: a page, a module created or removed, one whose
/// scan flags or imports' landing moved, or a path created or removed where an import may
/// now land) or whose manifests it is (a `package.json` at or above the root, or under it
/// outside `node_modules`).
/// Whether any was dropped. A dev server calls it on every file event; an edit that moves
/// nothing keeps the facts read.
#[napi(js_name = "projectFileChanged")]
pub fn project_file_changed(file: String, created_or_removed: Option<bool>) -> bool {
    let file = absolute(&file);
    let path = std::path::Path::new(&file);
    let created_or_removed = created_or_removed.unwrap_or(false);
    let mut guard = roots();
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    // A read running now may have read the file before this event: what it returns moves.
    let reading = READING.load(std::sync::atomic::Ordering::SeqCst) > 0;
    let Some(map) = guard.as_mut() else {
        return reading;
    };
    let before = map.len();
    map.retain(|root, facts| {
        let root = std::path::Path::new(root);
        // A manifest at or above the root, or one under it the package scan reads
        // (`solid_project::installs::jsx_packages`: not in `node_modules` or `.git`; review 5
        // FN6).
        let manifest = path.file_name() == Some(std::ffi::OsStr::new("package.json"))
            && path.parent().is_some_and(|parent| {
                root.starts_with(parent)
                    || parent.strip_prefix(root).is_ok_and(|rest| {
                        !rest.components().any(|part| {
                            part.as_os_str() == "node_modules" || part.as_os_str() == ".git"
                        })
                    })
            });
        !(manifest
            || solid_project::installs::program_moved(
                Some(&facts.program),
                root,
                path,
                created_or_removed,
            ))
    });
    map.len() != before || reading
}

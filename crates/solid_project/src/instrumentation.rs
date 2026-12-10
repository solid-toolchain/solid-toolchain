//! Whether any module of the program may install one of Solid 2.0.4's runtime hooks: the
//! project host's proof of `solid_semantic::host::RenderConfig::uninstrumented` (lane B,
//! part 5). Read as written, nothing run.
//!
//! # The program
//!
//! What runs in a page of the app under the development server of the root's Vite config
//! ([`crate::builds::page::page`]: the config read for what it may add to the page alone, not
//! for how Solid compiles; a key, a plugin or a condition it cannot read is noted as assumed
//! ordinary, and nothing more is read). Its modules are:
//!
//! - **what `@solidjs/vite-plugin` 3.0.x injects into the development server** (read in 3.0.1's
//!   `dist/esm/index.mjs`), each a known module whose hooks are facts of its source, pinned by
//!   twins that load it for real (`crates/solid_equiv/tests/instrumentation.rs`):
//!   - the performance tracks (`@solidjs/web/performance-tracks`), on unless the installed
//!     `@solidjs/web` does not export them (the plugin's own `detectPerformanceTracksSubpath`).
//!     In `@solidjs/web` 2.0.4 `enablePerformanceTracks` subscribes `OBSERVE.records` (whose
//!     listeners Solid calls in a `try`, `recordsChannel().emit`) and `OBSERVE.diagnostics`
//!     with a painter that guards each `performance.mark`/`measure` in a `try`, and enables
//!     `solid-js/attribution` (`log: false, checks: false`), whose hooks run after the
//!     owned-scope guard and never on a read: it breaks no premise ([`KNOWN_INJECTIONS`]);
//!   - the diagnostics bridge (`@solidjs/diagnostics/browser`), on where the config's
//!     `diagnostics` is `true` or the nearest `package.json` declares `@solidjs/diagnostics`
//!     (`detectDiagnosticsPackage`), off for `diagnostics: false`. In 2.0.0
//!     `installDiagnosticsBridge` sets a global; a session (`begin`, its options sent by an
//!     agent over the server's socket: data) pushes each diagnostic to an array and enables the
//!     attribution engine with the options sent (`log`, `checks`, `stacks` all on included):
//!     it breaks no premise;
//!   - the refresh runtime (`solid-js/refresh`), which installs nothing while the program runs as
//!     written (its `resetErrorHalt` runs only when a hot update patches a component, a program
//!     other than the one written).
//!
//!   An injection is read only at the release read ([`KNOWN_INJECTIONS`]: `@solidjs/web`,
//!   `solid-js` and `@solidjs/signals` 2.0.4, `@solidjs/diagnostics` 2.0.0); another release is
//!   assumed to inject no hook either (noted);
//! - **every HTML page** under the root (`.gitignore` respected, `node_modules` skipped: what
//!   the development server serves as a page): its inline scripts, read as modules, and every
//!   script it loads by `src` (from the root for `/x`, then the public directory's `public/x`);
//!   an import map, a remote script (`https:`, `//`) or a script the host cannot find is not
//!   followed;
//! - **every code file the walk found** (`.js`, `.jsx`, `.ts`, `.tsx`, `.tsrx`), test modules
//!   and a test runner's setup files included (a runner's program loads a project module with
//!   them: review 8 of lane B, B4, a Vitest `setupFiles` entry under `test/` installing a
//!   bridge; review 9, 6: they refute the premises only for the modules the page's own program
//!   does not load, [`PageFact`]), but a tool's config (`*.config.*`: Node runs it at build
//!   time), still read where
//!   a module of the program loads it; and every module any of them loads, by any
//!   spelling the resolver follows (a relative path, a `tsconfig` path, a package's `exports`,
//!   a workspace link, a `.mjs` or a gitignored file the walk skipped), transitively: through
//!   re-exports (`export *`, `export { x } from`), ES module cycles (each module is read once,
//!   wherever the cycle enters), `import()` and `require()` of a literal, `import x =
//!   require()`, into every installed package's modules.
//!
//! Solid's own runtime entries (`solid-js`, `@solidjs/web`, `@solidjs/signals`:
//! `solid_semantic::instrumentation::solid_module`) are the runtime, not read; a load of one of
//! their subpaths is a route by itself (`solid_semantic::instrumentation::subpath`).
//!
//! # The proof
//!
//! Per premise (`solid_semantic::instrumentation::Premise`): `Known(false)` (refuted) where a
//! module of the program reaches a hook that breaks it (`solid_semantic::instrumentation::routes`:
//! a Solid export not known inert, a subpath, a whole re-export, a namespace used dynamically,
//! a load of a Solid module named by a literal), each such route a reason for the premises its
//! hook breaks (`solid_semantic::instrumentation::reached`: `setReadWatch` the read premise
//! alone, a records or owner-path use of `OBSERVE` none). Every load is resolved; an import to a
//! stylesheet, JSON or another asset loads no code ([`ASSETS`]). A load is resolved as the
//! page's `resolve.alias` rewrites it ([`crate::builds::page::Page::alias`]), and an import of
//! Solid's runtime must resolve into an installed package (a `tsconfig` path or an alias to the
//! project's own `solid-js` is another runtime, read as the project's code).
//!
//! Otherwise `Known(true)`: the premise holds. What the host could not read is assumed
//! ordinary and listed as such ([`Program::reasons`]: "assumed ordinary: …"): the page or the
//! Vite config not read, an injection at a release not read, a module unreadable or unparsable
//! (a minified bundle the parser refuses included), a load unresolved or of no literal, a
//! package not installed or with no source (declarations alone), a module under a loader the
//! host does not read (`.vue`, `.svelte`, `.mdx`, a query on a module, a virtual id, a URL), a
//! `.tsrx` module, a remote script.
//!
//! # The ruling of 2026-12-10
//!
//! The owner's ruling: an ordinary project installs no hook it does not import by name, and an
//! ordinary package installs none (no package of the ecosystem calls `setWriteHook`,
//! `setReadWatch` or `enableExternalSource` at import; one that did would be imported, and its
//! modules read, where it is installed). So a premise is refuted only by a hook statically
//! reachable from the program; what is not read is no evidence of one, and an unread
//! `node_modules` is not an unknown. Code that installs a hook by building its specifier or
//! `Solid$$` from strings, through `eval`, `Function` or a host function that evaluates strings
//! (`setTimeout("…")`), or by editing Solid's internals, is not ordinary JavaScript and is not
//! modelled: a report it alone would make wrong is not a false positive. A worker or an iframe
//! is another realm, with Solid's copy of its own: what it installs is not this page's.
//!
//! # Cost and invalidation
//!
//! Each module's reading is kept by its path and text (in the host's [`Store`] across runs and
//! in a [`Memo`] across a watch's batches), so a warm run reads only the closure's packages
//! from the disk. The command line computes the fact again on every batch of its watch (a
//! module, a `package.json`, a lockfile or `node_modules` changed), and checks every file
//! again when it moves.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::host::{Known, Uninstrumented};
use solid_semantic::instrumentation::{Premise, Premises, Routes};

use crate::builds::page::{self, Page};
use xxhash_rust::xxh3::Xxh3;

use crate::cache::{BUILD_ID, Digest, FORMAT, Store};
use crate::config::Config;
use crate::resolve::{Lookup, Resolution, Resolver, normalize_path};
use crate::{Contents, FileId};

/// What [`program`] proved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// Per premise, `Known(false)` where a reached hook refutes it, else `Known(true)` (see the
    /// module documentation).
    pub uninstrumented: Uninstrumented,
    /// Why a premise is refuted, and what was assumed ordinary, sorted (the first
    /// [`MAX_REASONS`], then how many more).
    pub reasons: Vec<String>,
    /// The modules read.
    pub modules: usize,
    /// The page's own program, where it reaches fewer hooks than the whole project: see
    /// [`PageFact`] (review 9 of lane B, 6).
    pub page: Option<PageFact>,
}

/// The fact of the page's own program (review 9 of lane B, 6): what the HTML pages' scripts
/// load, transitively, where the page and its Vite config are read whole
/// ([`crate::builds::page::page`]: one app, its plugins known; no script the reader does not
/// follow, no proxy over the modules). A module of the project the page does not load (a test,
/// a Vitest setup file, a component only a test imports, a tool's script) may be another
/// program's, whose hooks do not run in the page: the page's modules are checked under this
/// fact, every other one under the whole project's ([`Program::uninstrumented`]). A Vitest-only
/// setup file installing a hook thus refutes a premise for the tests' modules, never for the
/// page's entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageFact {
    /// Per premise, over the page's program.
    pub uninstrumented: Uninstrumented,
    /// The project files the page's program loads, sorted.
    pub paths: Vec<String>,
    /// The modules read in the page's program.
    pub modules: usize,
}

impl Program {
    /// Whether every premise is proven.
    pub fn proven(&self) -> bool {
        self.uninstrumented == Uninstrumented::PROVEN
    }

    /// `checks` with this fact stamped in: the whole project's everywhere
    /// ([`crate::Checks::with_uninstrumented`]), the page's for the files its program loads
    /// ([`crate::Checks::with_page`]).
    pub fn stamp(&self, checks: crate::Checks) -> crate::Checks {
        let checks = checks.with_uninstrumented(self.uninstrumented.clone());
        match &self.page {
            Some(page) => checks.with_page(page.uninstrumented.clone(), page.paths.clone()),
            None => checks.with_page(self.uninstrumented.clone(), Vec::new()),
        }
    }
}

/// The injected packages read, each at the one release whose source and twins prove it breaks
/// no premise (see the module documentation).
pub const KNOWN_INJECTIONS: &[(&str, &str)] = &[
    ("@solidjs/web", "2.0.4"),
    ("solid-js", "2.0.4"),
    ("@solidjs/signals", "2.0.4"),
    ("@solidjs/diagnostics", "2.0.0"),
];

/// What each injected package of [`KNOWN_INJECTIONS`] loads of the others (read in its release's
/// `dist`): `@solidjs/web`'s performance tracks import `solid-js`, `solid-js` imports
/// `@solidjs/signals`, the diagnostics bridge both. Each is resolved from the real directory of
/// the package that loads it (under pnpm, `@solidjs/signals` is installed beside `solid-js`, not
/// at the root).
const INJECTED_IMPORTS: &[(&str, &str)] = &[
    ("@solidjs/web", "solid-js"),
    ("solid-js", "@solidjs/signals"),
    ("@solidjs/diagnostics", "solid-js"),
    ("@solidjs/diagnostics", "@solidjs/signals"),
];

/// One premise's fact (re-exported for hosts that name no `solid_semantic`).
pub type Fact = Known<bool>;

/// A premise's fact when proven.
pub const PROVEN_FACT: Fact = Known::Known(true);

/// A premise's fact when a module reaches a hook that breaks it.
pub const REFUTED_FACT: Fact = Known::Known(false);

/// A reason, and the premises it refutes (none: a note of what was assumed ordinary).
type Reason = (Premises, String);

/// The reasons [`Program::reasons`] lists before it counts the rest.
pub const MAX_REASONS: usize = 40;

/// Extensions of files a module may import that load no code under the read build (Vite
/// serves them as a URL, a string, CSS or JSON).
pub const ASSETS: &[&str] = &[
    "css", "scss", "sass", "less", "styl", "stylus", "pcss", "postcss", "sss", "json", "svg",
    "png", "jpg", "jpeg", "gif", "webp", "avif", "ico", "bmp", "apng", "tif", "tiff", "woff",
    "woff2", "ttf", "otf", "eot", "mp3", "mp4", "webm", "ogg", "wav", "flac", "aac", "m4a", "txt",
    "pdf",
];

/// The readings of modules kept across calls (a watch's batches), by path and text.
#[derive(Default)]
pub struct Memo {
    readings: Mutex<FxHashMap<u128, Arc<Reading>>>,
}

impl Memo {
    pub fn new() -> Self {
        Self::default()
    }
}

/// One module read: its routes, or why it could not be.
#[derive(Debug, PartialEq, Eq)]
enum Reading {
    Routes(Routes),
    Unreadable(String),
}

/// The host's proof (see the module documentation) for the project at `root` under `config`,
/// whose walk found `files`. `resolver` resolves as the project's graph does; `reader` reads a
/// file the walk did not ([`Contents::Unread`]: from the `store`'s entry first).
pub fn program<R: Resolver>(
    root: &Path,
    config: &Config,
    files: &[(String, Contents)],
    resolver: &R,
    store: Option<&dyn Store>,
    memo: &Memo,
) -> Program {
    let _ = config;
    let root_name = normalize_path(&root.to_string_lossy());
    let mut reasons: Vec<Reason> = Vec::new();
    let page = match page::page(root) {
        Ok(page) => page,
        Err(why) => {
            reasons.extend(why.into_iter().map(|why| (Premises::NONE, why)));
            Page::default()
        }
    };
    // The page's program is known whole only from a page read (not from an injection assumed
    // ordinary, which the whole fact assumes too); a proxy over its modules, a script not
    // followed, or a load no literal names clears it below.
    let mut page_known = reasons.is_empty();
    if reasons.is_empty() {
        injections(root, &page, &mut reasons);
    }
    let walked: FxHashMap<String, FileId> = files
        .iter()
        .enumerate()
        .map(|(index, (path, _))| (path.clone(), FileId(index as u32)))
        .collect();
    let given: FxHashMap<&str, &Contents> = files
        .iter()
        .map(|(path, contents)| (path.as_str(), contents))
        .collect();
    let mut seen: FxHashSet<String> = FxHashSet::default();
    // Review 9 of lane B, 6: the page's program first (its scripts, where the page is read
    // whole), then every other module of the walk.
    let mut wave: Vec<Module> = Vec::new();
    let mut rest: Vec<Module> = Vec::new();
    for (path, _) in files {
        if !tooling(path) {
            rest.push(Module::File(path.clone()));
        }
    }
    if page.tsconfig_paths {
        for why in tsconfig_paths(root) {
            reasons.push((Premises::NONE, why));
        }
    }
    for proxied in &page.proxies {
        let hijacks = ["/@id/", "/@fs/", "/@vite/", "/node_modules/", "/src/"]
            .iter()
            .any(|url| url.starts_with(proxied.as_str()))
            || files.iter().any(|(path, _)| {
                path.strip_prefix(root_name.as_str())
                    .is_some_and(|url| url.starts_with(proxied.as_str()))
            });
        if hijacks {
            page_known = false;
            reasons.push((
                Premises::NONE,
                format!("`server.proxy` serves `{proxied}`, under which the page loads modules"),
            ));
        }
    }
    for (html, scripts) in pages(root) {
        let page_name = html;
        for script in scripts {
            match script {
                Script::Inline { code, module } => wave.push(Module::Inline {
                    page: page_name.clone(),
                    code,
                    module,
                }),
                Script::Src(path) => {
                    if seen.insert(path.clone()) {
                        wave.push(Module::File(path));
                    }
                }
                Script::Unfollowed(why) => {
                    page_known = false;
                    reasons.push((
                        Premises::NONE,
                        format!("{}: {why}", shown(&root_name, &page_name)),
                    ));
                }
            }
        }
    }
    let context = Waves {
        root_name: &root_name,
        walked: &walked,
        given: &given,
        page: &page,
        resolver,
        store,
        memo,
    };
    page_known &= !wave.is_empty();
    let (found, page_modules, page_paths) = context.read(wave, &mut seen);
    // Its closure is known whole only where none of its modules loads a module no literal
    // names (a glob, a computed `import()` may load one the walk found elsewhere).
    page_known &= !found.iter().any(|(_, why)| why.ends_with(COMPUTED_NOTE));
    // The page's fact counts what was found before its program (an injection's hook) too.
    let page_reasons: Vec<Reason> = reasons.iter().chain(&found).cloned().collect();
    reasons.extend(found);
    // Every other module of the walk: what the page's program did not read.
    rest.retain(|module| matches!(module, Module::File(path) if seen.insert(path.clone())));
    let (found, rest_modules, _) = context.read(rest, &mut seen);
    reasons.extend(found);
    let modules = page_modules + rest_modules;
    // Only a hook a module reaches refutes a premise; what the host could not read is assumed
    // ordinary (the owner's ruling of 2026-12-10: see the module documentation).
    let fact = |reasons: &[&[Reason]]| {
        let proven = |premise: Premise| {
            Known::Known(
                !reasons
                    .iter()
                    .flat_map(|reasons| reasons.iter())
                    .any(|(premises, _)| premises.breaks(premise)),
            )
        };
        Uninstrumented {
            write: proven(Premise::Write),
            warn: proven(Premise::Warn),
            read: proven(Premise::Read),
        }
    };
    let uninstrumented = fact(&[&reasons]);
    // The page's own fact: its notes (what the page read assumed) and its program's routes.
    let page_fact = fact(&[&page_reasons]);
    let page = (page_known && page_fact != uninstrumented).then(|| {
        let mut paths = page_paths;
        paths.sort();
        paths.dedup();
        PageFact {
            uninstrumented: page_fact,
            paths,
            modules: page_modules,
        }
    });
    Program {
        uninstrumented,
        reasons: finish(reasons),
        modules,
        page,
    }
}

/// What [`Waves::read`] reads modules with.
struct Waves<'w, R> {
    root_name: &'w str,
    walked: &'w FxHashMap<String, FileId>,
    given: &'w FxHashMap<&'w str, &'w Contents>,
    page: &'w Page,
    resolver: &'w R,
    store: Option<&'w dyn Store>,
    memo: &'w Memo,
}

impl<R: Resolver> Waves<'_, R> {
    /// Reads `wave` and every module it loads, transitively, none in `seen` (each added): the
    /// reasons found, the modules read, and the files read.
    fn read(
        &self,
        mut wave: Vec<Module>,
        seen: &mut FxHashSet<String>,
    ) -> (Vec<Reason>, usize, Vec<String>) {
        let Waves {
            root_name,
            walked,
            given,
            page,
            resolver,
            store,
            memo,
        } = *self;
        let root_name = root_name.to_owned();
        let mut reasons: Vec<Reason> = Vec::new();
        let mut files: Vec<String> = Vec::new();
        let threads = std::thread::available_parallelism()
            .map_or(1, |threads| threads.get())
            .min(8);
        let mut modules = 0;
        while !wave.is_empty() {
            modules += wave.len();
            files.extend(wave.iter().filter_map(|module| match module {
                Module::File(path) => Some(path.clone()),
                Module::Inline { .. } => None,
            }));
            let chunk = wave.len().div_ceil(threads);
            let results: Vec<(Vec<Reason>, Vec<String>)> = std::thread::scope(|scope| {
                let handles: Vec<_> = wave
                    .chunks(chunk.max(1))
                    .map(|chunk| {
                        let (walked, given, page) = (&walked, &given, &page);
                        scope.spawn(move || {
                            let lookup = Lookup::new(walked);
                            let mut reasons = Vec::new();
                            let mut next = Vec::new();
                            for module in chunk {
                                visit(
                                    module,
                                    given,
                                    page,
                                    resolver,
                                    &lookup,
                                    store,
                                    memo,
                                    &mut reasons,
                                    &mut next,
                                );
                            }
                            (reasons, next)
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|handle| {
                        handle.join().unwrap_or_else(|_| {
                            (
                                vec![(Premises::NONE, "a module's reading panicked".to_owned())],
                                Vec::new(),
                            )
                        })
                    })
                    .collect()
            });
            wave = Vec::new();
            for (found, next) in results {
                reasons.extend(
                    found
                        .into_iter()
                        .map(|(premises, why)| (premises, relative(&root_name, &why))),
                );
                for path in next {
                    if seen.insert(path.clone()) {
                        wave.push(Module::File(path));
                    }
                }
            }
        }
        (reasons, modules, files)
    }
}

/// The note of a load no literal names (`solid_semantic::instrumentation::COMPUTED_LOAD`): the
/// program may load a module the host does not read, so no program's closure is known whole
/// ([`PageFact`]).
const COMPUTED_NOTE: &str = "loads a module no literal names (`import()` of a computed name, `import.meta.glob`, `require`)";

/// A module to read: a file, or a page's inline script.
enum Module {
    File(String),
    Inline {
        page: String,
        code: String,
        module: bool,
    },
}

/// Reads `module`, pushing the hooks it reaches and what it assumes to `reasons` and the files it loads to `next`.
#[allow(clippy::too_many_arguments)]
fn visit<R: Resolver>(
    module: &Module,
    given: &FxHashMap<&str, &Contents>,
    page: &Page,
    resolver: &R,
    lookup: &Lookup<'_>,
    store: Option<&dyn Store>,
    memo: &Memo,
    reasons: &mut Vec<Reason>,
    next: &mut Vec<String>,
) {
    let mut push = |premises: Premises, why: String| reasons.push((premises, why));
    let (path, reading) = match module {
        Module::File(path) => (
            path.as_str(),
            read(path, given.get(path.as_str()).copied(), store, memo),
        ),
        Module::Inline { page, code, module } => {
            let name = if *module { "inline.mjs" } else { "inline.cjs" };
            (page.as_str(), Arc::new(parse(name, code)))
        }
    };
    let routes = match &*reading {
        Reading::Routes(routes) => routes,
        Reading::Unreadable(why) => {
            push(Premises::NONE, format!("{path}: {why}"));
            return;
        }
    };
    if !routes.hook.is_empty() {
        push(routes.hook, format!("{path}: may reach a Solid hook"));
    }
    for written in &routes.loads {
        if written == solid_semantic::instrumentation::COMPUTED_LOAD {
            push(Premises::NONE, format!("{path}: {COMPUTED_NOTE}"));
            continue;
        }
        let aliased = page.alias(written);
        if aliased.is_some()
            && (solid_semantic::instrumentation::solid_module(written)
                || solid_semantic::instrumentation::subpath(written))
        {
            push(
                Premises::NONE,
                format!(
                    "{path}: imports `{written}`, which `resolve.alias` rewrites (another runtime)"
                ),
            );
            continue;
        }
        let specifier = aliased.as_deref().unwrap_or(written);
        if solid_semantic::instrumentation::solid_module(specifier)
            || solid_semantic::instrumentation::subpath(specifier)
        {
            if aliased.is_some() {
                // A specifier the alias makes Solid's: read as written, the reading did not
                // count it.
                push(
                    Premises::NONE,
                    format!(
                        "{path}: imports `{written}`, which `resolve.alias` makes `{specifier}`"
                    ),
                );
                continue;
            }
            // The runtime (a subpath is a route the reading counted), where it resolves into an
            // installed package: a `tsconfig` path to the project's own is another runtime.
            if let Resolution::File(target) = resolver.resolve_now(path, specifier, lookup)
                && !target.contains("/node_modules/")
            {
                push(
                    Premises::NONE,
                    format!(
                        "{path}: imports `{specifier}`, which resolves into the project (another runtime)"
                    ),
                );
            }
            continue;
        }
        if let Some(why) = unfollowed(specifier) {
            push(
                Premises::NONE,
                format!("{path}: imports `{specifier}`: {why}"),
            );
            continue;
        }
        if builtin(specifier) {
            if matches!(specifier.trim_start_matches("node:"), "vm" | "module") {
                push(
                    Premises::NONE,
                    format!("{path}: imports `{specifier}`, which compiles code"),
                );
            }
            continue;
        }
        match resolver.resolve_now(path, specifier, lookup) {
            Resolution::File(target) => {
                if declaration(&target) {
                    push(
                        Premises::NONE,
                        format!(
                            "{path}: imports `{specifier}`, which resolves to declarations alone (a package with no source)"
                        ),
                    );
                } else {
                    next.push(target);
                }
            }
            Resolution::External => {
                if let Some(why) = external(path, specifier) {
                    push(
                        Premises::NONE,
                        format!("{path}: imports `{specifier}`: {why}"),
                    );
                }
            }
            Resolution::Unresolved | Resolution::Deferred => {
                push(
                    Premises::NONE,
                    format!("{path}: imports `{specifier}`, which does not resolve"),
                );
            }
        }
    }
}

/// A tool's config (`vite.config.ts`, `eslint.config.js`, `tailwind.config.cjs`): Node runs it
/// at build time, no page loads it (a module that imports one reads it as any other).
fn tooling(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let mut parts = name.split('.');
    parts.next();
    parts.any(|part| part == "config")
}

/// A specifier the host does not follow, and why: a URL, a virtual id, a query on a module.
fn unfollowed(specifier: &str) -> Option<&'static str> {
    if specifier.contains("://") || specifier.starts_with("//") || specifier.starts_with("data:") {
        Some("a URL")
    } else if specifier.starts_with("virtual:") || specifier.starts_with('\0') {
        Some("a virtual module")
    } else if let Some((file, _)) = specifier.split_once(['?', '#'])
        && !specifier.starts_with('#')
    {
        // `./x.css?inline`, `./w.ts?worker`: an asset's query loads no code; any other may.
        (!asset(file)).then_some("a query the build's loaders answer")
    } else {
        None
    }
}

/// A Node builtin (`node:x`, or one of the names Node loads without the prefix).
fn builtin(specifier: &str) -> bool {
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
    specifier.starts_with("node:")
        || BUILTINS.contains(&specifier.split('/').next().unwrap_or(specifier))
}

/// A declaration file (`.d.ts`, `.d.mts`, `.d.cts`, `.d.x.ts`).
fn declaration(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.contains(".d.")
        && [".ts", ".mts", ".cts"]
            .iter()
            .any(|end| name.ends_with(end))
}

/// Whether the file at `path` (a query stripped) is an asset ([`ASSETS`]).
fn asset(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| ASSETS.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Why an import the resolver answered with no module is not proven to load no code: a
/// package not installed, a file under a loader the host does not read. `None`: an asset.
fn external(importer: &str, specifier: &str) -> Option<&'static str> {
    let path_like = specifier.starts_with('.') || specifier.starts_with('/');
    if path_like {
        return (!asset(specifier)).then_some("a file under a loader the host does not read");
    }
    if specifier.starts_with('#') {
        return (!asset(specifier)).then_some("a subpath import the host does not follow");
    }
    // A package: installed where Node looks from the importer?
    let mut segments = specifier.split('/');
    let first = segments.next().unwrap_or_default();
    let name = if first.starts_with('@') {
        format!("{first}/{}", segments.next().unwrap_or_default())
    } else {
        first.to_owned()
    };
    let installed = Path::new(importer).ancestors().skip(1).any(|directory| {
        directory
            .join("node_modules")
            .join(&name)
            .join("package.json")
            .is_file()
    });
    if !installed {
        Some("the package is not installed")
    } else if asset(specifier) {
        None
    } else {
        Some("the package resolves to no module the host reads")
    }
}

/// The reading of the module at `path` (handed by the walk, or read from the disk).
fn read(
    path: &str,
    given: Option<&Contents>,
    store: Option<&dyn Store>,
    memo: &Memo,
) -> Arc<Reading> {
    if path.ends_with(".tsrx") {
        return Arc::new(Reading::Unreadable(
            "a `.tsrx` module (its lowering is not read for this fact)".to_owned(),
        ));
    }
    let (digest, text) = match given {
        Some(Contents::Text(text)) => (Digest::of(text), Some(text.clone())),
        Some(Contents::Unread(digest)) => (*digest, None),
        None => match std::fs::read_to_string(path) {
            Ok(text) => (Digest::of(&text), Some(text)),
            Err(error) => return Arc::new(Reading::Unreadable(format!("unreadable: {error}"))),
        },
    };
    let key = key(path, digest);
    if let Some(reading) = memo
        .readings
        .lock()
        .ok()
        .and_then(|memo| memo.get(&key).cloned())
    {
        return reading;
    }
    if let Some(reading) = store
        .and_then(|store| store.get(key))
        .and_then(|bytes| decode(&bytes))
    {
        let reading = Arc::new(Reading::Routes(reading));
        if let Ok(mut memo) = memo.readings.lock() {
            memo.insert(key, Arc::clone(&reading));
        }
        return reading;
    }
    let text = match text {
        Some(text) => text,
        None => match std::fs::read_to_string(path) {
            Ok(text) if Digest::of(&text) == digest => text,
            Ok(_) => {
                return Arc::new(Reading::Unreadable("changed on disk while read".to_owned()));
            }
            Err(error) => return Arc::new(Reading::Unreadable(format!("unreadable: {error}"))),
        },
    };
    let reading = Arc::new(parse(path, &text));
    if let Reading::Routes(routes) = &*reading
        && let Some(store) = store
    {
        store.put(key, encode(routes));
    }
    if let Ok(mut memo) = memo.readings.lock() {
        memo.insert(key, Arc::clone(&reading));
    }
    reading
}

/// Parses `text` as the module at `path` (its dialect from the extension) and reads its routes.
fn parse(path: &str, text: &str) -> Reading {
    // On a stack sized for the text, as the check's own parse (any nesting).
    solid_kernel::stack::for_source(text, || parse_on_stack(path, text))
}

fn parse_on_stack(path: &str, text: &str) -> Reading {
    let allocator = oxc_allocator::Allocator::default();
    let source_type = match solid_syntax::source_type(path) {
        Ok(source_type) => source_type,
        Err(_) => return Reading::Unreadable("a file of no JavaScript dialect".to_owned()),
    };
    let source = allocator.alloc_str(text);
    let module = match solid_syntax::parse_source(&allocator, source, source_type) {
        Ok(module) => module,
        Err(error) => return Reading::Unreadable(format!("does not parse: {}", error.message)),
    };
    let scoping = oxc_semantic::SemanticBuilder::new()
        .build(&module.program)
        .semantic
        .into_scoping();
    Reading::Routes(solid_semantic::instrumentation::routes(
        &module.program,
        &scoping,
        text,
    ))
}

/// The key of a module's reading, by its path and text, under this build.
fn key(path: &str, digest: Digest) -> u128 {
    let mut hasher = Xxh3::new();
    for field in [
        b"solid-project instrumentation routes 2".as_slice(),
        &FORMAT.to_le_bytes(),
        BUILD_ID.as_bytes(),
        path.as_bytes(),
        &digest.len.to_le_bytes(),
        &digest.hash.to_le_bytes(),
    ] {
        hasher.update(&(field.len() as u64).to_le_bytes());
        hasher.update(field);
    }
    hasher.digest128()
}

/// A reading's entry: the premises its hooks break, the dynamic load, the loads.
fn encode(routes: &Routes) -> Vec<u8> {
    let mut bytes = vec![routes.hook.bits()];
    let string = |bytes: &mut Vec<u8>, text: &str| {
        bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());
        bytes.extend_from_slice(text.as_bytes());
    };
    bytes.extend_from_slice(&(routes.loads.len() as u32).to_le_bytes());
    for load in &routes.loads {
        string(&mut bytes, load);
    }
    bytes
}

/// What [`encode`] wrote; `None` when the bytes are not one.
fn decode(bytes: &[u8]) -> Option<Routes> {
    struct Input<'b> {
        bytes: &'b [u8],
        at: usize,
    }
    impl Input<'_> {
        fn take(&mut self, count: usize) -> Option<&[u8]> {
            let slice = self.bytes.get(self.at..self.at.checked_add(count)?)?;
            self.at += count;
            Some(slice)
        }
        fn u32(&mut self) -> Option<usize> {
            Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?) as usize)
        }
        fn string(&mut self) -> Option<String> {
            let len = self.u32()?;
            String::from_utf8(self.take(len)?.to_vec()).ok()
        }
    }
    let mut input = Input { bytes, at: 0 };
    let hook = Premises::from_bits(input.take(1)?[0])?;
    let count = input.u32()?;
    let mut loads = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        loads.push(input.string()?);
    }
    (input.at == bytes.len()).then_some(Routes { hook, loads })
}

/// A script of a page.
enum Script {
    Inline { code: String, module: bool },
    Src(String),
    Unfollowed(String),
}

/// The HTML pages under `root` (`.gitignore` respected, `node_modules` and `.git` skipped) and
/// their scripts.
fn pages(root: &Path) -> Vec<(String, Vec<Script>)> {
    let mut pages = Vec::new();
    for entry in ignore::WalkBuilder::new(root)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != "node_modules" && entry.file_name() != ".git")
        .build()
        .flatten()
    {
        let path = entry.path();
        if !entry.file_type().is_some_and(|kind| kind.is_file())
            || !path.extension().is_some_and(|extension| {
                extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm")
            })
        {
            continue;
        }
        let name = normalize_path(&path.to_string_lossy());
        let scripts = match std::fs::read_to_string(path) {
            Ok(html) => scripts(root, path, &html),
            Err(error) => vec![Script::Unfollowed(format!("unreadable: {error}"))],
        };
        pages.push((name, scripts));
    }
    pages.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    pages
}

/// The scripts of the page at `page` (`html`): every `<script>` element, its type read.
fn scripts(root: &Path, page: &Path, html: &str) -> Vec<Script> {
    let lower = html.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = lower[at..].find("<script").map(|index| at + index) {
        let after = start + "<script".len();
        // `<scripts>` or `<script-x>`: another element.
        if lower[after..]
            .chars()
            .next()
            .is_some_and(|next| !(next.is_ascii_whitespace() || next == '>' || next == '/'))
        {
            at = after;
            continue;
        }
        let Some(tag_end) = lower[after..].find('>').map(|index| after + index) else {
            found.push(Script::Unfollowed("a `<script>` tag left open".to_owned()));
            break;
        };
        let attributes = &html[after..tag_end];
        let (body_end, next) = match lower[tag_end..]
            .find("</script")
            .map(|index| tag_end + index)
        {
            Some(end) => (end, end + "</script".len()),
            None => (html.len(), html.len()),
        };
        at = next;
        let kind = attribute(attributes, "type").map(|kind| kind.trim().to_ascii_lowercase());
        let module = match kind.as_deref() {
            None | Some("" | "text/javascript" | "application/javascript" | "text/ecmascript") => {
                false
            }
            Some("module") => true,
            Some("importmap") => {
                found.push(Script::Unfollowed(
                    "an import map (remaps specifiers)".to_owned(),
                ));
                continue;
            }
            // Data (`application/json`, `application/ld+json`, a template): no code run.
            Some(_) => continue,
        };
        match attribute(attributes, "src") {
            Some(src) => found.push(source(root, page, src.trim())),
            None => found.push(Script::Inline {
                code: html[tag_end + 1..body_end].to_owned(),
                module,
            }),
        }
    }
    found
}

/// The file a script's `src` names: for `/x`, from the page's own Vite root (the nearest
/// directory above the page, up to `root`, with a Vite config: a workspace app's, review 8 of
/// lane B, F4), then `root`, each then its public directory; from the page's directory
/// otherwise.
fn source(root: &Path, page: &Path, src: &str) -> Script {
    if src.contains("://") || src.starts_with("//") || src.starts_with("data:") {
        return Script::Unfollowed(format!("a remote script `{src}`"));
    }
    let src = src.split(['?', '#']).next().unwrap_or(src);
    let candidates: Vec<PathBuf> = match src.strip_prefix('/') {
        Some(rest) => {
            let app = page
                .ancestors()
                .skip(1)
                .take_while(|directory| directory.starts_with(root))
                .find(|directory| {
                    ["js", "ts", "mjs", "mts", "cjs", "cts"]
                        .iter()
                        .any(|extension| {
                            directory.join(format!("vite.config.{extension}")).is_file()
                        })
                });
            let mut bases: Vec<&Path> = app.into_iter().collect();
            if !bases.contains(&root) {
                bases.push(root);
            }
            bases
                .into_iter()
                .flat_map(|base| [base.join(rest), base.join("public").join(rest)])
                .collect()
        }
        None => vec![page.parent().unwrap_or(root).join(src)],
    };
    match candidates.into_iter().find(|candidate| candidate.is_file()) {
        Some(path) => Script::Src(normalize_path(&path.to_string_lossy())),
        None => Script::Unfollowed(format!("a script `{src}` the host cannot find")),
    }
}

/// The value of `name` among a tag's attributes (quoted or not; case ignored).
fn attribute<'h>(attributes: &'h str, name: &str) -> Option<&'h str> {
    let lower = attributes.to_ascii_lowercase();
    let mut at = 0;
    while let Some(index) = lower[at..].find(name).map(|index| at + index) {
        at = index + name.len();
        let before = lower[..index].chars().next_back();
        if before.is_some_and(|before| !before.is_ascii_whitespace()) {
            continue;
        }
        let rest = &attributes[at..];
        let trimmed = rest.trim_start();
        let Some(value) = trimmed.strip_prefix('=') else {
            // A bare attribute (`<script async>`).
            if rest.is_empty() || rest.starts_with(char::is_whitespace) || rest.starts_with('/') {
                return Some("");
            }
            continue;
        };
        let value = value.trim_start();
        return Some(match value.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let inner = &value[1..];
                &inner[..inner.find(quote).unwrap_or(inner.len())]
            }
            _ => {
                &value[..value
                    .find(|c: char| c.is_ascii_whitespace() || c == '>')
                    .unwrap_or(value.len())]
            }
        });
    }
    None
}

/// Why what `@solidjs/vite-plugin`'s development server injects is not known to break no
/// premise (see the module documentation): pushed to `reasons`.
fn injections(root: &Path, page: &Page, reasons: &mut Vec<Reason>) {
    // The entries the plugin injects (resolved from the root, as Vite resolves them for the
    // page); what each loads of Solid's family is resolved from that package's own directory.
    let mut entries: Vec<&str> = Vec::new();
    match performance_tracks(root) {
        Ok(true) => entries.push("@solidjs/web"),
        Ok(false) => {}
        Err(why) => reasons.push((Premises::NONE, why)),
    }
    if !page.diagnostics_off {
        match diagnostics_declared(root) {
            Ok(declared) if declared || page.diagnostics_forced => {
                entries.push("@solidjs/diagnostics");
            }
            Ok(_) => {}
            Err(why) => reasons.push((Premises::NONE, why)),
        }
    }
    let mut seen: FxHashSet<(String, Option<PathBuf>)> = FxHashSet::default();
    let mut stack: Vec<(&str, PathBuf)> = entries
        .into_iter()
        .map(|package| (package, root.to_owned()))
        .collect();
    let mut found: Vec<(String, Option<String>)> = Vec::new();
    while let Some((package, from)) = stack.pop() {
        let installed = installed(&from, package);
        if !seen.insert((
            package.to_owned(),
            installed.as_ref().map(|(dir, _)| dir.clone()),
        )) {
            continue;
        }
        let Some((dir, manifest)) = installed else {
            found.push((package.to_owned(), None));
            continue;
        };
        let version = (manifest.get("name").and_then(serde_json::Value::as_str) == Some(package))
            .then(|| manifest.get("version").and_then(serde_json::Value::as_str))
            .flatten()
            .map(str::to_owned);
        found.push((package.to_owned(), version));
        for &(importer, imported) in INJECTED_IMPORTS {
            if importer == package {
                stack.push((imported, dir.clone()));
            }
        }
    }
    found.sort();
    found.dedup();
    for (package, version) in found {
        let read = KNOWN_INJECTIONS
            .iter()
            .find(|(name, _)| *name == package)
            .map(|(_, version)| *version);
        match (version, read) {
            (Some(version), Some(read)) if version == read => {}
            (Some(version), Some(read)) => reasons.push((
                Premises::NONE,
                format!(
                    "the development server injects {package} {version}, not the release read ({read})"
                ),
            )),
            (None, _) => reasons.push((
                Premises::NONE,
                format!("the development server injects {package}, which is not installed"),
            )),
            (Some(_), None) => reasons.push((
                Premises::NONE,
                format!("the development server injects {package}, which is not read"),
            )),
        }
    }
}

/// The package `package` as Node resolves it from `from` (the nearest `node_modules/<package>`
/// of `from` or an ancestor): its real directory (a pnpm link followed, so what it loads in
/// turn resolves from where it is installed) and its manifest.
fn installed(from: &Path, package: &str) -> Option<(PathBuf, serde_json::Value)> {
    let directory = from
        .ancestors()
        .map(|directory| directory.join("node_modules").join(package))
        .find(|directory| directory.join("package.json").exists())?;
    let directory = std::fs::canonicalize(&directory).unwrap_or(directory);
    let text = std::fs::read_to_string(directory.join("package.json")).ok()?;
    let manifest = serde_json::from_str(&text).ok()?;
    Some((directory, manifest))
}

/// Why the `tsconfig.json` `paths` the page follows may send an import of Solid's runtime to
/// another module: a config under the root (`node_modules` skipped) whose `paths` may name a
/// Solid specifier (a key starting with `solid-js` or `@solidjs/`, or a `*` pattern), or that
/// extends a config the host does not read (read as text: a key is found wherever written).
fn tsconfig_paths(root: &Path) -> Vec<String> {
    fn suspicious(text: &str) -> bool {
        text.contains("\"paths\"")
            && (text.contains("\"solid-js")
                || text.contains("\"@solidjs/")
                || text.contains("\"*\"")
                || text.contains("\"@solidjs/*")
                || text.contains("\"@*"))
    }
    let mut reasons = Vec::new();
    for entry in ignore::WalkBuilder::new(root)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != "node_modules" && entry.file_name() != ".git")
        .build()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy();
        if !((name.starts_with("tsconfig") || name.starts_with("jsconfig"))
            && name.ends_with(".json"))
        {
            continue;
        }
        let shown = normalize_path(&entry.path().to_string_lossy());
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            reasons.push(format!(
                "{shown}: unreadable (its `paths` the page follows)"
            ));
            continue;
        };
        if suspicious(&text) {
            reasons.push(format!(
                "{shown}: its `paths` may send an import of Solid's runtime elsewhere (the page follows them)"
            ));
        }
        // An extended config of a package: its text read the same way.
        for line in text.lines() {
            let line = line.trim();
            let Some(rest) = line.strip_prefix("\"extends\"") else {
                continue;
            };
            let target = rest.trim_start_matches([' ', ':']).trim_end_matches(',');
            let target = target.trim_matches('"');
            if target.starts_with('.') {
                continue;
            }
            if target.starts_with('[') || target.is_empty() {
                reasons.push(format!(
                    "{shown}: extends configs the host does not read one by one (its `paths` the page follows)"
                ));
                continue;
            }
            let found = root.ancestors().find_map(|directory| {
                let base = directory.join("node_modules").join(target);
                [
                    base.clone(),
                    base.with_extension("json"),
                    base.join("tsconfig.json"),
                ]
                .into_iter()
                .find(|candidate| candidate.is_file())
            });
            match found.and_then(|path| std::fs::read_to_string(path).ok()) {
                Some(text) if !suspicious(&text) => {}
                Some(_) => reasons.push(format!(
                    "{shown}: extends `{target}`, whose `paths` may send an import of Solid's runtime elsewhere"
                )),
                None => reasons.push(format!(
                    "{shown}: extends `{target}`, which the host does not read (its `paths` the page follows)"
                )),
            }
        }
    }
    reasons
}

/// Whether `@solidjs/vite-plugin`'s development server injects the performance tracks (the
/// first `node_modules/@solidjs/web/package.json` at the root or above it exports them; none
/// installed counts as exporting them, which [`injections`] then refuses).
fn performance_tracks(root: &Path) -> Result<bool, String> {
    for directory in root.ancestors() {
        let manifest = directory.join("node_modules/@solidjs/web/package.json");
        if manifest.exists() {
            return std::fs::read_to_string(&manifest)
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .map(|manifest| {
                    manifest
                        .get("exports")
                        .and_then(serde_json::Value::as_object)
                        .is_some_and(|exports| exports.contains_key("./performance-tracks"))
                })
                .ok_or_else(|| {
                    format!(
                        "{} could not be read (whether the development server injects the performance tracks)",
                        manifest.display()
                    )
                });
        }
    }
    Ok(true)
}

/// Whether the nearest `package.json` declares `@solidjs/diagnostics` (the plugin's
/// `detectDiagnosticsPackage`).
fn diagnostics_declared(root: &Path) -> Result<bool, String> {
    for directory in root.ancestors() {
        let manifest = directory.join("package.json");
        if manifest.exists() {
            return std::fs::read_to_string(&manifest)
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .map(|manifest| {
                    ["dependencies", "devDependencies", "optionalDependencies"]
                        .iter()
                        .any(|field| {
                            manifest
                                .get(field)
                                .and_then(|dependencies| dependencies.get("@solidjs/diagnostics"))
                                .is_some()
                        })
                })
                .ok_or_else(|| {
                    format!(
                        "{} could not be read (whether the development server injects the diagnostics bridge)",
                        manifest.display()
                    )
                });
        }
    }
    Ok(false)
}

/// `path` relative to the root where it lies under it.
fn shown(root: &str, path: &str) -> String {
    path.strip_prefix(root)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(path)
        .to_owned()
}

/// A reason with its leading path shown relative to the root.
fn relative(root: &str, reason: &str) -> String {
    match reason.split_once(": ") {
        Some((path, rest)) => format!("{}: {rest}", shown(root, path)),
        None => reason.to_owned(),
    }
}

/// The reasons sorted and deduplicated, those that refute a premise first (the cause is never
/// cut by the notes of what was assumed ordinary: review 7 of lane B), the first
/// [`MAX_REASONS`] kept; one that leaves some premises proven names those it does not.
fn finish(reasons: Vec<Reason>) -> Vec<String> {
    let mut reasons: Vec<(bool, String)> = reasons
        .into_iter()
        .map(|(premises, why)| {
            if premises.is_empty() {
                return (true, format!("assumed ordinary: {why}"));
            }
            if premises == Premises::ALL {
                return (false, why);
            }
            let names: Vec<&str> = [
                (Premise::Write, "write"),
                (Premise::Warn, "warn"),
                (Premise::Read, "read"),
            ]
            .into_iter()
            .filter(|(premise, _)| premises.breaks(*premise))
            .map(|(_, name)| name)
            .collect();
            (false, format!("{why} (the {} premise)", names.join(", ")))
        })
        .collect();
    reasons.sort_unstable();
    reasons.dedup();
    let mut reasons: Vec<String> = reasons.into_iter().map(|(_, why)| why).collect();
    if reasons.len() > MAX_REASONS {
        let more = reasons.len() - MAX_REASONS;
        reasons.truncate(MAX_REASONS);
        reasons.push(format!("… and {more} more"));
    }
    reasons
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_round_trips_through_its_entry() {
        let routes = Routes {
            hook: Premises::READ,
            loads: vec!["./a".to_owned(), "pkg/x".to_owned()],
        };
        assert_eq!(decode(&encode(&routes)), Some(routes));
        let plain = Routes::default();
        assert_eq!(decode(&encode(&plain)), Some(plain));
        assert_eq!(decode(&[8]), None);
    }

    #[test]
    fn script_elements_are_read_with_their_types() {
        let root = Path::new("/nowhere");
        let page = root.join("index.html");
        let html = r#"<html><head>
            <script type="importmap">{"imports":{}}</script>
            <script type="application/ld+json">{"a":1}</script>
            <script>window.x = 1</script>
            <SCRIPT type='module'>import "./a.js"</SCRIPT>
            <script src="https://cdn.example/x.js"></script>
            <script type="module" src="/src/missing.tsx"></script>
            <scripts></scripts>
        </head></html>"#;
        let found = scripts(root, &page, html);
        let kinds: Vec<String> = found
            .iter()
            .map(|script| match script {
                Script::Inline { code, module } => format!("inline {module} {}", code.trim()),
                Script::Src(path) => format!("src {path}"),
                Script::Unfollowed(why) => format!("unfollowed {why}"),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "unfollowed an import map (remaps specifiers)",
                "inline false window.x = 1",
                "inline true import \"./a.js\"",
                "unfollowed a remote script `https://cdn.example/x.js`",
                "unfollowed a script `/src/missing.tsx` the host cannot find",
            ]
        );
    }

    #[test]
    fn imports_that_load_no_code() {
        assert_eq!(unfollowed("./a.css?inline"), None);
        assert!(unfollowed("./w.ts?worker").is_some());
        assert!(unfollowed("virtual:solid-manifest").is_some());
        assert!(unfollowed("https://x/y.js").is_some());
        assert_eq!(unfollowed("#internal"), None);
        assert!(builtin("node:fs") && builtin("fs/promises") && !builtin("fsx"));
        assert!(declaration("/n/node_modules/p/index.d.ts") && !declaration("/a/b.ts"));
        assert_eq!(external("/app/src/a.ts", "./a.css"), None);
        assert!(external("/app/src/a.ts", "./a.vue").is_some());
    }
}

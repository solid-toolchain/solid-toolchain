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
    // Review 10 of lane B, B8: a Babel configuration may compile the program into anything:
    // every premise one a module may break, none installed (`Uninstrumented::MAYBE`: no proof
    // stands on a premise, no report is withdrawn for one), and no page fact.
    if let Some(why) = babel_configured(root) {
        return Program {
            uninstrumented: Uninstrumented::MAYBE,
            reasons: vec![format!("not read: {why}")],
            modules: 0,
            page: None,
        };
    }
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
    // Why the page's program is not known whole (review 11 of lane B, B7: shown where that
    // leaves `main`'s answer).
    let mut incomplete: Option<String> = (!page_known).then(|| "the page is not read".to_owned());
    if reasons.is_empty() {
        injections(root, &page, &mut reasons);
    }
    // What the development server injects is Solid's own runtime, assumed ordinary at a release
    // not read (the owner's ruling of 2026-12-10): it leaves no edge of the page's own code
    // unread, so it does not make the page incomplete (review 11 of lane B, B7).
    let injected = if page_known { reasons.len() } else { 0 };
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
    // Review 10 of lane B, B6: a proxy may serve any URL the page loads (its `bypass` answers
    // per request): the page's program is not known whole.
    if !page.proxies.is_empty() {
        page_known = false;
        incomplete.get_or_insert_with(|| "`server.proxy` may serve what the page loads".to_owned());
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
    let html_pages = pages(root);
    for (html, scripts) in &html_pages {
        let page_name = html.clone();
        for script in scripts {
            match script.clone() {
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
                    incomplete
                        .get_or_insert_with(|| format!("{}: {why}", shown(&root_name, &page_name)));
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
    if page_known && wave.is_empty() {
        page_known = false;
        incomplete = Some("the page loads no script the host reads".to_owned());
    }
    let (found, page_modules, page_paths, mut records, _) = context.read(wave, &mut seen);
    // The page's fact counts what was found before its program (an injection's hook) too.
    let page_reasons: Vec<Reason> = reasons.iter().chain(&found).cloned().collect();
    // Review 10 of lane B, B6: its closure is known whole only where nothing was assumed of it:
    // no note at all (an edge not followed, a module unread or unparsable, a load no literal
    // names, a query, a URL, an alias or a `tsconfig` path assumed ordinary; an injection above).
    if page_known
        && let Some((_, why)) = page_reasons
            .iter()
            .skip(injected)
            .find(|(premises, _)| premises.is_empty())
    {
        page_known = false;
        incomplete = Some(format!("its program is assumed ordinary where {why}"));
    }
    reasons.extend(found);
    // Every other module of the walk: what the page's program did not read.
    rest.retain(|module| matches!(module, Module::File(path) if seen.insert(path.clone())));
    let (found, rest_modules, _, rest_records, rest_targets) = context.read(rest, &mut seen);
    // Review 12 of lane B, R12-4: a module of the page's program another module of the project
    // loads (a test, a worker's entry, another entry) may run in another realm (a test runner,
    // a worker), without what the page installs first; and where the rest is not read whole
    // (a note: a module unread, a load unresolved or of no literal), the host cannot rule one
    // out. Either way the page's install withdraws nothing.
    let page_set: FxHashSet<&str> = page_paths.iter().map(String::as_str).collect();
    let other_realm = rest_targets
        .iter()
        .any(|target| page_set.contains(target.as_str()))
        || found.iter().any(|(premises, _)| premises.is_empty());
    records.extend(rest_records);
    reasons.extend(found);
    let modules = page_modules + rest_modules;
    // Review 11 of lane B, B7: a project with an HTML page whose program is not read whole (a
    // load no literal names, an eager `import.meta.glob`, a script not followed, a `<base>`, a
    // query, a page the host cannot read as one) may run code the host did not see, before or
    // after any module: no proof stands on a premise there, and none withdraws a report, for
    // any module of the project (`Uninstrumented::MAYBE`: `main`'s answer).
    if !html_pages.is_empty() && !page_known {
        let mut shown_reasons = vec![format!(
            "not read whole: {}",
            incomplete.unwrap_or_else(|| "the page".to_owned())
        )];
        shown_reasons.extend(finish(reasons));
        return Program {
            uninstrumented: Uninstrumented::MAYBE,
            reasons: shown_reasons,
            modules,
            page: None,
        };
    }
    // Only a hook a module reaches refutes a premise; what the host could not read is assumed
    // ordinary (the owner's ruling of 2026-12-10: see the module documentation). Review 11 of
    // lane B, B6: only a hook installed before every other project code of the page, changing
    // the outcome, withdraws a report (`Uninstrumented::installed`, [`Waves::leading`]), for the
    // modules of that page's program alone.
    let fact = |reasons: &[&[Reason]], installs: Premises| {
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
            installed: installs,
            opaque: false,
        }
    };
    let uninstrumented = fact(&[&reasons], Premises::NONE);
    let page_installs = if other_realm {
        Premises::NONE
    } else {
        context.leading(&html_pages, page_known, &records)
    };
    // The page's own fact: its notes (what the page read assumed) and its program's routes.
    let page_fact = if page_known {
        fact(&[&page_reasons], page_installs)
    } else {
        fact(&[&reasons], Premises::NONE)
    };
    let page = (!page_paths.is_empty() && page_fact != uninstrumented).then(|| {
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
    /// reasons found, the modules read, the files read, their records, and every file a module
    /// read loads (in `seen` before or not: review 12 of lane B, R12-4).
    fn read(
        &self,
        mut wave: Vec<Module>,
        seen: &mut FxHashSet<String>,
    ) -> (
        Vec<Reason>,
        usize,
        Vec<String>,
        Vec<Record>,
        FxHashSet<String>,
    ) {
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
        let mut records: Vec<Record> = Vec::new();
        let mut targets: FxHashSet<String> = FxHashSet::default();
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
            let results: Vec<(Vec<Reason>, Vec<String>, Vec<Record>)> =
                std::thread::scope(|scope| {
                    let handles: Vec<_> = wave
                        .chunks(chunk.max(1))
                        .map(|chunk| {
                            let (walked, given, page) = (&walked, &given, &page);
                            scope.spawn(move || {
                                let lookup = Lookup::new(walked);
                                let mut reasons = Vec::new();
                                let mut next = Vec::new();
                                let mut records = Vec::new();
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
                                        &mut records,
                                    );
                                }
                                (reasons, next, records)
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|handle| {
                            handle.join().unwrap_or_else(|_| {
                                (
                                    vec![(
                                        Premises::NONE,
                                        "a module's reading panicked".to_owned(),
                                    )],
                                    Vec::new(),
                                    Vec::new(),
                                )
                            })
                        })
                        .collect()
                });
            wave = Vec::new();
            for (found, next, found_records) in results {
                records.extend(found_records);
                reasons.extend(
                    found
                        .into_iter()
                        .map(|(premises, why)| (premises, relative(&root_name, &why))),
                );
                for path in next {
                    targets.insert(path.clone());
                    if seen.insert(path.clone()) {
                        wave.push(Module::File(path));
                    }
                }
            }
        }
        (reasons, modules, files, records, targets)
    }

    /// Review 11 of lane B, B6: the premises the program certainly breaks by an install that
    /// runs before every other project code of the page, and changes the outcome. The page is
    /// the root's one HTML page, read whole (`whole`); every script of it is a module script
    /// by `src` (none `async`, none inline, no classic script: they run in document order, the
    /// first one's graph whole before the next); from its first script, each module's first
    /// project request ([`Routes::first`], hoisted: Solid's own entries before it run no
    /// project code) leads, through files of the project, to the module evaluated first,
    /// whose leading install ([`Routes::installs`]) is it; and no other module of the project
    /// reaches a hook (one may remove or replace it). Review 13 of lane B: no other HTML file
    /// is under the root, hidden or gitignored included (R13-1, [`another_page`]), and each
    /// step's specifier names one file under any extension order (R13-2, [`names_one_file`]).
    /// Anything else: none (`main`'s answer).
    fn leading(
        &self,
        pages: &[(String, Vec<Script>)],
        whole: bool,
        records: &[Record],
    ) -> Premises {
        let [(page, scripts)] = pages else {
            return Premises::NONE;
        };
        if !whole
            || scripts
                .iter()
                .any(|script| !matches!(script, Script::Src(_)))
        {
            return Premises::NONE;
        }
        let Ok(html) = std::fs::read_to_string(page) else {
            return Premises::NONE;
        };
        let all_modules = solid_html::page::page_scripts(&html)
            .iter()
            .all(|script| match script {
                solid_html::page::PageScript::Module { source, .. } => source.is_some(),
                solid_html::page::PageScript::Data => true,
                _ => false,
            });
        // Review 12 of lane B, R12-4: a frame or an embedded document is another realm.
        let lower = html.to_ascii_lowercase();
        if !all_modules
            || lower.contains("async")
            || ["frame", "<object", "<embed", "<portal", "worker"]
                .iter()
                .any(|token| lower.contains(token))
        {
            return Premises::NONE;
        }
        // Review 12 of lane B, R12-4: a module that may start another realm (a worker, a
        // worklet, a frame, an in-source test), which may run a module of the program without
        // the page's install: the realms are not known, no withdrawal.
        if records.iter().any(|record| record.realm) {
            return Premises::NONE;
        }
        // Review 13 of lane B, R13-1: Vite serves a page in a hidden or gitignored directory
        // too (the walk of `pages` skips both): only where no other HTML file is under the root
        // is this page the program's one.
        if another_page(Path::new(self.root_name), page) {
            return Premises::NONE;
        }
        let Some(Script::Src(first)) = scripts.first() else {
            return Premises::NONE;
        };
        let by_path: FxHashMap<&str, &Record> = records
            .iter()
            .map(|record| (record.path.as_str(), record))
            .collect();
        let lookup = Lookup::new(self.walked);
        let mut at = first.clone();
        let mut installer = None;
        for _ in 0..64 {
            solid_kernel::work::tick();
            let Some(record) = by_path.get(at.as_str()) else {
                return Premises::NONE;
            };
            if !record.installs.is_empty() {
                installer = Some(at.clone());
                break;
            }
            let Some(specifier) = &record.first else {
                return Premises::NONE;
            };
            if self.page.alias(specifier).is_some() {
                return Premises::NONE;
            }
            match self.resolver.resolve_now(&at, specifier, &lookup) {
                // Review 13 of lane B, R13-2: the file Vite loads, only where the specifier
                // names one file under any extension order.
                Resolution::File(target)
                    if !target.contains("/node_modules/") && names_one_file(specifier, &target) =>
                {
                    at = target;
                }
                _ => return Premises::NONE,
            }
        }
        let Some(installer) = installer else {
            return Premises::NONE;
        };
        let mut installs = Premises::NONE;
        for record in records {
            if record.path == installer {
                if record.hook != record.installs {
                    return Premises::NONE;
                }
                installs = record.installs;
            } else if !record.hook.is_empty() {
                return Premises::NONE;
            }
        }
        installs
    }
}

/// What [`Waves::read`] keeps of each module read (review 11 of lane B, B6): its path (a
/// page's, for an inline script), the hooks it may reach, its leading install and its first
/// project request.
struct Record {
    path: String,
    hook: Premises,
    installs: Premises,
    first: Option<String>,
    /// [`Routes::realm`] (review 12 of lane B, R12-4).
    realm: bool,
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
    records: &mut Vec<Record>,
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
    records.push(Record {
        path: path.to_owned(),
        hook: routes.hook,
        installs: routes.installs,
        first: routes.first.clone(),
        realm: routes.realm,
    });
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
        b"solid-project instrumentation routes 5".as_slice(),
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
    let mut bytes = vec![
        routes.hook.bits(),
        routes.installs.bits(),
        u8::from(routes.realm),
    ];
    let string = |bytes: &mut Vec<u8>, text: &str| {
        bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());
        bytes.extend_from_slice(text.as_bytes());
    };
    match &routes.first {
        Some(first) => {
            bytes.push(1);
            string(&mut bytes, first);
        }
        None => bytes.push(0),
    }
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
    let installs = Premises::from_bits(input.take(1)?[0])?;
    let realm = match input.take(1)?[0] {
        0 => false,
        1 => true,
        _ => return None,
    };
    let first = match input.take(1)?[0] {
        0 => None,
        1 => Some(input.string()?),
        _ => return None,
    };
    let count = input.u32()?;
    let mut loads = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        loads.push(input.string()?);
    }
    (input.at == bytes.len()).then_some(Routes {
        hook,
        installs,
        first,
        realm,
        loads,
    })
}

/// A script of a page.
#[derive(Clone)]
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
        if entry.file_type().is_none_or(|kind| kind.is_dir())
            || !path.extension().is_some_and(|extension| {
                extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm")
            })
        {
            continue;
        }
        let name = normalize_path(&path.to_string_lossy());
        // Review 11 of lane B, B5: Vite serves a symlinked page as the file it names, whatever
        // that file's extension: a page the host does not read as one.
        let scripts = if entry.path_is_symlink() {
            vec![Script::Unfollowed("a symlinked page".to_owned())]
        } else {
            match std::fs::read_to_string(path) {
                Ok(html) => scripts(root, path, &html),
                Err(error) => vec![Script::Unfollowed(format!("unreadable: {error}"))],
            }
        };
        pages.push((name, scripts));
    }
    pages.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    pages
}

/// Review 13 of lane B, R13-1: whether a file under `root` other than `page` may be a page Vite
/// serves: an HTML file (`.html`, `.htm`, `.xhtml`, `.xht`, any case) anywhere under the root,
/// hidden and gitignored paths included (`node_modules` and `.git` skipped: Vite's
/// `server.fs.deny` refuses `.git`), or a symlinked directory (not walked: unknown). Names
/// alone, no file read.
fn another_page(root: &Path, page: &str) -> bool {
    for entry in ignore::WalkBuilder::new(root)
        .standard_filters(false)
        .filter_entry(|entry| entry.file_name() != "node_modules" && entry.file_name() != ".git")
        .build()
    {
        solid_kernel::work::tick();
        let Ok(entry) = entry else {
            return true;
        };
        if entry.path_is_symlink() && entry.path().is_dir() {
            return true;
        }
        let path = entry.path();
        let html = path.extension().is_some_and(|extension| {
            ["html", "htm", "xhtml", "xht"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        });
        if html
            && !entry.file_type().is_some_and(|kind| kind.is_dir())
            && normalize_path(&path.to_string_lossy()) != page
        {
            return true;
        }
    }
    false
}

/// Review 13 of lane B, R13-2: whether `specifier`, which the project's resolver resolves to
/// `target`, names that one file under Vite's resolution too, whatever its `resolve.extensions`
/// order (`.mjs, .js, .mts, .ts, .jsx, .tsx, .json` by default; the resolver's own is
/// TypeScript first): the specifier names the file whole, or it names `<base>` and exactly one
/// file `<base>` or `<base>.<extension>` exists (Vite and the resolver both try a file before a
/// directory), or none does and the directory `<base>` holds exactly one `index.<extension>`
/// and no `package.json`. Anything else (a `.js` read as `.ts`, a package's entry): no.
fn names_one_file(specifier: &str, target: &str) -> bool {
    const EXTENSIONS: &[&str] = &[
        "mjs", "js", "mts", "ts", "jsx", "tsx", "json", "cjs", "cts", "tsrx", "d.ts", "node",
        "wasm",
    ];
    let tail = specifier.rsplit('/').next().unwrap_or(specifier);
    let Some((directory, name)) = target.rsplit_once('/') else {
        return false;
    };
    if tail == name {
        return true;
    }
    let count = |base: &str| {
        EXTENSIONS
            .iter()
            .filter(|extension| Path::new(&format!("{base}.{extension}")).is_file())
            .count()
    };
    let plain = !tail.is_empty() && tail != "." && tail != "..";
    if plain
        && name
            .strip_prefix(tail)
            .is_some_and(|rest| rest.starts_with('.'))
    {
        let base = format!("{directory}/{tail}");
        return usize::from(Path::new(&base).is_file()) + count(&base) == 1;
    }
    let directory_name = directory.rsplit('/').next().unwrap_or(directory);
    if name.starts_with("index.") && (!plain || tail == directory_name) {
        let Some(parent) = directory.rsplit_once('/').map(|(parent, _)| parent) else {
            return false;
        };
        let file_level = if plain {
            let base = format!("{parent}/{tail}");
            Path::new(&base).is_file() || count(&base) > 0
        } else {
            false
        };
        return !file_level
            && !Path::new(&format!("{directory}/package.json")).exists()
            && count(&format!("{directory}/index")) == 1;
    }
    false
}

/// The scripts of the page at `page` (`html`): every `<script>` element a browser meets, as
/// the HTML standard's tree builder parses the page (review 10 of lane B, B7:
/// `solid_html::page::page_scripts`: a comment's text and a `<template>`'s content are no
/// script, a classic script of any JavaScript MIME type runs, a type not read is not followed).
fn scripts(root: &Path, page: &Path, html: &str) -> Vec<Script> {
    use solid_html::page::PageScript;
    let mut found = Vec::new();
    // Review 11 of lane B, B7: a `<base>` element moves every relative URL of the page (its
    // scripts' among them) where the browser, not the host, resolves it.
    if base_element(html) {
        found.push(Script::Unfollowed(
            "a `<base>` element (the page's URLs resolve from it)".to_owned(),
        ));
    }
    for script in solid_html::page::page_scripts(html) {
        match script {
            PageScript::Module {
                source: Some(src), ..
            }
            | PageScript::Classic {
                source: Some(src), ..
            } => found.push(source(root, page, src.trim())),
            PageScript::Module { source: None, code } => {
                found.push(Script::Inline { code, module: true });
            }
            PageScript::Classic { source: None, code } => found.push(Script::Inline {
                code,
                module: false,
            }),
            PageScript::ImportMap => found.push(Script::Unfollowed(
                "an import map (remaps specifiers)".to_owned(),
            )),
            // Data (`application/json`, `application/ld+json`, a template): no code run.
            PageScript::Data => {}
            PageScript::Unknown(kind) => found.push(Script::Unfollowed(format!(
                "a script of type `{kind}`, not read"
            ))),
        }
    }
    found
}

/// Whether `html` may hold a `<base>` element (any tag so named, in any case: a mention in a
/// comment or a script's text only makes the page not read whole).
fn base_element(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    lower.match_indices("<base").any(|(at, _)| {
        lower[at + 5..]
            .chars()
            .next()
            .is_none_or(|next| next.is_ascii_whitespace() || next == '>' || next == '/')
    })
}

/// The file a script's `src` names: for `/x`, from the page's own Vite root (the nearest
/// directory above the page, up to `root`, with a Vite config: a workspace app's, review 8 of
/// lane B, F4), then `root`, each then its public directory; from the page's directory
/// otherwise.
fn source(root: &Path, page: &Path, src: &str) -> Script {
    if src.contains("://") || src.starts_with("//") || src.starts_with("data:") {
        return Script::Unfollowed(format!("a remote script `{src}`"));
    }
    // Review 11 of lane B, B7: a query is the build's to answer (`?raw` and `?url` serve the
    // file as a string, no code run): the file found is not proven what the page executes.
    if src.contains('?') {
        return Script::Unfollowed(format!("a script URL with a query `{src}`"));
    }
    let src = src.split('#').next().unwrap_or(src);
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

/// Why a Babel configuration may compile the program at `root` (review 10 of lane B, B8): a
/// Babel config file in it (ignored or not, `node_modules` and `.git` skipped) or above it, a
/// manifest's `babel` key, a Vite config naming Babel. `None`: none found.
fn babel_configured(root: &Path) -> Option<String> {
    use crate::builds::compile::BABEL_DATA_CONFIGS;
    for directory in root.ancestors().skip(1) {
        for name in BABEL_DATA_CONFIGS {
            if directory.join(name).is_file() {
                return Some(format!(
                    "a Babel configuration `{}`",
                    directory.join(name).display()
                ));
            }
        }
    }
    for entry in ignore::WalkBuilder::new(root)
        .standard_filters(false)
        .filter_entry(|entry| entry.file_name() != "node_modules" && entry.file_name() != ".git")
        .build()
        .flatten()
    {
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let Some(name) = entry.file_name().to_str() else {
            continue;
        };
        let path = entry.path();
        if BABEL_DATA_CONFIGS.contains(&name) {
            return Some(format!("a Babel configuration `{}`", path.display()));
        }
        let config = name.starts_with("vite.config.") || name.starts_with("vitest.config.");
        if name == "package.json" || config {
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            let babel = if config {
                text.contains("babel")
            } else {
                serde_json::from_str::<serde_json::Value>(&text)
                    .is_ok_and(|manifest| manifest.get("babel").is_some())
            };
            if babel {
                return Some(format!("`{}` configures Babel", path.display()));
            }
        }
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
            hook: Premises::ALL,
            installs: Premises::READ,
            loads: vec!["./a".to_owned(), "pkg/x".to_owned()],
            first: Some("./a".to_owned()),
            realm: true,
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

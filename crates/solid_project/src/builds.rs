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
//! `@solidjs/web`'s `renderToString` or `renderToStream` (Solid 2.0.4's server renderers).
//! Loading a module is not rendering what it exports (an entry may import only a constant from
//! it), and a render the entry's evaluation runs happens once per process: the module-scope
//! rule's premise, a component the server renders for each request, is the second answer,
//! [`Builds::rendered`] (*Per-request render*, below).
//!
//! # Entries (the builds' roots, read from a Vite app's own configuration)
//!
//! A Vite app is a directory holding exactly one of Vite's default config names
//! (`vite.config.{js,mjs,ts,cjs,mts,cts}`, which Vite looks for in that order; with two, which
//! one a command reads is not read here; any other name is one only `--config` loads), the
//! project holding it or not, and a `package.json`:
//!
//! - with no `sideEffects` field other than `true` (a production bundle may drop a module whose
//!   exports are unused);
//! - whose scripts run `vite` here: [`crate::Resolver::vite_runs`] (`solid_resolve`'s reading
//!   of the scripts as a shell splits them) finds a command running `vite`, and none that may
//!   run it elsewhere (a `cd` before it, a runner option that moves it, `--dir`, `-C`,
//!   `--prefix`, `--cwd`, `--filter`, a runner word not known to run it as it is) or with
//!   another root (a positional directory, `--root`) or config (`--config`, `-c`), nor a quoted
//!   command line naming it that it does not read. Vite's root defaults to the directory it
//!   runs in, which a package script's is. A command-line `--ssr` (with an entry or not)
//!   replaces the config's `build.ssr`: the config's SSR entries are then not read.
//!
//! Its config is read as written, never run: its default export must be an object literal,
//! alone or as the one argument of `defineConfig` imported from `vite`, and every property read
//! on the way an object literal with static keys and no spread. Anything else (a function
//! config, a variable, a spread, a computed key) proves no entry. Nothing is proven either when
//! the config names `root`, a `resolve` other than `dedupe` and an `alias` whose keys (or
//! `find` strings) match no Solid specifier (`solid-js`, `@solidjs/web`, `@solidjs/signals`:
//! both builds read it), or a plugin other than Solid's, `vite-tsconfig-paths` and Tailwind's
//! (any other may rewrite the page, add entries or redirect imports). The known plugins count
//! only called with no argument, or Solid's with one object literal of plain data whose keys
//! all leave the page and the entries as they are (Solid's `transformIndexHtml` only injects
//! scripts; its `start` mode replaces `index.html` with its own client entry, so `start`, any
//! key not on the list, and any argument a spread or a variable could hide one in prove
//! nothing).
//!
//! - **The client build**: each `<script type="module" src="…">` of the app's `index.html` as
//!   Vite reads it (`solid_html::page::module_script_sources`: the HTML parser with scripting
//!   off, template contents included, raw-text and RCDATA content never markup, `vite-ignore`
//!   left out) and a browser runs (`running_module_script_sources`: none in a `<template>`'s
//!   content or a `<noscript>`, review 5 of lane B, R5-B6) whose `src` names a project file that no file of the public directory
//!   (`publicDir`, `public` by default) shadows at that URL path (Vite serves the public one,
//!   unbundled). Not when the config names an `appType` other than `spa`/`mpa`,
//!   `server.middlewareMode`, an `environments.client`, client build inputs
//!   (`build.rollupOptions`/`rolldownOptions` with `input`, `build.ssr` unset or `false`), or a
//!   `publicDir` not written as a string or `false`.
//! - **The server build**: the SSR entries the config names, relative to the app's directory:
//!   `build.ssr: "<entry>"`; `build.ssr: true` with `build.rollupOptions.input` (or
//!   `rolldownOptions.input`) a string, an array of strings or an object of strings; and the
//!   same under `environments.ssr.build` (Vite 6 and later). An entry counts only when it calls
//!   `renderToString` or `renderToStream` imported from `@solidjs/web` where its evaluation
//!   runs the call, or in the own body of a function it exports (the server calls it per
//!   request: the premise, which also takes a call anywhere in that body, a branch included,
//!   for one the requests run); a call in any other function proves nothing. Unknown when the
//!   config moves Solid's resolution on the server (`ssr.resolve`, `environments.ssr.resolve`).
//!   An SSR entry given only on the command line (`vite build --ssr <entry>`) or by a custom
//!   server (`ssrLoadModule`) is not read.
//!
//! Test files (`solid_semantic::host::test_module`) never ask (`Unbuilt::TestRunner`). The Vite
//! plugin needs none of this: its compiles know their environment (a `dom` compile is the
//! client build, an `ssr` compile the server build), and both rules run there.
//!
//! What the answers were read from beyond the project's modules (each app directory's config
//! names, `package.json` and `index.html`, its public directory) is kept ([`Builds::reads`]):
//! a host passes a file created, edited or removed there to `crate::Project::disk_changed`,
//! which computes the fact again and settles its readers again (the command line's `--watch`
//! and the language server pass every path outside the modules they hold; the server watches
//! `*.html` for it).
//!
//! # Propagation
//!
//! From the entries, through every import a module keeps in every bundler: a static import or a
//! value re-export, or a literal dynamic `import()` the module's evaluation runs
//! unconditionally (a top-level statement's or declarator's whole value: the target joins the
//! same build; one in a function, a callback, a handler, `lazy(() => import(…))` or a branch
//! is not proven to run), that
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
//!   is evaluated when the module before it is (a kept import, or a dynamic import the module's
//!   own evaluation runs), with the target every host names;
//! - "client-only" or "server-only" is never claimed (above), so no unknown edge can make a
//!   claim wrong: it only leaves its target unknown.
//!
//! # Per-request render
//!
//! [`Builds::rendered`] answers, for an exported function, whether a server build renders it
//! for each request (`solid_check`'s `Ask::Rendered`, asked by
//! `solid/no-module-scope-reactive-primitive`, #147). Yes only on a chain of rendered tags from
//! an SSR entry's per-request handler, each read by `rendered::rendered` (its documentation
//! holds the details):
//!
//! - **The roots**: in a server entry (*Entries*), its one exported function that calls
//!   `renderToString` or `renderToStream` (resolved through the module's scopes), exported as
//!   `render` or as the default export, and its render calls a run reaches (not after a
//!   `return`, not under a constant-false test or an environment guard: `typeof window`,
//!   `isServer`; a branch some requests take counts), with a function written in place: the
//!   tags that function's returned tree renders. The server calls that export per request (the
//!   premise #139 states). None when the entry also renders at its top level (once per
//!   process: audit 3's g3 FP-2), or exports another function that renders, or names its one
//!   rendering export otherwise.
//! - **A rendered tag** is one a run of its function evaluates: the returned tree's root, and
//!   the element children of a native element (not a void one: the server drops them) or a
//!   fragment in it, from a body that returns that tree on every run. Never a branch, a
//!   component's children, an attribute value. A tag
//!   names an import (`import App from`, `import { App } from`): that module's export of that
//!   name, an exported function (a declaration, a `const` bound to one, a default export of
//!   either, through an export list; never a binding something assigns, never a re-export),
//!   which is rendered, and its own rendered tags in turn.
//! - **The edges** are the walk's (*Propagation*): a kept static import naming one project file
//!   under every host, outside `node_modules`, not into a `"use server"` module.
//!
//! The answer is keyed by the function's node span, which the checks' question carries
//! (`solid_semantic::calls::FnInfo::span`). Anything else is unknown, never no: a module the
//! server build only loads (audit 3's g3 FP-1, a constant read from it), a component rendered
//! through a local component, a namespace member or a `<Dynamic>`, an export no tag reaches.
//!
//! # Cost
//!
//! One walk of the graph per build per app (linear in the edges: each module expanded once per
//! build), the files' paths matched once to find the apps, one parse of each app's config and
//! SSR entries, one parse of its `index.html`, and a few small reads on disk per app (its
//! `package.json`, the config names' existence, the public files the page's scripts name).
//! The per-request walk reads each module on a rendered chain once (one parse, one scope
//! build), and keeps what it read by the module's text across computations (`RenderCache`: an
//! edit re-reads only what it changed); it expands each distinct function once (one exported
//! under many names is one), and maps each such module's specifiers to their files in one pass
//! over its imports.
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

pub mod compile;
mod owned;
pub mod page;
mod rendered;

/// Which builds are proven to load each module ([`Builds::answer`]), and which exported
/// functions a server build renders per request ([`Builds::rendered`]).
#[derive(Debug, Default)]
pub struct Builds {
    client: FxHashSet<FileId>,
    server: FxHashSet<FileId>,
    /// The exported functions (by module and the function node's span) a server build's
    /// per-request render renders (see the module documentation, *Per-request render*).
    rendered: FxHashSet<(FileId, solid_kernel::Span)>,
    /// The components (by module and the function node's span) every invocation in the
    /// program runs as Solid renders them, reached from a root ([`owned`], review 3 of lane B,
    /// B6).
    owned: FxHashSet<(FileId, solid_kernel::Span)>,
    /// The components every invocation of which runs where Solid's owned-scope guard stands
    /// down, or with no owner ([`owned`]'s refutation allow-list, review 9 of lane B).
    refuted: FxHashSet<(FileId, solid_kernel::Span)>,
    /// The paths outside the project's modules the answers were read from (each app's config
    /// names, `package.json`, `index.html`), and the public directories whose files shadow a
    /// page's scripts: a change there may move an answer ([`Builds::reads`]).
    inputs: FxHashSet<String>,
    public: Vec<String>,
}

impl Builds {
    /// Whether a file created, edited or removed at `path` (normalized) may move an answer: one
    /// the answers were read from, or one in an app's public directory.
    pub fn reads(&self, path: &str) -> bool {
        self.inputs.contains(path)
            || self.public.iter().any(|directory| {
                path.strip_prefix(directory.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
            })
    }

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

    /// [`Answer::Yes`] when a server build renders, per request, the function `file` exports
    /// whose node spans `span` (see the module documentation, *Per-request render*);
    /// [`Answer::Unknown`] otherwise (never no).
    pub fn rendered(&self, file: FileId, span: solid_kernel::Span) -> Answer {
        if self.rendered.contains(&(file, span)) {
            Answer::Yes
        } else {
            Answer::Unknown
        }
    }

    /// The owned components `file` declares ([`Builds::owned`]): their function nodes' spans,
    /// in source order.
    pub fn owned_in(&self, file: FileId) -> Vec<solid_kernel::Span> {
        Self::spans_in(&self.owned, file)
    }

    /// The refuted components `file` declares ([`Builds::owned`]'s no), as
    /// [`Builds::owned_in`].
    pub fn refuted_in(&self, file: FileId) -> Vec<solid_kernel::Span> {
        Self::spans_in(&self.refuted, file)
    }

    fn spans_in(
        set: &FxHashSet<(FileId, solid_kernel::Span)>,
        file: FileId,
    ) -> Vec<solid_kernel::Span> {
        let mut spans: Vec<solid_kernel::Span> = set
            .iter()
            .filter(|(owner, _)| *owner == file)
            .map(|(_, span)| *span)
            .collect();
        spans.sort_by_key(|span| (span.start, span.end));
        spans
    }

    /// [`Answer::Yes`] when every invocation in the program of the component `file` declares
    /// at `span` (its function node) is Solid's `createComponent`, owned, and one is reached
    /// from a root ([`owned`]); [`Answer::No`] when every invocation is from [`owned`]'s
    /// refutation allow-list (in a cleanup, in a ref callback, a plain call with no owner, or
    /// none); [`Answer::Unknown`] otherwise, `main`'s answer (review 9 of lane B: see
    /// [`owned`]'s invariant).
    pub fn owned(&self, file: FileId, span: solid_kernel::Span) -> Answer {
        if self.owned.contains(&(file, span)) {
            Answer::Yes
        } else if self.refuted.contains(&(file, span)) {
            Answer::No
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
    /// The config attests Vite's `import.meta.env` flags (`RenderConfig::vite_env`).
    vite_env: bool,
    /// Every client entry of the page runs after Solid's hydration script defined `_$HY`
    /// (review 6 of lane B, R6-F2: `solid_html::page::RunningScript::hydration`).
    hydrated: bool,
    /// Every client entry is a deferred module script of the app's one page (no `async`
    /// anywhere in it): its static imports all run before the page's `DOMContentLoaded` and
    /// `load` events (review 10 of lane B, B2).
    eager: bool,
    /// The app's directory, where its `package.json` publishes nothing (no `exports`, `main`,
    /// `module`, `browser` or `bin`): its modules have no consumer outside the project, so the
    /// owned walk may refute a component of theirs (review 9 of lane B). `None`: a package
    /// others may import. Review 10 of lane B, B4: also `None` where the page may load a module
    /// the walk does not read whole (an inline or classic script, a script that is no file of
    /// the project, another HTML page, an import map or a script of an unknown type).
    private: Option<String>,
    /// Review 10 of lane B, B8: a Babel configuration may compile the app (a `babel.config.*`
    /// or `.babelrc*` in its directory, an ancestor or a loaded module's directory, ignored or
    /// not; a manifest's `babel` key; the Vite config naming Babel): its components are neither
    /// owned nor refuted, `main`'s answer.
    babel: bool,
    /// Review 11 of lane B, B5 and B7: the page may load code the walk cannot enumerate as the
    /// browser runs it (a module script Vite ignores, a symlinked page, a `<base>` element, a
    /// script URL with a query): as for [`Entries::babel`], its components are neither owned
    /// nor refuted, `main`'s answer.
    unread_page: bool,
}

/// The fact for the project: each app's entries ([`apps`]), then a walk per build.
pub(crate) fn compute<'f, R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: impl Fn(FileId) -> FileFacts<'f>,
    cache: &std::sync::Mutex<RenderCache>,
) -> Builds {
    let mut builds = Builds::default();
    let mut walk = Walk {
        graph,
        facts: &facts,
        cache,
        one_files: FxHashMap::default(),
    };
    let mut modules = Modules::default();
    // The modules whose every app attests Vite's `import.meta.env` flags (the owned walk's
    // constants, `owned::Module::vite_env`).
    let mut vite_env: FxHashSet<FileId> = FxHashSet::default();
    let mut not_vite_env: FxHashSet<FileId> = FxHashSet::default();
    // The modules every page loading them hydrates (R6-F2: `hydrate` a root there).
    let mut hydrated: FxHashSet<FileId> = FxHashSet::default();
    let mut not_hydrated: FxHashSet<FileId> = FxHashSet::default();
    // The modules a component of which the owned walk may refute (review 9 of lane B): loaded
    // by a private app's page, under its directory, and by no published package's.
    let mut refutable: FxHashSet<FileId> = FxHashSet::default();
    let mut published: FxHashSet<FileId> = FxHashSet::default();
    // Review 10 of lane B, B8: the modules a Babel configuration may compile.
    let mut babel: FxHashSet<FileId> = FxHashSet::default();
    // Review 10 of lane B, B2: the modules some page loads before its `load` event.
    let mut eager: FxHashSet<FileId> = FxHashSet::default();
    for app in apps(graph, &facts, &mut builds) {
        let mut loaded = FxHashSet::default();
        walk.closure(&app.client, Build::Client, &mut loaded);
        // Review 10 of lane B, B2: what the page's module scripts load before its
        // `DOMContentLoaded` (their static imports, no `import()`).
        if app.eager {
            walk.closure_of(&app.client, Build::Client, false, &mut eager);
        }
        // Review 10 of lane B, B4: a test runner's module the page loads is read for its
        // references alone; and a Babel configuration beside a loaded module (B8).
        let page_tests = loaded.iter().any(|file| {
            graph
                .path(*file)
                .is_some_and(solid_semantic::host::test_module)
        });
        let babel_near = app.babel
            || app.unread_page
            || loaded.iter().any(|file| {
                graph.path(*file).is_some_and(|path| {
                    !path.split('/').any(|segment| segment == "node_modules")
                        && babel_beside(graph, path)
                })
            });
        if babel_near {
            babel.extend(loaded.iter().copied());
        }
        let private = app.private.as_ref().filter(|_| !babel_near && !page_tests);
        match private {
            Some(directory) => refutable.extend(loaded.iter().copied().filter(|file| {
                graph.path(*file).is_some_and(|path| {
                    path.strip_prefix(directory.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
                        && !path.split('/').any(|segment| segment == "node_modules")
                })
            })),
            None => published.extend(loaded.iter().copied()),
        }
        if app.vite_env {
            vite_env.extend(loaded.iter().copied());
        } else {
            not_vite_env.extend(loaded.iter().copied());
        }
        if app.hydrated {
            hydrated.extend(loaded.iter().copied());
        } else {
            not_hydrated.extend(loaded.iter().copied());
        }
        builds.client.extend(loaded);
        walk.closure(&app.server, Build::Server, &mut builds.server);
        walk.rendered(&app.server, &mut modules, &mut builds.rendered);
    }
    vite_env.retain(|file| !not_vite_env.contains(file));
    hydrated.retain(|file| !not_hydrated.contains(file));
    refutable.retain(|file| !published.contains(file) && !babel.contains(file));
    let client_native: FxHashSet<FileId> = builds
        .client
        .iter()
        .copied()
        .filter(|file| !babel.contains(file))
        .collect();
    let owned::Computed {
        owned,
        refuted,
        loaded: lazy_loaded,
    } = owned::compute(
        graph,
        &facts,
        &mut |file, path, text, vite_env, hydrated, eager| {
            let digest = (xxhash_rust::xxh3::xxh3_64(text.as_bytes())
                ^ xxhash_rust::xxh3::xxh3_64(path.as_bytes()).rotate_left(1))
            .wrapping_add(
                u64::from(vite_env) | (u64::from(hydrated) << 1) | (u64::from(eager) << 2),
            );
            let mut cache = cache.lock().unwrap_or_else(|poison| poison.into_inner());
            if let Some((known, answer)) = cache.1.get(&file)
                && *known == digest
            {
                return answer.clone();
            }
            let answer =
                owned::read_module(path, text, vite_env, hydrated, eager).map(std::sync::Arc::new);
            cache.1.insert(file, (digest, answer.clone()));
            answer
        },
        &mut |importer, specifier, target| walk.names(importer, specifier, target),
        &client_native,
        &vite_env,
        &hydrated,
        &eager,
        &refutable,
    );
    builds.owned = owned
        .into_iter()
        .filter(|(file, _)| !babel.contains(file))
        .collect();
    builds.refuted = refuted
        .into_iter()
        .filter(|(file, _)| !babel.contains(file))
        .collect();
    // Review 5 of lane B, R5-F2: a `lazy` wrapper the owned walk proves rendered from a root
    // of the client build loads its module there (`lazy`'s `import()` runs as it renders).
    walk.closure(&lazy_loaded, Build::Client, &mut builds.client);
    builds
}

/// What the per-request walk read of each module, once per computation: what it renders
/// ([`rendered::rendered`]; `None` when it was not read or does not parse), and the file each
/// of its specifiers names through a followed edge.
#[derive(Default)]
struct Modules {
    rendered: FxHashMap<FileId, Option<std::sync::Arc<rendered::Rendered>>>,
    edges: FxHashMap<FileId, FxHashMap<String, Option<FileId>>>,
}

/// What [`rendered::rendered`] read of each module, kept across computations of the fact (the
/// project keeps one, [`crate::Project::builds`]): by file, with a digest of its path and text,
/// so an edit elsewhere (which drops the fact) does not parse the render chain again. The
/// second map keeps, the same way, what [`owned::read_module`] read of each module.
#[derive(Default)]
pub(crate) struct RenderCache(
    FxHashMap<FileId, (u64, Option<std::sync::Arc<rendered::Rendered>>)>,
    FxHashMap<FileId, (u64, Option<std::sync::Arc<owned::Reading>>)>,
);

impl std::fmt::Debug for RenderCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderCache")
            .field("rendered", &self.0.len())
            .field("owned", &self.1.len())
            .finish()
    }
}

/// The walk from a build's entries (see the module documentation, *Propagation*).
struct Walk<'w, R, F> {
    graph: &'w ModuleGraph<R>,
    facts: &'w F,
    cache: &'w std::sync::Mutex<RenderCache>,
    /// [`crate::resolve::one_file`] per alias target, asked on disk once per computation.
    one_files: FxHashMap<String, Option<String>>,
}

impl<'f, R: Resolver, F: Fn(FileId) -> FileFacts<'f>> Walk<'_, R, F> {
    /// Adds to `loaded` every module `entries` reach for `build` (the client build does not
    /// enter a `"use server"` module).
    fn closure(&mut self, entries: &[FileId], build: Build, loaded: &mut FxHashSet<FileId>) {
        self.closure_of(entries, build, true, loaded);
    }

    /// [`Walk::closure`], through `import()` too when `dynamic`.
    fn closure_of(
        &mut self,
        entries: &[FileId],
        build: Build,
        dynamic: bool,
        loaded: &mut FxHashSet<FileId>,
    ) {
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
                    || !(matches!(record.kind, ImportKind::Import | ImportKind::ReExport)
                        || (dynamic && record.kind == ImportKind::Dynamic))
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

    /// Adds to `rendered` every exported function the per-request handlers of the server
    /// `entries` render, through component tags over followed edges (see the module
    /// documentation, *Per-request render*).
    fn rendered(
        &mut self,
        entries: &[FileId],
        modules: &mut Modules,
        rendered: &mut FxHashSet<(FileId, solid_kernel::Span)>,
    ) {
        // `None`: the entry's handlers; else the export by that name.
        let mut stack: Vec<(FileId, Option<String>)> =
            entries.iter().map(|&entry| (entry, None)).collect();
        // Each module's handlers, and each of its functions (by index), expanded once: one
        // function exported under many names is one function.
        let mut seen: FxHashSet<(FileId, Option<usize>)> = FxHashSet::default();
        while let Some((file, export)) = stack.pop() {
            solid_kernel::work::tick();
            let Some(module) = self.module(file, modules) else {
                continue;
            };
            let index = match &export {
                None => None,
                Some(name) => match module.exports.get(name) {
                    Some(&index) => Some(index),
                    None => continue,
                },
            };
            if !seen.insert((file, index)) {
                continue;
            }
            let tags = match index {
                None => &module.handlers,
                Some(index) => {
                    let (span, tags) = &module.functions[index];
                    rendered.insert((file, *span));
                    tags
                }
            };
            if tags.is_empty() {
                continue;
            }
            let edges = modules
                .edges
                .entry(file)
                .or_insert_with(|| self.edges(file));
            for tag in tags {
                solid_kernel::work::tick();
                if let Some(&Some(next)) = edges.get(&tag.specifier) {
                    stack.push((next, Some(tag.imported.clone())));
                }
            }
        }
    }

    /// What `file` renders ([`rendered::rendered`]), read once per computation, and across
    /// computations while its text stays the same ([`RenderCache`]); `None` for a package's
    /// module, a `"use server"` module (its exports are server functions), or one that does
    /// not read or parse.
    fn module(
        &self,
        file: FileId,
        modules: &mut Modules,
    ) -> Option<std::sync::Arc<rendered::Rendered>> {
        if let Some(known) = modules.rendered.get(&file) {
            return known.clone();
        }
        let graph = self.graph;
        let facts = self.facts;
        let read = || {
            let path = graph.path(file)?;
            if path.split('/').any(|segment| segment == "node_modules")
                || facts(file).summary.is_some_and(Summary::server)
            {
                return None;
            }
            let text = read(graph, facts, path)?;
            let digest = xxhash_rust::xxh3::xxh3_64(text.as_bytes())
                ^ xxhash_rust::xxh3::xxh3_64(path.as_bytes()).rotate_left(1);
            let mut cache = self
                .cache
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if let Some((known, answer)) = cache.0.get(&file)
                && *known == digest
            {
                return answer.clone();
            }
            let answer = rendered::rendered(path, &text).map(std::sync::Arc::new);
            cache.0.insert(file, (digest, answer.clone()));
            answer
        };
        let answer = read();
        modules.rendered.insert(file, answer.clone());
        answer
    }

    /// The project file each static import specifier of `file` names through an edge the walk
    /// follows (kept, naming one file under every host, not under `node_modules`): `None` for
    /// a specifier one of whose imports is no such edge, or whose imports name two files. One
    /// pass over the file's imports.
    fn edges(&mut self, file: FileId) -> FxHashMap<String, Option<FileId>> {
        let mut edges: FxHashMap<String, Option<FileId>> = FxHashMap::default();
        let Some(path) = self.graph.path(file) else {
            return edges;
        };
        let facts = (self.facts)(file);
        let imports: Vec<_> = self.graph.imports(file).collect();
        // The liveness is the scan of the same text, so the lists match; else none is kept.
        if facts.live_imports.len() != imports.len() {
            return edges;
        }
        for ((record, target), &live) in imports.into_iter().zip(facts.live_imports) {
            solid_kernel::work::tick();
            if record.kind != ImportKind::Import {
                continue;
            }
            let next = match target {
                Target::File(next)
                    if live
                        && self.graph.path(next).is_some_and(|next| {
                            !next.split('/').any(|segment| segment == "node_modules")
                        })
                        && self.names(path, &record.specifier, next) =>
                {
                    Some(next)
                }
                _ => None,
            };
            edges
                .entry(record.specifier.clone())
                .and_modify(|found| {
                    if *found != next {
                        *found = None;
                    }
                })
                .or_insert(next);
        }
        edges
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

/// The names Vite looks for its config under, in its order (`DEFAULT_CONFIG_FILES`): it loads
/// the first that exists.
const VITE_CONFIG_NAMES: [&str; 6] = [
    "vite.config.js",
    "vite.config.mjs",
    "vite.config.ts",
    "vite.config.cjs",
    "vite.config.mts",
    "vite.config.cts",
];

/// The Vite apps the project's configuration proves, with their entries (see the module
/// documentation, *Entries*). A directory with more than one config name is none: which one a
/// command reads depends on its flags, and Vite's own pick is the first, whatever the others
/// say.
fn apps<'f, R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: &impl Fn(FileId) -> FileFacts<'f>,
    builds: &mut Builds,
) -> Vec<Entries> {
    let mut directories: Vec<String> = Vec::new();
    for file in graph.files() {
        solid_kernel::work::tick();
        let Some(path) = graph.path(file) else {
            continue;
        };
        let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
        if VITE_CONFIG_NAMES.contains(&name) {
            directories.push(directory.to_owned());
        }
    }
    directories.sort_unstable();
    directories.dedup();
    directories
        .iter()
        .filter_map(|directory| {
            // What the answers read here, whatever they are (a file created there may move
            // them).
            builds.inputs.extend(
                VITE_CONFIG_NAMES
                    .iter()
                    .map(|name| format!("{directory}/{name}"))
                    .chain(
                        ["package.json", "index.html"].map(|name| format!("{directory}/{name}")),
                    ),
            );
            let mut configs = VITE_CONFIG_NAMES.iter().filter_map(|name| {
                let path = format!("{directory}/{name}");
                (graph.file(&path).is_some() || graph.resolver().exists_beyond_project(&path))
                    .then_some(path)
            });
            let config = configs.next()?;
            if configs.next().is_some() {
                return None;
            }
            vite_app(graph, facts, directory, &config, &mut builds.public)
        })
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

/// A Vite app at `directory`, configured by the file at `config` (see the module documentation,
/// *Entries*).
fn vite_app<'f, R: Resolver>(
    graph: &ModuleGraph<R>,
    facts: &impl Fn(FileId) -> FileFacts<'f>,
    directory: &str,
    config: &str,
    public_dirs: &mut Vec<String>,
) -> Option<Entries> {
    let text = read(graph, facts, config)?;
    let package = manifest(graph, facts, directory)?;
    let published = ["exports", "main", "module", "browser", "bin"]
        .iter()
        .any(|field| package.get(field).is_some());
    // Vite's root is the directory it runs in: proven this one when the package's scripts run
    // it here, with no other root or config (`Resolver::vite_runs`, read as a shell splits
    // them). A command-line `--ssr` replaces the config's `build.ssr`.
    let crate::resolve::ViteRuns::Here {
        ssr: ssr_on_command_line,
    } = graph.resolver().vite_runs(directory)
    else {
        return None;
    };
    let mut proven = vite_config(config, &text)?;
    if ssr_on_command_line {
        proven.ssr = None;
    }
    let in_app = |source: &str| {
        let mut path = String::new();
        crate::resolve::normalize_into(&mut path, &[directory, source.trim_start_matches('/')]);
        path
    };
    // Review 10 of lane B, B8: any Babel configuration of the app (its Vite config naming
    // Babel, a manifest's `babel`, a config file here or above).
    let babel = text.contains("babel")
        || package.get("babel").is_some()
        || babel_beside(graph, &format!("{directory}/package.json"));
    let mut entries = Entries {
        vite_env: compile::compile(config, &text).is_some_and(|compile| {
            compile.render.vite_env == solid_semantic::host::Known::Known(true)
        }),
        private: (!published && !babel).then(|| directory.to_owned()),
        babel,
        ..Entries::default()
    };
    if let Some(public) = proven.page {
        if let Some(public) = &public {
            public_dirs.push(in_app(public).trim_end_matches('/').to_owned());
        }
        let html = read(graph, facts, &format!("{directory}/index.html"));
        let scripts = html
            .as_deref()
            // What the browser runs, of what Vite reads (R5-B6: a `<template>`'s or a
            // `<noscript>`'s script is bundled and never runs).
            .map(solid_html::page::running_module_scripts)
            .unwrap_or_default();
        entries.hydrated = !scripts.is_empty() && scripts.iter().all(|script| script.hydration);
        // Review 10 of lane B, B4: the page is walked whole only where it is the app's one HTML
        // page and every script it runs is a module script that is a file of the project
        // (checked below), Solid's hydration script, or data.
        let one_page = graph
            .resolver()
            .html_pages(directory)
            .is_some_and(|pages| pages.len() == 1 && pages[0] == format!("{directory}/index.html"));
        let page_whole = one_page
            && html.as_deref().is_some_and(|html| {
                solid_html::page::page_scripts(html)
                    .iter()
                    .all(|script| match script {
                        solid_html::page::PageScript::Module {
                            source: Some(_), ..
                        }
                        | solid_html::page::PageScript::Data => true,
                        solid_html::page::PageScript::Classic { source: None, code } => {
                            solid_html::page::hydration_script(code)
                        }
                        _ => false,
                    })
            });
        // Review 11 of lane B, B5 and B7: one script set for the page and the graph. A module
        // script the browser runs but Vite does not read (`vite-ignore`), another page that is
        // a symlink (Vite serves the file it names, whatever its extension), a `<base>` element
        // (it moves every relative URL) or a script URL with a query (`?raw`, `?url`: the file
        // is not what runs) leaves the page's code unenumerated.
        let unread_page = html.as_deref().is_some_and(|html| {
            let mut browser: Vec<String> = solid_html::page::page_scripts(html)
                .into_iter()
                .filter_map(|script| match script {
                    solid_html::page::PageScript::Module {
                        source: Some(source),
                        ..
                    } => Some(source),
                    _ => None,
                })
                .collect();
            let mut vite: Vec<String> = solid_html::page::running_module_scripts(html)
                .into_iter()
                .map(|script| script.source)
                .collect();
            browser.sort();
            vite.sort();
            browser != vite
                || browser.iter().any(|source| source.contains('?'))
                || base_element(html)
        }) || graph.resolver().html_pages(directory).is_some_and(|pages| {
            pages.iter().any(|page| {
                std::fs::symlink_metadata(page).is_ok_and(|metadata| metadata.is_symlink())
            })
        });
        if unread_page {
            entries.unread_page = true;
            entries.private = None;
        }
        if !page_whole {
            entries.private = None;
        }
        entries.eager = page_whole && html.as_deref().is_some_and(|html| !html.contains("async"));
        for source in scripts.into_iter().map(|script| script.source) {
            // A URL path from the page's directory (Vite's root); no other origin.
            if source.contains("://") || source.starts_with("//") {
                entries.private = None;
                continue;
            }
            let source = source.split(['?', '#']).next().unwrap_or("");
            // A file of the public directory at that URL path is what Vite serves (and leaves
            // unbundled): the project's file there is never loaded.
            if let Some(public) = &public {
                let shadow = in_app(&format!("{public}/{}", source.trim_start_matches('/')));
                if graph.file(&shadow).is_some() || graph.resolver().exists_beyond_project(&shadow)
                {
                    entries.private = None;
                    continue;
                }
            }
            match graph.file(&in_app(source)) {
                Some(file) => entries.client.push(file),
                // Review 10 of lane B, B4: a script the walk does not hold (a `.mjs`, a
                // generated file) may render any component.
                None => entries.private = None,
            }
        }
    }
    for source in proven.ssr.iter().flatten() {
        if let Some(file) = graph.file(&in_app(source))
            && graph
                .path(file)
                .and_then(|path| Some((path, read(graph, facts, path)?)))
                .is_some_and(|(path, text)| renders(path, &text))
        {
            entries.server.push(file);
        }
    }
    (!entries.client.is_empty() || !entries.server.is_empty()).then_some(entries)
}

/// Whether `html` may hold a `<base>` element (review 11 of lane B, B7: any tag so named, in any
/// case; a mention in a comment or a script's text only withholds the owned answers).
fn base_element(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    lower.match_indices("<base").any(|(at, _)| {
        lower[at + 5..]
            .chars()
            .next()
            .is_none_or(|next| next.is_ascii_whitespace() || next == '>' || next == '/')
    })
}

/// Whether a Babel configuration file sits in the directory of the file at `path` or above it
/// (review 10 of lane B, B8: `compile::BABEL_DATA_CONFIGS`, on disk whether ignored or not).
fn babel_beside<R: Resolver>(graph: &ModuleGraph<R>, path: &str) -> bool {
    let mut directory = path.rsplit_once('/').map_or("", |(directory, _)| directory);
    loop {
        solid_kernel::work::tick();
        if compile::BABEL_DATA_CONFIGS.iter().any(|name| {
            let candidate = format!("{directory}/{name}");
            graph.file(&candidate).is_some() || graph.resolver().exists_beyond_project(&candidate)
        }) {
            return true;
        }
        match directory.rsplit_once('/') {
            Some((parent, _)) => directory = parent,
            None => return false,
        }
    }
}

/// What a Vite config proves ([`vite_config`]).
#[derive(Debug, Default, PartialEq, Eq)]
struct ViteConfig {
    /// The app's `index.html` is the page Vite serves the client build from: `Some` with the
    /// public directory (relative to the root; `None` inside when there is none), whose files
    /// Vite serves at their path before any other.
    page: Option<Option<String>>,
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

/// The Solid specifiers a bundler's alias may redirect.
const SOLID_SPECIFIERS: [&str; 3] = ["solid-js", "@solidjs/web", "@solidjs/signals"];

/// The plugins whose presence leaves the page and the builds' entries as written: Solid's own
/// (they only add scripts to the page: `transformIndexHtml` injects the diagnostics bridge and
/// the performance tracks), `vite-tsconfig-paths` (the `paths` the project's resolver reads
/// already) and Tailwind's (styles only). Any other plugin may rewrite the page, add entries or
/// redirect imports.
const KNOWN_PLUGINS: [&str; 5] = [
    "@solidjs/vite-plugin",
    "vite-plugin-solid",
    "@yumemi-thomas/solid-toolchain-vite-plugin",
    "vite-tsconfig-paths",
    "@tailwindcss/vite",
];

/// Solid's plugins (their `transformIndexHtml` only injects scripts: the diagnostics bridge,
/// the performance tracks), whose options may move the page (`start` replaces `index.html` with
/// its own client entry and sets `appType: "custom"`), add entries (`serverFunctions`, `env`,
/// `frontends`) or be start mode's (`css`).
const SOLID_PLUGINS: [&str; 3] = [
    "@solidjs/vite-plugin",
    "vite-plugin-solid",
    "@yumemi-thomas/solid-toolchain-vite-plugin",
];

/// The options of Solid's plugins known to leave the page and the entries as they are: how it
/// compiles (`ssr` without `start` keeps `index.html` the client's input), filters, checks.
const SOLID_PLUGIN_OPTIONS: [&str; 15] = [
    "include",
    "exclude",
    "dev",
    "hot",
    "ssr",
    "observe",
    "diagnostics",
    "performanceTracks",
    "compiler",
    "extensions",
    "babel",
    "solid",
    "refresh",
    "checks",
    "hmrFacts",
];

/// Whether `expression` is plain data written in place: a literal, or an array or object
/// literal of plain data with static keys (no spread, no computed key, no method, no call).
fn plain_data(expression: &Expression<'_>) -> bool {
    solid_kernel::work::tick();
    match expression.without_parentheses() {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::RegExpLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        Expression::ArrayExpression(array) => array.elements.iter().all(|element| match element {
            ArrayExpressionElement::SpreadElement(_) | ArrayExpressionElement::Elision(_) => false,
            element => plain_data(element.to_expression()),
        }),
        Expression::ObjectExpression(object) => object.properties.iter().all(|item| match item {
            ObjectPropertyKind::ObjectProperty(item) => {
                key_name(&item.key).is_ok() && plain_data(&item.value)
            }
            _ => false,
        }),
        _ => false,
    }
}

/// Whether a plugin call (its factory imported from `source`, called with `arguments`) leaves
/// the page and the builds' entries as written: a known plugin called with no argument, or
/// Solid's with one object literal of plain data whose keys are all
/// [`SOLID_PLUGIN_OPTIONS`] (so no `start`, whatever its value: a spread or a variable could
/// hide one). Any other argument, of any plugin, may say anything.
fn known_plugin(source: &str, arguments: &[oxc_ast::ast::Argument<'_>]) -> bool {
    if !KNOWN_PLUGINS.contains(&source) {
        return false;
    }
    match arguments {
        [] => true,
        [options] if SOLID_PLUGINS.contains(&source) => match options.as_expression() {
            Some(Expression::ObjectExpression(options)) => {
                options.properties.iter().all(|item| match item {
                    ObjectPropertyKind::ObjectProperty(item) => {
                        matches!(key_name(&item.key), Ok(Some(key)) if SOLID_PLUGIN_OPTIONS.contains(&key))
                            && plain_data(&item.value)
                    }
                    _ => false,
                })
            }
            _ => false,
        },
        _ => false,
    }
}

/// Whether `specifier` is one an alias keyed `find` (Vite's string match: the whole specifier,
/// or a prefix followed by `/`) redirects.
fn alias_matches(find: &str, specifier: &str) -> bool {
    specifier == find
        || specifier
            .strip_prefix(find)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether a `resolve` object leaves every build's resolution of Solid's packages and of the
/// project's relative imports as Vite's defaults: only `alias` (string keys, or `find` strings,
/// none matching a Solid specifier), `dedupe`, and `tsconfigPaths` as a boolean literal (Vite
/// then resolves the tsconfig's `paths` as the project's resolver does; a path remapping
/// Solid's own packages is no ordinary project, the owner's ruling of 2026-12-10).
fn resolve_clear(resolve: &ObjectExpression<'_>) -> bool {
    resolve.properties.iter().all(|item| {
        solid_kernel::work::tick();
        let ObjectPropertyKind::ObjectProperty(item) = item else {
            return false;
        };
        match key_name(&item.key) {
            Ok(Some("dedupe")) => true,
            Ok(Some("tsconfigPaths")) => {
                matches!(
                    item.value.without_parentheses(),
                    Expression::BooleanLiteral(_)
                )
            }
            Ok(Some("alias")) => {
                let clear = |find: &str| {
                    !SOLID_SPECIFIERS
                        .iter()
                        .any(|specifier| alias_matches(find, specifier))
                };
                match item.value.without_parentheses() {
                    Expression::ObjectExpression(aliases) => {
                        aliases.properties.iter().all(|alias| match alias {
                            ObjectPropertyKind::ObjectProperty(alias) => {
                                matches!(key_name(&alias.key), Ok(Some(find)) if clear(find))
                            }
                            _ => false,
                        })
                    }
                    Expression::ArrayExpression(aliases) => {
                        aliases.elements.iter().all(|alias| match alias {
                            ArrayExpressionElement::ObjectExpression(alias) => {
                                matches!(property(alias, "find"), Property::Value(find)
                                    if string(find).is_some_and(clear))
                            }
                            _ => false,
                        })
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    })
}

/// What a Vite config's text exports: its default export's object literal, alone or as the one
/// argument of `defineConfig` imported from `vite`, with the local names of what it imports, by
/// package and imported name.
#[allow(clippy::type_complexity)]
fn config_object<'b, 'a>(
    program: &'b oxc_ast::ast::Program<'a>,
) -> Option<(
    &'b ObjectExpression<'a>,
    FxHashMap<&'b str, (&'b str, &'b str)>,
)> {
    // The local names of what the config imports, by package: `defineConfig` from `vite`, and
    // each plugin factory's package.
    let mut imported: FxHashMap<&str, (&str, &str)> = FxHashMap::default();
    for statement in &program.body {
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        if import.import_kind.is_type() {
            continue;
        }
        let Some(source) = import.source.value.as_str() else {
            continue;
        };
        for specifier in import.specifiers.iter().flatten() {
            match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(named)
                    if !named.import_kind.is_type() =>
                {
                    imported.insert(
                        named.local.name.as_str(),
                        (source, named.imported.name().as_str()),
                    );
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => {
                    imported.insert(default.local.name.as_str(), (source, "default"));
                }
                _ => {}
            }
        }
    }
    let config = program.body.iter().find_map(|statement| {
        let Statement::ExportDefaultDeclaration(export) = statement else {
            return None;
        };
        let expression = export.declaration.as_expression()?.without_parentheses();
        match expression {
            Expression::ObjectExpression(config) => Some(&**config),
            Expression::CallExpression(call)
                if matches!(&call.callee, Expression::Identifier(callee)
                    if imported.get(callee.name.as_str()) == Some(&("vite", "defineConfig"))) =>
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
    Some((config, imported))
}

/// Whether the Vite config at `path` (`text`) passes Solid's compiler an output mode other than
/// the DOM's or the server's: a call of Solid's plugin (imported from one of its packages) in
/// the config's `plugins` array whose options' `solid` object has a `generate` that is not the
/// string `"dom"` or `"ssr"` (`"universal"`, `"dynamic"`, or a value not written as a literal).
/// Then the app's native elements may be a universal renderer's: the checks read
/// [`solid_semantic::host::OutputMode::Universal`], which only silences (`render.generate`
/// unset in `solid-check.json`; [`crate::config::Config::with_vite_output`]). Anything not read
/// (a function config, a spread over the options): `false`.
pub fn declares_universal(path: &str, text: &str) -> bool {
    let allocator = Allocator::default();
    let Ok(source_type) = solid_syntax::source_type(path) else {
        return false;
    };
    let Ok(module) = solid_syntax::parse_source(&allocator, text, source_type) else {
        return false;
    };
    let Some((config, imported)) = config_object(&module.program) else {
        return false;
    };
    let Property::Value(Expression::ArrayExpression(plugins)) = property(config, "plugins") else {
        return false;
    };
    plugins.elements.iter().any(|plugin| {
        solid_kernel::work::tick();
        let ArrayExpressionElement::CallExpression(call) = plugin else {
            return false;
        };
        let Expression::Identifier(callee) = &call.callee else {
            return false;
        };
        if !imported
            .get(callee.name.as_str())
            .is_some_and(|(source, _)| SOLID_PLUGINS.contains(source))
        {
            return false;
        }
        let Some(Expression::ObjectExpression(options)) = call
            .arguments
            .first()
            .and_then(|argument| argument.as_expression())
            .map(Expression::without_parentheses)
        else {
            return false;
        };
        let Property::Value(Expression::ObjectExpression(solid)) = property(options, "solid")
        else {
            return false;
        };
        match property(solid, "generate") {
            Property::Value(generate) => !matches!(string(generate), Some("dom" | "ssr")),
            Property::Absent | Property::Unknown => false,
        }
    })
}

/// [`declares_universal`] for the Vite config Vite reads in `directory` (the first of its
/// default names that exists), read from disk.
pub fn directory_declares_universal(directory: &std::path::Path) -> bool {
    VITE_CONFIG_NAMES
        .iter()
        .map(|name| directory.join(name))
        .find(|path| path.is_file())
        .and_then(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            Some(declares_universal(&path.to_string_lossy(), &text))
        })
        .unwrap_or(false)
}

/// Whether `name` is one of the config names Vite looks for (`vite.config.ts`, …).
pub fn is_vite_config_name(name: &str) -> bool {
    VITE_CONFIG_NAMES.contains(&name)
}

/// What the Vite config at `path` (`text`) proves of its app's entries, read as written (see the
/// module documentation, *Entries*); `None` when its default export is no object literal (or
/// `defineConfig` from `vite` called with one).
fn vite_config(path: &str, text: &str) -> Option<ViteConfig> {
    let allocator = Allocator::default();
    let source_type = solid_syntax::source_type(path).ok()?;
    let module = solid_syntax::parse_source(&allocator, text, source_type).ok()?;
    let (config, imported) = config_object(&module.program)?;
    let mut read = ViteConfig::default();
    // Nothing proven: another root, a resolution of Solid's packages or of the project's
    // imports other than Vite's, a plugin that may rewrite the page or the entries.
    let resolution = match object(config, "resolve") {
        Ok(None) => true,
        Ok(Some(resolve)) => resolve_clear(resolve),
        Err(()) => false,
    };
    let plugins = match property(config, "plugins") {
        Property::Absent => true,
        Property::Value(Expression::ArrayExpression(plugins)) => {
            plugins.elements.iter().all(|plugin| match plugin {
                ArrayExpressionElement::CallExpression(call) => {
                    let Expression::Identifier(callee) = &call.callee else {
                        return false;
                    };
                    let Some((source, _)) = imported.get(callee.name.as_str()) else {
                        return false;
                    };
                    known_plugin(source, &call.arguments)
                }
                _ => false,
            })
        }
        _ => false,
    };
    if !matches!(property(config, "root"), Property::Absent) || !resolution || !plugins {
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
    // `ssr: false` (or absent): `build` is the client's, and its inputs replace the page.
    let client_inputs = match build {
        Ok(None) => false,
        Ok(Some(build)) => {
            let client = match property(build, "ssr") {
                Property::Absent => true,
                Property::Value(Expression::BooleanLiteral(flag)) => !flag.value,
                Property::Value(_) => false,
                Property::Unknown => true,
            };
            client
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
    let public = match property(config, "publicDir") {
        Property::Absent => Some(Some("public".to_owned())),
        Property::Value(Expression::BooleanLiteral(flag)) if !flag.value => Some(None),
        Property::Value(directory) => string(directory).map(|directory| Some(directory.to_owned())),
        Property::Unknown => None,
    };
    if app_type && !middleware && !client_inputs && !client_environment {
        read.page = public;
    }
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
/// `renderToString` or `renderToStream` from `@solidjs/web` and calls the binding where the
/// module's evaluation runs it, or in the own body of a function it exports (the server's
/// handler calls it, per request: the premise). A call in another function (one nothing may
/// call, a callback) proves nothing.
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
        depth: 0,
        found: false,
    };
    for statement in &module.program.body {
        // An exported function: its own body, as if at the top level.
        let exported: Option<Body<'_, '_>> = match statement {
            Statement::ExportDeclaration(export) => match &export.declaration {
                oxc_ast::ast::Declaration::FunctionDeclaration(function) => {
                    function.body.as_deref().map(Body::Function)
                }
                oxc_ast::ast::Declaration::VariableDeclaration(variables)
                    if variables.declarations.len() == 1 =>
                {
                    variables.declarations[0]
                        .init
                        .as_ref()
                        .and_then(|init| function_body(init.without_parentheses()))
                }
                _ => None,
            },
            Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                oxc_ast::ast::ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                    function.body.as_deref().map(Body::Function)
                }
                declaration => declaration
                    .as_expression()
                    .and_then(|expression| function_body(expression.without_parentheses())),
            },
            _ => None,
        };
        match exported {
            Some(Body::Function(body)) => calls.visit_function_body(body),
            Some(Body::Arrow(body)) => calls.visit_arrow_function_body(body),
            None => calls.visit_statement(statement),
        }
        if calls.found {
            return true;
        }
    }
    false
}

/// A function's own body.
enum Body<'b, 'a> {
    Function(&'b oxc_ast::ast::FunctionBody<'a>),
    Arrow(&'b oxc_ast::ast::ArrowFunctionBody<'a>),
}

/// The body of a function or arrow expression.
fn function_body<'b, 'a>(expression: &'b Expression<'a>) -> Option<Body<'b, 'a>> {
    match expression {
        Expression::ArrowFunctionExpression(arrow) => Some(Body::Arrow(&arrow.body)),
        Expression::FunctionExpression(function) => function.body.as_deref().map(Body::Function),
        _ => None,
    }
}

/// [`renders`]' walk: a call of one of `locals` by name, outside any nested function.
struct Calls<'l> {
    locals: &'l [&'l str],
    depth: u32,
    found: bool,
}

impl<'a> Visit<'a> for Calls<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(
        &mut self,
        function: &oxc_ast::ast::Function<'a>,
        flags: oxc_syntax::scope::ScopeFlags,
    ) {
        self.depth += 1;
        oxc_ast_visit::walk::walk_function(self, function, flags);
        self.depth -= 1;
    }

    fn visit_arrow_function_expression(
        &mut self,
        arrow: &oxc_ast::ast::ArrowFunctionExpression<'a>,
    ) {
        self.depth += 1;
        oxc_ast_visit::walk::walk_arrow_function_expression(self, arrow);
        self.depth -= 1;
    }

    fn visit_class(&mut self, class: &oxc_ast::ast::Class<'a>) {
        self.depth += 1;
        oxc_ast_visit::walk::walk_class(self, class);
        self.depth -= 1;
    }

    fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
        if self.depth == 0
            && let Expression::Identifier(callee) = call.callee.without_parentheses()
            && self.locals.contains(&callee.name.as_str())
        {
            self.found = true;
        }
        oxc_ast_visit::walk::walk_call_expression(self, call);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(text: &str) -> Option<ViteConfig> {
        vite_config("/app/vite.config.ts", text)
    }

    fn entries(list: &[&str]) -> Option<Vec<String>> {
        Some(list.iter().map(|entry| (*entry).to_owned()).collect())
    }

    const VITE: &str = "import { defineConfig } from 'vite';\n";

    fn public() -> Option<Option<String>> {
        Some(Some("public".to_owned()))
    }

    #[test]
    fn reads_a_vite_config_as_written() {
        let spa = config(&format!(
            "{VITE}import solid from '@solidjs/vite-plugin';\nexport default defineConfig({{ plugins: [solid()] }});"
        ))
        .unwrap();
        assert_eq!(
            spa,
            ViteConfig {
                page: public(),
                ssr: entries(&[])
            }
        );
        assert_eq!(
            config("export default { build: { ssr: 'src/entry-server.tsx' } };").unwrap(),
            ViteConfig {
                page: public(),
                ssr: entries(&["src/entry-server.tsx"])
            }
        );
        assert_eq!(
            config(&format!("{VITE}export default defineConfig({{ build: {{ ssr: true, rollupOptions: {{ input: {{ server: './src/server.ts' }} }} }} }});")).unwrap(),
            ViteConfig { page: public(), ssr: entries(&["./src/server.ts"]) }
        );
        assert_eq!(
            config("export default { environments: { ssr: { build: { rollupOptions: { input: ['src/a.tsx', 'src/b.tsx'] } } } } };").unwrap(),
            ViteConfig { page: public(), ssr: entries(&["src/a.tsx", "src/b.tsx"]) }
        );
        assert_eq!(
            config("export default { publicDir: false };").unwrap().page,
            Some(None)
        );
        assert_eq!(
            config("export default { publicDir: 'static' };")
                .unwrap()
                .page,
            Some(Some("static".to_owned()))
        );
        // Not read: a function config, a variable, `defineConfig` not Vite's.
        assert_eq!(
            config(&format!(
                "{VITE}export default defineConfig(({{ command }}) => ({{}}));"
            )),
            None
        );
        assert_eq!(config("const c = {}; export default c;"), None);
        assert_eq!(config("export default defineConfig({});"), None);
        assert_eq!(
            config("import { defineConfig } from './mine.js';\nexport default defineConfig({});"),
            None
        );
        // Nothing proven: a spread, an input built elsewhere, Solid's server resolution moved.
        assert_eq!(
            config("export default { ...base, build: { ssr: 'x.ts' } };").unwrap(),
            ViteConfig::default()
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
        // Every build: a top-level `resolve` touching Solid or the project's resolution, a
        // plugin not known to leave the page and the entries, another root.
        for text in [
            "export default { resolve: { alias: { 'solid-js': '/src/shim.js' } }, build: { ssr: 'x.ts' } };",
            "export default { resolve: { alias: { '@solidjs': '/src/shim' } }, build: { ssr: 'x.ts' } };",
            "export default { resolve: { alias: [{ find: /solid/, replacement: 'x' }] }, build: { ssr: 'x.ts' } };",
            "export default { resolve: { alias }, build: { ssr: 'x.ts' } };",
            "export default { resolve: { conditions: ['node'] }, build: { ssr: 'x.ts' } };",
            "export default { resolve: { extensions: ['.ts', '.js'] }, build: { ssr: 'x.ts' } };",
            "import html from 'vite-plugin-html';\nexport default { plugins: [html()], build: { ssr: 'x.ts' } };",
            "export default { plugins: [{ name: 'mine', transformIndexHtml: () => '' }], build: { ssr: 'x.ts' } };",
            "export default { plugins, build: { ssr: 'x.ts' } };",
            "export default { root: 'web', build: { ssr: 'x.ts' } };",
        ] {
            assert_eq!(config(text).unwrap(), ViteConfig::default(), "{text}");
        }
        // An alias clear of Solid's packages, and the known plugins: the same as none.
        assert_eq!(
            config("import paths from 'vite-tsconfig-paths';\nimport solid from 'vite-plugin-solid';\nexport default { plugins: [paths(), solid({ ssr: true })], resolve: { alias: { '~': '/src', 'solid-jsx': 'x' }, dedupe: ['solid-js'] }, build: { ssr: 'x.ts' } };").unwrap(),
            ViteConfig { page: public(), ssr: entries(&["x.ts"]) }
        );
        // The page: not when the config may serve or build another; `ssr: false` is a client
        // build whose inputs replace the page (review B4 `pa`).
        for text in [
            "export default { appType: 'custom' };",
            "export default { server: { middlewareMode: true } };",
            "export default { build: { rollupOptions: { input: 'other.html' } } };",
            "export default { build: { ssr: false, rollupOptions: { input: 'other.html' } } };",
            "export default { environments: { client: {} } };",
            "export default { publicDir: dir };",
        ] {
            assert_eq!(config(text).unwrap().page, None, "{text}");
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
        assert!(renders(
            path,
            "import { renderToString } from '@solidjs/web';\nexport const html = renderToString(() => <App />);"
        ));
        assert!(renders(
            path,
            "import { renderToString } from '@solidjs/web';\nexport default function render() { return renderToString(() => <App />); }"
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
        // Only in a function nothing proves called (review follow-up `ps`), or in a callback.
        assert!(!renders(
            path,
            "import { renderToString } from '@solidjs/web';\nfunction unused() { return renderToString(() => <App />); }\nexport const page = App;"
        ));
        assert!(!renders(
            path,
            "import { renderToString } from '@solidjs/web';\nexport function render() { return () => renderToString(() => <App />); }"
        ));
        assert!(!renders(
            path,
            "import { renderToString } from '@solidjs/web';\nsetTimeout(() => renderToString(() => <App />));"
        ));
    }
}

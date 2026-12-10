//! The Vite dev server's project store (ARCHITECTURE.md D10): a `solid_project::Project` the
//! plugin feeds with the modules Vite transforms, so the cross-module rules
//! (`solid/no-accessor-as-prop`) run in dev and are rechecked for the importers of a module
//! whose summary changed.
//!
//! - **One parse.** [`DevProject::transform_async`] compiles a module as `transformAsync` does
//!   and records it in the store from the compile's own session (`solid_project::Observer`):
//!   its import scan, summary and cross-module uses come from the parse and analysis the
//!   compile makes anyway. The store loads a file itself (`update_async`) only for what no
//!   compile gives it: a module the plugin compiles through another route, one Vite has not
//!   transformed yet that a question needs, an edit no transform picked up.
//! - **Vite's resolution.** The store asks no resolver of its own: every import is deferred
//!   until a question steps through it ([`ViteResolver`]); the plugin resolves what
//!   [`DevProject::drain`] lists through Vite's plugin container (aliases, virtual modules,
//!   other plugins' `resolveId`) and hands the answers back ([`DevProject::answer`]).
//! - **Fixes are checked as the tools check them.** What the store reports carries only the
//!   fixes `Project::fixes_of` offers: for a `.tsrx` file, those whose edited text loads
//!   again as TSRX (D11), checked when the store reports the file's diagnostics (not on each
//!   edit: the project checks fixes on request) and kept for its text; a script's pass through.
//! - Everything runs off the JavaScript thread: the compile and the store's update on the
//!   libuv pool, behind one mutex held only for the store's own work.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard};

use napi::bindgen_prelude::AsyncTask;
use napi::{Error, Result};
use napi_derive::napi;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_compile::Diagnostic;
use solid_kernel::{Edit, Span, Suggestion};
use solid_project::{
    Checks, FileId, JsPrograms, Lookup, Project, ProjectRule, ProjectRuleSetting, Resolution,
    Resolved, Resolver, Update,
};

use crate::diagnostics::{string, to_json};
use crate::options::TransformOptions;

/// The store's resolver: Vite's answers, which the plugin works out on demand.
///
/// [`Resolver::resolve`] defers every import it has no answer for, so loading a module
/// resolves nothing. When a question steps through a deferred import,
/// [`Resolver::resolve_now`] answers from what the plugin handed over or, without an answer
/// yet, records the import as missing, answers `Unresolved` and probes a path of its own for
/// it (a key no file has). [`DevProject::answer`] then stores Vite's answer and invalidates
/// that path: exactly the imports waiting for it resolve again.
struct ViteResolver {
    shared: Arc<Mutex<Answers>>,
}

#[derive(Default)]
struct Answers {
    by_import: FxHashMap<(String, String), Resolution>,
    missing: FxHashSet<(String, String)>,
    /// Paths Vite names that the host could not load (a deleted file, a module without
    /// code): an import answered with one is unresolved until the store holds a file there.
    unloadable: FxHashSet<String>,
}

impl Answers {
    /// `answer`, unless it names a module the host could not load (then `Unresolved`, the
    /// path probed so the module's arrival resolves the import again).
    fn usable(&self, answer: &Resolution, files: &Lookup<'_>) -> Resolution {
        match answer {
            Resolution::File(path) if self.unloadable.contains(path) => {
                files.exists(path);
                Resolution::Unresolved
            }
            answer => answer.clone(),
        }
    }
}

/// The path [`ViteResolver`] probes for an import it waits on: no file's, and left as it is by
/// `solid_project::normalize_path` (no separator, no dot segment).
fn waiting_key(importer: &str, specifier: &str) -> String {
    let mut key = String::from("\0vite-resolve:");
    for byte in importer.bytes().chain([0]).chain(specifier.bytes()) {
        let _ = write!(key, "{byte:02x}");
    }
    key
}

impl Resolver for ViteResolver {
    fn resolve(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        let answers = lock(&self.shared);
        match answers
            .by_import
            .get(&(importer.to_owned(), specifier.to_owned()))
        {
            Some(answer) => answers.usable(answer, files),
            None => Resolution::Deferred,
        }
    }

    fn resolve_now(&self, importer: &str, specifier: &str, files: &Lookup<'_>) -> Resolution {
        let mut answers = lock(&self.shared);
        let key = (importer.to_owned(), specifier.to_owned());
        if let Some(answer) = answers.by_import.get(&key) {
            return answers.usable(answer, files);
        }
        files.exists(&waiting_key(importer, specifier));
        answers.missing.insert(key);
        Resolution::Unresolved
    }

    fn invalidate_all(&self) {
        lock(&self.shared).by_import.clear();
    }

    /// The configs' answer for the file, as `checksJs` reads it (`crate::configs`; the plugin
    /// calls `invalidateConfigs` on a config edit, then `resolveAll`). The dev project holds the
    /// modules Vite transformed, not the workspace's files: what only a checking program's
    /// imports decide stays unknown here.
    fn js_programs(&self, path: &str) -> JsPrograms {
        match crate::configs::js_programs_at(path) {
            JsPrograms::Imported => JsPrograms::Unknown,
            answer => answer,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct State {
    project: Project<ViteResolver>,
    answers: Arc<Mutex<Answers>>,
    /// The files whose reported diagnostics may have changed since the last drain.
    dirty: FxHashSet<FileId>,
    /// The diagnostics last drained, by path (only files that have some).
    published: FxHashMap<String, Vec<Diagnostic>>,
    /// Removed files that had diagnostics: drained as an empty set.
    gone: Vec<String>,
    /// The rules' ids: what the store reports (the compile reports the rest).
    codes: Vec<&'static str>,
    /// Fixes a test adds to every diagnostic the store reports for a path
    /// ([`DevProject::inject_fix`]), offered only when `Project::fixes_of` would offer them.
    injected: FxHashMap<String, Vec<Suggestion>>,
    stats: Stats,
    /// The project's root and the facts the store's checks were built from
    /// (`crate::project_facts::of`): read again where a file event dropped them
    /// ([`State::refresh_root`]).
    root: Option<(String, Arc<crate::project_facts::RootFacts>)>,
}

#[derive(Default)]
struct Stats {
    /// Files recorded from their compile's session.
    observed: u64,
    /// Files the store loaded (parsed) itself.
    loaded: u64,
    /// Store time, nanoseconds: recording or loading, the dirty walk and the rules.
    store_nanos: u128,
}

impl State {
    /// Where the root's facts were dropped since the store's checks were built from them
    /// (`projectFileChanged`, `invalidateProjectFacts`): read again, the checks replaced with
    /// them (every file's results computed again, `Project::set_checks`) and every file
    /// dirty. A retransform of the same text then reads the new facts (review 6 B11: the
    /// cross-module store's "current" text kept the old answer).
    fn refresh_root(&mut self) {
        let Some((root, held)) = &self.root else {
            return;
        };
        let now = crate::project_facts::of(root);
        if Arc::ptr_eq(&now, held) {
            return;
        }
        if let Some(mut checks) = self.project.checks().cloned() {
            now.apply(&mut checks.render);
            if now.spell_checker != solid_compile::host::Known::Known(false) {
                checks.render.spell_checker = solid_compile::host::Known::Unknown;
            }
            checks.jsx_packages = now.jsx_packages.clone();
            checks.program = Some((*now.program).clone());
            self.project.set_checks(Some(checks));
            let files: Vec<FileId> = self.project.graph().files().collect();
            self.dirty.extend(files);
        }
        self.root = Some((root.clone(), now));
    }

    fn record(&mut self, update: &Update) {
        self.dirty.extend(update.change.roots.iter().copied());
        self.dirty.extend(update.dirty.files.iter().copied());
    }

    /// The diagnostics the store reports for `file`: the cross-module rules' (and what they
    /// decide from the file alone), in source order, each with the fixes a tool may offer
    /// (`Project::fixes_of`: for a `.tsrx` file, checked to load again, once per text).
    fn reported(&self, file: FileId) -> Vec<Diagnostic> {
        let mut reported: Vec<Diagnostic> = self
            .project
            .diagnostics(file)
            .into_iter()
            .filter(|diagnostic| self.codes.contains(&diagnostic.code))
            .cloned()
            .collect();
        if reported.is_empty() {
            return reported;
        }
        if let Some(injected) = self
            .project
            .graph()
            .path(file)
            .and_then(|path| self.injected.get(path))
        {
            for diagnostic in &mut reported {
                diagnostic.suggestions.extend(injected.iter().cloned());
            }
        }
        if reported.iter().all(|d| d.suggestions.is_empty()) {
            return reported;
        }
        let offered: Vec<Vec<Suggestion>> = {
            let all: Vec<&Diagnostic> = reported.iter().collect();
            self.project
                .fixes_of(file, &all)
                .into_iter()
                .map(|fixes| fixes.into_iter().cloned().collect())
                .collect()
        };
        for (diagnostic, fixes) in reported.iter_mut().zip(offered) {
            diagnostic.suggestions = fixes;
        }
        reported
    }

    /// The store paths whose Solid identity each of `diagnostics` (`file`'s, as
    /// [`State::reported`] gives them) rests on ([`Project::rests_on`]: the file's own, first,
    /// and, for a use of an imported signal, the module declaring it). The rules read Solid's
    /// identity from specifiers alone; a host whose bundler may redirect them proves it for
    /// these modules before a report holds.
    fn rests_on(&self, file: FileId, diagnostics: &[Diagnostic]) -> Vec<Vec<String>> {
        let graph = self.project.graph();
        diagnostics
            .iter()
            .map(|diagnostic| {
                self.project
                    .rests_on(file, diagnostic)
                    .unwrap_or_else(|| vec![file])
                    .into_iter()
                    .filter_map(|on| graph.path(on).map(str::to_owned))
                    .collect()
            })
            .collect()
    }
}

/// A project store for one Vite dev server (or one build): see the module documentation.
#[napi]
pub struct DevProject {
    state: Arc<Mutex<State>>,
}

#[napi]
impl DevProject {
    /// `rules`: the cross-module rules' ids to `"warn"` or `"error"` (`"off"` leaves one out).
    /// `server_directive`: the directive the project's server-function pass extracts (`"use
    /// server"` when left out), as the compiles it observes read it (`serverDirective`).
    /// `render`: the bundler's aliases the compiles' checks read (`render.aliases`, without a
    /// plugin hook's entry: the host proves those itself, `drain`'s `restsOn`), for Solid's
    /// identity alone: a cross-module rule's report resting on a module they leave unproven
    /// is not reported ([`Project::set_bundler_aliases`]). Left out: none.
    /// `project_root`: the project's root, whose own files the store reads as the command line
    /// reads its root's (`crate::project_facts`: the spell checker, the packages another JSX
    /// runtime owns, the stylesheets' drag rules). Left out: none read.
    #[napi(constructor)]
    pub fn new(
        rules: HashMap<String, String>,
        server_directive: Option<String>,
        render: Option<crate::options::RenderOption>,
        project_root: Option<String>,
    ) -> Result<Self> {
        let mut project_rules = Vec::new();
        for (id, level) in &rules {
            let Some(rule) = ProjectRule::from_id(id) else {
                return Err(Error::from_reason(format!(
                    "@solidjs/compiler unknown cross-module rule `{id}`"
                )));
            };
            let severity = match level.as_str() {
                "off" => continue,
                "warn" => solid_compile::Severity::Warning,
                "error" => solid_compile::Severity::Error,
                other => {
                    return Err(Error::from_reason(format!(
                        "@solidjs/compiler rule `{id}` level must be \"off\", \"warn\" or \"error\", got {other:?}"
                    )));
                }
            };
            project_rules.push(ProjectRuleSetting { rule, severity });
        }
        let codes = project_rules
            .iter()
            .map(|setting| setting.rule.id())
            .collect();
        let answers = Arc::new(Mutex::new(Answers::default()));
        // The compile runs the single-file rules; the store, the cross-module ones.
        let defaults = Checks::default();
        let root = project_root
            .as_deref()
            .map(|root| (root.to_owned(), crate::project_facts::of(root)));
        let root_facts = root.as_ref().map(|(_, facts)| facts.clone());
        let mut set = solid_compile::host::RenderConfig {
            server_directive: server_directive
                .map_or(solid_compile::host::Known::Unknown, |directive| {
                    solid_compile::host::Known::Known(Some(directive))
                }),
            ..solid_compile::host::RenderConfig::UNKNOWN
        };
        if let Some(facts) = &root_facts {
            facts.apply(&mut set);
        }
        let checks = Checks {
            rules: Vec::new(),
            project_rules,
            render: set.over(defaults.render.clone()),
            jsx_packages: root_facts
                .as_ref()
                .map(|facts| facts.jsx_packages.clone())
                .unwrap_or_default(),
            program: root_facts.map(|facts| (*facts.program).clone()),
            ..defaults
        };
        let mut project = Project::with_checks(
            ViteResolver {
                shared: answers.clone(),
            },
            checks,
        );
        // A `.tsrx` fix is checked to load again when the store reports it (`reported`), not
        // whenever an edit processes the file.
        project.set_fix_checks_on_request(true);
        project.set_bundler_aliases(
            render.and_then(|render| render.config().aliases.known().cloned()),
        );
        Ok(Self {
            state: Arc::new(Mutex::new(State {
                project,
                answers,
                dirty: FxHashSet::default(),
                published: FxHashMap::default(),
                gone: Vec::new(),
                codes,
                injected: FxHashMap::default(),
                stats: Stats::default(),
                root,
            })),
        })
    }

    /// `transformAsync` that also records the module in the store at `path` (when given) from
    /// the compile's own session. Resolves to `transformAsync`'s array and whether the compile
    /// gave the store's record (`"observed"`), the store loaded it (`"loaded"`), or it held
    /// that text already (`"current"`).
    #[napi(js_name = "transformAsync")]
    pub fn transform_async(
        &self,
        code: String,
        options: Option<TransformOptions>,
        path: Option<String>,
    ) -> AsyncTask<DevTransformTask> {
        AsyncTask::new(DevTransformTask {
            state: self.state.clone(),
            code,
            options,
            path,
        })
    }

    /// Adds `path` with `text` to the store, or replaces its text: the store's own load (one
    /// parse), for a file no compile records.
    #[napi(js_name = "updateAsync")]
    pub fn update_async(&self, path: String, text: String) -> AsyncTask<DevUpdateTask> {
        AsyncTask::new(DevUpdateTask {
            state: self.state.clone(),
            path,
            text,
        })
    }

    /// Whether the store holds `path` (with `text`, when given).
    #[napi]
    pub fn holds(&self, path: String, text: Option<String>) -> bool {
        let state = lock(&self.state);
        let path = solid_project::normalize_path(&path);
        let Some(file) = state.project.graph().file(&path) else {
            return false;
        };
        text.is_none_or(|text| state.project.text(file) == Some(text.as_str()))
    }

    /// Removes `path` (deleted, or renamed away): its importers are rechecked.
    #[napi]
    pub fn remove(&self, path: String) -> bool {
        let mut state = lock(&self.state);
        let path = solid_project::normalize_path(&path);
        let Some(update) = state.project.remove(&path) else {
            return false;
        };
        state.record(&update);
        if state.published.contains_key(&path) {
            // Drained as an empty set.
            state.gone.push(path);
        }
        true
    }

    /// Drops every answer Vite gave (a file was added or deleted: an import may now resolve
    /// elsewhere); the questions ask again on the next drain.
    #[napi(js_name = "resolveAll")]
    pub fn resolve_all(&self) {
        let mut state = lock(&self.state);
        let update = state.project.resolve_all();
        state.record(&update);
    }

    /// Vite's answers for imports [`DevProject::drain`] listed: `[importer, specifier, kind,
    /// id]`, `kind` `"file"` (a module of the store's, by id), `"external"` (a package, a
    /// built-in, an asset) or `"unresolved"`.
    #[napi]
    pub fn answer(&self, answers: Vec<Vec<String>>) -> Result<()> {
        let mut state = lock(&self.state);
        let mut keys = Vec::with_capacity(answers.len());
        {
            let mut shared = lock(&state.answers);
            for answer in answers {
                let [importer, specifier, kind, id] =
                    <[String; 4]>::try_from(answer).map_err(|_| {
                        Error::from_reason("an answer is [importer, specifier, kind, id]")
                    })?;
                let resolution = match kind.as_str() {
                    "file" => Resolution::File(solid_project::normalize_path(&id)),
                    "external" => Resolution::External,
                    "unresolved" => Resolution::Unresolved,
                    other => {
                        return Err(Error::from_reason(format!("unknown answer kind {other:?}")));
                    }
                };
                keys.push(waiting_key(&importer, &specifier));
                shared
                    .missing
                    .remove(&(importer.clone(), specifier.clone()));
                shared.by_import.insert((importer, specifier), resolution);
            }
        }
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        let started = std::time::Instant::now();
        let update = state.project.invalidate(&keys);
        state.stats.store_nanos += started.elapsed().as_nanos();
        state.record(&update);
        Ok(())
    }

    /// Modules [`DevProject::drain`] listed to load that the host could not (a deleted file,
    /// a module without code): the imports naming them are unresolved until a file is there.
    #[napi]
    pub fn unloadable(&self, paths: Vec<String>) {
        let mut state = lock(&self.state);
        let paths: Vec<String> = paths
            .iter()
            .map(|path| solid_project::normalize_path(path))
            .collect();
        lock(&state.answers)
            .unloadable
            .extend(paths.iter().cloned());
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let update = state.project.invalidate(&paths);
        state.record(&update);
    }

    /// What the store needs and what changed since the last drain, as JSON: `resolve`, the
    /// imports to resolve (`[importer, specifier]`); `load`, the modules a question needs that
    /// the store does not hold; `changed`, each file whose reported diagnostics changed
    /// (`{ path, text, diagnostics, restsOn }`, `text` and `restsOn` only with diagnostics:
    /// `restsOn[i]`, the store paths whose Solid identity `diagnostics[i]` rests on,
    /// [`State::rests_on`]), listed only once nothing is left to resolve or load.
    #[napi]
    pub fn drain(&self) -> String {
        let mut state = lock(&self.state);
        state.refresh_root();
        let started = std::time::Instant::now();
        let demanded = state.project.take_demand();
        for update in &demanded.updates {
            state.record(update);
        }
        state.stats.store_nanos += started.elapsed().as_nanos();
        let mut resolve: Vec<(String, String)> = lock(&state.answers).missing.drain().collect();
        resolve.sort_unstable();
        let mut load: Vec<String> = demanded.modules.into_iter().map(|(_, path)| path).collect();
        load.sort_unstable();
        load.dedup();
        // The files whose reported diagnostics changed, once nothing is left to resolve or
        // load: until then a file may answer for an import the store is still waiting on (a
        // resolution dropped by `resolve_all` answers `Unresolved` until Vite's answer is
        // back), and reporting it would make a warning go and come back.
        let dirty: Vec<FileId> = if resolve.is_empty() && load.is_empty() {
            state.dirty.drain().collect()
        } else {
            Vec::new()
        };
        let mut changed: Vec<(String, Vec<Diagnostic>)> = Vec::new();
        let mut live: FxHashSet<String> = FxHashSet::default();
        for file in dirty {
            let Some(path) = state.project.graph().path(file).map(str::to_owned) else {
                continue;
            };
            let reported = state.reported(file);
            live.insert(path.clone());
            let before = state.published.get(&path).map_or(&[][..], Vec::as_slice);
            if before != reported.as_slice() {
                changed.push((path, reported));
            }
        }
        // Removed files that had diagnostics.
        let gone = if resolve.is_empty() && load.is_empty() {
            std::mem::take(&mut state.gone)
        } else {
            Vec::new()
        };
        for path in gone {
            if !live.contains(&path) && state.project.graph().file(&path).is_none() {
                changed.push((path, Vec::new()));
            }
        }
        changed.sort_by(|a, b| a.0.cmp(&b.0));
        let mut json = String::from("{\"resolve\":[");
        for (index, (importer, specifier)) in resolve.iter().enumerate() {
            if index > 0 {
                json.push(',');
            }
            json.push('[');
            string(&mut json, importer);
            json.push(',');
            string(&mut json, specifier);
            json.push(']');
        }
        json.push_str("],\"load\":[");
        for (index, path) in load.iter().enumerate() {
            if index > 0 {
                json.push(',');
            }
            string(&mut json, path);
        }
        json.push_str("],\"changed\":[");
        for (index, (path, diagnostics)) in changed.iter().enumerate() {
            if index > 0 {
                json.push(',');
            }
            json.push_str("{\"path\":");
            string(&mut json, path);
            let file = state.project.graph().file(path);
            match file.and_then(|file| state.project.text(file)) {
                Some(text) if !diagnostics.is_empty() => {
                    json.push_str(",\"text\":");
                    string(&mut json, text);
                    json.push_str(",\"diagnostics\":");
                    json.push_str(&to_json(text, diagnostics).unwrap_or_else(|| "[]".into()));
                    json.push_str(",\"restsOn\":[");
                    let rests_on = file.map_or_else(
                        || vec![Vec::new(); diagnostics.len()],
                        |file| state.rests_on(file, diagnostics),
                    );
                    for (index, paths) in rests_on.iter().enumerate() {
                        if index > 0 {
                            json.push(',');
                        }
                        json.push('[');
                        for (index, path) in paths.iter().enumerate() {
                            if index > 0 {
                                json.push(',');
                            }
                            string(&mut json, path);
                        }
                        json.push(']');
                    }
                    json.push(']');
                }
                _ => json.push_str(",\"diagnostics\":[]"),
            }
            json.push('}');
        }
        json.push_str("]}");
        for (path, diagnostics) in changed {
            if diagnostics.is_empty() {
                state.published.remove(&path);
            } else {
                state.published.insert(path, diagnostics);
            }
        }
        json
    }

    /// The diagnostics the store reports for `path` now, as `transform`'s diagnostics JSON;
    /// `None` when it does not hold the file.
    #[napi]
    pub fn diagnostics(&self, path: String) -> Option<String> {
        let state = lock(&self.state);
        let file = state
            .project
            .graph()
            .file(&solid_project::normalize_path(&path))?;
        let text = state.project.text(file)?;
        Some(to_json(text, &state.reported(file)).unwrap_or_else(|| "[]".into()))
    }

    /// The text the store holds for `path`; `None` when it does not hold the file.
    #[napi]
    pub fn text(&self, path: String) -> Option<String> {
        let state = lock(&self.state);
        let file = state
            .project
            .graph()
            .file(&solid_project::normalize_path(&path))?;
        state.project.text(file).map(str::to_owned)
    }

    /// What the store knows of `path`'s exports, for hot-reload decisions, as JSON: `exports`,
    /// each exported name with its kind (D8: `component`, `context`, `signal`, `store`, ...,
    /// followed through re-exports; `external`, `namespace` or `unknown` when the chain does not
    /// end at a declaration of the store's), and `components`, whether every value export is a
    /// component (types are erased). `None` when the store does not hold the file.
    #[napi]
    pub fn exports(&self, path: String) -> Option<String> {
        let state = lock(&self.state);
        let file = state
            .project
            .graph()
            .file(&solid_project::normalize_path(&path))?;
        state.project.summary(file)?;
        let exports = state.project.exports(file);
        let mut json = String::from("{\"exports\":{");
        let mut components = !exports.is_empty();
        for (index, (name, resolved)) in exports.iter().enumerate() {
            if index > 0 {
                json.push(',');
            }
            string(&mut json, name);
            json.push(':');
            let kind = match resolved {
                Resolved::Export { kind, .. } => kind.as_str(),
                Resolved::Namespace(_) => "namespace",
                Resolved::External { .. } => "external",
                _ => "unknown",
            };
            components &= matches!(kind, "component" | "type");
            string(&mut json, kind);
        }
        let _ = write!(json, "}},\"components\":{components}}}");
        Some(json)
    }

    /// Tests only: adds a fix (one edit replacing UTF-8 bytes `start..end` with
    /// `replacement`) to every diagnostic the store reports for `path` from now on, as a rule
    /// could; the store offers it only if `Project::fixes_of` does. The file is reported again
    /// on the next drain.
    #[doc(hidden)]
    #[napi(js_name = "__injectFix")]
    pub fn inject_fix(
        &self,
        path: String,
        message: String,
        start: u32,
        end: u32,
        replacement: String,
    ) -> Result<()> {
        if start > end {
            return Err(Error::from_reason("a fix's edit needs start <= end"));
        }
        let mut state = lock(&self.state);
        let path = solid_project::normalize_path(&path);
        let suggestion =
            Suggestion::new(message, vec![Edit::new(Span::new(start, end), replacement)]);
        state
            .injected
            .entry(path.clone())
            .or_default()
            .push(suggestion);
        if let Some(file) = state.project.graph().file(&path) {
            state.dirty.insert(file);
        }
        Ok(())
    }

    /// The store's size and work so far, as JSON (`fixLoads`: the `.tsrx` fixes checked by
    /// loading their edited text again).
    #[napi]
    pub fn stats(&self) -> String {
        let state = lock(&self.state);
        format!(
            "{{\"files\":{},\"observed\":{},\"loaded\":{},\"fixLoads\":{},\"storeMs\":{:.3}}}",
            state.project.graph().len(),
            state.stats.observed,
            state.stats.loaded,
            state.project.fix_loads(),
            state.stats.store_nanos as f64 / 1e6
        )
    }
}

/// [`DevProject::transform_async`]'s task: the compile, then the store's update, on the pool.
pub struct DevTransformTask {
    state: Arc<Mutex<State>>,
    code: String,
    options: Option<TransformOptions>,
    path: Option<String>,
}

impl napi::Task for DevTransformTask {
    type Output = (crate::options::TransformResult, &'static str);
    type JsValue = Vec<Option<String>>;

    fn compute(&mut self) -> Result<Self::Output> {
        let options = self.options.take();
        let Some(path) = self.path.take() else {
            return Ok((crate::rebuilt::transform(&self.code, options)?, "none"));
        };
        // The record is made under the store's options as they are now; the compile runs
        // without the lock.
        let mut observer = {
            let mut state = lock(&self.state);
            state.refresh_root();
            let normalized = solid_project::normalize_path(&path);
            let current = state
                .project
                .graph()
                .file(&normalized)
                .is_some_and(|file| state.project.text(file) == Some(self.code.as_str()));
            if current {
                None
            } else {
                state.project.observer(&path)
            }
        };
        let Some(recorder) = observer.as_mut() else {
            return Ok((crate::rebuilt::transform(&self.code, options)?, "current"));
        };
        let output = crate::rebuilt::transform_observed(&self.code, options, Some(recorder))?;
        let observer = observer.expect("made above");
        let mut state = lock(&self.state);
        lock(&state.answers).unloadable.remove(observer.path());
        let started = std::time::Instant::now();
        let (update, used) = state.project.update_observed(observer, &self.code);
        state.stats.store_nanos += started.elapsed().as_nanos();
        if used {
            state.stats.observed += 1;
        } else {
            state.stats.loaded += 1;
        }
        state.record(&update);
        Ok((output, if used { "observed" } else { "loaded" }))
    }

    fn resolve(&mut self, _env: napi::Env, (output, store): Self::Output) -> Result<Self::JsValue> {
        Ok(vec![
            Some(output.code),
            output.map,
            output.css,
            output.css_hash,
            output.diagnostics,
            output.error,
            Some(store.to_owned()),
            output.identity_read.map(|_| "read".to_owned()),
        ])
    }
}

/// [`DevProject::update_async`]'s task.
pub struct DevUpdateTask {
    state: Arc<Mutex<State>>,
    path: String,
    text: String,
}

impl napi::Task for DevUpdateTask {
    type Output = bool;
    type JsValue = bool;

    fn compute(&mut self) -> Result<bool> {
        let mut state = lock(&self.state);
        state.refresh_root();
        let path = solid_project::normalize_path(&self.path);
        if let Some(file) = state.project.graph().file(&path)
            && state.project.text(file) == Some(self.text.as_str())
        {
            return Ok(false);
        }
        lock(&state.answers).unloadable.remove(&path);
        let started = std::time::Instant::now();
        let update = state.project.update(&path, &self.text);
        state.stats.store_nanos += started.elapsed().as_nanos();
        state.stats.loaded += 1;
        state.record(&update);
        Ok(true)
    }

    fn resolve(&mut self, _env: napi::Env, changed: bool) -> Result<bool> {
        Ok(changed)
    }
}

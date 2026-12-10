//! What the project store computes for one file from its text, in one load through the file's
//! front end (ARCHITECTURE.md D10, D11): its import specifiers (the graph's edges), its summary (D8), and, when the project
//! checks, its single-file D6 diagnostics and the file's side of the cross-module rules
//! ([`crate::rules`]).
//!
//! # What is computed
//!
//! Only what a consumer of the store reads, each declaring it:
//!
//! - the D6 rules: the facts in [`solid_compile::check::NEEDS`], and the render plans only when
//!   a rule declares `Needs::PLANS` ([`solid_compile::check::reads_plans`]);
//! - the summary: the refresh registrations and the component tags
//!   ([`solid_compile::CheckAnalysis`], when [`wants_analysis`]);
//! - the cross-module rules' file side: the tree and its scopes.
//!
//! That is [`solid_compile::analyze_for_checks`], not the full D4 analysis: no plans and no
//! expression, element or identifier tables. D4's [`Analysis`] is computed for a file only when
//! [`crate::Project::analysis`] asks for it (an editor's hover), from the stored text, and kept
//! until the text or the checks change.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use oxc_allocator::Allocator;
use rustc_hash::FxHashMap;
use solid_check::types::{Answer, ImportedToken, Pending, Question};
use solid_compile::facts::Analysis;
use solid_compile::{AnalyzeOptions, CheckAnalysis, RuleSetting, Session, TransformOptions};
use solid_frontend::{FrontEnd, LoadOptions};
use solid_kernel::{Diagnostic, Edit};
use solid_semantic::calls::Redirected;
use solid_semantic::host::{
    AskImport, AskInitialized, AskPrograms, AskRedirects, Host, Initialized, Known, Platform,
    RenderConfig, TypeScope,
};
use solid_summary::{Constant, Fact, Summary, analysis_options, summarize_checked, wants_analysis};

use crate::resolve::normalize_path;
use crate::rules::{ImportUse, ProjectRuleSetting, collect_uses, collects_uses};
use crate::scan::{ImportRecord, scan_program};

/// How a project checks its files: the analysis options the rules read and the rules, each
/// with its severity. The checks of a file are keyed by its text and these options: their
/// `Debug` (a persistent cache's key) and their equality cover every field, every rule's
/// options included ([`solid_check::Check::options`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checks {
    /// The components imported from the runtime unless shadowed (`builtIns`): what the analysis
    /// reads; the build is known to compile with them only where `render` says so
    /// (`RenderConfig::built_ins`).
    pub built_ins: Vec<String>,
    /// The static marker (`@static`), as [`Checks::built_ins`] (`RenderConfig::static_marker`).
    pub static_marker: String,
    /// What the project builds (`solid_semantic::host::RenderConfig`): `solid-check.json`'s
    /// `render` section and `serverDirective` (the directive the server-function pass
    /// extracts; `None`: no server-function pass runs on the project's modules; unknown when
    /// the configuration does not say, the facts then reading `use server`). The rules whose premise is a field read it; a field left unknown
    /// keeps them silent.
    pub render: RenderConfig,
    /// What a test runner's module ([`solid_semantic::host::test_module`]) is checked under,
    /// where it differs from `render`: the project's bundler config attests options its build
    /// passes, and a runner compiles with options of its own (`crate::builds::compile`:
    /// Vitest's `hydratable`). `None`: `render`.
    pub runner_render: Option<RenderConfig>,
    /// The modules a server-function pass runs on, with what they are checked under (`render`
    /// with the pass's directive): the directory of the Vite app whose pass's default filter
    /// holds them (`crate::builds::compile::server_functions_hold`). `None`: no module but by
    /// `render`.
    pub server_functions: Option<(String, RenderConfig)>,
    /// Where `render`, `runner_render` and `server_functions` hold, when a bundler config
    /// proved them for one app: that app's directory, and what a module outside it is checked
    /// under (what the configuration says, over the defaults; nothing of the app's). The
    /// language server's second workspace folder, or a file opened outside the root, is not
    /// that app's. `None`: they hold everywhere.
    pub outside: Option<(String, RenderConfig)>,
    /// Where the Vite configs of a workspace proved Solid's compiles package by package
    /// (`crate::builds::compile::workspace_compiles`): a module of an app's package is checked
    /// under that app's ([`WorkspaceApps`]); every other module under `render`. `None`: no
    /// workspace's reading.
    pub workspace: Option<WorkspaceApps>,
    /// The single-file rules (D6): they read the file alone, so a dependency's edit never
    /// reruns them.
    pub rules: Vec<RuleSetting>,
    /// The cross-module rules: rerun (without a parse) when a dependency's summary changes.
    pub project_rules: Vec<ProjectRuleSetting>,
    /// The host answers the type questions (a type layer is linked and on):
    /// `solid_semantic::host::Host::answers_types`. `false` by default.
    pub answers_types: bool,
    /// The project files the page's own program loads (sorted), and the checks they are
    /// checked under: these, with the page's program fact
    /// (`crate::instrumentation::PageFact`, review 9 of lane B, 6). `None`: none.
    pub page: Option<(Vec<String>, Box<Checks>)>,
}

/// The apps of a workspace whose own Vite config proved Solid's compiles
/// ([`Checks::workspace`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceApps {
    /// Every package's directory in the repository, sorted: a module belongs to the nearest one
    /// above it (`crate::builds::compile::owning_package`).
    pub packages: Vec<String>,
    /// The apps, by directory.
    pub apps: Vec<WorkspaceApp>,
}

/// One app of [`WorkspaceApps`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceApp {
    /// The app's package directory.
    pub directory: String,
    /// What its modules are checked under.
    pub render: RenderConfig,
    /// What a module of its server-function pass's default filter is checked under
    /// (`crate::builds::compile::server_functions_hold`), `None` when the pass is not proven.
    pub server_functions: Option<RenderConfig>,
}

impl Default for Checks {
    /// Every rule, as warnings, under a default DOM compile's analysis.
    fn default() -> Self {
        Checks {
            built_ins: solid_compile::default_built_ins(),
            static_marker: solid_compile::DEFAULT_STATIC_MARKER.to_owned(),
            render: Checks::default_render(),
            runner_render: None,
            server_functions: None,
            outside: None,
            workspace: None,
            rules: solid_compile::check::recommended(),
            project_rules: crate::rules::ProjectRule::ALL
                .into_iter()
                .map(|rule| ProjectRuleSetting {
                    rule,
                    severity: solid_kernel::Severity::Warning,
                })
                .collect(),
            answers_types: false,
            page: None,
        }
    }
}

impl Checks {
    /// These checks with the host's proof that no module of the program may install one of
    /// Solid's hooks or change a built-in it reads (`RenderConfig::uninstrumented`,
    /// `crate::instrumentation::program`), stamped into every build a module of the project
    /// may be checked under ([`Checks::render_of`]): `render`, a test runner's compile, the
    /// server-function pass's, what a module outside the app is checked under, and each
    /// workspace app's (its server-function pass's included). The proof is of the whole
    /// project (every module the walk found, test modules and their setup files included, and
    /// all they load), so it holds of each of those programs; a render left `Unknown` where
    /// the host computed it would read as an ordinary program's premise and match a facade by
    /// name (review 8 of lane B, B5).
    pub fn with_uninstrumented(
        mut self,
        uninstrumented: solid_semantic::host::Uninstrumented,
    ) -> Self {
        self.render.uninstrumented = uninstrumented.clone();
        if let Some(render) = &mut self.runner_render {
            render.uninstrumented = uninstrumented.clone();
        }
        if let Some((_, render)) = &mut self.server_functions {
            render.uninstrumented = uninstrumented.clone();
        }
        if let Some((_, render)) = &mut self.outside {
            render.uninstrumented = uninstrumented.clone();
        }
        if let Some(workspace) = &mut self.workspace {
            for app in &mut workspace.apps {
                app.render.uninstrumented = uninstrumented.clone();
                if let Some(render) = &mut app.server_functions {
                    render.uninstrumented = uninstrumented.clone();
                }
            }
        }
        self
    }

    /// These checks with the files the page's own program loads (`paths`) checked under these
    /// with `uninstrumented`, that program's fact ([`Checks::render_of`]; review 9 of lane B, 6:
    /// a hook only another program reaches, a Vitest setup file's, refutes no premise there).
    /// No path: none.
    pub fn with_page(
        mut self,
        uninstrumented: solid_semantic::host::Uninstrumented,
        mut paths: Vec<String>,
    ) -> Self {
        self.page = None;
        if paths.is_empty() {
            return self;
        }
        paths.sort();
        paths.dedup();
        let page = self.clone().with_uninstrumented(uninstrumented);
        self.page = Some((paths, Box::new(page)));
        self
    }

    /// The notice a host prints once when the workspace's TypeScript programs cannot all be
    /// known for want of a boundary (`why`: `solid_resolve::NodeResolver::coverage_notice`):
    /// which of these rules it silences, and how to lift it.
    /// `None` when no rule of these reads the coverage: nothing is silenced.
    pub fn coverage_notice(&self, why: &str, remedy: &str) -> Option<String> {
        let mut rules = solid_compile::check::reading_coverage(&self.rules);
        rules.extend(
            self.project_rules
                .iter()
                .filter(|setting| setting.rule.reads_coverage())
                .map(|setting| setting.rule.id()),
        );
        if rules.is_empty() {
            return None;
        }
        Some(format!(
            "which files TypeScript checks, and which code it accepts, is unknown: {why}. These \
             rules report only where TypeScript does not check the file or accepts the code, so \
             they report less here: {}. To lift this, {remedy}.",
            rules.join(", ")
        ))
    }

    /// What a project knows of its build with no configuration: nothing. Not even the
    /// compiler's defaults (`effectWrapper` on, `staticMarker`, `builtIns`): a build the host
    /// cannot read may pass other options (research 2.10: a premise comes from an attested
    /// value), so each stays unknown until `solid-check.json` or a Vite config read whole says
    /// it (`crate::config::Config::checks`). The rules whose premise is the effect wrapper are
    /// silent, and a module a static marker or a built-in may change is not checked
    /// (`solid_check::run_typed`). Whether a server-function pass runs is not known
    /// (`serverDirective` unset): the facts still read the compiler's default directive
    /// ([`Checks::server_directive`], the analysis options' `ServerOptions`), and a rule whose
    /// premise is that the pass runs on the module reads `RenderConfig::server_directive`,
    /// unknown here.
    pub fn default_render() -> RenderConfig {
        RenderConfig::UNKNOWN
    }

    /// These checks with the build their modules run in known where the project and what it
    /// resolves for decide it ([`RenderConfig::resolved_with`]: no server render, and the
    /// resolver's `platform` and listed `conditions`, which pick Solid's entry), else the
    /// reason it is not. The command line and the language server call it with their
    /// resolver's options.
    pub fn resolved_with<S: AsRef<str>>(
        mut self,
        platform: Platform,
        conditions: Option<&[S]>,
    ) -> Checks {
        self.render = self.render.resolved_with(platform, conditions);
        self.runner_render = self
            .runner_render
            .map(|render| render.resolved_with(platform, conditions));
        self.server_functions = self
            .server_functions
            .map(|(directory, render)| (directory, render.resolved_with(platform, conditions)));
        self.outside = self
            .outside
            .map(|(directory, render)| (directory, render.resolved_with(platform, conditions)));
        if let Some(workspace) = &mut self.workspace {
            for app in &mut workspace.apps {
                app.render = app.render.clone().resolved_with(platform, conditions);
                app.server_functions = app
                    .server_functions
                    .take()
                    .map(|render| render.resolved_with(platform, conditions));
            }
        }
        self
    }

    /// What the module at `path` is checked under: outside the app a bundler config was read
    /// for, [`Checks::outside`]'s; else `render`, a test runner's module's
    /// ([`Checks::runner_render`]), or the server-function pass's
    /// ([`Checks::server_functions`]).
    pub fn render_of(&self, path: &str) -> &RenderConfig {
        if let Some((paths, page)) = &self.page
            && paths
                .binary_search_by(|known| known.as_str().cmp(path))
                .is_ok()
        {
            return page.render_of(path);
        }
        if let Some(workspace) = &self.workspace {
            // A test runner's module: nothing of a workspace's runner is proven.
            if solid_semantic::host::test_module(path) {
                return &self.render;
            }
            let owner = crate::builds::compile::owning_package(&workspace.packages, path);
            return match owner
                .and_then(|owner| workspace.apps.iter().find(|app| app.directory == owner))
            {
                Some(app) => match &app.server_functions {
                    Some(render)
                        if crate::builds::compile::server_functions_hold(&app.directory, path) =>
                    {
                        render
                    }
                    _ => &app.render,
                },
                None => &self.render,
            };
        }
        if let Some((directory, render)) = &self.outside
            && !path
                .strip_prefix(directory.trim_end_matches('/'))
                .is_some_and(|rest| rest.starts_with('/'))
        {
            return render;
        }
        if solid_semantic::host::test_module(path) {
            return self.runner_render.as_ref().unwrap_or(&self.render);
        }
        match &self.server_functions {
            Some((directory, render))
                if crate::builds::compile::server_functions_hold(directory, path) =>
            {
                render
            }
            _ => &self.render,
        }
    }

    /// The directive the server-function pass extracts, `None` when none runs; the default
    /// one where the configuration does not say (the facts need one; the rule reading it is
    /// silent then).
    pub fn server_directive(&self) -> Option<&str> {
        match &self.render.server_directive {
            Known::Known(directive) => directive.as_deref(),
            Known::Unknown => Some(solid_compile::DEFAULT_SERVER_DIRECTIVE),
        }
    }

    /// The transform options a file at `path` is analyzed with: the summary's own (a default
    /// DOM compile with the refresh pass), with these built-ins and static marker.
    pub fn transform<'o>(&'o self, path: &'o str) -> TransformOptions<'o> {
        TransformOptions {
            static_marker: &self.static_marker,
            server_directive: self.server_directive(),
            host: Host {
                render: self.render_of(path),
                // A test runner's module: its build is the runner's, not the project's.
                test_module: solid_semantic::host::test_module(path),
                answers_types: self.answers_types,
                ..Host::default()
            },
            ..analysis_options(path, &self.built_ins)
        }
    }

    /// Whether the checks' analysis is the one a summary reads, so one analysis serves both.
    pub(crate) fn shares_summary_analysis(&self) -> bool {
        let defaults = solid_compile::default_built_ins();
        // A summary reads no server fact (only the server facts read the server options), so
        // the server directive is the checks' alone.
        let summary = TransformOptions {
            server_directive: self.server_directive(),
            ..analysis_options("", &defaults)
        };
        self.transform("").analysis().facts_key() == summary.analysis().facts_key()
    }
}

/// What [`process`] checks a file with: the project's checks, their generation, whether their
/// analysis is the summary's, and whether a generating front end's fixes are checked to load
/// again now (else on request: [`crate::Project::fixes`]).
#[derive(Clone, Copy)]
pub(crate) struct CheckArgs<'a> {
    pub checks: &'a Checks,
    pub generation: u64,
    pub shared: bool,
    pub verify_fixes: bool,
}

/// A file's checks, for one text and one generation of the project's [`Checks`].
#[derive(Debug)]
pub(crate) struct FileChecks {
    /// The [`Checks`] generation they were computed under.
    pub generation: u64,
    /// Whether the module parsed and the compiler accepted it (else `local` holds the error).
    pub analyzed: bool,
    /// What the single-file rules left unchecked for a static marker or built-ins the project
    /// does not attest (`solid_check::Unattested`, W4).
    pub unattested: solid_check::Unattested,
    /// D4's analysis, computed on the first [`crate::Project::analysis`] request (no check reads
    /// it); `None` inside when the compiler refuses the module.
    pub analysis: OnceLock<Option<Arc<Analysis>>>,
    /// What [`crate::Project::local_diagnostics`] answers: `local_definite` and `pending`
    /// resolved with the file's type answers (all unknown until the type layer answered).
    pub local: Vec<Diagnostic>,
    /// The analysis's warnings then the single-file rules' diagnostics the facts decide, or the
    /// compile error: keyed by (text, options) alone.
    pub local_definite: Vec<Diagnostic>,
    /// The single-file cases left to the type layer (ARCHITECTURE.md D12): keyed by (text,
    /// options) alone, as `local_definite`.
    pub pending: Vec<Pending>,
    /// The single-file cases with a question on an imported token (`imported`): the module
    /// summaries settle what they can ([`crate::rules::settle_imported`], with the
    /// cross-module rules), the rest joins `cross_pending`. Keyed by (text, options) alone.
    pub import_pending: Vec<Pending>,
    /// The questions' tokens that name an import (`solid_check::types::ImportedToken`).
    pub imported: Vec<ImportedToken>,
    /// The file's side of the cross-module rules: keyed by (text, options) alone.
    pub uses: Vec<ImportUse>,
    /// The cross-module rules' diagnostics, `cross_definite` and `cross_pending` resolved with
    /// the file's type answers.
    pub cross: Vec<Diagnostic>,
    /// The cross-module rules' diagnostics the summaries decide: keyed by `uses` and the
    /// summaries they resolve through, recomputed on every dirty visit.
    pub cross_definite: Vec<Diagnostic>,
    /// The cross-module cases left to the type layer, recomputed with `cross_definite`.
    pub cross_pending: Vec<Pending>,
    /// For a front end that generates code (TSRX): what its origin table says of spans, the
    /// spans only generated nodes carry ([`solid_syntax::origin::Origin::generated_only`]; an
    /// empty span is generated too). `None` for a script, authored throughout.
    pub generated: Option<Vec<solid_kernel::Span>>,
    /// For a front end that generates code: whether the single-file diagnostics' fixes were
    /// checked to load again when the file was processed (`FrontEnd::admit`), or only filtered
    /// without that load (`FrontEnd::admit_unverified`, a project that checks fixes on request:
    /// [`crate::Project::set_fix_checks_on_request`]). Always `true` for a script.
    pub fixes_verified: bool,
    /// Whether the text with a fix applied loads again, by the fix's edits, as
    /// [`crate::Project::fixes`] found it for this text (`solid_frontend::suggestions_load`).
    pub verdicts: Mutex<FxHashMap<Vec<Edit>, bool>>,
    /// What the host knew of the TypeScript programs that hold the file when they were
    /// computed ([`crate::rules::TypeScope`], `crate::Project`'s coverage), when a rule asked
    /// it ([`Coverage`]): a JavaScript file's results depend on it then; `None` when no rule
    /// asked (always for another file), and the results do not.
    pub programs: Option<TypeScope>,
    /// What the resolver said of the file's Solid specifiers when they were computed
    /// ([`crate::Resolver::solid_redirects`]), when a fact asked it ([`Coverage::redirects`]:
    /// the call graph's identities rest on it); `None` when none asked, and the results do
    /// not depend on it.
    pub redirects: Option<Redirected>,
    /// What the module summaries proved of the file's imports when they were computed
    /// ([`Coverage::constant`]: each (specifier, imported name) the constants asked, with the
    /// exported constant it read, or `None`), in the order asked; `None` when nothing asked. The results
    /// depend on them: a dependency whose summary changes one is processed again
    /// ([`crate::Project`]'s `reconstant`).
    pub constants: Option<Vec<AskedConstant>>,
    /// Parallel to the file's import records (its scan of this text): whether every bundler
    /// keeps the import, so the module it names is loaded with this one
    /// ([`crate::scan::live_imports`]), for the build fact (`crate::builds`). Empty when not
    /// computed (no rule asks the fact, or the module did not analyze): no import is then
    /// kept, and the fact follows none of them.
    pub live_imports: Vec<bool>,
}

/// Where each (specifier, imported name) is among the answers given.
type AskedIndex = FxHashMap<String, FxHashMap<String, usize>>;

/// The module summaries' answer for an import: (specifier, imported name).
pub(crate) type AskConstant<'a> = dyn Fn(&str, &str) -> Option<Fact> + 'a;

/// One import the constants asked the module summaries about ([`FileChecks::constants`]).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct AskedConstant {
    pub specifier: String,
    /// The imported name (`"default"` for a default import).
    pub name: String,
    /// What the summaries proved (an exported constant, or the props a component inserts in
    /// place), `None`: nothing.
    pub answer: Option<Fact>,
    /// Asked for a component tag ([`Coverage::component`]): a relative step that names a
    /// module the project does not hold is wanted loaded.
    pub component: bool,
}

/// What the host's resolver knows of one file, for one processing ([`process`]), each asked
/// only when something needs it, then remembered:
///
/// - its coverage: what the host knows of the TypeScript programs that hold it (a JavaScript
///   file with no pragma that has something to report). The project's answer may cost a
///   search of the workspace's configs (`solid_resolve`'s discovery), which a load no rule
///   asks it of never pays;
/// - where its Solid specifiers resolve ([`crate::Resolver::solid_redirects`]), for the call
///   graph's identities: a resolution per directory, which a run no rule asks an identity of
///   never pays.
pub(crate) struct Coverage<'a> {
    source: CoverageSource<'a>,
    answer: std::cell::OnceCell<TypeScope>,
    resolver: RedirectSource<'a>,
    redirects: std::cell::OnceCell<Redirected>,
    /// The module summaries' answer for an import (specifier, imported name), when the host
    /// has them ([`Coverage::with_constants`]).
    constants: Option<&'a AskConstant<'a>>,
    /// The answers given, in the order asked (the same for the same text and checks), and
    /// where each (specifier, name) is among them.
    constants_asked: std::cell::RefCell<(Vec<AskedConstant>, AskedIndex)>,
    /// Whether `constants` answers under the summaries the results must be under.
    constants_settled: bool,
}

enum CoverageSource<'a> {
    Known(TypeScope),
    Ask(&'a dyn Fn() -> TypeScope),
}

enum RedirectSource<'a> {
    Known(Redirected),
    Ask(&'a dyn Fn() -> Redirected),
}

impl<'a> Coverage<'a> {
    /// Answers known already.
    pub(crate) fn known(scope: TypeScope, redirects: Redirected) -> Self {
        Self {
            source: CoverageSource::Known(scope),
            answer: std::cell::OnceCell::new(),
            resolver: RedirectSource::Known(redirects),
            redirects: std::cell::OnceCell::new(),
            constants: None,
            constants_asked: std::cell::RefCell::default(),
            constants_settled: false,
        }
    }

    /// Answers `ask` and `resolve` give when first needed.
    pub(crate) fn ask(ask: &'a dyn Fn() -> TypeScope, resolve: &'a dyn Fn() -> Redirected) -> Self {
        Self {
            source: CoverageSource::Ask(ask),
            answer: std::cell::OnceCell::new(),
            resolver: RedirectSource::Ask(resolve),
            redirects: std::cell::OnceCell::new(),
            constants: None,
            constants_asked: std::cell::RefCell::default(),
            constants_settled: false,
        }
    }

    /// These answers, with `constants` answering what the module summaries prove of an import
    /// (specifier, imported name: [`crate::query::ConstantQuery`]).
    /// `settled`: the summaries the answers come from are the ones the file's results must be
    /// under (not a load's earlier state), so a cached result recorded under other answers is
    /// stale ([`Coverage::constants_hold`]).
    pub(crate) fn with_constants(mut self, constants: &'a AskConstant<'a>, settled: bool) -> Self {
        self.constants = Some(constants);
        self.constants_settled = settled;
        self
    }

    /// Whether a cached result that read `asked` holds under these answers: always while the
    /// answers are not settled (a load asks again once it applied every summary), else when
    /// each import still reads what it read.
    pub(crate) fn constants_hold(&self, asked: &[AskedConstant]) -> bool {
        !self.constants_settled
            || asked.iter().all(|constant| {
                self.constant(&constant.specifier, &constant.name) == constant.answer
            })
    }

    /// What the module summaries prove of `import { name } from "specifier"`, asked now if it
    /// was not (and recorded: [`Coverage::constants_asked`]); `None` without summaries.
    pub(crate) fn constant(&self, specifier: &str, name: &str) -> Option<Fact> {
        self.answer(specifier, name, false)
    }

    /// What the module summaries and the graph prove of the binding `import { name } from
    /// "specifier"` reads (`"*"`: a namespace import) being initialized
    /// ([`crate::query::ConstantQuery::initialized`]): asked, recorded and answered again as a
    /// constant is, under its own name ([`crate::query::initialized_key`]).
    pub(crate) fn initialized(&self, specifier: &str, name: &str) -> Option<Initialized> {
        match self.answer(specifier, &crate::query::initialized_key(name), false)? {
            Fact::Hoisted => Some(Initialized::Hoisted),
            Fact::Evaluated => Some(Initialized::Evaluated),
            _ => None,
        }
    }

    /// [`Coverage::constant`] for the import a component tag names: recorded as such
    /// ([`AskedConstant::component`]).
    pub(crate) fn component(&self, specifier: &str, name: &str) -> Option<Fact> {
        self.answer(specifier, name, true)
    }

    fn answer(&self, specifier: &str, name: &str, component: bool) -> Option<Fact> {
        let ask = self.constants?;
        // Looked up by the borrowed names: an import is asked up to three times per file (the
        // constants, and the modes' table per build), and only the first allocates.
        {
            let asked = self.constants_asked.borrow();
            if let Some(&index) = asked.1.get(specifier).and_then(|names| names.get(name)) {
                let answer = asked.0[index].answer.clone();
                if component && !asked.0[index].component {
                    drop(asked);
                    self.constants_asked.borrow_mut().0[index].component = true;
                }
                return answer;
            }
        }
        let answer = ask(specifier, name);
        let mut asked = self.constants_asked.borrow_mut();
        let index = asked.0.len();
        asked.0.push(AskedConstant {
            specifier: specifier.to_owned(),
            name: name.to_owned(),
            answer: answer.clone(),
            component,
        });
        asked
            .1
            .entry(specifier.to_owned())
            .or_default()
            .insert(name.to_owned(), index);
        answer
    }

    /// The imports [`Coverage::constant`] answered, in the order asked; `None` when none was.
    pub(crate) fn constants_asked(&self) -> Option<Vec<AskedConstant>> {
        let asked = self.constants_asked.borrow();
        (!asked.0.is_empty()).then(|| asked.0.clone())
    }

    /// Where the file's Solid specifiers resolve, asked now if it was not.
    pub(crate) fn redirects(&self) -> Redirected {
        *self.redirects.get_or_init(|| match self.resolver {
            RedirectSource::Known(redirects) => redirects,
            RedirectSource::Ask(resolve) => resolve(),
        })
    }

    /// [`Coverage::redirects`], when something asked it.
    pub(crate) fn redirects_asked(&self) -> Option<Redirected> {
        self.redirects.get().copied()
    }

    /// The answer, asked now if it was not.
    pub(crate) fn get(&self) -> TypeScope {
        *self.answer.get_or_init(|| match self.source {
            CoverageSource::Known(scope) => scope,
            CoverageSource::Ask(ask) => ask(),
        })
    }

    /// The answer, when something asked it.
    pub(crate) fn asked(&self) -> Option<TypeScope> {
        self.answer.get().copied()
    }
}

/// Everything one parse of a file gives the store.
pub(crate) struct Parsed {
    pub imports: Result<Vec<ImportRecord>, Diagnostic>,
    pub summary: Result<Summary, Diagnostic>,
    pub checks: Option<FileChecks>,
    /// Whether the file may be a classic script (`solid_semantic::script::is_script`, the one
    /// definition): its top-level declarations are global. `false` for a file that does not
    /// parse, or a module whose tree the store never saw.
    pub script: bool,
}

/// Loads `text` once through its front end ([`solid_frontend::load`]: a script parsed, a
/// `.tsrx` file lowered) and computes from that tree its specifiers, its summary and, with
/// `checks`, its analysis, its single-file diagnostics and its uses for cross-module rules.
///
/// Loads: one, plus one only when the checks' analysis options differ from the summary's (the
/// summary then analyzes under its own, so it stays a function of the text alone).
///
/// For a front end that generates code (TSRX), what the store keeps is filtered as the tools
/// report it (`FrontEnd::admit`, ARCHITECTURE.md D11): no diagnostic on generated code, fixes
/// only on authored text that reload as TSRX, a diagnostic its copies repeat kept once, and no
/// cross-module use whose span is generated. A script's results are unfiltered.
pub(crate) fn process(
    path: &str,
    text: &str,
    checks: Option<CheckArgs<'_>>,
    coverage: &Coverage<'_>,
) -> Parsed {
    solid_kernel::stack::for_source(text, move || process_on_stack(path, text, checks, coverage))
}

fn process_on_stack(
    path: &str,
    text: &str,
    checks: Option<CheckArgs<'_>>,
    coverage: &Coverage<'_>,
) -> Parsed {
    let fail = |error: Diagnostic| Parsed {
        script: false,
        imports: Err(error.clone()),
        summary: Err(error.clone()),
        checks: checks.map(|args| FileChecks {
            generation: args.generation,
            analyzed: false,
            unattested: solid_check::Unattested::No,
            analysis: OnceLock::new(),
            local: vec![error.clone()],
            local_definite: vec![error.clone()],
            pending: Vec::new(),
            import_pending: Vec::new(),
            imported: Vec::new(),
            uses: Vec::new(),
            cross: Vec::new(),
            cross_definite: Vec::new(),
            cross_pending: Vec::new(),
            generated: None,
            fixes_verified: true,
            verdicts: Mutex::default(),
            programs: coverage.asked(),
            redirects: coverage.redirects_asked(),
            constants: coverage.constants_asked(),
            live_imports: Vec::new(),
        }),
    };
    let allocator = Allocator::default();
    let FrontEnd {
        language,
        module,
        origin,
        css,
    } = match solid_frontend::load(&allocator, path, text, &LoadOptions::default()) {
        Ok(front) => front,
        Err(error) => return fail(error),
    };
    let imports = scan_program(&module.program);
    let script = solid_semantic::script::is_script(&module.program);

    let Some(CheckArgs {
        checks,
        generation,
        shared,
        verify_fixes,
    }) = checks
    else {
        // Summaries only: the summary's analysis, on this tree, when it reads one.
        let summary = summary_of(&allocator, module, text, path);
        return Parsed {
            summary: Ok(summary),
            imports: Ok(imports),
            checks: None,
            script,
        };
    };

    // What the host knows of the programs that hold the file, for the checks that report only
    // what TypeScript accepts (D12): asked when one needs it.
    let ask = || coverage.get();
    // Where the resolver sends the file's Solid specifiers, for the identities: asked when a
    // fact needs it.
    let resolve = || coverage.redirects();
    // What the module summaries prove of an import (D8's exported constants): asked when the
    // constants read one.
    let imported = |specifier: &str, name: &str| {
        coverage
            .constant(specifier, name)
            .and_then(|constant| exported(&constant))
    };
    // Whether an import's binding is initialized where the module reads it (research F1).
    let initialized = |specifier: &str, name: &str| coverage.initialized(specifier, name);
    // The same, for the import a component tag names (`solid_semantic::in_place`, #134).
    let component = |specifier: &str, name: &str| {
        coverage
            .component(specifier, name)
            .and_then(|fact| exported(&fact))
    };
    let base = checks.transform(path);
    let transform = TransformOptions {
        host: Host {
            ask_programs: Some(AskPrograms(&ask)),
            ask_redirects: Some(AskRedirects(&resolve)),
            ask_import: Some(AskImport(&imported)),
            ask_component: Some(AskImport(&component)),
            ask_initialized: Some(AskInitialized(&initialized)),
            // The graph's build fact settles `Ask::Loaded` and `Ask::Rendered` after the checks
            // (`crate::rules::settle_imported`).
            answers_loaded: true,
            ..base.host
        },
        ..base
    };
    // Other built-ins or static marker than the summary's: the summary analyzes under its own
    // options, on a second load, so it stays a function of the text and path alone.
    let summary = if shared {
        None
    } else {
        let allocator = Allocator::default();
        match solid_frontend::load(&allocator, path, text, &LoadOptions::default()) {
            Ok(copy) => Some(summary_of(&allocator, copy.module, text, path)),
            Err(error) => return fail(error),
        }
    };
    let mut session = Session::new(&allocator, module, path, transform.analysis());
    let analysis = solid_compile::analyze_for_checks(
        &mut session,
        &AnalyzeOptions::new(&transform).with_refresh(true),
        &checks.rules,
    );
    let Results {
        summary,
        mut local,
        mut pending,
        imported,
        mut uses,
        analyzed,
        unattested,
        live_imports,
    } = results(
        &mut session,
        path,
        text,
        checks,
        coverage,
        analysis,
        summary,
    );
    let generated = if language.generates() {
        // The tree back from the session (the token table a fix is checked against reads the
        // source, which no analysis edit changes).
        let front = FrontEnd {
            language,
            module: session.into_parts().module,
            origin,
            css,
        };
        // Each fix checked to load again now, or only when a tool asks for it
        // ([`crate::Project::fixes`]: a load per fix, which an editor's keystroke should not
        // pay for every fix of the file).
        let admit = |diagnostics: Vec<Diagnostic>| {
            if verify_fixes {
                front.admit(diagnostics)
            } else {
                front.admit_unverified(diagnostics)
            }
        };
        local = admit(local);
        // The type layer types these files too (D12, through the content mapper): each case's
        // outcomes are filtered as its diagnostic would be once resolved, a case left with
        // none asks nothing, and a diagnostic its copies repeat is kept once when the cases
        // are resolved ([`resolved`]).
        for case in &mut pending {
            for outcome in [&mut case.yes, &mut case.no, &mut case.unknown] {
                if !outcome.is_empty() {
                    *outcome = admit(std::mem::take(outcome));
                }
            }
        }
        pending.retain(|case| !case.is_empty());
        uses.retain(|found| front.admits_span(found.span));
        Some(front.origin.generated_only().to_vec())
    } else {
        None
    };
    split(
        Ok(imports),
        summary,
        generation,
        analyzed,
        unattested,
        local,
        pending,
        imported,
        uses,
        generated,
        verify_fixes,
        coverage.asked(),
        coverage.redirects_asked(),
        coverage.constants_asked(),
        live_imports,
        script,
    )
}

/// The rules that ask which builds load a module (`solid_check`'s `Ask::Loaded`): the store
/// computes which imports every bundler keeps ([`crate::scan::live_imports`]) only when one of
/// them runs.
const BUILD_RULES: [&str; 2] = [
    "solid/no-single-arg-create-effect",
    "solid/no-module-scope-reactive-primitive",
];

/// Whether a rule of `rules` may ask the build fact ([`BUILD_RULES`]).
pub(crate) fn asks_builds(rules: &[RuleSetting]) -> bool {
    rules
        .iter()
        .any(|setting| BUILD_RULES.contains(&setting.check.rule()))
}

/// What a summary proves of an export, as the checks read it: an exported constant as the
/// constants' facts read it, or the props a component inserts in place.
pub(crate) fn exported(fact: &Fact) -> Option<solid_semantic::values::Exported> {
    use solid_semantic::values::Exported;
    Some(match fact {
        Fact::Constant(Constant::Environment) => Exported::Environment,
        Fact::Constant(constant) => Exported::Constant(constant.value()?),
        Fact::InPlace(keys) => Exported::InPlace(keys.clone()),
        Fact::IsServer => Exported::IsServer,
        Fact::Solid(name) => Exported::Solid(name.clone()),
        Fact::Hoisted | Fact::Evaluated => return None,
    })
}

/// A file's record taken from a compile's own session instead of a load of the store's
/// (ARCHITECTURE.md D10, the Vite dev server: the module is parsed and analyzed once, for its
/// compile and for the store). Made by [`crate::Project::observer`] for one path, shown the
/// module as written by the compile ([`solid_compile::AsWritten`], through
/// [`solid_compile::transform_observed`]), then handed to
/// [`crate::Project::update_observed`]. What it records equals what the store's own load
/// ([`process`]) computes; when the compile cannot give that (other analysis options than the
/// store's, single-file rules to run in the store, a tree the analysis would normalize first),
/// it records nothing and the store loads the file itself.
pub struct Observer {
    pub(crate) path: String,
    checks: Checks,
    pub(crate) generation: u64,
    shared: bool,
    pub(crate) programs: TypeScope,
    pub(crate) parsed: Option<Parsed>,
}

impl Observer {
    pub(crate) fn new(
        path: String,
        checks: Checks,
        generation: u64,
        shared: bool,
        programs: TypeScope,
    ) -> Self {
        Self {
            path,
            checks,
            generation,
            shared,
            programs,
            parsed: None,
        }
    }

    /// The normalized path the record is for.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Whether the compile gave the record (else [`crate::Project::update_observed`] loads the
    /// file).
    pub fn observed(&self) -> bool {
        self.parsed.is_some()
    }
}

impl solid_compile::AsWritten for Observer {
    fn as_written(&mut self, session: &mut Session<'_, '_>, next: solid_semantic::Needs) {
        self.parsed = observe(
            session,
            &self.path,
            &self.checks,
            self.generation,
            self.shared,
            self.programs,
            next,
        );
    }
}

/// [`process`] on a compile's session of the module as written, without changing the tree,
/// its generation or its diagnostics; `None` when that is not the store's record (see
/// [`Observer`]).
fn observe(
    session: &mut Session<'_, '_>,
    path: &str,
    checks: &Checks,
    generation: u64,
    shared: bool,
    programs: TypeScope,
    next: solid_semantic::Needs,
) -> Option<Parsed> {
    // The single-file rules are the compile's own (they would report into its diagnostics),
    // and a summary under other options than the checks' is analyzed on a load of its own.
    if !checks.rules.is_empty() || !shared {
        return None;
    }
    // What the store's analysis reads from its options: the built-ins and their shadowing,
    // the static marker, the server directive, and no universal renderer. The rest of a
    // compile's options (its output mode, `wrapConditionals`, the refresh pass's own, whether
    // the server-function pass runs on the module, which only the single-file capture rule
    // reads) change nothing the store keeps
    // (`tests/observe.rs` holds the records equal under a dev compile's options).
    let options = session.options();
    if normalize_path(session.path()) != path
        || options.built_ins != checks.built_ins.as_slice()
        || options.static_marker != checks.static_marker
        || options.server.directive != checks.transform(path).analysis().server.directive
        || options.universal
        || options.dom_elements.is_some()
    {
        return None;
    }
    let transform = checks.transform(path);
    let analysis = solid_compile::analyze_for_checks_as_written(
        session,
        &AnalyzeOptions::new(&transform).with_refresh(true),
        &checks.rules,
        next,
    )?;
    // No single-file rule runs here (above), so nothing asks an identity.
    let coverage = Coverage::known(programs, Redirected::NONE);
    let text = session.source();
    let imports = scan_program(&session.module().program);
    let script = solid_semantic::script::is_script(&session.module().program);
    let Results {
        summary,
        local,
        pending,
        imported,
        uses,
        analyzed,
        unattested,
        live_imports,
    } = results(session, path, text, checks, &coverage, analysis, None);
    Some(split(
        Ok(imports),
        summary,
        generation,
        analyzed,
        unattested,
        local,
        pending,
        imported,
        uses,
        None,
        true,
        coverage.asked(),
        coverage.redirects_asked(),
        coverage.constants_asked(),
        live_imports,
        script,
    ))
}

/// What one analysis of a file gives the store beside its import scan.
struct Results {
    summary: Summary,
    local: Vec<Diagnostic>,
    pending: Vec<Pending>,
    imported: Vec<ImportedToken>,
    uses: Vec<ImportUse>,
    analyzed: bool,
    /// What an unattested static marker or built-in left unchecked (`solid_check::Unattested`).
    unattested: solid_check::Unattested,
    live_imports: Vec<bool>,
}

/// The summary (unless the caller has it), the single-file diagnostics with the cases left to
/// the type layer, and the cross-module uses, from `session` after the check-only analysis
/// (`analysis`).
fn results(
    session: &mut Session<'_, '_>,
    path: &str,
    text: &str,
    checks: &Checks,
    coverage: &Coverage<'_>,
    analysis: Result<CheckAnalysis, Diagnostic>,
    summary: Option<Summary>,
) -> Results {
    let summary = match summary {
        Some(summary) => summary,
        None => {
            let (module, scoping) = session.scoped();
            summarize_checked(
                &module.program,
                text,
                path,
                analysis.as_ref().ok(),
                Some(scoping),
            )
        }
    };
    let mut pending: Vec<Pending> = Vec::new();
    let mut imported: Vec<ImportedToken> = Vec::new();
    let mut unattested = solid_check::Unattested::No;
    let mut local: Vec<Diagnostic> = match &analysis {
        Ok(_) => {
            (pending, imported, unattested) = session.run_checks_typed(&checks.rules);
            session.diagnostics().iter().cloned().collect()
        }
        Err(error) => vec![error.clone()],
    };
    let programs = || coverage.get();
    // The project rule reads the lint rules' slots of this generation (`Session::checked`).
    let uses = if collects_uses(&checks.project_rules) {
        let options = *session.options();
        let (module, scoping, shared) = session.checked();
        let candidates = collect_uses(module, scoping, shared, options, &checks.project_rules);
        if candidates.is_empty() {
            Vec::new()
        } else {
            let (found, asked) = if analysis.is_ok() {
                candidates.local_diagnostics(module, scoping, shared, &programs)
            } else {
                (Vec::new(), Vec::new())
            };
            if !found.is_empty() {
                local.extend(found);
                local.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
            }
            pending.extend(asked);
            candidates.resolve(scoping, &programs)
        }
    } else {
        Vec::new()
    };
    // Which imports every bundler keeps, for the build fact: only when a rule may ask it.
    let live_imports = if analysis.is_ok() && asks_builds(&checks.rules) {
        let (module, scoping) = session.scoped();
        crate::scan::live_imports(&module.program, scoping)
    } else {
        Vec::new()
    };
    Results {
        summary,
        local,
        pending,
        imported,
        uses,
        analyzed: analysis.is_ok(),
        unattested,
        live_imports,
    }
}

/// The store's record of a file from its results: the cases asking about an imported token
/// set apart, and the single-file diagnostics resolved with no type answer yet.
#[allow(clippy::too_many_arguments)]
fn split(
    imports: Result<Vec<ImportRecord>, Diagnostic>,
    summary: Summary,
    generation: u64,
    analyzed: bool,
    unattested: solid_check::Unattested,
    local: Vec<Diagnostic>,
    pending: Vec<Pending>,
    mut imported: Vec<ImportedToken>,
    uses: Vec<ImportUse>,
    generated: Option<Vec<solid_kernel::Span>>,
    fixes_verified: bool,
    programs: Option<TypeScope>,
    redirects: Option<Redirected>,
    constants: Option<Vec<AskedConstant>>,
    live_imports: Vec<bool>,
    script: bool,
) -> Parsed {
    // The cases asking about an imported token wait for the summaries (with the cross-module
    // rules), and so do those asking which builds load the module (the graph's build fact);
    // the rest are the file's alone.
    let (import_pending, pending): (Vec<Pending>, Vec<Pending>) =
        pending.into_iter().partition(|case| {
            case.questions.iter().any(|question| {
                question.ask.reads_builds()
                    || imported
                        .binary_search_by_key(&question.span, |token| token.token)
                        .is_ok()
            })
        });
    if import_pending.is_empty() {
        imported.clear();
    }
    Parsed {
        imports,
        summary: Ok(summary),
        script,
        checks: Some(FileChecks {
            generation,
            analyzed,
            unattested,
            analysis: OnceLock::new(),
            local: resolved(&local, &pending, None, generated.is_some()),
            local_definite: local,
            pending,
            import_pending,
            imported,
            uses,
            cross: Vec::new(),
            cross_definite: Vec::new(),
            cross_pending: Vec::new(),
            generated,
            fixes_verified,
            verdicts: Mutex::default(),
            programs,
            redirects,
            constants,
            live_imports,
        }),
    }
}

/// The type answers of one file (ARCHITECTURE.md D12), by question.
pub type Answers = FxHashMap<Question, Answer>;

/// `definite` and `pending` resolved with `answers` (every answer unknown without), in source
/// order. For a front end that generates code (`generates`), a diagnostic repeated by a copy
/// of its authored node is kept once, as `FrontEnd::admit` keeps it.
pub(crate) fn resolved(
    definite: &[Diagnostic],
    pending: &[Pending],
    answers: Option<&Answers>,
    generates: bool,
) -> Vec<Diagnostic> {
    let mut all = definite.to_vec();
    if pending.is_empty() {
        return all;
    }
    all.extend(pending.iter().flat_map(|case| {
        case.resolve(|question| {
            answers
                .and_then(|answers| answers.get(question))
                .copied()
                .unwrap_or(Answer::Unknown)
        })
        .iter()
        .cloned()
    }));
    all.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
    if generates {
        let mut seen = std::collections::HashSet::new();
        all.retain(|diagnostic| {
            seen.insert((
                diagnostic.code,
                diagnostic.span.start,
                diagnostic.span.end,
                diagnostic.message.clone(),
            ))
        });
    }
    all
}

impl FileChecks {
    /// Every question the file's pending cases ask, sorted, without repeats.
    pub fn questions(&self) -> Vec<Question> {
        let mut questions: Vec<Question> = self
            .pending
            .iter()
            .chain(&self.cross_pending)
            .flat_map(|case| case.questions.iter().copied())
            .collect();
        questions.sort_unstable();
        questions.dedup();
        questions
    }

    /// Materializes `local` and `cross` with `answers`; whether either changed.
    pub fn resolve(&mut self, answers: Option<&Answers>) -> bool {
        let generates = self.generated.is_some();
        let local = resolved(&self.local_definite, &self.pending, answers, generates);
        let cross = resolved(
            &self.cross_definite,
            &self.cross_pending,
            answers,
            generates,
        );
        let changed = local != self.local || cross != self.cross;
        self.local = local;
        self.cross = cross;
        changed
    }
}

/// The summary of a parsed module, with the check-only analysis under the summary's own options
/// when it reads one.
fn summary_of<'a>(
    allocator: &'a Allocator,
    module: solid_syntax::Module<'a>,
    text: &str,
    path: &str,
) -> Summary {
    if !wants_analysis(text, path) {
        // The tree is the summary's alone: its scopes are built on it when it has a candidate
        // constant.
        return summarize_checked(&module.program, text, path, None, None);
    }
    let defaults = solid_compile::default_built_ins();
    let transform = analysis_options(path, &defaults);
    let mut session = Session::new(allocator, module, path, transform.analysis());
    let analysis: Option<CheckAnalysis> = solid_compile::analyze_for_checks(
        &mut session,
        &AnalyzeOptions::new(&transform).with_refresh(true),
        &[],
    )
    .ok();
    let (module, scoping) = session.scoped();
    summarize_checked(
        &module.program,
        text,
        path,
        analysis.as_ref(),
        Some(scoping),
    )
}

/// D4's analysis of a file the store checks, as [`solid_compile::analyze`] gives it under the
/// project's checks (with the refresh facts a summary reads): what [`crate::Project::analysis`]
/// computes on first request.
pub(crate) fn full_analysis(checks: &Checks, path: &str, text: &str) -> Option<Arc<Analysis>> {
    solid_kernel::stack::for_source(text, move || full_analysis_on_stack(checks, path, text))
}

fn full_analysis_on_stack(checks: &Checks, path: &str, text: &str) -> Option<Arc<Analysis>> {
    let transform = checks.transform(path);
    let allocator = Allocator::default();
    let front = solid_frontend::load(&allocator, path, text, &LoadOptions::default()).ok()?;
    solid_compile::analyze_module(
        &allocator,
        front.module,
        path,
        &AnalyzeOptions::new(&transform).with_refresh(true),
    )
    .ok()
    .map(Arc::new)
}

/// The stack of [`parallel_map`]'s workers: the main thread's on Linux and macOS (8 MiB). A
/// file is parsed, analyzed and checked by recursive walks of its tree; [`process`] and
/// [`full_analysis`] run on a stack sized for the file's length (`solid_kernel::stack`, #54),
/// grown past this one only for a file that may need it, so a run survives any nesting on
/// any thread. Reserved address space, committed only as used.
pub(crate) const WORKER_STACK: usize = 8 << 20;

/// How many threads the project's parallel work takes: `SOLID_PROJECT_THREADS`, or the
/// machine's cores.
pub(crate) fn threads() -> usize {
    std::env::var("SOLID_PROJECT_THREADS")
        .ok()
        .and_then(|threads| threads.parse::<usize>().ok())
        .filter(|&threads| threads > 0)
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |threads| threads.get()))
}

/// `f` over `items` on every core, or on `SOLID_PROJECT_THREADS` threads when that is set (the
/// order of `items` kept), each on a [`WORKER_STACK`] stack.
pub(crate) fn parallel_map<T: Sync, U: Send>(items: &[T], f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let threads = threads().min(items.len());
    if threads <= 1 {
        return items.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let mut results: Vec<(usize, U)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                std::thread::Builder::new()
                    .stack_size(WORKER_STACK)
                    .spawn_scoped(scope, || {
                        let mut done = Vec::new();
                        loop {
                            let index = next.fetch_add(1, Ordering::Relaxed);
                            let Some(item) = items.get(index) else {
                                break;
                            };
                            done.push((index, f(item)));
                        }
                        done
                    })
                    .expect("a worker thread")
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a worker panicked"))
            .collect()
    });
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

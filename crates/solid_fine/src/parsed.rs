//! One revision's parse and analysis (the file-level floor every edit still pays in this PoC):
//! load, scopes, the checks' facts, and the anchors. Owns its arena; the tree and the session
//! borrow it (a self-referential holder, kept private to this module).

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use oxc_allocator::Allocator;
use solid_compile::{AnalyzeOptions, Session};
use solid_frontend::LoadOptions;
use solid_kernel::Diagnostic;
use solid_project::Checks;
use solid_semantic::Facts;
use solid_syntax::Module;

use crate::anchors::Anchors;

/// One text's parse, analysis and anchors.
pub struct Parsed {
    // Dropped first: borrows the arena, the path and the checks below.
    session: Option<RefCell<Session<'static, 'static>>>,
    pub error: Option<Diagnostic>,
    /// Built on first use: a one-shot run (tracking off) never needs them.
    anchors: OnceCell<Anchors>,
    /// Load and analysis, timed.
    pub timings: [std::time::Duration; 2],
    /// The anchors' build, timed (zero until built).
    pub anchors_time: std::cell::Cell<std::time::Duration>,
    pub(crate) calls: OnceCell<solid_semantic::Calls>,
    pub(crate) values: OnceCell<solid_semantic::Values>,
    pub(crate) imports: OnceCell<solid_semantic::imports::Imports>,
    pub(crate) server: OnceCell<solid_semantic::server::ServerOnly>,
    pub(crate) rerendered: OnceCell<solid_semantic::components::ReRendered>,
    pub(crate) render: OnceCell<Option<solid_plan::effective::RenderFacts>>,
    _transform: Option<Box<solid_compile::TransformOptions<'static>>>,
    _checks: Rc<Checks>,
    _path: Box<str>,
    _allocator: Box<Allocator>,
}

impl Drop for Parsed {
    fn drop(&mut self) {
        // The session (and the tree in it) before the arena it points into.
        self.session = None;
    }
}

impl Parsed {
    /// Loads and analyzes `text` (the file at `path`) for `checks`' rules, as the project
    /// store does (`solid_project`'s `process`), and builds its anchors.
    pub fn new(path: &str, text: &str, checks: Rc<Checks>) -> Self {
        let allocator = Box::new(Allocator::default());
        let path: Box<str> = path.into();
        // SAFETY: the arena, the path and the checks are heap allocations owned by the value
        // returned; the session (which holds the only borrows) is dropped before them
        // (`Drop`), and no borrow escapes with a lifetime longer than `&self`.
        let allocator_ref: &'static Allocator = unsafe { &*(allocator.as_ref() as *const _) };
        let path_ref: &'static str = unsafe { &*(path.as_ref() as *const str) };
        let checks_ref: &'static Checks = unsafe { &*Rc::as_ptr(&checks) };
        let mut parsed = Parsed {
            session: None,
            error: None,
            anchors: OnceCell::new(),
            timings: Default::default(),
            anchors_time: Default::default(),
            calls: OnceCell::new(),
            values: OnceCell::new(),
            imports: OnceCell::new(),
            server: OnceCell::new(),
            rerendered: OnceCell::new(),
            render: OnceCell::new(),
            _transform: None,
            _checks: checks,
            _path: path,
            _allocator: allocator,
        };
        let clock = std::time::Instant::now();
        let front =
            match solid_frontend::load(allocator_ref, path_ref, text, &LoadOptions::default()) {
                Ok(front) => front,
                Err(error) => {
                    parsed.error = Some(error);
                    return parsed;
                }
            };
        parsed.timings[0] = clock.elapsed();
        let clock = std::time::Instant::now();
        let transform = Box::new(checks_ref.transform(path_ref));
        // SAFETY: as above: boxed, owned by `parsed`, dropped after the session.
        let transform_ref: &'static solid_compile::TransformOptions<'static> =
            unsafe { &*(transform.as_ref() as *const _) };
        parsed._transform = Some(transform);
        let mut session = Session::new(
            allocator_ref,
            front.module,
            path_ref,
            transform_ref.analysis(),
        );
        if let Err(error) = solid_compile::analyze_for_checks(
            &mut session,
            &AnalyzeOptions::new(transform_ref),
            &checks_ref.rules,
        ) {
            parsed.error = Some(error);
            return parsed;
        }
        parsed.timings[1] = clock.elapsed();
        parsed.session = Some(RefCell::new(session));
        parsed
    }

    /// The anchors (identity and firewall hashes), built on first use: linear in the text.
    pub fn anchors(&self) -> &Anchors {
        self.anchors.get_or_init(|| {
            let clock = std::time::Instant::now();
            let anchors = self
                .with(|module, facts, _, _| {
                    Anchors::build(&module.program, module.source(), &facts.scoping)
                })
                .unwrap_or_default();
            self.anchors_time.set(clock.elapsed());
            anchors
        })
    }

    /// The tree, its facts and the checks' options, for `read`.
    pub fn with<R>(
        &self,
        read: impl FnOnce(
            &Module<'_>,
            &Facts,
            Option<&solid_plan::Plans>,
            &solid_semantic::AnalysisOptions<'_>,
        ) -> R,
    ) -> Option<R> {
        let session = self.session.as_ref()?.borrow();
        let facts = session.computed_facts()?;
        Some(read(
            session.module(),
            facts,
            session.computed_plans(),
            session.options(),
        ))
    }

    /// The render plans, built on first use (the checks' analysis does not need them).
    pub fn ensure_plans(&self) -> bool {
        let Some(session) = &self.session else {
            return false;
        };
        let mut session = session.borrow_mut();
        if session.computed_plans().is_some() {
            return true;
        }
        let needs = solid_semantic::Needs::JSX
            | solid_semantic::Needs::STATIC_VALUES
            | solid_semantic::Needs::BUILTIN_SHADOWING
            | solid_semantic::Needs::SHOW
            | solid_semantic::Needs::PLANS;
        session.analyze_jsx(needs).is_ok()
    }
}

/// The per-file path the hosts run today, for the same rules: load, analyze for checks, run
/// every rule on the whole module. The equivalence gate's reference.
pub fn scratch(path: &str, text: &str, checks: &Checks) -> Vec<Diagnostic> {
    let allocator = Allocator::default();
    let front = match solid_frontend::load(&allocator, path, text, &LoadOptions::default()) {
        Ok(front) => front,
        Err(error) => return vec![error],
    };
    let transform = checks.transform(path);
    let mut session = Session::new(&allocator, front.module, path, transform.analysis());
    if let Err(error) = solid_compile::analyze_for_checks(
        &mut session,
        &AnalyzeOptions::new(&transform),
        &checks.rules,
    ) {
        return vec![error];
    }
    let facts = session.computed_facts().expect("analyzed");
    solid_check::run(
        session.module(),
        facts,
        session.computed_plans(),
        session.options(),
        &checks.rules,
    )
}

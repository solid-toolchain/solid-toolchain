//! The per-file analysis session (ARCHITECTURE.md D1): one module, one [`AnalysisOptions`], and
//! the slots every consumer of a run reads instead of deriving them again.
//!
//! # Slots
//!
//! | Slot | Accessor | Filled |
//! | --- | --- | --- |
//! | document (source, path) | [`Session::document`] | when the session is made |
//! | parse (the tree in the caller's arena) | [`Session::module`] | when the session is made: a module that does not parse has no session |
//! | line index | [`Session::lines`] | on the first position anything renders (dev `loc`, refresh `location`, a diagnostic) |
//! | scoping | [`Session::scoping`] | on the first request for scopes or facts |
//! | facts | [`Session::facts`] | on the first request; grown (on the same scoping) when a later request needs more |
//! | plans | [`Session::analyze_jsx`] | on the first request: precheck, facts, `solid_plan::build` |
//! | diagnostics | [`Session::diagnostics`] | as passes, checks ([`Session::run_checks`]) and the emit report them |
//!
//! Each slot is computed at most once per *generation* of the tree. Every slot is a plain typed
//! field: there is no registry, and a missing slot is a compile error.
//!
//! # Mutation
//!
//! Facts and plans refer to the tree by `NodeId` and `SymbolId`, never by reference, and are
//! only true of the tree they were computed on. The session therefore hands out the tree
//! mutably in exactly four ways, each of which ends the analysis of the current generation:
//!
//! - [`Session::run_passes`]: a pass stage (refresh hoists and wraps declarations, naming adds
//!   arguments). It reads the facts of the current generation, runs, and empties the scoping,
//!   facts and plans slots; the next request re-analyzes the tree the passes left (DESIGN.md:
//!   the JSX pass analyzes the tree refresh left).
//! - [`Session::edit`]: an edit that reports whether it changed the tree (the attribute-value
//!   normalization); it empties the same slots.
//! - [`Session::module_mut`]: any other edit; it empties the same slots.
//! - [`Session::into_parts`]: the emit. It consumes the session, so nothing can read the
//!   analysis of a tree the emit has changed.
//!
//! [`Session::generation`] counts the first three; it is what a consumer that keeps something
//! derived from the tree (a node id, a fact) checks before reusing it.
//!
//! # Scoping kept across a stage that changed nothing
//!
//! A pass stage or an [`Session::edit`] that leaves the tree as it was (no pass reported a
//! change, the edit returned `false`) still ends the generation, but the next one starts with
//! the scoping of the one before instead of building it again. That is sound because the
//! scoping is a function of the tree alone (`solid_semantic::current`), and it holds by these
//! invariants, which debug builds assert on every such stage:
//!
//! - a pass that changes the tree calls `PassCx::mark_changed`, and an edit that changes it
//!   returns `true` (the tree is compared, by content, with a copy taken before);
//! - the kept scoping and the ids in the tree are what building the scoping of the tree now
//!   gives (`solid_semantic::current::check`; nothing changes a scoping once built).
//!
//! Facts and plans are not kept: the next request computes what it asks for on that scoping,
//! exactly as it would on a rebuilt one. On the passes path most modules are changed by a pass
//! (refresh registers every component), and those are analyzed again from scratch: keeping
//! their scoping current would mean renumbering every node, scope and symbol after the first
//! edit, which is what building it does.
//!
//! The document's source and line index never change: passes only add generated nodes, whose
//! spans are empty or point into the same source.
//!
//! # The arena
//!
//! The oxc arena outlives the session and is the caller's (`&'a Allocator`): `transform` keeps
//! one on its stack for the call, `compile_program`'s caller built its program in its own. The
//! session owns everything else. Facts and plans own their data, so what [`Session::into_parts`]
//! returns outlives the tree.

use oxc_allocator::Allocator;
use solid_kernel::location::LineIndex;
use solid_kernel::{Diagnostic, Diagnostics, Document, Severity, SourceType};
use solid_passes::{Pass, PassCx, ServerFunctions};
use solid_plan::Plans;
use solid_semantic::{AnalysisOptions, Facts, Needs, Scoping};
use solid_syntax::Module;

/// One file's analysis for one [`AnalysisOptions`] (see the module documentation).
pub struct Session<'a, 'o> {
    allocator: &'a Allocator,
    path: &'o str,
    options: AnalysisOptions<'o>,
    module: Module<'a>,
    generation: u32,
    /// How many times the scoping was built (`Session::scoping_builds`).
    scoping_builds: u32,
    lines: LineIndex,
    /// Scopes built before any facts asked for them; facts take them over.
    scoping: Option<Scoping>,
    facts: Option<FactsSlot>,
    plans: Option<Plans>,
    /// The lint rules' facts slots (`solid_check::Shared`), filled by the rules of this
    /// generation's check runs and read by the project's cross-module rule
    /// ([`Session::checked`]); dropped with the generation. Made for the first check run or
    /// reader: a compile that runs no rule never holds them.
    checks: Option<Box<solid_check::Shared>>,
    diagnostics: Diagnostics,
    /// The checks read Solid's identity where the host can still ask for it ([`Identity`]).
    identity: Option<Identity>,
}

struct FactsSlot {
    needs: Needs,
    /// Whether `facts.scoping` was built (`solid_semantic::needs_scoping`), so that a later
    /// request for more facts can take it over.
    scoped: bool,
    facts: Facts,
}

/// The facts and plans of the JSX transform, borrowed from the session that computed them.
#[derive(Debug, Clone, Copy)]
pub struct JsxAnalysis<'s> {
    pub facts: &'s Facts,
    pub plans: &'s Plans,
}

/// What a pass stage ([`Session::run_passes`]) reports.
pub struct PassesRun {
    /// Whether a pass changed the tree.
    pub changed: bool,
    /// What the server-function pass extracted.
    pub server_functions: ServerFunctions,
}

/// A consumed session ([`Session::into_parts`]): the tree to change and print, and the analysis
/// of it as the session left it.
pub struct Parts<'a> {
    pub allocator: &'a Allocator,
    pub module: Module<'a>,
    pub facts: Option<Facts>,
    pub plans: Option<Plans>,
    pub lines: LineIndex,
    pub diagnostics: Diagnostics,
    pub identity: Option<Identity>,
}

/// The checks' diagnostics that hold only if the host's resolver keeps Solid's packages in
/// place where it can still ask (#86): those of the rules whose outcome rests on it
/// (`solid_check::identity_rules`). Kept apart from the session's diagnostics, so no pass, no
/// pass stage's error check ([`Session::run_passes`], [`Session::first_error`]) and no emit
/// fails on them or stops early: the host decides, or checks again with the entry opaque.
/// Every other rule's diagnostics are the session's, and fail the compile as without it.
#[derive(Clone, Debug, Default)]
pub struct Identity {
    pub diagnostics: Vec<Diagnostic>,
}

impl Identity {
    /// Splits a check run's diagnostics: those of `rules` (the rules whose outcome rests on the
    /// identity) are recorded here and removed from `found`.
    pub fn take(slot: &mut Option<Identity>, rules: &[&'static str], found: &mut Vec<Diagnostic>) {
        if rules.is_empty() {
            return;
        }
        let (deferred, kept): (Vec<_>, Vec<_>) = std::mem::take(found)
            .into_iter()
            .partition(|diagnostic| rules.contains(&diagnostic.code));
        *found = kept;
        if !deferred.is_empty() {
            slot.get_or_insert_with(Identity::default)
                .diagnostics
                .extend(deferred);
        }
    }
}

impl<'a, 'o> Session<'a, 'o> {
    /// A session over a module already built in `allocator` (parsed, lowered from TSRX, or a
    /// frontend's program). `path` names the file in maps and diagnostics.
    pub fn new(
        allocator: &'a Allocator,
        module: Module<'a>,
        path: &'o str,
        options: AnalysisOptions<'o>,
    ) -> Self {
        Self {
            allocator,
            path,
            options,
            module,
            generation: 0,
            scoping_builds: 0,
            lines: LineIndex::default(),
            scoping: None,
            facts: None,
            plans: None,
            checks: None,
            diagnostics: Diagnostics::default(),
            identity: None,
        }
    }

    /// A session over `source` parsed as `source_type`; the parser's error when it does not
    /// parse.
    pub fn parse(
        allocator: &'a Allocator,
        source: &'a str,
        path: &'o str,
        source_type: SourceType,
        options: AnalysisOptions<'o>,
    ) -> Result<Self, Diagnostic> {
        let module = solid_syntax::parse_source(allocator, source, source_type)?;
        Ok(Self::new(allocator, module, path, options))
    }

    pub fn allocator(&self) -> &'a Allocator {
        self.allocator
    }

    /// The source and the path the session was made with.
    pub fn document(&self) -> Document<'_> {
        Document::new(self.module.source(), self.path)
    }

    pub fn source(&self) -> &'a str {
        self.module.source()
    }

    pub fn path(&self) -> &'o str {
        self.path
    }

    /// The key every fact and plan of the session is computed under.
    pub fn options(&self) -> &AnalysisOptions<'o> {
        &self.options
    }

    /// The tree as the last mutation left it.
    pub fn module(&self) -> &Module<'a> {
        &self.module
    }

    /// How many times the tree was handed out mutably ([`Session::run_passes`],
    /// [`Session::module_mut`]); each ended the analysis of the generation before.
    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// How many times the session built the tree's scoping: once per generation that asked for
    /// it, less the generations that started with the scoping of the one before.
    pub fn scoping_builds(&self) -> u32 {
        self.scoping_builds
    }

    /// The source's line index (filled on the first position asked for).
    pub fn lines(&self) -> &LineIndex {
        &self.lines
    }

    /// Babel's `loc` for a byte offset of the source (1-based line, 0-based UTF-16 column).
    pub fn line_column(&self, offset: u32) -> (usize, usize) {
        self.lines.line_column(self.module.source(), offset)
    }

    /// The diagnostics passes and checks have reported so far.
    pub fn diagnostics(&self) -> &Diagnostics {
        &self.diagnostics
    }

    /// The session's diagnostics, then those of checks whose outcome rests on Solid's identity
    /// where the host can still ask ([`Identity`]): every report, for a host that reads them
    /// all.
    pub fn all_diagnostics(&self) -> Vec<Diagnostic> {
        self.diagnostics
            .iter()
            .chain(
                self.identity
                    .iter()
                    .flat_map(|identity| &identity.diagnostics),
            )
            .cloned()
            .collect()
    }

    /// The tree's scopes and symbols.
    pub fn scoping(&mut self) -> &Scoping {
        if self.facts.as_ref().is_some_and(|slot| slot.scoped) {
            return &self.facts.as_ref().expect("checked").facts.scoping;
        }
        if self.scoping.is_none() {
            self.scoping_builds += 1;
            self.scoping = Some(solid_semantic::build_scoping(&self.module));
        }
        self.scoping.as_ref().expect("filled")
    }

    /// The tree and its scopes ([`Session::scoping`]), for a reader of both.
    pub fn scoped(&mut self) -> (&Module<'a>, &Scoping) {
        self.scoping();
        let scoping = match &self.facts {
            Some(slot) if slot.scoped => &slot.facts.scoping,
            _ => self.scoping.as_ref().expect("filled"),
        };
        (&self.module, scoping)
    }

    /// The tree, its scoping and the lint rules' facts slots of this generation
    /// (`solid_check::Shared`, which [`Session::run_checks`] fills): for a reader beside the rules
    /// (the project's cross-module rule) to read the same slots, never derive them again.
    /// The slots answer whether code outside the module's elements may write them
    /// (`solid_check::prime_writers_outside`), whether or not a lint rule ran.
    pub fn checked(&mut self) -> (&Module<'a>, &Scoping, &solid_check::Shared) {
        self.facts(solid_check::NEEDS);
        {
            let facts = &self.facts.as_ref().expect("filled").facts;
            let slots = self.checks.get_or_insert_with(shared);
            solid_check::prime_writers_outside(
                &self.module,
                facts,
                self.plans.as_ref(),
                &self.options,
                slots,
            );
        }
        self.scoping();
        let scoping = match &self.facts {
            Some(slot) if slot.scoped => &slot.facts.scoping,
            _ => self.scoping.as_ref().expect("filled"),
        };
        let checks = self.checks.get_or_insert_with(shared);
        (&self.module, scoping, checks)
    }

    /// The facts `needs` asks for, computed once per generation. A request for facts the slot
    /// does not hold computes the union of both requests on the scopes already built.
    pub fn facts(&mut self, needs: Needs) -> &Facts {
        let held = self.facts.as_ref().map(|slot| slot.needs);
        if held.is_none_or(|held| !held.contains(needs)) {
            let needs = held.map_or(needs, |held| held | needs);
            let previous = self
                .facts
                .take()
                .filter(|slot| slot.scoped)
                .map(|slot| slot.facts.into_scoping());
            let scoped = previous.is_some()
                || self.scoping.is_some()
                || solid_semantic::needs_scoping(&self.module, needs, &self.options);
            let scoping = if scoped {
                previous.or_else(|| self.scoping.take()).unwrap_or_else(|| {
                    self.scoping_builds += 1;
                    solid_semantic::build_scoping(&self.module)
                })
            } else {
                Scoping::default()
            };
            let facts = solid_semantic::analyze_scoped(&self.module, scoping, needs, &self.options);
            self.facts = Some(FactsSlot {
                needs,
                scoped,
                facts,
            });
        }
        &self.facts.as_ref().expect("filled").facts
    }

    /// The facts this generation has computed so far, without computing any: for reading them
    /// beside the tree ([`Session::module`]) once [`Session::facts`] filled the slot.
    pub fn computed_facts(&self) -> Option<&Facts> {
        self.facts.as_ref().map(|slot| &slot.facts)
    }

    /// The plans this generation has computed so far ([`Session::analyze_jsx`]).
    pub fn computed_plans(&self) -> Option<&Plans> {
        self.plans.as_ref()
    }

    /// The JSX transform's facts (`needs`) and render plans: the precheck (a module that is not
    /// JavaScript fails before analysis), the facts, and `solid_plan::build`, each once per
    /// generation.
    pub fn analyze_jsx(&mut self, needs: Needs) -> Result<JsxAnalysis<'_>, Diagnostic> {
        if self.plans.is_none() {
            solid_plan::precheck(&self.module)?;
            self.facts(needs);
            let facts = &self.facts.as_ref().expect("filled").facts;
            let plans = solid_plan::build(&self.module, facts, &self.options)
                .map_err(|error| error.diagnostic())?;
            self.plans = Some(plans);
        } else {
            self.facts(needs);
        }
        Ok(JsxAnalysis {
            facts: &self.facts.as_ref().expect("filled").facts,
            plans: self.plans.as_ref().expect("filled"),
        })
    }

    /// Runs `rules` (read-only checks, ARCHITECTURE.md D6) on the tree and the facts of the
    /// current generation, and the plans when [`Session::analyze_jsx`] computed them; their
    /// diagnostics join the session's. Nothing is invalidated: a check never changes the tree.
    /// The facts a check reads ([`solid_check::NEEDS`]) are a subset of the JSX transform's, so
    /// on a session the transform analyzed this computes nothing.
    pub fn run_checks(&mut self, rules: &[solid_check::RuleSetting]) {
        if rules.is_empty() {
            return;
        }
        self.facts(solid_check::NEEDS);
        let Self {
            module,
            options,
            facts,
            plans,
            checks,
            diagnostics,
            identity,
            ..
        } = self;
        let facts = &facts.as_ref().expect("filled").facts;
        let slots = checks.get_or_insert_with(shared);
        let solid_check::Checked {
            diagnostics: mut found,
            pending,
            ..
        } = solid_check::run_typed(module, facts, plans.as_ref(), options, rules, slots);
        solid_check::types::resolve_unknown(&mut found, &pending);
        Identity::take(
            identity,
            &solid_check::identity_rules(options, slots),
            &mut found,
        );
        for diagnostic in found {
            diagnostics.push(diagnostic);
        }
    }

    /// [`Session::run_checks`], keeping the cases the rules leave to the type layer
    /// (`solid_check::types`, ARCHITECTURE.md D12): the diagnostics the facts decide join the
    /// session's, the pending cases are returned for a host with a type oracle to resolve, with
    /// the questions' tokens that name an import (for a host with the module summaries).
    pub fn run_checks_typed(
        &mut self,
        rules: &[solid_check::RuleSetting],
    ) -> (
        Vec<solid_check::types::Pending>,
        Vec<solid_check::types::ImportedToken>,
        solid_check::Unattested,
    ) {
        if rules.is_empty() {
            return (Vec::new(), Vec::new(), solid_check::Unattested::No);
        }
        self.facts(solid_check::NEEDS);
        let Self {
            module,
            options,
            facts,
            plans,
            checks,
            diagnostics,
            ..
        } = self;
        let facts = &facts.as_ref().expect("filled").facts;
        let checked = solid_check::run_typed(
            module,
            facts,
            plans.as_ref(),
            options,
            rules,
            checks.get_or_insert_with(shared),
        );
        for diagnostic in checked.diagnostics {
            diagnostics.push(diagnostic);
        }
        (checked.pending, checked.imported, checked.unattested)
    }

    /// The tree, to change: ends the current generation's analysis.
    pub fn module_mut(&mut self) -> &mut Module<'a> {
        self.invalidate();
        &mut self.module
    }

    /// Runs `edit` on the tree; it returns whether it changed it. Ends the current generation's
    /// analysis; the next one starts with the scoping already built when nothing changed.
    pub fn edit(&mut self, edit: impl FnOnce(&'a Allocator, &mut Module<'a>) -> bool) -> bool {
        #[cfg(debug_assertions)]
        let copies = Allocator::default();
        #[cfg(debug_assertions)]
        let before = oxc_allocator::CloneIn::clone_in(&self.module.program, &copies);
        let changed = edit(self.allocator, &mut self.module);
        #[cfg(debug_assertions)]
        if !changed {
            assert_unchanged(&before, &self.module, "an edit that reported no change");
        }
        self.end_generation(changed);
        changed
    }

    /// Runs `passes` in order on the tree, on the facts of the current generation (the union of
    /// what they need), stopping at the first pass that reports an error, which is returned.
    /// Then ends the generation: the next request analyzes the tree the passes left (on the
    /// scoping already built when no pass changed it). Nothing runs, and nothing is
    /// invalidated, for no passes.
    pub fn run_passes(&mut self, passes: &[&dyn Pass]) -> Result<PassesRun, Diagnostic> {
        if passes.is_empty() {
            return Ok(PassesRun {
                changed: false,
                server_functions: ServerFunctions::default(),
            });
        }
        let needs = passes
            .iter()
            .fold(Needs::default(), |needs, pass| needs | pass.needs());
        self.facts(needs);
        #[cfg(debug_assertions)]
        let copies = Allocator::default();
        #[cfg(debug_assertions)]
        let before = oxc_allocator::CloneIn::clone_in(&self.module.program, &copies);
        let Self {
            allocator,
            module,
            lines,
            facts,
            diagnostics,
            ..
        } = self;
        let facts = &facts.as_ref().expect("filled").facts;
        let mut cx = PassCx::new(allocator, facts, diagnostics, lines);
        for pass in passes {
            pass.run(module, &mut cx);
            if cx.diagnostics.has_errors() {
                break;
            }
        }
        let run = PassesRun {
            changed: cx.changed(),
            server_functions: std::mem::take(&mut cx.server_functions),
        };
        #[cfg(debug_assertions)]
        if !run.changed {
            assert_unchanged(&before, &self.module, "a pass that reported no change");
        }
        self.end_generation(run.changed);
        match self.first_error() {
            Some(error) => Err(error),
            None => Ok(run),
        }
    }

    /// The first error reported so far.
    pub fn first_error(&self) -> Option<Diagnostic> {
        self.diagnostics
            .iter()
            .find(|diagnostic| diagnostic.severity == Severity::Error)
            .cloned()
    }

    /// Ends the session: the tree, with the analysis of its current generation.
    pub fn into_parts(self) -> Parts<'a> {
        Parts {
            allocator: self.allocator,
            module: self.module,
            facts: self.facts.map(|slot| slot.facts),
            plans: self.plans,
            lines: self.lines,
            diagnostics: self.diagnostics,
            identity: self.identity,
        }
    }

    fn invalidate(&mut self) {
        self.generation += 1;
        self.scoping = None;
        self.facts = None;
        self.plans = None;
        self.checks = None;
    }

    /// Ends the generation after a stage that `changed` the tree or not; see "Scoping kept
    /// across a stage that changed nothing" in the module documentation.
    fn end_generation(&mut self, changed: bool) {
        let kept = if changed {
            None
        } else {
            match self.facts.take() {
                Some(slot) if slot.scoped => Some(slot.facts.into_scoping()),
                _ => self.scoping.take(),
            }
        };
        self.invalidate();
        if let Some(scoping) = kept {
            #[cfg(debug_assertions)]
            if let Err(difference) = solid_semantic::current::check(&self.module, &scoping) {
                panic!("the scoping kept for an unchanged tree is stale: {difference}");
            }
            self.scoping = Some(scoping);
        }
    }
}

#[cfg(debug_assertions)]
/// Panics unless `module`'s tree has the content of `before`, a copy taken before a stage that
/// reported no change (debug builds).
fn assert_unchanged(before: &oxc_ast::ast::Program<'_>, module: &Module<'_>, what: &str) {
    assert!(
        oxc_span::ContentEq::content_eq(before, &module.program),
        "{what} changed the tree"
    );
}

/// A generation's lint facts slots, with the emitters' layout lent to the template verdicts
/// (`solid_check::CheckCx::invalid_templates`).
fn shared() -> Box<solid_check::Shared> {
    Box::new(solid_check::Shared::with_layout(crate::verdicts::layout))
}

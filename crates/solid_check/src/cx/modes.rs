//! Mode reachability (FACTS.md M, `solid_semantic::modes`, and through the call graph,
//! `solid_semantic::called`): [`CheckCx::modes`], [`CheckCx::called`] and [`CheckCx::reach`].
//!
//! Question: does this node run in the client build, in the server build, in both, or in
//! neither? Answer: `Reach { client, server }`, each `Run::{Runs, Never, Unknown(Why)}`.
//! Confident core: the module documentation of `solid_semantic::modes` (`Never` only where a
//! condition the constants fold in that build, an abrupt completion, or an unreferenced function
//! declaration rules it out; `Runs` only where every condition on the way folds in its favour;
//! `isServer` from `@solidjs/web` bound per build, `window`/`document` objects in the client
//! build; every other undecided condition `Unknown` with its reason: runtime data, the
//! environment, an entangled module, a module too deep). One walk per module (two in a module
//! that reads its environment), answers kept as sorted ranges, queried by binary search.
//! Above the depth gate ([`CheckCx::depth`]) every answer is `Unknown(TooDeep)`. A function
//! whose every way to run is a site of the module that never runs in a build never runs there
//! either ([`CheckCx::called`]: the call graph is built only where a mode answer is `Never`).
//!
//! Executes (research F1, `solid_semantic::executes`): [`CheckCx::executes`] — the node at a
//! span runs at least once in a build: reach (above), completion of what its function evaluates
//! before it ([`CheckCx::completion`], `solid_semantic::effects::Oracle::completes`), and
//! invocation of its function from an entry (the module, an exported component under the
//! lifetime premise, a local component's render site that runs, a compute function written in
//! place to a proven memo or effect that runs). Built lazily per build, on first ask; the
//! completion record once per module, for it and for `no-write-in-pure-computation`.
//!
//! Effective writes (research F2, `solid_semantic::writes`): [`CheckCx::flips`] — a plain
//! signal provably flips its truthiness after a component's run read it, in the client build,
//! through a listener or a timer. What every question of a module shares is found once, on the
//! first (`solid_semantic::writes::Module`); each question then reads its owner's code.

use std::cell::{OnceCell, RefCell};

use rustc_hash::FxHashMap;

use oxc_syntax::{node::NodeId, symbol::SymbolId};
use solid_kernel::Span;
use solid_semantic::called::Called;
use solid_semantic::calls::{Calls, FnId, FunctionKind, Scheduled, Unrun, UseKind, When};
use solid_semantic::components::ComponentShapes;
use solid_semantic::effects::{Ask, Attests, Builds, Completion, Context, Kind, Oracle, Runs};
use solid_semantic::executes::{Entries, Exec, Executes, Why};
use solid_semantic::host::{Build, Initialized, Known, OutputMode};
use solid_semantic::instrumentation::Premise;
use solid_semantic::intrinsics::Builtin;
use solid_semantic::modes::{MetaEnv, Modes, Reach, ServerDom};
use solid_semantic::starvation::Window;
use solid_semantic::values::Exported;
use solid_semantic::writes::{Choice, Flip, Module, Writes};

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    modes: OnceCell<Modes>,
    /// The mode facts with the host's server-function pass read ([`CheckCx::reach`]); `None`
    /// where it extracts nothing from the module.
    extracted: OnceCell<Option<Modes>>,
    /// The functions proven never run, per build; `None` where nothing can be.
    called: OnceCell<Option<Called>>,
    /// The record `completes` reads (`None`: the call graph is opaque).
    completion: OnceCell<Option<Completion>>,
    /// The functions each build invokes (client, server).
    executes: [OnceCell<Executes>; 2],
    /// What fact F2's questions share (`solid_semantic::writes::Module`): one visit of the
    /// module, on the first question.
    writes: OnceCell<Module>,
    /// Fact F2's answers, by question (`CheckCx::flips`, `CheckCx::flips_choice`): each reads
    /// its owner's code, so a question asked again (one signal read by many classes) is
    /// answered once.
    flips: RefCell<FxHashMap<(SymbolId, FnId), Option<Flip>>>,
    choices: RefCell<FxHashMap<(SymbolId, FnId), Option<Choice>>>,
    /// [`CheckCx::settle_writes`], on first use.
    settle_writes: OnceCell<bool>,
    /// [`CheckCx::import_initialized`], by import binding: the oracles ask it at every read
    /// they judge, and the host's answer resolves the specifier each time.
    initialized: RefCell<FxHashMap<SymbolId, bool>>,
    /// [`CheckCx::settle_writes_of`], by setter, on first use.
    settle_writes_of: RefCell<FxHashMap<SymbolId, bool>>,
    /// The plain bindings by the function they hold, on first use.
    bound: OnceCell<FxHashMap<FnId, Vec<SymbolId>>>,
}

impl CheckCx<'_, '_> {
    /// Whether code that may run before the first render settles may write a signal or a store
    /// the module creates (`components-return-once`, #318, #343). Such a write commits at the
    /// first flush, while the component's run read the value before it (writes are staged), so
    /// a fix that moves the condition into JSX changes what that render settles to (the fix
    /// check compares that state).
    ///
    /// A setter ([`Calls::setter`], through its plain aliases), not of a signal proven never to
    /// change ([`Calls::never`]), that is:
    /// - called ([`UseKind::Call`]) in code that may run then ([`settles`]: anything but an
    ///   `onCleanup` callback, a function nothing runs, and a native element's event handler
    ///   no event before the render settles may reach, [`CheckCx::listener_settles`]), or in a
    ///   component's props (the receiving component may run that getter anywhere); an exported
    ///   function (component-shaped or not) included: an importer may call it before `render()`
    ///   (the unseen-caller premise, #345);
    /// - or passed on in any way but a read of a property or `typeof` (an argument, a JSX
    ///   value, a member call such as `setS.bind`, stored, exported): whoever receives it may
    ///   call it then.
    ///
    /// A use in code proven never to run in either build, on steps every build keeps
    /// (`CheckCx::dead_in_every_build`), is none. Once per module.
    pub fn settle_writes(&self) -> bool {
        *self.shared.modes.settle_writes.get_or_init(|| {
            let calls = self.calls();
            // A signal proven never to change (`Calls::never`: every write its literal, or
            // none that runs) changes no render, whoever writes it.
            calls
                .setter_pairs()
                .filter(|&(getter, _)| calls.never(getter).is_none())
                .any(|(_, setter)| self.settle_writes_of(setter))
        })
    }

    /// [`CheckCx::settle_writes`] of the one setter `setter` (a [`Calls::setter`]): for a test
    /// that reads no source but plain signals (`Calls::plain_signal`), whose values only their
    /// setters change. Once per setter.
    pub fn settle_writes_of(&self, setter: SymbolId) -> bool {
        if let Some(&known) = self.shared.modes.settle_writes_of.borrow().get(&setter) {
            return known;
        }
        let calls = self.calls();
        let mut seen = rustc_hash::FxHashSet::default();
        let mut work = vec![setter];
        let found = 'walk: {
            while let Some(binding) = work.pop() {
                for (_, used) in calls.uses(binding) {
                    solid_kernel::work::tick();
                    match used.kind {
                        UseKind::Alias(alias) => {
                            if seen.insert(alias) {
                                work.push(alias);
                            }
                        }
                        // Code proven never to run in either build writes nothing: a literal
                        // branch, after a certain throw every build keeps
                        // (`CheckCx::dead_in_every_build`: what is left out may write here).
                        _ if self.dead_in_every_build(used.span, Build::Client)
                            && self.dead_in_every_build(used.span, Build::Server) => {}
                        UseKind::Call { .. } if used.props => break 'walk true,
                        UseKind::Call { .. } => match settles(calls, used.from) {
                            Settles::Yes => break 'walk true,
                            Settles::No => {}
                            Settles::Listener(function) => {
                                if self.listener_settles(function) {
                                    break 'walk true;
                                }
                            }
                        },
                        UseKind::Typeof | UseKind::Member { .. } => {}
                        // An export (#345): an importer may call the setter before `render()`
                        // (the unseen-caller premise).
                        _ => break 'walk true,
                    }
                }
            }
            false
        };
        self.shared
            .modes
            .settle_writes_of
            .borrow_mut()
            .insert(setter, found);
        found
    }

    /// The plain bindings that hold `function` (`Calls::bound_pairs`), by a map built on first
    /// use.
    pub(super) fn bindings_of(&self, function: FnId) -> Vec<SymbolId> {
        let calls = self.calls();
        self.shared
            .modes
            .bound
            .get_or_init(|| {
                let mut map: FxHashMap<FnId, Vec<SymbolId>> = FxHashMap::default();
                for (symbol, function) in calls.bound_pairs() {
                    solid_kernel::work::tick();
                    map.entry(function).or_default().push(symbol);
                }
                map
            })
            .get(&function)
            .cloned()
            .unwrap_or_default()
    }
}

impl CheckCx<'_, '_> {
    /// The module's mode reachability, computed on first use, on the module's constants
    /// ([`CheckCx::values`]) and imports, with the flags of `import.meta.env` the host attests
    /// ([`CheckCx::meta_env`]).
    pub fn modes(&self) -> &Modes {
        self.shared.modes.modes.get_or_init(|| {
            if self.depth().is_err() {
                return Modes::opaque();
            }
            let outside = self.outside();
            Modes::find_with(
                &self.module.program,
                &self.facts.scoping,
                self.imports(),
                Some(self.values()),
                outside
                    .as_ref()
                    .map(|outside| outside as &dyn solid_semantic::values::Outside),
                self.meta_env(),
                solid_semantic::modes::ServerDom::Unknown,
            )
        })
    }

    /// The flags of `import.meta.env` the host attests (`RenderConfig::vite_env`): Vite's `SSR`
    /// per build, and `DEV` where the host also knows `dev`. Nothing for a test runner's module,
    /// nor where the host does not attest Vite (research 2.10: never a default).
    pub fn meta_env(&self) -> MetaEnv {
        let render = self.render_config();
        if render.vite_env != Known::Known(true) || self.options.host.test_module {
            return MetaEnv::default();
        }
        MetaEnv {
            ssr: true,
            dev: render.dev.known().copied(),
        }
    }

    /// The functions of the module proven never run in a build because every site that runs
    /// them never runs there (`solid_semantic::called`), computed on first use, only for a
    /// module the mode facts rule something out in. `None` where nothing can be.
    pub fn called(&self) -> Option<&Called> {
        self.shared
            .modes
            .called
            .get_or_init(|| {
                let modes = self.modes();
                if !modes.any_never() {
                    return None;
                }
                Called::find(
                    &self.module.program,
                    modes,
                    self.calls(),
                    self.server_directive(),
                )
            })
            .as_ref()
    }

    /// The host's server-function directive, as `Called::find` reads it.
    pub(crate) fn server_directive(&self) -> Known<Option<&str>> {
        match &self.render_config().server_directive {
            Known::Known(directive) => Known::Known(directive.as_deref()),
            Known::Unknown => Known::Unknown,
        }
    }

    /// The mode facts with the functions the host's server-function pass extracts read
    /// (`Modes::find_extracted`: each one's parameters and body never run in the client build,
    /// and in the server build wherever either build creates it), computed on first use, only
    /// where the host attests the pass (`RenderConfig::server_directive` known and set) and it
    /// extracts a function from the module ([`CheckCx::server_functions`]). `None` otherwise:
    /// there they are [`CheckCx::modes`]. Opaque above the depth gate.
    ///
    /// [`CheckCx::modes`] keeps the creation's reach in an extracted body: it is the
    /// server-function pass's own view of the module ([`CheckCx::pass_modes`]), whose capture
    /// check reads it.
    fn extracted_modes(&self) -> Option<&Modes> {
        self.shared
            .modes
            .extracted
            .get_or_init(|| self.find_extracted(ServerDom::Unknown))
            .as_ref()
    }

    /// The mode facts with the functions the host's server-function pass extracts read, under
    /// the premise `dom` on the server's `document`, with the entanglement of the mode facts
    /// without them under the same premise ([`CheckCx::modes`],
    /// [`CheckCx::modes_without_document`]): outside the extracted bodies, their answers.
    /// `None` where the host attests no pass or it extracts nothing from the module
    /// ([`CheckCx::extracted_modes`]).
    pub(crate) fn find_extracted(&self, dom: ServerDom) -> Option<Modes> {
        let Known::Known(Some(directive)) = &self.render_config().server_directive else {
            return None;
        };
        let extracted = self.server_functions(directive);
        if extracted.is_empty() {
            return None;
        }
        if self.depth().is_err() {
            return Some(Modes::opaque());
        }
        let outside = self.outside();
        Some(Modes::find_extracted(
            &self.module.program,
            &self.facts.scoping,
            self.imports(),
            Some(self.values()),
            outside
                .as_ref()
                .map(|outside| outside as &dyn solid_semantic::values::Outside),
            self.meta_env(),
            dom,
            extracted,
            match dom {
                ServerDom::Unknown => self.modes(),
                ServerDom::Absent => self.modes_without_document(),
            },
        ))
    }

    /// Whether the node at `span` runs in each build: [`CheckCx::modes`]' answer, `Never` in a
    /// build where its function is proven never run ([`CheckCx::called`]).
    ///
    /// In a module the host's server-function pass extracts functions from, the answer of the
    /// mode facts with those functions read (`Modes::find_extracted`): in an extracted
    /// function's parameters and body (at any depth), `Never` in the client build (its
    /// reference fetches), and in the server build the body's own conditions under the join of
    /// its creation's reach in both builds (the server runs it whenever a reference from either
    /// build is called; ruling R), not the creation's condition in the server build.
    /// The call graph reads no such module ([`CheckCx::called`]: `Called::find` keeps out any
    /// module holding the host's directive), so nothing is added there.
    pub fn reach(&self, span: Span) -> Reach {
        if let Some(modes) = self.extracted_modes() {
            debug_assert!(self.called().is_none());
            return modes.of(span);
        }
        let reach = self.modes().of(span);
        match self.called() {
            Some(called) => called.reach(self.modes(), self.calls(), span.start, reach),
            None => reach,
        }
    }

    /// The record `Oracle::completes` reads (`solid_semantic::effects::Completion`), built on
    /// first use; `None` where the call graph is opaque (`eval`, `with`, a classic script, a
    /// module past the depth gate).
    pub fn completion(&self) -> Option<&Completion> {
        self.shared
            .modes
            .completion
            .get_or_init(|| {
                let calls = self.calls();
                (!calls.opaque()).then(|| {
                    Completion::of(
                        &self.module.program,
                        &self.facts.scoping,
                        calls,
                        self.imports(),
                        self.facts.jsx(),
                        Attests {
                            meta_env: self.meta_env().ssr,
                            // Fact M6, P3a: a component's tag compiles to `createComponent`,
                            // and its value goes to the DOM's or the server's renderer.
                            components: matches!(
                                self.render_config().generate.known(),
                                Some(OutputMode::Dom | OutputMode::Ssr | OutputMode::Web)
                            ),
                            // M14 W-b: the client build's templates are M6's (as
                            // [`CheckCx::template`] gates them). Fact M6, P4: an insert
                            // container runs at its place in the client build's template code;
                            // a dynamic attribute after the inserts only where the effect
                            // wrapper is attested on.
                            dom: matches!(
                                self.render_config().generate.known(),
                                Some(OutputMode::Dom | OutputMode::Web)
                            ),
                            effect_wrapper: self.render_config().effect_wrapper.known()
                                == Some(&true),
                            // Re-review of lane B: a listener another module subscribes, or one
                            // installed under any hook's name, throws as the module's own may:
                            // nothing past a store write is proven unless the host attests
                            // that no module installs one (part 6: per premise, a warning's).
                            observed: !self.uninstrumented(Premise::Warn)
                                || self.reaches_instrumentation(Premise::Warn),
                            // A read hook the module's own code may install (another
                            // module's is the premise, as before).
                            watched: self.reaches_instrumentation(Premise::Read),
                            // Lane B, item 1: a timer's read of a key's node runs no hook
                            // where the host proves the read premise and the module's own
                            // code reaches none.
                            reads_unhooked: self.uninstrumented(Premise::Read)
                                && !self.reaches_instrumentation(Premise::Read),
                        },
                        &|group| self.intrinsics().intact(group),
                    )
                    // S2: Solid 2.0.4's client `createUniqueId()` is `cl-${n}` while nothing
                    // hydrates: only where the host attests output that never hydrates
                    // (`hydratable: false`; unattested is unknown, M4) and proves Solid's
                    // identity.
                    .with_unique_ids(
                        self.render_config().hydratable.known() == Some(&false)
                            && self.solid_host().unproven.is_none(),
                    )
                })
            })
            .as_ref()
    }

    /// The oracle `completes` is asked through in `build`, handed to `run` with its question:
    /// the build's reach ([`CheckCx::reach`]), and an import proven initialized where it is one
    /// of Solid's own packages' and the host proves Solid's identity
    /// ([`CheckCx::solid_host`]), or the host proves it is `isServer` re-exported (Solid's
    /// packages import nothing of the module), or the host proves its binding initialized
    /// wherever the module reads it ([`CheckCx::import_initialized`]); an import foreign (ruling L,
    /// `Oracle::foreign`) where the host proves Solid's identity and its specifier is none of
    /// Solid's packages. Always the same for a build: what it proves of a
    /// module function is kept per build.
    pub fn completes_oracle<R>(&self, build: Build, run: impl FnOnce(&Oracle<'_>, Ask) -> R) -> R {
        let context = Context::default();
        let reach = |span| {
            let reach = self.reach(span);
            match build {
                Build::Client => reach.client,
                Build::Server => reach.server,
            }
        };
        let solid_proven = self.solid_host().unproven.is_none();
        let ready = |symbol: SymbolId| {
            solid_proven
                && (self.imports().from_solid(symbol)
                    || self.imported(symbol) == Some(Exported::IsServer))
                || self.import_initialized(symbol)
        };
        // Ruling L: an import of another module than Solid's is unseen code. Leaving Solid's own
        // packages (and every import, where the host proves no Solid identity) out is caution,
        // not what makes this sound: a barrel of the project's re-exporting `useContext` is
        // foreign all the same, and its top-level call that throws (no owner) makes the module
        // fail to load, so nothing renders the export and its `Proven` is vacuous (ruling L).
        let foreign = |symbol: SymbolId| {
            solid_proven
                && self
                    .imports()
                    .get(symbol)
                    .is_some_and(|import| !solid_semantic::is_solid_module(&import.source))
        };
        // Ruling L+: where nothing can read the module's bindings once its body fails
        // (`CheckCx::sealed`, research D2's own gate), an importer reaching an export implies
        // the body completed, unless D2 proves a certain throw at load in this build (W7: the
        // two never disagree). Asked once, only where ruling L alone does not prove it.
        let sealed = || {
            self.depth().is_ok()
                && self.sealed()
                && match build {
                    Build::Client => self.dead_load().client,
                    Build::Server => self.dead_load().server,
                } != solid_semantic::modes::Run::Never
        };
        let oracle = Oracle {
            scoping: &self.facts.scoping,
            context: &context,
            reach: &reach,
            ready: &ready,
            foreign: &foreign,
            sealed: &sealed,
            suspends: false,
            allow: None,
            contextual: false,
            flushing: false,
            loaded: false,
        };
        let ask = Ask {
            builds: match build {
                Build::Client => Builds::Client,
                Build::Server => Builds::Server,
            },
            suspends: false,
        };
        run(&oracle, ask)
    }

    /// Whether the host proves the binding the import `symbol` reads initialized wherever the
    /// module's code reads it (research F1, the read alone;
    /// [`solid_semantic::host::Host::initialized`]):
    ///
    /// - [`Initialized::Hoisted`]: a function declaration's binding, through ES modules alone,
    ///   initialized when its module is instantiated, inside an import cycle too (native ES
    ///   modules, Rolldown's output, Vite's dev server; a loader that reuses a module whose
    ///   evaluation failed reuses its hoisted functions too);
    /// - [`Initialized::Evaluated`]: a binding of a module that finishes running before any
    ///   code of this one runs (no import cycle through this module, over a complete graph),
    ///   where no loader hands out a module whose evaluation failed (were one to, its unset
    ///   `const` would throw where read, cycle or not: webpack under its defaults): the host
    ///   attests Vite (`RenderConfig::vite_env`; never a test runner's module, whose loader is
    ///   not attested), for Solid's own renderer (the compiler adds an import of its runtime
    ///   module, which the host's graph does not list: Solid's packages import nothing of the
    ///   project, a renderer's module may).
    ///
    /// Not proven: an import the host does not resolve (a CommonJS module, read through a
    /// getter in a bundle), a package's, a namespace whose modules are not all ES modules.
    pub fn import_initialized(&self, symbol: SymbolId) -> bool {
        // A host that answers nothing (a single file, no project): the module's imports are
        // not indexed for it.
        if self.options.host.ask_initialized.is_none() {
            return false;
        }
        if let Some(&known) = self.shared.modes.initialized.borrow().get(&symbol) {
            return known;
        }
        let known = self.ask_import_initialized(symbol);
        self.shared
            .modes
            .initialized
            .borrow_mut()
            .insert(symbol, known);
        known
    }

    /// [`CheckCx::import_initialized`], asked of the host.
    fn ask_import_initialized(&self, symbol: SymbolId) -> bool {
        let Some(import) = self.imports().get(symbol) else {
            return false;
        };
        match self
            .options
            .host
            .initialized(&import.source, &import.imported)
        {
            Some(Initialized::Hoisted) => true,
            Some(Initialized::Evaluated) => {
                let render = self.render_config();
                render.vite_env == Known::Known(true)
                    && !self.options.host.test_module
                    && matches!(
                        render.generate,
                        Known::Known(OutputMode::Dom | OutputMode::Ssr | OutputMode::Web)
                    )
            }
            None => false,
        }
    }

    /// Whether the node at `span` runs at least once in `build` (`solid_semantic::executes`,
    /// module documentation): `Exec::Proven`, or `Exec::Unknown` with the first premise that
    /// fails. The invoked functions are found once per build, on first ask.
    pub fn executes(&self, span: Span, build: Build) -> Exec {
        let Some(completion) = self.completion() else {
            return Exec::Unknown(Why::Opaque);
        };
        // The operand itself, not the parentheses around it, which no node of the facts holds.
        let Some(span) = solid_semantic::executes::unwrapped(self.source(), span) else {
            return Exec::Unknown(Why::Parenthesized);
        };
        let calls = self.calls();
        let cell = &self.shared.modes.executes[match build {
            Build::Client => 0,
            Build::Server => 1,
        }];
        self.completes_oracle(build, |oracle, ask| {
            let executes = cell
                .get_or_init(|| self.find_executes(completion, oracle, ask, Entries::default()));
            executes.of(calls, completion, oracle, span)
        })
    }

    /// Whether the function whose span is `span` (a function declaration or expression, an
    /// arrow, a method: a function of the call graph, parentheses around it aside) is created
    /// at least once in `build` (`solid_semantic::executes::Executes::created`): the node that
    /// creates it runs where it is written. [`CheckCx::executes`] at the same span asks
    /// whether it is invoked. `Exec::Unknown(Why::Opaque)` for any other span.
    pub fn created(&self, span: Span, build: Build) -> Exec {
        let Some(completion) = self.completion() else {
            return Exec::Unknown(Why::Opaque);
        };
        let Some(span) = solid_semantic::executes::unwrapped(self.source(), span) else {
            return Exec::Unknown(Why::Parenthesized);
        };
        let calls = self.calls();
        let id = calls.enclosing(span.start);
        let info = calls.get(id);
        if id == FnId::MODULE || info.kind != FunctionKind::Function || info.span != span {
            return Exec::Unknown(Why::Opaque);
        }
        let cell = &self.shared.modes.executes[match build {
            Build::Client => 0,
            Build::Server => 1,
        }];
        self.completes_oracle(build, |oracle, ask| {
            let executes = cell
                .get_or_init(|| self.find_executes(completion, oracle, ask, Entries::default()));
            executes.created(calls, completion, oracle, id)
        })
    }

    /// Fact M6's piece P1 in the client build (`solid_semantic::executes::Executes::template`,
    /// `Oracle::template`): `None` when every part of the template holding the native element
    /// `element` (its `JSXElement`'s node), but the one whose value is at `except`, is proven
    /// to complete, so that, the element created ([`CheckCx::executes`] at its tag), every
    /// compute of the template runs at creation. Only where the host attests the DOM output
    /// (`generate` the DOM's, or the web's: each build compiles for itself), never a universal
    /// or dynamic renderer's: the first part not proven, or an empty span, otherwise.
    pub fn template(&self, element: NodeId, except: Option<Span>) -> Option<Runs> {
        let unknown = Some(Runs {
            span: Span::empty(0),
            kind: Kind::Unlisted,
        });
        let Some(completion) = self.completion() else {
            return unknown;
        };
        if !matches!(
            self.render_config().generate.known(),
            Some(OutputMode::Dom | OutputMode::Web)
        ) {
            return unknown;
        }
        let cell = &self.shared.modes.executes[0];
        self.completes_oracle(Build::Client, |oracle, ask| {
            let executes = cell
                .get_or_init(|| self.find_executes(completion, oracle, ask, Entries::default()));
            executes.template(completion, oracle, ask, element, except)
        })
    }

    /// Fact M6's piece P2 in the client build (`solid_semantic::executes::Executes::survives`,
    /// `Oracle::after`): `None` when, once the template holding the native element `element`
    /// is created, nothing after it in the function holding it, nor after the site in each
    /// function on every way up to an entry, may complete abruptly, and each returns what the
    /// renderer takes as is: the template's owner stays alive, so its effect computes again on
    /// a change. Gated as [`CheckCx::template`] is: the first step not proven, or an empty
    /// span, otherwise.
    pub fn survives(&self, element: NodeId) -> Option<Runs> {
        let unknown = Some(Runs {
            span: Span::empty(0),
            kind: Kind::Unlisted,
        });
        let Some(completion) = self.completion() else {
            return unknown;
        };
        if !matches!(
            self.render_config().generate.known(),
            Some(OutputMode::Dom | OutputMode::Web)
        ) {
            return unknown;
        }
        let cell = &self.shared.modes.executes[0];
        let calls = self.calls();
        self.completes_oracle(Build::Client, |oracle, ask| {
            let executes = cell
                .get_or_init(|| self.find_executes(completion, oracle, ask, Entries::default()));
            executes.survives(calls, completion, oracle, ask, element)
        })
    }

    /// Whether the plain signal `getter` provably flips its truthiness after `owner`'s run read
    /// it, in the client build (`solid_semantic::writes`, fact F2): `Some` with the way its
    /// write runs, `None` unless proven. The DOM lays out a tag unless a universal renderer may
    /// own it; `executes` is [`CheckCx::executes`] in the client build.
    pub fn flips(&self, getter: SymbolId, owner: FnId) -> Option<Flip> {
        let cells = &self.shared.modes;
        if let Some(&flip) = cells.flips.borrow().get(&(getter, owner)) {
            return flip;
        }
        let flip = self.writes(|writes, module| writes.flips(module, getter, owner));
        cells.flips.borrow_mut().insert((getter, owner), flip);
        flip
    }

    /// [`CheckCx::flips`], and the choice of `return` the flip changes
    /// (`solid_semantic::writes::Writes::flips_choice`): the one `owner`'s first run takes, and
    /// the different one a run would take with the signal at its other literal, or the same
    /// one returning another branch of its conditional (`Choice::other_value`).
    pub fn flips_choice(&self, getter: SymbolId, owner: FnId) -> Option<Choice> {
        let cells = &self.shared.modes;
        if let Some(&choice) = cells.choices.borrow().get(&(getter, owner)) {
            return choice;
        }
        let choice = self.writes(|writes, module| writes.flips_choice(module, getter, owner));
        cells.choices.borrow_mut().insert((getter, owner), choice);
        choice
    }

    /// Asks fact F2's question `ask` of this module, in the client build, with what every
    /// question of the module shares (found on the first).
    fn writes<T>(&self, ask: impl FnOnce(&Writes<'_, '_>, &Module) -> Option<T>) -> Option<T> {
        let completion = self.completion()?;
        let calls = self.calls();
        let executes = |span: Span| self.executes(span, Build::Client) == Exec::Proven;
        let render = self.render_config();
        let native = |tag: &str| !self.options.universal_tag(tag) && !render.may_be_universal(tag);
        self.completes_oracle(Build::Client, |oracle, question| {
            let writes = Writes {
                program: &self.module.program,
                scoping: &self.facts.scoping,
                calls,
                completion,
                oracle,
                ask: question,
                executes: &executes,
                native: &native,
            };
            let module = self.shared.modes.writes.get_or_init(|| writes.module());
            ask(&writes, module)
        })
    }

    /// [`CheckCx::executes`] for this rule's reports, with the `entries` it opts in to (ruling
    /// E's exported functions). Its own, not shared with other rules (nor
    /// with [`CheckCx::executes`], which opts in to none); `None` where the module's call graph
    /// is opaque.
    pub(crate) fn executes_with(&self, build: Build, entries: Entries) -> Option<Executes> {
        let completion = self.completion()?;
        Some(self.completes_oracle(build, |oracle, ask| {
            self.find_executes(completion, oracle, ask, entries)
        }))
    }

    /// [`CheckCx::executes`] with the opted-in `entries` (ruling E's exported functions, ruling
    /// Mount's reads), and whether the answer rests on ruling Mount
    /// (`Executes::mounted`). Found afresh at each question, shared with nothing: for the
    /// facts' tests. A rule opts in through [`CheckCx::executes_with`], in its own PR.
    pub fn executes_entries(&self, span: Span, build: Build, entries: Entries) -> (Exec, bool) {
        let Some(completion) = self.completion() else {
            return (Exec::Unknown(Why::Opaque), false);
        };
        let Some(span) = solid_semantic::executes::unwrapped(self.source(), span) else {
            return (Exec::Unknown(Why::Parenthesized), false);
        };
        let calls = self.calls();
        self.completes_oracle(build, |oracle, ask| {
            let executes = self.find_executes(completion, oracle, ask, entries);
            (
                executes.of(calls, completion, oracle, span),
                executes.mounted(calls, span),
            )
        })
    }

    /// Whether the node at `span` runs in `build`, by `executes` (from
    /// [`CheckCx::executes_with`]).
    pub(crate) fn executes_by(&self, executes: &Executes, span: Span, build: Build) -> Exec {
        let Some(completion) = self.completion() else {
            return Exec::Unknown(Why::Opaque);
        };
        self.completes_oracle(build, |oracle, _| {
            executes.of(self.calls(), completion, oracle, span)
        })
    }

    /// Fact F1-Q's premise for `completion` (`Completion::vouch_event_loop`), per registration:
    /// the event loop gets to its callback where the code that may run between the
    /// registration and the callback ends (fact Starvation's window, `Starvation::starving`,
    /// #329, judged on the dead-code fact in the client build and F4 for an array literal's
    /// iterator; never the module-wide `Starvation::may_starve`, which any starving code
    /// anywhere would answer for every timer) and nothing the module shows may cancel a timer
    /// F4 leaves to the premise (`solid_semantic::cancellers::reaches_canceller`). Asked only
    /// where the module holds a registration; answered once.
    ///
    /// Every registration is one window entry: a timer's as the fact reads it; a microtask's
    /// (`queueMicrotask`, `Promise.resolve().then`) as a timer's registered at the same call,
    /// whose window holds the rest of its registering task and the jobs already ahead of it
    /// in the microtask queue. Work those jobs enqueue after the registration goes behind the
    /// target microtask but can still delay a timer. One question for all registrations
    /// (linear): the fact's answers only grow with the other entries (the earliest cut in the
    /// module's body, every registering function's callers).
    pub(crate) fn vouch_event_loop(&self, completion: &Completion) {
        completion.vouch_event_loop(&|registrations| {
            if solid_semantic::cancellers::reaches_canceller(
                &self.module.program,
                &self.facts.scoping,
                self.calls(),
            ) {
                return vec![false; registrations.len()];
            }
            let timers: Vec<(FnId, Span)> = registrations
                .iter()
                .map(|registration| (registration.callback, registration.call))
                .collect();
            // Code that never runs starves nothing: only on steps every build keeps.
            let dead = |span: Span| self.dead_in_every_build(span, Build::Client);
            let arrays_intact = || self.intrinsics().intact(Builtin::ArrayProto);
            self.starvation()
                .starving(
                    self.calls(),
                    &Window {
                        timers: &timers,
                        dead: &dead,
                        arrays_intact: &arrays_intact,
                    },
                )
                .into_iter()
                .map(|starving| !starving)
                .collect()
        });
    }

    fn find_executes(
        &self,
        completion: &Completion,
        oracle: &Oracle<'_>,
        ask: Ask,
        entries: Entries,
    ) -> Executes {
        let calls = self.calls();
        // The component shapes, only where an exported function or a direct call's callee may
        // be one (the walk, linear, runs on any module with either).
        let shapes = std::cell::OnceCell::new();
        let component = |node| {
            shapes
                .get_or_init(|| ComponentShapes::find_used(&self.module.program, calls))
                .contains(node)
        };
        completion.vouch_renders(&|group| self.intrinsics().intact(group));
        self.vouch_event_loop(completion);
        Executes::find_with(calls, completion, oracle, ask, &component, entries, &|_| {
            false
        })
    }
}

/// Whether code of `function` may run before the first render settles.
enum Settles {
    Yes,
    No,
    /// A native element's event handler: only where it may be dispatched before the render
    /// settles ([`CheckCx::listener_settles`], #345).
    Listener(FnId),
}

/// Whether the code of `function` may run before the first render settles
/// ([`CheckCx::settle_writes`]), followed at most 32 steps (past them: so). Two answers are no:
/// an `onCleanup` callback (`Scheduled::Cleanup`: when its owner is disposed or re-runs) and a
/// function no site of the module runs, nor exports (`Unrun::Unused`); a native element's
/// event handler (`Scheduled::Handler`: at a dispatch) is the caller's to decide
/// ([`Settles::Listener`]). Code that runs while its
/// holder does (`When::Now`, `Unrun::Caller`) is its holder's: the module body runs at load.
/// Every other role runs as the render settles or may (a computation, either half of an
/// effect, a component's setup, an inserted child, a ref, a timer, a microtask, an observer,
/// `onSettled`), and so may whatever receives a function (a foreign component's props, a call
/// the module does not verify), an exported function (an importer may call it, or render it)
/// included.
fn settles(calls: &Calls, mut function: FnId) -> Settles {
    for _ in 0..32 {
        solid_kernel::work::tick();
        match calls.runs(function).when {
            When::Scheduled(Scheduled::Handler) => return Settles::Listener(function),
            When::Scheduled(Scheduled::Cleanup) | When::Unknown(Unrun::Unused) => {
                return Settles::No;
            }
            When::Now => match calls.get(function).parent {
                Some(parent) => function = parent,
                None => return Settles::Yes,
            },
            When::Unknown(Unrun::Caller(caller)) => function = caller,
            _ => return Settles::Yes,
        }
    }
    Settles::Yes
}

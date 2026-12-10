//! Dead code (research D0–D4, ruling M): [`CheckCx::dead`].
//!
//! Question: is the node at a span proven never to run in a build? Answer: `true` only where a
//! fact proves it, in every build of that kind (development and production, hydratable or
//! not); `false` is "not proven dead", never "runs". A rule under ruling M ("report unless
//! provably dead") stays silent where it answers `true`.
//!
//! The one place dead-code knowledge is gathered, each part its own fact:
//!
//! - **The mode facts** (`solid_semantic::modes`, [`CheckCx::modes`]): [`Run::Never`] behind a
//!   condition the build folds, after an abrupt completion, in an unreferenced function
//!   declaration.
//! - **Literal control flow** (D1, `Modes::find_with_control`): the parts of Solid's `<Show>`,
//!   `<Match>` (held by a `<Switch>`) and `<For>` written with a literal condition that are
//!   never read, for an element [`solid_semantic::Calls::component`] proves is Solid's, in a
//!   module Solid's transform compiles ([`solid_semantic::Calls::solid_jsx`]). Only what the
//!   transform puts behind a getter is dead (the compiler's own dynamic test, the module's JSX
//!   facts): a value it passes as it is (a literal, an identifier, an assignment, `new`) runs
//!   where the element is created, and a function literal so passed is created, only its
//!   parameters and body dead. The compiler reads the first comment of a run as its static
//!   marker, a free string (`staticMarker`). Where the host attests the build's marker to be
//!   the analysis's (`RenderConfig::static_marker`: a compile's own, the project's, or a Vite
//!   config read whole, M13), the JSX facts' own dynamic test decides, the marker honored, so a
//!   comment that is not the marker (`/* note */`) leaves the value behind its getter. Where
//!   it does not, a value any comment precedes is taken as passed as it is, which holds under
//!   every marker (and `crate::attested` may skip the module).
//! - **Certain throws** (D2, `Modes::find_dead`): what follows, straight-line in its own
//!   function, a member read of the literal `null` or `undefined`, or of a binding in its
//!   temporal dead zone that no optimizer folds into the read (`u.x; let u = {}`: none, `null`
//!   or an object literal, not under `delete`, declared in no loop; written before the binding
//!   in the code of its own function; not in a module `eval` makes opaque;
//!   not a bare read, `u;`, nor a call, which Vite's default build deletes; not where the host
//!   says the production build may delete an unused property read,
//!   `RenderConfig::property_reads_kept` known `false`, M13), a call of a
//!   function the binding always holds (or an IIFE) whose own code never completes normally,
//!   or a component tag naming one (and the later component elements of its JSX list), unless a
//!   `catch` that completes stands between. A binding named like a component at the module's
//!   top level is not read (solid-refresh may register it: its proxy runs a rendered component
//!   in a memo, which catches). A module whose body never completes in a build makes the
//!   functions it only exports never run there (`Modes::load`, the converse of ruling L),
//!   where nothing can read its bindings once its body fails (`CheckCx::sealed`: Vite
//!   attested, Solid's own renderer, and no import cycle, `solid_semantic::imports::acyclic`).
//! - **A `children` attribute no build renders** (#355, `solid_semantic::jsx`'s
//!   `unrendered_children_attributes`, read with literal control flow): on a native element
//!   without a spread, one beside JSX children that render something, or shadowed by a later
//!   valued one. The compiler drops its value unevaluated in every output mode, as official
//!   2.0.3 does; a component only it renders never runs either (the call graph).
//! - **A component's `ref` no build applies** (`solid_semantic::jsx`'s
//!   `dropped_component_refs`, read with literal control flow): one that is no ref target (not
//!   a function, an array, a call, `this`, an identifier or a member: `ref={<b />}`,
//!   `ref={c ? a : b}`), which every build drops unevaluated, as official 2.0.3 and the Babel
//!   plugin do. (Beside a spread, a native element's `ref` that calls nothing is dropped by the
//!   server build alone, `server_dropped_refs`: dead there only.)
//! - **Slots a local component never reads** (D3, `Dead::unread`, [`CheckCx::prop_unread`]):
//!   at a render site of a component whose code names every key of its props object it may
//!   read (no parameter, an object pattern with static keys, or a parameter whose every use is
//!   a static member read: C1's member-reads-only test), a prop or the children it never reads,
//!   under D1's getter condition. Each site builds its own props object, which only the
//!   component receives, so whether it escapes or is rendered elsewhere does not matter.
//! - **An empty array's callback** (D4, `Dead::arrays`): a function literal given to `[].map`,
//!   `[].forEach` and the other methods that call it only per element (`reduce` with an
//!   initial value), where `Array.prototype` is intact in the module
//!   ([`CheckCx::intrinsics`], F4).
//! - **The call graph** (D0, `solid_semantic::called`): a function whose every way to run is a
//!   site of the module that never runs, read on these answers, and in every module
//!   (`Called::find_every`: a function with no site needs no `Never` elsewhere), where
//!   [`CheckCx::reach`] reads it only in a module with a `Never`.
//! - **The closed world on function values** (M10, `solid_semantic::closed`, fed to the call
//!   graph): a function literal no code can obtain (a `let` overwritten before any read, S8; an
//!   own method replaced by an arrow that ignores its parameters, and what calls of it are
//!   handed, S9, an array's or a function's only where F4 leaves some group intact: no route that
//!   may redefine or freeze a built-in prototype); a generator call written as a whole statement,
//!   which runs nothing of a generator with plain parameters (S3); an `async` function or a
//!   generator escapes by nothing but its sites. It adds no certain throw: D2's steps, and so
//!   [`Modes::load`] and ruling L's blockers (`solid_semantic::executes`), are unchanged.
//!
//! - **Run in an export** ([`CheckCx::runs_in_export`], apart from [`CheckCx::dead`], #316):
//!   the converse a rule may need in an opaque module, where the claims `eval` may break
//!   (a binding never written, a function never called, a `const`'s value) are withdrawn and
//!   so is every `Never` resting on them. A node in the own code of a function the module
//!   exports itself, reached from its start through no condition the facts leave undecided,
//!   in a build whose module body completes: whoever imports the module may call the
//!   function, and every condition on the way folds (literals do, opaque or not). The function
//!   is one no code of the module rebinds (a `const`, an anonymous default export; not a
//!   function declaration, whose binding a strict `eval` writes, and the importers read it),
//!   and no generator. The certain throws the opaque reading withdraws (a local function that
//!   always throws: a string may rebind it) leave the node undecided, not running
//!   ([`CheckCx::never_unless_rebound`]: the same facts read as though every binding stayed
//!   as written, whose `Never` silences).
//!
//! **Silencing and proving** (#390, [`CheckCx::dead_in_every_build`]). A wrong `Never` costs a
//! silencing consumer a report it could make; it costs a proving one a false positive or a fix
//! that changes behaviour. So the fact has two readings:
//!
//! - [`CheckCx::dead`], every step above. Read where a `Never` only silences or withholds: the
//!   rules under ruling M, fact M1's dead writes ([`CheckCx::dead_write`]: a write ruled out
//!   only makes a signal unchanging, which every reader takes as a reason for silence),
//!   [`CheckCx::dead_load`] (ruling L+ is withheld where it is `Never`), and the `Runs` claim
//!   a `Never` withdraws ([`CheckCx::runs_in_export`]).
//! - [`CheckCx::dead_in_every_build`], only the steps every build keeps: no member read in a
//!   temporal dead zone (held on the output of the builds tested only: terser and SWC delete
//!   some, an ES5 target keeps one `var`), and a member read of `null` or `undefined` only where
//!   the host attests the production build keeps it (`RenderConfig::property_reads_kept` known
//!   `true`; Rollup's `smallest`, Rolldown's `treeshake.propertyReadSideEffects: false` and
//!   terser's `pure_getters` delete it, and an unknown host may set them), at every depth (a
//!   function whose only end is such a read is no certain throw at its calls either), and no
//!   step in the arguments of a `console` method's call (terser's `drop_console`, esbuild's and
//!   Oxc's `drop: ["console"]` delete the call, arguments and all, and no host attests their
//!   absence). Read
//!   where a `Never` proves: the setter walk that withholds `components-return-once`'s fixes
//!   (`CheckCx::settle_writes_of`), its dispatch sites (`CheckCx::dispatches`), and the
//!   starvation window behind fact F1-Q (`CheckCx::vouch_event_loop`). A call marked
//!   `/*#__PURE__*/` (or of a function marked `/*#__NO_SIDE_EFFECTS__*/`) is no step in either
//!   reading. Computed only where the first reading read a step the second drops
//!   (`Modes::premised`); elsewhere the two answer the same, with no walk more.
//!
//! [`CheckCx::reach`] and every rule reading it keep their answers: this fact is apart, asked
//! by the rules that adopt ruling M. Every part's `Never` feeds the call graph: a function
//! whose only sites are in a dead getter or an empty array's callback never runs either.
//!
//! Cost: nothing until asked. On the first ask, three walks of the module (the first records
//! which functions never return, the second reads literal control flow, unread slots, empty
//! arrays' callbacks and every certain throw, the third the closed world, with one pass over
//! each candidate binding's references), and one pass of the call graph; at the first
//! replaced method of an array or a function, F4; at the first
//! local component element, one walk recording each function's parameters, then one pass per
//! component over its parameter's uses; at the first empty array's callback, F4. A query is
//! two binary searches. [`CheckCx::dead_in_every_build`] adds, in a module where a premised
//! step was read, the same walks and call graph once more.

use std::cell::OnceCell;

use oxc_ast::ast::{
    ArrowFunctionExpression, BindingPattern, Class, Declaration, ExportDefaultDeclarationKind,
    Expression, FormalParameters, Function, FunctionBody, ModuleExportName, Program, Statement,
    VariableDeclaration, VariableDeclarationKind,
};
use oxc_ast_visit::Visit;
use oxc_semantic::Scoping;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;
use solid_kernel::Span;
use solid_semantic::called::Called;
use solid_semantic::closed::Closed;
use solid_semantic::host::{Build, Known, OutputMode};
use solid_semantic::intrinsics::Builtin;
use solid_semantic::modes::{Dead, LiteralControl, Mode, Modes, Reach, Run};

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    /// The mode facts with literal control flow read; `None`: the same as [`CheckCx::modes`].
    modes: OnceCell<Option<Modes>>,
    /// The functions proven never run on those answers, in every module; `None` where nothing
    /// is.
    called: OnceCell<Option<Called>>,
    /// The closed world on function values (M10); `None`: not read (an opaque module, or past
    /// the depth gate).
    closed: OnceCell<Option<Closed>>,
    /// The functions the module exports itself, with the code inside each that runs apart
    /// ([`CheckCx::runs_in_export`]).
    exported: OnceCell<Vec<Export>>,
    /// In an opaque module, the mode facts read as though `eval` left every binding as written
    /// ([`CheckCx::never_unless_rebound`]); `None` past the depth gate.
    kept: OnceCell<Option<Modes>>,
    /// The dead-code fact read with only the steps every build keeps
    /// ([`CheckCx::dead_in_every_build`]), and its call graph; `None`: the same as
    /// [`Cells::modes`]'s (no premised step was read there).
    every_build: OnceCell<Option<(Modes, Option<Called>)>>,
}

/// A function the module exports itself (its span), and the spans of the functions and
/// classes directly inside it (sorted, disjoint): code that runs apart from its body.
struct Export {
    span: Span,
    apart: Vec<Span>,
}

impl CheckCx<'_, '_> {
    /// Whether a call at `span` may run, for a report base (main) never made (review 7 B11):
    /// some build the host produces ([`CheckCx::module_build`] where known, no server build
    /// where the project has no server render) does not prove it dead ([`CheckCx::dead`]), and
    /// it is no default value (a parameter's, a destructuring's: evaluated only where the value
    /// is `undefined`, which no fact here proves).
    pub fn new_call_may_run(&self, span: Span) -> bool {
        let builds: &[Build] = match self.module_build() {
            Ok(Build::Client) => &[Build::Client],
            Ok(Build::Server) => &[Build::Server],
            Err(_) if self.render_config().server_render == Known::Known(false) => &[Build::Client],
            Err(_) => &[Build::Client, Build::Server],
        };
        if builds.iter().all(|build| self.dead(span, *build)) {
            return false;
        }
        struct Defaults {
            span: Span,
            inside: bool,
        }
        impl Defaults {
            fn holds(&mut self, value: &oxc_ast::ast::Expression<'_>) {
                let value = oxc_span::GetSpan::span(value);
                if value.start <= self.span.start && self.span.end <= value.end {
                    self.inside = true;
                }
            }
        }
        impl<'a> Visit<'a> for Defaults {
            fn visit_formal_parameter(&mut self, it: &oxc_ast::ast::FormalParameter<'a>) {
                if let Some(value) = &it.initializer {
                    self.holds(value);
                }
                oxc_ast_visit::walk::walk_formal_parameter(self, it);
            }
            fn visit_assignment_pattern(&mut self, it: &oxc_ast::ast::AssignmentPattern<'a>) {
                self.holds(&it.right);
                oxc_ast_visit::walk::walk_assignment_pattern(self, it);
            }
            fn visit_assignment_target_with_default(
                &mut self,
                it: &oxc_ast::ast::AssignmentTargetWithDefault<'a>,
            ) {
                self.holds(&it.init);
                oxc_ast_visit::walk::walk_assignment_target_with_default(self, it);
            }
            fn visit_assignment_target_property_identifier(
                &mut self,
                it: &oxc_ast::ast::AssignmentTargetPropertyIdentifier<'a>,
            ) {
                if let Some(value) = &it.init {
                    self.holds(value);
                }
                oxc_ast_visit::walk::walk_assignment_target_property_identifier(self, it);
            }
        }
        let mut defaults = Defaults {
            span,
            inside: false,
        };
        defaults.visit_program(&self.module.program);
        !defaults.inside
    }

    /// Whether the node at `span` is proven never to run in `build` (see the module
    /// documentation): `false` where no fact proves it.
    pub fn dead(&self, span: Span, build: Build) -> bool {
        self.dead_reach(span).of(mode_of(build)) == Run::Never
    }

    /// [`CheckCx::dead`] built only from steps that hold in every build, for a rule (or a
    /// fact) that reports because code never runs or because a path ends (see the module
    /// documentation, "Silencing and proving"): no member read in a temporal dead zone, no step
    /// in a `console` call's arguments, and a member read of `null` or `undefined` only where
    /// the host attests the build keeps it (`RenderConfig::property_reads_kept` known `true`). The same answers as
    /// [`CheckCx::dead`] in a module where that fact read neither (`Modes::premised`), read
    /// again (one more pair of walks, and the call graph) only where it did.
    pub fn dead_in_every_build(&self, span: Span, build: Build) -> bool {
        let Some((modes, called)) = self.every_build() else {
            return self.dead(span, build);
        };
        let reach = modes.of(span);
        let reach = match called {
            Some(called) => called.reach(modes, self.calls(), span.start, reach),
            None => reach,
        };
        reach.of(mode_of(build)) == Run::Never
    }

    /// The fact [`CheckCx::dead_in_every_build`] reads where it differs from
    /// [`CheckCx::dead`]'s: computed on first use, `None` where the dead-code fact read no
    /// premised step the strict reading drops.
    fn every_build(&self) -> Option<&(Modes, Option<Called>)> {
        self.shared
            .dead
            .every_build
            .get_or_init(|| {
                let premised = self.dead_modes().premised();
                let kept = self.options.host.render.property_reads_kept == Known::Known(true);
                if !(premised.tdz || premised.console || (premised.nullish && !kept)) {
                    return None;
                }
                let modes = self.find_dead_modes(false, true)?;
                let called = self.called_on(&modes);
                Some((modes, called))
            })
            .as_ref()
    }

    /// The reach [`CheckCx::dead`] reads: the mode facts with literal control flow and certain
    /// throws, and
    /// `Never` in a build where the function holding `span` is proven never run there. Only
    /// its `Never` answers are this fact's; read nothing else from it.
    fn dead_reach(&self, span: Span) -> Reach {
        let modes = self.dead_modes();
        let reach = modes.of(span);
        match self.dead_called() {
            Some(called) => called.reach(modes, self.calls(), span.start, reach),
            None => reach,
        }
    }

    /// The mode facts with literal control flow and certain throws read (`Modes::find_dead`),
    /// computed on first use; [`CheckCx::modes`] past the depth gate.
    fn dead_modes(&self) -> &Modes {
        self.shared
            .dead
            .modes
            .get_or_init(|| self.find_dead_modes(false, false))
            .as_ref()
            .unwrap_or_else(|| self.modes())
    }

    /// The mode facts with literal control flow and certain throws read
    /// (`Modes::find_dead`), past the depth gate `None`. `bindings_kept`: a local function's
    /// certain throw is read even in an opaque module, as though `eval` left every binding as
    /// written (see [`CheckCx::never_unless_rebound`]); otherwise an opaque module reads
    /// none. `every_build`: only the steps every build keeps ([`CheckCx::dead_in_every_build`]).
    fn find_dead_modes(&self, bindings_kept: bool, every_build: bool) -> Option<Modes> {
        let calls = self.calls();
        if self.depth().is_err() {
            return None;
        }
        let outside = self.outside();
        let component = |node| calls.component(node);
        let opaque = calls.opaque() && !bindings_kept;
        let scoping = &self.facts.scoping;
        // Not a top-level binding named like a component: solid-refresh may register
        // it in a development build, and its proxy runs a component already rendered
        // in a memo, which catches what the component throws.
        let registered = |symbol| {
            scoping.symbol_scope_id(symbol) == scoping.root_scope_id()
                && scoping
                    .symbol_name(symbol)
                    .starts_with(|c: char| c.is_ascii_uppercase())
        };
        let bound = |symbol| {
            let id = calls.bound(symbol).filter(|_| !opaque)?;
            let registered = registered(symbol) || registered(calls.canonical(symbol));
            (!registered).then(|| calls.get(id).span.start)
        };
        // A local component's props it never reads (D3), and whether an empty array's
        // methods are the built-ins (D4, F4), asked where the walk needs them.
        let unread = |symbol, key: &str| self.prop_unread(symbol, key);
        let arrays = || self.intrinsics().intact(Builtin::ArrayProto);
        // The host's attestations (W4, W5): the build's static marker is the
        // analysis's, and whether its optimizer may delete a read of `null`'s property.
        let render = self.options.host.render;
        let marker_attested =
            render.static_marker.known().map(String::as_str) == Some(self.options.static_marker);
        let nullish_reads = if every_build {
            render.property_reads_kept == Known::Known(true)
        } else {
            render.property_reads_kept != Known::Known(false)
        };
        Some(Modes::find_dead(
            &self.module.program,
            &self.facts.scoping,
            self.imports(),
            Some(self.values()),
            outside
                .as_ref()
                .map(|outside| outside as &dyn solid_semantic::values::Outside),
            self.meta_env(),
            Dead {
                control: calls.solid_jsx().then_some(LiteralControl {
                    component: &component,
                    jsx: self.facts.jsx(),
                    marker_attested,
                }),
                bound: &bound,
                unread: Some(&unread),
                arrays: Some(&arrays),
                nullish_reads,
                // In a module `eval` makes opaque, a string may run before the read and
                // initialize a binding a sloppy bundle lowered to `var`. Not in every build:
                // held on the output of the builds tested only.
                tdz: !opaque && !every_build,
                // A build dropping `console` deletes the call, arguments and all.
                console_calls: !every_build,
            },
        ))
    }

    /// Whether, in an opaque module, the node at `span` would be proven never built in `build`
    /// had `eval` left every binding as written: the dead-code fact read with each local
    /// function's certain throw (which an opaque module's own reading withdraws: a string may
    /// rebind the function), after one in the node's function or at the module's top level,
    /// or in an insert of its template ([`Modes::unmounted`]). A rule that reports in an
    /// opaque module only what `eval` cannot break stays silent there: whether the string
    /// rebinds the function is undecided, so is whether the node runs. `false` in a module
    /// that is not opaque ([`CheckCx::dead`] answers there) and past the depth gate. Computed
    /// once, on first ask.
    pub(crate) fn never_unless_rebound(&self, span: Span, build: Build) -> bool {
        if !self.calls().opaque() {
            return false;
        }
        let Some(modes) = self
            .shared
            .dead
            .kept
            .get_or_init(|| self.find_dead_modes(true, false))
        else {
            return false;
        };
        let mode = mode_of(build);
        let [client, server] = modes.unmounted(span);
        modes.of(span).of(mode) == Run::Never
            || modes.load().of(mode) == Run::Never
            || match build {
                Build::Client => client,
                Build::Server => server,
            }
    }

    /// Whether the module's body runs to its end in each build, on the dead-code fact's
    /// answers (D2's certain throws, `Modes::load`): `Never` where it never completes.
    pub(crate) fn dead_load(&self) -> Reach {
        self.dead_modes().load()
    }

    /// The functions proven never run on [`CheckCx::dead_modes`], in every module
    /// (`Called::find_every`); [`CheckCx::called`]'s where it reads the same answers (the
    /// module's own mode facts, with a `Never` in them).
    fn dead_called(&self) -> Option<&Called> {
        let modes = self.dead_modes();
        let own = self.shared.dead.modes.get().is_some_and(Option::is_some);
        let closed = self.dead_closed();
        if !own && closed.is_none() && modes.any_never() {
            return self.called();
        }
        self.shared
            .dead
            .called
            .get_or_init(|| self.called_on(modes))
            .as_ref()
    }

    /// The functions proven never run on `modes` (a reading of the dead-code fact), in every
    /// module (`Called::find_every`).
    fn called_on(&self, modes: &Modes) -> Option<Called> {
        Called::find_every(
            &self.module.program,
            modes,
            self.calls(),
            self.server_directive(),
            // Read only where the module's body never completes in a build.
            [modes.load().client, modes.load().server].contains(&Run::Never) && self.sealed(),
            self.dead_closed(),
        )
    }

    /// The closed world on function values (`solid_semantic::closed`, research M10), computed
    /// on first use; `None` in an opaque module and past the depth gate. A replaced method of an array or a function is read only where F4 sees no
    /// route that may redefine or freeze a built-in prototype: such a route (or an opaque
    /// module) leaves no group intact, so one intact group is the witness.
    fn dead_closed(&self) -> Option<&Closed> {
        self.shared
            .dead
            .closed
            .get_or_init(|| {
                if self.depth().is_err() || self.calls().opaque() {
                    return None;
                }
                let intact = || {
                    let intrinsics = self.intrinsics();
                    Builtin::ALL.iter().any(|&group| intrinsics.intact(group))
                };
                Some(Closed::find(
                    &self.module.program,
                    &self.facts.scoping,
                    &intact,
                ))
            })
            .as_ref()
    }

    /// Whether the node at `span` runs whenever a function the module exports itself is called,
    /// in some build ([`CheckCx::runs_in_export_in`]).
    pub(crate) fn runs_in_export(&self, span: Span) -> bool {
        self.runs_in_export_in(span, Build::Client) || self.runs_in_export_in(span, Build::Server)
    }

    /// Whether the node at `span` runs in `build` whenever a function the module exports itself
    /// is called (see the module documentation, "Run in an export"): its innermost function
    /// (no nested function or class between) is one the module exports itself and no code may
    /// rebind (`export default` of an anonymous function or of an arrow, a `const` bound to a
    /// function or an arrow exported inline or by name: a function declaration's binding is
    /// one a string `eval` runs may write, `C = () => null`, which the module's importers
    /// read); the dead-code fact's mode facts answer [`Run::Runs`] at `span` in the build
    /// (every condition from the function's creation to it folds in its favour), in the
    /// function's body (not its head: a default runs only for a missing argument), where the
    /// module's body completes ([`CheckCx::dead_load`] not `Never`); and neither is `Never`
    /// had `eval` left every binding as written ([`CheckCx::never_unless_rebound`]: a local
    /// function that always throws, called on the way). `false` past the depth gate. The
    /// exports are found once (one pass over the module's top level, one walk of each
    /// exported function's own code, not into the functions it holds); then binary searches.
    pub(crate) fn runs_in_export_in(&self, span: Span, build: Build) -> bool {
        if self.depth().is_err() {
            return false;
        }
        let exported = self
            .shared
            .dead
            .exported
            .get_or_init(|| exports(&self.module.program, &self.facts.scoping));
        let index = exported.partition_point(|export| export.span.start <= span.start);
        let Some(export) = index.checked_sub(1).map(|index| &exported[index]) else {
            return false;
        };
        if span.end > export.span.end {
            return false;
        }
        let inner = export
            .apart
            .partition_point(|apart| apart.start <= span.start);
        if inner
            .checked_sub(1)
            .is_some_and(|index| span.end <= export.apart[index].end)
        {
            return false;
        }
        let mode = mode_of(build);
        let modes = self.dead_modes();
        modes.of(span).of(mode) == Run::Runs
            && modes.in_body(export.span.start, span.start)
            && self.dead_load().of(mode) != Run::Never
            && !self.never_unless_rebound(span, build)
    }

    /// Whether no module can read the module's bindings once its body fails (research D2), so
    /// that an export of a module whose body never completes is no way to run:
    ///
    /// - the host attests that Vite compiles it (`RenderConfig::vite_env`, never a test
    ///   runner's module). Vite's loaders rethrow a module's failed evaluation to every later
    ///   import: native ES modules (the browser in development, Node for a server build) by
    ///   the specification (a module's evaluation error is kept on its record), Vite's module
    ///   runner on the development server (the failed evaluation's promise kept on the
    ///   module), Rolldown's output (`__esmMin` keeps the error and rethrows it; Rollup's
    ///   chunks are native modules). Webpack under its defaults
    ///   (`output.strictModuleErrorHandling: false`) hands a later import the exports of a
    ///   module that threw. The reading behind the attestation admits no plugin but known ones
    ///   (no auto-import plugin turning a free name into an import) and no `moduleName`;
    /// - for Solid's own renderer (`generate` the DOM's, the server's or both): the compiler
    ///   adds an import of its runtime module to a module with JSX, a project's renderer
    ///   under `universal` or `dynamic`;
    /// - in no import cycle (`solid_semantic::imports::acyclic`): it imports only Solid's own
    ///   packages, where the host proves their identity ([`CheckCx::solid_host`]). A stylesheet
    ///   or an asset counts as a module of the project: Vite resolves `./theme.css` to
    ///   `./theme.css.ts` where no `theme.css` exists, and an alias may send `./logo.svg` to a
    ///   script, either of which may import this module back.
    pub(crate) fn sealed(&self) -> bool {
        let render = self.render_config();
        if render.vite_env != Known::Known(true) || self.options.host.test_module {
            return false;
        }
        if !matches!(
            render.generate,
            Known::Known(OutputMode::Dom | OutputMode::Ssr | OutputMode::Web)
        ) {
            return false;
        }
        let solid = self.solid_host().unproven.is_none();
        solid_semantic::imports::acyclic(&self.module.program, |source| {
            solid && solid_semantic::is_solid_module(source)
        })
    }
}

/// The mode facts' name for `build`.
fn mode_of(build: Build) -> Mode {
    match build {
        Build::Client => Mode::Client,
        Build::Server => Mode::Server,
    }
}

/// The functions `program` exports itself (see [`CheckCx::runs_in_export`]), in source order.
fn exports(program: &Program<'_>, scoping: &Scoping) -> Vec<Export> {
    // The local names exported by a specifier or `export default name`.
    let mut named: FxHashSet<SymbolId> = FxHashSet::default();
    let mut name = |reference: ReferenceId| {
        if let Some(symbol) = scoping.get_reference(reference).symbol_id() {
            named.insert(symbol);
        }
    };
    for statement in &program.body {
        solid_kernel::work::tick();
        match statement {
            Statement::ExportNamedDeclaration(export) => {
                for specifier in &export.specifiers {
                    if let ModuleExportName::IdentifierReference(local) = &specifier.local {
                        name(local.reference_id());
                    }
                }
            }
            Statement::ExportDefaultDeclaration(export) => {
                if let ExportDefaultDeclarationKind::Identifier(local) = &export.declaration {
                    name(local.reference_id());
                }
            }
            _ => {}
        }
    }
    // No function declaration but an anonymous default export (whose binding, `*default*`, no
    // code can name): a strict `eval` writes any binding of the module it names (`C = () =>
    // null`, a function declaration's binding is mutable), and the module's importers read
    // that binding (`export function C`, `export { C }`, `export default function C`), or its
    // value when `export default C;` runs, perhaps after the string did.
    let mut found: Vec<Export> = Vec::new();
    for statement in &program.body {
        solid_kernel::work::tick();
        match statement {
            Statement::VariableDeclaration(variables) => {
                constants(variables, false, &named, &mut found);
            }
            Statement::ExportDeclaration(declared) => {
                if let Declaration::VariableDeclaration(variables) = &declared.declaration {
                    constants(variables, true, &named, &mut found);
                }
            }
            Statement::ExportDefaultDeclaration(declared) => match &declared.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                    if function.id.is_none()
                        && !function.generator
                        && let Some(body) = &function.body
                    {
                        found.push(export(function.span, &function.params, body));
                    }
                }
                other => {
                    if let Some(expression) = other.as_expression()
                        && let Some(export) = function_value(expression)
                    {
                        found.push(export);
                    }
                }
            },
            _ => {}
        }
    }
    found
}

/// The `const` declarators of `variables` bound to a function or an arrow, exported inline
/// (`exported`) or by a name in `named`.
fn constants(
    variables: &VariableDeclaration<'_>,
    exported: bool,
    named: &FxHashSet<SymbolId>,
    found: &mut Vec<Export>,
) {
    if variables.kind != VariableDeclarationKind::Const {
        return;
    }
    for declarator in &variables.declarations {
        solid_kernel::work::tick();
        let BindingPattern::BindingIdentifier(id) = &declarator.id else {
            continue;
        };
        if !(exported || named.contains(&id.symbol_id())) {
            continue;
        }
        if let Some(export) = declarator.init.as_ref().and_then(function_value) {
            found.push(export);
        }
    }
}

/// A function or an arrow written as `expression` (through parentheses).
fn function_value(expression: &Expression<'_>) -> Option<Export> {
    match expression.without_parentheses() {
        // A generator's body runs only as its iterator is driven, not at its call.
        Expression::FunctionExpression(function) if !function.generator => function
            .body
            .as_ref()
            .map(|body| export(function.span, &function.params, body)),
        Expression::ArrowFunctionExpression(arrow) => {
            let mut apart = Apart(Vec::new());
            apart.visit_formal_parameters(&arrow.params);
            apart.visit_arrow_function_body(&arrow.body);
            Some(Export {
                span: arrow.span,
                apart: apart.0,
            })
        }
        _ => None,
    }
}

/// An exported function, with the functions and classes directly inside its own code.
fn export(span: Span, params: &FormalParameters<'_>, body: &FunctionBody<'_>) -> Export {
    let mut apart = Apart(Vec::new());
    apart.visit_formal_parameters(params);
    apart.visit_function_body(body);
    Export {
        span,
        apart: apart.0,
    }
}

/// The functions and classes a walk meets, not walked into: in source order, disjoint.
struct Apart(Vec<Span>);

impl<'a> Visit<'a> for Apart {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, _: ScopeFlags) {
        self.0.push(function.span);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.0.push(arrow.span);
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        self.0.push(class.span);
    }
}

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
//!   function, a member read of the literal `null` or `undefined` (not a TDZ read: Vite's
//!   default build deletes one; not where the host says the production build may delete an
//!   unused property read, `RenderConfig::property_reads_kept` known `false`, M13), a call of a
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
//! - **Unmounted templates** ([`CheckCx::unmounted`], apart from [`CheckCx::dead`]): a native
//!   element whose template has an insert that certainly throws (D2's steps, read at a native
//!   element's children), where no element of the template may hand its nodes to code. The
//!   template's code runs up to the throw, so this is no `Never`: a rule asks it only for what
//!   must reach an output (`jsx-no-script-url`).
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
//! two binary searches.

use std::cell::OnceCell;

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
}

impl CheckCx<'_, '_> {
    /// Whether the node at `span` is proven never to run in `build` (see the module
    /// documentation): `false` where no fact proves it.
    pub fn dead(&self, span: Span, build: Build) -> bool {
        let mode = match build {
            Build::Client => Mode::Client,
            Build::Server => Mode::Server,
        };
        self.dead_reach(span).of(mode) == Run::Never
    }

    /// Whether the native element at `span` is built in `build` only in a template that is in
    /// no output there, and whose nodes no code obtains: one of its inserts certainly throws
    /// (`Modes::unmounted`, "Unmounted templates": `<main><a />{boom()}</main>` with `boom`
    /// a function that never returns). `false` where no fact proves it. Not dead code: the
    /// template's other parts run up to the throw.
    pub fn unmounted(&self, span: Span, build: Build) -> bool {
        let [client, server] = self.dead_modes().unmounted(span);
        match build {
            Build::Client => client,
            Build::Server => server,
        }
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
            .get_or_init(|| {
                let calls = self.calls();
                if self.depth().is_err() {
                    return None;
                }
                let outside = self.outside();
                let component = |node| calls.component(node);
                let opaque = calls.opaque();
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
                let marker_attested = render.static_marker.known().map(String::as_str)
                    == Some(self.options.static_marker);
                let nullish_reads = render.property_reads_kept != Known::Known(false);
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
                    },
                ))
            })
            .as_ref()
            .unwrap_or_else(|| self.modes())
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
            .get_or_init(|| {
                Called::find_every(
                    &self.module.program,
                    modes,
                    self.calls(),
                    self.server_directive(),
                    // Read only where the module's body never completes in a build.
                    [modes.load().client, modes.load().server].contains(&Run::Never)
                        && self.sealed(),
                    closed,
                )
            })
            .as_ref()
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

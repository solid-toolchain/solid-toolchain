//! Dead code (research D0–D2, ruling M): [`CheckCx::dead`].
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
//!   parameters and body dead. A value a comment reading `@…` precedes (anywhere in the run of
//!   comments before it, trimmed) is taken as passed as it is, whichever static marker the
//!   compiler was given.
//! - **Certain throws** (D2, `Modes::find_dead`): what follows, straight-line in its own
//!   function, a member read of the literal `null` or `undefined` (not a TDZ read: Vite's
//!   default build deletes one), a call of a
//!   function the binding always holds (or an IIFE) whose own code never completes normally,
//!   or a component tag naming one (and the later component elements of its JSX list), unless a
//!   `catch` that completes stands between. A binding named like a component at the module's
//!   top level is not read (solid-refresh may register it: its proxy runs a rendered component
//!   in a memo, which catches). A module whose body never completes in a build makes the
//!   functions it only exports never run there (`Modes::load`, the converse of ruling L).
//! - **The call graph** (D0, `solid_semantic::called`): a function whose every way to run is a
//!   site of the module that never runs, read on these answers, and in every module
//!   (`Called::find_every`: a function with no site needs no `Never` elsewhere), where
//!   [`CheckCx::reach`] reads it only in a module with a `Never`.
//!
//! [`CheckCx::reach`] and every rule reading it keep their answers: this fact is apart, asked
//! by the rules that adopt ruling M. The parts still to come (D3 a slot a local component
//! never reads, D4 an empty array's callback) join here. D3 rests on the same condition as D1:
//! a prop or child a component never reads is dead only where the transform puts it behind a
//! getter; one passed as it is runs whether it is read or not.
//!
//! Cost: nothing until asked. On the first ask, two walks of the module (the first records
//! which functions never return, the second reads literal control flow and every certain
//! throw), and one pass of the call graph. A query is two binary searches.

use std::cell::OnceCell;

use solid_kernel::Span;
use solid_semantic::called::Called;
use solid_semantic::host::Build;
use solid_semantic::modes::{Dead, LiteralControl, Mode, Modes, Reach, Run};

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    /// The mode facts with literal control flow read; `None`: the same as [`CheckCx::modes`].
    modes: OnceCell<Option<Modes>>,
    /// The functions proven never run on those answers, in every module; `None` where nothing
    /// is.
    called: OnceCell<Option<Called>>,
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
                        }),
                        bound: &bound,
                    },
                ))
            })
            .as_ref()
            .unwrap_or_else(|| self.modes())
    }

    /// The functions proven never run on [`CheckCx::dead_modes`], in every module
    /// (`Called::find_every`); [`CheckCx::called`]'s where it reads the same answers (the
    /// module's own mode facts, with a `Never` in them).
    fn dead_called(&self) -> Option<&Called> {
        let modes = self.dead_modes();
        let own = self.shared.dead.modes.get().is_some_and(Option::is_some);
        if !own && modes.any_never() {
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
                )
            })
            .as_ref()
    }
}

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
//!   parameters and body dead.
//! - **The call graph** (D0, `solid_semantic::called`): a function whose every way to run is a
//!   site of the module that never runs, read on these answers, and in every module
//!   (`Called::find_every`: a function with no site needs no `Never` elsewhere), where
//!   [`CheckCx::reach`] reads it only in a module with a `Never`.
//!
//! [`CheckCx::reach`] and every rule reading it keep their answers: this fact is apart, asked
//! by the rules that adopt ruling M. The parts still to come (D2 certain throws, D3 a slot a
//! local component never reads, D4 an empty array's callback) join here. D3 rests on the same
//! condition as D1: a prop or child a component never reads is dead only where the transform
//! puts it behind a getter; one passed as it is runs whether it is read or not.
//!
//! Cost: nothing until asked. On the first ask, one walk of the module with literal control
//! flow read, only where a proven `Show`, `Switch` or `For` is rendered (else the mode facts'
//! own answers are reused), and one pass of the call graph (reused from [`CheckCx::called`]
//! where it already read the same answers). A query is two binary searches.

use std::cell::OnceCell;

use solid_kernel::Span;
use solid_semantic::called::Called;
use solid_semantic::calls::SolidComponent;
use solid_semantic::host::Build;
use solid_semantic::modes::{LiteralControl, Mode, Modes, Reach, Run};

use crate::CheckCx;

/// The components whose literal control flow the mode facts read (`Match` only under `Switch`).
const CONTROL: [SolidComponent; 3] = [
    SolidComponent::Show,
    SolidComponent::Switch,
    SolidComponent::For,
];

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

    /// The reach [`CheckCx::dead`] reads: the mode facts with literal control flow, and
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

    /// The mode facts with literal control flow read (`Modes::find_with_control`), computed on
    /// first use; [`CheckCx::modes`] where the module renders none of Solid's control flow, or
    /// is not compiled by Solid's transform.
    fn dead_modes(&self) -> &Modes {
        self.shared
            .dead
            .modes
            .get_or_init(|| {
                let calls = self.calls();
                if self.depth().is_err() || !calls.solid_jsx() || !calls.renders_any(&CONTROL) {
                    return None;
                }
                let outside = self.outside();
                Some(Modes::find_with_control(
                    &self.module.program,
                    &self.facts.scoping,
                    self.imports(),
                    Some(self.values()),
                    outside
                        .as_ref()
                        .map(|outside| outside as &dyn solid_semantic::values::Outside),
                    self.meta_env(),
                    LiteralControl {
                        component: &|node| calls.component(node),
                        jsx: self.facts.jsx(),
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

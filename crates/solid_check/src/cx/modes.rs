//! Mode reachability (FACTS.md M, `solid_semantic::modes`): [`CheckCx::modes`] and
//! [`CheckCx::reach`].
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
//! Above the depth gate ([`CheckCx::depth`]) every answer is `Unknown(TooDeep)`.

use std::cell::OnceCell;

use solid_kernel::Span;
use solid_semantic::modes::{Modes, Reach};

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Modes>;

impl CheckCx<'_, '_> {
    /// The module's mode reachability, computed on first use, on the module's constants
    /// ([`CheckCx::values`]) and imports.
    pub fn modes(&self) -> &Modes {
        self.shared.modes.get_or_init(|| {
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
            )
        })
    }

    /// Whether the node at `span` runs in each build ([`CheckCx::modes`]).
    pub fn reach(&self, span: Span) -> Reach {
        self.modes().of(span)
    }
}

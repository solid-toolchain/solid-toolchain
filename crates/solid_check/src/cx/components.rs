//! The component shapes the compiler re-evaluates (`solid_semantic::components::ReRendered`):
//! the runner skips them before calling a rule's `component` hook.

use std::cell::OnceCell;

use solid_semantic::Facts;
use solid_semantic::components::ReRendered;
use solid_syntax::Module;

use super::Shared;

pub(crate) type Cells = OnceCell<ReRendered>;

impl Shared {
    /// The module's re-rendered component shapes, found on first use.
    pub(crate) fn rerendered(&self, module: &Module<'_>, facts: &Facts) -> &ReRendered {
        self.rerendered.get_or_init(|| {
            solid_semantic::components::ReRendered::find(
                &module.program,
                &facts.scoping,
                facts.jsx(),
            )
        })
    }
}

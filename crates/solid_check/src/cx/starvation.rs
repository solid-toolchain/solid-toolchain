//! Whether the module's code may never end, so no task it queues runs
//! (`solid_semantic::starvation`, #274): [`CheckCx::starvation`].

use std::cell::OnceCell;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<solid_semantic::starvation::Starvation>;

impl CheckCx<'_, '_> {
    /// Whether the module's code may never end (`solid_semantic::starvation::Starvation`),
    /// computed on first use from the call graph ([`CheckCx::calls`]). A module deeper than
    /// [`MAX_PLANNED_DEPTH`](crate::depth::MAX_PLANNED_DEPTH) is not walked: it may starve
    /// ([`Starvation::unknown`](solid_semantic::starvation::Starvation::unknown)).
    pub fn starvation(&self) -> &solid_semantic::starvation::Starvation {
        self.shared.starvation.get_or_init(|| {
            if self.depth().is_err() {
                return solid_semantic::starvation::Starvation::unknown();
            }
            solid_semantic::starvation::Starvation::find(
                &self.module.program,
                &self.facts.scoping,
                self.calls(),
                self.imports(),
            )
        })
    }
}

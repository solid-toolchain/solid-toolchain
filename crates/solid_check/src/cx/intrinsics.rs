//! Whether the module visibly replaces a built-in (`solid_semantic::intrinsics`, fact F4):
//! [`CheckCx::intrinsics`].

use std::cell::OnceCell;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<solid_semantic::intrinsics::Intrinsics>;

impl CheckCx<'_, '_> {
    /// Which built-ins the module may replace or observe, and whether it reaches the global
    /// object or code from a string (`solid_semantic::intrinsics::Intrinsics`), computed on
    /// first use. A module deeper than [`MAX_PLANNED_DEPTH`](crate::depth::MAX_PLANNED_DEPTH)
    /// is not walked: nothing is intact
    /// ([`Intrinsics::unknown`](solid_semantic::intrinsics::Intrinsics::unknown)).
    pub fn intrinsics(&self) -> &solid_semantic::intrinsics::Intrinsics {
        self.shared.intrinsics.get_or_init(|| {
            if self.depth().is_err() {
                return solid_semantic::intrinsics::Intrinsics::unknown();
            }
            solid_semantic::intrinsics::Intrinsics::find(&self.module.program, &self.facts.scoping)
        })
    }
}

//! The module's import table (`solid_semantic::imports`): [`CheckCx::imports`].

use std::cell::OnceCell;

use crate::{CheckCx, Imports};

pub(crate) type Cells = OnceCell<Imports>;

impl CheckCx<'_, '_> {
    /// The module's imports, by local symbol (`solid_semantic::imports`).
    pub fn imports(&self) -> &Imports {
        self.shared
            .imports
            .get_or_init(|| Imports::find(&self.module.program))
    }

    /// Whether the module imports one of Solid's props helpers (`merge`/`mergeProps`, `omit`,
    /// `splitProps`): when it does not, the props are the parameter alone.
    pub(crate) fn imports_props_helpers(&self) -> bool {
        self.imports()
            .imports_solid(&["merge", "mergeProps", "omit", "splitProps"])
    }
}

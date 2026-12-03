//! What the module's bindings are known to hold (`solid_semantic::origins`):
//! [`CheckCx::origins`].

use std::cell::OnceCell;

use crate::{CheckCx, Origins};

pub(crate) type Cells = OnceCell<Origins>;

impl CheckCx<'_, '_> {
    /// What the module's bindings are known to hold (`solid_semantic::origins`): Solid's
    /// primitives, arrays, functions and values of their own types.
    pub fn origins(&self) -> &Origins {
        self.shared.origins.get_or_init(|| {
            Origins::find(&self.module.program, &self.facts.scoping, self.imports())
        })
    }
}

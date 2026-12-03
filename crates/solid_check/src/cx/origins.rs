//! What the module's bindings are known to hold (`solid_semantic::origins`):
//! [`CheckCx::origins`].

use std::cell::OnceCell;

use solid_semantic::Scoping;
use solid_syntax::Module;

use crate::{CheckCx, Origins, Shared};

pub(crate) type Cells = OnceCell<Origins>;

impl Shared {
    /// What the bindings of `module` (with its `scoping`) are known to hold
    /// (`solid_semantic::origins`), computed on first use: the slot [`CheckCx::origins`] reads.
    pub fn origins(&self, module: &Module<'_>, scoping: &Scoping) -> &Origins {
        self.origins
            .get_or_init(|| Origins::find(&module.program, scoping, self.imports(module)))
    }
}

impl CheckCx<'_, '_> {
    /// What the module's bindings are known to hold (`solid_semantic::origins`): Solid's
    /// primitives, arrays, functions and values of their own types.
    pub fn origins(&self) -> &Origins {
        self.shared.origins(self.module, &self.facts.scoping)
    }
}

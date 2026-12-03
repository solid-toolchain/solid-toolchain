//! The module's imports (`solid_semantic::imports`): [`CheckCx::imports`], the value imports by
//! local symbol, and [`CheckCx::import_declarations`], the declarations themselves in source
//! order. Each computed once per run on first use.

use std::cell::OnceCell;

use solid_semantic::imports::Declarations;
use solid_syntax::Module;

use crate::{CheckCx, Imports, Shared};

#[derive(Default)]
pub(crate) struct Cells {
    imports: OnceCell<Imports>,
    declarations: OnceCell<Declarations>,
}

impl Shared {
    /// The imports of `module` (the module these facts are of), by local symbol
    /// (`solid_semantic::imports`), computed on first use: the slot [`CheckCx::imports`] reads.
    pub fn imports(&self, module: &Module<'_>) -> &Imports {
        self.imports
            .imports
            .get_or_init(|| Imports::find(&module.program))
    }
}

impl<'c> CheckCx<'c, '_> {
    /// The module's imports, by local symbol (`solid_semantic::imports`).
    pub fn imports(&self) -> &Imports {
        self.shared.imports(self.module)
    }

    /// The module's import declarations in source order, with their named specifiers and the
    /// first declaration of each module (`solid_semantic::imports::Declarations`).
    pub fn import_declarations(&self) -> &'c Declarations {
        self.shared
            .imports
            .declarations
            .get_or_init(|| Declarations::find(&self.module.program))
    }

    /// Whether the module imports one of Solid's props helpers (`merge`/`mergeProps`, `omit`,
    /// `splitProps`): when it does not, the props are the parameter alone.
    pub(crate) fn imports_props_helpers(&self) -> bool {
        self.imports()
            .imports_solid(&["merge", "mergeProps", "omit", "splitProps"])
    }
}

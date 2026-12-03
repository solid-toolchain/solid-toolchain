//! The module's server-only code (`solid_semantic::server::ServerOnly`):
//! [`CheckCx::server_code`].

use std::cell::OnceCell;

use solid_semantic::Scoping;
use solid_syntax::Module;

use crate::{CheckCx, ServerOnly, Shared};

pub(crate) type Cells = OnceCell<ServerOnly>;

impl Shared {
    /// The server-only code of `module` (with its `scoping`) under the server `directive`
    /// (`solid_semantic::server::ServerOnly`), computed on first use: the slot
    /// [`CheckCx::server_code`] reads. `directive` is the analysis options' (one per module).
    pub fn server_code(
        &self,
        module: &Module<'_>,
        scoping: &Scoping,
        directive: &str,
    ) -> &ServerOnly {
        self.server
            .get_or_init(|| ServerOnly::find(module, scoping, directive))
    }
}

impl CheckCx<'_, '_> {
    /// The module's server-only code (`solid_semantic::server::ServerOnly`).
    pub fn server_code(&self) -> &ServerOnly {
        self.shared.server_code(
            self.module,
            &self.facts.scoping,
            self.options.server.directive,
        )
    }
}

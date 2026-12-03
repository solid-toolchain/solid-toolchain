//! The module's server-only code (`solid_semantic::server::ServerOnly`):
//! [`CheckCx::server_code`].

use std::cell::OnceCell;

use crate::{CheckCx, ServerOnly};

pub(crate) type Cells = OnceCell<ServerOnly>;

impl CheckCx<'_, '_> {
    /// The module's server-only code (`solid_semantic::server::ServerOnly`).
    pub fn server_code(&self) -> &ServerOnly {
        self.shared.server.get_or_init(|| {
            ServerOnly::find(
                self.module,
                &self.facts.scoping,
                self.options.server.directive,
            )
        })
    }
}

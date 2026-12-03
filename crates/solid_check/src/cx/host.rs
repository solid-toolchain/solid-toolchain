//! What the host says the project builds (`solid_semantic::host`): [`CheckCx::render_config`].
//! Read from the analysis options; no cell.

use crate::CheckCx;

impl<'c> CheckCx<'c, '_> {
    /// What the host says the project builds ([`solid_semantic::host::RenderConfig`]): a rule
    /// whose premise is a field reports only when the field is known.
    pub fn render_config(&self) -> &'c solid_semantic::host::RenderConfig {
        self.options.host.render
    }
}

//! The module's reactive sources that code outside it may read
//! (`solid_semantic::Calls::escaped_sources`): [`CheckCx::escaped`].
//!
//! Question: may code this module does not see (an import's, a global's) read this source
//! synchronously, when it runs? Answer: whether the source, or a function whose code reads it,
//! leaves the module (passed, stored, returned, exported, handed to a component's props; for a
//! store, a member passed on, which may be a nested proxy). One
//! linear pass on first use, kept for the module: the same whichever rule asks first. An opaque
//! module tracks no source, so nothing is asked of it.

use std::cell::OnceCell;

use oxc_semantic::SymbolId;
use rustc_hash::FxHashSet;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<FxHashSet<SymbolId>>;

impl CheckCx<'_, '_> {
    /// Whether the reactive source `symbol` ([`solid_semantic::Calls::tracked`], or a plain
    /// alias of one) escapes the module ([`solid_semantic::Calls::escaped_sources`]).
    pub fn escaped(&self, symbol: SymbolId) -> bool {
        self.reads_identity();
        self.shared
            .escapes
            .get_or_init(|| self.calls().escaped_sources(&self.facts.scoping))
            .contains(&self.calls().canonical(symbol))
    }
}

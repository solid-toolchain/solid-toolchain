//! Caught locally (`solid_semantic::caught`, research gaps-server-rules F, ruling T):
//! [`CheckCx::caught`].

use std::cell::OnceCell;

use solid_kernel::Span;
use solid_semantic::caught::Caught;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Option<Caught>>;

impl CheckCx<'_, '_> {
    /// Whether a throw at `span` is handled by a `try` of its own function, with no function
    /// boundary between (`solid_semantic::caught::Caught`): `Some(true)` caught (taken wide:
    /// not proof that the throw is discarded), `None` above the depth gate
    /// ([`CheckCx::depth`]). One walk of the module, on first use.
    ///
    /// `Some(false)` means "not caught by its own function", not "the throw escapes": a node in
    /// a function created inside a handling `try` (an IIFE, an awaited async arrow, a `[1].map`
    /// callback) answers `Some(false)` though its caller catches the throw. A rule that reports
    /// an escaping throw (ruling T) asks it only of a node directly in the function it reasons
    /// about, or stays silent on a node inside a nested function.
    pub fn caught(&self, span: Span) -> Option<bool> {
        self.shared
            .caught
            .get_or_init(|| {
                self.depth()
                    .is_ok()
                    .then(|| Caught::find(&self.module.program))
            })
            .as_ref()
            .map(|caught| caught.at(span.start))
    }
}

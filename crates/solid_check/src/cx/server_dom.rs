//! The server's `document` under the host's premise (research gaps-server-rules D, ruling U):
//! [`CheckCx::server_dom`], and the mode facts under it, [`CheckCx::modes_without_document`] and
//! [`CheckCx::reach_without_document`].
//!
//! A rule takes the premise by reading these instead of [`CheckCx::modes`] and
//! [`CheckCx::reach`]: the premise is a ruling for the rules that ask for it (#266), so the
//! other rules' answers do not change.

use std::cell::OnceCell;

use solid_kernel::Span;
use solid_semantic::called::Called;
use solid_semantic::host::Known;
use solid_semantic::modes::{Modes, Reach, ServerDom};

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    modes: OnceCell<Modes>,
    /// The functions proven never run under the premise; `None` where nothing can be.
    called: OnceCell<Option<Called>>,
    /// The mode facts under the premise with the host's server-function pass read
    /// ([`CheckCx::reach`]'s view); `None` where it extracts nothing from the module.
    extracted: OnceCell<Option<Modes>>,
}

impl CheckCx<'_, '_> {
    /// Whether the server build defines no `document` for this module ([`ServerDom`]):
    /// [`ServerDom::Absent`] only where the host attests that nothing installs a DOM on the
    /// server (`RenderConfig::server_installs_dom` known `false`), the module is not a test
    /// runner's (its environment may be a DOM), and the module itself visibly installs no
    /// `document` (F4, [`solid_semantic::intrinsics::Intrinsics::dom_global_intact`]). Unseen
    /// code installs none (ruling U). Otherwise [`ServerDom::Unknown`]. Read from the host's
    /// options and F4's slot.
    pub fn server_dom(&self) -> ServerDom {
        if self.render_config().server_installs_dom == Known::Known(false)
            && !self.options.host.test_module
            && self.intrinsics().dom_global_intact("document")
        {
            ServerDom::Absent
        } else {
            ServerDom::Unknown
        }
    }

    /// The mode facts under [`CheckCx::server_dom`]: [`CheckCx::modes`]' answers, but where the
    /// premise holds, `document` is absent in the server build, so `typeof document` folds to
    /// `"undefined"` there (`solid_semantic::modes::ServerDom`). Where the premise does not
    /// hold, or the module reads no global `document`, the two are one and this is
    /// [`CheckCx::modes`]' slot. Computed on first use; opaque above the depth gate.
    pub fn modes_without_document(&self) -> &Modes {
        if self.server_dom() == ServerDom::Unknown
            || !self
                .facts
                .scoping
                .root_unresolved_references()
                .contains_key("document")
        {
            return self.modes();
        }
        self.shared.server_dom.modes.get_or_init(|| {
            if self.depth().is_err() {
                return Modes::opaque();
            }
            let outside = self.outside();
            Modes::find_with(
                &self.module.program,
                &self.facts.scoping,
                self.imports(),
                Some(self.values()),
                outside
                    .as_ref()
                    .map(|outside| outside as &dyn solid_semantic::values::Outside),
                self.meta_env(),
                ServerDom::Absent,
            )
        })
    }

    /// [`CheckCx::reach`] under [`CheckCx::server_dom`]: [`CheckCx::modes_without_document`]'s
    /// answer, `Never` in a build where its function is proven never run (the call graph of
    /// [`CheckCx::called`], found on these mode facts: a function called only under a guard
    /// the premise folds is ruled out too). Where the two mode facts are one, this is
    /// [`CheckCx::reach`]. In a module the host's server-function pass extracts functions
    /// from, these mode facts with those functions read, as [`CheckCx::reach`] reads them.
    pub fn reach_without_document(&self, span: Span) -> Reach {
        let modes = self.modes_without_document();
        if std::ptr::eq(modes, self.modes()) {
            return self.reach(span);
        }
        if let Some(extracted) = self
            .shared
            .server_dom
            .extracted
            .get_or_init(|| self.find_extracted(ServerDom::Absent))
        {
            return extracted.of(span);
        }
        let called = self.shared.server_dom.called.get_or_init(|| {
            if !modes.any_never() {
                return None;
            }
            let directive = match &self.render_config().server_directive {
                Known::Known(directive) => Known::Known(directive.as_deref()),
                Known::Unknown => Known::Unknown,
            };
            Called::find(&self.module.program, modes, self.calls(), directive)
        });
        let reach = modes.of(span);
        match called {
            Some(called) => called.reach(modes, self.calls(), span.start, reach),
            None => reach,
        }
    }
}

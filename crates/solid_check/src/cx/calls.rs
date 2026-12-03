//! The call-graph facts (`solid_semantic::calls`): [`CheckCx::calls`].

use std::cell::OnceCell;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<solid_semantic::Calls>;

impl CheckCx<'_, '_> {
    /// Who calls what, which calls are Solid's primitives, and which functions are rendered as
    /// components (`solid_semantic::calls`), computed on first use. The checker targets Solid 2
    /// only (Solid 1.x is out of scope): `solid-js`, `@solidjs/signals` and `@solidjs/web` are
    /// Solid 2.0.4's by premise, and its JSX is compiled by Solid's transform
    /// ([`solid_semantic::Host::SOLID`]). A bundler alias that may match any of them, or the
    /// relative imports inside their packages, unproves them all ([`solid_semantic::Host::aliased`]); no host passes its aliases to the checker
    /// yet, so none is redirected here. A module deeper than
    /// [`MAX_PLANNED_DEPTH`](crate::depth::MAX_PLANNED_DEPTH) is opaque
    /// ([`solid_semantic::Calls::unknown`]: nothing confident), with the reason
    /// [`CheckCx::depth`]: the call graph's walk recurses on the tree. Closed data
    /// (`Calls::data`, FACTS2 D) is in this slot: a stylesheet import is closed only when the
    /// host forwarded its bundler's configuration ([`CheckCx::render_config`]'s aliases known).
    pub fn calls(&self) -> &solid_semantic::Calls {
        self.shared.calls.get_or_init(|| {
            if self.depth().is_err() {
                return solid_semantic::Calls::unknown();
            }
            // The stylesheet premise (`Calls::data`): only when the host forwarded its
            // bundler's configuration (its aliases).
            let bundled = self.render_config().aliases.is_known();
            solid_semantic::Calls::find(
                &self.module.program,
                &self.facts.scoping,
                self.imports(),
                solid_semantic::Host::SOLID.bundled(bundled),
            )
        })
    }
}

//! The call-graph facts (`solid_semantic::calls`): [`CheckCx::calls`].

use std::cell::OnceCell;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<solid_semantic::Calls>;

impl CheckCx<'_, '_> {
    /// Who calls what, which calls are Solid's primitives, and which functions are rendered as
    /// components (`solid_semantic::calls`), computed on first use. The checker targets Solid 2
    /// only (Solid 1.x is out of scope): `solid-js`, `@solidjs/signals` and `@solidjs/web` are
    /// Solid 2.0.4's by premise, and its JSX is compiled by Solid's transform, unless a bundler
    /// alias the host forwarded may apply to one of them or to the imports inside their
    /// packages: then none is proven ([`CheckCx::solid_host`], the host these facts are built
    /// with; an ordinary Vite config, whose only regular expressions are Vite's own, keeps
    /// the premise). A module deeper than
    /// [`MAX_PLANNED_DEPTH`](crate::depth::MAX_PLANNED_DEPTH) is opaque
    /// ([`solid_semantic::Calls::unknown`]: nothing confident), with the reason
    /// [`CheckCx::depth`]: the call graph's walk recurses on the tree. Closed data
    /// (`Calls::data`, FACTS2 D) is in this slot: a stylesheet import is closed only when the
    /// host forwarded its bundler's configuration with every alias described
    /// (`Host::bundled`).
    pub fn calls(&self) -> &solid_semantic::Calls {
        self.reads_identity();
        self.shared.calls.get_or_init(|| {
            if self.depth().is_err() {
                return solid_semantic::Calls::unknown();
            }
            solid_semantic::Calls::find(
                &self.module.program,
                &self.facts.scoping,
                self.imports(),
                self.solid_host(),
            )
        })
    }
}

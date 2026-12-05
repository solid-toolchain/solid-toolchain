//! Mode reachability (FACTS.md M, `solid_semantic::modes`, and through the call graph,
//! `solid_semantic::called`): [`CheckCx::modes`], [`CheckCx::called`] and [`CheckCx::reach`].
//!
//! Question: does this node run in the client build, in the server build, in both, or in
//! neither? Answer: `Reach { client, server }`, each `Run::{Runs, Never, Unknown(Why)}`.
//! Confident core: the module documentation of `solid_semantic::modes` (`Never` only where a
//! condition the constants fold in that build, an abrupt completion, or an unreferenced function
//! declaration rules it out; `Runs` only where every condition on the way folds in its favour;
//! `isServer` from `@solidjs/web` bound per build, `window`/`document` objects in the client
//! build; every other undecided condition `Unknown` with its reason: runtime data, the
//! environment, an entangled module, a module too deep). One walk per module (two in a module
//! that reads its environment), answers kept as sorted ranges, queried by binary search.
//! Above the depth gate ([`CheckCx::depth`]) every answer is `Unknown(TooDeep)`. A function
//! whose every way to run is a site of the module that never runs in a build never runs there
//! either ([`CheckCx::called`]: the call graph is built only where a mode answer is `Never`).

use std::cell::OnceCell;

use solid_kernel::Span;
use solid_semantic::called::Called;
use solid_semantic::host::Known;
use solid_semantic::modes::{MetaEnv, Modes, Reach};

use crate::CheckCx;

#[derive(Default)]
pub(crate) struct Cells {
    modes: OnceCell<Modes>,
    /// The functions proven never run, per build; `None` where nothing can be.
    called: OnceCell<Option<Called>>,
}

impl CheckCx<'_, '_> {
    /// The module's mode reachability, computed on first use, on the module's constants
    /// ([`CheckCx::values`]) and imports, with the flags of `import.meta.env` the host attests
    /// ([`CheckCx::meta_env`]).
    pub fn modes(&self) -> &Modes {
        self.shared.modes.modes.get_or_init(|| {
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
            )
        })
    }

    /// The flags of `import.meta.env` the host attests (`RenderConfig::vite_env`): Vite's `SSR`
    /// per build, and `DEV` where the host also knows `dev`. Nothing for a test runner's module,
    /// nor where the host does not attest Vite (research 2.10: never a default).
    pub fn meta_env(&self) -> MetaEnv {
        let render = self.render_config();
        if render.vite_env != Known::Known(true) || self.options.host.test_module {
            return MetaEnv::default();
        }
        MetaEnv {
            ssr: true,
            dev: render.dev.known().copied(),
        }
    }

    /// The functions of the module proven never run in a build because every site that runs
    /// them never runs there (`solid_semantic::called`), computed on first use, only for a
    /// module the mode facts rule something out in. `None` where nothing can be.
    pub fn called(&self) -> Option<&Called> {
        self.shared
            .modes
            .called
            .get_or_init(|| {
                let modes = self.modes();
                if !modes.any_never() {
                    return None;
                }
                let directive = match &self.render_config().server_directive {
                    Known::Known(directive) => Known::Known(directive.as_deref()),
                    Known::Unknown => Known::Unknown,
                };
                Called::find(&self.module.program, modes, self.calls(), directive)
            })
            .as_ref()
    }

    /// Whether the node at `span` runs in each build: [`CheckCx::modes`]' answer, `Never` in a
    /// build where its function is proven never run ([`CheckCx::called`]).
    pub fn reach(&self, span: Span) -> Reach {
        let reach = self.modes().of(span);
        match self.called() {
            Some(called) => called.reach(self.modes(), self.calls(), span.start, reach),
            None => reach,
        }
    }
}

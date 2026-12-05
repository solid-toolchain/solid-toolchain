//! Import retention (`solid_semantic::retained`) with mode reachability (FACTS.md M):
//! [`CheckCx::retained`] and [`CheckCx::import_use`].
//!
//! Question: does the module keep a value use of this import that runs in the builds the host
//! makes? A rule whose report is "this import fails when the module is loaded" needs it: a
//! build that leaves the package external drops an import it finds unused, and then nothing
//! fails (sol-pr32 1: Vite's server build, a library build, Vitest).
//!
//! Answer: `Ok(())`, or [`Unused`] with its reason. Confident core: the module documentation of
//! `solid_semantic::retained` (what the module keeps: every rule errs towards "dropped") and of
//! `solid_semantic::modes` (a kept use counts in a build only when the build may keep it:
//! [`solid_semantic::modes::Run::kept`], so a use behind `import.meta.env.SSR`,
//! `process.env.NODE_ENV` or any condition the build may fold is unknown, never a proof; one in
//! a component's props or children counts, #185). The
//! build is the host's ([`CheckCx::module_build`], the one fact of which build runs a module:
//! a compile's own, a project's with no server render by what it resolves for); where the
//! host does not know it (a server render exists, a test runner's module, another renderer),
//! a use must run in both, since either may be the build that loads the module. Above the
//! depth gate ([`CheckCx::depth`]) nothing is known.
//!
//! One walk of the module on first use ([`CheckCx::retained`]), then per question the kept
//! uses of that binding, each a binary search of the reachability's ranges.

use std::cell::OnceCell;

use oxc_syntax::symbol::SymbolId;
use solid_semantic::host::Build;
use solid_semantic::modes::{Mode, Run};
use solid_semantic::retained::{Dropped, Opaque, Retained};

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Retained>;

/// Why an import has no use that is proven kept and running ([`CheckCx::import_use`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unused {
    /// The module keeps no value use of it (`solid_semantic::retained::Dropped`).
    Dropped(Dropped),
    /// It keeps some, and none is known to run in this build: the reach of the last one.
    Build(Mode, Run),
}

impl<'c> CheckCx<'c, '_> {
    /// The module's import retention, computed on first use.
    pub fn retained(&self) -> &Retained {
        self.shared.retained.get_or_init(|| {
            if self.depth().is_err() {
                return Retained::opaque(Opaque::TooDeep);
            }
            Retained::find(&self.module.program, &self.facts.scoping, self.imports())
        })
    }

    /// Whether the module keeps a value use of the import bound to `symbol` that may run in
    /// every build the host makes (the module documentation).
    pub fn import_use(&self, symbol: SymbolId) -> Result<(), Unused> {
        let uses = self.retained().uses(symbol).map_err(Unused::Dropped)?;
        let builds: &[Mode] = match self.module_build() {
            Ok(Build::Client) => &[Mode::Client],
            Ok(Build::Server) => &[Mode::Server],
            Err(_) => &[Mode::Client, Mode::Server],
        };
        for &build in builds {
            let mut last = Run::Never;
            let runs = uses.iter().any(|span| {
                last = self.reach(*span).of(build);
                last.kept() == Some(true)
            });
            if !runs {
                return Err(Unused::Build(build, last));
            }
        }
        Ok(())
    }
}

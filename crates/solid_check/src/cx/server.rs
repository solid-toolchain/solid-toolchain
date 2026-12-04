//! The module's server-only code (`solid_semantic::server::ServerOnly`):
//! [`CheckCx::server_code`]; the server-function pass's own verdicts on it, for the hosts that
//! run no such pass: [`CheckCx::server_captures`] (its capture check),
//! [`CheckCx::server_module`] (a module-level directive file's exports and error) and
//! [`CheckCx::misplaced_directives`] (the directive's text where no directive can be);
//! the functions the server-function pass extracts
//! (`solid_semantic::server::extracted`): [`CheckCx::server_functions`].

use std::cell::OnceCell;

use oxc_span::Span;
use oxc_syntax::node::NodeId;
use solid_semantic::Scoping;
use solid_semantic::modes::Modes;
use solid_semantic::server::{CaptureError, ServerFacts};
use solid_syntax::Module;

use crate::{CheckCx, ServerOnly, Shared, TooDeep};

#[derive(Default)]
pub(crate) struct Cells {
    only: OnceCell<ServerOnly>,
    captures: OnceCell<Vec<CaptureError>>,
    pass_modes: OnceCell<Modes>,
    module: OnceCell<Option<ServerFacts>>,
    misplaced: OnceCell<Result<Vec<Span>, TooDeep>>,
    extracted: OnceCell<Vec<NodeId>>,
}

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
            .only
            .get_or_init(|| ServerOnly::find(module, scoping, directive))
    }
}

impl<'c> CheckCx<'c, '_> {
    /// The module's server-only code (`solid_semantic::server::ServerOnly`).
    pub fn server_code(&self) -> &ServerOnly {
        self.shared.server_code(
            self.module,
            &self.facts.scoping,
            self.options.server.directive,
        )
    }

    /// Every closure capture and method directive the server-function pass's capture check
    /// rejects (`solid_semantic::server::invalid_captures`, the validator walking on past the
    /// first error), in source walk order; computed on first use. Empty without the
    /// directive's text in the source (the pass's own gate), for a module-level directive
    /// file, and where the analysis options run no pass. The pass's own dead-code proof is the
    /// mode facts as the pass finds them ([`CheckCx::pass_modes`]), read from their slot when a
    /// capture first needs them; above the depth gate the validator finds them itself, as the
    /// pass does.
    pub fn server_captures(&self) -> &'c [CaptureError] {
        let shared: &'c Shared = self.shared;
        shared.server.captures.get_or_init(|| captures(self))
    }

    /// The module's mode facts as the server-function pass finds them: from the module alone
    /// (`Modes::find` with no host answering for its imports), since a compile has no project.
    /// A project's exported constants (#115, #125) rule out more code in [`CheckCx::modes`],
    /// and a capture there is still the pass's error, so its capture check must not read them.
    /// Where the host answers for none of the module's imports (no module summaries, or no
    /// import they prove a constant: [`solid_semantic::Values::answered_outside`]) the two views
    /// are one, and this is [`CheckCx::modes`]'s slot. Computed on first use; opaque above the
    /// depth gate.
    pub fn pass_modes(&self) -> &Modes {
        if self.outside().is_none() || !self.values().answered_outside() {
            return self.modes();
        }
        self.shared.server.pass_modes.get_or_init(|| {
            if self.depth().is_err() {
                return Modes::opaque();
            }
            Modes::find(
                &self.module.program,
                &self.facts.scoping,
                self.imports(),
                None,
            )
        })
    }

    /// The pass's facts on a module-level directive file (`solid_semantic::server::facts`:
    /// its registered exports, its first error); `None` for any other module. Computed on
    /// first use.
    pub fn server_module(&self) -> Option<&'c ServerFacts> {
        let shared: &'c Shared = self.shared;
        shared
            .server
            .module
            .get_or_init(|| {
                let directive = self.options.server.directive;
                solid_semantic::server::module_level(&self.module.program, directive).then(|| {
                    solid_semantic::server::facts(
                        self.module,
                        &self.facts.scoping,
                        &self.options.server,
                    )
                })
            })
            .as_ref()
    }

    /// The directive's exact text as a statement no directive prologue holds
    /// (`solid_semantic::server::misplaced_directives`), in source order; computed on first
    /// use, empty without the text in the source. Unknown ([`TooDeep`]) above the depth gate.
    pub fn misplaced_directives(&self) -> Result<&'c [Span], TooDeep> {
        let shared: &'c Shared = self.shared;
        shared
            .server
            .misplaced
            .get_or_init(|| {
                let directive = self.options.server.directive;
                if !self.source().contains(directive) {
                    return Ok(Vec::new());
                }
                self.depth()?;
                Ok(solid_semantic::server::misplaced_directives(
                    self.module,
                    directive,
                ))
            })
            .as_ref()
            .map(Vec::as_slice)
            .map_err(|error| *error)
    }

    /// The functions the server-function pass extracts under `directive`
    /// (`solid_semantic::server::extracted`: the pass's own sites), sorted by `NodeId`, computed
    /// on first use. `directive` is the host's (`RenderConfig::server_directive`), one per
    /// module.
    pub fn server_functions(&self, directive: &str) -> &[NodeId] {
        self.shared
            .server
            .extracted
            .get_or_init(|| solid_semantic::server::extracted(self.module, directive))
    }
}

/// The pass's capture check on the module, with the pass's own mode facts
/// ([`CheckCx::pass_modes`]).
fn captures<'s>(cx: &'s CheckCx<'_, '_>) -> Vec<CaptureError> {
    // The pass's gate: without the directive's text it validates nothing, and asks nothing.
    let validates = cx.source().contains(cx.options.server.directive);
    let modes: Option<Box<dyn Fn() -> &'s Modes + 's>> =
        (validates && cx.depth().is_ok()).then(|| Box::new(|| cx.pass_modes()) as _);
    solid_semantic::server::invalid_captures(
        cx.module,
        &cx.facts.scoping,
        &cx.options.server,
        modes,
    )
}

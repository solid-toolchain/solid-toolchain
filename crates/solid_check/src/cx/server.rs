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
    /// Debug builds: the shortcut of [`CheckCx::pass_modes`] checked, once per module.
    #[cfg(debug_assertions)]
    shortcut_checked: OnceCell<()>,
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
    /// file, where the analysis options run no pass, and for a `.tsrx` module: there the
    /// host's pass runs on the JSX compile's output, not on the module as written (below,
    /// `captures`). The pass's own dead-code proof is the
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
    /// are one, and this is [`CheckCx::modes`]'s slot, unless the constants fold a possible
    /// classic script as the module Solid's compile makes of it
    /// ([`solid_semantic::Values::compiled`]): the pass, which does not take that premise,
    /// finds them opaque there. Computed on first use; opaque above the depth gate.
    ///
    /// Debug builds check that claim once per module that takes the shortcut with a host that
    /// could have answered: the slot equals the mode facts found from the module alone. A mode
    /// fact that came to ask the host something new (a global, another import's answer) would
    /// make the two views differ while no import is answered, and fail there. Release builds
    /// never walk twice; `solid_project`'s `server_captures_match_the_pass_on_generated_modules`
    /// keeps the same claim on generated capture shapes, against the pass itself.
    pub fn pass_modes(&self) -> &Modes {
        let values = self.values();
        if (self.outside().is_none() || !values.answered_outside()) && !values.compiled() {
            let modes = self.modes();
            #[cfg(debug_assertions)]
            self.shared
                .server
                .shortcut_checked
                .get_or_init(|| self.check_shortcut(modes));
            return modes;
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

    /// Debug builds: [`CheckCx::pass_modes`]'s shortcut, `modes` (the [`CheckCx::modes`] slot),
    /// equals the mode facts the pass finds, with no host. Nothing to check without a host (the
    /// slot was found with none) or above the depth gate (both opaque).
    #[cfg(debug_assertions)]
    fn check_shortcut(&self, modes: &Modes) {
        if self.outside().is_none() || self.depth().is_err() {
            return;
        }
        let alone = Modes::find(
            &self.module.program,
            &self.facts.scoping,
            self.imports(),
            None,
        );
        assert_eq!(
            modes, &alone,
            "pass_modes: the host answered for no import, yet the module's mode facts differ \
             from the pass's (found from the module alone)"
        );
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
///
/// Nothing on a `.tsrx` module (#169). Authored TSRX does not parse as JavaScript, so Vite's
/// server-function step runs on it after Solid's compile (`solid:server-functions/tsrx-compiler`),
/// on the DOM or SSR output of each build, while the rules read the lowered module before the
/// JSX compile. The two differ, and the output depends on the compile's options: the compile
/// drops an attribute whose value folds to `false` (`data-a={false && (async () => { "use
/// server"; return x; })}` holds no server function in either build, so the pass accepts it), an
/// SSR build drops event handlers, and `lowerShow` turns a `<Show>` into a conditional the mode
/// facts fold. A check that cannot see the output stays silent (the method directives
/// `solid/valid-use-server` reads from here included).
fn captures<'s>(cx: &'s CheckCx<'_, '_>) -> Vec<CaptureError> {
    if cx.module.is_tsrx() {
        return Vec::new();
    }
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

//! `solid/valid-use-server`: a server directive the server-function pass ignores or rejects
//! (eslint-plugin-solid 0.20.1's rule of the same name, MIT), narrowed to what the pass's own
//! facts decide. Report only, never a fix: moving or rewriting a directive moves code between
//! the client and the server (sol-pr13).
//!
//! - **A module-level directive file's export that is never a function.** The pass registers
//!   every export of such a file as a server function (`registerServerReference`, which throws
//!   on a non-function when the server build loads the module). The pass's own trace of each
//!   export to its value (`solid_semantic::server::ExportedBinding::not_a_function`: a literal,
//!   a template, an array or object literal, a unary, binary or update expression). Nothing
//!   where the pass rejects the file (its error is the compile's).
//! - **A directive on a method, getter or setter.** The pass's own error (`solid/server-function`,
//!   its capture check's `CaptureError::Method`, read from [`CheckCx::server_captures`] with its
//!   message): renamed here only in a check-only host (FACTS.md V, one owner per problem;
//!   [`CheckCx::host_compiles`]). A compile leaves it to the pass: where the pass runs (the Vite
//!   plugin), it rejects the module before the JSX compile sees it, and a compile host attests
//!   nothing about whether it runs (a bare `transform` defaults `serverDirective` without running
//!   `transformDirectives`, where the directive does nothing; #89 follow-up).
//! - **The directive's exact text where no directive can be.** A string statement of a module or
//!   function body past its directive prologue, the configured directive's literal text, not
//!   parenthesized ([`CheckCx::misplaced_directives`]): the parser does not read it as a
//!   directive, so the pass ignores it. Nothing in server-only code (it changes nothing there).
//!   A template, a parenthesized string, an escape or a near miss is not reported (writing one
//!   is a way to keep the text inert; intent is not a fact).
//!
//! **The host's directive** (`serverDirective`): nothing where the host runs no server-function
//! pass on the module, or does not say, as `solid/no-invalid-server-capture`.
//!
//! **Not TypeScript's.** TypeScript accepts every reported form.

use solid_semantic::Needs;
use solid_semantic::server::{CaptureError, method_message};

use crate::{Check, CheckCx};

pub struct ValidUseServer;

pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&ValidUseServer, crate::Presets::v2(2, 2));

impl Check for ValidUseServer {
    fn rule(&self) -> &'static str {
        "solid/valid-use-server"
    }

    fn description(&self) -> &'static str {
        "A server directive the server-function pass ignores (placed after another statement) or rejects (on a method), or a module-level directive file exporting a value that is never a function"
    }

    fn needs(&self) -> Needs {
        Needs::JSX
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // The host's server-function pass (`RenderConfig::server_directive`): nothing when it
        // runs none on the module, or when the host does not say.
        if !matches!(cx.render_config().server_directive.known(), Some(Some(_))) {
            return;
        }
        let directive = cx.options.server.directive;
        // Every report holds the directive's text.
        if !cx.source().contains(directive) {
            return;
        }
        if let Some(server) = cx.server_module() {
            // The pass rejects the file: its error is the compile's, nothing registers.
            if server.error.is_some() {
                return;
            }
            let exports = server.module.iter().flat_map(|module| &module.bindings);
            for span in exports.filter_map(|binding| binding.not_a_function) {
                cx.report_in_server_code(
                    span,
                    format!(
                        "Every export of a module-level \"{directive}\" file is registered as a server function, and this value is never a function: Solid's `registerServerReference` throws on it when the server build loads the module. Move it to another module."
                    ),
                );
            }
            // The whole module is server code: no other directive in it does anything.
            return;
        }
        if !cx.host_compiles() {
            // The pass's validator (`CheckCx::server_captures`): empty on a `.tsrx` module, whose
            // pass runs on the compiled output (#169).
            for capture in cx.server_captures() {
                if let CaptureError::Method { name, span } = capture {
                    // The pass's text, as a sentence.
                    let message = method_message(name, directive);
                    let message = format!("A{}", &message[1..]);
                    cx.report_in_server_code(*span, message);
                }
            }
        }
        // Too deep to walk: nothing (unknown).
        let Ok(misplaced) = cx.misplaced_directives() else {
            return;
        };
        for &span in misplaced {
            cx.report(
                span,
                format!(
                    "This \"{directive}\" is not a directive: a directive must come before every other statement of its function or module (only comments and other directives may precede it), so the server-function pass ignores this string."
                ),
                Vec::new(),
            );
        }
    }
}

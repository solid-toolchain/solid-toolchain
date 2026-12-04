//! `solid/no-invalid-server-capture`: a server function that captures a variable from an
//! enclosing non-module scope (eslint-plugin-solid's rule of the same name, MIT).
//!
//! An extracted server function runs elsewhere than where it is written: hoisted to module top
//! level on the server, replaced by a network proxy on the client. A binding declared between the
//! module and the function, and the `this`/`arguments` a marked arrow takes from around it, do
//! not exist there. The server-function pass rejects the module (`solid/server-function`, its
//! capture check); this rule exposes the same check (`solid_semantic::server::invalid_captures`,
//! the pass's validator walking on past the first error), so an editor, `solid-check` and
//! `check`, which never run that pass, report it, and every capture rather than the first.
//!
//! **Exposed, not reimplemented:** the pass's own eligibility (a function whose body's directive
//! prologue holds the directive, its literal text; declarations, expressions and arrows; not
//! methods, getters or setters, whose directive is `solid/valid-use-server`'s error; directives
//! inside a server function ignored), its scopes (type-only references erased, a named function
//! expression's own name and a bubbled declaration's own recursive calls allowed, unreachable
//! references skipped, `this` and `arguments` by what binds them, `new.target`, `super` and an
//! enclosing class's private names), its gate (the directive's text in the source, a
//! module-level file never checked).
//!
//! **The host's directive.** The rule reads the directive the host's server-function pass
//! extracts on the module (`serverDirective`, `ServerOptions::extracted`): Vite's
//! `serverFunctions.directive` where its filter admits the module, and nothing where the pass
//! never runs (server functions off, the module filtered out), since the function then stays
//! where it is written; `solid-check.json`'s `serverDirective` for the CLI and the language
//! server, `"use server"` by default (they cannot see a bundler's filter: `false` there turns the
//! rule's reports off).
//!
//! **Not TypeScript's.** An enclosing function's untyped `this` is TypeScript's TS2683 under
//! `noImplicitThis` (`strict`), at the same token: the rule asks the type layer
//! (`Ask::Rejected` with TS2683, the file's semantic diagnostics) and reports a `this` only where
//! TypeScript accepts it (a typed receiver, an unchecked script), or where nothing answers (no
//! type layer: the report stands). Likewise `arguments` read by an arrow outside every function
//! is TS2304 (Cannot find name) in a checked file (`Ask::Rejected` with TS2304). An enclosing
//! function's `arguments`, `new.target`, `super` and private names are never TypeScript errors
//! there. `arguments` in a class field initializer or static block and `super` outside the
//! members that bind it (TS2662, TS2660) are JavaScript early errors, not captures: the module
//! does not parse (`solid/parse`), so the rule never sees them.
//!
//! **One report per channel.** The JSX `transform` never runs the server-function pass, so its
//! `checks` report the rule only; the pass's entry (`transformDirectives`, the Vite plugin's
//! server-function step) runs no rules and reports its error alone. In Vite the pass runs first
//! (`enforce: 'pre'`) and rejects a capturing module in every environment before the JSX
//! compile's rules see it; where it does not run, the rule reports nothing.

use solid_semantic::Needs;
use solid_semantic::modes::Modes;
use solid_semantic::server::{CaptureError, Implicit};

use crate::{Check, CheckCx};

pub struct NoInvalidServerCapture;

/// The pass's capture check on the module, with the module's mode facts slot.
fn captures<'s>(cx: &'s CheckCx<'_, '_>) -> Vec<CaptureError> {
    // The pass's gate: without the directive's text it validates nothing, and asks nothing.
    let validates = cx.source().contains(cx.options.server.directive);
    let modes: Option<Box<dyn Fn() -> &'s Modes + 's>> =
        (validates && cx.depth().is_ok()).then(|| Box::new(|| cx.modes()) as _);
    solid_semantic::server::invalid_captures(
        cx.module,
        &cx.facts.scoping,
        &cx.options.server,
        modes,
    )
}

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoInvalidServerCapture, crate::Presets::v2(2, 2));

impl Check for NoInvalidServerCapture {
    fn rule(&self) -> &'static str {
        "solid/no-invalid-server-capture"
    }

    fn description(&self) -> &'static str {
        "A server function capturing a variable, `this` or `arguments` from an enclosing non-module scope: it does not exist where the function runs"
    }

    /// The type layer only for an untyped `this` TypeScript may already reject (TS2683).
    fn needs(&self) -> Needs {
        Needs::JSX.union(Needs::TYPES)
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // The host's server-function pass (`RenderConfig::server_directive`): nothing when it
        // runs none on the module, or when the host does not say.
        if !matches!(cx.render_config().server_directive.known(), Some(Some(_))) {
            return;
        }
        // The pass's own dead-code proof is the mode facts' (`CheckCx::modes`), read from the
        // module's slot when a capture first needs it (a module whose server functions capture
        // nothing never builds them); above the depth gate the validator finds them itself, as
        // the pass does.
        let captures = captures(cx);
        for capture in captures {
            // TypeScript's to report at the same token where it rejects it (D12): TS2683 for an
            // enclosing function's untyped `this` (under `noImplicitThis`), TS2304 for
            // `arguments` outside every function.
            let rejected: Option<u32> = match capture {
                // `'this' implicitly has type 'any' because it does not have a type annotation.`
                CaptureError::Implicit {
                    name: Implicit::This,
                    ..
                } => Some(2683),
                // `Cannot find name 'arguments'.`
                CaptureError::Implicit {
                    name: Implicit::Arguments,
                    at_module_level: true,
                    ..
                } => Some(2304),
                _ => None,
            };
            let (span, message) = match capture {
                CaptureError::Binding {
                    name,
                    reference,
                    declared_in_function,
                    ..
                } => {
                    let kind = if declared_in_function {
                        "function"
                    } else {
                        "block"
                    };
                    (
                        reference,
                        format!(
                            "Server functions cannot capture '{name}' from an enclosing {kind}: on the server the function is hoisted to module level and on the client it becomes a network proxy, so the captured variable does not exist at runtime. Use parameters, module-level bindings, imports, or globals instead."
                        ),
                    )
                }
                CaptureError::Implicit {
                    name: Implicit::Arguments,
                    span,
                    at_module_level: true,
                } => (
                    span,
                    "Server functions cannot read `arguments` outside a function: this one is an arrow at module level, where `arguments` does not exist, in place or where it runs. Declare a rest parameter instead.".to_owned(),
                ),
                CaptureError::Implicit { name, span, .. } => {
                    let (name, missing) = match name {
                        Implicit::This => (
                            "this",
                            "`this` is undefined. Pass the value in as a parameter instead",
                        ),
                        Implicit::Arguments => (
                            "arguments",
                            "`arguments` does not exist. Declare a rest parameter instead",
                        ),
                        Implicit::NewTarget => (
                            "new.target",
                            "`new.target` is a syntax error. Pass what you need from it in as a parameter instead",
                        ),
                        Implicit::Super => (
                            "super",
                            "`super` is a syntax error. Read what you need from it before the call and pass it in as a parameter instead",
                        ),
                    };
                    // Only a method, accessor, field initializer or static block binds `super`
                    // (an arrow outside them does not parse).
                    let from = if name == "super" {
                        "the enclosing method or class member"
                    } else {
                        "an enclosing function"
                    };
                    (
                        span,
                        format!(
                            "Server functions cannot capture `{name}` from {from}: this one is an arrow, hoisted to module level on the server, where {missing}."
                        ),
                    )
                }
                CaptureError::PrivateName { name, span } => (
                    span,
                    format!(
                        "Server functions cannot use `#{name}` of an enclosing class: this one is hoisted to module level on the server, outside the class body that declares `#{name}`, where it is a syntax error. Read it before the call and pass the value in as a parameter instead."
                    ),
                ),
                CaptureError::DirectEval { span } => (
                    span,
                    "Server functions cannot call `eval` directly here: it sees the variables of an enclosing function, class or block, which do not exist where the function is hoisted to on the server. Pass the values in as parameters instead.".to_owned(),
                ),
                // `solid/valid-use-server`'s: the directive on a method does nothing.
                CaptureError::Method { .. } => continue,
            };
            if let Some(code) = rejected {
                let diagnostic = cx.diagnostic(span, message, Vec::new());
                cx.report_unless_rejected_anywhere(&[code], span, diagnostic);
            } else {
                cx.report_in_server_code(span, message);
            }
        }
    }
}

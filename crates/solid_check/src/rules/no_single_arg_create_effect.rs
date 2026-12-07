//! `solid/no-single-arg-create-effect`: Solid's `createEffect`/`createRenderEffect` called with
//! one function where that throws (eslint-plugin-solid 0.20.1's rule of the same name, in its
//! `v2` presets).
//!
//! Solid 2.0.4's `createEffect(compute, effect)` takes a compute function and an effect
//! function. Its client implementation (`@solidjs/signals`, which `solid-js`'s browser entry
//! re-exports) throws when the effect is missing: `createEffect(fn)` at once
//! (`MISSING_EFFECT_FN` in development, a `TypeError` reading `effect` of `undefined` in
//! production), `createRenderEffect(fn)` once it runs the compute and calls the missing
//! effect. `solid-js`'s server entry (`dist/server.js`) does not: its `serverEffect` runs the
//! compute and calls the effect optionally. Every decision is a fact:
//!
//! - **Identity** (`CheckCx::calls`, built with `CheckCx::solid_host`): an identified primitive
//!   call (`Calls::primitive`, `PrimitiveCall::identified`: the callee is the import binding
//!   itself, a namespace import's member, or a chain of `const` aliases of the binding read
//!   where each holds its value, `const effect = createEffect`; from `solid-js` or
//!   `@solidjs/signals`, and neither a bundler alias the host forwarded nor the host's own
//!   resolver redirects it: a `tsconfig.json` `paths` pattern, a workspace package of that
//!   name), with one argument at run time (`PrimitiveCall::arity`: one written, or spread from
//!   an array literal, `createEffect(...[fn])`). Its package (`PrimitiveCall::package`) says
//!   which implementation runs in which build.
//! - **Which build runs the module** (`CheckCx::module_build`, the host's): the compile's own
//!   (`dom`: the client build, `ssr`: the server build), or a project's that has no server
//!   render (`render.serverRender: false`), where the resolver's platform and conditions pick
//!   `solid-js`'s entry (`--platform node` is the server's, whatever conditions are listed).
//!   Otherwise, in a project host whose build is unknown only for want of its module graph
//!   (`Unbuilt::Unstated`, `Unbuilt::ServerRender`: `CheckCx::loads` is `Loads::Asked`), the
//!   report is gated on `Ask::Loaded(build)`, which the project's build fact answers
//!   (`solid_project::builds`: the builds' entries over the imports every bundler keeps): a
//!   module the client build is proven to load runs `solid-js`'s browser entry, whatever else
//!   loads it. Unknown stays silent: a module may be loaded by the server build alone
//!   (gate-pr23 A, a helper only the server entry imports), and the fact never claims it is
//!   not; a universal or dynamic output is its renderer's; a test runner's file is the
//!   runner's.
//! - **Whether the call runs in that build** (`CheckCx::reach`, the mode facts M): reported only
//!   where M proves `Runs` there. `isServer` imported by name from `@solidjs/web` is bound per
//!   build, so a call under `if (isServer)` or after `if (!isServer) return` is `Never` in the
//!   client build; a namespace member (`web.isServer`), `import.meta.env.SSR` and every other
//!   test M does not fold are `Unknown`, and silent. A call in a function the module never runs
//!   and nothing outside can (`Calls::runs`: `Unrun::Unused`) is silent too.
//!   - `solid-js`: the client build only, on a proven client build and client `Runs`.
//!   - `@solidjs/signals`: one implementation under every condition, so any build: the
//!     module's build's `Runs`, or, with the build unknown, `Runs` in both, or `Runs` in one
//!     build the project's graph is asked to prove loads the module.
//! - **Whether the call really happens** (research F1, `solid_semantic::executes`): the rule
//!   declares `Needs::executes(Build::Client)`, so every report, whichever helper makes it, is
//!   dropped unless `executes` proves the call runs in the client build (`CheckCx::push`). The
//!   span asked is the call's: its callee and its argument are evaluated and complete (an
//!   undeclared argument, a TDZ read or an IIFE that throws: the call never happens), and so
//!   does everything its function evaluates before it (#253: a caught IIFE that throws, a
//!   helper that throws, an earlier one-function effect), in a function an entry invokes (the
//!   module, an exported component under the owner's lifetime premise, a local component a
//!   render that runs creates, a compute function Solid runs at creation; no callback, no
//!   direct call of a local function yet). A report that rests on the server build's run
//!   (`@solidjs/signals` in a server build, or with the build unknown) asks `executes` there
//!   too; a call only the server build runs is never reported. Missed reports, never false
//!   ones: a spread argument (the array's iterator, a built-in the module may replace), a
//!   function only an unseen caller calls.
//! - **Ruling UC** (`CheckCx::opt_in_under_provider`): the call counts as running after a
//!   plain call of an imported context hook (`useDialogContext()`) on an exported
//!   component's render path, where the project host summarizes the hook (its only throw is
//!   its provider check) and some module renders that context's provider. The report is the
//!   call's own: where the component is rendered outside the provider, the hook throws first
//!   and the call never runs, so nothing false is reported. Only the client build's question
//!   takes the premise; the server build's (`@solidjs/signals`) does not.
//! - **TypeScript** (`CheckCx::report_unless_checked`): Solid 2.0.4's types declare only the
//!   two-function forms, so TypeScript rejects every such call in a file it checks (TS2554;
//!   TS2556 for a spread). Reported only where the coverage fact proves the file unchecked
//!   (`// @ts-nocheck` as the last leading pragma, or JavaScript no checking program holds);
//!   unknown is silent. Nothing in server-only code (`"use server"` functions).
//!
//! No fix: the split between what to track and what to do is the author's.
//!
//! Cost: one argument written, or a spread, first; then the file's own pragma and dialect (a
//! TypeScript file returns); then a hash lookup in the call graph (computed once per module); only a
//! proven candidate asks the host's build (a field), the mode facts (computed once per module,
//! then a binary search) and, last, the file's coverage.

use oxc_ast::ast::{Argument, CallExpression};
use solid_semantic::Needs;
use solid_semantic::calls::{SolidPackage, SolidPrimitive, Unrun, When};
use solid_semantic::executes::Exec;
use solid_semantic::host::Build;
use solid_semantic::modes::Run;

use crate::types::TypeScope;
use crate::{Check, CheckCx, Loads, Visits};

pub struct NoSingleArgCreateEffect;

const EFFECT: &str = "In Solid 2, `createEffect` takes a compute function and an effect function: `createEffect(() => signal(), value => doWork(value))`; called with one it throws. For a derived value use `createMemo`; for a one-time side effect, call the function directly";
const RENDER_EFFECT: &str = "In Solid 2, `createRenderEffect` takes a compute function and an effect function: `createRenderEffect(() => signal(), value => doWork(value))`; called with one it throws";

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoSingleArgCreateEffect, crate::Presets::v2(2, 2));

impl Check for NoSingleArgCreateEffect {
    fn rule(&self) -> &'static str {
        "solid/no-single-arg-create-effect"
    }

    fn description(&self) -> &'static str {
        "Solid 1.x's one-function `createEffect(fn)`/`createRenderEffect(fn)`, where Solid 2's build that runs it throws (only where TypeScript does not check the file; in a project, where its module graph proves the client build loads the module, or everywhere with `render.serverRender: false`)"
    }

    fn needs(&self) -> Needs {
        // The coverage question (`Ask::Checked`) for JavaScript the host does not place; silent
        // unless the call is proven to run in the client build (research F1).
        Needs::TYPES | Needs::COVERAGE | Needs::executes(Build::Client)
    }

    fn visits(&self) -> Visits {
        Visits {
            calls: true,
            ..Visits::default()
        }
    }

    fn call(&self, cx: &mut CheckCx<'_, '_>, call: &CallExpression<'_>) {
        // Cheap first: one argument written, or a spread (an array literal's elements count:
        // `PrimitiveCall::arity`); a file TypeScript checks by its own pragma or dialect
        // (TypeScript reports TS2554 there, TS2556 for a spread).
        if call.arguments.len() != 1 && !call.arguments.iter().any(Argument::is_spread) {
            return;
        }
        if cx.file_type_scope() == Some(TypeScope::Checked) {
            return;
        }
        let calls = cx.calls();
        let Some(primitive) = calls
            .primitive(call.node_id())
            .filter(|primitive| primitive.identified() && primitive.arity == Some(1))
        else {
            return;
        };
        let message = match primitive.primitive {
            SolidPrimitive::CreateEffect => EFFECT,
            SolidPrimitive::CreateRenderEffect => RENDER_EFFECT,
            _ => return,
        };
        // A function the module never runs, and nothing outside can.
        let runs = calls.runs(primitive.from);
        if runs.when == When::Unknown(Unrun::Unused) && !runs.outside {
            return;
        }
        let package = primitive.package;
        // Ruling UC: the report is anchored on the call itself, which `executes` proves runs;
        // where a hook before it is rendered outside its provider, it throws and the call
        // never runs (`CheckCx::opt_in_under_provider`).
        cx.opt_in_under_provider();
        match throws(cx, package, call) {
            Throws::Proven => {
                let diagnostic = cx.diagnostic(call.span, message, Vec::new());
                cx.report_unless_checked(diagnostic);
            }
            Throws::Where(build) => {
                let diagnostic = cx.diagnostic(call.span, message, Vec::new());
                cx.report_where_loaded(build, diagnostic, true);
            }
            Throws::Unproven => {}
        }
    }
}

/// Whether the build that runs the module provably runs `call` with an implementation that
/// throws without the effect function ([`throws`]).
enum Throws {
    Proven,
    /// Where the host proves that this build loads the module (its module graph:
    /// `Ask::Loaded`).
    Where(Build),
    Unproven,
}

/// Whether the build that runs the module provably runs `call`, from `package`, with an
/// implementation that throws without the effect function (see the module documentation).
/// The build is the host's own when it knows it; else, in a project host, one its module graph
/// proves loads the module ([`CheckCx::loads`]: [`Loads::Asked`]): a module some entry of the
/// client build reaches runs `solid-js`'s browser entry, whatever else loads it.
fn throws(cx: &CheckCx<'_, '_>, package: SolidPackage, call: &CallExpression<'_>) -> Throws {
    let build = cx.module_build();
    let proven = |holds: bool| {
        if holds {
            Throws::Proven
        } else {
            Throws::Unproven
        }
    };
    match package {
        SolidPackage::SolidJs => match cx.loads(Build::Client) {
            Loads::Proven => proven(cx.reach(call.span).client == Run::Runs),
            Loads::Asked if cx.reach(call.span).client == Run::Runs => Throws::Where(Build::Client),
            Loads::Asked | Loads::Unproven => Throws::Unproven,
        },
        SolidPackage::Signals => {
            let reach = cx.reach(call.span);
            // The rule's `executes` filter proves the client build runs the call; a report that
            // rests on the server build's run asks `executes` there too (an IIFE that throws only
            // under `isServer` before it: the mode facts say `Runs`, the call never runs).
            let runs = |build| match build {
                Build::Client => reach.client == Run::Runs,
                Build::Server => {
                    reach.server == Run::Runs
                        && cx.executes(call.span, Build::Server) == Exec::Proven
                }
            };
            match build {
                Ok(build) => proven(runs(build)),
                Err(_) if runs(Build::Client) && runs(Build::Server) => Throws::Proven,
                // One build runs it: reported where the host proves that build loads the module.
                Err(_) => [Build::Client, Build::Server]
                    .into_iter()
                    .find(|&build| runs(build) && cx.loads(build) == Loads::Asked)
                    .map_or(Throws::Unproven, Throws::Where),
            }
        }
        SolidPackage::Web => Throws::Unproven,
    }
}

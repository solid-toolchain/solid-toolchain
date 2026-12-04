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
//! - **Identity** (`CheckCx::calls`, built with `CheckCx::solid_host`): a proven primitive call
//!   (`Calls::primitive`: the callee is the import binding itself or a namespace import's
//!   member, from `solid-js` or `@solidjs/signals`, and neither a bundler alias the host
//!   forwarded nor the host's own resolver redirects it: a `tsconfig.json` `paths` pattern, a
//!   workspace package of that name), with one argument and no spread
//!   (`PrimitiveCall::arity`). Its package
//!   (`PrimitiveCall::package`) says which implementation runs in which build.
//! - **Which build runs the module** (`CheckCx::module_build`, the host's): the compile's own
//!   (`dom`: the client build, `ssr`: the server build), or a project's that has no server
//!   render (`render.serverRender: false`), where the resolver's platform and conditions pick
//!   `solid-js`'s entry (`--platform node` is the server's, whatever conditions are listed).
//!   Otherwise unknown, with the reason (`Unbuilt`): a module may be loaded by the server build
//!   alone (gate-pr23 A, a helper only the server entry imports), and nothing says it is not;
//!   a universal or dynamic output is its renderer's; a test runner's file is the runner's.
//! - **Whether the call runs in that build** (`CheckCx::reach`, the mode facts M): reported only
//!   where M proves `Runs` there. `isServer` imported by name from `@solidjs/web` is bound per
//!   build, so a call under `if (isServer)` or after `if (!isServer) return` is `Never` in the
//!   client build; a namespace member (`web.isServer`), `import.meta.env.SSR` and every other
//!   test M does not fold are `Unknown`, and silent. A call in a function the module never runs
//!   and nothing outside can (`Calls::runs`: `Unrun::Unused`) is silent too.
//!   - `solid-js`: the client build only, on a proven client build and client `Runs`.
//!   - `@solidjs/signals`: one implementation under every condition, so any build: the
//!     module's build's `Runs`, or, with the build unknown, `Runs` in both.
//! - **TypeScript** (`CheckCx::report_unless_checked`): Solid 2.0.4's types declare only the
//!   two-function forms, so TypeScript rejects every such call in a file it checks (TS2554;
//!   TS2556 for a spread). Reported only where the coverage fact proves the file unchecked
//!   (`// @ts-nocheck` as the last leading pragma, or JavaScript no checking program holds);
//!   unknown is silent. Nothing in server-only code (`"use server"` functions).
//!
//! No fix: the split between what to track and what to do is the author's.
//!
//! Cost: one argument and no spread first; then the file's own pragma and dialect (a TypeScript
//! file returns); then a hash lookup in the call graph (computed once per module); only a
//! proven candidate asks the host's build (a field), the mode facts (computed once per module,
//! then a binary search) and, last, the file's coverage.

use oxc_ast::ast::CallExpression;
use solid_semantic::Needs;
use solid_semantic::calls::{SolidPackage, SolidPrimitive, Unrun, When};
use solid_semantic::host::Build;
use solid_semantic::modes::Run;

use crate::types::TypeScope;
use crate::{Check, CheckCx, Visits};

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
        "Solid 1.x's one-function `createEffect(fn)`/`createRenderEffect(fn)`, where Solid 2's build that runs it throws (only where TypeScript does not check the file; in a project, only with `render.serverRender: false`)"
    }

    fn needs(&self) -> Needs {
        // The coverage question (`Ask::Checked`) for JavaScript the host does not place.
        Needs::TYPES
    }

    fn visits(&self) -> Visits {
        Visits {
            calls: true,
            ..Visits::default()
        }
    }

    fn call(&self, cx: &mut CheckCx<'_, '_>, call: &CallExpression<'_>) {
        // Cheap first: one argument, not a spread; a file TypeScript checks by its own pragma
        // or dialect (TypeScript reports TS2554 there).
        let [argument] = call.arguments.as_slice() else {
            return;
        };
        if argument.is_spread() || cx.file_type_scope() == Some(TypeScope::Checked) {
            return;
        }
        let calls = cx.calls();
        let Some(primitive) = calls
            .primitive(call.node_id())
            .filter(|primitive| primitive.proven && primitive.arity == Some(1))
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
        if !throws(cx, package, call) {
            return;
        }
        let diagnostic = cx.diagnostic(call.span, message, Vec::new());
        cx.report_unless_checked(diagnostic);
    }
}

/// Whether the build that runs the module provably runs `call`, from `package`, with an
/// implementation that throws without the effect function (see the module documentation).
fn throws(cx: &CheckCx<'_, '_>, package: SolidPackage, call: &CallExpression<'_>) -> bool {
    let build = cx.module_build();
    match package {
        SolidPackage::SolidJs => {
            build == Ok(Build::Client) && cx.reach(call.span).client == Run::Runs
        }
        SolidPackage::Signals => {
            let reach = cx.reach(call.span);
            match build {
                Ok(Build::Client) => reach.client == Run::Runs,
                Ok(Build::Server) => reach.server == Run::Runs,
                Err(_) => reach.client == Run::Runs && reach.server == Run::Runs,
            }
        }
        SolidPackage::Web => false,
    }
}

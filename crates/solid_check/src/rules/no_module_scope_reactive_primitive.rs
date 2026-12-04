//! `solid/no-module-scope-reactive-primitive`: a signal created once at a module's top
//! level, in a module the server build runs, that a component rendered on the server writes
//! (eslint-plugin-solid 0.20.1's rule of the same name, `error` in its `v2-strict` preset,
//! narrowed to what the facts prove).
//!
//! On the server a module is evaluated once and serves every request: a signal it creates at
//! its top level is one value for all of them, and what one request's render writes there, the
//! next request (or a concurrent one) reads. Every decision is a fact:
//!
//! - **The server build** (`CheckCx::module_build`, `RenderConfig::server_render`): the module
//!   is compiled for Solid's server build by a host that renders on the server (an SSR compile:
//!   `generate: "ssr"`, as the Vite plugin's server environment compiles). A project host does
//!   not know which modules its server build loads (`Unbuilt::ServerRender`), and a Node build
//!   with no server render serves no requests: both are silent.
//! - **Created once, at the top level** (`CheckCx::calls`, built with `CheckCx::solid_host`): a
//!   proven `createSignal(value)` (`PrimitiveCall::value_first`: not a derived signal, which is
//!   a memo on the server), written in the module's own body
//!   (`PrimitiveCall::from` is the module) in the standard tuple shape with its setter bound
//!   (`PrimitiveCall::setter`: a plain `const`, never reassigned), that runs whenever the module
//!   is evaluated in the server build (`CheckCx::reach`: `Runs`, no undecided condition, no
//!   earlier `return` or `throw`). Not `createStore`: Solid 2.0.4's server setter takes only a
//!   draft function (a value throws: `fn is not a function`, `solid_equiv`), and functions
//!   written in place are not followed (below).
//! - **Written by a server render** (`Calls::uses`, `Calls::runs`, `Calls::sites`, M): the
//!   setter's only use (a second write may put the value back in the same render: a `finally`,
//!   a reset at the start of a render; an exported or passed setter may be written anywhere)
//!   is a call by its name, with one argument (no spread), in the body of a function this
//!   module renders as a component and nothing else runs (`Runs::when` is `Scheduled(Render)`:
//!   its every site a tag), at a point M proves runs in the server build whenever that body
//!   does (an `isServer`-guarded or early-returned write is `Never` there; a component
//!   element's children are data: silent). One of its tags must be proven to run in the server
//!   build within its holder (not in a foreign component's props), and that holder is an
//!   exported function (`Unrun::Escapes(Escape::Exported)`): one step, since a component
//!   between is not proven to run (a dead branch, a handler, a detached cycle). The value
//!   written is a parameter or a member read (`CheckCx::value`'s source: a component's props),
//!   never a constant, a call (`a()`, a helper returning it), a function (an updater may
//!   return the current value) or anything else the facts do not trace.
//!
//! Premise (stated, not proven): the exported function holding the tag is rendered by the
//! server for each request, and a component's props can differ between requests, except a
//! prop the per-prop constancy fact proves constant at every render site
//! (`CheckCx::prop_constant`: the component rendered only by this module's tags, each passing
//! a constant or nothing at the key): a write of `props.key` there writes the same value in
//! every request, and is not reported.
//!
//! Silent elsewhere, by design: writes in event handlers, refs, effects, timers, nested
//! functions, exported components (another module renders them), components two tags below
//! an export, a setter written more than once, updater functions, stores
//! (their setter takes a draft function; member writes), `createOptimistic`,
//! `createOptimisticStore`, `createProjection`, state created through a helper or an IIFE, and
//! everything a project host checks. A compile of a test runner's file
//! (`solid_semantic::host::test_module`, by its path) knows no server render. Nothing is
//! reported in server-only code (`"use server"` functions). Not a TypeScript error.
//!
//! No fix: moving state into a component or a context provider is a design change.
//!
//! Cost: a field comparison first (no SSR compile: nothing more); then the call graph's
//! primitive calls (computed once per module), each candidate's setter uses (a slice), each
//! using function's sites once (kept by function, whatever the number of writes in it), and M's
//! reach (computed once, then a binary search). One walk of the module, only when a write
//! survives, to read its argument. Linear: `tests/no_module_scope_reactive_primitive.rs`
//! (`*_cost_linear_work`).

use oxc_ast::ast::{CallExpression, Expression};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_semantic::calls::{
    Escape, FnId, Role, Scheduled, SiteKind, SolidPrimitive, Tracked, Unrun, UseKind, When,
};
use solid_semantic::host::{Build, Known};
use solid_semantic::modes::Run;
use solid_semantic::values::Source;

use crate::{Check, CheckCx};

pub struct NoModuleScopeReactivePrimitive;

pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoModuleScopeReactivePrimitive, crate::Presets::strict(2));

const MESSAGE: &str = "This signal is created once at the module's top level, and a component the server renders writes it: on the server every request shares it, so one request's data is seen by the next. Create it inside the component, or share it through a context provider";

impl Check for NoModuleScopeReactivePrimitive {
    fn rule(&self) -> &'static str {
        "solid/no-module-scope-reactive-primitive"
    }

    fn description(&self) -> &'static str {
        "a signal created once at the top level of a module the server build runs, written by a component the server renders (only in an SSR compile)"
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // The server build of a host that renders on the server: an SSR compile.
        if cx.module_build() != Ok(Build::Server)
            || cx.render_config().server_render != Known::Known(true)
        {
            return;
        }
        // Each proven write, by its call's node, with the creation it writes.
        let mut writes: FxHashMap<NodeId, (oxc_span::Span, FnId)> = FxHashMap::default();
        // Each function's answer, asked once: a component's sites are read once whatever the
        // number of writes in it.
        let mut rendered: FxHashMap<FnId, bool> = FxHashMap::default();
        {
            let calls = cx.calls();
            for (_, primitive) in calls.primitive_calls() {
                solid_kernel::work::tick();
                let Some(setter) = primitive.setter else {
                    continue;
                };
                if primitive.primitive != SolidPrimitive::CreateSignal
                    || !primitive.value_first
                    || !primitive.proven
                    || primitive.from != FnId::MODULE
                    || cx.reach(primitive.span).server != Run::Runs
                {
                    continue;
                }
                // The setter's one use, a call by its name: a second write (a reset, a
                // restoration in `finally`, at the start of a render) or a use passing it on
                // may put the value back before another request reads it.
                let [(symbol, used)] = calls.uses(setter) else {
                    continue;
                };
                solid_kernel::work::tick();
                let (true, UseKind::Call { call }) = (*symbol == setter, used.kind) else {
                    continue;
                };
                let on_server = *rendered
                    .entry(used.from)
                    .or_insert_with(|| rendered_on_server(cx, used.from));
                if on_server && cx.reach(used.span).server == Run::Runs {
                    writes.insert(call, (primitive.span, used.from));
                }
            }
        }
        if writes.is_empty() {
            return;
        }
        let mut varying = Arguments {
            cx,
            writes: &writes,
            varying: Vec::new(),
        };
        varying.visit_program(&cx.module.program);
        let mut varying = varying.varying;
        varying.sort_unstable_by_key(|span| (span.start, span.end));
        varying.dedup();
        for created in varying {
            cx.report(created, MESSAGE, Vec::new());
        }
    }
}

/// Whether `function` is a component this module renders and that nothing else runs (its every
/// site a tag; `Runs::outside` is not asked: a component an exported one renders is run from
/// outside through it, which is how a server render reaches it), with a tag proven to run in
/// the server build where its holder runs, a holder that is an export (another module renders
/// it: the premise). One step only: a component between the export and the tag is not proven
/// to run (it may sit in a dead branch, a handler or a detached cycle), so is silent.
fn rendered_on_server(cx: &CheckCx<'_, '_>, function: FnId) -> bool {
    let calls = cx.calls();
    let runs = calls.runs(function);
    if function == FnId::MODULE || runs.when != When::Scheduled(Scheduled::Render) {
        return false;
    }
    calls.sites(function).iter().any(|site| {
        solid_kernel::work::tick();
        site.kind == SiteKind::Callback(Role::Render)
            && !site.props
            && site.from != FnId::MODULE
            && calls.runs(site.from).when == When::Unknown(Unrun::Escapes(Escape::Exported))
            && cx.reach(site.span).server == Run::Runs
    })
}

/// Whether the value written can differ between requests: one the facts trace to a parameter
/// or a member read (a component's props: the premise), never a constant, a call (`a()`, a
/// helper returning it: the current value), a function (an updater, which may return the
/// current value) or anything else the facts do not trace.
fn varies(cx: &CheckCx<'_, '_>, argument: &Expression<'_>, writer: FnId) -> bool {
    let argument = argument.without_parentheses();
    matches!(
        cx.value(argument).source(),
        Some(Source::Parameter | Source::Member)
    ) && !constant_prop(cx, argument, writer)
}

/// Whether `argument` reads the writing component's props parameter (`props.key`) at a key
/// constant at every render site (`CheckCx::prop_constant`): every request then writes the same
/// value, and none sees another's. Asked last, of a write the rule would report.
fn constant_prop(cx: &CheckCx<'_, '_>, argument: &Expression<'_>, writer: FnId) -> bool {
    let Expression::StaticMemberExpression(member) = argument else {
        return false;
    };
    let Expression::Identifier(object) = &member.object else {
        return false;
    };
    let scoping = &cx.facts.scoping;
    let Some(symbol) = object
        .reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
    else {
        return false;
    };
    let calls = cx.calls();
    // The writer's own props parameter: a props object, declared in the writer itself.
    calls.tracked(symbol) == Some(Tracked::Props)
        && calls.enclosing(scoping.symbol_span(symbol).start) == writer
        && cx
            .prop_constant(writer, &member.property.name)
            .is_constant()
}

/// The creations among `writes` written with one argument that can differ between requests
/// ([`varies`]): one walk of the module.
struct Arguments<'c, 'w, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    writes: &'w FxHashMap<NodeId, (oxc_span::Span, FnId)>,
    varying: Vec<oxc_span::Span>,
}

impl<'a> Visit<'a> for Arguments<'_, '_, '_, '_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        solid_kernel::work::tick();
        if let Some(&(created, writer)) = self.writes.get(&call.node_id())
            && let [argument] = call.arguments.as_slice()
            && let Some(argument) = argument.as_expression()
            && varies(self.cx, argument, writer)
        {
            self.varying.push(created);
        }
        walk::walk_call_expression(self, call);
    }
}

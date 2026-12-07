//! `solid/no-module-scope-reactive-primitive`: a signal created once at a module's top
//! level, in a module the server build runs, that a component rendered on the server writes
//! (eslint-plugin-solid 0.20.1's rule of the same name, `error` in its `v2-strict` preset,
//! narrowed to what the facts prove).
//!
//! On the server a module is evaluated once and serves every request: a signal it creates at
//! its top level is one value for all of them, and what one request's render writes there, the
//! next request (or a concurrent one) reads. Every decision is a fact:
//!
//! - **The server build** (`CheckCx::loads`, `RenderConfig::server_render`): the module is
//!   compiled for Solid's server build by a host that renders on the server (an SSR compile:
//!   `generate: "ssr"`, as the Vite plugin's server environment compiles); or, in a project host
//!   (`solid-check`, the language server), a server build renders the exported holder (below)
//!   for each request: the report is gated on `Ask::Rendered` at the holder, which the
//!   project's build fact answers from its module graph (`solid_project::builds`'s per-request
//!   render: from an SSR entry's one rendering export, `render` or the default one, calling
//!   `@solidjs/web`'s renderer in code its runs reach, through the tags each rendered
//!   function's run evaluates), and unknown leaves silent. Loading the
//!   module is not enough (the entry may only read a constant from it), and a render the
//!   entry's evaluation runs happens once per process, not per request (#147). A Node build
//!   with no server render serves no requests: silent.
//! - **Created once, at the top level** (`CheckCx::calls`, built with `CheckCx::solid_host`): a
//!   proven `createSignal(value)` (`PrimitiveCall::value_first`: not a derived signal, which is
//!   a memo on the server), written in the module's own body
//!   (`PrimitiveCall::from` is the module) in the standard tuple shape with its setter bound
//!   (`PrimitiveCall::setter`: a plain `const`, never reassigned), that runs whenever the module
//!   is evaluated in the server build (`CheckCx::reach`: `Runs`, no undecided condition, no
//!   earlier `return` or `throw`), and proven to run there (`CheckCx::executes`, research F1:
//!   what the module evaluates before it completes normally; the rule declares
//!   `Needs::executes(Build::Server)`, so its report there is dropped otherwise). Not
//!   `createStore`: Solid 2.0.4's server setter takes only a draft function (a value throws:
//!   `fn is not a function`, `solid_equiv`), and functions written in place are not followed
//!   (below).
//! - **Written by a server render** (`Calls::uses`, `Calls::runs`, `Calls::sites`, M): the
//!   setter's only use (a second write may put the value back in the same render: a `finally`,
//!   a reset at the start of a render; an exported or passed setter may be written anywhere)
//!   is a call by its name, with one argument (no spread), in the body of a function this
//!   module renders as a component and nothing else runs (`Runs::when` is `Scheduled(Render)`:
//!   its every site a tag), at a point M proves runs in the server build whenever that body
//!   does (an `isServer`-guarded or early-returned write is `Never` there; a component
//!   element's children are data: silent), with everything the body evaluates before it proven
//!   to complete normally in the server build (research F1's shared list, through `executes`'
//!   chains: a throwing IIFE or helper, `null.x`, a temporal dead zone, a loop, or a call,
//!   member read or operator the list does not prove before the write: silent, #267;
//!   `proven_run`). One of its tags must be proven to run in the server build within its
//!   holder (not in a foreign component's props), and that holder is an exported function
//!   (`Unrun::Escapes(Escape::Exported)`): one step, since a component between is not proven
//!   to run (a dead branch, a handler, a detached cycle). #276: the holder's own code must be
//!   proven to run through the tag, every step before its end completing normally (`executes`'
//!   chains: a throw, a throwing helper, `null.x`, a temporal dead zone before it; a sibling
//!   component tag before it, unless fact M6 proves that component returns (P3a, P3b: a
//!   props-blind one returning a native element does; one reading the props or printing state
//!   is not proven, a recall loss); a spread or a marked value on the tag, evaluated as it
//!   builds the props), and what the write's read of the props runs at the tag (the getter of
//!   the key `props.k` reads, any getter for another read, the children's for `children`, every
//!   spread) must be a read of the holder's own props (`props`, `props.k`), a literal, or
//!   `?:`, `&&`, `||`, `??`, an array or object literal of those (`TagProps`): a getter that
//!   throws (`v={null.x}`, a call) leaves no write. The value
//!   written is a parameter or a member read (`CheckCx::value`'s source: a component's props),
//!   never a constant, a call (`a()`, a helper returning it), a function (an updater may
//!   return the current value) or anything else the facts do not trace. A read of `props.key`
//!   on the component's props parameter whose every render site this module shows, each
//!   passing there one primitive the constants know or nothing (research C1,
//!   `CheckCx::parameter_member_value`), is that constant: the same decision as
//!   `setA("seen")`, silent (the state moves from its initial value once; no request's data
//!   reaches another).
//!
//! Premise (stated, not proven): in an SSR compile, the exported function holding the tag is
//! rendered by the server for each request (a project host proves it: above); and a
//! component's props can differ between requests, unless C1 proves the key one constant at
//! every site (an exported, passed-on or `<Dynamic>`-rendered component's sites are unseen:
//! the premise stays).
//!
//! Silent elsewhere, by design: writes in event handlers, refs, effects, timers, nested
//! functions, exported components (another module renders them), components two tags below
//! an export, a setter written more than once, updater functions, stores
//! (their setter takes a draft function; member writes), `createOptimistic`,
//! `createOptimisticStore`, `createProjection`, state created through a helper or an IIFE, and
//! every holder a project host does not prove a server build renders per request (a module it
//! only loads, a render once per process). A compile of a test runner's file
//! (`solid_semantic::host::test_module`, by its path) knows no server render. Nothing is
//! reported in server-only code (`"use server"` functions). Not a TypeScript error.
//!
//! No fix: moving state into a component or a context provider is a design change.
//!
//! Cost: a field comparison first (no SSR compile and no project host's graph to ask: nothing
//! more); then the call graph's
//! primitive calls (computed once per module), each candidate's setter uses (a slice), each
//! using function's sites once (kept by function, whatever the number of writes in it), and M's
//! reach (computed once, then a binary search). One walk of the module, only when a write
//! survives, to read its argument. Linear: `tests/no_module_scope_reactive_primitive.rs`
//! (`*_cost_linear_work`).

use oxc_ast::ast::{
    ArrowFunctionExpression, BindingPattern, CallExpression, Expression, FormalParameters,
    Function, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild, JSXElement,
    JSXExpression, ObjectPropertyKind,
};
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::calls::{
    Escape, FnId, Role, Scheduled, SiteKind, SolidPrimitive, Unrun, UseKind, When,
};
use solid_semantic::executes::Chains;
use solid_semantic::host::{Build, Known};
use solid_semantic::modes::Run;
use solid_semantic::values::{Source, Value};

use crate::{Check, CheckCx, Loads, Needs};

pub struct NoModuleScopeReactivePrimitive;

pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoModuleScopeReactivePrimitive, crate::Presets::strict(2));

const MESSAGE: &str = "This signal is created once at the module's top level, and a component the server renders writes it: the server keeps the module, and so this signal, for every render it runs (each request, or each page it prerenders), so one render's data is seen by the next. Create it inside the component, or share it through a context provider";

impl Check for NoModuleScopeReactivePrimitive {
    fn rule(&self) -> &'static str {
        "solid/no-module-scope-reactive-primitive"
    }

    fn description(&self) -> &'static str {
        "a signal created once at the top level of a module the server build runs, written by a component the server renders (in an SSR compile, or where a project's graph proves the server renders it per request)"
    }

    fn needs(&self) -> Needs {
        // Silent unless the reported creation is proven to run in the server build (research
        // F1); the write it reports for is held to the same proof in the run (below).
        Needs::JSX | Needs::executes(Build::Server)
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // The server build of a host that renders on the server: an SSR compile, or, in a
        // project host, a holder its graph proves a server build renders per request (asked
        // after the checks: `Ask::Rendered`).
        let gate = match cx.loads(Build::Server) {
            Loads::Proven if cx.render_config().server_render == Known::Known(true) => false,
            Loads::Asked => true,
            Loads::Proven | Loads::Unproven => return,
        };
        // Each write every other premise holds for, before `executes`' proof that the server
        // build runs it ([`proven_run`]).
        let mut candidates: Vec<Candidate> = Vec::new();
        // Each function's answer, asked once: a component's sites are read once whatever the
        // number of writes in it.
        let mut rendered: FxHashMap<FnId, Option<Tag>> = FxHashMap::default();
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
                let tag = *rendered
                    .entry(used.from)
                    .or_insert_with(|| rendered_on_server(cx, used.from));
                if let Some(tag) = tag
                    && cx.reach(used.span).server == Run::Runs
                {
                    candidates.push(Candidate {
                        call,
                        created: primitive.span,
                        tag,
                        component: used.from,
                        callee: used.span,
                    });
                }
            }
        }
        if candidates.is_empty() {
            return;
        }
        // The tags rendering the candidates' components: their elements and what their props
        // run ([`TagProps`]), one walk of the module.
        let mut tags = Tags {
            cx,
            sites: candidates
                .iter()
                .map(|candidate| (candidate.tag.site, candidate.tag.holder_span))
                .collect(),
            holders: candidates
                .iter()
                .map(|candidate| candidate.tag.holder_span)
                .collect(),
            parameters: FxHashMap::default(),
            found: FxHashMap::default(),
        };
        tags.visit_program(&cx.module.program);
        let tags = tags.found;
        let writes = proven_run(cx, candidates, &tags);
        if writes.is_empty() {
            return;
        }
        let mut walk = Arguments {
            cx,
            writes: &writes,
            varying: Vec::new(),
        };
        walk.visit_program(&cx.module.program);
        // #276 (E7, E8): the write's argument reads the component's props, and a getter or a
        // spread the tag passes there may throw first: kept only where each one the read may
        // run is the premise's ([`TagProps`]).
        let mut varying: Vec<(Span, Span)> = walk
            .varying
            .into_iter()
            .filter(|(_, _, site, read)| {
                tags.get(site)
                    .is_some_and(|(_, props)| props.premise_only(read))
            })
            .map(|(created, holder, ..)| (created, holder))
            .collect();
        varying.sort_unstable_by_key(|(span, holder)| (span.start, span.end, holder.start));
        varying.dedup_by_key(|(span, _)| *span);
        for (created, holder) in varying {
            if gate {
                // The server renders the holder per request: proven by the project's graph
                // (from the SSR entry's per-request render, through rendered tags), not by
                // the server build loading the module (it may only read a constant there).
                let diagnostic = cx.diagnostic(created, MESSAGE, Vec::new());
                cx.report_where_rendered(holder, diagnostic);
            } else {
                cx.report(created, MESSAGE, Vec::new());
            }
        }
    }
}

/// A write [`proven_run`] keeps: the creation it writes, the exported function's span, the tag's.
#[derive(Clone, Copy)]
struct Write {
    created: Span,
    holder: Span,
    site: Span,
}

/// A write every other premise holds for: its call's node, the creation it writes, the tag
/// rendering its component, that component, and the setter's name at the call.
struct Candidate {
    call: NodeId,
    created: Span,
    tag: Tag,
    component: FnId,
    callee: Span,
}

/// The tag rendering a component on the server ([`rendered_on_server`]): the exported function
/// holding it, that function's node's span, and the tag's name.
#[derive(Clone, Copy)]
struct Tag {
    holder: FnId,
    holder_span: Span,
    site: Span,
}

/// The candidates whose write the server build is proven to reach once the component runs
/// (research F1), by their call's node, with the creation each writes and the exported
/// function rendering its component: everything the component's own code evaluates before the
/// setter's name completes normally, and the write is in no loop or `catch` clause of its own
/// (a throwing IIFE, a throwing helper, `null.x`, a read in its temporal dead zone before it:
/// silent). `executes`' chains and completion oracle (`solid_semantic::executes::Chains`,
/// `CheckCx::completes_oracle`), the component entered from its tag in the export and the
/// export from the module once its own code completes normally (as `executes`' entries: an
/// importer renders the export only then, its bindings initialized; a module that may throw at
/// load, after the signal too: silent), neither `async`, a generator nor in a derived class's
/// constructor.
///
/// #276: the export runs through the tag (`Chains::runs_to` at the tag's element: every step
/// of its own code before the element's end, a sibling component's tag and the values the tag
/// evaluates at once included). Not `CheckCx::executes` at the write, which also judges the
/// component's own props (`v={props.v}`, a getter the compiler defers) and the write's
/// argument (`props.v`, a member read): every write this rule reports reads a prop, so it
/// would prove none. The getters the read runs are judged after ([`TagProps`]); the holder's
/// own props read is the premise's (a component's props are the request's data), as it is for
/// the value written.
fn proven_run(
    cx: &CheckCx<'_, '_>,
    candidates: Vec<Candidate>,
    tags: &FxHashMap<Span, (Span, TagProps)>,
) -> FxHashMap<NodeId, Write> {
    let mut writes = FxHashMap::default();
    if candidates.is_empty() {
        return writes;
    }
    let Some(completion) = cx.completion() else {
        return writes;
    };
    let calls = cx.calls();
    cx.completes_oracle(Build::Server, |oracle, ask| {
        let mut chains = Chains::new(calls);
        // An importer renders the export only once the module's own code completed (a module
        // that may throw at load exports nothing anyone renders).
        chains.enter(FnId::MODULE, None, completion, oracle, ask);
        if chains.first(FnId::MODULE).is_some() {
            return;
        }
        let entry = |function: FnId| {
            let info = calls.get(function);
            !info.deferred && !info.derived
        };
        for candidate in candidates {
            solid_kernel::work::tick();
            let Tag {
                holder,
                holder_span,
                site,
            } = candidate.tag;
            if !entry(holder) || !entry(candidate.component) {
                continue;
            }
            // #276: the tag's element, whose values evaluated at once (a spread, a static or
            // marked value) are steps before its end.
            let Some(&(element, _)) = tags.get(&site) else {
                continue;
            };
            if !chains.reached(holder) {
                chains.enter(
                    holder,
                    Some((FnId::MODULE, u32::MAX)),
                    completion,
                    oracle,
                    ask,
                );
            }
            // One tag per component ([`rendered_on_server`]): entered by it, once.
            if !chains.reached(candidate.component) {
                chains.enter(
                    candidate.component,
                    Some((holder, site.start)),
                    completion,
                    oracle,
                    ask,
                );
            }
            if chains.runs_to(calls, completion, holder, element)
                && chains.runs_to(calls, completion, candidate.component, candidate.callee)
            {
                writes.insert(
                    candidate.call,
                    Write {
                        created: candidate.created,
                        holder: holder_span,
                        site,
                    },
                );
            }
        }
    });
    writes
}

/// The exported function (its node's span) rendering `function`, when `function` is a component
/// this module renders and that nothing else runs (its every
/// site a tag; `Runs::outside` is not asked: a component an exported one renders is run from
/// outside through it, which is how a server render reaches it), with a tag proven to run in
/// the server build where its holder runs, a holder that is an export (another module renders
/// it: the premise). One step only: a component between the export and the tag is not proven
/// to run (it may sit in a dead branch, a handler or a detached cycle), so is silent.
fn rendered_on_server(cx: &CheckCx<'_, '_>, function: FnId) -> Option<Tag> {
    let calls = cx.calls();
    let runs = calls.runs(function);
    if function == FnId::MODULE || runs.when != When::Scheduled(Scheduled::Render) {
        return None;
    }
    // The first such holder in the source: one question, decided whatever the sites' order.
    calls
        .sites(function)
        .iter()
        .filter(|site| {
            solid_kernel::work::tick();
            site.kind == SiteKind::Callback(Role::Render)
                && !site.props
                && site.from != FnId::MODULE
                && calls.runs(site.from).when == When::Unknown(Unrun::Escapes(Escape::Exported))
                && cx.reach(site.span).server == Run::Runs
        })
        .map(|site| Tag {
            holder: site.from,
            holder_span: calls.get(site.from).span,
            site: site.span,
        })
        .min_by_key(|tag| (tag.holder_span.start, tag.holder_span.end, tag.site.start))
}

/// Whether the value written can differ between requests: one the facts trace ([`written`]) to
/// a parameter or a member read (a component's props: the premise), never a constant, a call
/// (`a()`, a helper returning it: the current value), a function (an updater, which may return
/// the current value) or anything else the facts do not trace.
fn varies(cx: &CheckCx<'_, '_>, argument: &Expression<'_>) -> bool {
    matches!(
        written(cx, argument.without_parentheses()).source(),
        Some(Source::Parameter | Source::Member)
    )
}

/// The value `argument` writes: [`CheckCx::value`]'s, except for `props.key` read on a
/// component's props parameter itself whose every render site this module shows and passes
/// there one primitive the constants know, or nothing ([`CheckCx::parameter_member_value`],
/// research C1): that constant, as if written in place (`setA("seen")`). Asked only of a
/// member read, after the cheaper checks.
fn written(cx: &CheckCx<'_, '_>, argument: &Expression<'_>) -> Value {
    let value = cx.value(argument);
    if value.source() == Some(Source::Member)
        && let Expression::StaticMemberExpression(member) = argument
        && !member.optional
        && let Expression::Identifier(object) = member.object.without_parentheses()
        && let Some(symbol) = object
            .reference_id
            .get()
            .and_then(|reference| cx.facts.scoping.get_reference(reference).symbol_id())
        && let Some(constant) = cx.parameter_member_value(symbol, member.property.name.as_str())
    {
        return Value::Known(constant);
    }
    value
}

/// What a tag's props run when the component reads them (#276): Solid 2.0.4's builds pass a
/// dynamic attribute value (and dynamic children) as a getter, run by the component's read, and
/// a spread as a source the read looks the key up in. Each is the premise's only where it is a
/// read of the exported holder's own props parameter (`props`, `props.k`, `{...props}`: the
/// request's data, as the value written is); anything else (`null.x`, a call, a deeper read)
/// may throw at the read, before the write. Values the tag evaluates at once (a static or
/// marked one) are steps before the tag, judged by `executes` ([`proven_run`]).
#[derive(Default)]
struct TagProps {
    /// A spread that is not the holder's props: every key's read may run it.
    spread: bool,
    /// The keys whose getter is not the premise's (`children` for dynamic children).
    getters: FxHashSet<String>,
    /// A getter under a key not read as written (a namespaced name).
    other: bool,
    /// What the last attribute of each key passes, for a read past the prop (`props.k.m`).
    passed: FxHashMap<String, Passed>,
}

/// What an attribute passes, as far as a member read on it may throw (`props.k.m` on `null`,
/// `undefined` or an absent key throws before the write: #276).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Passed {
    /// Reads of the holder's own props only (the request's data, the premise's).
    Reads,
    /// Those and literals that are never `null` or `undefined` (a string, a number, a boolean,
    /// an object or an array literal): one member read on them returns.
    NotNullish,
    /// Anything else (`null`, `undefined`, a call...).
    Other,
}

impl TagProps {
    /// Whether `read` (its key, `None`: any key, and its depth) runs only the premise's code,
    /// and a read past the prop (`props.k.m`, depth 2 and more) is on a value that holds it:
    /// the premise's reads, or (one member read) a literal that is never nullish.
    fn premise_only(&self, read: &Read) -> bool {
        if self.spread || self.other {
            return false;
        }
        let getters = match &read.key {
            Some(key) => !self.getters.contains(key),
            None => self.getters.is_empty(),
        };
        let past = match read.key.as_ref().map(|key| self.passed.get(key)) {
            _ if read.depth < 2 => true,
            Some(Some(Passed::Reads)) => true,
            Some(Some(Passed::NotNullish)) => read.depth == 2,
            Some(Some(Passed::Other) | None) | None => false,
        };
        getters && past
    }
}

/// The read the write's argument makes on the props: its key and its depth.
struct Read {
    /// The key `argument` reads first on what it is rooted in (`x.k`, `x.k.m`: `k`), where that
    /// may be the component's props (a getter runs then); `None` where it may read another (an
    /// identifier, a computed key, a call), which is then judged as any key.
    key: Option<String>,
    /// The member reads from the root (`x.k.m`: 2), each of which throws on a nullish value.
    depth: usize,
}

fn read_key(argument: &Expression<'_>) -> Read {
    let mut node = argument.without_parentheses();
    let mut key = None;
    let mut depth = 0;
    loop {
        match node {
            Expression::StaticMemberExpression(member) => {
                key = Some(member.property.name.to_string());
                depth += 1;
                node = member.object.without_parentheses();
            }
            Expression::Identifier(_) => return Read { key, depth },
            _ => return Read { key: None, depth },
        }
    }
}

/// The creations among `writes` written with one argument that can differ between requests
/// ([`varies`]): one walk of the module.
struct Arguments<'c, 'w, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    writes: &'w FxHashMap<NodeId, Write>,
    /// The creation, the holder, the tag and the key the argument reads.
    varying: Vec<(Span, Span, Span, Read)>,
}

impl<'a> Visit<'a> for Arguments<'_, '_, '_, '_> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        solid_kernel::work::tick();
        if let Some(write) = self.writes.get(&call.node_id())
            && let [argument] = call.arguments.as_slice()
            && let Some(argument) = argument.as_expression()
            && varies(self.cx, argument)
        {
            self.varying
                .push((write.created, write.holder, write.site, read_key(argument)));
        }
        walk::walk_call_expression(self, call);
    }
}

/// The candidates' tags (by the name's span: `Calls::sites`), each with its element's span and
/// what its props run ([`TagProps`]), and their holders' props parameters: one walk.
struct Tags<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    /// Each candidate's tag, with its holder's span.
    sites: FxHashMap<Span, Span>,
    holders: FxHashSet<Span>,
    /// Each holder's props parameter: a plain identifier with no default, never written.
    parameters: FxHashMap<Span, SymbolId>,
    found: FxHashMap<Span, (Span, TagProps)>,
}

impl Tags<'_, '_, '_> {
    fn holder(&mut self, span: Span, params: &FormalParameters<'_>) {
        if !self.holders.contains(&span) {
            return;
        }
        let Some(parameter) = params.items.first() else {
            return;
        };
        let BindingPattern::BindingIdentifier(binding) = &parameter.pattern else {
            return;
        };
        let Some(symbol) = binding.symbol_id.get() else {
            return;
        };
        let written = self
            .cx
            .facts
            .scoping
            .get_resolved_references(symbol)
            .any(|reference| reference.is_write());
        if parameter.initializer.is_none() && !written {
            self.parameters.insert(span, symbol);
        }
    }

    /// Whether evaluating `expression` runs only the premise's code: a read of the holder's
    /// props parameter `props` (`props`, `props.k`, no `?.`: the request's data), a literal,
    /// and `?:`, `&&`, `||`, `??`, an array or an object literal (plain keys, no spread, no
    /// accessor) of those, none of which runs code of its own.
    fn premise(&self, props: Option<SymbolId>, expression: &Expression<'_>) -> bool {
        solid_kernel::work::tick();
        let symbol = |expression: &Expression<'_>| match expression.without_parentheses() {
            Expression::Identifier(identifier) => identifier
                .reference_id
                .get()
                .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id()),
            _ => None,
        };
        match expression.without_parentheses() {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => true,
            Expression::TemplateLiteral(template) => template.expressions.is_empty(),
            Expression::Identifier(_) => props.is_some() && symbol(expression) == props,
            Expression::StaticMemberExpression(member) => {
                !member.optional && props.is_some() && symbol(&member.object) == props
            }
            Expression::ConditionalExpression(conditional) => {
                self.premise(props, &conditional.test)
                    && self.premise(props, &conditional.consequent)
                    && self.premise(props, &conditional.alternate)
            }
            Expression::LogicalExpression(logical) => {
                self.premise(props, &logical.left) && self.premise(props, &logical.right)
            }
            Expression::ArrayExpression(array) => array.elements.iter().all(|element| {
                element
                    .as_expression()
                    .is_some_and(|element| self.premise(props, element))
            }),
            Expression::ObjectExpression(object) => object.properties.iter().all(|property| {
                matches!(
                    property,
                    ObjectPropertyKind::ObjectProperty(property)
                        if property.key.as_expression().is_none()
                            && self.premise(props, &property.value)
                )
            }),
            _ => false,
        }
    }

    /// What `expression`, passed as an attribute, may hold ([`Passed`]): through `?:` (its
    /// branches), `&&`, `||` and `??` (each side).
    fn passed(&self, props: Option<SymbolId>, expression: &Expression<'_>) -> Passed {
        solid_kernel::work::tick();
        match expression.without_parentheses() {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::ObjectExpression(_)
            | Expression::ArrayExpression(_) => Passed::NotNullish,
            expression @ (Expression::Identifier(_) | Expression::StaticMemberExpression(_)) => {
                if self.premise(props, expression) {
                    Passed::Reads
                } else {
                    Passed::Other
                }
            }
            Expression::ConditionalExpression(conditional) => self
                .passed(props, &conditional.consequent)
                .max(self.passed(props, &conditional.alternate)),
            Expression::LogicalExpression(logical) => self
                .passed(props, &logical.left)
                .max(self.passed(props, &logical.right)),
            _ => Passed::Other,
        }
    }

    fn tag(&mut self, element: &JSXElement<'_>) {
        let name = element.opening_element.name.span();
        let Some(&holder) = self.sites.get(&name) else {
            return;
        };
        let props = self.parameters.get(&holder).copied();
        let completion = self.cx.completion();
        let getter = |span: Span| completion.is_none_or(|completion| completion.getter(span));
        let mut found = TagProps::default();
        for attribute in &element.opening_element.attributes {
            solid_kernel::work::tick();
            match attribute {
                JSXAttributeItem::SpreadAttribute(spread) => {
                    if !matches!(
                        spread.argument.without_parentheses(),
                        Expression::Identifier(_)
                    ) || !self.premise(props, &spread.argument)
                    {
                        found.spread = true;
                    }
                }
                JSXAttributeItem::Attribute(attribute) => {
                    if let JSXAttributeName::Identifier(name) = &attribute.name {
                        let passed = match &attribute.value {
                            None | Some(JSXAttributeValue::StringLiteral(_)) => Passed::NotNullish,
                            Some(JSXAttributeValue::ExpressionContainer(container)) => {
                                match &container.expression {
                                    JSXExpression::EmptyExpression(_) => Passed::Other,
                                    expression => self.passed(props, expression.to_expression()),
                                }
                            }
                            Some(_) => Passed::Other,
                        };
                        found.passed.insert(name.name.to_string(), passed);
                    }
                    let safe = match &attribute.value {
                        None | Some(JSXAttributeValue::StringLiteral(_)) => true,
                        Some(JSXAttributeValue::ExpressionContainer(container)) => {
                            match &container.expression {
                                JSXExpression::EmptyExpression(_) => true,
                                expression => {
                                    let expression = expression.to_expression();
                                    !getter(expression.span()) || self.premise(props, expression)
                                }
                            }
                        }
                        Some(_) => false,
                    };
                    if safe {
                        continue;
                    }
                    match &attribute.name {
                        JSXAttributeName::Identifier(name) => {
                            found.getters.insert(name.name.to_string());
                        }
                        JSXAttributeName::NamespacedName(_) => found.other = true,
                    }
                }
            }
        }
        // Dynamic children are the `children` getter; text and static children are values.
        let children = element.children.iter().any(|child| match child {
            JSXChild::Text(_) => false,
            JSXChild::ExpressionContainer(container) => match &container.expression {
                JSXExpression::EmptyExpression(_) => false,
                expression => {
                    let expression = expression.to_expression();
                    getter(expression.span()) && !self.premise(props, expression)
                }
            },
            other => getter(other.span()),
        });
        if children {
            found.getters.insert("children".to_owned());
        }
        // JSX children replace a `children` attribute: not followed past the prop.
        if !element.children.is_empty() {
            found.passed.insert("children".to_owned(), Passed::Other);
        }
        self.found.insert(name, (element.span, found));
    }
}

impl<'a> Visit<'a> for Tags<'_, '_, '_> {
    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.holder(function.span, &function.params);
        walk::walk_function(self, function, flags);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.holder(arrow.span, &arrow.params);
        walk::walk_arrow_function_expression(self, arrow);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.tag(element);
        walk::walk_jsx_element(self, element);
    }
}

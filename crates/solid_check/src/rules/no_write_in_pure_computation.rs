//! `solid/no-write-in-pure-computation`: a signal's or a store's setter called directly in a
//! pure owned scope: `createMemo`'s or `createDeferred`'s compute function, the compute half of `createEffect` or
//! `createRenderEffect`, or a component's setup (eslint-plugin-solid's rule of the same name).
//! Solid 2.0.4's development build throws there (`REACTIVE_WRITE_IN_OWNED_SCOPE`: `setSignal`
//! and `storeSetter` reject a write while an owner that allows children runs, outside a ref
//! callback or a disposal): a pure scope that writes what it, or what reads it, depends on is an
//! update cycle.
//!
//! Decided only from the call-graph facts' confident core (`solid_semantic::calls`,
//! `CheckCx::calls`); anything they leave unknown is silent.
//!
//! - **The scope is proven.** A function literal given in place to a proven `createMemo` or
//!   `createDeferred` (its compute function, [`Role::Compute`]: Solid 2.0.4's `createDeferred`
//!   is a memo whose compute calls the function at once, the server's is `createMemo`), or to a proven `createEffect` or `createRenderEffect`
//!   whose effect half is a function literal too (both written in place: the one-argument
//!   `createEffect` throws before computing, and Solid 1's `createEffect(fn, initialValue)` is
//!   TypeScript's error); or a component: a function rendered by a tag naming its own binding
//!   ([`Rendered::Written`]), that does not escape and that no site runs but those tags. In
//!   development every tag's `createComponent` runs the setup under a new root, whatever runs
//!   the tag. Not `createProjection` or a derived signal or store (no verified
//!   role), not a passed, stored or directly called component. Ruling RC (rendered context,
//!   [`Premise::RenderedContext`], read by this rule alone): an exported component F1 enters
//!   as one (`Chains::enter_exported`: component-shaped, a plain binding never written, the
//!   module loaded) declaring at most one parameter and no rest (`createComponent` passes
//!   props alone) that escapes by its exports alone and that no site of the module runs
//!   but tags (each in code nothing outside runs, below), and a compute function its own
//!   setup creates in place: an importer's `createComponent` sets it up, under a fresh root
//!   that allows children, outside a disposal and a ref callback. Nothing deeper (a local
//!   component it renders, a helper it calls). Residual: an importer calling it as a plain
//!   function with no owner, or rendering it while a cleanup runs, gets no error.
//! - **The scope is created only by this module's own code** (merge gate B1). Solid 2.0.4's
//!   guard stands down while an owner is disposed (`disposalDepth > 0`: `onCleanup` callbacks
//!   and effect-returned cleanups), so a scope created there writes freely. Every site that
//!   creates the scope (the call its compute function is given to, the tags that render it) and
//!   every function enclosing it is out of reach of every function that escapes (another
//!   module, or a cleanup: `onCleanup`'s argument is passed, an effect's cleanup returned),
//!   through any site of the module; and no site is written in the props or children of a
//!   component other than Solid's own that read every prop in their own memo (the prop table
//!   `solid_semantic::calls::SolidComponent::reads`: `Show`, `Switch`, and the `Match` elements
//!   written directly among a `Switch`'s children, not in `{…}`; `For` reads its props lazily,
//!   merge gate B5), and those only directly among a native
//!   element's JSX children (each is a memo a foreign cleanup could pull otherwise; a
//!   fragment's `{…}` outside a native element too: merge gate B7) (merge gate B4:
//!   `Site::props`; the compiler makes them getters, which the component may read in its own
//!   cleanup; a native element's children are created in place). Nothing in a module that
//!   references Solid's `onCleanup` (or `cleanup`) at all: by import, alias or namespace
//!   member, or a Solid namespace used any other way.
//! - **The setter is proven.** The second element of the standard `const [x, setX] = …` tuple
//!   ([`PrimitiveCall::setter`]) of a proven `createStore` (`storeSetter` always guards; no
//!   option turns it off), or of a proven `createSignal` over a value that is provably not a
//!   function (a derived signal's setter is another function) with no options or an object
//!   literal of plain, statically named properties that does not set `ownedWrite` (an
//!   `ownedWrite: false` literal aside), in place or held by a `const` (not exported) the
//!   module reads only there. Called directly by that name: no alias, member,
//!   parameter or import. Not `createOptimistic`'s or `createOptimisticStore`'s (not verified).
//! - **The write is reached in the scope** ([`Reach::Yes`]): the call is written in the scope's
//!   own body, which runs whenever execution reaches the call (`Calls::region`; an `async`
//!   function, a generator or a function in a derived class's constructor is never `Yes`). An
//!   `async` compute function (not a generator) Solid alone runs is the exception for its own
//!   code up to its first `await` (review 3 of lane B, F3: it runs at once where Solid calls
//!   it, and `completes` never passes an `await`): a write ending before it is reported. Not
//!   in a function it holds (an IIFE, `untrack`, a helper: never `Yes`; `runWithOwner(null, fn)`
//!   is `Yes` but runs with no owner, where a write is allowed), but a setter called directly
//!   in a synchronous `runWithOwner(getOwner(), fn)` callback the compute function writes in
//!   its own synchronous code is (F3: `getOwner()` returns the compute running, never
//!   disposed, so `runWithOwner` runs `fn` at once under it and the guard throws; executes is
//!   asked at the `runWithOwner` call, the chains prove the callback's own code to the write).
//!   Not inside JSX the scope
//!   holds (the compiler defers it: a component's prop is a getter the child may read in a
//!   handler), and not in a component's parameter list (merge gate B3: `createComponent` always
//!   passes props, so a default never runs; a compute function's does, `prev` starting
//!   `undefined`).
//! - **The build is the client's** (#105). Solid 2.0.4 throws only in its development build
//!   in the browser: the server build (`server.js`, `server.dev.js`) and production run the
//!   write (`solid_equiv`'s `pure_writes_reach`). So the host must prove the client build loads
//!   the module (`CheckCx::loads`: a DOM compile's own build, a project with no server render
//!   on a browser platform, or, where a project's build is unknown for want of its module
//!   graph, a report gated on that graph proving it, `Ask::Loaded`); an SSR compile, a project
//!   on Node, a test runner's module (Vitest's `environment: "node"` loads the server
//!   entries), a universal renderer, conditions that pick different entries and a host that
//!   does not say are silent.
//! - **The write runs in the client build** (the mode facts, `CheckCx::reach`, with C3's reach
//!   through the call graph): `Run::Runs` there, every condition between the scope's body and
//!   the write folding in its favour (`isServer` from `@solidjs/web`, by name, through its
//!   namespace or a re-export the host proves; `window`/`document`; `import.meta.env.SSR` where
//!   the host attests Vite, `DEV`/`PROD` where it also knows `dev`; constants; abrupt
//!   completions). Anything else is silent: `Never` (under a server guard, after the
//!   client's `return`), and every `Unknown`, runtime data among them (a flag imported from
//!   another module may be the build's own: `if (isServerSide) set(…)`), an environment test
//!   the host does not attest, a fold through a built-in a program may replace, a parameter
//!   default. With `dev: false` attested, Vite's `DEV`/`PROD` fold for the production build,
//!   which never throws: nothing is reported in a module that reads `import.meta` then.
//! - **The scope is created in the client build** (`Prefix::client_runs`): some chain of sites
//!   runs it from the module's own code, each site `Run::Runs` in the client build in the
//!   function holding it (`Calls::sites_from`, once per module), a callback only where a proven
//!   primitive runs it when called with no options (`starts`: a compute function of
//!   `createMemo(fn)`, `createDeferred(fn)`, `createEffect(fn, fn)`, `createRenderEffect(fn, fn)`, `createRoot(fn)`'s,
//!   a certain `runWithOwner`'s; not an effect's second half). A scope created only under a server guard, by a helper only the
//!   server calls, or under a condition the facts do not decide (a `Show`'s children, a
//!   conditional on data, `import.meta.env.SSR` unattested) is silent.
//! - **Nothing before it may complete abruptly there** (#105 review: `Run::Runs` claims
//!   nothing of a call before the node). On that chain, nothing in a function's own code before
//!   the next site, nor in the scope before the write, is anything but what [`Prefix`] proves
//!   completes normally in the client build; neither is in a loop or a `catch` clause. A
//!   server-only assertion (`assertServer()`, `invariant(isServer, …)`), a helper that throws,
//!   a getter, a conversion, a global the browser lacks, a loop, a `return` the facts do not
//!   decide, a binding read in its temporal dead zone, a component element (its setup may
//!   throw) or an earlier write (it throws first: the later one is reported once it is fixed)
//!   hides it. One step more than F1's list, the rule's own (`literal_reads`): in a compute
//!   function written directly in the module's own code, the write's one argument may read a
//!   plain signal created over a primitive literal (not a `BigInt`) and convert it with a
//!   literal or another such read (`setCount(count() + 1)`, eslint-plugin-solid's invalid #1):
//!   on the module body's chain no setter has run before the scope's first run, so the signal
//!   holds its literal, and two such primitives convert without running code. The executes
//!   filter then asks at the callee; the callee and the getters are tuples declared before the
//!   scope (no temporal dead zone). Not where the module may install a read hook. Every other
//!   use of the signal's setter is guarded (it throws before writing), never run by the client
//!   (proven unreachable there, across compilation and invocation; the server is not asked), or
//!   reached only past the scope's first run (review 3 of lane B, F4): in the module's own code
//!   after the call creating the scope, or in a `const`-bound function only an importer runs
//!   (after the module's evaluation, cycle or not; a hoisted `export function` may be called
//!   first by a cycle's module).
//! - **No module of the program installs a hook that breaks the write premise** (review 3 of
//!   lane B, B1; the owner's ruling of 2026-12-10): the host refutes the premise where a module
//!   of the program statically reaches one of Solid's hook exports (`enableExternalSource`
//!   may never call a compute function, a first write included; `setWriteHook` runs before the
//!   guard; `runRefCallback` lifts it: `RenderConfig::uninstrumented`,
//!   `solid_project::instrumentation`), and nothing is reported then. Anything else holds the
//!   premise: an ordinary project and its packages install no hook they do not import by name,
//!   and what the host could not read (no `node_modules`, no page) is no evidence of one. Code
//!   that is not ordinary JavaScript (a polluted prototype: an inherited `then` getter or
//!   `ownedWrite`; a replaced built-in; code built from strings; edits of Solid's internals) is
//!   not modelled: a report only such code would make wrong is not a false positive.
//! - **Not server-only code** (`"use server"`, `CheckCx::report`). No text of the module is
//!   read: a mention of `isServer` or `import.meta.env.SSR` silences nothing by itself.
//!
//! **Cost.** A light walk first (a necessary condition: a call by name, directly in a function
//! given in place to an import of `createMemo`, `createDeferred`, `createEffect` or `createRenderEffect` or bound
//! to a capitalized name, of a name some `[…, set] = …` pattern binds); the call-graph facts are
//! built only in a module where it finds one, and only in a module importing `createSignal` or
//! `createStore` (or a Solid module as a namespace). The walk tracks the JSX depth of each
//! function it is in, so a write inside JSX is never recorded (merge gate B2: a scan of every
//! JSX element per write was quadratic); the reach from escaping functions is one pass over the
//! sites, and whether a scope is created only here is decided once per scope. The build is
//! asked first (a field of the host), the mode facts last, of a write every other premise holds
//! for, and the client's chains once per module ([`Prefix`]: a second walk recording each
//! function's own items, then one pass over the sites, each function's items scanned once in
//! the order they end, a binary search into the mode facts per item; a called function's
//! proof memoized; a temporal dead zone answered along the chain, at most 64 steps).
//!
//! Report only: where the write belongs (the initial value, a derivation, the effect half, a
//! handler) is the author's choice.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::node::NodeId;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::calls::{
    Calls, Escape, FnId, FunctionKind, PrimitiveCall, Reach, Rendered, Role, Site, SiteKind,
    SolidPrimitive,
};
use solid_semantic::components::ComponentShapes;
use solid_semantic::effects::Completion;
use solid_semantic::executes::{Chains, Entries, Entry, Premise, computes_at_creation};

use solid_semantic::host::Build;
use solid_semantic::instrumentation::Premise as InstrumentedPremise;
use solid_semantic::modes::Run;

use crate::{Check, CheckCx, Loads, Needs};

pub struct NoWriteInPureComputation;

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoWriteInPureComputation, crate::Presets::v2(2, 2));

impl Check for NoWriteInPureComputation {
    fn rule(&self) -> &'static str {
        "solid/no-write-in-pure-computation"
    }

    fn description(&self) -> &'static str {
        "a signal or store written in `createMemo` or `createDeferred`, the compute half of `createEffect`/`createRenderEffect`, or a component's setup: pure owned scopes, where Solid 2's development build throws in the browser (only where the mode facts prove the client build runs the write)"
    }

    fn needs(&self) -> Needs {
        // Silent unless the write is proven to run in the client build (research F1).
        Needs::JSX | Needs::executes(Build::Client)
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        if !imports_a_setter(cx) {
            return;
        }
        // The build judged (#105): the client build's, whose development build throws. A
        // module the host does not prove that build loads (an SSR compile, a project on Node,
        // a test runner's module: Vitest's `environment: "node"` loads Solid's server
        // entries; a command line that does not say) is silent; a project's module graph may
        // prove it per module ([`Loads::Asked`]).
        let loads = cx.loads(Build::Client);
        if loads == Loads::Unproven {
            return;
        }
        // Review 3 of lane B, B1: a module of the program may install a hook that changes
        // every premise below (an external source whose `track` never calls the compute
        // function, a first write included; a write hook; `runRefCallback`). The host refutes
        // the premise where one is reached (`RenderConfig::uninstrumented`; the ruling of
        // 2026-12-10: nothing else is evidence of one). Review 10 of lane B, B5: only a hook
        // certainly installed withdraws `main`'s report; one that may be reached is unknown.
        //
        // Review 12 of lane B, R12-1: the one installation shape is a compute bridge
        // (`enableExternalSource`), which wraps computations alone (`setupComputedNode` →
        // `wireExternalSource`): a component's body (`createComponent` runs it untracked, in no
        // computation; solid-refresh's memo around it is a default, not attested:
        // `solid({ refresh: false })`) and a root's callback still run as written. It withdraws
        // only the reports of a compute's own code (below, `bridged`).
        let bridged = cx.installs_instrumentation(InstrumentedPremise::Write);
        // A light walk first: the call-graph facts are built only where a tuple's setter is
        // called directly in a function that may be a scope (a necessary condition of a report).
        let mut walk = Walk {
            cx,
            scopes: FxHashSet::default(),
            frames: Vec::new(),
            tuples: FxHashSet::default(),
            plain_options: FxHashSet::default(),
            const_options: FxHashSet::default(),
            constant: false,
            exporting: 0,
            literal_firsts: FxHashSet::default(),
            signal_setters: FxHashMap::default(),
            declared: FxHashMap::default(),
            writes: Vec::new(),
            owners: FxHashMap::default(),
            owner_writes: Vec::new(),
            first_awaits: FxHashMap::default(),
            members: FxHashSet::default(),
            cleanup: false,
            meta: false,
            many: FxHashSet::default(),
        };
        walk.visit_program(&cx.module.program);
        // Whether the module may install Solid's read hook (`setReadWatch`), whose code runs at
        // every read ([`literal_reads`]): as the templates' fact (M6 P1) judges it, the
        // import's decoded name and a facade's re-export too (`CheckCx::reaches_solid`).
        let hooked = {
            let text = cx.source();
            text.contains("setReadWatch")
                || text.contains("import(")
                || cx.imports().imports_solid(&["*"])
                || cx
                    .facts
                    .scoping
                    .root_unresolved_references()
                    .contains_key("require")
                // Review B3: under another name (a facade's re-export, an escaped import name).
                || cx.reaches_solid(&["setReadWatch"])
                // Re-review of lane B: a read hook another module installs first (a
                // dependency, a module of an import cycle) runs at every read too.
                || !cx.uninstrumented(InstrumentedPremise::Read)
                || cx.reaches_instrumentation(InstrumentedPremise::Read)
        };
        let Walk {
            tuples,
            plain_options,
            mut literal_firsts,
            signal_setters,
            declared,
            mut writes,
            owners: _,
            owner_writes,
            first_awaits,
            cleanup,
            meta,
            many,
            ..
        } = walk;
        // Merge gate B1: a cleanup registered here may create any scope of the module while
        // its owner is disposed, where Solid's guard stands down.
        if cleanup {
            return;
        }
        writes.retain(|write| tuples.contains(&write.setter));
        // A setter called in a `runWithOwner(getOwner(), …)` callback is reported too (review 3
        // of lane B, F3).
        if writes.is_empty()
            && !owner_writes
                .iter()
                .any(|write| write.owner == Owner::Current && tuples.contains(&write.setter))
        {
            return;
        }
        // Re-review of lane B: a hook the module's own code may install changes what every
        // premise here reads (an external source's `track` may never call a compute function,
        // `runRefCallback` lifts the guard, a write hook runs before it). Review 10 of lane B,
        // B5: where one may be reached but none is installed, the premise is unknown: `main`'s
        // reports stay, and no new one is made (`strict` below).
        let premise_unknown = !cx.uninstrumented(InstrumentedPremise::Write)
            || cx.reaches_instrumentation(InstrumentedPremise::Write);
        let calls = cx.calls();
        if calls.opaque() {
            return;
        }
        let mut setters: FxHashMap<SymbolId, SolidPrimitive> = FxHashMap::default();
        for (node, call) in calls.primitive_calls() {
            let Some(setter) = call.setter.filter(|_| call.proven) else {
                continue;
            };
            let proven = match call.primitive {
                SolidPrimitive::CreateStore => true,
                SolidPrimitive::CreateSignal => {
                    call.value_first
                        && !call.spread
                        && match call.arity {
                            Some(0 | 1) => true,
                            Some(2) => plain_options.contains(&node),
                            _ => false,
                        }
                }
                _ => false,
            };
            if proven {
                setters.insert(setter, call.primitive);
            }
        }
        if setters.is_empty() {
            return;
        }
        // The component shapes, asked only of an exported function (ruling RC).
        let shapes = std::cell::OnceCell::new();
        let component = |node| {
            shapes
                .get_or_init(|| ComponentShapes::find_used(&cx.module.program, calls))
                .contains(node)
        };
        let contexts = contexts(calls, &component, &many);
        if contexts.is_empty() {
            return;
        }
        // Where each of `literal_firsts` has a live setter use in the module's own code, the
        // first one's start (review 3 of lane B, F4).
        let mut late_uses: FxHashMap<SymbolId, u32> = FxHashMap::default();
        // Review B3: a getter holds its literal at the write only where nothing else may write
        // it first: every use of its setter is a direct call in a synchronous compute function
        // (the development build throws there before writing: no `ownedWrite`, which
        // `setters` rules out), never an effect's apply half `flush()` may run, a
        // `runWithOwner(null, …)` callback, a handler.
        {
            // Each guarded call's callee: a reference of its setter that writes nothing first.
            let mut guarded: FxHashSet<oxc_span::Span> = FxHashSet::default();
            for write in &writes {
                if write.synchronous
                    && matches!(
                        contexts.get(&calls.enclosing(write.span.start)),
                        Some(Scope::Compute(_))
                    )
                {
                    guarded.insert(write.callee);
                }
            }
            // A setter called directly in a `runWithOwner` callback ([`owner_write`]).
            let mut closed = None;
            for write in &owner_writes {
                if owner_write(cx, calls, &contexts, write, &mut closed) {
                    guarded.insert(write.callee);
                }
            }
            // Every other reference of the setter must be code that never runs in any build
            // (`CheckCx::dead_in_every_build`: a component no code renders, a function never
            // called and never escaping): its write never happens (`solid_equiv`'s
            // `pure_writes` m1, whose header's `Bye` writes the signal but is never rendered).
            let mut references = SetterReferences {
                setters: &setters,
                scoping: &cx.facts.scoping,
                spans: FxHashMap::default(),
            };
            references.visit_program(&cx.module.program);
            let spans = references.spans;
            let scoping = &cx.facts.scoping;
            literal_firsts.retain(|getter| {
                signal_setters.get(getter).is_some_and(|setter| {
                    setter.is_none_or(|setter| {
                        let found = spans.get(&setter).map_or(&[][..], Vec::as_slice);
                        let mut late = u32::MAX;
                        let kept = setters.contains_key(&setter)
                            // Every reference is one the walk saw (none in a TypeScript type or
                            // an export specifier left uncounted).
                            && found.len() == scoping.get_resolved_reference_ids(setter).len()
                            && found.iter().all(|span| {
                                if guarded.contains(span)
                                    || cx.dead_in_every_build(*span, Build::Client)
                                {
                                    return true;
                                }
                                // Review 3 of lane B, F4: a live use in the module's own code
                                // runs where the module body reaches it, never before a scope
                                // its body created earlier first ran ([`literal_reads`]); one
                                // only an importer runs, after the module's evaluation.
                                let function = calls.enclosing(span.start);
                                if function == FnId::MODULE {
                                    late = late.min(span.start);
                                    true
                                } else {
                                    importer_only(calls, function)
                                }
                            });
                        if kept && late != u32::MAX {
                            late_uses.insert(*getter, late);
                        }
                        kept
                    })
                })
            });
        }
        let region = calls.region(contexts.keys().copied());
        let mut created: FxHashMap<FnId, bool> = FxHashMap::default();
        // The ways the client build runs the module's functions to their writes, built on the
        // first write every other premise holds for.
        let mut client: Option<Option<Prefix<'_>>> = None;
        // The `runWithOwner(getOwner(), …)` callbacks that run at once under a compute's owner
        // ([`owner_write`]), which the chains follow (review 3 of lane B, F3).
        let owned: FxHashSet<FnId> = owner_writes
            .iter()
            .filter(|write| {
                write.owner == Owner::Current && owner_write(cx, calls, &contexts, write, &mut None)
            })
            .filter_map(|write| calls.function(write.callback))
            .collect();
        let mut reports = Vec::new();
        for write in writes {
            solid_kernel::work::tick();
            let Some(&primitive) = setters.get(&write.setter) else {
                continue;
            };
            let function = calls.enclosing(write.span.start);
            let Some(&scope) = contexts.get(&function) else {
                continue;
            };
            // Review 3 of lane B, F3: an `async` compute function's own code up to its first
            // suspension runs where Solid calls it, at once (twin `createMemo(async () => {
            // set(1); await 0; return 2; })`: the development build throws before suspending).
            let prefix = write.asynchronous.is_some_and(|node| {
                first_awaits
                    .get(&node)
                    .is_some_and(|&first| write.span.end <= first)
            });
            if region.get(function) != Reach::Yes
                && !(prefix && async_compute(calls, &contexts, function))
            {
                continue;
            }
            // Merge gate B3: `createComponent` always passes props, so a component's
            // parameter default never runs (a compute function's does: `prev` starts
            // `undefined`).
            if write.parameter && matches!(scope, Scope::Component(_)) {
                continue;
            }
            // Once per scope: a component's tags and writes may both be many. A local component
            // a root's callback renders (`render(() => <C />, el)`: the callback escapes to
            // `render`) is not created here alone; it is reported where the host proves every
            // invocation of it owned (lane B item 2, below).
            let normally = *created.entry(function).or_insert_with(|| {
                created_here(calls, function, rendered_by(calls, &contexts, function))
            });
            if !normally && root_holder(calls, &contexts, function).is_none() {
                continue;
            }
            // The build (#105): the write runs in the client build, whose development build
            // is the one that throws, wherever its scope's body runs (`Run::Runs`), and the
            // scope is created on a way the client build runs (`client_runs`). Asked last, of
            // a write every other premise holds for: a module with nothing to report never
            // builds the mode facts.
            if cx.reach(write.span).client != Run::Runs {
                continue;
            }
            // Vite's `DEV`/`PROD` folded for a production build (`dev: false`): the mode facts
            // answer for the build that does not throw, and the development build reads the
            // other way.
            if meta && cx.meta_env().dev == Some(false) {
                continue;
            }
            // The scope is created on a way the client build runs, and nothing before the write
            // may complete abruptly there (#105 review: `Run::Runs` claims nothing of a call).
            let client =
                client.get_or_insert_with(|| Prefix::new(cx, calls, &contexts, owned.clone()));
            let Some(client) = client.as_mut() else {
                continue;
            };
            // Lane B item 2: a local component (or a compute its setup creates in place) whose
            // chain starts at a root's callback (`Entry::Root`: `render`, `createRoot`), reported only where the host proves every invocation of the
            // component in the program an owned `createComponent` reached from a root
            // (`Ask::Owned`, builds/owned.rs): no cleanup, no ref callback, no plain call.
            let root = if normally {
                None
            } else {
                let Some(holder) = root_holder(calls, &contexts, function) else {
                    continue;
                };
                if !client.root_entered(holder, function, write.span, &component) {
                    continue;
                }
                let span = calls.get(holder).span;
                Some(Span::new(span.start, span.end))
            };
            // The write's own arguments proven here where F1's list does not
            // ([`literal_reads`]): the executes filter then asks at the callee, what runs
            // before them.
            let at = if client.runs_to(function, write.span, &component) {
                None
            } else if literal_reads(
                calls,
                &contexts,
                &literal_firsts,
                &late_uses,
                &declared,
                hooked,
                function,
                &write,
            ) && client.runs_to(function, write.callee, &component)
            {
                Some(Span::new(write.callee.start, write.callee.end))
            } else {
                continue;
            };
            // Review 9 of lane B: what `main` reports is a write in a named exported
            // component's own setup, or in a `createMemo` or effect compute it creates in
            // place, reached as written (ruling RC); every other report (a root's local
            // component, an anonymous default export, a `createDeferred` compute, an async
            // compute's prefix, a write proven past F1's list) is new, and needs the host's
            // proof that the component is owned ([`CheckCx::report_where_owned`]'s `strict`).
            let holder = match scope {
                Scope::Component(_) => Some(function),
                _ => rendered_by(calls, &contexts, function),
            };
            // Review 11 of lane B, B8: what `main` never reports, whatever the holder (a
            // module-level async compute's prefix included).
            //
            // Review 12 of lane B: a `createRoot` callback's write is never `main`'s (it has no
            // such scope), so it is new too: under an unknown premise (a hook reached, or a
            // bridge installed, which runs root callbacks as written but leaves the premise
            // unknown) it is not added.
            let added = root.is_some()
                || at.is_some()
                || matches!(scope, Scope::Root)
                || write.asynchronous.is_some()
                || matches!(scope, Scope::Compute(SolidPrimitive::CreateDeferred))
                || holder.is_some_and(|holder| calls.anonymous_default() == Some(holder));
            let strict = added || holder.is_none();
            if bridged && matches!(scope, Scope::Compute(_)) {
                continue;
            }
            reports.push((
                write.span,
                at,
                message(cx, write.setter, primitive, scope),
                root.or_else(|| rendered_holder(calls, &contexts, function)),
                strict,
                added,
            ));
        }
        // Review 3 of lane B, F3: a setter called directly in a `runWithOwner(getOwner(), …)`
        // callback written in a synchronous compute function's own code runs under that
        // compute's owner ([`owner_write`]'s [`Owner::Current`]): the development build throws
        // as for a direct call (twin `createMemo(() => runWithOwner(getOwner(), () =>
        // set(1)))`). Every premise of a direct write, asked of the callback's own code and of
        // the compute that creates it.
        for write in &owner_writes {
            solid_kernel::work::tick();
            if write.owner != Owner::Current {
                continue;
            }
            let Some(&primitive) = setters.get(&write.setter) else {
                continue;
            };
            let mut unused = None;
            if !owner_write(cx, calls, &contexts, write, &mut unused) {
                continue;
            }
            let (Some(callback), Some(call)) =
                (calls.function(write.callback), calls.primitive(write.call))
            else {
                continue;
            };
            let compute = call.from;
            let Some(&scope) = contexts.get(&compute) else {
                continue;
            };
            // Review 12 of lane B, R12-1: the callback runs inside the compute, which a bridge
            // never calls.
            if bridged && matches!(scope, Scope::Compute(_)) {
                continue;
            }
            if region.get(compute) != Reach::Yes {
                continue;
            }
            if !*created.entry(compute).or_insert_with(|| {
                created_here(calls, compute, rendered_by(calls, &contexts, compute))
            }) {
                continue;
            }
            if cx.reach(write.span).client != Run::Runs
                || (meta && cx.meta_env().dev == Some(false))
            {
                continue;
            }
            let client =
                client.get_or_insert_with(|| Prefix::new(cx, calls, &contexts, owned.clone()));
            let Some(client) = client.as_mut() else {
                continue;
            };
            // The executes filter is asked at the `runWithOwner` call in the compute (it does not
            // follow the callback); the chains above prove the callback's own code to the write.
            if client.runs_to(callback, write.span, &component) {
                reports.push((
                    write.span,
                    Some(call.span),
                    message(cx, write.setter, primitive, scope),
                    rendered_holder(calls, &contexts, compute),
                    true,
                    true,
                ));
            }
        }
        // Lane B item 2: the shared filter enters the roots' callbacks too (`Entries::roots`),
        // where the host proves Solid's identity, as the chains above did.
        if !reports.is_empty() && cx.solid_host().unproven.is_none() {
            cx.opt_in(Entries {
                roots: true,
                ..Entries::default()
            });
        }
        for (span, at, message, holder, strict, added) in reports {
            // Review 10 of lane B, B5: under an unknown premise only `main`'s reports. Review 11,
            // B8: whatever the holder (a module-level async compute's prefix is new too); a
            // program the host refuses (a Babel configuration) leaves the premise unknown.
            if premise_unknown && added {
                continue;
            }
            let span = Span::new(span.start, span.end);
            // Ruling RC's entry: `main`'s reports unless the host refutes every invocation of
            // the exported component (review 3 of lane B, B6), a new one only where it proves
            // every invocation owned (review 9 of lane B).
            if let Some(holder) = holder {
                let diagnostic = cx.diagnostic(span, message, Vec::new());
                let loaded = (loads == Loads::Asked).then_some(Build::Client);
                cx.report_where_owned(holder, diagnostic, loaded, at, strict);
            } else if loads == Loads::Asked {
                let diagnostic = cx.diagnostic(span, message, Vec::new());
                cx.report_where_loaded_at(Build::Client, diagnostic, false, at);
            } else if let Some(at) = at {
                cx.report_ran_at(at, span, message, Vec::new());
            } else {
                cx.report(span, message, Vec::new());
            }
        }
    }
}

/// Whether the write's argument completes without running code at the scope's first run,
/// where F1's list does not say (`setCount(count() + 1)`: a read, a conversion): the scope is
/// a compute function written in place in the module's own code (so its first run is the one
/// the module body's chain makes, at creation), its one argument a primitive literal, a read
/// of a plain signal created over a primitive literal but a `BigInt`
/// ([`Calls::plain_signal`], [`Walk::literal_firsts`]), or an [`arithmetic`] operation of two
/// of those. The signal still holds that literal there: on the module body's chain, nothing
/// before the write may complete abruptly ([`Prefix::runs_to`] up to the callee), and a
/// setter call, a function writing one, a render effect's apply half are never in F1's list;
/// a memo's or an effect's compute half writing earlier throws first in the development
/// build (an owned scope; `ownedWrite` is the setter proof's to rule out), and nothing else
/// runs during the module's synchronous evaluation (an import cycle reads this module's
/// `const` setter in its temporal dead zone). Solid 2.0.4's read of a plain signal returns its
/// value; no read hook of the module's (`hooked`, as the templates' fact M6 P1). Two
/// non-`BigInt` primitives convert without running code or throwing. The executes filter then
/// asks at the callee, whose own read (and the getters') it does not judge: each is a tuple's
/// binding declared before the scope in the module's code (`declared`), so initialized there,
/// never in its temporal dead zone.
#[allow(clippy::too_many_arguments)]
fn literal_reads(
    calls: &Calls,
    contexts: &FxHashMap<FnId, Scope>,
    literal_firsts: &FxHashSet<SymbolId>,
    late_uses: &FxHashMap<SymbolId, u32>,
    declared: &FxHashMap<SymbolId, u32>,
    hooked: bool,
    function: FnId,
    write: &Write,
) -> bool {
    let start = calls.get(function).span.start;
    let initialized = |symbol: SymbolId| declared.get(&symbol).is_some_and(|end| *end <= start);
    // The call creating the scope, which runs its first computation before it returns
    // (`computes_at_creation`): a setter use of the module's own code after it is reached
    // only past that first run (review 3 of lane B, F4).
    let created = calls
        .callbacks()
        .find(|&(callback, role, _)| callback == function && role == Role::Compute)
        .and_then(|(_, _, call)| calls.primitive(call))
        .filter(|call| call.proven && !call.spread && computes_at_creation(call))
        .map(|call| call.span.end);
    let before = |getter: SymbolId| {
        late_uses
            .get(&getter)
            .is_none_or(|&late| created.is_some_and(|end| end <= late))
    };
    !hooked
        && matches!(contexts.get(&function), Some(Scope::Compute(_)))
        && calls.get(function).parent == Some(FnId::MODULE)
        && initialized(write.setter)
        && write.operands.as_ref().is_some_and(|operands| {
            operands.iter().all(|operand| match *operand {
                Operand::Literal => true,
                Operand::Read(getter) => {
                    calls.plain_signal(getter)
                        && literal_firsts.contains(&getter)
                        && before(getter)
                        && initialized(getter)
                }
            })
        })
}

/// Whether `function` runs only once the module's evaluation completed (review 3 of lane B,
/// F4): it is, or is written inside, a function of the module's top level that only an
/// importer runs ([`Calls::exported_only`], no site in the module), not hoisted (an
/// `export function` declaration is initialized at instantiation, so an import cycle's module
/// evaluated first may call it before this module's body runs; a `const` binding is in its
/// temporal dead zone until then) and not a class's (a class body runs where it is
/// evaluated).
fn importer_only(calls: &Calls, function: FnId) -> bool {
    let mut outer = function;
    while let Some(parent) = calls.get(outer).parent {
        if parent == FnId::MODULE {
            let info = calls.get(outer);
            return info.kind == FunctionKind::Function
                && !info.hoisted
                && calls.exported_only(outer)
                && calls.sites(outer).is_empty();
        }
        outer = parent;
    }
    false
}

/// Whether a setter call directly in a `runWithOwner` callback ([`OwnerWrite`]) leaves the
/// signal holding its literal wherever [`literal_reads`] reads it, as a direct call in a
/// synchronous compute function does: the call facts prove the callee Solid's `runWithOwner`
/// (`proven`, two arguments, no spread, the callback the second, written in place and
/// synchronous) and the call is written directly in the callback's own code. Solid 2.0.4 runs
/// the callback at once with the owner given as `context` (`runWithOwner`), the guard reading
/// that `context` (`setSignal`):
/// - [`Owner::Current`]: `getOwner()` (Solid's, the host proving Solid's identity) returns
///   `context`, so in a compute function's own synchronous code the callback runs under that
///   compute's own owner and the development build throws before writing, as for a direct
///   call (twins `getowner`, `getowner_effect`; after an `await`, `getowner_async_compute`, it
///   writes: the compute must be synchronous);
/// - [`Owner::Null`]: no owner, so the write lands (twin `null_base`), but staged: with
///   `context` `null` it is not promoted (`notePromotedWrite`), and outside a flush every read
///   serves the committed value (`unflushedValue`, F-10) until a flush carries it. So the
///   literal holds at each compute function's first run during the module's evaluation where
///   no flush runs before it: [`closed_module`] proves the module's evaluation calls nothing
///   that may flush (`flush` itself, twins `null_flush`, `null_flush_later`; a thenable a
///   compute returns; foreign code) and never yields to the event loop (a top-level `await`:
///   Solid's scheduled flush is a microtask, twin `null_microtask`), and the host attests
///   Vite, which never evaluates a module inside a caller's call stack (a bundler's lazy
///   `require` from an effect would evaluate it inside a running flush, where a read serves
///   the staged value). `undefined` is not `null` (`context !== null` promotes it: twin
///   `undef_owner`); an `async` callback writes after its `await` (twin `async_cb`).
fn owner_write(
    cx: &CheckCx<'_, '_>,
    calls: &Calls,
    contexts: &FxHashMap<FnId, Scope>,
    write: &OwnerWrite,
    closed: &mut Option<bool>,
) -> bool {
    if !write.synchronous {
        return false;
    }
    let Some(callback) = calls.function(write.callback) else {
        return false;
    };
    if calls.enclosing(write.span.start) != callback {
        return false;
    }
    let Some(call) = calls.primitive(write.call) else {
        return false;
    };
    if !(call.proven
        && call.primitive == SolidPrimitive::RunWithOwner
        && !call.spread
        && call.arity == Some(2)
        && call.callbacks.contains(&(1, callback)))
    {
        return false;
    }
    match write.owner {
        Owner::Current => {
            cx.solid_host().unproven.is_none()
                && matches!(contexts.get(&call.from), Some(Scope::Compute(_)))
                && !calls.get(call.from).deferred
        }
        Owner::Null => {
            cx.render_config().vite_env == solid_semantic::host::Known::Known(true)
                && !cx.options.host.test_module
                && *closed.get_or_insert_with(|| closed_module(cx, calls))
        }
    }
}

/// The Solid primitives a [`closed_module`] may call: none flushes or runs foreign code
/// (Solid 2.0.4 calls `flush` itself only from `flush`, an async result landing
/// (`handleAsync`), hydration, an action's transaction and `onFlush`).
const CLOSED_PRIMITIVES: [SolidPrimitive; 6] = [
    SolidPrimitive::CreateSignal,
    SolidPrimitive::CreateMemo,
    SolidPrimitive::CreateEffect,
    SolidPrimitive::CreateRenderEffect,
    SolidPrimitive::RunWithOwner,
    SolidPrimitive::Untrack,
];

/// Whether nothing the module's evaluation may run flushes Solid's queue or yields to the
/// event loop ([`owner_write`]'s [`Owner::Null`]): every value the module handles is its own
/// (a literal, a function it writes) or what one of [`CLOSED_PRIMITIVES`] returns, and it
/// calls nothing else. So: every import binding read only as the callee of a call the call
/// facts prove one of [`CLOSED_PRIMITIVES`]; no global but `undefined`, `NaN` and `Infinity`;
/// no member access at all (no method, getter or built-in reached through one), no `new`,
/// tagged template, `this`, `super`, class, JSX (the compiler's calls), `import()`,
/// `import.meta`, `with`, enum or namespace; every call's callee a binding or a function
/// literal; no object key `then` or computed key (a thenable a compute returns lands through
/// Solid's `handleAsync`, which may flush); no `await` in the module's own code. Linear.
fn closed_module(cx: &CheckCx<'_, '_>, calls: &Calls) -> bool {
    let mut walk = Closed {
        cx,
        calls,
        open: false,
        depth: 0,
        allowed: FxHashSet::default(),
    };
    walk.visit_program(&cx.module.program);
    !walk.open
}

struct Closed<'w, 'c, 'a> {
    cx: &'w CheckCx<'c, 'a>,
    calls: &'w Calls,
    open: bool,
    /// The depth of functions the walk is in.
    depth: u32,
    /// The import references read as the callee of a proven closed primitive's call.
    allowed: FxHashSet<ReferenceId>,
}

impl<'a> Visit<'a> for Closed<'_, '_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        match call.callee.get_inner_expression() {
            Expression::Identifier(callee) => {
                let reference = callee.reference_id();
                if let Some(symbol) = self.cx.facts.scoping.get_reference(reference).symbol_id()
                    && self.cx.imports().get(symbol).is_some()
                {
                    if self
                        .calls
                        .primitive(call.node_id())
                        .is_some_and(|primitive| {
                            primitive.proven
                                && !primitive.spread
                                && CLOSED_PRIMITIVES.contains(&primitive.primitive)
                        })
                    {
                        self.allowed.insert(reference);
                    } else {
                        self.open = true;
                    }
                }
            }
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {}
            _ => self.open = true,
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let reference = identifier.reference_id();
        match self.cx.facts.scoping.get_reference(reference).symbol_id() {
            None => {
                if !matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity") {
                    self.open = true;
                }
            }
            Some(symbol) => {
                if self.cx.imports().get(symbol).is_some() && !self.allowed.contains(&reference) {
                    self.open = true;
                }
            }
        }
    }

    fn visit_static_member_expression(&mut self, _: &StaticMemberExpression<'a>) {
        self.open = true;
    }

    fn visit_computed_member_expression(&mut self, _: &ComputedMemberExpression<'a>) {
        self.open = true;
    }

    fn visit_private_field_expression(&mut self, _: &PrivateFieldExpression<'a>) {
        self.open = true;
    }

    fn visit_new_expression(&mut self, _: &NewExpression<'a>) {
        self.open = true;
    }

    fn visit_tagged_template_expression(&mut self, _: &TaggedTemplateExpression<'a>) {
        self.open = true;
    }

    fn visit_this_expression(&mut self, _: &ThisExpression) {
        self.open = true;
    }

    fn visit_super(&mut self, _: &Super) {
        self.open = true;
    }

    fn visit_class(&mut self, _: &Class<'a>) {
        self.open = true;
    }

    fn visit_jsx_element(&mut self, _: &JSXElement<'a>) {
        self.open = true;
    }

    fn visit_jsx_fragment(&mut self, _: &JSXFragment<'a>) {
        self.open = true;
    }

    fn visit_import_expression(&mut self, _: &ImportExpression<'a>) {
        self.open = true;
    }

    fn visit_import_meta(&mut self, _: &ImportMeta) {
        self.open = true;
    }

    fn visit_with_statement(&mut self, _: &WithStatement<'a>) {
        self.open = true;
    }

    fn visit_ts_enum_declaration(&mut self, _: &TSEnumDeclaration<'a>) {
        self.open = true;
    }

    fn visit_ts_namespace_declaration(&mut self, _: &TSNamespaceDeclaration<'a>) {
        self.open = true;
    }

    fn visit_ts_external_module_declaration(&mut self, _: &TSExternalModuleDeclaration<'a>) {
        self.open = true;
    }

    fn visit_await_expression(&mut self, expression: &AwaitExpression<'a>) {
        if self.depth == 0 {
            self.open = true;
        }
        walk::walk_await_expression(self, expression);
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        if statement.r#await && self.depth == 0 {
            self.open = true;
        }
        walk::walk_for_of_statement(self, statement);
    }

    fn visit_object_property_kind(&mut self, property: &ObjectPropertyKind<'a>) {
        let key = match property {
            ObjectPropertyKind::ObjectProperty(property) => Some(&property.key),
            ObjectPropertyKind::MethodProperty(method) => Some(&method.key),
            ObjectPropertyKind::SpreadProperty(_) => None,
        };
        if let Some(key) = key
            && super::static_key(key).is_none_or(|name| name == "then")
        {
            self.open = true;
        }
        walk::walk_object_property_kind(self, property);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.depth += 1;
        walk::walk_function(self, function, flags);
        self.depth -= 1;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.depth += 1;
        walk::walk_arrow_function_expression(self, arrow);
        self.depth -= 1;
    }

    // TypeScript's types are erased: nothing in them runs.
    fn visit_ts_type(&mut self, _: &TSType<'a>) {}

    fn visit_ts_type_annotation(&mut self, _: &TSTypeAnnotation<'a>) {}

    fn visit_ts_type_parameter_declaration(&mut self, _: &TSTypeParameterDeclaration<'a>) {}

    fn visit_ts_type_parameter_instantiation(&mut self, _: &TSTypeParameterInstantiation<'a>) {}

    fn visit_ts_interface_declaration(&mut self, _: &TSInterfaceDeclaration<'a>) {}

    fn visit_ts_type_alias_declaration(&mut self, _: &TSTypeAliasDeclaration<'a>) {}
}

/// The module imports `createSignal` or `createStore` from Solid, or binds a Solid module as a
/// namespace.
fn imports_a_setter(cx: &CheckCx<'_, '_>) -> bool {
    cx.imports()
        .imports_solid(&["createSignal", "createStore", "*"])
}

/// A proven pure scope (see the module documentation).
#[derive(Clone, Copy)]
enum Scope {
    Compute(SolidPrimitive),
    /// The function written in place as `createRoot(fn)`'s one argument: Solid 2.0.4 runs it
    /// at once under the root's owner, where the development build throws at a write (review
    /// 6 of lane B, R6-F4).
    Root,
    /// A component; with [`Premise::RenderedContext`], an exported one (ruling RC).
    Component(Option<Premise>),
}

/// The proven pure scopes, by function.
fn contexts(
    calls: &Calls,
    component: &dyn Fn(NodeId) -> bool,
    many: &FxHashSet<NodeId>,
) -> FxHashMap<FnId, Scope> {
    let mut contexts = FxHashMap::default();
    for (function, role, call) in calls.callbacks() {
        if role == Role::Root {
            if calls.primitive(call).is_some_and(|primitive| {
                primitive.proven
                    && primitive.primitive == SolidPrimitive::CreateRoot
                    && starts(role, primitive)
            }) {
                contexts.insert(function, Scope::Root);
            }
            continue;
        }
        if role != Role::Compute {
            continue;
        }
        let Some(call) = calls.primitive(call).filter(|call| call.proven) else {
            continue;
        };
        let proven = match call.primitive {
            SolidPrimitive::CreateMemo | SolidPrimitive::CreateDeferred => true,
            SolidPrimitive::CreateEffect | SolidPrimitive::CreateRenderEffect => {
                has_effect_half(call)
            }
            _ => false,
        };
        if proven {
            contexts.insert(function, Scope::Compute(call.primitive));
        }
    }
    for function in calls.functions() {
        if function.kind != FunctionKind::Function
            || function.rendered != Rendered::Written
            || function.escape.is_some()
        {
            continue;
        }
        let Some(id) = function.node.and_then(|node| calls.function(node)) else {
            continue;
        };
        if calls
            .sites(id)
            .iter()
            .all(|site| site.kind == SiteKind::Callback(Role::Render))
        {
            contexts.insert(id, Scope::Component(None));
        }
    }
    // The functions a plain binding holds, collected once: `Calls::plainly_bound` is linear in
    // the module's plain bindings, and a module may export many components.
    let plain = std::cell::OnceCell::new();
    let plainly_bound = |id| {
        plain
            .get_or_init(|| calls.plain_bindings().collect::<FxHashSet<FnId>>())
            .contains(&id)
    };
    // Ruling RC: an exported component (component-shaped, `crate::components`), rendered by
    // Solid's `createComponent` wherever an importer renders it. Escaping by its exports alone
    // (not passed, stored, read as a member, written into JSX here), held by a plain binding,
    // and no site of this module but its tags: no direct call. At most one parameter, no rest:
    // `createComponent` passes props alone, so a function declaring more (`Toast(message,
    // options)`) is called some other way. Review 3 of lane B, B6: an importer may still call it
    // as a plain function, with no owner (twin `review3/b6-plain-call`), so every report this
    // entry makes is gated on the host's proof that every invocation in the program is an owned
    // `createComponent` reached from a render (`Ask::Owned`, [`CheckCx::report_where_owned`]).
    // Whether it is entered as an exported component (P2's conditions, the module loaded:
    // ruling L) is the client's chains' to say ([`Prefix::new`]).
    for id in calls.ids() {
        let function = calls.get(id);
        if function.kind == FunctionKind::Function
            && function
                .node
                .is_some_and(|node| component(node) && !many.contains(&node))
            && calls.exported_only(id)
            && (plainly_bound(id) || calls.anonymous_default() == Some(id))
            && !function.deferred
            && !function.derived
            && calls
                .sites(id)
                .iter()
                .all(|site| site.kind == SiteKind::Callback(Role::Render))
        {
            contexts
                .entry(id)
                .or_insert(Scope::Component(Some(Premise::RenderedContext)));
        }
    }
    contexts
}

/// Whether `function` is an `async` compute function (not a generator) Solid alone runs: a
/// [`Scope::Compute`] whose only sites are its role's, not in a derived constructor, escaping
/// at most by being `async` and by its role ([`Escape::Deferred`], [`Escape::Exposed`]). Its
/// own code up to its first suspension then runs where Solid calls it, as a synchronous
/// compute's whole body does (review 3 of lane B, F3).
fn async_compute(calls: &Calls, contexts: &FxHashMap<FnId, Scope>, function: FnId) -> bool {
    let info = calls.get(function);
    matches!(contexts.get(&function), Some(Scope::Compute(_)))
        && info.deferred
        && !info.derived
        && matches!(info.escape, None | Some(Escape::Deferred | Escape::Exposed))
        && calls
            .sites(function)
            .iter()
            .all(|site| site.kind == SiteKind::Callback(Role::Compute))
}

/// The span of the exported component (a [`Premise::RenderedContext`] scope) a report in
/// `function` rests on: the component itself, or the one whose setup creates `function`
/// ([`rendered_by`]).
fn rendered_holder(
    calls: &Calls,
    contexts: &FxHashMap<FnId, Scope>,
    function: FnId,
) -> Option<Span> {
    let holder = match contexts.get(&function) {
        Some(Scope::Component(Some(Premise::RenderedContext))) => function,
        _ => rendered_by(calls, contexts, function)?,
    };
    let span = calls.get(holder).span;
    Some(Span::new(span.start, span.end))
}

/// Ruling RC: the exported component (a [`Premise::RenderedContext`] scope) whose own setup
/// creates `scope`, a compute function written in place there: code outside the module runs
/// that component only as Solid renders it, so its setup creates `scope` as this module's
/// code does. Nothing deeper (a local component it renders, a helper it calls).
fn rendered_by(calls: &Calls, contexts: &FxHashMap<FnId, Scope>, scope: FnId) -> Option<FnId> {
    if !matches!(contexts.get(&scope), Some(Scope::Compute(_))) {
        return None;
    }
    let parent = calls.get(scope).parent?;
    let rendered = matches!(
        contexts.get(&parent),
        Some(Scope::Component(Some(Premise::RenderedContext)))
    );
    (rendered && calls.sites(scope).iter().all(|site| site.from == parent)).then_some(parent)
}

/// Lane B item 2: the local component a report in `scope` rests on where its chain may start
/// at a root's callback: `scope` itself, a local component ([`Scope::Component`] with no
/// premise: not exported, every site a tag), or the one whose setup creates `scope`, a compute
/// function written in place there (every site of it in that setup).
fn root_holder(calls: &Calls, contexts: &FxHashMap<FnId, Scope>, scope: FnId) -> Option<FnId> {
    match contexts.get(&scope)? {
        Scope::Component(None) => Some(scope),
        Scope::Compute(_) => {
            let parent = calls.get(scope).parent?;
            (matches!(contexts.get(&parent), Some(Scope::Component(None)))
                && calls.sites(scope).iter().all(|site| site.from == parent))
            .then_some(parent)
        }
        Scope::Component(Some(_)) | Scope::Root => None,
    }
}

/// Merge gate B1: the scope is created only by this module's own code, never by code outside it
/// (another module's cleanup, where Solid 2.0.4's guard stands down while `disposalDepth > 0`).
/// Every site that creates it (the call its compute function is given to, the tags that render
/// it) is in a function code outside the module cannot run (`Calls::runs`' `outside`: every
/// function that escapes, a cleanup callback among them, every function a site in a foreign
/// component's props runs, merge gate B4, and everything they run), and not in the props or
/// children of a
/// component other than Solid's own control flow (merge gate B4: [`Site::props`], a getter
/// the component may read in its cleanup), and so is every function enclosing it up to the
/// module. A compute function itself escapes (`Escape::Exposed`: an external source's bridge
/// receives it), but its first run, the one that throws, is at its creation. `rendered`: the
/// exported component whose setup creates it in place ([`rendered_by`], ruling RC), which
/// code outside runs only as Solid renders it.
///
/// [`Site::props`]: solid_semantic::calls::Site::props
fn created_here(calls: &Calls, scope: FnId, rendered: Option<FnId>) -> bool {
    let outside = |id: FnId| Some(id) != rendered && calls.runs(id).outside;
    if calls.sites(scope).iter().any(|site| {
        solid_kernel::work::tick();
        site.props || outside(site.from)
    }) {
        return false;
    }
    let mut parent = calls.get(scope).parent;
    while let Some(id) = parent {
        solid_kernel::work::tick();
        if outside(id) {
            return false;
        }
        parent = calls.get(id).parent;
    }
    true
}

/// `createEffect(compute, effect)` with both function literals written in place.
fn has_effect_half(call: &PrimitiveCall) -> bool {
    call.callbacks.iter().any(|(index, _)| *index == 1)
}

fn message(cx: &CheckCx<'_, '_>, setter: SymbolId, of: SolidPrimitive, scope: Scope) -> String {
    let name = cx.facts.scoping.symbol_name(setter);
    let what = match of {
        SolidPrimitive::CreateStore => "store",
        _ => "signal",
    };
    match scope {
        Scope::Compute(
            primitive @ (SolidPrimitive::CreateMemo | SolidPrimitive::CreateDeferred),
        ) => format!(
            "The {what} setter `{name}` is called inside `{}`'s compute function: a pure computation, where Solid 2's development build throws in the browser (REACTIVE_WRITE_IN_OWNED_SCOPE). Derive the value instead of storing it, or move the write to an effect half or an event handler",
            primitive.name()
        ),
        Scope::Compute(primitive) => format!(
            "The {what} setter `{name}` is called in the compute half of `{}`: it is tracked and must be pure, and Solid 2's development build throws there in the browser (REACTIVE_WRITE_IN_OWNED_SCOPE). Move the write into the effect half (the second argument)",
            primitive.name()
        ),
        Scope::Root => format!(
            "The {what} setter `{name}` is called directly in `createRoot`'s function: an owned scope, where Solid 2's development build throws in the browser (REACTIVE_WRITE_IN_OWNED_SCOPE). Initialize the state with the right value, or move the write into an effect half or an event handler"
        ),
        Scope::Component(_) => format!(
            "The {what} setter `{name}` is called during component setup: an owned scope, where Solid 2's development build throws in the browser (REACTIVE_WRITE_IN_OWNED_SCOPE). Initialize the state with the right value, or move the write into an effect half or an event handler"
        ),
    }
}

struct Walk<'w, 'c, 'a> {
    cx: &'w CheckCx<'c, 'a>,
    /// The function literals that may be scopes: a compute function given in place to an
    /// import of Solid's `createMemo`, `createDeferred`, `createEffect` or `createRenderEffect`, or a function
    /// bound to a capitalized name.
    scopes: FxHashSet<NodeId>,
    /// The functions the walk is in, innermost last.
    frames: Vec<Frame>,
    /// The second element of every `[…, set] = call(…)` pattern.
    tuples: FxHashSet<SymbolId>,
    /// The two-argument calls whose options are a plain literal that leaves `ownedWrite` off,
    /// in place or held by one of [`Walk::const_options`].
    plain_options: FxHashSet<NodeId>,
    /// The `const` bindings (not exported) initialized with such a literal, read once in the
    /// module (that read is the only way to the object: nothing sets `ownedWrite` on it), whose
    /// declarator the walk has passed.
    const_options: FxHashSet<SymbolId>,
    /// The walk is in a `const` declaration.
    constant: bool,
    /// The walk is in an `export` declaration.
    exporting: u32,
    /// The getters of `[getter, …] = …` patterns whose call's first argument is a primitive
    /// literal but a `BigInt` ([`Operand::Literal`]).
    literal_firsts: FxHashSet<SymbolId>,
    /// The setter bound beside each of [`Walk::literal_firsts`] (`None`: no setter bound, no
    /// rest); absent where the pattern binds it otherwise.
    signal_setters: FxHashMap<SymbolId, Option<SymbolId>>,
    /// The end of the declarator binding each `[getter, setter]` pattern's two names: where
    /// they are initialized ([`literal_reads`]).
    declared: FxHashMap<SymbolId, u32>,
    /// Calls by an identifier's name directly in a function that may be a scope, outside JSX
    /// it holds (the compiler defers it: a component's prop is a getter the child may read in
    /// a handler).
    writes: Vec<Write>,
    /// The function literals given in place as the second of two arguments of a call whose
    /// first is `null` or `getOwner()` ([`Owner`]): `runWithOwner`'s callback where the call
    /// facts prove the callee ([`owner_write`]), with that call.
    owners: FxHashMap<NodeId, (Owner, NodeId)>,
    /// Calls by an identifier's name directly in one of [`Walk::owners`], outside JSX.
    owner_writes: Vec<OwnerWrite>,
    /// Where each `async` function's own code first suspends ([`Frame::first_await`]).
    first_awaits: FxHashMap<NodeId, u32>,
    /// The references to a Solid namespace import read as a static member that is not a
    /// cleanup registration (`S.createMemo`).
    members: FxHashSet<ReferenceId>,
    /// The module references Solid's `onCleanup` (or `cleanup`): by import, alias or namespace,
    /// or uses a Solid namespace any other way.
    cleanup: bool,
    /// The module reads `import.meta`.
    meta: bool,
    /// The functions declaring more than one parameter, or a rest parameter: never what
    /// `createComponent` calls (it passes props alone), so never an exported scope (ruling RC).
    many: FxHashSet<NodeId>,
}

/// A function the walk is in.
struct Frame {
    /// It may be a scope.
    scope: bool,
    /// The depth of JSX elements and fragments open in its own code.
    jsx: u32,
    /// The walk is in its parameter list.
    parameters: bool,
    /// Neither `async` nor a generator: its own code runs where it is called.
    synchronous: bool,
    /// `async` and not a generator: its own code up to its first suspension runs where it is
    /// called (review 3 of lane B, F3).
    asynchronous: bool,
    /// The start of the first `await` (or `for await`) of its own code the walk has met.
    first_await: u32,
    /// The function's node.
    node: NodeId,
    /// It is one of [`Walk::owners`].
    owner: Option<(Owner, NodeId)>,
}

/// The owner a `runWithOwner(owner, fn)` call passes, as written ([`Walk::owners`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    /// The `null` literal (parentheses and TypeScript's wrappers aside): no owner.
    Null,
    /// `getOwner()`, a call of an import of Solid's `getOwner` with no argument, not optional:
    /// the owner running where the call is written.
    Current,
}

/// The spans of every identifier reference of a proven setter, by setter.
struct SetterReferences<'s> {
    setters: &'s FxHashMap<SymbolId, SolidPrimitive>,
    scoping: &'s oxc_semantic::Scoping,
    spans: FxHashMap<SymbolId, Vec<oxc_span::Span>>,
}

impl<'a> Visit<'a> for SetterReferences<'_> {
    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(reference) = identifier.reference_id.get()
            && let Some(symbol) = self.scoping.get_reference(reference).symbol_id()
            && self.setters.contains_key(&symbol)
        {
            self.spans.entry(symbol).or_default().push(identifier.span);
        }
    }
}

/// A call by an identifier's name directly in a `runWithOwner` callback ([`Walk::owner_writes`]).
struct OwnerWrite {
    span: oxc_span::Span,
    /// The callee identifier's span.
    callee: oxc_span::Span,
    /// The binding the callee names.
    setter: SymbolId,
    /// The callback is neither `async` nor a generator.
    synchronous: bool,
    /// The callback's node.
    callback: NodeId,
    owner: Owner,
    /// The `runWithOwner` call's node.
    call: NodeId,
}

/// A call by an identifier's name (see [`Walk::writes`]).
struct Write {
    span: oxc_span::Span,
    /// The callee identifier's span: what runs before the call's arguments.
    callee: oxc_span::Span,
    setter: SymbolId,
    /// In the parameter list (a default).
    parameter: bool,
    /// Its function is neither `async` nor a generator ([`Frame::synchronous`]).
    synchronous: bool,
    /// Its function is `async` and not a generator, whose node it is: the write is in its
    /// synchronous prefix where it ends before the first `await` ([`Walk::first_awaits`]).
    asynchronous: Option<NodeId>,
    /// The operands of its one argument, where that argument is a [`Operand`] or a binary
    /// operation of two that converts without throwing when both are primitives but a
    /// `BigInt` ([`arithmetic`]); `None` for any other argument list.
    operands: Option<Vec<Operand>>,
}

/// An operand of a write's argument ([`Write::operands`]).
#[derive(Clone, Copy)]
enum Operand {
    /// A primitive literal but a `BigInt` (a template with no substitution included).
    Literal,
    /// A call of an identifier with no argument, not optional: a getter's read when the
    /// binding is one.
    Read(SymbolId),
}

/// Solid's disposal registrations: their callbacks run while an owner is disposed.
const CLEANUPS: [&str; 2] = ["onCleanup", "cleanup"];

impl Walk<'_, '_, '_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.cx
            .facts
            .scoping
            .get_reference(identifier.reference_id())
            .symbol_id()
    }

    /// The callee names one of Solid's compute primitives (by import, or a namespace's member).
    fn computes(&self, callee: &Expression<'_>) -> bool {
        const COMPUTES: [&str; 4] = [
            "createMemo",
            "createDeferred",
            "createEffect",
            "createRenderEffect",
        ];
        let imports = self.cx.imports();
        match callee.get_inner_expression() {
            Expression::Identifier(identifier) => self
                .symbol(identifier)
                .is_some_and(|symbol| COMPUTES.iter().any(|name| imports.is_solid(symbol, name))),
            Expression::StaticMemberExpression(member) => {
                COMPUTES.contains(&member.property.name.as_str())
                    && matches!(&member.object, Expression::Identifier(object)
                        if self.symbol(object).is_some_and(|symbol| imports.is_solid(symbol, "*")))
            }
            _ => false,
        }
    }

    /// The callee names Solid's `createRoot` (by import, or a namespace's member).
    fn roots(&self, callee: &Expression<'_>) -> bool {
        let imports = self.cx.imports();
        match callee.get_inner_expression() {
            Expression::Identifier(identifier) => self
                .symbol(identifier)
                .is_some_and(|symbol| imports.is_solid(symbol, "createRoot")),
            Expression::StaticMemberExpression(member) => {
                member.property.name == "createRoot"
                    && matches!(&member.object, Expression::Identifier(object)
                        if self.symbol(object).is_some_and(|symbol| imports.is_solid(symbol, "*")))
            }
            _ => false,
        }
    }

    fn enter(&mut self, node: NodeId, synchronous: bool, asynchronous: bool) {
        let scope = self.scopes.contains(&node);
        let owner = self.owners.get(&node).copied();
        self.frames.push(Frame {
            scope,
            jsx: 0,
            parameters: false,
            synchronous,
            asynchronous,
            first_await: u32::MAX,
            node,
            owner,
        });
    }

    /// Leaves the function the walk is in, keeping where its own code first suspends.
    fn leave(&mut self) {
        if let Some(frame) = self.frames.pop()
            && frame.asynchronous
        {
            self.first_awaits.insert(frame.node, frame.first_await);
        }
    }

    /// An `await` of the function the walk is in, at `start`.
    fn suspends(&mut self, start: u32) {
        if let Some(frame) = self.frames.last_mut() {
            frame.first_await = frame.first_await.min(start);
        }
    }

    /// The [`Owner`] `expression` is, if any.
    fn owner(&self, expression: &Expression<'_>) -> Option<Owner> {
        match expression.get_inner_expression() {
            Expression::NullLiteral(_) => Some(Owner::Null),
            Expression::CallExpression(call) if !call.optional && call.arguments.is_empty() => {
                match call.callee.get_inner_expression() {
                    Expression::Identifier(callee)
                        if self.symbol(callee).is_some_and(|symbol| {
                            self.cx.imports().is_solid(symbol, "getOwner")
                        }) =>
                    {
                        Some(Owner::Current)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn jsx(&mut self, open: bool) {
        if let Some(frame) = self.frames.last_mut() {
            if open {
                frame.jsx += 1;
            } else {
                frame.jsx -= 1;
            }
        }
    }

    /// Records `function` in [`Walk::many`] where it declares more than one parameter or a rest.
    fn arity(&mut self, function: NodeId, params: &FormalParameters<'_>) {
        if params.items.len() > 1 || params.rest.is_some() {
            self.many.insert(function);
        }
    }

    /// `symbol` is an import of a Solid namespace.
    fn namespace(&self, symbol: SymbolId) -> bool {
        self.cx.imports().is_solid(symbol, "*")
    }

    /// The [`Operand`] `expression` is, parentheses and TypeScript's assertions aside.
    fn operand(&self, expression: &Expression<'_>) -> Option<Operand> {
        let expression = expression.get_inner_expression();
        if primitive_literal(expression) {
            return Some(Operand::Literal);
        }
        match expression {
            Expression::CallExpression(call) if !call.optional && call.arguments.is_empty() => {
                match call.callee.get_inner_expression() {
                    Expression::Identifier(getter) => self.symbol(getter).map(Operand::Read),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// A primitive literal but a `BigInt`: a boolean, `null`, a number, a string, a template with
/// no substitution (parentheses and TypeScript's assertions aside).
fn primitive_literal(expression: &Expression<'_>) -> bool {
    match expression.get_inner_expression() {
        Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::StringLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        _ => false,
    }
}

/// The binary operators that run no code and never throw on two primitives neither of which
/// is a `BigInt` or a `Symbol`: arithmetic and comparisons (`in` and `instanceof` throw on a
/// primitive right operand; `**`, shifts and bitwise operators too are safe, but unprobed).
fn arithmetic(operator: BinaryOperator) -> bool {
    matches!(
        operator,
        BinaryOperator::Addition
            | BinaryOperator::Subtraction
            | BinaryOperator::Multiplication
            | BinaryOperator::Division
            | BinaryOperator::Remainder
            | BinaryOperator::LessThan
            | BinaryOperator::LessEqualThan
            | BinaryOperator::GreaterThan
            | BinaryOperator::GreaterEqualThan
            | BinaryOperator::Equality
            | BinaryOperator::Inequality
            | BinaryOperator::StrictEquality
            | BinaryOperator::StrictInequality
    )
}

/// A capitalized name, as Solid's compiler renders a tag as a component (an ASCII capital, `_`
/// or `$` first).
fn capitalized(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_uppercase() || first == '_' || first == '$')
}

/// The function literal `expression` is, parentheses aside.
fn literal(expression: &Expression<'_>) -> Option<NodeId> {
    match expression.without_parentheses() {
        Expression::FunctionExpression(function) => Some(function.node_id()),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
        _ => None,
    }
}

impl<'a> Visit<'a> for Walk<'_, '_, 'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Some(frame) = self.frames.last()
            && frame.scope
            && frame.jsx == 0
            && let Expression::Identifier(callee) = call.callee.get_inner_expression()
            && let Some(symbol) = self.symbol(callee)
        {
            let parameter = frame.parameters;
            let synchronous = frame.synchronous;
            let asynchronous = frame.asynchronous.then_some(frame.node);
            let operands = match call.arguments.as_slice() {
                [Argument::BinaryExpression(binary)] if arithmetic(binary.operator) => self
                    .operand(&binary.left)
                    .zip(self.operand(&binary.right))
                    .map(|(left, right)| vec![left, right]),
                [argument] => argument
                    .as_expression()
                    .and_then(|argument| self.operand(argument))
                    .map(|operand| vec![operand]),
                _ => None,
            };
            self.writes.push(Write {
                span: call.span,
                callee: callee.span,
                setter: symbol,
                parameter,
                synchronous,
                asynchronous,
                operands,
            });
        } else if let Some(frame) = self.frames.last()
            && let Some((owner, owned)) = frame.owner
            && frame.jsx == 0
            && !frame.parameters
            && let Expression::Identifier(callee) = call.callee.get_inner_expression()
            && let Some(setter) = self.symbol(callee)
        {
            self.owner_writes.push(OwnerWrite {
                span: call.span,
                callee: callee.span,
                setter,
                synchronous: frame.synchronous,
                callback: frame.node,
                owner,
                call: owned,
            });
        }
        if let [
            owner,
            Argument::ArrowFunctionExpression(_) | Argument::FunctionExpression(_),
        ] = call.arguments.as_slice()
            && let Some(owner) = owner.as_expression().and_then(|owner| self.owner(owner))
            && let Some(callback) = call.arguments[1].as_expression().and_then(literal)
        {
            self.owners.insert(callback, (owner, call.node_id()));
        }
        if (self.computes(&call.callee) || self.roots(&call.callee))
            && let Some(node) = call
                .arguments
                .first()
                .and_then(Argument::as_expression)
                .and_then(literal)
        {
            self.scopes.insert(node);
        }
        if call.arguments.len() == 2
            && call
                .arguments
                .get(1)
                .and_then(Argument::as_expression)
                .is_some_and(|options| {
                    plain_options(options)
                        || matches!(options.get_inner_expression(), Expression::Identifier(options)
                            if self.symbol(options).is_some_and(|symbol| self.const_options.contains(&symbol)))
                })
        {
            self.plain_options.insert(call.node_id());
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        let outer = std::mem::replace(
            &mut self.constant,
            declaration.kind == VariableDeclarationKind::Const,
        );
        walk::walk_variable_declaration(self, declaration);
        self.constant = outer;
    }

    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        self.exporting += 1;
        walk::walk_export_declaration(self, export);
        self.exporting -= 1;
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        match &declarator.id {
            BindingPattern::ArrayPattern(pattern) => {
                if let Some(ArrayPatternElement::BindingIdentifier(setter)) =
                    pattern.elements.get(1)
                    && let Some(symbol) = setter.symbol_id.get()
                {
                    self.tuples.insert(symbol);
                }
                for element in pattern.elements.iter().take(2) {
                    if let ArrayPatternElement::BindingIdentifier(name) = element
                        && let Some(symbol) = name.symbol_id.get()
                    {
                        self.declared.insert(symbol, declarator.span.end);
                    }
                }
                if let Some(ArrayPatternElement::BindingIdentifier(getter)) =
                    pattern.elements.first()
                    && let Some(symbol) = getter.symbol_id.get()
                    && let Some(Expression::CallExpression(call)) = declarator
                        .init
                        .as_ref()
                        .map(Expression::get_inner_expression)
                    && call
                        .arguments
                        .first()
                        .and_then(Argument::as_expression)
                        .is_some_and(primitive_literal)
                {
                    self.literal_firsts.insert(symbol);
                    let setter = match pattern.elements.get(1) {
                        Some(ArrayPatternElement::BindingIdentifier(setter)) => {
                            setter.symbol_id.get().map(Some)
                        }
                        None | Some(ArrayPatternElement::Elision(_)) if pattern.rest.is_none() => {
                            Some(None)
                        }
                        _ => None,
                    };
                    if let Some(setter) = setter {
                        self.signal_setters.insert(symbol, setter);
                    }
                }
            }
            BindingPattern::BindingIdentifier(name)
                if self.constant
                    && self.exporting == 0
                    && declarator.init.as_ref().is_some_and(|init| {
                        matches!(init.get_inner_expression(), Expression::ObjectExpression(_))
                            && plain_options(init)
                    })
                    && name.symbol_id.get().is_some_and(|symbol| {
                        self.cx
                            .facts
                            .scoping
                            .get_resolved_reference_ids(symbol)
                            .len()
                            == 1
                    }) =>
            {
                if let Some(symbol) = name.symbol_id.get() {
                    self.const_options.insert(symbol);
                }
            }
            BindingPattern::BindingIdentifier(name) if capitalized(&name.name) => {
                if let Some(node) = declarator.init.as_ref().and_then(literal) {
                    self.scopes.insert(node);
                }
            }
            _ => {}
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        // An anonymous component `export default` declares in place (review 5 of lane B,
        // R5-F3): its export is its only name (`Calls::anonymous_default`).
        match &export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function)
                if function.id.is_none() =>
            {
                self.scopes.insert(function.node_id());
            }
            ExportDefaultDeclarationKind::ArrowFunctionExpression(arrow) => {
                self.scopes.insert(arrow.node_id());
            }
            ExportDefaultDeclarationKind::FunctionExpression(function) if function.id.is_none() => {
                self.scopes.insert(function.node_id());
            }
            _ => {}
        }
        walk::walk_export_default_declaration(self, export);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if function.is_declaration() && function.id.as_ref().is_some_and(|id| capitalized(&id.name))
        {
            self.scopes.insert(function.node_id());
        }
        self.arity(function.node_id(), &function.params);
        self.enter(
            function.node_id(),
            !function.r#async && !function.generator,
            function.r#async && !function.generator,
        );
        walk::walk_function(self, function, flags);
        self.leave();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.arity(arrow.node_id(), &arrow.params);
        self.enter(arrow.node_id(), !arrow.r#async, arrow.r#async);
        walk::walk_arrow_function_expression(self, arrow);
        self.leave();
    }

    fn visit_await_expression(&mut self, expression: &AwaitExpression<'a>) {
        self.suspends(expression.span.start);
        walk::walk_await_expression(self, expression);
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        if statement.r#await {
            self.suspends(statement.span.start);
        }
        walk::walk_for_of_statement(self, statement);
    }

    fn visit_formal_parameters(&mut self, parameters: &FormalParameters<'a>) {
        let outer = self.frames.last_mut().map(|frame| {
            let outer = frame.parameters;
            frame.parameters = true;
            outer
        });
        walk::walk_formal_parameters(self, parameters);
        if let (Some(frame), Some(outer)) = (self.frames.last_mut(), outer) {
            frame.parameters = outer;
        }
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        let outer = self.frames.last_mut().map(|frame| {
            let outer = frame.parameters;
            frame.parameters = false;
            outer
        });
        walk::walk_function_body(self, body);
        if let (Some(frame), Some(outer)) = (self.frames.last_mut(), outer) {
            frame.parameters = outer;
        }
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.jsx(true);
        walk::walk_jsx_element(self, element);
        self.jsx(false);
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.jsx(true);
        walk::walk_jsx_fragment(self, fragment);
        self.jsx(false);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(object) = &member.object
            && let Some(symbol) = self.symbol(object)
            && self.namespace(symbol)
        {
            if CLEANUPS.contains(&member.property.name.as_str()) {
                self.cleanup = true;
            } else {
                self.members.insert(object.reference_id());
            }
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_import_meta(&mut self, meta: &ImportMeta) {
        self.meta = true;
        walk::walk_import_meta(self, meta);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(symbol) = self.symbol(identifier) {
            let imports = self.cx.imports();
            if CLEANUPS.iter().any(|name| imports.is_solid(symbol, name))
                || (self.namespace(symbol) && !self.members.contains(&identifier.reference_id()))
            {
                self.cleanup = true;
            }
        }
    }
}

/// An object literal of plain properties with static names (no spread, getter, setter,
/// key computed from anything but a string literal, or `__proto__`) that does not set `ownedWrite`, unless to the literal `false`.
fn plain_options(options: &Expression<'_>) -> bool {
    let Expression::ObjectExpression(object) = options.get_inner_expression() else {
        return false;
    };
    object.properties.iter().all(|property| {
        let (key, value) = match property {
            ObjectPropertyKind::ObjectProperty(property) => (&property.key, Some(&property.value)),
            // A method's value is a function.
            ObjectPropertyKind::MethodProperty(method)
                if method.kind == ObjectMethodKind::Method =>
            {
                (&method.key, None)
            }
            ObjectPropertyKind::MethodProperty(_) | ObjectPropertyKind::SpreadProperty(_) => {
                return false;
            }
        };
        // A computed key other than a string literal may name anything.
        let Some(name) = super::static_key(key) else {
            return false;
        };
        match name {
            "__proto__" => false,
            "ownedWrite" => value.is_some_and(|value| {
                matches!(
                    value.get_inner_expression(),
                    Expression::BooleanLiteral(value) if !value.value
                )
            }),
            _ => true,
        }
    })
}

// ---- #105: what the client build runs before a write -------------------------------------

/// The mode facts' `Run::Runs` claims nothing the call graph or the runtime decides: that a call
/// before the node returns, that a loop before it ends (`solid_semantic::modes`). A write after
/// `assertServer()` (a helper that throws in the client build), `invariant(isServer, …)`, a
/// getter, a loop or a read in its temporal dead zone runs in no build. So the client build is
/// proven to run a write only along a chain of sites from the module's own code to the write
/// where, in each function's own code, nothing before the next site (before the write, in the
/// scope) may complete abruptly there: what is not proven to complete normally by the shared
/// list (`solid_semantic::effects::Oracle::completes`, research F1, moved there from this
/// rule; `CheckCx::completes_oracle` vouches Solid's imports and a proven `isServer`
/// re-export). The chains: `solid_semantic::executes::Chains`, from the module's own code
/// through every site (a direct call, a tag, a callback) whose callback a proven primitive runs
/// when called ([`starts`]); never into a generator. A write or a site inside a loop or a
/// `catch` clause of its own function (one that may run zero times) is not proven run.
struct Prefix<'p> {
    cx: &'p CheckCx<'p, 'p>,
    calls: &'p Calls,
    completion: &'p Completion,
    chains: Chains,
    /// The function literals a proven Solid primitive runs when it is called.
    proven_callbacks: FxHashSet<FnId>,
    /// The `runWithOwner(getOwner(), …)` callbacks [`owner_write`] proves run at once (review 3
    /// of lane B, F3): the owner is the synchronous compute running, never disposed.
    owned: FxHashSet<FnId>,
    /// Ruling RC's steps not taken yet ([`Exported`]).
    exported: Exported,
    /// Lane B item 2: the roots' callbacks are entered (`Entries::roots`), where the host
    /// proves Solid's identity (`render` is `@solidjs/web`'s).
    roots: bool,
}

/// Ruling RC's steps after the module's own chains: enter the exported components
/// (`Chains::enter_exported`), then follow their chains. Each is taken on the first question
/// about a function no chain reached so far, and no further than it takes to reach it: a write
/// the module's own code runs (a memo at its top level) needs neither, and one in an exported
/// component's own body needs the entry alone, where following the component's chains would
/// enter every function it runs for nothing. The same steps in the same order, only later or
/// not at all, give the same answers: each enters only functions not reached yet and changes
/// nothing a reached one holds, which is all [`Chains::runs_to`] reads, and the oracle is
/// built afresh the same way (`CheckCx::completes_oracle`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Exported {
    /// No exported component is a scope: no step.
    Done,
    /// Enter the exported components, then follow their chains.
    Enter,
    /// Follow the entered components' chains.
    Spread,
}

impl<'p> Prefix<'p> {
    fn new(
        cx: &'p CheckCx<'p, 'p>,
        calls: &'p Calls,
        contexts: &FxHashMap<FnId, Scope>,
        owned: FxHashSet<FnId>,
    ) -> Option<Self> {
        let completion = cx.completion()?;
        let proven_callbacks: FxHashSet<FnId> = calls
            .callbacks()
            .filter(|&(_, role, call)| {
                calls
                    .primitive(call)
                    .is_some_and(|call| call.proven && !call.spread && starts(role, call))
            })
            .map(|(function, _, _)| function)
            .collect();
        // Ruling RC: the exported components, entered once the module's own chains are
        // followed (their first chains stay the module's), only where one is a scope.
        let rendered = contexts
            .values()
            .any(|scope| matches!(scope, Scope::Component(Some(Premise::RenderedContext))));
        if rendered {
            completion.vouch_renders(&|group| cx.intrinsics().intact(group));
        }
        let roots = cx.solid_host().unproven.is_none();
        let chains = cx.completes_oracle(Build::Client, |oracle, ask| {
            let mut chains = Chains::new(calls);
            chains.enter(FnId::MODULE, None, completion, oracle, ask);
            chains.spread(calls, completion, oracle, ask, &|site| {
                accept(&proven_callbacks, &owned, site)
            });
            // Lane B item 2: the roots' callbacks the module's chains reach.
            if roots {
                chains.enter_roots(calls, completion, oracle, ask, &|site| {
                    accept(&proven_callbacks, &owned, site)
                });
            }
            chains
        });
        Some(Prefix {
            cx,
            calls,
            completion,
            chains,
            proven_callbacks,
            owned,
            roots,
            exported: if rendered {
                Exported::Enter
            } else {
                Exported::Done
            },
        })
    }

    /// The client build runs `function` on a chain and its own code up to the write at `span`
    /// with nothing before it that may complete abruptly.
    fn runs_to(
        &mut self,
        function: FnId,
        span: oxc_span::Span,
        component: &dyn Fn(NodeId) -> bool,
    ) -> bool {
        while self.exported != Exported::Done && !self.chains.reached(function) {
            let Prefix {
                cx,
                calls,
                completion,
                chains,
                proven_callbacks,
                owned,
                exported,
                roots,
            } = self;
            cx.completes_oracle(Build::Client, |oracle, ask| match exported {
                Exported::Enter => {
                    chains.enter_exported(calls, completion, oracle, ask, component, false);
                    *exported = Exported::Spread;
                }
                Exported::Spread => {
                    chains.spread(calls, completion, oracle, ask, &|site| {
                        accept(proven_callbacks, owned, site)
                    });
                    if *roots {
                        chains.enter_roots(calls, completion, oracle, ask, &|site| {
                            accept(proven_callbacks, owned, site)
                        });
                    }
                    *exported = Exported::Done;
                }
                Exported::Done => {}
            });
        }
        self.chains
            .runs_to(self.calls, self.completion, function, span)
    }

    /// Lane B item 2: the chain that reached `holder` (a local component) starts at a root's
    /// callback ([`Entry::Root`]), and the client build runs `function` to the write at `span`.
    fn root_entered(
        &mut self,
        holder: FnId,
        function: FnId,
        span: oxc_span::Span,
        component: &dyn Fn(NodeId) -> bool,
    ) -> bool {
        // The lazy steps taken until `function` is reached.
        let _ = self.runs_to(function, span, component);
        self.roots && self.chains.entry(holder) == Some(Entry::Root)
    }
}

/// The sites the chains follow: a callback given to anything but a proven Solid primitive that
/// runs it when called may never be called; `runWithOwner` runs its function only where the
/// site is certain, or where [`owner_write`] proves the owner the compute running (`owned`).
fn accept(proven_callbacks: &FxHashSet<FnId>, owned: &FxHashSet<FnId>, site: &Site) -> bool {
    match site.kind {
        SiteKind::Callback(role) if role != Role::Render => {
            proven_callbacks.contains(&site.to)
                && (role != Role::WithOwner || site.certain || owned.contains(&site.to))
        }
        _ => true,
    }
}

/// The callback in `role` runs when `call` is called (#105 round 4): a compute function Solid
/// computes at creation (`computes_at_creation`: `createMemo(fn)`, `createDeferred(fn)`, `createEffect(fn, fn)`,
/// `createRenderEffect(fn, fn)`), `createRoot(fn)`'s function, `runWithOwner(owner, fn)`'s
/// (certain only with a `null` owner: the site says), each with no options argument (a `lazy`
/// memo never runs until read; a throwing option, given or inherited, stops the call). Not an
/// effect's or a render effect's second half (it runs later, and not when the compute half
/// throws), nor a setter's function.
fn starts(role: Role, call: &PrimitiveCall) -> bool {
    match (role, call.primitive) {
        (Role::Compute, _) => computes_at_creation(call),
        (Role::Root, SolidPrimitive::CreateRoot) => call.arity == Some(1),
        (Role::WithOwner, SolidPrimitive::RunWithOwner) => call.arity == Some(2),
        _ => false,
    }
}

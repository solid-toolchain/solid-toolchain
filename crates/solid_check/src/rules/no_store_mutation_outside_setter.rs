//! `solid/no-store-mutation-outside-setter`: a write to a Solid store's read proxy where no
//! setter can be open (eslint-plugin-solid 0.20.1's rule of the same id, in its `v2` presets),
//! narrowed to what the facts prove.
//!
//! Solid 2.0.4's store proxy (`@solidjs/signals`, which `solid-js`'s browser entry
//! re-exports) accepts a write only while the store's family is in the open setter's write
//! scopes (`storeSetter` opens them for its callback, `inDraft`) or a projection's draft
//! operation runs (`writeOverride`). Anywhere else its `set`, `deleteProperty` and
//! `defineProperty` traps return `true` and do nothing; the development build warns
//! `STORE_WRITE_OUTSIDE_SETTER` once per property. Nothing throws, nothing updates.
//!
//! Every decision is a fact, and everything they leave open is silent:
//!
//! - **The host** (`Host::ask_redirects`, `CheckCx::module_build`): a project host (the CLI,
//!   the language server), whose own resolver the facts read, in a proven client build:
//!   `solid-js`'s server entry makes a store a plain object, where the write works. A compile
//!   host is silent: it infers the build from its output, and its bundler may resolve the
//!   server entry (`resolve.conditions`) or redirect `solid-js` (a plugin's `resolveId`).
//! - **The store** (`CheckCx::calls`, built with `CheckCx::solid_host`): the binding
//!   `Calls::tracked` says holds a store's proxy (`Tracked::Store`): the first element of a
//!   proven `createStore`/`createOptimisticStore` tuple, or a proven `createProjection`'s result.
//!   A proven call is the import binding itself (or a namespace member) of Solid 2.0.4, with no
//!   bundler alias the host forwarded and no redirect of the project's own resolver; nothing in
//!   an opaque module (`eval`, `with`, a classic script). Its root must be one Solid wraps (this
//!   rule's walk): a fresh object (no `__proto__` key) or array literal, or no seed (Solid
//!   starts from `{}`). Anything else may be `markRaw`'d, ingested by a shallow store or of an
//!   unwrappable class, and Solid serves it as is.
//! - **The write** (this rule's walk): an assignment (`=`, compound and logical), an update
//!   (`++`, `--`) or a `delete` whose target is a member of that binding itself, one level deep
//!   (`state.count = 1`, `state[key]++`, `delete state.flag`): the root is always the proxy.
//!   Deeper paths are not reported in a timer: below the root a value may be raw (`{ shallow:
//!   true }`, a `Date`, a `markRaw` value), where the write works. From the module body, a
//!   deeper static path is (`deep_proxy`): through the plain object literals of a
//!   `createStore` seed with no options, its setter never read, the store read only as such
//!   writes' roots and its declaration not exported, so nothing can have made a level raw.
//! - **The module body** (owner ruling O7: an ES module body never runs inside a setter; a
//!   projection's `writeOverride` is set only around its own draft operations, which run no
//!   user code): a write in the module's own code (`Calls::enclosing` is the module), after the
//!   call creating the store, proven to run by executes' module entry (a deeper path's at its
//!   root: each level's `get` reads an own data key of a plain literal and runs no user code):
//!   past earlier store writes (`Hazard::StoreWrite` in `completes`) and into a loop entered at
//!   once. A logical assignment only one level deep, where it provably writes
//!   (`writes_through`): a one-argument `createStore` over an object literal (not exported),
//!   the key seeded with a primitive literal that makes the operator write, the setter never
//!   referenced, no call through the store, every other reference a write root or a member
//!   read.
//! - **No setter can be open** (`Calls::when`, `Calls::sites`, executes): the write is in the
//!   own code of a global timer's callback the event loop enters (fact F1-Q,
//!   `Entry::Timer`, `solid_semantic::executes`), of a registration the rule reads among
//!   F1-T's (`Completion::registrations`): `setTimeout(cb)` or `setInterval(cb, 10)` as a
//!   whole statement directly in its function's body or the module's, the timer an unshadowed
//!   global, the delay a number literal up to 2^31 - 1, the callback written in place or
//!   (fact C4) a `const` function used nowhere but there and declared before it (`const tick
//!   = () => …; setTimeout(tick)`); no site of the module calls it, it may not reach itself
//!   (`Calls::reaches_itself`: a named function expression, `setTimeout(function tick() { …
//!   setState(() => tick()) })`, or a function expression in a module that reads
//!   `arguments`). A microtask's callback is an F1-Q entry too, but not reported (#83).
//!   The rule declares `Needs::executes(Build::Client)`: a write is reported only where executes proves it runs, its callback
//!   entered from the event loop where its registration runs and returns (S1, S3: a dead or
//!   unreached registration, a callback that throws first; a registration inside another
//!   entered callback, a timer's or a microtask's, counts). It opts in to ruling E's entry
//!   (`CheckCx::opt_in`, `Entries::exported_functions`): an exported function that is not component-shaped
//!   (neither `async` nor a generator, a plain binding never written, the module loaded) is
//!   invoked by some importer, after the module's own code completed. Only that its own code
//!   runs: the importer's context is unknown (a setter's or an effect's callback it calls
//!   from, its arguments, `this`), so executes judges that chain as if any: a parameter's
//!   member or a Solid primitive before the registration stops it (a memo, an effect or a root
//!   created inside an effect's callback throws in development), and no local component or
//!   compute function is followed out of it. The context does not matter to a write in the
//!   own code of a timer's callback, which the event loop runs. Import-cycle gap: a cycle
//!   calling a hoisted `export function` before the module's bindings are initialized throws
//!   in their temporal dead zone, before the registration: vacuous, the write never runs.
//!   **The timer runs its callback** (#274), F1-Q's conditions: fact F4
//!   (`Intrinsics::intact(Builtin::Timer)`, asked by F1-T, never intact where the module is
//!   opaque) answers that the module neither replaces nor cancels a timer, nor reaches the
//!   global object or code in a string: a timer given a string (`setTimeout("…clear" +
//!   "Timeout(i)")`), a `javascript:` URL, an inline handler, a canceller named anywhere.
//!   Kept from this rule's former scan (`solid_semantic::cancellers`), where F4 leaves the
//!   value to the premise but the route reaches a canceller, the global object or code: a
//!   computed member read whose key the module does not spell
//!   (`document["default" + "View"]["clear" + "Timeout"](i)`, `f["constr" + "uctor"]`), on
//!   anything but a store's proxy; a computed key of an object or a pattern (`const { [k]: w }
//!   = document`); `Reflect` (`Reflect.get(document, k)`); the enumerators `values`, `entries`,
//!   `getOwnPropertyDescriptor(s)` (`Object.values(document)[0]` is `location`).
//!
//!   **The event loop gets to it** (#274): a callback runs only once the current task and its
//!   microtasks end. A timer whose window may not end is silent (fact Starvation,
//!   `CheckCx::starvation`, `Starvation::starving`): a loop it does not prove ends, a `Set`'s
//!   or `Map`'s live iteration where the module may add, a cycle in the module's function graph
//!   (recursion, a microtask chain, a memo reading itself, a listener re-dispatching), a cycle
//!   with an asynchronous hop through a function stored where the graph does not follow it (an
//!   array element, a later assignment, a container, an argument: `const f = (g) =>
//!   queueMicrotask(() => g(g)); f(f)` included), production's flush re-run by a setter, an
//!   implicit call, a host loop (`MutationObserver`, `Proxy`, streams, `Atomics`). Its window
//!   (#329): the code that may run between its registration and its task, the registration's
//!   task and microtasks, and every other timer's code (a shorter delay); not code the
//!   dead-code fact proves never runs (`CheckCx::dead`, client build), not a native element's
//!   listener for a user's input only where the module never dispatches (the user's input
//!   before the timer is the premise, like a navigation), not the timer's own code after the
//!   write, not the module's code before a registration in its body. `for … of` over an array
//!   literal ends only where F4 vouches for `Array.prototype` (`Builtin::ArrayProto`).
//!
//!   The premise left is main's, named by the owner: the host's timers are native, and run
//!   their callbacks, where the module does not replace or cancel them (another module may),
//!   and **the page stays loaded** until they fire: a navigation the module spells
//!   (`location.href = "/x"`, `location.reload()`, `history.go(0)`) may unload it before the
//!   timer, or not, depending on the network, so it is not provable either way and the write
//!   is reported; likewise a modal dialog (`alert`) the user answers, and another module's code
//!   (an endless loop, a microtask chain it runs) is its own.
//!   A native event handler is never one: code may dispatch synchronously
//!   (`form.requestSubmit()`, `el.click()`) inside a setter's callback, where the handler's
//!   write lands, and the call facts do not know every such call.
//!
//!   An `async` function or a generator never counts (`FnInfo::deferred`): a generator's body
//!   runs when its iterator is resumed, wherever that is. A setter's callback, a
//!   projection's function, a draft parameter and every function a setter's callback may call
//!   are never one of these, so **the draft write stays silent**.
//! - **TypeScript** (`CheckCx::report_where_accepted`): Solid 2.0.4's `Store<T>` is `T`, so
//!   TypeScript accepts a write unless the user's types reject it (`readonly`, a missing key, a
//!   required key deleted). Reported at once where the coverage fact proves the file
//!   unchecked; elsewhere only where the type layer answers that TypeScript reports none of
//!   those codes at the target; with no type layer, nothing. Nothing in server-only code.
//!
//! No fix: where the write belongs (the setter, `reconcile`, a projection) is the author's
//! choice.
//!
//! Cost: the module's imports and the host first; then the call graph (once per module) and
//! its stores; only a module holding a store is walked, once, recording each store call's
//! root, each depth-one write to a bare identifier and the whole-statement calls; the
//! completion list's registrations (F4 asked there, one walk, shared); then, where a write is
//! in a registered timer's callback, executes with ruling E's entries, once (Starvation and the
//! canceller scan, one walk each, asked there only where the module holds a registration);
//! each candidate costs a binary search and constant-time lookups.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{ReferenceId, SymbolId};
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::Needs;
use solid_semantic::calls::{FnId, Scheduled, SolidPrimitive, Tracked, When};
use solid_semantic::executes::{Entries, Entry};
use solid_semantic::host::Build;

use crate::{Check, CheckCx};

pub struct NoStoreMutationOutsideSetter;

pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoStoreMutationOutsideSetter, crate::Presets::v2(2, 2));

const MESSAGE: &str = "this writes a Solid store's read proxy outside its setter: Solid 2 ignores the write (development warns `STORE_WRITE_OUTSIDE_SETTER`) and nothing updates. Write through the setter's draft instead: `setStore(s => { s.key = value })`";

/// What TypeScript reports when the user's types reject the write: a `readonly` property
/// (2540) or index signature (2542), a missing key (2339, 2551), an implicit `any` index
/// (7053), a `delete` of a `readonly` (2704) or required (2790) property.
const REJECTED: [u32; 7] = [2339, 2540, 2542, 2551, 2704, 2790, 7053];

impl Check for NoStoreMutationOutsideSetter {
    fn rule(&self) -> &'static str {
        "solid/no-store-mutation-outside-setter"
    }

    fn description(&self) -> &'static str {
        "a write to a Solid store's read proxy (`state.key = value`, `delete state.key`) in a client timer's callback or the module body, where no setter is open and Solid 2 ignores it (only where TypeScript accepts the write)"
    }

    fn needs(&self) -> Needs {
        // The coverage and rejection questions (`Ask::Checked`, `Ask::Rejected`); a write
        // reported only where executes proves it runs in the client build, its timer counted
        // as invoked where the registration runs (`CheckCx::vouch_invoked`).
        Needs::TYPES | Needs::COVERAGE | Needs::executes(Build::Client)
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        if !cx.imports().imports_solid(&[
            "createStore",
            "createOptimisticStore",
            "createProjection",
            "*",
        ]) {
            return;
        }
        // A compile host infers its build from its output and its bundler's resolver is
        // opaque (a plugin's `resolveId`, `resolve.conditions`): only a project host, whose
        // resolver the facts read, attests the client build.
        if cx.options.host.ask_redirects.is_none() || cx.module_build() != Ok(Build::Client) {
            return;
        }
        let calls = cx.calls();
        let stores: FxHashMap<NodeId, (SolidPrimitive, SymbolId)> = calls
            .primitive_calls()
            .filter(|(_, call)| call.proven && !call.spread)
            .filter_map(|(node, call)| {
                let symbol = call.getter.or(call.result)?;
                (calls.tracked(symbol) == Some(Tracked::Store))
                    .then_some((node, (call.primitive, symbol)))
            })
            .collect();
        if stores.is_empty() {
            return;
        }
        let symbols: FxHashSet<SymbolId> = stores.values().map(|(_, symbol)| *symbol).collect();
        let mut walk = Writes {
            cx,
            stores: &stores,
            symbols: &symbols,
            wrapped: FxHashMap::default(),
            literal: FxHashSet::default(),
            found: Vec::new(),
            statements: FxHashSet::default(),
            exported: 0,
            logical: None,
            write: (Span::default(), false),
            seeds: FxHashMap::default(),
            member_reads: FxHashSet::default(),
            called: FxHashSet::default(),
        };
        walk.visit_program(&cx.module.program);
        let Writes {
            wrapped,
            literal,
            found,
            statements,
            seeds,
            member_reads,
            called,
            ..
        } = walk;
        if found.is_empty() {
            return;
        }
        // The module body (owner ruling O7: an ES module body never runs inside a setter, and
        // no projection's draft operation runs user code): a write in its own code, after the
        // call creating the store (before it, the read throws in its temporal dead zone). The
        // executes filter keeps only a write it proves runs (`Entry::Module`).
        let closure = Closure::of(cx, &stores, &found);
        let module_writes: Vec<(Span, Span)> = found
            .iter()
            .filter(|write| {
                write.logical.is_none_or(|operator| {
                    write.path.is_none()
                        && writes_through(
                            cx,
                            &closure,
                            &seeds,
                            &member_reads,
                            &called,
                            write,
                            operator,
                        )
                }) && calls.enclosing(write.target.start) == FnId::MODULE
                    && wrapped
                        .get(&write.store)
                        .is_some_and(|created| created.end <= write.target.start)
                    && match &write.path {
                        None => true,
                        Some(path) => {
                            write.settled && deep_proxy(cx, &closure, &literal, write.store, path)
                        }
                    }
            })
            .map(|write| {
                // The trap runs once the whole write is evaluated: executes is asked there (the
                // key, the right-hand side, a compound's or logical's read before it). A deeper
                // path's write is a plain `=` of a primitive literal or a `delete` (nothing runs
                // but the chain's reads) and runs when its root does: each level's read is an own
                // data key of a plain object literal, which the proxy's `get` trap serves
                // without user code (no getter; no observer at module level), so it completes.
                let at = match write.path {
                    None => write.span,
                    Some(_) => write.root,
                };
                (write.target, at)
            })
            .collect();
        // The registrations the rule reads, among F1-T's (`Completion::registrations`): a
        // global `setTimeout` or `setInterval` given the callback and at most a number literal
        // delay up to 2^31 - 1, as a whole statement directly in its function's body or the
        // module's, the callback in place or declared before it; the callback the timer's
        // alone (`Calls::when`: written in place, or a `const` used nowhere else, fact C4).
        let Some(completion) = cx.completion() else {
            return;
        };
        let timers: FxHashSet<FnId> = completion
            .registrations()
            .iter()
            .filter(|registration| {
                let span = calls.get(registration.callback).span;
                registration.kind.task()
                    && registration.fires
                    && registration.arguments <= 2
                    && statements.contains(&registration.call)
                    && (span.end <= registration.call.start
                        || (registration.call.start <= span.start
                            && span.end <= registration.call.end))
                    && calls.when(registration.callback) == When::Scheduled(Scheduled::Timer)
                    && calls.sites(registration.callback).is_empty()
                    && !calls.reaches_itself(registration.callback)
            })
            .map(|registration| registration.callback)
            .collect();
        let timer_writes: Vec<(Span, Span, SymbolId)> = if timers.is_empty() {
            Vec::new()
        } else {
            found
                .iter()
                .filter(|write| {
                    write.path.is_none() && timers.contains(&calls.enclosing(write.target.start))
                })
                .map(|write| (write.target, write.span, write.store))
                .collect()
        };
        if module_writes.is_empty() && timer_writes.is_empty() {
            return;
        }
        if !timer_writes.is_empty() {
            // Fact F1-Q: a timer's callback is entered from the event loop where its
            // registration runs and returns (F1-T: F4 vouches for the timers), the code that may
            // run in its window ends (fact Starvation, per timer: #329) and nothing it shows may
            // cancel it. Ruling E: an exported function's own code is invoked by some importer;
            // only its timers' callbacks are reported, run by the event loop whatever the
            // importer's context (a setter it calls from included), so the premise is
            // context-free here. The module body's entry is the default one either way.
            cx.opt_in(Entries {
                exported_functions: true,
                // Ruling Mount: opt-in is its own PR (the J delta gate).
                mount: false,
            });
        }
        for (target, at) in module_writes {
            let diagnostic = cx.diagnostic(target, MESSAGE, Vec::new());
            cx.report_where_accepted_at(&REJECTED, target, at, diagnostic);
        }
        for (target, span, store) in timer_writes {
            if wrapped.contains_key(&store) && outside_every_setter(cx, &timers, target) {
                // Asked at the whole write: the trap runs once its value is evaluated.
                let diagnostic = cx.diagnostic(target, MESSAGE, Vec::new());
                cx.report_where_accepted_at(&REJECTED, target, span, diagnostic);
            }
        }
    }
}

/// Whether every level of `path` below `store`'s root is a proxy when a module-body write runs
/// (`store.a.b.value = 1`, `path` `["a", "b"]`): the store is a `createStore` over an object
/// literal and no options (no `shallow`), each key of the path names, once, a plain object
/// literal in that seed (`literal`: no spread, getter, unknown or `__proto__` key in any object
/// on the way), which Solid wraps when the proxy serves it. Nothing can have made a level raw or
/// replaced it: the setter is never read (no setter call, no `reconcile`), the store's every
/// reference is the root of one of the recorded writes (no `unwrap`, `markRaw`, alias or
/// export), and its declaration is not exported.
fn deep_proxy(
    cx: &CheckCx<'_, '_>,
    closure: &Closure,
    literal: &FxHashSet<(SymbolId, Vec<String>)>,
    store: SymbolId,
    path: &[String],
) -> bool {
    if !literal.contains(&(store, path.to_vec())) {
        return false;
    }
    let scoping = &cx.facts.scoping;
    // Each recorded write's root is one reference of the store: as many distinct roots as
    // references means no other.
    closure.setter_unread(cx, store)
        && closure.roots.get(&store).map_or(0, FxHashSet::len)
            == scoping.get_resolved_reference_ids(store).len()
}

/// What [`deep_proxy`] and [`writes_through`] read of each store, gathered once (review B5:
/// they gathered it per write): its setter, and the starts and references of the recorded
/// writes' roots.
struct Closure {
    /// Each store's setter binding (`None`: no setter is bound), for the stores created by a
    /// proven call the rule reads.
    setters: FxHashMap<SymbolId, Option<SymbolId>>,
    roots: FxHashMap<SymbolId, FxHashSet<u32>>,
    references: FxHashMap<SymbolId, FxHashSet<ReferenceId>>,
    /// Whether each store's every reference is a write's root or a member read, once asked
    /// ([`writes_through`]).
    read_only: std::cell::RefCell<FxHashMap<SymbolId, bool>>,
}

impl Closure {
    fn of(
        cx: &CheckCx<'_, '_>,
        stores: &FxHashMap<NodeId, (SolidPrimitive, SymbolId)>,
        found: &[Write],
    ) -> Closure {
        let mut setters = FxHashMap::default();
        for (node, call) in cx.calls().primitive_calls() {
            if let Some((_, symbol)) = stores.get(&node) {
                setters.entry(*symbol).or_insert(call.setter);
            }
        }
        let mut roots: FxHashMap<SymbolId, FxHashSet<u32>> = FxHashMap::default();
        let mut references: FxHashMap<SymbolId, FxHashSet<ReferenceId>> = FxHashMap::default();
        for write in found {
            roots
                .entry(write.store)
                .or_default()
                .insert(write.root.start);
            if let Some(reference) = write.reference {
                references.entry(write.store).or_default().insert(reference);
            }
        }
        Closure {
            setters,
            roots,
            references,
            read_only: std::cell::RefCell::default(),
        }
    }

    /// The store was created by a call the rule reads, and its setter (if bound) is never
    /// referenced.
    fn setter_unread(&self, cx: &CheckCx<'_, '_>, store: SymbolId) -> bool {
        self.setters.get(&store).is_some_and(|setter| {
            setter.is_none_or(|setter| {
                cx.facts
                    .scoping
                    .get_resolved_reference_ids(setter)
                    .is_empty()
            })
        })
    }
}

/// Whether the logical assignment `write` (`operator`: `||=`, `&&=`, `??=`) to a store's
/// top-level key in the module body writes: its read returns the seed's value, a literal whose
/// truthiness (or nullishness) makes the assignment write. The seed's value is what the proxy
/// serves where nothing can have changed it: a `createStore` over an object literal with no
/// options, the key a plain data property holding a primitive literal (`seeds`), the setter
/// never read (no setter call, no `reconcile`), every reference of the store a write's root
/// (each ignored: outside a setter) or a static member read that is no callee
/// (`member_reads`: it serves a value, never the raw root, and runs no user code; a call of a
/// member would run the seed's function with the proxy as `this`), its declaration not
/// exported.
fn writes_through(
    cx: &CheckCx<'_, '_>,
    closure: &Closure,
    seeds: &FxHashMap<(SymbolId, String), Seeded>,
    member_reads: &FxHashSet<ReferenceId>,
    called: &FxHashSet<SymbolId>,
    write: &Write,
    operator: AssignmentOperator,
) -> bool {
    let Some(key) = &write.key else {
        return false;
    };
    let Some(seeded) = seeds.get(&(write.store, key.clone())) else {
        return false;
    };
    let writes = match operator {
        AssignmentOperator::LogicalOr => !seeded.truthy,
        AssignmentOperator::LogicalAnd => seeded.truthy,
        AssignmentOperator::LogicalNullish => seeded.nullish,
        _ => false,
    };
    if !writes || called.contains(&write.store) {
        return false;
    }
    closure.setter_unread(cx, write.store)
        && *closure
            .read_only
            .borrow_mut()
            .entry(write.store)
            .or_insert_with(|| {
                let roots = closure.references.get(&write.store);
                cx.facts
                    .scoping
                    .get_resolved_reference_ids(write.store)
                    .iter()
                    .all(|reference| {
                        roots.is_some_and(|roots| roots.contains(reference))
                            || member_reads.contains(reference)
                    })
            })
}

/// A seed's top-level key holding a primitive literal: what a logical assignment reads.
struct Seeded {
    truthy: bool,
    nullish: bool,
}

/// The store's root expression in the call creating it: `createStore(value)`,
/// `createStore(fn, seed)`, `createProjection(fn, seed)`, `createOptimisticStore(value)` or
/// `(fn, seed)`; `None` when the seed is missing (Solid starts from a fresh `{}`).
fn root<'b, 'a>(
    primitive: SolidPrimitive,
    call: &'b CallExpression<'a>,
) -> Option<&'b Argument<'a>> {
    let first = call.arguments.first();
    let seed = match primitive {
        SolidPrimitive::CreateProjection => true,
        _ => first.is_none_or(|first| {
            first.as_expression().is_some_and(|first| {
                matches!(
                    first.get_inner_expression(),
                    Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                )
            })
        }),
    };
    if seed { call.arguments.get(1) } else { first }
}

/// Whether Solid wraps `root` in a proxy: a fresh array literal, or a fresh object literal
/// whose prototype is `Object.prototype` (no `__proto__` key). A value from elsewhere may be
/// `markRaw`'d, ingested by a shallow store or of an unwrappable class, and stays raw.
fn fresh(root: Option<&Argument<'_>>) -> bool {
    let Some(root) = root else {
        return true;
    };
    match root.as_expression().map(Expression::get_inner_expression) {
        Some(Expression::ArrayExpression(_)) => true,
        Some(Expression::ObjectExpression(object)) => {
            object.properties.iter().all(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    super::static_key(&property.key) != Some("__proto__")
                }
                _ => true,
            })
        }
        _ => false,
    }
}

/// Whether the write at `target` runs only where no setter and no projection draft is open
/// (see the module documentation): in the own code of one of the `timers`' callbacks, which
/// the event loop enters (fact F1-Q, `Entry::Timer`). A callback no chain reached is dropped
/// by the executes filter itself (`CheckCx::opted_entry` is then `None`, as when no filter
/// runs); one a chain reached must be the event loop's.
fn outside_every_setter(cx: &CheckCx<'_, '_>, timers: &FxHashSet<FnId>, target: Span) -> bool {
    let calls = cx.calls();
    let function = calls.enclosing(target.start);
    !calls.get(function).deferred
        && timers.contains(&function)
        && cx
            .opted_entry(function)
            .is_none_or(|entry| entry == Entry::Timer)
}

/// A write to a store binding: `store.key` (depth one, `path` `None`) or, from the module's
/// own code, a deeper static path (`store.a.b.key`, `path` `["a", "b"]`).
struct Write {
    /// The written member.
    target: Span,
    store: SymbolId,
    /// The store identifier the write's member chain starts from, and its reference.
    root: Span,
    reference: Option<ReferenceId>,
    /// The static keys between the root and the written member; `None` at depth one.
    path: Option<Vec<String>>,
    /// A logical assignment's operator (`||=`, `&&=`, `??=`): it may write nothing.
    logical: Option<AssignmentOperator>,
    /// The written key at depth one, when static.
    key: Option<String>,
    /// The whole write: the assignment, the update or the `delete`. The trap runs once
    /// everything in it is evaluated (the key, the right-hand side): executes is asked there.
    span: Span,
    /// A plain `=` whose right-hand side is a primitive literal, or a `delete`: nothing but the
    /// member chain's reads runs before the trap (a deeper path's only form).
    settled: bool,
}

/// The writes to a store binding: their targets' spans, in source order.
struct Writes<'s, 'c, 'x, 'a> {
    cx: &'x CheckCx<'c, 'a>,
    /// The proven store calls, with their binding.
    stores: &'s FxHashMap<NodeId, (SolidPrimitive, SymbolId)>,
    symbols: &'s FxHashSet<SymbolId>,
    /// The bindings whose root Solid provably wraps ([`fresh`]), with the span of the call
    /// creating it.
    wrapped: FxHashMap<SymbolId, Span>,
    /// The static key paths of a `createStore` seed (no options) that each name a plain object
    /// literal ([`literal_paths`]), for a binding whose declaration is not exported.
    literal: FxHashSet<(SymbolId, Vec<String>)>,
    found: Vec<Write>,
    /// The calls written as a whole expression statement directly in a function's body or the
    /// module's.
    statements: FxHashSet<Span>,
    /// Inside an `export` declaration.
    exported: u32,
    /// The target being recorded is a logical assignment's: its operator.
    logical: Option<AssignmentOperator>,
    /// The write being recorded ([`Write::span`], [`Write::settled`]).
    write: (Span, bool),
    /// The top-level keys of a `createStore` seed (an object literal, no options, its
    /// declaration not exported) holding a primitive literal, each in a plain object
    /// ([`seeded`]).
    seeds: FxHashMap<(SymbolId, String), Seeded>,
    /// The references of store identifiers read as a static member's object (`store.key`,
    /// `store["key"]`); a called member's object too, which `called` excludes.
    member_reads: FxHashSet<ReferenceId>,
    /// The stores one of whose members is called (`store.method()`).
    called: FxHashSet<SymbolId>,
}

/// Whether a written value is a primitive literal (TypeScript's wrappers aside): its
/// evaluation runs nothing.
fn settled_value(value: &Expression<'_>) -> bool {
    match value.get_inner_expression() {
        Expression::NumericLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        _ => false,
    }
}

/// Records in `out` each key of `object` holding a primitive literal, where `object` is plain
/// (only static-keyed `key: value` properties, no `__proto__` key) and the key is named once.
fn seeded(object: &ObjectExpression<'_>, out: &mut Vec<(String, Seeded)>) {
    let Some(keys) = plain_keys(object) else {
        return;
    };
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            continue;
        };
        let Some(key) = seed_property_key(&property.key) else {
            continue;
        };
        if keys.get(&key) != Some(&1) {
            continue;
        }
        let seeded = match property.value.get_inner_expression() {
            Expression::BooleanLiteral(value) => Seeded {
                truthy: value.value,
                nullish: false,
            },
            Expression::NullLiteral(_) => Seeded {
                truthy: false,
                nullish: true,
            },
            Expression::NumericLiteral(value) => Seeded {
                truthy: value.value != 0.0 && !value.value.is_nan(),
                nullish: false,
            },
            Expression::StringLiteral(value) => Seeded {
                truthy: !value.value.is_empty(),
                nullish: false,
            },
            // A template with no substitution is its one string (re-review of lane B: twin
            // `store-proven-misses`); a bigint is falsy at zero alone (`0n ||= 1n`).
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                let Some(cooked) = template.quasis.first().and_then(|quasi| quasi.value.cooked)
                else {
                    continue;
                };
                Seeded {
                    truthy: !cooked.is_empty(),
                    nullish: false,
                }
            }
            Expression::BigIntLiteral(value) => Seeded {
                truthy: value.value.as_str() != "0",
                nullish: false,
            },
            // A negated number or bigint literal (`-1`): `-` on a primitive runs no code.
            Expression::UnaryExpression(unary)
                if unary.operator == UnaryOperator::UnaryNegation =>
            {
                match unary.argument.get_inner_expression() {
                    Expression::NumericLiteral(value) => Seeded {
                        truthy: value.value != 0.0 && !value.value.is_nan(),
                        nullish: false,
                    },
                    Expression::BigIntLiteral(value) => Seeded {
                        truthy: value.value.as_str() != "0",
                        nullish: false,
                    },
                    _ => continue,
                }
            }
            _ => continue,
        };
        out.push((key.into_owned(), seeded));
    }
}

/// A seed property's key: [`super::static_key`]'s, or a number literal's, the key
/// JavaScript's `Number::toString` prints (`{ 0: v }` defines `"0"`; no conversion runs).
fn seed_property_key<'a>(key: &PropertyKey<'a>) -> Option<std::borrow::Cow<'a, str>> {
    match key {
        PropertyKey::StaticNumericLiteral(key) | PropertyKey::NumericLiteral(key) => Some(
            std::borrow::Cow::Owned(solid_semantic::static_value::format_number(key.value)),
        ),
        _ => super::static_key(key).map(std::borrow::Cow::Borrowed),
    }
}

/// How many times `object` names each key, where it is plain: only static-keyed `key: value`
/// properties (no spread, accessor, method shorthand, unknown computed key), no `__proto__`
/// key. One pass, one index (review B5: a key's count was a scan of the list per property).
fn plain_keys<'a>(
    object: &ObjectExpression<'a>,
) -> Option<FxHashMap<std::borrow::Cow<'a, str>, u32>> {
    let mut keys: FxHashMap<std::borrow::Cow<'a, str>, u32> = FxHashMap::default();
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return None;
        };
        let key = seed_property_key(&property.key)?;
        if key == "__proto__" {
            return None;
        }
        *keys.entry(key).or_default() += 1;
    }
    Some(keys)
}

/// Records in `out` every static key path from `object` that names a plain object literal or
/// a dense array literal ([`literal_value`]), each object on the way plain itself: only static-keyed `key: value` properties (no spread,
/// accessor, method shorthand, unknown computed key), no `__proto__` key; a key named twice
/// ends the path there.
fn literal_paths(
    object: &ObjectExpression<'_>,
    prefix: &mut Vec<String>,
    out: &mut Vec<Vec<String>>,
) {
    let Some(keys) = plain_keys(object) else {
        return;
    };
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            continue;
        };
        let Some(key) = seed_property_key(&property.key) else {
            continue;
        };
        if keys.get(&key) != Some(&1) {
            continue;
        }
        literal_value(&property.value, key.into_owned(), prefix, out);
    }
}

/// Records the path to `value` under `key` where it is a plain object literal ([`literal_paths`])
/// or a dense array literal (no hole, no spread: each element an own data property `"0"`,
/// `"1"`… of a fresh array Solid wraps, review 3 of lane B, F2), and the paths below it.
fn literal_value(
    value: &Expression<'_>,
    key: String,
    prefix: &mut Vec<String>,
    out: &mut Vec<Vec<String>>,
) {
    match value.get_inner_expression() {
        Expression::ObjectExpression(inner) => {
            prefix.push(key);
            out.push(prefix.clone());
            literal_paths(inner, prefix, out);
            prefix.pop();
        }
        Expression::ArrayExpression(array)
            if array.elements.iter().all(|element| {
                !matches!(
                    element,
                    ArrayExpressionElement::SpreadElement(_) | ArrayExpressionElement::Elision(_)
                )
            }) =>
        {
            prefix.push(key);
            out.push(prefix.clone());
            for (index, element) in array.elements.iter().enumerate() {
                solid_kernel::work::tick();
                if let Some(element) = element.as_expression() {
                    literal_value(element, index.to_string(), prefix, out);
                }
            }
            prefix.pop();
        }
        _ => {}
    }
}

impl Writes<'_, '_, '_, '_> {
    /// Records `member` when its member chain starts from a store binding itself (no
    /// TypeScript assertion, no optional chain, no call; parentheses are not kept by the parser
    /// and change nothing): depth one, or deeper through static keys.
    fn member(&mut self, member: &MemberExpression<'_>) {
        let mut path: Vec<String> = Vec::new();
        let mut current = member;
        loop {
            if current.optional() {
                return;
            }
            let object = match current {
                MemberExpression::StaticMemberExpression(member) => &member.object,
                MemberExpression::ComputedMemberExpression(member) => &member.object,
                MemberExpression::PrivateFieldExpression(_) => return,
            };
            if let Expression::Identifier(identifier) = object {
                if let Some(symbol) = self.symbol(object)
                    && self.symbols.contains(&symbol)
                {
                    path.reverse();
                    let key = solid_semantic::static_value::member_key(member)
                        .map(std::borrow::Cow::into_owned);
                    self.found.push(Write {
                        target: member.span(),
                        store: symbol,
                        root: identifier.span,
                        reference: identifier.reference_id.get(),
                        path: (!path.is_empty()).then_some(path),
                        logical: self.logical,
                        key,
                        span: self.write.0,
                        settled: self.write.1,
                    });
                }
                return;
            }
            let Some(inner) = object.as_member_expression() else {
                return;
            };
            // A key no conversion finds (`a.b`, `a["b"]`, `a[0]`: review 3 of lane B, F2).
            let Some(key) = solid_semantic::static_value::member_key(inner) else {
                return;
            };
            path.push(key.into_owned());
            current = inner;
        }
    }
    /// The binding a bare identifier reads.
    fn symbol(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        let Expression::Identifier(identifier) = expression else {
            return None;
        };
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id())
    }

    fn simple(&mut self, target: &SimpleAssignmentTarget<'_>) {
        if let Some(member) = target.as_member_expression() {
            self.member(member);
        }
    }

    /// Records the calls each statement list writes as a whole statement.
    fn statements(&mut self, statements: &[Statement<'_>]) {
        for statement in statements {
            if let Statement::ExpressionStatement(statement) = statement
                && let Expression::CallExpression(call) = statement.expression.without_parentheses()
            {
                self.statements.insert(call.span);
            }
        }
    }
}

impl<'a> Visit<'a> for Writes<'_, '_, '_, '_> {
    fn visit_program(&mut self, program: &Program<'a>) {
        self.statements(&program.body);
        walk::walk_program(self, program);
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        self.statements(&body.statements);
        walk::walk_function_body(self, body);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Some(&(primitive, symbol)) = self.stores.get(&call.node_id()) {
            let root = root(primitive, call);
            if fresh(root) {
                self.wrapped.insert(symbol, call.span);
            }
            if primitive == SolidPrimitive::CreateStore
                && call.arguments.len() == 1
                && self.exported == 0
                && let Some(Expression::ObjectExpression(seed)) = root
                    .and_then(Argument::as_expression)
                    .map(Expression::get_inner_expression)
            {
                let mut paths = Vec::new();
                literal_paths(seed, &mut Vec::new(), &mut paths);
                self.literal
                    .extend(paths.into_iter().map(|path| (symbol, path)));
                let mut keys = Vec::new();
                seeded(seed, &mut keys);
                self.seeds.extend(
                    keys.into_iter()
                        .map(|(key, seeded)| ((symbol, key), seeded)),
                );
            }
        }
        if let Some(member) = call.callee.get_inner_expression().as_member_expression()
            && let Some(symbol) = self.symbol(member.object())
            && self.symbols.contains(&symbol)
        {
            self.called.insert(symbol);
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        self.exported += 1;
        walk::walk_export_declaration(self, export);
        self.exported -= 1;
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        self.exported += 1;
        walk::walk_export_default_declaration(self, export);
        self.exported -= 1;
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if let Some(target) = assignment.left.as_simple_assignment_target() {
            self.logical = assignment
                .operator
                .is_logical()
                .then_some(assignment.operator);
            self.write = (
                assignment.span,
                assignment.operator == AssignmentOperator::Assign
                    && settled_value(&assignment.right),
            );
            self.simple(target);
            self.logical = None;
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(identifier) = &member.object
            && let Some(symbol) = self.symbol(&member.object)
            && self.symbols.contains(&symbol)
            && let Some(reference) = identifier.reference_id.get()
        {
            self.member_reads.insert(reference);
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if let Expression::Identifier(identifier) = &member.object
            && solid_semantic::static_value::computed_key(&member.expression).is_some()
            && let Some(symbol) = self.symbol(&member.object)
            && self.symbols.contains(&symbol)
            && let Some(reference) = identifier.reference_id.get()
        {
            self.member_reads.insert(reference);
        }
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        self.write = (update.span, false);
        self.simple(&update.argument);
        walk::walk_update_expression(self, update);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete
            && let Some(member) = unary.argument.as_member_expression()
        {
            // A `delete` evaluates its reference alone: the trap runs once the member's object
            // and key are, asked at the member itself.
            self.write = (member.span(), true);
            self.member(member);
        }
        walk::walk_unary_expression(self, unary);
    }
}

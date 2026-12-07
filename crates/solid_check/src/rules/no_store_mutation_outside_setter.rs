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
//!   Deeper paths are not reported: below the root a value may be raw (`{ shallow: true }`, a
//!   `Date`, a `markRaw` value), where the write works.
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
//!
//!   Or (ruling HI + OD, `handlers`) the write is in the own code of a native element's `onX`
//!   listener (`Entry::Listener`, `Executes::enter_listeners`), entered once executes proves
//!   the element's tag runs, where no draft of the store can be open when it runs: code may
//!   dispatch synchronously (`form.requestSubmit()`, `el.click()`) inside a setter's callback,
//!   where the listener's write lands (`solid_equiv`'s `store_writes_handlers.rs`, P-H3), so
//!   every setter call of the store passes a callback whose closure cannot dispatch, the store
//!   is never nested, its setter never escapes, and the module has no projection. The
//!   conditions are `handlers`'s documentation.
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
use oxc_semantic::SymbolId;
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::Needs;
use solid_semantic::calls::{FnId, Scheduled, SolidPrimitive, Tracked, When};
use solid_semantic::executes::{Entries, Entry};
use solid_semantic::host::Build;

use crate::{Check, CheckCx};

#[path = "no_store_mutation_outside_setter/handlers.rs"]
mod handlers;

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
        "a write to a Solid store's read proxy (`state.key = value`, `delete state.key`) in a client timer's callback or a native element's event listener, where no setter can be open and Solid 2 ignores it (only where TypeScript accepts the write)"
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
            wrapped: FxHashSet::default(),
            found: Vec::new(),
            statements: FxHashSet::default(),
        };
        walk.visit_program(&cx.module.program);
        let Writes {
            wrapped,
            found,
            statements,
            ..
        } = walk;
        if found.is_empty() {
            return;
        }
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
        let in_timer = found
            .iter()
            .any(|(target, _)| timers.contains(&calls.enclosing(target.start)));
        // Ruling HI + OD: the writes in a native listener no setter's draft can be open around
        // (`handlers`), for the stores Solid wraps.
        let wrapped_found: Vec<(Span, SymbolId)> = found
            .iter()
            .copied()
            .filter(|(_, store)| wrapped.contains(store))
            .collect();
        let listened = handlers::vouched(cx, &wrapped_found);
        if !in_timer && listened.is_none() {
            return;
        }
        let found: Vec<(Span, SymbolId, FnId)> = found
            .into_iter()
            .map(|(target, store)| (target, store, calls.enclosing(target.start)))
            .collect();
        // Fact F1-Q: a timer's callback is entered from the event loop where its registration
        // runs and returns (F1-T: F4 vouches for the timers), the code that may run in its
        // window ends (fact Starvation, per timer: #329) and nothing it shows may cancel it. Ruling E: an exported function's own
        // code is invoked by some importer; only its timers' callbacks are reported, run by
        // the event loop whatever the importer's context (a setter it calls from included), so
        // the premise is context-free here.
        cx.opt_in(Entries {
            exported_functions: true,
            // Ruling Mount: opt-in is its own PR (the J delta gate).
            mount: false,
        });
        // Ruling HI: the listeners, invoked once their element runs (the rule's own claim).
        if let Some(listened) = &listened {
            cx.vouch_listeners(&listened.listeners);
        }
        for (target, store, function) in found {
            if !wrapped.contains(&store) {
                continue;
            }
            let listener = listened
                .as_ref()
                .is_some_and(|listened| listened.writes.contains(&(function, store)))
                && cx.opted_entry(function) == Some(Entry::Listener);
            if listener || outside_every_setter(cx, &timers, target) {
                let diagnostic = cx.diagnostic(target, MESSAGE, Vec::new());
                cx.report_where_accepted(&REJECTED, target, diagnostic);
            }
        }
    }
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

/// The depth-one writes to a store binding: their targets' spans, in source order.
struct Writes<'s, 'c, 'x, 'a> {
    cx: &'x CheckCx<'c, 'a>,
    /// The proven store calls, with their binding.
    stores: &'s FxHashMap<NodeId, (SolidPrimitive, SymbolId)>,
    symbols: &'s FxHashSet<SymbolId>,
    /// The bindings whose root Solid provably wraps ([`fresh`]).
    wrapped: FxHashSet<SymbolId>,
    found: Vec<(Span, SymbolId)>,
    /// The calls written as a whole expression statement directly in a function's body or the
    /// module's.
    statements: FxHashSet<Span>,
}

impl Writes<'_, '_, '_, '_> {
    /// Records `member` when its object is a store binding itself (no TypeScript assertion, no
    /// optional chain; parentheses are not kept by the parser and change nothing).
    fn member(&mut self, member: &MemberExpression<'_>) {
        if member.optional() {
            return;
        }
        let object = match member {
            MemberExpression::StaticMemberExpression(member) => &member.object,
            MemberExpression::ComputedMemberExpression(member) => &member.object,
            MemberExpression::PrivateFieldExpression(_) => return,
        };
        if let Some(symbol) = self.symbol(object)
            && self.symbols.contains(&symbol)
        {
            self.found.push((member.span(), symbol));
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
        if let Some(&(primitive, symbol)) = self.stores.get(&call.node_id())
            && fresh(root(primitive, call))
        {
            self.wrapped.insert(symbol);
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if let Some(target) = assignment.left.as_simple_assignment_target() {
            self.simple(target);
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        self.simple(&update.argument);
        walk::walk_update_expression(self, update);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete
            && let Some(member) = unary.argument.as_member_expression()
        {
            self.member(member);
        }
        walk::walk_unary_expression(self, unary);
    }
}

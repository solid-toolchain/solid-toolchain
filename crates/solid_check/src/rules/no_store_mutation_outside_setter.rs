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
//!   own code of a global timer's callback, of a registration the rule reads
//!   (`Writes::registration`: `setTimeout(cb)` or `setInterval(cb, 10)` as a whole statement
//!   directly in its function's body or the module's, the timer an unshadowed global, the delay
//!   a number literal up to 2^31 - 1), the callback written in place or (fact C4) a `const`
//!   function used nowhere but there and declared before it (`const tick = () => …;
//!   setTimeout(tick)`); no site of the module calls it, it may not reach itself
//!   (`Calls::reaches_itself`: a named function expression, `setTimeout(function tick() { …
//!   setState(() => tick()) })`, or a function expression in a module that reads `arguments`).
//!   The rule declares `Needs::executes(Build::Client)` and vouches these registrations
//!   (`CheckCx::vouch_invoked`): a write is reported only where executes proves it runs, the
//!   callback invoked where its registration runs (S1, S3: a dead or unreached registration, a
//!   callback that throws first). It opts in to ruling E's entry
//!   (`Entries::exported_functions`): an exported function that is not component-shaped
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
//!   **The timer runs its callback** (#274). Fact F4 (`CheckCx::intrinsics`) answers whether
//!   the module may replace or cancel a timer, or reach the global object or code in a string
//!   (`Intrinsics::intact(Builtin::Timer)`, which an opaque module never is): a timer given
//!   a string (`setTimeout("…clear" + "Timeout(i)")`), a `javascript:` URL, an inline handler,
//!   a canceller named anywhere. The rule's callback needs nothing else of the built-ins: the
//!   registration is a global call and the host invokes the callback (F1 judges the steps
//!   before the write, with its own premises). Kept from the rule's own scan, where F4 leaves
//!   the value to the premise but the route reaches a canceller, the global object or code
//!   ([`Writes::decline`]): a computed member read whose key the module does not spell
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
//! its stores; F4 (one walk, shared); only a module holding a store is walked, once,
//! recording each store call's root, each depth-one write to a bare identifier, the
//! registrations and the declines (constant comparisons per name); Starvation (one walk and
//! linear graph tests, shared, asked only where a registration and F4 leave a candidate);
//! executes with the registrations vouched,
//! once (`Executes::find_vouched`); each candidate costs a binary search and constant-time
//! lookups.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::SymbolId;
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::Needs;
use solid_semantic::calls::{FnId, Scheduled, SolidPrimitive, Tracked, When};
use solid_semantic::executes::Entries;
use solid_semantic::host::Build;
use solid_semantic::intrinsics::Builtin;
use solid_semantic::starvation::Window;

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
        "a write to a Solid store's read proxy (`state.key = value`, `delete state.key`) in a client timer's callback, where no setter is open and Solid 2 ignores it (only where TypeScript accepts the write)"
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
            registered: Vec::new(),
            replaceable: false,
        };
        walk.visit_program(&cx.module.program);
        let Writes {
            wrapped,
            found,
            registered,
            replaceable,
            ..
        } = walk;
        if replaceable {
            return;
        }
        // The registrations whose callback is the timer's alone (`Calls::when`: written in
        // place, or a `const` used nowhere else, fact C4).
        let registered: Vec<(FnId, Span)> = registered
            .into_iter()
            .filter(|(function, _)| {
                calls.when(*function) == When::Scheduled(Scheduled::Timer)
                    && calls.sites(*function).is_empty()
                    && !calls.reaches_itself(*function)
            })
            .collect();
        if registered.is_empty() || found.is_empty() {
            return;
        }
        // The event loop gets to the callback: the code that may run between its registration
        // and its task ends (fact Starvation, its window), judged on the dead-code fact in the
        // client build, and F4 for an array literal's iterator.
        let dead = |span: Span| cx.dead(span, Build::Client);
        let arrays_intact = || cx.intrinsics().intact(Builtin::ArrayProto);
        let starving = cx.starvation().starving(
            calls,
            &Window {
                timers: &registered,
                dead: &dead,
                arrays_intact: &arrays_intact,
            },
        );
        let registered: Vec<(FnId, Span)> = registered
            .into_iter()
            .zip(starving)
            .filter_map(|(timer, starving)| (!starving).then_some(timer))
            .collect();
        if registered.is_empty() {
            return;
        }
        // F4: the module neither replaces nor cancels a timer, nor reaches the global object
        // or code in a string (never intact where it is opaque). Asked last, once a timer's
        // write may be reported: it only ever returns early, and its whole-module scan is the
        // rule's costliest question (a module with a store and no timer never pays it).
        if !cx.intrinsics().intact(Builtin::Timer) {
            return;
        }
        // Ruling E: an exported function's own code is invoked by some importer. Only its
        // timers' callbacks are reported, run by the event loop whatever the importer's
        // context (a setter it calls from included), so the premise is context-free here.
        cx.vouch_invoked(
            Entries {
                exported_functions: true,
            },
            &registered,
        );
        let timers: FxHashSet<FnId> = registered.iter().map(|(timer, _)| *timer).collect();
        for (target, store) in found {
            if wrapped.contains(&store) && outside_every_setter(cx, &timers, target) {
                let diagnostic = cx.diagnostic(target, MESSAGE, Vec::new());
                cx.report_where_accepted(&REJECTED, target, diagnostic);
            }
        }
    }
}

/// The timers whose registration the rule reads: present in every browser and worker (not
/// `requestAnimationFrame`, which a worker lacks, nor `requestIdleCallback`, which Safari
/// lacks: a read of either may throw, and the callback never runs).
const REGISTERS: [&str; 2] = ["setTimeout", "setInterval"];

/// Members that hand out an object's values or descriptors, where F4 leaves what they yield
/// to the premise: `Object.values(document)[0]` is `location` (its `assign` may navigate to a
/// `javascript:` URL), a descriptor's getter the global object.
const ENUMERATORS: [&str; 4] = [
    "values",
    "entries",
    "getOwnPropertyDescriptor",
    "getOwnPropertyDescriptors",
];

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
/// (see the module documentation): in the own code of one of the `timers`' callbacks.
fn outside_every_setter(cx: &CheckCx<'_, '_>, timers: &FxHashSet<FnId>, target: Span) -> bool {
    let calls = cx.calls();
    let function = calls.enclosing(target.start);
    !calls.get(function).deferred && timers.contains(&function)
}

/// The name a computed key spells: a string literal or a template with no substitution
/// (`Some(None)` for a number literal, or a string with a lone surrogate); `None` when the
/// module does not spell it.
fn spelled<'a>(key: &Expression<'a>) -> Option<Option<&'a str>> {
    match key.without_parentheses() {
        Expression::StringLiteral(key) => Some(key.value.as_str()),
        Expression::TemplateLiteral(key) if key.expressions.is_empty() => Some(
            key.quasis
                .first()
                .and_then(|quasi| quasi.value.cooked.as_ref())
                .and_then(|cooked| cooked.as_str()),
        ),
        Expression::NumericLiteral(_) => Some(None),
        _ => None,
    }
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
    /// The timer registrations the rule reads ([`Writes::registration`]): the callback and the
    /// call, in source order.
    registered: Vec<(FnId, Span)>,
    /// The module may reach a canceller, the global object or code where F4 leaves the
    /// value to the premise ([`Writes::decline`]).
    replaceable: bool,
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

    /// Records `call` when it is a registration the rule reads, all of these:
    /// - a whole expression statement directly in its function's body (or the module's);
    /// - not optional, its callee an unshadowed global `setTimeout` or `setInterval`
    ///   ([`REGISTERS`]);
    /// - its arguments the callback alone, or the callback and a number literal no greater than
    ///   2^31 - 1 (a delay the host does not wrap): evaluating them completes;
    /// - the callback a function literal written in place, or a binding read whose function
    ///   literal ends before the call (no temporal dead zone).
    fn registration(&mut self, call: &CallExpression<'_>) {
        if call.optional || !self.statements.contains(&call.span) {
            return;
        }
        let Expression::Identifier(callee) = call.callee.without_parentheses() else {
            return;
        };
        let scoping = &self.cx.facts.scoping;
        if !REGISTERS.contains(&callee.name.as_str())
            || callee
                .reference_id
                .get()
                .is_none_or(|reference| scoping.get_reference(reference).symbol_id().is_some())
        {
            return;
        }
        let (first, rest) = match call.arguments.as_slice() {
            [first] => (first, None),
            [first, delay] => (first, Some(delay)),
            _ => return,
        };
        // A delay the host takes as is: past 2^31 - 1 ms, its conversion to a 32-bit integer
        // wraps (`1e10` waits some 16 days).
        if rest.is_some_and(|delay| {
            !matches!(
                delay.as_expression().map(Expression::without_parentheses),
                Some(Expression::NumericLiteral(delay)) if delay.value <= 2_147_483_647.0
            )
        }) {
            return;
        }
        let calls = self.cx.calls();
        let function = match first.as_expression().map(Expression::without_parentheses) {
            Some(Expression::ArrowFunctionExpression(arrow)) => calls.function(arrow.node_id()),
            Some(Expression::FunctionExpression(function)) => calls.function(function.node_id()),
            Some(Expression::Identifier(identifier)) => identifier
                .reference_id
                .get()
                .and_then(|reference| scoping.get_reference(reference).symbol_id())
                .and_then(|symbol| calls.bound(symbol))
                .filter(|function| calls.get(*function).span.end <= call.span.start),
            _ => None,
        };
        if let Some(function) = function {
            self.registered.push((function, call.span));
        }
    }

    fn decline(&mut self) {
        self.replaceable = true;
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
        self.registration(call);
        walk::walk_call_expression(self, call);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        // `Reflect.get(document, k)`: a computed read F4 leaves to the premise.
        if identifier.name == "Reflect"
            && identifier.reference_id.get().is_some_and(|reference| {
                self.cx
                    .facts
                    .scoping
                    .get_reference(reference)
                    .symbol_id()
                    .is_none()
            })
        {
            self.decline();
        }
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if ENUMERATORS.contains(&member.property.name.as_str()) {
            self.decline();
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        // A key the module computes may name a canceller, the global object or
        // `constructor`; on a store's proxy, only a member of its seed (fact Starvation's
        // `ANY_NAME`).
        let store = self
            .symbol(&member.object)
            .is_some_and(|symbol| self.symbols.contains(&symbol));
        if spelled(&member.expression).is_none() && !store {
            self.decline();
        }
        walk::walk_computed_member_expression(self, member);
    }

    // A key the module computes (`const { [k]: w } = document`, `{ [Symbol.iterator]() {} }`).
    fn visit_property_key(&mut self, key: &PropertyKey<'a>) {
        let spelled = match key {
            PropertyKey::StaticIdentifier(_)
            | PropertyKey::StaticStringLiteral(_)
            | PropertyKey::StringLiteral(_)
            | PropertyKey::PrivateIdentifier(_)
            | PropertyKey::NumericLiteral(_) => true,
            PropertyKey::TemplateLiteral(template) => template.expressions.is_empty(),
            _ => false,
        };
        if !spelled {
            self.decline();
        }
        walk::walk_property_key(self, key);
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

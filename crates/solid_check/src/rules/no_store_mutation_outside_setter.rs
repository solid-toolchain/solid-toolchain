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
//!   microtasks end. A module whose code may not end is silent ([`Spin`]): any loop but a
//!   counted `for` (a `let`/`var` counter from a number literal, `<`/`<=` a literal up to
//!   2^32, `++` or `+= 1`, written nowhere else), a `for … in`, or a `for … of` over an array
//!   literal with no spread; a cycle in the module's function graph (a function's code holds
//!   another's: written in it, its binding read, a member or key of its name read, a getter of
//!   the computation it is the callback of read, a listener where the code dispatches an event)
//!   — recursion, a microtask chain, a memo reading itself, a listener re-dispatching; a
//!   setter (a signal's, a store's, a tuple held whole, `refresh`) read as a value, inside JSX,
//!   or in a function reachable from code Solid may re-run (a computation, an effect, a
//!   cleanup, a function whose run Calls does not decide): production's `flush` spins while
//!   the write keeps scheduling (development throws "Potential Infinite Loop"); a tuple
//!   primitive whose setter the module may hold unseen; an iterator's `next` or a `then`
//!   defined; a getter, a setter, `toString`, `valueOf`, `toJSON`, `toLocaleString` or
//!   `handleEvent` that reaches a call, `await`, `yield` or `try` (an implicit call, which the
//!   graph does not see, may re-enter it); `MutationObserver` named; `callee` read; `Proxy`
//!   named. Left to the premise: another module's code, and a function the module hands to
//!   unseen code that calls it back through a parameter (`const f = (g) =>
//!   queueMicrotask(() => g(g)); f(f)`), as F1 leaves a callee it does not see.
//!
//!   The premise left is main's, named by the owner: the host's timers are native, and run
//!   their callbacks, where the module does not replace or cancel them (another module may).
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
//! registrations, the declines (constant comparisons per name) and the function graph's edges
//! (a binary search per reference, `Calls::enclosing`); the graph's cycle test and its reach
//! from the re-run roots are linear in its edges; executes with the registrations vouched,
//! once (`Executes::find_vouched`); each candidate costs a binary search and constant-time
//! lookups.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::SymbolId;
use oxc_span::GetSpan;
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::Needs;
use solid_semantic::calls::{FnId, FunctionKind, Scheduled, SolidPrimitive, Tracked, When};
use solid_semantic::executes::Entries;
use solid_semantic::host::Build;
use solid_semantic::intrinsics::Builtin;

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
        // F4: the module neither replaces nor cancels a timer, nor reaches the global object
        // or code in a string (never intact where it is opaque).
        if !cx.intrinsics().intact(Builtin::Timer) {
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
            spin: Spin::new(cx),
        };
        walk.visit_program(&cx.module.program);
        let Writes {
            wrapped,
            found,
            registered,
            replaceable,
            spin,
            ..
        } = walk;
        if replaceable || spin.may_not_end(cx) {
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
        if registered.is_empty() {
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

/// Names whose function the host calls on its own (coercion, serialization, an event
/// listener object, a thenable's resolution): an implicit call the function graph does not
/// see, so such a function that may call again ([`Spin::active`]) may re-enter itself.
const IMPLICIT: [&str; 6] = [
    "toString",
    "valueOf",
    "toJSON",
    "toLocaleString",
    "handleEvent",
    "then",
];

/// Members that dispatch an event synchronously, running the module's listeners inside the
/// caller (a listener that dispatches again, or queues a microtask that does, never ends).
const DISPATCHES: [&str; 9] = [
    "dispatchEvent",
    "click",
    "focus",
    "blur",
    "requestSubmit",
    "reset",
    "showPopover",
    "hidePopover",
    "togglePopover",
];

/// A counted loop's largest bound: past it a float counter may stop growing (`2 ** 53 + 1`).
const COUNTED_BOUND: f64 = 4_294_967_296.0;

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

/// A name that runs the browser's observer of the DOM's mutations, whose callback a
/// microtask runs: one that mutates what it observes never lets a task run.
fn observer(name: &str) -> bool {
    name.contains("MutationObserver")
}

/// Whether the module's code may not end, starving the timer ([module documentation](self),
/// "The event loop gets to it"): the function graph and what the walk saw.
///
/// The graph's nodes: each of the module's functions ([`FnId::index`]), then
/// [`Spin::LISTENERS`] (every function an event dispatch may run), [`Spin::RENDERED`] (the
/// code JSX holds, which Solid's render effects re-run), [`Spin::ANY_NAME`] (every name node),
/// and one node per member name (every function defined under that name: a method, an
/// accessor, a key's or a prop's function).
struct Spin {
    /// The module's functions.
    functions: usize,
    edges: Vec<(u32, u32)>,
    names: FxHashMap<String, u32>,
    /// A loop that may not end, or another certain decline (`next`, `callee`, `Proxy`, a
    /// mutation observer, a setter held as a value).
    spins: bool,
    /// Per function: its own code holds a call, `new`, `await`, `yield`, a tagged template,
    /// `import()` or `try`.
    active: Vec<bool>,
    /// The functions the host may call implicitly: accessors and the [`IMPLICIT`] names.
    implicit: Vec<FnId>,
    /// The listeners: functions given to `addEventListener` or to an `on…` attribute or member.
    listeners: Vec<FnId>,
    /// The setters (a tuple primitive's setter or a tuple held whole).
    writers: FxHashSet<SymbolId>,
    /// Each setter read as a callee or exported: its function, and whether JSX holds it.
    writes: Vec<(FnId, bool)>,
    /// A tuple primitive's call whose setter the facts do not bind ([`Writes::declarator`]
    /// clears those whose pattern leaves it out).
    unbound: FxHashSet<NodeId>,
    /// A primitive's getter or result, with the functions it was given (its computations).
    computes: FxHashMap<SymbolId, Vec<FnId>>,
    /// Each read of a primitive's getter or result: from where, and whether JSX holds it.
    computed: Vec<(FnId, bool, SymbolId)>,
    /// Each primitive call's getter and result, by the call's node.
    primitives: FxHashMap<NodeId, [Option<SymbolId>; 2]>,
    /// Where an identifier is a call's callee, or an export's local name (by its start).
    callees: FxHashSet<u32>,
    /// A named function or class expression's own name, and any declaration's.
    named: FxHashMap<SymbolId, FnId>,
    /// The JSX depth of each function being walked (innermost last).
    jsx: Vec<u32>,
}

impl Spin {
    fn new(cx: &CheckCx<'_, '_>) -> Spin {
        let calls = cx.calls();
        let mut writers = FxHashSet::default();
        let mut unbound = FxHashSet::default();
        let mut computes: FxHashMap<SymbolId, Vec<FnId>> = FxHashMap::default();
        let mut primitives = FxHashMap::default();
        for (node, call) in calls.primitive_calls() {
            primitives.insert(node, [call.getter, call.result]);
            for symbol in [call.getter, call.result].into_iter().flatten() {
                computes
                    .entry(symbol)
                    .or_default()
                    .extend(call.literals.iter().map(|(_, function)| *function));
            }
            if call.primitive.returns_tuple() {
                writers.extend(call.setter);
                writers.extend(call.result);
                if call.setter.is_none() && call.result.is_none() {
                    unbound.insert(node);
                }
            }
        }
        let functions = calls.functions().len();
        Spin {
            functions,
            edges: Vec::new(),
            names: FxHashMap::default(),
            spins: false,
            active: vec![false; functions],
            implicit: Vec::new(),
            listeners: Vec::new(),
            writers,
            writes: Vec::new(),
            unbound,
            computes,
            computed: Vec::new(),
            primitives,
            callees: FxHashSet::default(),
            named: FxHashMap::default(),
            jsx: Vec::new(),
        }
    }

    const LISTENERS: usize = 0;
    const RENDERED: usize = 1;
    /// Every name node: a store's proxy read with a key the module does not spell reaches
    /// any method of its seed.
    const ANY_NAME: usize = 2;
    const SPECIAL: usize = 3;

    fn node(&self, function: FnId) -> u32 {
        function.index() as u32
    }

    fn special(&self, which: usize) -> u32 {
        (self.functions + which) as u32
    }

    fn name(&mut self, name: &str) -> u32 {
        let next = (self.functions + Self::SPECIAL + self.names.len()) as u32;
        *self.names.entry(name.to_owned()).or_insert(next)
    }

    fn in_jsx(&self) -> bool {
        self.jsx.last().is_some_and(|depth| *depth > 0)
    }

    /// An edge from `from`'s code to `to`, and from the re-run JSX code where JSX holds it.
    fn edge(&mut self, from: FnId, to: u32) {
        self.edges.push((self.node(from), to));
        if self.in_jsx() {
            self.edges.push((self.special(Self::RENDERED), to));
        }
    }

    fn define(&mut self, name: &str, function: FnId) {
        let node = self.name(name);
        self.edges.push((node, self.node(function)));
    }

    /// The answer, once the walk is done.
    fn may_not_end(mut self, cx: &CheckCx<'_, '_>) -> bool {
        if self.spins || !self.unbound.is_empty() {
            return true;
        }
        let calls = cx.calls();
        for (id, function) in calls.ids().zip(calls.functions()) {
            // A function written in another may run once it does (a microtask's callback
            // before any timer), but a timer's callback runs in a later task (a chain of
            // timers lets the reported one run) and a native handler at a dispatch (reached
            // from code that dispatches, through `LISTENERS`, or reads its binding).
            let when = calls.when(id);
            if let Some(parent) = function.parent
                && !matches!(when, When::Scheduled(Scheduled::Timer | Scheduled::Handler))
            {
                self.edges.push((self.node(parent), self.node(id)));
            }
            if when == When::Scheduled(Scheduled::Handler) {
                self.listeners.push(id);
            }
        }
        let listeners = self.special(Self::LISTENERS);
        for listener in std::mem::take(&mut self.listeners) {
            self.edges.push((listeners, self.node(listener)));
        }
        let computes = std::mem::take(&mut self.computes);
        for (from, jsx, symbol) in std::mem::take(&mut self.computed) {
            for &compute in computes.get(&symbol).map_or(&[][..], Vec::as_slice) {
                self.edges.push((self.node(from), self.node(compute)));
                if jsx {
                    self.edges
                        .push((self.special(Self::RENDERED), self.node(compute)));
                }
            }
        }
        let any_name = self.special(Self::ANY_NAME);
        let names: Vec<u32> = self.names.values().copied().collect();
        self.edges
            .extend(names.into_iter().map(|name| (any_name, name)));
        let nodes = self.functions + Self::SPECIAL + self.names.len();
        let mut next: Vec<Vec<u32>> = vec![Vec::new(); nodes];
        for &(from, to) in &self.edges {
            next[from as usize].push(to);
        }
        // A cycle: recursion, a microtask chain, a memo reading itself, a re-dispatch.
        if cyclic(&next) {
            return true;
        }
        // A setter reached from code Solid may re-run: every function but the module, those
        // that run only while their holder does, and the event loop's (timers, microtasks,
        // handlers: reached from the others' code only through an edge).
        let mut roots: Vec<u32> = vec![self.special(Self::RENDERED)];
        for (id, function) in calls.ids().zip(calls.functions()) {
            let rerun = match calls.when(id) {
                When::Now => false,
                When::Scheduled(Scheduled::Timer | Scheduled::Microtask | Scheduled::Handler) => {
                    false
                }
                When::Scheduled(_) | When::Unknown(_) => true,
            };
            if rerun && function.kind != FunctionKind::Module {
                roots.push(self.node(id));
            }
        }
        let rerun = reach(&next, roots);
        if self
            .writes
            .iter()
            .any(|(from, jsx)| *jsx || rerun[self.node(*from) as usize])
        {
            return true;
        }
        // An implicit call re-entering a function that may call again: one search back from
        // the functions that may call.
        let mut back: Vec<Vec<u32>> = vec![Vec::new(); nodes];
        for &(from, to) in &self.edges {
            back[to as usize].push(from);
        }
        let active: Vec<u32> = (0..self.functions)
            .filter(|&index| self.active[index])
            .map(|index| index as u32)
            .collect();
        let calling = reach(&back, active);
        self.implicit
            .iter()
            .any(|function| calling[self.node(*function) as usize])
    }
}

/// Whether the graph `next` (adjacency lists) has a cycle (a self-loop included): Kahn's
/// algorithm leaves a node unremoved.
fn cyclic(next: &[Vec<u32>]) -> bool {
    let mut incoming = vec![0u32; next.len()];
    for targets in next {
        for &to in targets {
            incoming[to as usize] += 1;
        }
    }
    let mut ready: Vec<usize> = (0..next.len()).filter(|&n| incoming[n] == 0).collect();
    let mut removed = 0;
    while let Some(node) = ready.pop() {
        removed += 1;
        for &to in &next[node] {
            incoming[to as usize] -= 1;
            if incoming[to as usize] == 0 {
                ready.push(to as usize);
            }
        }
    }
    removed < next.len()
}

/// The nodes `next` reaches from `roots` (the roots included).
fn reach(next: &[Vec<u32>], roots: Vec<u32>) -> Vec<bool> {
    let mut seen = vec![false; next.len()];
    let mut stack = roots;
    while let Some(node) = stack.pop() {
        if std::mem::replace(&mut seen[node as usize], true) {
            continue;
        }
        stack.extend(next[node as usize].iter().copied());
    }
    seen
}

/// Whether `for` is a counted loop: `for (let i = a; i < b; i++)` (`var`, `<=`, `++i`,
/// `i += 1`), `a` and `b` number literals, `b` at most [`COUNTED_BOUND`], and `i` written
/// nowhere but the update.
fn counted(cx: &CheckCx<'_, '_>, statement: &ForStatement<'_>) -> bool {
    let Some(ForStatementInit::VariableDeclaration(init)) = &statement.init else {
        return false;
    };
    if init.kind == VariableDeclarationKind::Const || init.declarations.len() != 1 {
        return false;
    }
    let declarator = &init.declarations[0];
    let BindingPattern::BindingIdentifier(counter) = &declarator.id else {
        return false;
    };
    let Some(symbol) = counter.symbol_id.get() else {
        return false;
    };
    if !matches!(
        declarator.init.as_ref().map(Expression::without_parentheses),
        Some(Expression::NumericLiteral(start)) if start.value.is_finite()
    ) {
        return false;
    }
    let is_counter = |expression: &Expression<'_>| {
        matches!(expression.without_parentheses(), Expression::Identifier(identifier)
            if identifier.reference_id.get().and_then(|reference| {
                cx.facts.scoping.get_reference(reference).symbol_id()
            }) == Some(symbol))
    };
    let bounded = matches!(
        statement.test.as_ref().map(Expression::without_parentheses),
        Some(Expression::BinaryExpression(test))
            if matches!(test.operator, BinaryOperator::LessThan | BinaryOperator::LessEqualThan)
                && is_counter(&test.left)
                && matches!(test.right.without_parentheses(),
                    Expression::NumericLiteral(bound) if bound.value <= COUNTED_BOUND)
    );
    let steps = match statement
        .update
        .as_ref()
        .map(Expression::without_parentheses)
    {
        Some(Expression::UpdateExpression(update)) => {
            update.operator == UpdateOperator::Increment
                && matches!(&update.argument, SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier)
                    if identifier.reference_id.get().and_then(|reference| {
                        cx.facts.scoping.get_reference(reference).symbol_id()
                    }) == Some(symbol))
        }
        Some(Expression::AssignmentExpression(update)) => {
            update.operator == AssignmentOperator::Addition
                && matches!(&update.left, AssignmentTarget::AssignmentTargetIdentifier(identifier)
                    if identifier.reference_id.get().and_then(|reference| {
                        cx.facts.scoping.get_reference(reference).symbol_id()
                    }) == Some(symbol))
                && matches!(update.right.without_parentheses(),
                    Expression::NumericLiteral(step) if step.value == 1.0)
        }
        _ => false,
    };
    let scoping = &cx.facts.scoping;
    bounded
        && steps
        && scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .filter(|reference| scoping.get_reference(**reference).is_write())
            .count()
            == 1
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
    /// Whether the module's code may not end ([`Spin`]).
    spin: Spin,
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

    /// The function whose own code holds `offset`.
    fn here(&self, offset: u32) -> FnId {
        self.cx.calls().enclosing(offset)
    }

    /// The function `expression` is: a function literal written in place, or a binding of one.
    fn function_of(&self, expression: &Expression<'_>) -> Option<FnId> {
        let calls = self.cx.calls();
        match expression.get_inner_expression() {
            Expression::ArrowFunctionExpression(arrow) => calls.function(arrow.node_id()),
            Expression::FunctionExpression(function) => calls.function(function.node_id()),
            Expression::ClassExpression(class) => calls.function(class.node_id()),
            expression => self
                .symbol(expression)
                .and_then(|symbol| self.bound(symbol)),
        }
    }

    fn bound(&self, symbol: SymbolId) -> Option<FnId> {
        self.cx
            .calls()
            .bound(symbol)
            .or_else(|| self.spin.named.get(&symbol).copied())
    }

    /// A function defined under the name `name` (a key, a method, a prop): reached by any
    /// read of a member so named; an iterator's `next` never lets a loop over it end, and the
    /// host may call an [`IMPLICIT`] one, or an accessor, on its own.
    fn define(&mut self, name: Option<&str>, function: Option<FnId>, accessor: bool) {
        let (Some(name), Some(function)) = (name, function) else {
            return;
        };
        if name == "next" {
            self.spin.spins = true;
        }
        if accessor || IMPLICIT.contains(&name) {
            self.spin.implicit.push(function);
        }
        self.spin.define(name, function);
    }

    /// A read of a member named `name` (a property, a destructuring key): it may run the
    /// functions defined so.
    fn read_name(&mut self, offset: u32, name: &str) {
        let from = self.here(offset);
        let node = self.spin.name(name);
        self.spin.edge(from, node);
    }

    /// A tuple primitive's call as the declarator's initializer whose pattern binds no
    /// setter (`const [count] = createSignal(0)`).
    fn declarator(&mut self, declarator: &VariableDeclarator<'_>) {
        let Some(Expression::CallExpression(call)) = declarator
            .init
            .as_ref()
            .map(Expression::get_inner_expression)
        else {
            return;
        };
        if let BindingPattern::ArrayPattern(pattern) = &declarator.id
            && pattern.elements.len() <= 1
            && pattern.rest.is_none()
        {
            self.spin.unbound.remove(&call.node_id());
        }
    }
}

impl<'a> Visit<'a> for Writes<'_, '_, '_, '_> {
    fn visit_program(&mut self, program: &Program<'a>) {
        self.statements(&program.body);
        self.spin.jsx.push(0);
        walk::walk_program(self, program);
        self.spin.jsx.pop();
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        self.statements(&body.statements);
        walk::walk_function_body(self, body);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if let (Some(id), Some(own)) = (&function.id, self.cx.calls().function(function.node_id()))
            && let Some(symbol) = id.symbol_id.get()
        {
            self.spin.named.insert(symbol, own);
        }
        self.spin.jsx.push(0);
        walk::walk_function(self, function, flags);
        self.spin.jsx.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.spin.jsx.push(0);
        walk::walk_arrow_function_expression(self, arrow);
        self.spin.jsx.pop();
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        if let (Some(id), Some(own)) = (&class.id, self.cx.calls().function(class.node_id()))
            && let Some(symbol) = id.symbol_id.get()
        {
            self.spin.named.insert(symbol, own);
        }
        walk::walk_class(self, class);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if let Some(depth) = self.spin.jsx.last_mut() {
            *depth += 1;
        }
        walk::walk_jsx_element(self, element);
        if let Some(depth) = self.spin.jsx.last_mut() {
            *depth -= 1;
        }
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        if let Some(depth) = self.spin.jsx.last_mut() {
            *depth += 1;
        }
        walk::walk_jsx_fragment(self, fragment);
        if let Some(depth) = self.spin.jsx.last_mut() {
            *depth -= 1;
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Some(&(primitive, symbol)) = self.stores.get(&call.node_id())
            && fresh(root(primitive, call))
        {
            self.wrapped.insert(symbol);
        }
        self.registration(call);
        let from = self.here(call.span.start);
        self.spin.active[from.index()] = true;
        match call.callee.without_parentheses() {
            Expression::Identifier(callee) => {
                self.spin.callees.insert(callee.span.start);
            }
            Expression::StaticMemberExpression(member) => {
                let name = member.property.name.as_str();
                if name == "refresh" {
                    self.spin.callees.insert(member.span.start);
                }
                if DISPATCHES.contains(&name) {
                    let listeners = self.spin.special(Spin::LISTENERS);
                    self.spin.edge(from, listeners);
                }
                if name == "addEventListener"
                    && let Some(listener) = call
                        .arguments
                        .get(1)
                        .and_then(Argument::as_expression)
                        .and_then(|listener| self.function_of(listener))
                {
                    self.spin.listeners.push(listener);
                }
            }
            _ => {}
        }
        // A computation given by name (`createMemo(compute)`): reading its getter may run it.
        if let Some(&bound) = self.spin.primitives.get(&call.node_id()) {
            let given: Vec<FnId> = call
                .arguments
                .iter()
                .filter_map(Argument::as_expression)
                .filter_map(|argument| self.function_of(argument))
                .collect();
            for symbol in bound.into_iter().flatten() {
                self.spin
                    .computes
                    .entry(symbol)
                    .or_default()
                    .extend(given.iter().copied());
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_new_expression(&mut self, expression: &NewExpression<'a>) {
        let from = self.here(expression.span.start);
        self.spin.active[from.index()] = true;
        walk::walk_new_expression(self, expression);
    }

    fn visit_await_expression(&mut self, expression: &AwaitExpression<'a>) {
        let from = self.here(expression.span.start);
        self.spin.active[from.index()] = true;
        walk::walk_await_expression(self, expression);
    }

    fn visit_yield_expression(&mut self, expression: &YieldExpression<'a>) {
        let from = self.here(expression.span.start);
        self.spin.active[from.index()] = true;
        walk::walk_yield_expression(self, expression);
    }

    fn visit_tagged_template_expression(&mut self, expression: &TaggedTemplateExpression<'a>) {
        let from = self.here(expression.span.start);
        self.spin.active[from.index()] = true;
        walk::walk_tagged_template_expression(self, expression);
    }

    fn visit_try_statement(&mut self, statement: &TryStatement<'a>) {
        let from = self.here(statement.span.start);
        self.spin.active[from.index()] = true;
        walk::walk_try_statement(self, statement);
    }

    fn visit_import_expression(&mut self, expression: &ImportExpression<'a>) {
        let from = self.here(expression.span.start);
        self.spin.active[from.index()] = true;
        walk::walk_import_expression(self, expression);
    }

    // Loops: only a counted `for`, a `for … in` and a `for … of` over an array literal with no
    // spread provably end.
    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.spin.spins = true;
        walk::walk_while_statement(self, statement);
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        self.spin.spins = true;
        walk::walk_do_while_statement(self, statement);
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        if !counted(self.cx, statement) {
            self.spin.spins = true;
        }
        walk::walk_for_statement(self, statement);
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        let literal = matches!(
            statement.right.get_inner_expression(),
            Expression::ArrayExpression(array)
                if array.elements.iter().all(|element| !matches!(element, ArrayExpressionElement::SpreadElement(_)))
        );
        if statement.r#await || !literal {
            self.spin.spins = true;
        }
        walk::walk_for_of_statement(self, statement);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        self.declarator(declarator);
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_export_named_declaration(&mut self, export: &ExportNamedDeclaration<'a>) {
        for specifier in &export.specifiers {
            if let ModuleExportName::IdentifierReference(local) = &specifier.local {
                self.spin.callees.insert(local.span.start);
            }
        }
        walk::walk_export_named_declaration(self, export);
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        if let ExportDefaultDeclarationKind::Identifier(local) = &export.declaration {
            self.spin.callees.insert(local.span.start);
        }
        walk::walk_export_default_declaration(self, export);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let name = identifier.name.as_str();
        let symbol = identifier
            .reference_id
            .get()
            .and_then(|reference| self.cx.facts.scoping.get_reference(reference).symbol_id());
        if symbol.is_none() {
            // `Reflect.get(document, k)`: a computed read F4 leaves to the premise.
            if name == "Reflect" {
                self.decline();
            }
            // A proxy's traps and a mutation observer's callback: calls the graph misses.
            if name == "Proxy" || observer(name) {
                self.spin.spins = true;
            }
        }
        let Some(symbol) = symbol else {
            return;
        };
        let from = self.here(identifier.span.start);
        if let Some(target) = self.bound(symbol) {
            let node = self.spin.node(target);
            self.spin.edge(from, node);
        }
        if self.spin.computes.contains_key(&symbol) || self.cx.calls().tracked(symbol).is_some() {
            let jsx = self.spin.in_jsx();
            self.spin.computed.push((from, jsx, symbol));
        }
        if self.spin.writers.contains(&symbol) || self.cx.imports().is_solid(symbol, "refresh") {
            if self.spin.callees.contains(&identifier.span.start) {
                let jsx = self.spin.in_jsx();
                self.spin.writes.push((from, jsx));
            } else {
                // Held as a value: anything may call it, a computation included.
                self.spin.spins = true;
            }
        }
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        let name = member.property.name.as_str();
        if ENUMERATORS.contains(&name) {
            self.decline();
        }
        if name == "callee" || observer(name) {
            self.spin.spins = true;
        }
        if name == "refresh" {
            if self.spin.callees.contains(&member.span.start) {
                let from = self.here(member.span.start);
                let jsx = self.spin.in_jsx();
                self.spin.writes.push((from, jsx));
            } else {
                self.spin.spins = true;
            }
        }
        self.read_name(member.span.start, name);
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        let store = self
            .symbol(&member.object)
            .is_some_and(|symbol| self.symbols.contains(&symbol));
        match spelled(&member.expression) {
            Some(Some(name)) => self.read_name(member.span.start, name),
            Some(None) => {}
            // A key the module computes may name anything: on a store's proxy, any method of
            // its seed; elsewhere a canceller, the global object or `constructor`.
            None if store => {
                let from = self.here(member.span.start);
                let any_name = self.spin.special(Spin::ANY_NAME);
                self.spin.edge(from, any_name);
            }
            None => self.decline(),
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

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        let function = self.function_of(&property.value);
        self.define(super::static_key(&property.key), function, false);
        walk::walk_object_property(self, property);
    }

    fn visit_object_method_property(&mut self, method: &ObjectMethodProperty<'a>) {
        let function = self.cx.calls().function(method.value.node_id());
        let accessor = method.kind != ObjectMethodKind::Method;
        self.define(super::static_key(&method.key), function, accessor);
        walk::walk_object_method_property(self, method);
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        let function = self.cx.calls().function(method.value.node_id());
        let accessor = matches!(
            method.kind,
            MethodDefinitionKind::Get | MethodDefinitionKind::Set
        );
        self.define(super::static_key(&method.key), function, accessor);
        walk::walk_method_definition(self, method);
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        let function = property
            .value
            .as_ref()
            .and_then(|value| self.function_of(value));
        self.define(super::static_key(&property.key), function, false);
        walk::walk_property_definition(self, property);
    }

    // Destructuring keys read their members.
    fn visit_binding_property(&mut self, property: &BindingProperty<'a>) {
        if let Some(name) = super::static_key(&property.key) {
            self.read_name(property.span.start, name);
        }
        walk::walk_binding_property(self, property);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.read_name(property.span.start, property.binding.name.as_str());
        walk::walk_assignment_target_property_identifier(self, property);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        property: &AssignmentTargetPropertyProperty<'a>,
    ) {
        if let Some(name) = super::static_key(&property.name) {
            self.read_name(property.span.start, name);
        }
        walk::walk_assignment_target_property_property(self, property);
    }

    // A function given to a JSX attribute: a prop the component reads by name, or a
    // listener (`on…`, any case).
    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        let name = match &attribute.name {
            JSXAttributeName::Identifier(name) => name.name.as_str(),
            JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
        };
        if let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
            && let Some(value) = container.expression.as_expression()
            && let Some(function) = self.function_of(value)
        {
            self.define(Some(name), Some(function), false);
            if name.len() > 2 && name[..2].eq_ignore_ascii_case("on") {
                self.spin.listeners.push(function);
            }
        }
        walk::walk_jsx_attribute(self, attribute);
    }

    // A function child: the component reads it as `children`.
    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        if let Some(value) = container.expression.as_expression()
            && let Some(function) = self.function_of(value)
        {
            self.define(Some("children"), Some(function), false);
        }
        walk::walk_jsx_expression_container(self, container);
    }

    fn visit_jsx_member_expression(&mut self, member: &JSXMemberExpression<'a>) {
        self.read_name(member.span.start, member.property.name.as_str());
        walk::walk_jsx_member_expression(self, member);
    }

    // A mutation observer named in a string (`window["Mutation" + "Observer"]` is F4's).
    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        if literal.value.as_str().is_some_and(observer) {
            self.spin.spins = true;
        }
    }

    // A listener assigned to an `on…` member (`el.onclick = …`, F4's when global).
    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if let Some(target) = assignment.left.as_simple_assignment_target() {
            self.simple(target);
        }
        if let AssignmentTarget::StaticMemberExpression(member) = &assignment.left
            && member.property.name.len() > 2
            && member.property.name[..2].eq_ignore_ascii_case("on")
            && let Some(listener) = self.function_of(&assignment.right)
        {
            self.spin.listeners.push(listener);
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

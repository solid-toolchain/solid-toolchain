//! Starvation ([`Starvation`], #274): whether the module's code may never end, so the event
//! loop never gets to a task it queued (a timer's callback, and later any F1 entry the host
//! runs in a task of its own).
//!
//! A task runs only once the current one and every microtask it queued end. The answer is
//! **silencing only**: [`Starvation::starving`] holds for a timer unless the code that may run
//! in its window provably ends, and a reader that needs the timer's task declines wherever it
//! holds. [`Starvation::may_starve`] is the module-wide answer (any site, anywhere).
//!
//! **The window** (#329): the code that may run between a timer's registration and its task.
//! What starves counts only there:
//!
//! - **Its task and its microtasks.** For a registration in the module's body, keep its
//!   top-level statement and the code after it. Earlier statements completed before the
//!   registration ran, but an enclosing expression in the same statement can still run.
//!   For a registration in a function, keep all of the module's code and every function that
//!   may be on the stack at registration, including a user's listener holding the call.
//! - **The free roots**: whatever Solid, the host or another module may run after it, each
//!   once it may exist: a function another module may run (it escapes, a foreign component's
//!   props hold it) at once; any other function `Calls::when` does not keep to its holder's run
//!   (a microtask's callback, a computation, an effect, a cleanup, a native handler for an event
//!   the host may fire) once the code creating it may run (reached from the module, its cut
//!   aside: a microtask queued before the registration runs after it); `RENDERED`.
//! - **The other timers' code**: every timer's callback (`setTimeout`, `setInterval`,
//!   `requestAnimationFrame`, `requestIdleCallback`: [`Scheduled::Timer`]) may run before the
//!   reported one (a shorter delay), and each function held in it with it. Each is labelled
//!   with the outermost timer holding it; a site only the reported timer's own label reaches
//!   (its own code, after its write: what precedes the write is executes' to prove; a timer or
//!   microtask it queues) does not count for it. A node keeps at most two labels, enough to
//!   tell "only this one" apart, so the search is linear.
//! - **Not**: code proven never to run (the reader's dead-code fact: no edge from or to it, no
//!   site in it); a native element's listener for a user's input only ([`USER_EVENTS`]: the
//!   user's input before the timer is not provable either way, like a dialog the user answers,
//!   the premise), reached only where the module dispatches (any read of a dispatching member:
//!   `click`, `dispatchEvent`, `requestSubmit`, `execCommand`, …; Solid's delegated `$$click`;
//!   a computed key the module does not spell), and what only it runs; a function every run of
//!   which is a synchronous site of the module (`When::Now`, `Unrun::Caller`), unless code in
//!   the window reaches the site.
//!
//! Each shape's place (**where** it is judged):
//!
//! - a loop, a live iteration (with an adder that may run at all), recursion and a cycle the
//!   graph follows, a cycle through the escaped node with a hop: where the code runs, in the
//!   window;
//! - a decline that holds once its code ran, whenever what it made is used later (a host loop
//!   named: `Proxy`'s traps run at any access, `MutationObserver`'s callback is a microtask
//!   after any mutation; `next` or `then` defined, or an implicit call re-entering: the host
//!   iterates or resolves the object whenever; a setter held as a value: any later caller, a
//!   computation included; `callee`; a key the module does not spell; a tuple's setter the
//!   facts do not bind): where the code making it runs, before the registration too (no cut),
//!   in the window otherwise;
//! - production's flush re-run by a setter: wherever its code may run at all (a computation
//!   created before the registration re-runs after it). A setter given as a native element's
//!   listener (`onClick={setOpen}`) is no value held: the host calls it at a dispatch, from no
//!   computation, so it counts only where code Solid re-runs dispatches.
//!
//! **What starves**:
//!
//! - **A loop that may not end**: any loop but a counted `for` (a `let`/`var` counter from a
//!   number literal, `<`/`<=` a literal up to 2^32, `++` or `+= 1`, written nowhere else), a
//!   `for … in`, or a `for … of` over an array literal with no spread where `Array.prototype` is
//!   intact (F4: its iterator is the realm's own; asked at the question); `for await`.
//! - **A loop with no loop syntax**: a `Set`'s or a `Map`'s live iteration (its `forEach`
//!   visits what its callback adds: `s.forEach(v => { s.delete(v); s.add(v); })`), with a
//!   callback, while the module may add to one: a member `forEach` read, `from` called with a
//!   mapper (`Array.from(s, f)`), an iterator's `keys()`/`values()`/`entries()` (its helpers
//!   are lazy), or `Iterator` named; together with a member `add` or `set` read, a string
//!   `"add"`/`"set"`, a computed member with a key the module does not spell, or `Reflect`
//!   named. Any receiver: the module does not prove two receivers differ.
//! - **A cycle in the function graph** (below) that does not pass through the escaped node:
//!   recursion, a microtask chain, a memo reading itself, a listener re-dispatching.
//! - **A cycle through the escaped node** whose strongly connected component holds a function
//!   with an asynchronous hop (`await`, `async`, a `try`, `queueMicrotask` named, a member
//!   `then`/`catch`/`finally` read, `Promise` named): a function stored where the graph does
//!   not follow it, read back where the graph cannot resolve it. Synchronous recursion alone
//!   through it overflows the stack and throws, ending the task; only an asynchronous hop (or
//!   a catch that retries) keeps it going without a stack.
//! - **Production's flush re-run**: a setter (a signal's, a store's, a tuple held whole,
//!   `refresh`) read as a value, inside JSX, or in a function the graph reaches from code Solid
//!   may re-run (a computation, an effect, a cleanup, a function whose run `Calls` does not
//!   decide; through the escaped node too): the flush spins while the write keeps scheduling
//!   (development throws "Potential Infinite Loop"); a tuple primitive whose setter the module
//!   may hold unseen (not one bound by name, `let [n, setN] = createSignal(0)` given no
//!   function: every read of `setN` is the setter's).
//! - **An implicit call**: an iterator's `next` or a `then` defined; a getter, a setter,
//!   `toString`, `valueOf`, `toJSON`, `toLocaleString` or `handleEvent` that reaches a call,
//!   `await`, `yield` or `try` (the host calls it on its own, which the graph does not see).
//! - **A host loop the graph does not see**: `MutationObserver` named (its callback is a
//!   microtask), `Proxy` named (its traps), `callee` read, a stream named (`ReadableStream`,
//!   `WritableStream`, `TransformStream`: the host pulls their callbacks through promises),
//!   `Atomics` named (`Atomics.wait` blocks a worker); a key of an object or a class the module
//!   does not spell (it may define `next` or `then`).
//!
//! **The function graph.** Nodes: each of the module's functions (`FnId::index`), then four
//! special ones, and one per member name. An edge `a → b` says `a`'s code may run `b`:
//!
//! - `b` written in `a` (but a timer's callback or a native handler: they run in a later task;
//!   and a function declaration or a plain binding's initializer, never written: it runs only
//!   through its binding's reads, or it escapes and is a root);
//! - `b`'s binding read in `a` (a plain binding, `Calls::bound`, or a declaration's or a
//!   named function expression's own name, never written);
//! - a member named `n` read in `a` (static, spelled computed, a destructuring key, a JSX
//!   member): every function defined under `n` (an object's or a class's member, a JSX
//!   attribute's function, a function assigned to a member `x.n = f`, `x["n"] = f`);
//! - the getter or result of a computation read in `a`: the computation's functions;
//! - a dispatching member read in `a` (`dispatchEvent`, `click`, `execCommand`, `$$click`, …;
//!   or a key `a` does not spell): `LISTENERS`, every listener;
//! - JSX in `a`: `RENDERED` holds the same edges (Solid's render effects re-run that code);
//! - a computed member read in `a` with a key the module does not spell (or an enumerator,
//!   `Object.values`, or `Reflect`): `ANY_NAME`, every member name.
//!
//! **The escaped node** (`ESCAPED`, #274 B1): a function the module stores other than where
//! the graph follows it gets an edge from it: an array element, an assignment's right side
//! (`f = …`, `box.f = …`, `k[0] = …`), an argument (`q.push(f)`, `m.set("k", f)`, `f(f)`), a
//! default, a return value; a function literal is followed only as a plain binding's
//! initializer, a declaration, or a member defined by a name the module spells. A binding of a
//! function read other than as a callee (`f(f)`, `[f]`, `x = f`) escapes it too. Every read the
//! graph cannot resolve has an edge to it: a call or `new` of a binding that holds no function
//! the graph knows (a destructured element, a parameter, a `let` written later, a global the
//! module assigns), such a binding given as an argument, any argument the graph does not
//! follow (a member read, a call's result, a literal holding functions), a function's
//! `call`/`apply`/`bind` on a receiver the graph does not follow (`g.call(null, g)`), any
//! computed member read (`fs[0]`, `g["f"]`), a callee that is not a name or a member
//! (`g()()`, `m.get("k")()`); every member name, where the module may define one under a name
//! it does not spell (`o[k] = f`, `Object.assign`, `defineProperty`, `fromEntries`, a member
//! target in a destructuring, `Reflect`); a member name defined by a value the graph does not
//! follow (`{ f: g }`), and a listener the graph does not follow. A function only Solid or the
//! host runs in its role (`When::Scheduled`: a timer's or a microtask's callback, a native
//! handler, a computation) never gets an edge from it: no code of the module reads it back.
//!
//! At the question, the graph drops the edges from and to a function proven never to run, every
//! edge into a timer's callback (it runs in a task of its own, so a chain through it lets the
//! other tasks run: no cycle that starves), and every edge into a user's listener but
//! `LISTENERS`'.
//!
//! Not seen, the premise: another module's code (an import's function may call back anything
//! it is given), and the host's own scheduling (a task source the host prefers forever, a
//! modal dialog the user never answers, a navigation before the timer fires).
//!
//! Cost: one walk (a binary search per reference, `Calls::enclosing`); at the question, the
//! dead-code fact once per function and per site, then the graph's strongly connected
//! components, the escaped node's component, its reach from the re-run roots, and the window's
//! searches (the roots' reach, the cut's, the labels' with at most two per node), each linear
//! in its edges; then constant work per timer.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::Imports;
use crate::calls::{Calls, FnId, FunctionKind, Scheduled, Unrun, When};

/// Whether the module's code may never end ([module documentation](self)).
#[derive(Debug)]
pub struct Starvation {
    /// `None`: a module the facts do not walk.
    found: Option<Box<Found>>,
}

/// What [`Starvation::starving`] asks about: the timers whose window is judged, and the facts
/// that narrow it.
pub struct Window<'w> {
    /// Each registration's callback and call span. The call may be inside an expression.
    /// The own-code exemption is for callbacks only their timer registration runs
    /// ([`When::Scheduled`]`(`[`Scheduled::Timer`]`)`).
    pub timers: &'w [(FnId, Span)],
    /// Whether the node at a span is proven never to run (the dead-code fact, in the build the
    /// reader judges); `false` claims nothing.
    pub dead: &'w dyn Fn(Span) -> bool,
    /// Whether `Array.prototype` (its iterator included) is intact (F4,
    /// `Builtin::ArrayProto`): asked only where a `for … of` over an array literal is in a
    /// window.
    pub arrays_intact: &'w dyn Fn() -> bool,
}

impl Starvation {
    /// One walk of `program` with its call graph; the graph's tests run at the question.
    pub fn find(
        program: &Program<'_>,
        scoping: &Scoping,
        calls: &Calls,
        imports: &Imports,
    ) -> Starvation {
        let mut walk = Walk {
            scoping,
            calls,
            imports,
            graph: Graph::new(calls),
        };
        walk.visit_program(program);
        Starvation {
            found: Some(Box::new(walk.graph.finish(calls, program))),
        }
    }

    /// For a module the facts do not walk: it may starve.
    pub fn unknown() -> Starvation {
        Starvation { found: None }
    }

    /// Whether any of the module's code may never end, wherever it is and whether it runs at
    /// all (no window): silencing only, false where the module provably ends.
    pub fn may_starve(&self) -> bool {
        match &self.found {
            Some(found) => found.module_wide(),
            None => true,
        }
    }

    /// Per timer of `window`, in order: whether the code that may run between its registration
    /// and its task (its window, [module documentation](self)) may never end, so the event loop
    /// may never get to it. Silencing only: `false` where every such code provably ends.
    pub fn starving(&self, calls: &Calls, window: &Window<'_>) -> Vec<bool> {
        match &self.found {
            Some(found) => found.starving(calls, window),
            None => vec![true; window.timers.len()],
        }
    }
}

/// Names whose function the host calls on its own (coercion, serialization, an event
/// listener object, a thenable's resolution): an implicit call the function graph does not
/// see, so such a function that may call again (`Graph::active`) may re-enter itself.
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

/// The events only a user's input fires on a native element (the host never fires them on its
/// own, unlike `load`, `error`, `focus`, `scroll`, `input` from autofill, or a pointer's
/// `mouseover` when the layout moves under it); code fires them through a dispatching member
/// (`click()`, `dispatchEvent`, `requestSubmit()`), which reaches [`Graph::LISTENERS`].
const USER_EVENTS: [&str; 20] = [
    "click",
    "dblclick",
    "auxclick",
    "contextmenu",
    "mousedown",
    "mouseup",
    "pointerdown",
    "pointerup",
    "keydown",
    "keyup",
    "keypress",
    "submit",
    "wheel",
    "touchstart",
    "touchend",
    "dragstart",
    "drop",
    "copy",
    "cut",
    "paste",
];

/// Members that hand out an object's values or descriptors: what they yield may be any
/// member's function.
const ENUMERATORS: [&str; 4] = [
    "values",
    "entries",
    "getOwnPropertyDescriptor",
    "getOwnPropertyDescriptors",
];

/// Members that define members under names the module may not spell.
const REFLECTIVE: [&str; 9] = [
    "assign",
    "defineProperty",
    "defineProperties",
    "setPrototypeOf",
    "create",
    "fromEntries",
    "groupBy",
    "__defineGetter__",
    "__defineSetter__",
];

/// Globals whose host code loops on the module's callbacks where the graph does not see it.
const HOST_LOOPS: [&str; 5] = [
    "Proxy",
    "ReadableStream",
    "WritableStream",
    "TransformStream",
    "Atomics",
];

/// Members that queue a promise reaction (a microtask).
const REACTIONS: [&str; 4] = ["then", "catch", "finally", "queueMicrotask"];

/// A counted loop's largest bound: past it a float counter may stop growing (`2 ** 53 + 1`).
const COUNTED_BOUND: f64 = 4_294_967_296.0;

/// A name that runs the browser's observer of the DOM's mutations, whose callback a
/// microtask runs: one that mutates what it observes never lets a task run.
fn observer(name: &str) -> bool {
    name.contains("MutationObserver")
}

fn static_key<'a>(key: &PropertyKey<'a>) -> Option<&'a str> {
    match key {
        PropertyKey::StaticIdentifier(key) => Some(key.name.as_str()),
        PropertyKey::StaticStringLiteral(key) | PropertyKey::StringLiteral(key) => {
            key.value.as_str()
        }
        _ => None,
    }
}

/// The name a computed key spells: a string literal or a template with no substitution, a
/// number literal's text (`Some(None)` for a string with a lone surrogate, or a number past
/// what the graph names); `None` when the module does not spell it.
fn spelled<'a>(key: &Expression<'a>) -> Option<Option<String>> {
    match key.without_parentheses() {
        Expression::StringLiteral(key) => Some(key.value.as_str().map(str::to_owned)),
        Expression::TemplateLiteral(key) if key.expressions.is_empty() => Some(
            key.quasis
                .first()
                .and_then(|quasi| quasi.value.cooked.as_ref())
                .and_then(|cooked| cooked.as_str())
                .map(str::to_owned),
        ),
        Expression::NumericLiteral(key)
            if key.value.fract() == 0.0 && (0.0..COUNTED_BOUND).contains(&key.value) =>
        {
            Some(Some(format!("{}", key.value as u64)))
        }
        Expression::NumericLiteral(_) => Some(None),
        _ => None,
    }
}

/// A primitive literal: it holds no function.
fn primitive(expression: &Expression<'_>) -> bool {
    match expression.get_inner_expression() {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::RegExpLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        _ => false,
    }
}

/// A literal that holds no function at any depth: a primitive, an array or an object literal
/// of such (no spread, no computed key, no method or accessor).
fn inert(expression: &Expression<'_>) -> bool {
    match expression.get_inner_expression() {
        Expression::ArrayExpression(array) => array.elements.iter().all(|element| match element {
            ArrayExpressionElement::SpreadElement(_) => false,
            ArrayExpressionElement::Elision(_) => true,
            element => inert(element.to_expression()),
        }),
        Expression::ObjectExpression(object) => {
            object.properties.iter().all(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    static_key(&property.key).is_some() && inert(&property.value)
                }
                _ => false,
            })
        }
        expression => primitive(expression),
    }
}

/// The graph and what the walk saw.
struct Graph {
    /// The module's functions.
    functions: usize,
    /// Each edge: from, to, and where the code taking it starts (the module's own code is cut
    /// there by a registration in it; [`NOWHERE`] elsewhere).
    edges: Vec<(u32, u32, u32)>,
    names: FxHashMap<String, u32>,
    /// Where the walk is: the start of the node whose code [`Walk::here`] last asked about.
    at: u32,
    /// Each loop that may not end: the function whose own code holds it, and its start.
    loops: Vec<(u32, u32)>,
    /// Each `for … of` over an array literal with no spread: it ends where `Array.prototype`'s
    /// iterator is the realm's own (F4).
    arrays: Vec<(u32, u32)>,
    /// Each certain decline once the code making it ran, whenever what it made is used later
    /// (`next`, `callee`, a host loop, a mutation observer, a setter held as a value, a tuple's
    /// setter the facts do not bind): the function whose own code makes it, and its span.
    declines: Vec<(u32, Span)>,
    /// Per function: its body (where the dead-code fact judges whether it runs).
    bodies: Vec<Option<Span>>,
    /// The functions bound to a native element's listener attribute, and whether every such
    /// binding seen is a user's input event ([`USER_EVENTS`]).
    user: FxHashMap<FnId, bool>,
    /// Per JSX opening element being walked (innermost last): whether it is a native element.
    native: Vec<bool>,
    /// Where an identifier is the whole value of a native element's listener attribute.
    handler_values: FxHashSet<u32>,
    /// Per function: its own code holds a call, `new`, `await`, `yield`, a tagged template,
    /// `import()` or `try`.
    active: Vec<bool>,
    /// Per function: its own code holds an asynchronous hop (`await`, `async`, `try`, a
    /// promise reaction, `queueMicrotask` or `Promise` named).
    hops: Vec<bool>,
    /// The functions the host may call implicitly: accessors and the [`IMPLICIT`] names.
    implicit: Vec<FnId>,
    /// The listeners: functions given to `addEventListener` or to an `on…` attribute or member.
    listeners: Vec<FnId>,
    /// The functions stored where the graph does not follow them (the escaped node's targets).
    stored: Vec<FnId>,
    /// The function literals the graph follows by their place (a plain binding's initializer,
    /// a member defined by a spelled name), by node.
    placed: FxHashSet<NodeId>,
    /// The function literals that run only through their binding (a function declaration, a
    /// plain binding's initializer, never written): no parent edge, since every run is a site
    /// of the module reading the binding, or the binding escapes (then the function is a root).
    by_binding: FxHashSet<NodeId>,
    /// The setters (a tuple primitive's setter or a tuple held whole).
    writers: FxHashSet<SymbolId>,
    /// Each setter read as a callee or exported (from its function's node), or given as a
    /// native element's listener (from [`Graph::LISTENERS`]): whether JSX holds it, and its
    /// span.
    writes: Vec<(u32, bool, Span)>,
    /// A tuple primitive's call whose setter the facts do not bind (`Walk::declarator` clears
    /// those whose pattern leaves it out or binds it by name), with the call's span.
    unbound: FxHashMap<NodeId, Span>,
    /// A primitive's getter or result, with the functions it was given (its computations).
    computes: FxHashMap<SymbolId, Vec<FnId>>,
    /// Each read of a primitive's getter or result: from where, its start, and whether JSX
    /// holds it.
    computed: Vec<(FnId, u32, bool, SymbolId)>,
    /// Each primitive call's getter and result, by the call's node.
    primitives: FxHashMap<NodeId, [Option<SymbolId>; 2]>,
    /// Where an identifier is a call's, `new`'s or a tag's callee, a JSX element's name, or an
    /// export's local name (by its start).
    callees: FxHashSet<u32>,
    /// Where an identifier is an argument (by its start).
    arguments: FxHashSet<u32>,
    /// A named function or class expression's own name.
    named: FxHashMap<SymbolId, FnId>,
    /// The JSX depth of each function being walked (innermost last).
    jsx: Vec<u32>,
    /// Each live iteration with a callback (a `Set`'s or `Map`'s `forEach`, …): the function
    /// whose own code holds it, and its start.
    iterations: Vec<(u32, u32)>,
    /// Each `add` or `set` the module may call: its span.
    adders: Vec<Span>,
    /// Each global called or given as an argument: from where, its start, and its name.
    globals: Vec<(FnId, u32, String)>,
    /// The globals the module assigns (a classic script's implicit global).
    assigned: FxHashSet<String>,
    /// A member the module may define under a name it does not spell (`o[k] = f`,
    /// `Object.assign`, `Object.defineProperty`, a member target in a destructuring): every
    /// member name may hold a stored function.
    any_defined: bool,
    /// The depth of destructuring assignment targets being walked.
    pattern: u32,
}

impl Graph {
    const LISTENERS: usize = 0;
    const RENDERED: usize = 1;
    /// Every name node: a computed read with a key the module does not spell.
    const ANY_NAME: usize = 2;
    /// Every function stored where the graph does not follow it.
    const ESCAPED: usize = 3;
    const SPECIAL: usize = 4;

    fn new(calls: &Calls) -> Graph {
        let mut writers = FxHashSet::default();
        let mut unbound = FxHashMap::default();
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
                    unbound.insert(node, call.span);
                }
            }
        }
        let functions = calls.functions().len();
        Graph {
            functions,
            edges: Vec::new(),
            names: FxHashMap::default(),
            at: NOWHERE,
            loops: Vec::new(),
            arrays: Vec::new(),
            declines: Vec::new(),
            bodies: vec![None; functions],
            user: FxHashMap::default(),
            native: Vec::new(),
            handler_values: FxHashSet::default(),
            active: vec![false; functions],
            hops: vec![false; functions],
            implicit: Vec::new(),
            listeners: Vec::new(),
            stored: Vec::new(),
            placed: FxHashSet::default(),
            by_binding: FxHashSet::default(),
            writers,
            writes: Vec::new(),
            unbound,
            computes,
            computed: Vec::new(),
            primitives,
            callees: FxHashSet::default(),
            arguments: FxHashSet::default(),
            named: FxHashMap::default(),
            jsx: Vec::new(),
            iterations: Vec::new(),
            adders: Vec::new(),
            globals: Vec::new(),
            assigned: FxHashSet::default(),
            any_defined: false,
            pattern: 0,
        }
    }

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

    /// An edge from `from`'s code (where the walk is) to `to`, and from the re-run JSX code
    /// where JSX holds it.
    fn edge(&mut self, from: FnId, to: u32) {
        let at = self.at;
        self.edges.push((self.node(from), to, at));
        if self.in_jsx() {
            self.edges.push((self.special(Self::RENDERED), to, NOWHERE));
        }
    }

    /// An edge no position cuts (from a special node, a name node, or the module's code where
    /// the walk does not say where).
    fn link(&mut self, from: u32, to: u32) {
        self.edges.push((from, to, NOWHERE));
    }

    /// An edge from `from`'s code to the escaped node.
    fn escapes(&mut self, from: FnId) {
        let escaped = self.special(Self::ESCAPED);
        self.edge(from, escaped);
    }

    /// The facts, once the walk is done: the graph's last edges, and each function's gate and
    /// root ([`Found`]).
    fn finish(mut self, calls: &Calls, program: &Program<'_>) -> Found {
        let escaped = self.special(Self::ESCAPED);
        // A global holds the host's function unless the module assigns it.
        for (from, at, name) in std::mem::take(&mut self.globals) {
            if self.assigned.contains(&name) {
                self.edges.push((self.node(from), escaped, at));
            }
        }
        let mut gates = vec![Gate::Open; self.functions];
        let mut module = None;
        for (id, function) in calls.ids().zip(calls.functions()) {
            // A function written in another may run once it does (a microtask's callback
            // before any timer), but a timer's callback runs in a later task (a chain of
            // timers lets the reported one run) and a native handler at a dispatch (reached
            // from code that dispatches, through `LISTENERS`, or reads its binding).
            let when = calls.when(id);
            let later = matches!(when, When::Scheduled(Scheduled::Timer | Scheduled::Handler));
            let by_binding = function
                .node
                .is_some_and(|node| self.by_binding.contains(&node));
            if let Some(parent) = function.parent
                && !later
                && !by_binding
            {
                self.edges
                    .push((self.node(parent), self.node(id), function.span.start));
            }
            if when == When::Scheduled(Scheduled::Handler) {
                self.listeners.push(id);
            }
            gates[id.index()] = match when {
                When::Scheduled(Scheduled::Timer) => Gate::Timer,
                When::Scheduled(Scheduled::Handler) if self.user.get(&id) == Some(&true) => {
                    Gate::User
                }
                _ => Gate::Open,
            };
            if function.kind == FunctionKind::Module {
                module = Some(self.node(id));
            }
            // A function literal stored where the graph does not follow it (a declaration
            // whose name is written included); not one only Solid or the host runs, in its role
            // (`When::Scheduled`: a microtask's callback, a computation's), which no code of the
            // module can read back.
            let followed = matches!(when, When::Scheduled(_))
                || match function.kind {
                    FunctionKind::Module => true,
                    _ => function
                        .node
                        .is_some_and(|node| self.placed.contains(&node)),
                };
            if !followed && !later {
                self.link(escaped, self.node(id));
            }
        }
        for function in std::mem::take(&mut self.stored) {
            if !matches!(calls.when(function), When::Scheduled(_)) {
                self.link(escaped, self.node(function));
            }
        }
        let listeners = self.special(Self::LISTENERS);
        for listener in std::mem::take(&mut self.listeners) {
            self.link(listeners, self.node(listener));
        }
        let computes = std::mem::take(&mut self.computes);
        for (from, at, jsx, symbol) in std::mem::take(&mut self.computed) {
            for &compute in computes.get(&symbol).map_or(&[][..], Vec::as_slice) {
                self.edges.push((self.node(from), self.node(compute), at));
                if jsx {
                    self.link(self.special(Self::RENDERED), self.node(compute));
                }
            }
        }
        let any_name = self.special(Self::ANY_NAME);
        let names: Vec<u32> = self.names.values().copied().collect();
        if self.any_defined {
            for &name in &names {
                self.link(name, escaped);
            }
        }
        for name in names {
            self.link(any_name, name);
        }
        // A key the module does not spell may be a dispatching member (`el[k]()`).
        self.link(any_name, listeners);
        for span in std::mem::take(&mut self.unbound).into_values() {
            let from = calls.enclosing(span.start);
            self.declines.push((self.node(from), span));
        }
        let roots = roots(calls, &gates);
        let rerun = calls
            .ids()
            .zip(calls.functions())
            .map(|(id, function)| {
                let rerun = match calls.when(id) {
                    When::Now => false,
                    When::Scheduled(
                        Scheduled::Timer | Scheduled::Microtask | Scheduled::Handler,
                    ) => false,
                    When::Scheduled(_) | When::Unknown(_) => true,
                };
                rerun && function.kind != FunctionKind::Module
            })
            .collect();
        Found {
            functions: self.functions,
            nodes: self.functions + Self::SPECIAL + self.names.len(),
            module,
            module_statements: program.body.iter().map(|stmt| stmt.span().start).collect(),
            edges: self.edges,
            bodies: self.bodies,
            gates,
            roots,
            parents: calls
                .functions()
                .iter()
                .map(|function| function.parent.map(|parent| parent.index() as u32))
                .collect(),
            foreign: calls
                .ids()
                .map(|id| {
                    matches!(
                        calls.when(id),
                        When::Unknown(Unrun::Escapes(_) | Unrun::Props)
                    )
                })
                .collect(),
            handlers: calls
                .ids()
                .map(|id| calls.when(id) == When::Scheduled(Scheduled::Handler))
                .collect(),
            rerun,
            hops: self.hops,
            active: self.active,
            implicit: self.implicit,
            loops: self.loops,
            arrays: self.arrays,
            iterations: self.iterations,
            declines: self.declines,
            adders: self.adders,
            writes: self.writes,
        }
    }
}

/// Where no position cuts an edge or a site.
const NOWHERE: u32 = u32::MAX;

/// What a function's own runs wait for, beyond its holder's code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gate {
    /// Nothing the window tells apart.
    Open,
    /// A timer's callback, which only its registration runs (`Calls::when`): in a task of its
    /// own, never from another function's code. A chain through it lets the event loop run the
    /// other tasks, so it closes no cycle that starves.
    Timer,
    /// A native element's listener for a user's input event only ([`USER_EVENTS`]), which no
    /// site of the module calls: it runs at the user's input (not provable either way, like a
    /// dialog the user answers: the premise), or where the module dispatches (through
    /// [`Graph::LISTENERS`]).
    User,
}

/// Whether a function starts a window's search on its own (not only where code that runs
/// reaches it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Root {
    /// Only where the graph reaches it: run only while its holder runs ([`When::Now`]), or
    /// created only once a user's listener ran.
    No,
    /// Whenever Solid, the host or another module decides: any time after its creation.
    Free,
    /// Only once the outermost timer's callback holding it (or itself) ran: that callback.
    Timer(u32),
}

/// Each function's [`Root`]: a timer's callback is the root of its own label (its outermost
/// timer's); any other function that does not only run while its holder does is free, unless
/// the nearest gate holding it is a timer (then that timer's label) or a user's listener (then
/// the graph reaches it from the listener's code: no gate between them cuts its parent edge).
/// A native handler for another event is free wherever it is (the host may fire it), but under
/// a timer.
fn roots(calls: &Calls, gates: &[Gate]) -> Vec<Root> {
    let count = gates.len();
    let parent = |index: usize| calls.functions()[index].parent.map(FnId::index);
    // The outermost timer holding each function (itself included), and the nearest gate above
    // it (itself excluded), each resolved once along the chain of holders.
    let mut label: Vec<Option<Option<u32>>> = vec![None; count];
    let mut near: Vec<Option<Gate>> = vec![None; count];
    for index in 0..count {
        let mut chain = Vec::new();
        let mut current = Some(index);
        while let Some(at) = current {
            if label[at].is_some() {
                break;
            }
            chain.push(at);
            current = parent(at);
        }
        let (mut above, mut gate) = match current {
            Some(at) => (
                label[at].flatten(),
                match gates[at] {
                    Gate::Open => near[at].unwrap_or(Gate::Open),
                    held => held,
                },
            ),
            None => (None, Gate::Open),
        };
        for at in chain.into_iter().rev() {
            let own = above.or((gates[at] == Gate::Timer).then_some(at as u32));
            label[at] = Some(own);
            near[at] = Some(gate);
            above = own;
            if gates[at] != Gate::Open {
                gate = gates[at];
            }
        }
    }
    calls
        .ids()
        .zip(calls.functions())
        .map(|(id, function)| {
            let index = id.index();
            let label = label[index].flatten();
            let near = near[index].unwrap_or(Gate::Open);
            let under_timer = |otherwise| match (near, label) {
                (Gate::Timer, Some(label)) => Root::Timer(label),
                _ => otherwise,
            };
            match (gates[index], calls.when(id)) {
                _ if function.kind == FunctionKind::Module => Root::No,
                (Gate::Timer, _) => label.map_or(Root::Free, Root::Timer),
                // Every run a synchronous site of the module's code (`Calls::when`): reached from
                // the code holding the site.
                (Gate::User, _) | (_, When::Now | When::Unknown(Unrun::Caller(_))) => Root::No,
                (_, When::Scheduled(Scheduled::Handler)) => under_timer(Root::Free),
                _ => match near {
                    Gate::User => Root::No,
                    _ => under_timer(Root::Free),
                },
            }
        })
        .collect()
}

/// The walk's facts, judged at the question ([`Starvation::starving`]).
#[derive(Debug)]
struct Found {
    functions: usize,
    nodes: usize,
    /// The module's own node.
    module: Option<u32>,
    /// The top-level statements' starting offsets, in source order.
    module_statements: Vec<u32>,
    edges: Vec<(u32, u32, u32)>,
    bodies: Vec<Option<Span>>,
    gates: Vec<Gate>,
    roots: Vec<Root>,
    /// Per function: the function holding it.
    parents: Vec<Option<u32>>,
    /// Per function: another module may run it (it escapes, or a foreign component's props
    /// hold it), reached or not.
    foreign: Vec<bool>,
    /// Per function: a native handler (no edge from its holder: it runs at a dispatch).
    handlers: Vec<bool>,
    /// Per function: Solid may run it again (a computation, a cleanup, a function whose run
    /// `Calls` does not decide).
    rerun: Vec<bool>,
    hops: Vec<bool>,
    active: Vec<bool>,
    implicit: Vec<FnId>,
    loops: Vec<(u32, u32)>,
    arrays: Vec<(u32, u32)>,
    iterations: Vec<(u32, u32)>,
    declines: Vec<(u32, Span)>,
    adders: Vec<Span>,
    writes: Vec<(u32, bool, Span)>,
}

/// The graph without what never runs: no edge from or to a function proven never to run, none
/// into a timer's callback, none into a user's listener but from [`Graph::LISTENERS`].
struct Live {
    dead: Vec<bool>,
    next: Vec<Vec<u32>>,
    back: Vec<Vec<u32>>,
}

impl Found {
    fn special(&self, which: usize) -> u32 {
        (self.functions + which) as u32
    }

    fn live(&self, dead: &dyn Fn(Span) -> bool) -> Live {
        let dead: Vec<bool> = (0..self.nodes)
            .map(|node| node < self.functions && self.bodies[node].is_some_and(dead))
            .collect();
        let mut next = vec![Vec::new(); self.nodes];
        let mut back = vec![Vec::new(); self.nodes];
        for &(from, to, _) in &self.edges {
            solid_kernel::work::tick();
            if self.kept(&dead, from, to) {
                next[from as usize].push(to);
                back[to as usize].push(from);
            }
        }
        Live { dead, next, back }
    }

    fn kept(&self, dead: &[bool], from: u32, to: u32) -> bool {
        if dead[from as usize] || dead[to as usize] {
            return false;
        }
        match self.gates.get(to as usize) {
            Some(Gate::Timer) => false,
            Some(Gate::User) => from == self.special(Graph::LISTENERS),
            _ => true,
        }
    }

    /// The declines wherever they run, once their code may run at all: production's flush
    /// re-run by a setter.
    fn declines(&self, live: &Live, dead: &dyn Fn(Span) -> bool) -> bool {
        // A setter reached from code Solid may re-run: every function but the module, those
        // that run only while their holder does, and the event loop's (timers, microtasks,
        // handlers: reached from the others' code only through an edge).
        let mut roots = vec![self.special(Graph::RENDERED)];
        roots.extend(
            (0..self.functions)
                .filter(|&index| self.rerun[index] && !live.dead[index])
                .map(|index| index as u32),
        );
        let rerun = reach(&live.next, roots);
        self.writes
            .iter()
            .any(|(from, jsx, span)| (*jsx || rerun[*from as usize]) && !dead(*span))
    }

    /// An implicit call re-entering a function that may call again (one search back from the
    /// functions that may call): a decline of the code that creates that function (its holder),
    /// since the host may call it whenever after.
    fn implicit(&self, live: &Live) -> Vec<u32> {
        let active: Vec<u32> = (0..self.functions)
            .filter(|&index| self.active[index] && !live.dead[index])
            .map(|index| index as u32)
            .collect();
        let calling = reach(&live.back, active);
        self.implicit
            .iter()
            .filter(|function| {
                let index = function.index();
                !live.dead[index] && calling[index]
            })
            .map(|function| self.parents[function.index()].unwrap_or(function.index() as u32))
            .filter(|holder| !live.dead[*holder as usize])
            .collect()
    }

    /// The code that may never end where it runs: each node with where in it (or
    /// [`NOWHERE`]), judged against a window.
    fn sites(
        &self,
        live: &Live,
        dead: &dyn Fn(Span) -> bool,
        arrays_intact: &dyn Fn() -> bool,
    ) -> Vec<(u32, u32)> {
        let mut sites = self.loops.clone();
        if !self.arrays.is_empty() && !arrays_intact() {
            sites.extend(self.arrays.iter().copied());
        }
        if self.adders.iter().any(|span| !dead(*span)) {
            sites.extend(self.iterations.iter().copied());
        }
        // A cycle the graph follows: recursion, a microtask chain, a memo reading itself, a
        // re-dispatch. Its nodes reach one another, so it runs in a window wherever one does.
        let escaped = self.special(Graph::ESCAPED);
        let followed: Vec<Vec<u32>> = live
            .next
            .iter()
            .enumerate()
            .map(|(from, targets)| {
                if from as u32 == escaped {
                    return Vec::new();
                }
                targets
                    .iter()
                    .copied()
                    .filter(|&to| to != escaped)
                    .collect()
            })
            .collect();
        sites.extend(cyclic(&followed).into_iter().map(|node| (node, NOWHERE)));
        // A cycle through the escaped node, with an asynchronous hop in its component.
        let from_escaped = reach(&live.next, vec![escaped]);
        let to_escaped = reach(&live.back, vec![escaped]);
        sites.extend(
            (0..self.functions)
                .filter(|&index| self.hops[index] && from_escaped[index] && to_escaped[index])
                .map(|index| (index as u32, NOWHERE)),
        );
        sites.retain(|&(node, at)| {
            !live.dead[node as usize] && (at == NOWHERE || !dead(Span::empty(at)))
        });
        sites
    }

    /// The module-wide answer: any site anywhere, nothing dead.
    fn module_wide(&self) -> bool {
        let never = |_: Span| false;
        let live = self.live(&never);
        !self.declines.is_empty()
            || self.declines(&live, &never)
            || !self.implicit(&live).is_empty()
            || !self.sites(&live, &never, &|| true).is_empty()
    }

    fn starving(&self, calls: &Calls, window: &Window<'_>) -> Vec<bool> {
        let count = window.timers.len();
        let live = self.live(window.dead);
        if self.declines(&live, window.dead) {
            return vec![true; count];
        }
        let sites = self.sites(&live, window.dead, window.arrays_intact);
        // A decline counts where its code runs before the timer's task, before the
        // registration too (what it made is used later): no cut.
        let mut declines: Vec<u32> = self
            .declines
            .iter()
            .filter(|(node, span)| !live.dead[*node as usize] && !(window.dead)(*span))
            .map(|(node, _)| *node)
            .collect();
        declines.extend(self.implicit(&live));
        if sites.is_empty() && declines.is_empty() {
            return vec![false; count];
        }
        let module = self.module;
        let in_module = |registration: Span| {
            module
                .is_some_and(|module| calls.enclosing(registration.start).index() as u32 == module)
        };
        // Free roots: whatever another module, Solid or the host may run after the
        // registration, in its task or a microtask it queued, or in a task before the timer's
        // (a function stored where the graph does not follow it is one where it escapes the
        // call graph's sight, `Calls::when`; otherwise only code reading it back reaches it).
        // Each once it may exist: another module's (it escapes) at once; any other once the
        // code creating it may run (reached, the registration's cut aside: a microtask queued
        // before it runs after it), a native handler once its holder may.
        let free_root = |index: usize| self.roots[index] == Root::Free && !live.dead[index];
        let mut roots = vec![self.special(Graph::RENDERED)];
        roots.extend(module);
        roots.extend(
            (0..self.functions)
                .filter(|&index| free_root(index) && self.foreign[index])
                .map(|index| index as u32),
        );
        let ever = reach(&live.next, roots);
        let mut free = vec![self.special(Graph::RENDERED)];
        free.extend(
            (0..self.functions)
                .filter(|&index| {
                    free_root(index)
                        && (ever[index]
                            || (self.handlers[index]
                                && self.parents[index].is_some_and(|parent| ever[parent as usize])))
                })
                .map(|index| index as u32),
        );
        // A registration in a function: that function may run again, and its callers go on
        // after it, so all of the module's code. In the module's own code: only what follows
        // the first such registration (the module runs once, in order; what ran before it
        // ended, or the registration never ran).
        let in_functions = window
            .timers
            .iter()
            .any(|(_, registration)| !in_module(*registration));
        let (whole, declined) = if in_functions || !declines.is_empty() {
            let mut roots = free.clone();
            roots.extend(module);
            // Its callers go on after it, whatever gates them: every function that may be on
            // the stack when a registration in a function runs (one search back from them),
            // a user's listener holding it included (`onClick={() => { setTimeout(f); spin(); }}`:
            // the registration runs only there, and the spin after it). Only the functions
            // found: the search goes on through the special and name nodes, to the code reading
            // them, but one as a root would count what any of its readers may run (`LISTENERS`:
            // every other user's listener, the premise's).
            let enclosing: Vec<u32> = window
                .timers
                .iter()
                .filter(|(_, registration)| !in_module(*registration))
                .map(|(_, registration)| calls.enclosing(registration.start).index() as u32)
                .collect();
            let callers = reach(&live.back, enclosing);
            roots.extend((0..self.functions as u32).filter(|&node| callers[node as usize]));
            let reached = reach(&live.next, roots);
            (
                sites.iter().any(|(node, _)| reached[*node as usize]),
                declines.iter().any(|node| reached[*node as usize]),
            )
        } else {
            (false, false)
        };
        let cut = window
            .timers
            .iter()
            .filter(|(_, registration)| in_module(*registration))
            .map(|(_, registration)| registration.start)
            .min();
        // An enclosing call can invoke its callee after evaluating the registration as an
        // argument even though the graph puts its edge at the earlier callee reference.
        // Keep every edge in the statement that contains the earliest registration.
        let cut = cut.map(|call| {
            let past = self
                .module_statements
                .partition_point(|&start| start <= call);
            past.checked_sub(1)
                .map_or(call, |index| self.module_statements[index])
        });
        let after = cut
            .zip(module)
            .map(|(cut, module)| {
                let mut roots = free.clone();
                roots.extend(
                    self.edges
                        .iter()
                        .filter(|(from, to, at)| {
                            *from == module && *at >= cut && self.kept(&live.dead, *from, *to)
                        })
                        .map(|(_, to, _)| *to),
                );
                let reached = reach(&live.next, roots);
                sites.iter().any(|(node, at)| {
                    if *node == module {
                        *at >= cut && *at != NOWHERE
                    } else {
                        reached[*node as usize]
                    }
                })
            })
            .unwrap_or(false);
        // The timers' own code: a site only timers reach counts for every timer but the one
        // whose label (its outermost timer) is the only one reaching it.
        let labels = self.labels(&live);
        let mut single = FxHashSet::default();
        let mut double = false;
        for node in sites.iter().map(|(node, _)| node).chain(&declines) {
            match labels[*node as usize] {
                [NOWHERE, _] => {}
                [label, NOWHERE] => {
                    single.insert(label);
                }
                _ => double = true,
            }
        }
        window
            .timers
            .iter()
            .map(|(timer, registration)| {
                let own = timer.index() as u32;
                (if in_module(*registration) {
                    after
                } else {
                    whole
                }) || declined
                    || double
                    || single.iter().any(|label| *label != own)
            })
            .collect()
    }

    /// Per node, up to two of the timer labels whose code reaches it ([`NOWHERE`] for none):
    /// each node takes at most two, so the search is linear.
    fn labels(&self, live: &Live) -> Vec<[u32; 2]> {
        let mut labels = vec![[NOWHERE; 2]; self.nodes];
        let mut stack: Vec<(u32, u32)> = (0..self.functions)
            .filter(|&index| !live.dead[index])
            .filter_map(|index| match self.roots[index] {
                Root::Timer(label) => Some((index as u32, label)),
                _ => None,
            })
            .collect();
        while let Some((node, label)) = stack.pop() {
            solid_kernel::work::tick();
            let slot = &mut labels[node as usize];
            if slot.contains(&label) {
                continue;
            }
            if slot[0] == NOWHERE {
                slot[0] = label;
            } else if slot[1] == NOWHERE {
                slot[1] = label;
            } else {
                continue;
            }
            stack.extend(live.next[node as usize].iter().map(|&to| (to, label)));
        }
        labels
    }
}

/// The nodes on a cycle of the graph `next` (adjacency lists; a self-loop included): those of
/// a strongly connected component with more than one node or a self-loop (Tarjan's algorithm,
/// without recursion).
fn cyclic(next: &[Vec<u32>]) -> Vec<u32> {
    const UNSEEN: u32 = u32::MAX;
    let count = next.len();
    let mut index = vec![UNSEEN; count];
    let mut low = vec![0u32; count];
    let mut on_stack = vec![false; count];
    let mut stack: Vec<u32> = Vec::new();
    let mut found = Vec::new();
    let mut counter = 0u32;
    // The search's frames: a node and how many of its targets it visited.
    let mut frames: Vec<(u32, usize)> = Vec::new();
    for start in 0..count {
        if index[start] != UNSEEN {
            continue;
        }
        frames.push((start as u32, 0));
        while let Some(&(node, visited)) = frames.last() {
            solid_kernel::work::tick();
            let at = node as usize;
            if visited == 0 && index[at] == UNSEEN {
                index[at] = counter;
                low[at] = counter;
                counter += 1;
                stack.push(node);
                on_stack[at] = true;
            }
            if let Some(&to) = next[at].get(visited) {
                if let Some(frame) = frames.last_mut() {
                    frame.1 += 1;
                }
                let target = to as usize;
                if index[target] == UNSEEN {
                    frames.push((to, 0));
                } else if on_stack[target] {
                    low[at] = low[at].min(index[target]);
                }
                continue;
            }
            frames.pop();
            if let Some(&(parent, _)) = frames.last() {
                let parent = parent as usize;
                low[parent] = low[parent].min(low[at]);
            }
            if low[at] == index[at] {
                let mut component = Vec::new();
                loop {
                    let member = stack.pop().expect("on the stack");
                    on_stack[member as usize] = false;
                    component.push(member);
                    if member == node {
                        break;
                    }
                }
                if component.len() > 1 || next[at].contains(&node) {
                    found.extend(component);
                }
            }
        }
    }
    found
}

/// The nodes `next` reaches from `roots` (the roots included).
fn reach(next: &[Vec<u32>], roots: Vec<u32>) -> Vec<bool> {
    let mut seen = vec![false; next.len()];
    let mut stack = roots;
    while let Some(node) = stack.pop() {
        solid_kernel::work::tick();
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
fn counted(scoping: &Scoping, statement: &ForStatement<'_>) -> bool {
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
    let is_counter = |reference: Option<oxc_syntax::reference::ReferenceId>| {
        reference.and_then(|reference| scoping.get_reference(reference).symbol_id()) == Some(symbol)
    };
    let bounded = matches!(
        statement.test.as_ref().map(Expression::without_parentheses),
        Some(Expression::BinaryExpression(test))
            if matches!(test.operator, BinaryOperator::LessThan | BinaryOperator::LessEqualThan)
                && matches!(test.left.without_parentheses(),
                    Expression::Identifier(identifier) if is_counter(identifier.reference_id.get()))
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
                    if is_counter(identifier.reference_id.get()))
        }
        Some(Expression::AssignmentExpression(update)) => {
            update.operator == AssignmentOperator::Addition
                && matches!(&update.left, AssignmentTarget::AssignmentTargetIdentifier(identifier)
                    if is_counter(identifier.reference_id.get()))
                && matches!(update.right.without_parentheses(),
                    Expression::NumericLiteral(step) if step.value == 1.0)
        }
        _ => false,
    };
    bounded
        && steps
        && scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .filter(|reference| scoping.get_reference(**reference).is_write())
            .count()
            == 1
}

struct Walk<'s> {
    scoping: &'s Scoping,
    calls: &'s Calls,
    imports: &'s Imports,
    graph: Graph,
}

impl Walk<'_> {
    /// The function whose own code holds `offset`; the walk is there now (`Graph::at`).
    fn here(&mut self, offset: u32) -> FnId {
        self.graph.at = offset;
        self.calls.enclosing(offset)
    }

    /// A loop that may not end at `start`, in the code of the function holding it.
    fn spin(&mut self, start: u32) {
        let from = self.here(start);
        let node = self.graph.node(from);
        self.graph.loops.push((node, start));
    }

    /// A live iteration with a callback at `start`.
    fn iterate(&mut self, start: u32) {
        let from = self.here(start);
        let node = self.graph.node(from);
        self.graph.iterations.push((node, start));
    }

    /// A certain decline made by the code at `span`, whenever that code runs before the timer.
    fn decline(&mut self, span: Span) {
        let node = self.graph.node(self.calls.enclosing(span.start));
        self.graph.declines.push((node, span));
    }

    fn symbol(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        let Expression::Identifier(identifier) = expression else {
            return None;
        };
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
    }

    /// The function a binding holds, as the graph follows it.
    fn bound(&self, symbol: SymbolId) -> Option<FnId> {
        self.calls
            .bound(symbol)
            .or_else(|| self.graph.named.get(&symbol).copied())
    }

    /// The function `expression` is: a function literal written in place, or a binding of one.
    fn function_of(&self, expression: &Expression<'_>) -> Option<FnId> {
        match expression.get_inner_expression() {
            Expression::ArrowFunctionExpression(arrow) => self.calls.function(arrow.node_id()),
            Expression::FunctionExpression(function) => self.calls.function(function.node_id()),
            Expression::ClassExpression(class) => self.calls.function(class.node_id()),
            expression => self
                .symbol(expression)
                .and_then(|symbol| self.bound(symbol)),
        }
    }

    /// The node of a function literal written in place.
    fn literal(expression: &Expression<'_>) -> Option<NodeId> {
        match expression.get_inner_expression() {
            Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
            Expression::FunctionExpression(function) => Some(function.node_id()),
            Expression::ClassExpression(class) => Some(class.node_id()),
            _ => None,
        }
    }

    /// Whether the graph follows what `expression` holds when it is a value given away (an
    /// argument): a primitive, a function literal (stored), or a binding of a function
    /// (escaped at its read).
    fn followed(&self, expression: &Expression<'_>) -> bool {
        primitive(expression)
            || Self::literal(expression).is_some()
            || self
                .symbol(expression.get_inner_expression())
                .is_some_and(|symbol| self.bound(symbol).is_some())
    }

    /// A function defined under the name `name` (a key, a method, a prop, a static member
    /// assigned): reached by any read of a member so named; an iterator's `next` never lets a
    /// loop over it end, and the host may call an [`IMPLICIT`] one, or an accessor, on its
    /// own. A value the graph does not follow (`{ f: g }`) gets the name an edge to the escaped
    /// node, and, where the host may call it implicitly, declines.
    /// `span` is the definition's: its decline holds wherever that code may run (the object or
    /// the class it defines may reach any code: a `for … of`, a spread, an `await`).
    fn define(&mut self, name: Option<&str>, value: Definition, accessor: bool, span: Span) {
        let Some(name) = name else {
            return;
        };
        match value {
            Definition::Function(function) => {
                if name == "next" {
                    self.decline(span);
                }
                if accessor || IMPLICIT.contains(&name) {
                    self.graph.implicit.push(function);
                }
                let node = self.graph.name(name);
                let to = self.graph.node(function);
                self.graph.link(node, to);
            }
            Definition::Unknown => {
                if name == "next" || IMPLICIT.contains(&name) {
                    self.decline(span);
                }
                let node = self.graph.name(name);
                let escaped = self.graph.special(Graph::ESCAPED);
                self.graph.link(node, escaped);
            }
            Definition::Inert => {}
        }
    }

    /// What a member defined by `value` holds, for [`Walk::define`].
    fn definition(&self, value: &Expression<'_>) -> Definition {
        if primitive(value) {
            return Definition::Inert;
        }
        match self.function_of(value) {
            Some(function) => Definition::Function(function),
            None => Definition::Unknown,
        }
    }

    /// Marks the function literal `value` (if it is one) as followed by its place.
    fn place(&mut self, value: &Expression<'_>) {
        if let Some(node) = Self::literal(value) {
            self.graph.placed.insert(node);
        }
    }

    /// A read of a member named `name` (a property, a destructuring key): it may run the
    /// functions defined so.
    /// A dispatching member (read, not only called: `el.click.call(el)`, `document.execCommand`
    /// firing `copy`), or Solid's delegated handler's own member (`el.$$click`), may run the
    /// listeners.
    fn read_name(&mut self, span: Span, name: &str) {
        let offset = span.start;
        if name == "add" || name == "set" {
            self.graph.adders.push(span);
        }
        if REACTIONS.contains(&name) {
            let from = self.here(offset);
            self.graph.hops[from.index()] = true;
        }
        let from = self.here(offset);
        if DISPATCHES.contains(&name) || name == "execCommand" || name.starts_with("$$") {
            let listeners = self.graph.special(Graph::LISTENERS);
            self.graph.edge(from, listeners);
        }
        let node = self.graph.name(name);
        self.graph.edge(from, node);
    }

    /// A tuple primitive's call as the declarator's initializer whose pattern binds no
    /// setter (`const [count] = createSignal(0)`).
    fn declarator(&mut self, declarator: &VariableDeclarator<'_>) {
        let Some(init) = declarator.init.as_ref() else {
            return;
        };
        // A plain binding of a function literal: the graph follows it by its binding.
        if let BindingPattern::BindingIdentifier(id) = &declarator.id
            && let Some(symbol) = id.symbol_id.get()
            && let Some(node) = Self::literal(init)
            && self.calls.bound(symbol).is_some()
            && self.calls.bound(symbol) == self.calls.function(node)
        {
            self.graph.placed.insert(node);
            self.graph.by_binding.insert(node);
        }
        let Expression::CallExpression(call) = init.get_inner_expression() else {
            return;
        };
        let BindingPattern::ArrayPattern(pattern) = &declarator.id else {
            return;
        };
        if pattern.elements.len() <= 1 && pattern.rest.is_none() {
            self.graph.unbound.remove(&call.node_id());
        }
        // The setter bound by name (`let [n, setN] = createSignal(0)`): every read of the
        // binding is the setter's (a call writes, a value declines), whatever else it is
        // assigned later.
        // Only for a primitive given no function (no computation whose getter the facts would
        // leave unbound either: `createSignal(() => n() + 1)`).
        if self.graph.unbound.contains_key(&call.node_id())
            && pattern.rest.is_none()
            && call
                .arguments
                .iter()
                .all(|argument| argument.as_expression().is_some_and(inert))
            && let Some(Some(BindingPattern::BindingIdentifier(setter))) = pattern.elements.get(1)
            && let Some(symbol) = setter.symbol_id.get()
        {
            self.graph.writers.insert(symbol);
            self.graph.unbound.remove(&call.node_id());
        }
    }

    /// The callee and arguments of a call or `new`: positions for the identifier reads, and an
    /// edge to the escaped node for each argument the graph does not follow.
    fn invocation(&mut self, from: FnId, callee: &Expression<'_>, arguments: &[Argument<'_>]) {
        match callee.without_parentheses() {
            Expression::Identifier(callee) => {
                self.graph.callees.insert(callee.span.start);
            }
            // A member call runs what its name holds (the name's node, at the read); a
            // function's `call`, `apply` or `bind` runs its receiver, which the graph follows
            // only as a binding of one.
            Expression::StaticMemberExpression(member) => {
                if matches!(member.property.name.as_str(), "call" | "apply" | "bind")
                    && !self.followed(&member.object)
                {
                    self.graph.escapes(from);
                }
            }
            // A computed read reaches the escaped node itself.
            Expression::ComputedMemberExpression(_) => {}
            Expression::PrivateFieldExpression(_) => self.graph.escapes(from),
            // A function literal called in place: the graph follows it as written in `from`.
            callee if Self::literal(callee).is_some() => {}
            _ => self.graph.escapes(from),
        }
        for argument in arguments {
            match argument {
                Argument::SpreadElement(spread) => {
                    if let Expression::Identifier(identifier) = &spread.argument {
                        self.graph.arguments.insert(identifier.span.start);
                    }
                    self.graph.escapes(from);
                }
                argument => {
                    let argument = argument.to_expression();
                    if let Expression::Identifier(identifier) = argument.get_inner_expression() {
                        self.graph.arguments.insert(identifier.span.start);
                    }
                    if !self.followed(argument) {
                        self.graph.escapes(from);
                    }
                }
            }
        }
    }

    fn hop(&mut self, offset: u32) {
        let from = self.here(offset);
        self.graph.hops[from.index()] = true;
    }

    fn act(&mut self, offset: u32) {
        let from = self.here(offset);
        self.graph.active[from.index()] = true;
    }

    /// A name that names a host loop, a mutation observer, or (as a string) an adder.
    fn named(&mut self, name: &str, span: Span) {
        let offset = span.start;
        if observer(name) || HOST_LOOPS.contains(&name) {
            self.decline(span);
        }
        match name {
            "Reflect" => {
                self.graph.adders.push(span);
                self.graph.any_defined = true;
            }
            "Iterator" => self.iterate(offset),
            "queueMicrotask" | "Promise" => self.hop(offset),
            _ => {}
        }
    }
}

/// What a member's definition holds.
enum Definition {
    Function(FnId),
    /// A value the graph does not follow: it may hold any stored function.
    Unknown,
    /// A primitive.
    Inert,
}

impl<'a> Visit<'a> for Walk<'_> {
    fn visit_program(&mut self, program: &Program<'a>) {
        self.graph.jsx.push(0);
        walk::walk_program(self, program);
        self.graph.jsx.pop();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let own = self.calls.function(function.node_id());
        if let (Some(id), Some(own)) = (&function.id, own)
            && let Some(symbol) = id.symbol_id.get()
        {
            // A named function expression's own name holds it inside it. A declaration's
            // binding is `Calls::bound`'s (hoisted, so read before the walk reaches it), and
            // it is followed only while the module never writes it.
            if function.is_expression() {
                self.graph.named.insert(symbol, own);
            } else if self.calls.bound(symbol) == Some(own) {
                self.graph.placed.insert(function.node_id());
                self.graph.by_binding.insert(function.node_id());
            }
        }
        if let (Some(own), Some(body)) = (own, &function.body) {
            self.graph.bodies[own.index()] = Some(body.span);
        }
        if function.r#async
            && let Some(own) = own
        {
            self.graph.hops[own.index()] = true;
        }
        self.graph.jsx.push(0);
        walk::walk_function(self, function, flags);
        self.graph.jsx.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        if let Some(own) = self.calls.function(arrow.node_id()) {
            self.graph.bodies[own.index()] = Some(arrow.body.span());
        }
        if arrow.r#async
            && let Some(own) = self.calls.function(arrow.node_id())
        {
            self.graph.hops[own.index()] = true;
        }
        self.graph.jsx.push(0);
        walk::walk_arrow_function_expression(self, arrow);
        self.graph.jsx.pop();
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        if let Some(own) = self.calls.function(class.node_id()) {
            self.graph.bodies[own.index()] = Some(class.body.span);
        }
        if let (Some(id), Some(own)) = (&class.id, self.calls.function(class.node_id()))
            && let Some(symbol) = id.symbol_id.get()
        {
            if class.is_expression() {
                self.graph.named.insert(symbol, own);
            } else if self.calls.bound(symbol) == Some(own) {
                self.graph.placed.insert(class.node_id());
            }
        }
        walk::walk_class(self, class);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if let JSXElementName::IdentifierReference(name) = &element.opening_element.name {
            self.graph.callees.insert(name.span.start);
        }
        if let Some(depth) = self.graph.jsx.last_mut() {
            *depth += 1;
        }
        walk::walk_jsx_element(self, element);
        if let Some(depth) = self.graph.jsx.last_mut() {
            *depth -= 1;
        }
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        if let Some(depth) = self.graph.jsx.last_mut() {
            *depth += 1;
        }
        walk::walk_jsx_fragment(self, fragment);
        if let Some(depth) = self.graph.jsx.last_mut() {
            *depth -= 1;
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let from = self.here(call.span.start);
        self.graph.active[from.index()] = true;
        self.invocation(from, &call.callee, &call.arguments);
        if let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() {
            let name = member.property.name.as_str();
            if name == "refresh" {
                self.graph.callees.insert(member.span.start);
            }
            // A live iteration's callback: `Array.from(s, f)`, an iterator's helpers.
            if (name == "from" && call.arguments.len() >= 2)
                || (matches!(name, "keys" | "values" | "entries") && call.arguments.is_empty())
            {
                self.iterate(call.span.start);
            }
            if name == "addEventListener"
                && let Some(listener) = call.arguments.get(1).and_then(Argument::as_expression)
            {
                match self.function_of(listener) {
                    Some(listener) => self.graph.listeners.push(listener),
                    None if !primitive(listener) => {
                        let listeners = self.graph.special(Graph::LISTENERS);
                        let escaped = self.graph.special(Graph::ESCAPED);
                        self.graph.link(listeners, escaped);
                    }
                    None => {}
                }
            }
        }
        // A member the module computes, called with a callback, may be `forEach`.
        if let Expression::ComputedMemberExpression(member) = call.callee.without_parentheses()
            && spelled(&member.expression).is_none()
            && !call.arguments.is_empty()
        {
            self.iterate(call.span.start);
        }
        // A computation given by name (`createMemo(compute)`): reading its getter may run it.
        if let Some(&bound) = self.graph.primitives.get(&call.node_id()) {
            let given: Vec<FnId> = call
                .arguments
                .iter()
                .filter_map(Argument::as_expression)
                .filter_map(|argument| self.function_of(argument))
                .collect();
            for symbol in bound.into_iter().flatten() {
                self.graph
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
        self.graph.active[from.index()] = true;
        self.invocation(from, &expression.callee, &expression.arguments);
        walk::walk_new_expression(self, expression);
    }

    fn visit_await_expression(&mut self, expression: &AwaitExpression<'a>) {
        self.act(expression.span.start);
        self.hop(expression.span.start);
        walk::walk_await_expression(self, expression);
    }

    fn visit_yield_expression(&mut self, expression: &YieldExpression<'a>) {
        self.act(expression.span.start);
        walk::walk_yield_expression(self, expression);
    }

    fn visit_tagged_template_expression(&mut self, expression: &TaggedTemplateExpression<'a>) {
        let from = self.here(expression.span.start);
        self.graph.active[from.index()] = true;
        self.invocation(from, &expression.tag, &[]);
        walk::walk_tagged_template_expression(self, expression);
    }

    fn visit_try_statement(&mut self, statement: &TryStatement<'a>) {
        // A catch may retry what overflowed the stack.
        self.act(statement.span.start);
        self.hop(statement.span.start);
        walk::walk_try_statement(self, statement);
    }

    fn visit_import_expression(&mut self, expression: &ImportExpression<'a>) {
        self.act(expression.span.start);
        walk::walk_import_expression(self, expression);
    }

    // Loops: only a counted `for`, a `for … in` and a `for … of` over an array literal with no
    // spread provably end.
    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.spin(statement.span.start);
        walk::walk_while_statement(self, statement);
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        self.spin(statement.span.start);
        walk::walk_do_while_statement(self, statement);
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        if !counted(self.scoping, statement) {
            self.spin(statement.span.start);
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
            self.spin(statement.span.start);
        } else {
            // It ends where the array's iterator is the realm's own (F4, at the question).
            let from = self.here(statement.span.start);
            let node = self.graph.node(from);
            self.graph.arrays.push((node, statement.span.start));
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
                self.graph.callees.insert(local.span.start);
            }
        }
        walk::walk_export_named_declaration(self, export);
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        if let ExportDefaultDeclarationKind::Identifier(local) = &export.declaration {
            self.graph.callees.insert(local.span.start);
        }
        walk::walk_export_default_declaration(self, export);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let name = identifier.name.as_str();
        let start = identifier.span.start;
        let symbol = identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
        let from = self.here(start);
        let invoked = self.graph.callees.contains(&start) || self.graph.arguments.contains(&start);
        let Some(symbol) = symbol else {
            self.named(name, identifier.span);
            if invoked {
                self.graph.globals.push((from, start, name.to_owned()));
            }
            return;
        };
        match self.bound(symbol) {
            Some(target) => {
                let node = self.graph.node(target);
                self.graph.edge(from, node);
                // Held other than as a callee: anything may call it.
                if !self.graph.callees.contains(&start) {
                    self.graph.stored.push(target);
                }
            }
            None if invoked => self.graph.escapes(from),
            None => {}
        }
        if self.graph.computes.contains_key(&symbol) || self.calls.tracked(symbol).is_some() {
            let jsx = self.graph.in_jsx();
            self.graph.computed.push((from, start, jsx, symbol));
        }
        if self.graph.writers.contains(&symbol) || self.imports.is_solid(symbol, "refresh") {
            if self.graph.callees.contains(&start) {
                let jsx = self.graph.in_jsx();
                let node = self.graph.node(from);
                self.graph.writes.push((node, jsx, identifier.span));
            } else if self.graph.handler_values.contains(&start) {
                // A native element's listener: the host calls it at a dispatch, with the
                // event, from no computation but where code that may re-run dispatches.
                let listeners = self.graph.special(Graph::LISTENERS);
                self.graph.writes.push((listeners, false, identifier.span));
            } else {
                // Held as a value: anything may call it, a computation included.
                self.decline(identifier.span);
            }
        }
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        let name = member.property.name.as_str();
        if name == "callee" || observer(name) {
            self.decline(member.span);
        }
        if name == "forEach" {
            self.iterate(member.span.start);
        }
        if REFLECTIVE.contains(&name) {
            self.graph.any_defined = true;
        }
        if ENUMERATORS.contains(&name) {
            let from = self.here(member.span.start);
            let any_name = self.graph.special(Graph::ANY_NAME);
            self.graph.edge(from, any_name);
        }
        if name == "refresh" {
            if self.graph.callees.contains(&member.span.start) {
                let from = self.here(member.span.start);
                let jsx = self.graph.in_jsx();
                let node = self.graph.node(from);
                self.graph.writes.push((node, jsx, member.span));
            } else {
                self.decline(member.span);
            }
        }
        self.read_name(member.span, name);
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        let from = self.here(member.span.start);
        // An element or a member the graph does not follow: any stored function.
        self.graph.escapes(from);
        match spelled(&member.expression) {
            Some(Some(name)) => {
                if name == "forEach" {
                    self.iterate(member.span.start);
                }
                self.read_name(member.span, &name);
            }
            Some(None) => {}
            // A key the module computes may name anything (`add` included).
            None => {
                self.graph.adders.push(member.span);
                let any_name = self.graph.special(Graph::ANY_NAME);
                self.graph.edge(from, any_name);
            }
        }
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        let name = static_key(&property.key);
        if name.is_some() {
            self.place(&property.value);
        }
        let value = self.definition(&property.value);
        self.define(name, value, false, property.span);
        walk::walk_object_property(self, property);
    }

    fn visit_object_method_property(&mut self, method: &ObjectMethodProperty<'a>) {
        let name = static_key(&method.key);
        if name.is_some() {
            self.graph.placed.insert(method.value.node_id());
        }
        let accessor = method.kind != ObjectMethodKind::Method;
        if let Some(function) = self.calls.function(method.value.node_id()) {
            self.define(name, Definition::Function(function), accessor, method.span);
        }
        walk::walk_object_method_property(self, method);
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        let name = static_key(&method.key);
        if name.is_some() {
            self.graph.placed.insert(method.value.node_id());
        }
        let accessor = matches!(
            method.kind,
            MethodDefinitionKind::Get | MethodDefinitionKind::Set
        );
        if let Some(function) = self.calls.function(method.value.node_id()) {
            self.define(name, Definition::Function(function), accessor, method.span);
        }
        walk::walk_method_definition(self, method);
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        let name = static_key(&property.key);
        if let Some(value) = &property.value {
            if name.is_some() {
                self.place(value);
            }
            let value = self.definition(value);
            self.define(name, value, false, property.span);
        }
        walk::walk_property_definition(self, property);
    }

    // Destructuring keys read their members.
    fn visit_binding_property(&mut self, property: &BindingProperty<'a>) {
        if let Some(name) = static_key(&property.key) {
            self.read_name(property.span, name);
        }
        walk::walk_binding_property(self, property);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.read_name(property.span, property.binding.name.as_str());
        walk::walk_assignment_target_property_identifier(self, property);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        property: &AssignmentTargetPropertyProperty<'a>,
    ) {
        if let Some(name) = static_key(&property.name) {
            self.read_name(property.span, name);
        }
        walk::walk_assignment_target_property_property(self, property);
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        // A native element: an intrinsic tag, not a custom element (whose own code, another
        // module's, may dispatch any event).
        let native = matches!(&element.name,
            JSXElementName::Identifier(name) if !name.name.contains('-'));
        self.graph.native.push(native);
        walk::walk_jsx_opening_element(self, element);
        self.graph.native.pop();
    }

    // A value given to a JSX attribute: a prop the component reads by name, or a listener
    // (`on…`, any case).
    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        let (name, event) = match &attribute.name {
            JSXAttributeName::Identifier(name) => {
                let name = name.name.as_str();
                let event = (name.len() > 2 && name.starts_with("on"))
                    .then(|| name[2..].to_ascii_lowercase());
                (name, event)
            }
            JSXAttributeName::NamespacedName(name) => {
                let event = matches!(name.namespace.name.as_str(), "on" | "oncapture")
                    .then(|| name.name.name.to_ascii_lowercase());
                (name.name.name.as_str(), event)
            }
        };
        let native = self.graph.native.last() == Some(&true);
        if let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
            && let Some(value) = container.expression.as_expression()
        {
            self.place(value);
            let definition = self.definition(value);
            let listener = name.len() > 2 && name[..2].eq_ignore_ascii_case("on");
            if listener {
                match definition {
                    Definition::Function(function) => self.graph.listeners.push(function),
                    Definition::Unknown => {
                        let listeners = self.graph.special(Graph::LISTENERS);
                        let escaped = self.graph.special(Graph::ESCAPED);
                        self.graph.link(listeners, escaped);
                    }
                    Definition::Inert => {}
                }
            }
            // A native element's listener: whether it waits for a user's input event.
            let handler = event.as_deref().filter(|_| native);
            if handler.is_some()
                && let Expression::Identifier(identifier) = value.get_inner_expression()
            {
                self.graph.handler_values.insert(identifier.span.start);
            }
            if let Definition::Function(function) = definition {
                let user = handler.is_some_and(|event| USER_EVENTS.contains(&event));
                let entry = self.graph.user.entry(function).or_insert(true);
                *entry = *entry && user;
            }
            self.define(Some(name), definition, false, attribute.span);
        }
        walk::walk_jsx_attribute(self, attribute);
    }

    // A function child: the component reads it as `children`.
    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        if let Some(value) = container.expression.as_expression()
            && let Some(function) = self.function_of(value)
        {
            self.place(value);
            self.define(
                Some("children"),
                Definition::Function(function),
                false,
                container.span,
            );
        }
        walk::walk_jsx_expression_container(self, container);
    }

    fn visit_jsx_member_expression(&mut self, member: &JSXMemberExpression<'a>) {
        let from = self.here(member.span.start);
        self.graph.escapes(from);
        self.read_name(member.span, member.property.name.as_str());
        walk::walk_jsx_member_expression(self, member);
    }

    // A mutation observer, a host loop or an adder named in a string.
    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        if let Some(value) = literal.value.as_str() {
            if value == "add" || value == "set" {
                self.graph.adders.push(literal.span);
            }
            if observer(value) || HOST_LOOPS.contains(&value) {
                self.decline(literal.span);
            }
        }
    }

    // A function stored by an assignment (`f = …`, `box.f = …`, `k[0] = …`), a member defined
    // by one (`box.f = g`), a listener assigned to an `on…` member (`el.onclick = …`).
    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left
            && target
                .reference_id
                .get()
                .is_none_or(|reference| self.scoping.get_reference(reference).symbol_id().is_none())
        {
            self.graph.assigned.insert(target.name.to_string());
        }
        if let AssignmentTarget::StaticMemberExpression(member) = &assignment.left {
            let name = member.property.name.as_str();
            let definition = self.definition(&assignment.right);
            if name.len() > 2 && name[..2].eq_ignore_ascii_case("on") {
                match definition {
                    Definition::Function(function) => self.graph.listeners.push(function),
                    Definition::Unknown => {
                        let listeners = self.graph.special(Graph::LISTENERS);
                        let escaped = self.graph.special(Graph::ESCAPED);
                        self.graph.link(listeners, escaped);
                    }
                    Definition::Inert => {}
                }
            }
            self.define(Some(name), definition, false, assignment.span);
        }
        if let AssignmentTarget::ComputedMemberExpression(member) = &assignment.left {
            match spelled(&member.expression) {
                Some(Some(name)) => {
                    let definition = self.definition(&assignment.right);
                    self.define(Some(&name), definition, false, assignment.span);
                }
                Some(None) => {}
                None => self.graph.any_defined = true,
            }
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_array_assignment_target(&mut self, target: &ArrayAssignmentTarget<'a>) {
        self.graph.pattern += 1;
        walk::walk_array_assignment_target(self, target);
        self.graph.pattern -= 1;
    }

    fn visit_object_assignment_target(&mut self, target: &ObjectAssignmentTarget<'a>) {
        self.graph.pattern += 1;
        walk::walk_object_assignment_target(self, target);
        self.graph.pattern -= 1;
    }

    // A member a destructuring assigns (`[o.f] = fs`): it may hold any stored function.
    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if self.graph.pattern > 0 {
            match target {
                SimpleAssignmentTarget::StaticMemberExpression(member) => {
                    self.define(
                        Some(member.property.name.as_str()),
                        Definition::Unknown,
                        false,
                        member.span,
                    );
                }
                SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                    match spelled(&member.expression) {
                        Some(Some(name)) => {
                            self.define(Some(&name), Definition::Unknown, false, member.span);
                        }
                        Some(None) => {}
                        None => self.graph.any_defined = true,
                    }
                }
                SimpleAssignmentTarget::PrivateFieldExpression(_) => {
                    self.graph.any_defined = true;
                }
                _ => {}
            }
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_property_key(&mut self, key: &PropertyKey<'a>) {
        // A key the module computes may define `add`, `next`, `then`, …: decline.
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
            self.decline(key.span());
        }
        walk::walk_property_key(self, key);
    }
}

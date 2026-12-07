//! Starvation ([`Starvation`], #274): whether the module's code may never end, so the event
//! loop never gets to a task it queued (a timer's callback, and later any F1 entry the host
//! runs in a task of its own).
//!
//! A task runs only once the current one and every microtask it queued end. The answer is
//! **silencing only**: [`Starvation::may_starve`] holds unless the module provably ends,
//! and a reader that needs a task to run declines wherever it holds.
//!
//! **What starves** (any one of these, anywhere in the module: the answer is module-wide and
//! position-blind):
//!
//! - **A loop that may not end**: any loop but a counted `for` (a `let`/`var` counter from a
//!   number literal, `<`/`<=` a literal up to 2^32, `++` or `+= 1`, written nowhere else), a
//!   `for … in`, or a `for … of` over an array literal with no spread; `for await`.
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
//!   decide; through the escaped node too): the flush spins while the write keeps scheduling (development throws "Potential
//!   Infinite Loop"); a tuple primitive whose setter the module may hold unseen.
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
//! - `b` written in `a` (but a timer's callback or a native handler: they run in a later task);
//! - `b`'s binding read in `a` (a plain binding, `Calls::bound`, or a declaration's or a
//!   named function expression's own name, never written);
//! - a member named `n` read in `a` (static, spelled computed, a destructuring key, a JSX
//!   member): every function defined under `n` (an object's or a class's member, a JSX
//!   attribute's function, a function assigned to a member `x.n = f`, `x["n"] = f`);
//! - the getter or result of a computation read in `a`: the computation's functions;
//! - a dispatch in `a` (`dispatchEvent`, `click`, …): `LISTENERS`, every listener;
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
//! follow (`{ f: g }`), and a listener the graph does not follow. A timer's callback and a
//! native handler never get an edge from it (they run in a later task, so a chain through
//! them lets other tasks run).
//!
//! Not seen, the premise: another module's code (an import's function may call back anything
//! it is given), and the host's own scheduling (a task source the host prefers forever, a
//! modal dialog the user never answers, a navigation before the timer fires).
//!
//! Cost: one walk (a binary search per reference, `Calls::enclosing`), then the graph's cycle
//! test, the escaped node's component, and its reach from the re-run roots, each linear in its
//! edges.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::Imports;
use crate::calls::{Calls, FnId, FunctionKind, Scheduled, When};

/// Whether the module's code may never end ([module documentation](self)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Starvation {
    may_starve: bool,
}

impl Starvation {
    /// One walk of `program` with its call graph, then the graph's tests.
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
            may_starve: walk.graph.may_starve(calls),
        }
    }

    /// For a module the facts do not walk: it may starve.
    pub fn unknown() -> Starvation {
        Starvation { may_starve: true }
    }

    /// Whether the module's code may never end, so no task it queues may run: silencing only,
    /// false where the module provably ends.
    pub fn may_starve(&self) -> bool {
        self.may_starve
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

/// The graph and what the walk saw.
struct Graph {
    /// The module's functions.
    functions: usize,
    edges: Vec<(u32, u32)>,
    names: FxHashMap<String, u32>,
    /// A loop that may not end, or another certain decline (`next`, `callee`, a host loop, a
    /// mutation observer, a setter held as a value).
    spins: bool,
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
    /// The setters (a tuple primitive's setter or a tuple held whole).
    writers: FxHashSet<SymbolId>,
    /// Each setter read as a callee or exported: its function, and whether JSX holds it.
    writes: Vec<(FnId, bool)>,
    /// A tuple primitive's call whose setter the facts do not bind (`Walk::declarator` clears
    /// those whose pattern leaves it out).
    unbound: FxHashSet<NodeId>,
    /// A primitive's getter or result, with the functions it was given (its computations).
    computes: FxHashMap<SymbolId, Vec<FnId>>,
    /// Each read of a primitive's getter or result: from where, and whether JSX holds it.
    computed: Vec<(FnId, bool, SymbolId)>,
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
    /// A live iteration with a callback (a `Set`'s or `Map`'s `forEach`, …).
    iterates: bool,
    /// An `add` or `set` the module may call.
    adds: bool,
    /// Each global called or given as an argument: from where, and its name.
    globals: Vec<(FnId, String)>,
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
        Graph {
            functions,
            edges: Vec::new(),
            names: FxHashMap::default(),
            spins: false,
            active: vec![false; functions],
            hops: vec![false; functions],
            implicit: Vec::new(),
            listeners: Vec::new(),
            stored: Vec::new(),
            placed: FxHashSet::default(),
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
            iterates: false,
            adds: false,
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

    /// An edge from `from`'s code to `to`, and from the re-run JSX code where JSX holds it.
    fn edge(&mut self, from: FnId, to: u32) {
        self.edges.push((self.node(from), to));
        if self.in_jsx() {
            self.edges.push((self.special(Self::RENDERED), to));
        }
    }

    /// An edge from `from`'s code to the escaped node.
    fn escapes(&mut self, from: FnId) {
        let escaped = self.special(Self::ESCAPED);
        self.edge(from, escaped);
    }

    /// The answer, once the walk is done.
    fn may_starve(mut self, calls: &Calls) -> bool {
        if self.spins || !self.unbound.is_empty() || (self.iterates && self.adds) {
            return true;
        }
        let escaped = self.special(Self::ESCAPED);
        // A global holds the host's function unless the module assigns it.
        for (from, name) in std::mem::take(&mut self.globals) {
            if self.assigned.contains(&name) {
                self.edges.push((self.node(from), escaped));
            }
        }
        for (id, function) in calls.ids().zip(calls.functions()) {
            // A function written in another may run once it does (a microtask's callback
            // before any timer), but a timer's callback runs in a later task (a chain of
            // timers lets the reported one run) and a native handler at a dispatch (reached
            // from code that dispatches, through `LISTENERS`, or reads its binding).
            let when = calls.when(id);
            let later = matches!(when, When::Scheduled(Scheduled::Timer | Scheduled::Handler));
            if let Some(parent) = function.parent
                && !later
            {
                self.edges.push((self.node(parent), self.node(id)));
            }
            if when == When::Scheduled(Scheduled::Handler) {
                self.listeners.push(id);
            }
            // A function literal stored where the graph does not follow it (a declaration
            // whose name is written included).
            let followed = match function.kind {
                FunctionKind::Module => true,
                _ => function
                    .node
                    .is_some_and(|node| self.placed.contains(&node)),
            };
            if !followed && !later {
                self.edges.push((escaped, self.node(id)));
            }
        }
        for function in std::mem::take(&mut self.stored) {
            if !matches!(
                calls.when(function),
                When::Scheduled(Scheduled::Timer | Scheduled::Handler)
            ) {
                self.edges.push((escaped, self.node(function)));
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
        if self.any_defined {
            self.edges.extend(names.iter().map(|&name| (name, escaped)));
        }
        self.edges
            .extend(names.into_iter().map(|name| (any_name, name)));
        let nodes = self.functions + Self::SPECIAL + self.names.len();
        let mut next: Vec<Vec<u32>> = vec![Vec::new(); nodes];
        let mut back: Vec<Vec<u32>> = vec![Vec::new(); nodes];
        let mut followed: Vec<Vec<u32>> = vec![Vec::new(); nodes];
        for &(from, to) in &self.edges {
            next[from as usize].push(to);
            back[to as usize].push(from);
            if from != escaped && to != escaped {
                followed[from as usize].push(to);
            }
        }
        // A cycle the graph follows: recursion, a microtask chain, a memo reading itself, a
        // re-dispatch.
        if cyclic(&followed) {
            return true;
        }
        // A cycle through the escaped node, with an asynchronous hop in its component.
        let from_escaped = reach(&next, vec![escaped]);
        let to_escaped = reach(&back, vec![escaped]);
        if (0..self.functions)
            .any(|index| self.hops[index] && from_escaped[index] && to_escaped[index])
        {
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
    /// The function whose own code holds `offset`.
    fn here(&self, offset: u32) -> FnId {
        self.calls.enclosing(offset)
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
    fn define(&mut self, name: Option<&str>, value: Definition, accessor: bool) {
        let Some(name) = name else {
            return;
        };
        match value {
            Definition::Function(function) => {
                if name == "next" {
                    self.graph.spins = true;
                }
                if accessor || IMPLICIT.contains(&name) {
                    self.graph.implicit.push(function);
                }
                let node = self.graph.name(name);
                let to = self.graph.node(function);
                self.graph.edges.push((node, to));
            }
            Definition::Unknown => {
                if name == "next" || IMPLICIT.contains(&name) {
                    self.graph.spins = true;
                }
                let node = self.graph.name(name);
                let escaped = self.graph.special(Graph::ESCAPED);
                self.graph.edges.push((node, escaped));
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
    fn read_name(&mut self, offset: u32, name: &str) {
        if name == "add" || name == "set" {
            self.graph.adds = true;
        }
        if REACTIONS.contains(&name) {
            let from = self.here(offset);
            self.graph.hops[from.index()] = true;
        }
        let from = self.here(offset);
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
        }
        let Expression::CallExpression(call) = init.get_inner_expression() else {
            return;
        };
        if let BindingPattern::ArrayPattern(pattern) = &declarator.id
            && pattern.elements.len() <= 1
            && pattern.rest.is_none()
        {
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
    fn named(&mut self, name: &str, offset: u32) {
        if observer(name) || HOST_LOOPS.contains(&name) {
            self.graph.spins = true;
        }
        match name {
            "Reflect" => {
                self.graph.adds = true;
                self.graph.any_defined = true;
            }
            "Iterator" => self.graph.iterates = true,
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
            }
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
            if DISPATCHES.contains(&name) {
                let listeners = self.graph.special(Graph::LISTENERS);
                self.graph.edge(from, listeners);
            }
            // A live iteration's callback: `Array.from(s, f)`, an iterator's helpers.
            if (name == "from" && call.arguments.len() >= 2)
                || (matches!(name, "keys" | "values" | "entries") && call.arguments.is_empty())
            {
                self.graph.iterates = true;
            }
            if name == "addEventListener"
                && let Some(listener) = call.arguments.get(1).and_then(Argument::as_expression)
            {
                match self.function_of(listener) {
                    Some(listener) => self.graph.listeners.push(listener),
                    None if !primitive(listener) => {
                        let listeners = self.graph.special(Graph::LISTENERS);
                        let escaped = self.graph.special(Graph::ESCAPED);
                        self.graph.edges.push((listeners, escaped));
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
            self.graph.iterates = true;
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
        self.graph.spins = true;
        walk::walk_while_statement(self, statement);
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        self.graph.spins = true;
        walk::walk_do_while_statement(self, statement);
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        if !counted(self.scoping, statement) {
            self.graph.spins = true;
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
            self.graph.spins = true;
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
            self.named(name, start);
            if invoked {
                self.graph.globals.push((from, name.to_owned()));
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
            self.graph.computed.push((from, jsx, symbol));
        }
        if self.graph.writers.contains(&symbol) || self.imports.is_solid(symbol, "refresh") {
            if self.graph.callees.contains(&start) {
                let jsx = self.graph.in_jsx();
                self.graph.writes.push((from, jsx));
            } else {
                // Held as a value: anything may call it, a computation included.
                self.graph.spins = true;
            }
        }
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        let name = member.property.name.as_str();
        if name == "callee" || observer(name) {
            self.graph.spins = true;
        }
        if name == "forEach" {
            self.graph.iterates = true;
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
                self.graph.writes.push((from, jsx));
            } else {
                self.graph.spins = true;
            }
        }
        self.read_name(member.span.start, name);
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        let from = self.here(member.span.start);
        // An element or a member the graph does not follow: any stored function.
        self.graph.escapes(from);
        match spelled(&member.expression) {
            Some(Some(name)) => {
                if name == "forEach" {
                    self.graph.iterates = true;
                }
                self.read_name(member.span.start, &name);
            }
            Some(None) => {}
            // A key the module computes may name anything (`add` included).
            None => {
                self.graph.adds = true;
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
        self.define(name, value, false);
        walk::walk_object_property(self, property);
    }

    fn visit_object_method_property(&mut self, method: &ObjectMethodProperty<'a>) {
        let name = static_key(&method.key);
        if name.is_some() {
            self.graph.placed.insert(method.value.node_id());
        }
        let accessor = method.kind != ObjectMethodKind::Method;
        if let Some(function) = self.calls.function(method.value.node_id()) {
            self.define(name, Definition::Function(function), accessor);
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
            self.define(name, Definition::Function(function), accessor);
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
            self.define(name, value, false);
        }
        walk::walk_property_definition(self, property);
    }

    // Destructuring keys read their members.
    fn visit_binding_property(&mut self, property: &BindingProperty<'a>) {
        if let Some(name) = static_key(&property.key) {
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
        if let Some(name) = static_key(&property.name) {
            self.read_name(property.span.start, name);
        }
        walk::walk_assignment_target_property_property(self, property);
    }

    // A value given to a JSX attribute: a prop the component reads by name, or a listener
    // (`on…`, any case).
    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        let name = match &attribute.name {
            JSXAttributeName::Identifier(name) => name.name.as_str(),
            JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
        };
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
                        self.graph.edges.push((listeners, escaped));
                    }
                    Definition::Inert => {}
                }
            }
            self.define(Some(name), definition, false);
        }
        walk::walk_jsx_attribute(self, attribute);
    }

    // A function child: the component reads it as `children`.
    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        if let Some(value) = container.expression.as_expression()
            && let Some(function) = self.function_of(value)
        {
            self.place(value);
            self.define(Some("children"), Definition::Function(function), false);
        }
        walk::walk_jsx_expression_container(self, container);
    }

    fn visit_jsx_member_expression(&mut self, member: &JSXMemberExpression<'a>) {
        let from = self.here(member.span.start);
        self.graph.escapes(from);
        self.read_name(member.span.start, member.property.name.as_str());
        walk::walk_jsx_member_expression(self, member);
    }

    // A mutation observer, a host loop or an adder named in a string.
    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        if let Some(value) = literal.value.as_str() {
            if value == "add" || value == "set" {
                self.graph.adds = true;
            }
            if observer(value) || HOST_LOOPS.contains(&value) {
                self.graph.spins = true;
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
                        self.graph.edges.push((listeners, escaped));
                    }
                    Definition::Inert => {}
                }
            }
            self.define(Some(name), definition, false);
        }
        if let AssignmentTarget::ComputedMemberExpression(member) = &assignment.left {
            match spelled(&member.expression) {
                Some(Some(name)) => {
                    let definition = self.definition(&assignment.right);
                    self.define(Some(&name), definition, false);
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
                    );
                }
                SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                    match spelled(&member.expression) {
                        Some(Some(name)) => self.define(Some(&name), Definition::Unknown, false),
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
            self.graph.spins = true;
        }
        walk::walk_property_key(self, key);
    }
}

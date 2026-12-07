//! The native-listener path (ruling HI + OD): a store write in the own code of a native
//! element's `onX` listener, where no draft of that store can be open when the listener runs.
//!
//! **The listener** ([`Candidate`]): the value of an `onX` attribute (`on:` and `oncapture:`
//! are compile errors in Solid 2.0.4) of a native element (a lower-case tag without a dash that
//! the DOM lays out: no universal renderer's), written in place as a function literal, or a
//! `const` or function declaration never written that holds one. Not the array form
//! (`onClick={[fn, data]}`), not a component's `onX` prop (the component's to call).
//!
//! **Invoked** (`Executes::enter_listeners`, `Entry::Listener`): the rule vouches the listener
//! runs once its element's tag runs (executes proves the tag, in the client build), for a
//! delegated event where the module loads (`delegateEvents([…])` is written at its end). A
//! premise vacuous for a report at the write: where the event never comes, the write never
//! runs. Withheld where the element is never mounted (fact M2, `CheckCx::never_delivered`; and
//! a JSX root discarded, for any event: [`Frame`]). The listener's own code only; the steps
//! before the write complete (executes), its event parameter's reads among them where F4
//! leaves the host's objects intact ([`Event`]; executes enters no listener where F4 does not
//! leave the listener built-ins intact): a member of the event (`e.key`), one of its
//! methods every event has (`e.preventDefault()`), a member of `e.target` or `e.currentTarget`
//! (an element while the event is dispatched). A condition on the event's data (`if (e.key ===
//! "Enter")`) is not proven: silent.
//!
//! **No draft open** (OD), all of:
//! - (a) no site of the module calls the listener (`Calls::when` is the handler role alone,
//!   `Calls::sites` empty: strict, even a site never proven to run, or the listener's own);
//! - (b) every call of the store's setter passes a function literal in place (or a `const`
//!   never written holding one) whose own code, and every local function it may call, does
//!   only what cannot dispatch an event ([`Own`]): draft reads and writes, `reconcile`,
//!   `Array.prototype`'s methods on draft values (no key of the module named as one),
//!   `Math`, `Object.keys`/`values`/`entries`, `Array.isArray`, arithmetic. Anything else (a
//!   call of another module's or of a parameter, a member call on another value, `flush`,
//!   `new`, JSX, `this`, a DOM write) silences every listener write of that store. P-H3/P-H4:
//!   `btn.click()` or `btn.focus()` inside the setter's callback runs the listener while the
//!   draft is open, and its write lands. Implicit code is ruled out: the callback reads no
//!   binding declared outside it but a primitive `const` ([`Summary::outer`]: another
//!   module's value, or props, stored in the draft and read, converted or iterated there runs
//!   its getter or hook); every plain store's seed is literal data ([`Shape::seeds`]);
//!   module-wide ([`Shape::hooks`]) no accessor, no conversion hook (`valueOf`, `toString`,
//!   `toJSON`), no computed function key, no `Proxy`, no definer; `Math` never written or
//!   aliased. `Array.prototype`, `Object`'s statics and `Object.prototype` are F4's premise of
//!   the store's creation already (`Completion::premised`);
//! - (c) the setter never escapes (every reference is a direct call's callee, no export) and
//!   the proxy is never nested into a store (P-H5: a setter of the store holding it opens its
//!   family): no bare reference in a `createStore`, `createOptimisticStore`,
//!   `createProjection` or `reconcile` call's arguments, nor in any store's setter call's. A
//!   bare reference anywhere else (a prop, an argument, an export) hands it to code that may
//!   nest it: then only where no code of the module may reach an element
//!   (`CheckCx::may_reach_elements`: a `ref`, a spread, ...), and the element's JSX root is
//!   returned through native elements and fragments only ([`Frame`]) A member chain of the proxy
//!   (`state.user`) is a child proxy, and another store's draft serving it opens the proxy's
//!   own store (Solid 2.0.4's `draftServe`): it counts as a bare reference unless its value is
//!   consumed where it stands ([`Scan::consumed`]: an operand, a test, a native element's
//!   child or attribute, a discarded statement, a write's target). A setter's callback assigns
//!   no binding declared outside it and throws only a primitive (either hands a draft value
//!   on). `createStore`, `createProjection` and `createOptimisticStore` imported under another
//!   name count as a projection; a namespace's `S.createStore` is read as the plain name;
//! - (d) no projection in the module (P-H6e: a projection's draft reads under `writeOverride`,
//!   and a getter it runs may dispatch; a derived `createStore(fn)` or
//!   `createOptimisticStore(fn)` is one; a store-making primitive named by a string, or
//!   destructured under another name, is taken for one).
//!
//! **Nothing else fires it**: Solid's `writeOverride` is global, so another module's projection
//! (whose draft read runs a getter), like another module's setter serving a child proxy it was
//! given, opens this store wherever it runs. What it may do there without touching this
//! module's elements must not fire the listener ([`Candidate`]): move focus or show a popover
//! elsewhere ([`IMPLICIT_EVENTS`]), dispatch at a node of its own in the element's subtree (the
//! subtree [`Seal`]ed: native elements, text, expression children that cannot be nodes), or call
//! back code of this module that reaches an element (`CheckCx::may_reach_elements`, for every
//! listener).
//!
//! Cost: two walks of the module, each node once, each function's own code checked three ways
//! ([`Mode`]); the closure of a setter's callback a memoized search over those summaries.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{Scoping, SymbolId};
use oxc_span::GetSpan;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeFlags;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::calls::{Calls, FnId, Scheduled, SolidPrimitive, When};
use solid_semantic::executes::Listener;

use crate::CheckCx;

/// `Array.prototype`'s methods a setter's callback may call on a draft value.
const ARRAY_METHODS: &[&str] = &[
    "at",
    "concat",
    "copyWithin",
    "entries",
    "every",
    "fill",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flat",
    "flatMap",
    "forEach",
    "includes",
    "indexOf",
    "join",
    "keys",
    "lastIndexOf",
    "map",
    "pop",
    "push",
    "reduce",
    "reduceRight",
    "reverse",
    "shift",
    "slice",
    "some",
    "sort",
    "splice",
    "toReversed",
    "toSorted",
    "toSpliced",
    "unshift",
    "values",
    "with",
];

/// Of [`ARRAY_METHODS`], those whose callback gets only the array's elements, their indices
/// and the array ([`Mode::Elements`]).
const ELEMENT_METHODS: &[&str] = &[
    "every",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flatMap",
    "forEach",
    "map",
    "some",
    "sort",
    "toSorted",
];

/// The store-making primitives, by name.
const STORE_MAKERS: &[&str] = &["createStore", "createProjection", "createOptimisticStore"];

/// The keys whose definition makes a value run code where it is converted or serialized.
const HOOK_KEYS: &[&str] = &["valueOf", "toString", "toJSON", "toLocaleString"];

/// The member names that define accessors or reshape objects.
const DEFINERS: &[&str] = &[
    "defineProperty",
    "defineProperties",
    "__defineGetter__",
    "__defineSetter__",
    "__proto__",
    "setPrototypeOf",
];

/// The events the user agent fires at an element when other code moves focus, shows a popover
/// or validates a form elsewhere, touching nothing of this module's: focus leaving it (`blur`,
/// `focusout`, and `change` where its value was edited), another popover's light dismiss
/// hiding its own (`beforetoggle`), a form around its returned root validated (`invalid`).
/// Another module's setter or projection may do so while its draft is open (Solid's
/// `writeOverride` is global): never vouched.
const IMPLICIT_EVENTS: &[&str] = &["blur", "focusout", "change", "beforetoggle", "invalid"];

/// The methods every `Event` has, which complete with no argument.
const EVENT_METHODS: &[&str] = &[
    "preventDefault",
    "stopPropagation",
    "stopImmediatePropagation",
    "composedPath",
];

/// What the rule vouches for: the listeners to enter, and the (listener, proxy) pairs whose
/// writes may be reported once executes proves them.
pub(super) struct Vouched {
    pub listeners: Vec<Listener>,
    pub writes: FxHashSet<(FnId, SymbolId)>,
}

/// The listener path's verdict for `found` (the depth-one writes, with their store's proxy):
/// `None` where no write is in a listener the rule may vouch for.
pub(super) fn vouched(cx: &CheckCx<'_, '_>, found: &[(Span, SymbolId)]) -> Option<Vouched> {
    let calls = cx.calls();
    if calls.opaque() || cx.depth().is_err() {
        return None;
    }
    // A write in a function the handler role alone runs (OD a's first half), before any walk.
    let held: Vec<(FnId, SymbolId)> = found
        .iter()
        .map(|&(target, store)| (calls.enclosing(target.start), store))
        .filter(|&(function, _)| {
            calls.when(function) == When::Scheduled(Scheduled::Handler)
                && calls.sites(function).is_empty()
        })
        .collect();
    if held.is_empty() {
        return None;
    }
    let program = &cx.module.program;
    let scoping = &cx.facts.scoping;
    let mut shape = Shape::new(scoping);
    shape.visit_program(program);
    if shape.projection {
        return None;
    }
    // Each proven store's proxy and setter (the standard tuple: OD b and c read the setter).
    let mut setters: FxHashMap<SymbolId, SymbolId> = FxHashMap::default();
    for (_, call) in calls.primitive_calls() {
        if call.proven
            && matches!(
                call.primitive,
                SolidPrimitive::CreateStore | SolidPrimitive::CreateOptimisticStore
            )
            && let (Some(getter), Some(setter)) = (call.getter, call.setter)
        {
            setters.insert(getter, setter);
        }
    }
    let reconcile: FxHashSet<SymbolId> = scoping
        .symbol_ids()
        .filter(|&symbol| {
            cx.solid_host().unproven.is_none()
                && cx.imports().from_solid(symbol)
                && cx
                    .imports()
                    .get(symbol)
                    .is_some_and(|import| import.imported == "reconcile")
        })
        .collect();
    let proxies: FxHashSet<SymbolId> = held.iter().map(|&(_, store)| store).collect();
    // The held writes' proxies by listener function: one lookup per candidate.
    let mut held_in: FxHashMap<FnId, Vec<SymbolId>> = FxHashMap::default();
    for &(function, proxy) in &held {
        held_in.entry(function).or_default().push(proxy);
    }
    let native =
        |tag: &str| !cx.options.universal_tag(tag) && !cx.render_config().may_be_universal(tag);
    let mut scan = Scan {
        scoping,
        calls,
        native: &native,
        reconcile: &reconcile,
        proxies: &proxies,
        exported: &shape.exported,
        setter_symbols: setters.values().copied().collect(),
        summaries: FxHashMap::default(),
        member_refs: FxHashSet::default(),
        callee_refs: FxHashSet::default(),
        targets: FxHashSet::default(),
        consumed: FxHashSet::default(),
        nest: 0,
        in_setter: 0,
        nested: FxHashSet::default(),
        passed: FxHashSet::default(),
        escaped: FxHashSet::default(),
        setter_calls: FxHashMap::default(),
        roots: FxHashMap::default(),
        frames: Vec::new(),
        seals: Vec::new(),
        candidates: Vec::new(),
        functions: Vec::new(),
        events: FxHashMap::default(),
    };
    scan.visit_program(program);
    // OD b's built-ins: `Math` never written or aliased. `Array.prototype` (draft arrays'
    // methods, `for … of`, spreads), `Object`'s statics and `Object.prototype` (a draft object
    // converted) are F4's premise of the store's creation (`Completion::premised`): where F4
    // does not leave them intact, executes proves no write of the store.
    let builtins = !shape.math;
    let mut closure = Closure {
        summaries: &scan.summaries,
        shape: &shape,
        memo: FxHashMap::default(),
    };
    // OD b and c, per proxy.
    let closed: FxHashSet<SymbolId> = proxies
        .iter()
        .copied()
        .filter(|proxy| {
            let Some(&setter) = setters.get(proxy) else {
                return false;
            };
            builtins
                && !shape.hooks
                && !shape.seeds
                && !scan.nested.contains(proxy)
                && !scan.escaped.contains(&setter)
                && !shape.exported.contains(&setter)
                && scan.setter_calls.get(&setter).is_none_or(|calls| {
                    calls.iter().all(|callback| {
                        callback.is_some_and(|callback| closure.holds(callback, Mode::Draft))
                    })
                })
        })
        .collect();
    if closed.is_empty() {
        return None;
    }
    let passed = |proxy: SymbolId| scan.passed.contains(&proxy) || shape.exported.contains(&proxy);
    // Where code of the module may reach an element, another module's open draft (its
    // setter's, or any projection's: `writeOverride` is global) may call it back: a prop's
    // getter, a callback, an export.
    let reach = cx.may_reach_elements();
    // F4-b: the event is the host's: no event constructor named as a value (a dispatch's
    // event may be any object). Where F4 does not leave the listener built-ins intact,
    // executes enters no listener; the target's members and `Object.prototype`'s are left as
    // the host made them by OD b's `Shape::hooks` (replacing an accessor takes a definer).
    let events_intact = !scoping
        .root_unresolved_references()
        .iter()
        .any(|(name, references)| {
            name.ends_with("Event")
                && references
                    .iter()
                    .any(|&reference| scoping.get_reference(reference).flags().is_value())
        });
    // A listener's write is vouched where every element and event it listens on holds: one
    // `const` on an element whose subtree is not sealed, or for `blur` too, runs there.
    let mut runs: Vec<&Candidate> = Vec::new();
    let mut admitted: FxHashSet<(FnId, SymbolId)> = FxHashSet::default();
    let mut vetoed: FxHashSet<(FnId, SymbolId)> = FxHashSet::default();
    for candidate in &scan.candidates {
        solid_kernel::work::tick();
        let Some(held) = held_in.get(&candidate.function) else {
            continue;
        };
        if candidate.discarded || cx.never_delivered(candidate.attribute) {
            continue;
        }
        runs.push(candidate);
        let fired = reach
            || !candidate.sealed
            || IMPLICIT_EVENTS.contains(&candidate.event.as_str())
            || candidate.reads.iter().any(|&proxy| passed(proxy));
        for &proxy in held {
            solid_kernel::work::tick();
            if !fired && closed.contains(&proxy) && (!passed(proxy) || candidate.placed) {
                admitted.insert((candidate.function, proxy));
            } else {
                vetoed.insert((candidate.function, proxy));
            }
        }
    }
    let writes: FxHashSet<(FnId, SymbolId)> = admitted.difference(&vetoed).copied().collect();
    let mut listeners = Vec::new();
    for candidate in runs {
        solid_kernel::work::tick();
        if !held_in[&candidate.function]
            .iter()
            .any(|&proxy| writes.contains(&(candidate.function, proxy)))
        {
            continue;
        }
        let mut vouched = Vec::new();
        if events_intact
            && let Some(event) = scan.events.get(&candidate.function)
            && event
                .parameter
                .is_some_and(|parameter| !scoping.symbol_is_mutated(parameter))
        {
            vouched = event.spans.clone();
            vouched.sort_unstable_by_key(|span| (span.start, span.end));
            vouched.dedup();
        }
        listeners.push(Listener {
            function: candidate.function,
            tag: candidate.tag,
            // Every event taken as delegated (Solid's list is not read): the module must load.
            delegated: true,
            vouched,
        });
    }
    if writes.is_empty() {
        return None;
    }
    Some(Vouched { listeners, writes })
}

/// A native element's `onX` listener (the module documentation).
struct Candidate {
    function: FnId,
    tag: Span,
    attribute: Span,
    /// The element's JSX root is returned, through native elements and fragments written in
    /// place: nothing hands the element to other code.
    placed: bool,
    /// The element's JSX root is discarded (an expression statement, or the initializer of a
    /// binding nothing reads, not exported), through native elements and fragments: nothing
    /// mounts it.
    discarded: bool,
    /// The event, lower case (`onFocusOut`: `focusout`).
    event: String,
    /// No node of other code can be in the element's subtree, nor handed out of it ([`Seal`]):
    /// an event other code dispatches at its own node there bubbles to the listener.
    sealed: bool,
    /// The proxies whose member chains are its subtree's expression children: store data
    /// where the proxy is never handed on.
    reads: Vec<SymbolId>,
}

/// A native element's subtree, as walked: [`Candidate::sealed`] and [`Candidate::reads`].
struct Seal {
    /// Only native elements, text and expression children that cannot be nodes; no `ref` and
    /// no spread anywhere in it.
    sealed: bool,
    reads: Vec<SymbolId>,
}

/// A listener's event parameter and the spans of its reads [`Vouched`] (the module
/// documentation).
#[derive(Default)]
struct Event {
    parameter: Option<SymbolId>,
    spans: Vec<Span>,
}

/// Where a JSX root stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Root {
    Returned,
    Discarded,
}

/// The JSX element, fragment or expression container being walked.
#[derive(Clone, Copy)]
enum Frame {
    /// A native element or a fragment: its element children go where it goes.
    Tree { placed: bool, discarded: bool },
    /// A component, or an expression container: what it holds is handed on.
    Other,
}

/// The module-wide facts OD reads, from one walk.
struct Shape<'s> {
    scoping: &'s Scoping,
    /// Code may run where a value is read, converted or serialized: an accessor, a conversion
    /// hook key, a computed key holding a function, `Proxy`, a definer ([`DEFINERS`]).
    hooks: bool,
    /// A projection: `createProjection`, `createOptimisticStore`, or a `createStore` whose
    /// first argument is no object or array literal (named so, or referenced otherwise).
    projection: bool,
    /// The static keys the module defines (object and class members, member assignments).
    keys: FxHashSet<String>,
    /// The `const` bindings initialized with a primitive literal ([`primitive`]).
    inert: FxHashSet<SymbolId>,
    /// A plain store's seed holds more than literal data ([`Shape::pure`]): a value of other code,
    /// whose getters a draft read runs.
    seeds: bool,
    /// The bindings exported by a declaration or a specifier.
    exported: FxHashSet<SymbolId>,
    /// The global `Math` is read other than as a static member's object, or written.
    math: bool,
    /// The member targets of assignments, updates and `delete`s, by start.
    targets: FxHashSet<u32>,
    /// The global `Math`'s references that are a static member read's object.
    math_reads: FxHashSet<ReferenceId>,
    /// The `createStore` references that are a call's callee with a literal (or no) seed.
    plain_stores: FxHashSet<ReferenceId>,
    /// The `X.createStore` members (by start) that are such a call's callee.
    plain_store_members: FxHashSet<u32>,
}

impl<'s> Shape<'s> {
    fn new(scoping: &'s Scoping) -> Self {
        Shape {
            scoping,
            hooks: false,
            projection: false,
            keys: FxHashSet::default(),
            inert: FxHashSet::default(),
            seeds: false,
            exported: FxHashSet::default(),
            math: false,
            targets: FxHashSet::default(),
            math_reads: FxHashSet::default(),
            plain_stores: FxHashSet::default(),
            plain_store_members: FxHashSet::default(),
        }
    }

    /// A key the module defines; `function`: its value may be a function.
    fn key(&mut self, key: &PropertyKey<'_>, function: bool) {
        match key.static_name() {
            Some(name) => match name.as_str() {
                Some(name) => {
                    if HOOK_KEYS.contains(&name) || DEFINERS.contains(&name) {
                        self.hooks = true;
                    }
                    self.keys.insert(name.to_owned());
                }
                None => self.hooks = true,
            },
            None if key.is_computed() && function => self.hooks = true,
            None => {}
        }
    }

    /// A `const` declarator initialized with a primitive literal.
    fn literal(&mut self, declarator: &VariableDeclarator<'_>) {
        if let BindingPattern::BindingIdentifier(identifier) = &declarator.id
            && let Some(symbol) = identifier.symbol_id.get()
            && declarator.init.as_ref().is_some_and(primitive)
        {
            self.inert.insert(symbol);
        }
    }

    /// Literal data, all through: primitives, and arrays and objects of them (no getter, no
    /// spread, no computed key, no `__proto__`, no binding but the global `undefined`).
    fn pure(&self, expression: &Expression<'_>) -> bool {
        solid_kernel::work::tick();
        match expression.get_inner_expression() {
            Expression::Identifier(identifier) => {
                identifier.name == "undefined"
                    && identifier.reference_id.get().is_some_and(|reference| {
                        self.scoping.get_reference(reference).symbol_id().is_none()
                    })
            }
            Expression::ArrayExpression(array) => {
                array.elements.iter().all(|element| match element {
                    ArrayExpressionElement::Elision(_) => true,
                    ArrayExpressionElement::SpreadElement(_) => false,
                    element => element
                        .as_expression()
                        .is_some_and(|element| self.pure(element)),
                })
            }
            Expression::ObjectExpression(object) => {
                object.properties.iter().all(|property| match property {
                    ObjectPropertyKind::ObjectProperty(property) => {
                        !property.key.is_computed()
                            && property
                                .key
                                .static_name()
                                .is_some_and(|name| name.as_str() != Some("__proto__"))
                            && self.pure(&property.value)
                    }
                    _ => false,
                })
            }
            expression => primitive(expression),
        }
    }

    fn target(&mut self, target: &SimpleAssignmentTarget<'_>) {
        if let Some(member) = target.as_member_expression() {
            self.targets.insert(member.span().start);
            match member.static_property_name().map(|name| name.as_str()) {
                Some(Some(name)) => {
                    self.keys.insert(name.to_owned());
                }
                Some(None) => self.hooks = true,
                None => {}
            }
        }
    }
}

/// Whether `expression` is plain data where it is a computed key's value: no function.
fn data(expression: &Expression<'_>) -> bool {
    matches!(
        expression.get_inner_expression(),
        Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::ArrayExpression(_)
            | Expression::ObjectExpression(_)
    )
}

/// A primitive literal: no code runs where it is read or converted.
fn primitive(expression: &Expression<'_>) -> bool {
    match expression.get_inner_expression() {
        Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::StringLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        Expression::UnaryExpression(unary) => {
            matches!(
                unary.operator,
                UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus | UnaryOperator::LogicalNot
            ) && primitive(&unary.argument)
        }
        _ => false,
    }
}

impl<'a> Visit<'a> for Shape<'_> {
    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        solid_kernel::work::tick();
        self.key(&property.key, !data(&property.value));
        walk::walk_object_property(self, property);
    }

    fn visit_object_method_property(&mut self, method: &ObjectMethodProperty<'a>) {
        if method.kind != ObjectMethodKind::Method {
            self.hooks = true;
        }
        self.key(&method.key, true);
        walk::walk_object_method_property(self, method);
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        if matches!(
            method.kind,
            MethodDefinitionKind::Get | MethodDefinitionKind::Set
        ) {
            self.hooks = true;
        }
        self.key(&method.key, true);
        walk::walk_method_definition(self, method);
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        let function = property.value.as_ref().is_none_or(|value| !data(value));
        self.key(&property.key, function);
        walk::walk_property_definition(self, property);
    }

    fn visit_accessor_property(&mut self, property: &AccessorProperty<'a>) {
        self.hooks = true;
        walk::walk_accessor_property(self, property);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        solid_kernel::work::tick();
        let name = member.property.name.as_str();
        if DEFINERS.contains(&name) {
            self.hooks = true;
        }
        if matches!(name, "createProjection" | "createOptimisticStore")
            || (name == "createStore" && !self.plain_store_members.contains(&member.span.start))
        {
            self.projection = true;
        }
        if let Expression::Identifier(object) = &member.object
            && object.name == "Math"
            && !self.targets.contains(&member.span.start)
            && let Some(reference) = object.reference_id.get()
        {
            self.math_reads.insert(reference);
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if let Some(name) = member.static_property_name()
            && name.as_str().is_none_or(|name| DEFINERS.contains(&name))
        {
            self.hooks = true;
        }
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if let Some(target) = assignment.left.as_simple_assignment_target() {
            self.target(target);
            // `obj[k] = fn` may define a hook under any key.
            if matches!(target, SimpleAssignmentTarget::ComputedMemberExpression(_))
                && !data(&assignment.right)
                && !matches!(
                    assignment.right.get_inner_expression(),
                    Expression::Identifier(_)
                        | Expression::StaticMemberExpression(_)
                        | Expression::ComputedMemberExpression(_)
                        | Expression::BinaryExpression(_)
                        | Expression::UnaryExpression(_)
                        | Expression::UpdateExpression(_)
                )
            {
                self.hooks = true;
            }
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        self.target(&update.argument);
        walk::walk_update_expression(self, update);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete
            && let Some(member) = unary.argument.as_member_expression()
        {
            self.targets.insert(member.span().start);
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        let literal_seed = !call.optional
            && call.arguments.first().is_none_or(|first| {
                first.as_expression().is_some_and(|first| {
                    matches!(
                        first.get_inner_expression(),
                        Expression::ObjectExpression(_) | Expression::ArrayExpression(_)
                    )
                })
            });
        // A namespace's `S.createStore({ … })`: a plain store too, its seed read as one.
        if literal_seed
            && let Expression::StaticMemberExpression(callee) = &call.callee
            && callee.property.name == "createStore"
        {
            self.plain_store_members.insert(callee.span.start);
            if call
                .arguments
                .first()
                .and_then(Argument::as_expression)
                .is_some_and(|seed| !self.pure(seed))
            {
                self.seeds = true;
            }
        }
        if let Expression::Identifier(callee) = call.callee.get_inner_expression()
            && callee.name == "createStore"
            && literal_seed
            && let Some(reference) = callee.reference_id.get()
        {
            self.plain_stores.insert(reference);
            if call
                .arguments
                .first()
                .and_then(Argument::as_expression)
                .is_some_and(|seed| !self.pure(seed))
            {
                self.seeds = true;
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let name = identifier.name.as_str();
        let reference = identifier.reference_id.get();
        match name {
            "createProjection" | "createOptimisticStore" => self.projection = true,
            "createStore" => {
                if reference.is_none_or(|reference| !self.plain_stores.contains(&reference)) {
                    self.projection = true;
                }
            }
            "Proxy" => self.hooks = true,
            "Math" => {
                let unresolved = reference.is_none_or(|reference| {
                    self.scoping.get_reference(reference).symbol_id().is_none()
                });
                if unresolved
                    && reference.is_none_or(|reference| !self.math_reads.contains(&reference))
                {
                    self.math = true;
                }
            }
            _ => {}
        }
    }

    /// A store-making primitive's name as a string (`S["createProjection"]`,
    /// `Reflect.get(S, "createStore")`): its calls are not read, so taken for a projection.
    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        if literal
            .value
            .as_str()
            .is_some_and(|value| STORE_MAKERS.contains(&value))
        {
            self.projection = true;
        }
    }

    fn visit_template_literal(&mut self, template: &TemplateLiteral<'a>) {
        if template.quasis.iter().any(|quasi| {
            quasi
                .value
                .cooked
                .and_then(|cooked| cooked.as_str())
                .is_some_and(|cooked| STORE_MAKERS.contains(&cooked))
        }) {
            self.projection = true;
        }
        walk::walk_template_literal(self, template);
    }

    /// `const { createProjection: cp } = S`: read under another name, so a projection.
    fn visit_binding_property(&mut self, property: &BindingProperty<'a>) {
        if !property.shorthand
            && property.key.static_name().is_some_and(|name| {
                name.as_str()
                    .is_some_and(|name| STORE_MAKERS.contains(&name))
            })
        {
            self.projection = true;
        }
        walk::walk_binding_property(self, property);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        property: &AssignmentTargetPropertyProperty<'a>,
    ) {
        if property.name.static_name().is_some_and(|name| {
            name.as_str()
                .is_some_and(|name| STORE_MAKERS.contains(&name))
        }) {
            self.projection = true;
        }
        walk::walk_assignment_target_property_property(self, property);
    }

    /// A store-making primitive imported under another name: its calls are not read (a
    /// projection, a derived store, a seed of other code), so taken for a projection.
    fn visit_import_specifier(&mut self, specifier: &ImportSpecifier<'a>) {
        let imported = specifier.imported.name();
        if matches!(
            imported.as_str(),
            "createStore" | "createProjection" | "createOptimisticStore"
        ) && specifier.local.name != imported
        {
            self.projection = true;
        }
        walk::walk_import_specifier(self, specifier);
    }

    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        match &export.declaration {
            Declaration::VariableDeclaration(declaration) => {
                for declarator in &declaration.declarations {
                    for identifier in declarator.id.get_binding_identifiers() {
                        if let Some(symbol) = identifier.symbol_id.get() {
                            self.exported.insert(symbol);
                        }
                    }
                }
            }
            Declaration::FunctionDeclaration(function) => {
                if let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get()) {
                    self.exported.insert(symbol);
                }
            }
            Declaration::ClassDeclaration(class) => {
                if let Some(symbol) = class.id.as_ref().and_then(|id| id.symbol_id.get()) {
                    self.exported.insert(symbol);
                }
            }
            _ => {}
        }
        walk::walk_export_declaration(self, export);
    }

    fn visit_export_named_declaration(&mut self, export: &ExportNamedDeclaration<'a>) {
        for specifier in &export.specifiers {
            if let ModuleExportName::IdentifierReference(local) = &specifier.local
                && let Some(symbol) = local
                    .reference_id
                    .get()
                    .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            {
                self.exported.insert(symbol);
            }
        }
        walk::walk_export_named_declaration(self, export);
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        if let Some(Expression::Identifier(local)) = export.declaration.as_expression()
            && let Some(symbol) = local
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        {
            self.exported.insert(symbol);
        }
        walk::walk_export_default_declaration(self, export);
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.kind == VariableDeclarationKind::Const {
            for declarator in &declaration.declarations {
                self.literal(declarator);
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_program(&mut self, program: &Program<'a>) {
        walk::walk_program(self, program);
        let exported = std::mem::take(&mut self.exported);
        self.exported = exported;
    }
}

/// How a function's own code is checked ([`Own`]): which parameters hold draft values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Mode {
    /// None: a helper, or a function literal written inside.
    Plain,
    /// The first: a setter's callback.
    Draft,
    /// Every one: the callback of one of [`ELEMENT_METHODS`] on a draft array.
    Elements,
}

/// One function's own code, checked in one [`Mode`].
#[derive(Default)]
struct Summary {
    ok: bool,
    /// The functions it may call (or creates, which may be called), each in its mode.
    callees: Vec<(FnId, Mode)>,
    /// The bindings declared outside it whose values it reads, which must be primitive
    /// `const`s ([`Shape::inert`]): any other may hold another module's value, whose getter
    /// or conversion hook runs where it is read, converted, iterated or stored in the draft.
    outer: Vec<SymbolId>,
    /// The [`ARRAY_METHODS`] it calls on draft values, which the module must define on
    /// nothing ([`Shape::keys`]).
    methods: Vec<String>,
}

/// The memoized closure of the summaries (OD b).
struct Closure<'c, 's> {
    summaries: &'c FxHashMap<(FnId, Mode), Summary>,
    shape: &'c Shape<'s>,
    memo: FxHashMap<(FnId, Mode), bool>,
}

impl Closure<'_, '_> {
    /// Whether `function` in `mode`, and everything it may call, only does what cannot
    /// dispatch. A cycle holds where every member does (nothing else runs).
    fn holds(&mut self, function: FnId, mode: Mode) -> bool {
        let mut stack = vec![(function, mode)];
        let mut seen: FxHashSet<(FnId, Mode)> = FxHashSet::default();
        while let Some(key) = stack.pop() {
            solid_kernel::work::tick();
            if let Some(&known) = self.memo.get(&key) {
                if !known {
                    self.memo.insert((function, mode), false);
                    return false;
                }
                continue;
            }
            if !seen.insert(key) {
                continue;
            }
            let Some(summary) = self.summaries.get(&key) else {
                self.memo.insert((function, mode), false);
                return false;
            };
            let ok = summary.ok
                && summary
                    .outer
                    .iter()
                    .all(|symbol| self.shape.inert.contains(symbol))
                && summary
                    .methods
                    .iter()
                    .all(|name| !self.shape.keys.contains(name));
            if !ok {
                self.memo.insert(key, false);
                self.memo.insert((function, mode), false);
                return false;
            }
            stack.extend(summary.callees.iter().copied());
        }
        for key in seen {
            self.memo.insert(key, true);
        }
        true
    }
}

/// The second walk: the listeners, their event reads, the summaries, and the uses of the
/// proxies and setters.
struct Scan<'s, 'n> {
    scoping: &'s Scoping,
    calls: &'s Calls,
    native: &'n dyn Fn(&str) -> bool,
    reconcile: &'n FxHashSet<SymbolId>,
    proxies: &'n FxHashSet<SymbolId>,
    exported: &'n FxHashSet<SymbolId>,
    setter_symbols: FxHashSet<SymbolId>,
    summaries: FxHashMap<(FnId, Mode), Summary>,
    /// The references that are a member expression's object.
    member_refs: FxHashSet<ReferenceId>,
    /// The references that are a call's callee.
    callee_refs: FxHashSet<ReferenceId>,
    /// The member targets of assignments, updates and `delete`s, by start.
    targets: FxHashSet<u32>,
    /// The member chains (`state.a.b`, by their root's start) whose value is consumed where it
    /// stands: an operand, a test, a native element's child or attribute, a discarded
    /// statement. Anywhere else a member of a proxy is a child proxy handed on (another
    /// store's draft serving it opens the proxy's own store: OD c).
    consumed: FxHashSet<u32>,
    /// Inside a store-making or `reconcile` call's arguments.
    nest: usize,
    /// Inside a setter call's arguments.
    in_setter: usize,
    /// The proxies with a bare reference where a store may hold it (OD c).
    nested: FxHashSet<SymbolId>,
    /// The proxies with a bare reference anywhere else.
    passed: FxHashSet<SymbolId>,
    /// The setters with a reference other than a call's callee.
    escaped: FxHashSet<SymbolId>,
    /// Each setter's calls: the callback each passes, where it is one OD b reads.
    setter_calls: FxHashMap<SymbolId, Vec<Option<FnId>>>,
    /// The JSX roots' standing, by start.
    roots: FxHashMap<u32, Root>,
    frames: Vec<Frame>,
    /// The native elements being walked, innermost last.
    seals: Vec<Seal>,
    candidates: Vec<Candidate>,
    /// The functions being walked, with their plain first parameter.
    functions: Vec<(FnId, Option<SymbolId>)>,
    events: FxHashMap<FnId, Event>,
}

impl Scan<'_, '_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
    }

    /// The function a listener attribute's value is (the module documentation).
    fn listener(&self, value: &Expression<'_>) -> Option<FnId> {
        match value.get_inner_expression() {
            Expression::ArrowFunctionExpression(arrow) => self.calls.function(arrow.node_id()),
            Expression::FunctionExpression(function) => self.calls.function(function.node_id()),
            Expression::Identifier(identifier) => {
                let symbol = self.symbol(identifier)?;
                let flags = self.scoping.symbol_flags(symbol);
                if !(flags.is_const_variable() || flags.is_function()) {
                    return None;
                }
                self.calls.bound(symbol)
            }
            _ => None,
        }
    }

    /// Enters a function: its summaries, and its plain first parameter.
    fn function(&mut self, id: Option<FnId>, params: &FormalParameters<'_>, body: Body<'_, '_>) {
        let first =
            params
                .items
                .first()
                .and_then(|param| match (&param.pattern, &param.initializer) {
                    (BindingPattern::BindingIdentifier(identifier), None) => {
                        identifier.symbol_id.get()
                    }
                    _ => None,
                });
        if let Some(id) = id {
            for mode in [Mode::Plain, Mode::Draft, Mode::Elements] {
                solid_kernel::work::tick();
                let mut own = Own {
                    scoping: self.scoping,
                    calls: self.calls,
                    reconcile: self.reconcile,
                    span: self.calls.get(id).span,
                    rooted: FxHashSet::default(),
                    summary: Summary {
                        ok: true,
                        ..Summary::default()
                    },
                };
                own.parameters(params, mode);
                match body {
                    Body::Statements(statements) => own.statements(statements),
                    Body::Expression(expression) => {
                        own.expression(expression);
                    }
                    Body::None => own.summary.ok = false,
                }
                self.summaries.insert((id, mode), own.summary);
            }
            self.functions.push((id, first));
        }
    }

    /// The standing of the JSX element or fragment at `span`, and its frame for what it holds.
    fn standing(&self, span: Span) -> (bool, bool) {
        match self.frames.last() {
            Some(Frame::Tree { placed, discarded }) => (*placed, *discarded),
            Some(Frame::Other) => (false, false),
            None => match self.roots.get(&span.start) {
                Some(Root::Returned) => (true, false),
                Some(Root::Discarded) => (false, true),
                None => (false, false),
            },
        }
    }

    /// `expression`'s value is consumed where it stands ([`Scan::consumed`]): a member chain
    /// written as one, down to a name.
    fn consume(&mut self, expression: &Expression<'_>) {
        let mut current = expression;
        while let Some(member) = current.as_member_expression() {
            if matches!(member, MemberExpression::PrivateFieldExpression(_)) {
                return;
            }
            current = member.object();
        }
        if let Expression::Identifier(root) = current
            && matches!(
                expression,
                Expression::StaticMemberExpression(_) | Expression::ComputedMemberExpression(_)
            )
        {
            self.consumed.insert(root.span.start);
        }
    }

    fn event_read(&mut self, span: Span) {
        if let Some(&(function, _)) = self.functions.last() {
            self.events.entry(function).or_default().spans.push(span);
        }
    }

    /// Unseals the innermost native element being walked.
    fn unseal(&mut self) {
        if let Some(seal) = self.seals.last_mut() {
            seal.sealed = false;
        }
    }

    /// A JSX child of a native element or a fragment: what it may put in the subtree.
    fn seal_child(&mut self, child: &JSXChild<'_>) {
        match child {
            JSXChild::Text(_) | JSXChild::Fragment(_) => {}
            // A native child's own seal folds into this one when it ends.
            JSXChild::Element(element) => {
                if !self.is_native(&element.opening_element.name) {
                    self.unseal();
                }
            }
            JSXChild::ExpressionContainer(container) => {
                if let Some(expression) = container.expression.as_expression() {
                    let mut reads = Vec::new();
                    if self.inert(expression, &mut reads) {
                        if let Some(seal) = self.seals.last_mut() {
                            seal.reads.extend(reads);
                        }
                    } else {
                        self.unseal();
                    }
                }
            }
            JSXChild::Spread(_) => self.unseal(),
        }
    }

    /// Whether `expression`'s value can be no node: a primitive, or a member chain of a proxy
    /// (pushed to `reads`: store data where the proxy is never handed on).
    fn inert(&self, expression: &Expression<'_>, reads: &mut Vec<SymbolId>) -> bool {
        match expression.get_inner_expression() {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::BinaryExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::UpdateExpression(_) => true,
            Expression::ConditionalExpression(conditional) => {
                self.inert(&conditional.consequent, reads)
                    && self.inert(&conditional.alternate, reads)
            }
            // `a && b` yields `a` only where it is falsy: never a node.
            Expression::LogicalExpression(logical) => {
                (logical.operator == LogicalOperator::And || self.inert(&logical.left, reads))
                    && self.inert(&logical.right, reads)
            }
            expression => {
                let mut current = expression;
                while let Some(member) = current.as_member_expression() {
                    if matches!(member, MemberExpression::PrivateFieldExpression(_)) {
                        return false;
                    }
                    current = member.object();
                }
                match current {
                    Expression::Identifier(root)
                        if !std::ptr::eq(current, expression)
                            && self
                                .symbol(root)
                                .is_some_and(|symbol| self.proxies.contains(&symbol)) =>
                    {
                        reads.extend(self.symbol(root));
                        true
                    }
                    _ => false,
                }
            }
        }
    }

    /// A native element's tag: lower case, no dash, the DOM's.
    fn is_native(&self, name: &JSXElementName<'_>) -> bool {
        match name {
            JSXElementName::Identifier(tag) => {
                let tag = tag.name.as_str();
                !tag.contains('-') && (self.native)(tag)
            }
            _ => false,
        }
    }

    /// Whether `identifier` is the current function's plain first parameter.
    fn is_event(&self, identifier: &IdentifierReference<'_>) -> bool {
        let symbol = self.symbol(identifier);
        self.functions
            .last()
            .is_some_and(|&(_, parameter)| parameter.is_some() && parameter == symbol)
    }
}

#[derive(Clone, Copy)]
enum Body<'b, 'a> {
    Statements(&'b [Statement<'a>]),
    Expression(&'b Expression<'a>),
    None,
}

impl<'a> Visit<'a> for Scan<'_, '_> {
    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let id = self.calls.function(function.node_id());
        let body = match &function.body {
            Some(body) => Body::Statements(&body.statements),
            None => Body::None,
        };
        self.function(id, &function.params, body);
        let pushed = id.is_some();
        if let (Some(id), Some(&(_, Some(parameter)))) = (id, self.functions.last()) {
            self.events.entry(id).or_default().parameter = Some(parameter);
        }
        walk::walk_function(self, function, flags);
        if pushed {
            self.functions.pop();
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let id = self.calls.function(arrow.node_id());
        let body = match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => Body::Statements(&body.statements),
            body => match body.as_expression() {
                Some(expression) => {
                    let inner = expression.get_inner_expression();
                    self.roots.insert(inner.span().start, Root::Returned);
                    Body::Expression(expression)
                }
                None => Body::None,
            },
        };
        self.function(id, &arrow.params, body);
        let pushed = id.is_some();
        if let (Some(id), Some(&(_, Some(parameter)))) = (id, self.functions.last()) {
            self.events.entry(id).or_default().parameter = Some(parameter);
        }
        walk::walk_arrow_function_expression(self, arrow);
        if pushed {
            self.functions.pop();
        }
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        if let Some(argument) = &statement.argument {
            self.roots
                .insert(argument.get_inner_expression().span().start, Root::Returned);
        }
        walk::walk_return_statement(self, statement);
    }

    fn visit_expression_statement(&mut self, statement: &ExpressionStatement<'a>) {
        self.consume(&statement.expression);
        self.roots
            .entry(statement.expression.get_inner_expression().span().start)
            .or_insert(Root::Discarded);
        walk::walk_expression_statement(self, statement);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let BindingPattern::BindingIdentifier(identifier) = &declarator.id
            && let Some(symbol) = identifier.symbol_id.get()
            && let Some(init) = &declarator.init
            && matches!(
                init.get_inner_expression(),
                Expression::JSXElement(_) | Expression::JSXFragment(_)
            )
            && self.scoping.get_resolved_reference_ids(symbol).is_empty()
            && !self.exported.contains(&symbol)
        {
            self.roots
                .insert(init.get_inner_expression().span().start, Root::Discarded);
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        solid_kernel::work::tick();
        let (placed, discarded) = self.standing(element.span);
        let opening = &element.opening_element;
        let native = self.is_native(&opening.name);
        let first = self.candidates.len();
        if native {
            self.seals.push(Seal {
                sealed: true,
                reads: Vec::new(),
            });
            for attribute in &opening.attributes {
                let JSXAttributeItem::Attribute(attribute) = attribute else {
                    // A spread may hold a `ref`, or children.
                    self.unseal();
                    continue;
                };
                // A `ref` hands the element to code (another module's, through a prop).
                if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "ref")
                {
                    self.unseal();
                }
                if !matches!(&attribute.name, JSXAttributeName::Identifier(_)) {
                    continue;
                }
                let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                else {
                    continue;
                };
                let Some(value) = container.expression.as_expression() else {
                    continue;
                };
                // A native element's attribute is the DOM's (not a `ref`, nor a listener).
                if let JSXAttributeName::Identifier(name) = &attribute.name
                    && name.name != "ref"
                    && !name.name.starts_with("on")
                {
                    self.consume(value);
                }
                if let Some(function) = self.listener(value)
                    && let JSXAttributeName::Identifier(name) = &attribute.name
                {
                    self.candidates.push(Candidate {
                        function,
                        tag: opening.name.span(),
                        attribute: attribute.span,
                        placed,
                        discarded,
                        event: name
                            .name
                            .as_str()
                            .strip_prefix("on")
                            .unwrap_or_default()
                            .to_ascii_lowercase(),
                        sealed: false,
                        reads: Vec::new(),
                    });
                }
            }
        }
        // This element's own listeners (its children's come after).
        let own = first..self.candidates.len();
        // The attributes are handed on (a component's props, an element's values).
        self.frames.push(Frame::Other);
        self.visit_jsx_opening_element(opening);
        self.frames.pop();
        self.frames.push(if native {
            Frame::Tree { placed, discarded }
        } else {
            Frame::Other
        });
        for child in &element.children {
            // A native element's expression child is inserted by the runtime.
            if native
                && let JSXChild::ExpressionContainer(container) = child
                && let Some(expression) = container.expression.as_expression()
            {
                self.consume(expression);
            }
            if native {
                self.seal_child(child);
            }
            self.visit_jsx_child(child);
        }
        self.frames.pop();
        if native && let Some(seal) = self.seals.pop() {
            for candidate in &mut self.candidates[own] {
                candidate.sealed = seal.sealed;
                candidate.reads.clone_from(&seal.reads);
            }
            // The enclosing native element's subtree holds this one's.
            if let Some(outer) = self.seals.last_mut() {
                outer.sealed &= seal.sealed;
                outer.reads.extend(seal.reads);
            }
        }
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        let (placed, discarded) = self.standing(fragment.span);
        self.frames.push(Frame::Tree { placed, discarded });
        for child in &fragment.children {
            self.seal_child(child);
            self.visit_jsx_child(child);
        }
        self.frames.pop();
    }

    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        self.frames.push(Frame::Other);
        walk::walk_jsx_expression_container(self, container);
        self.frames.pop();
    }

    fn visit_jsx_spread_child(&mut self, child: &JSXSpreadChild<'a>) {
        self.frames.push(Frame::Other);
        walk::walk_jsx_spread_child(self, child);
        self.frames.pop();
    }

    fn visit_assignment_expression(&mut self, assignment: &AssignmentExpression<'a>) {
        if let Some(member) = assignment
            .left
            .as_simple_assignment_target()
            .and_then(SimpleAssignmentTarget::as_member_expression)
        {
            self.targets.insert(member.span().start);
        }
        walk::walk_assignment_expression(self, assignment);
    }

    fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
        if let Some(member) = update.argument.as_member_expression() {
            self.targets.insert(member.span().start);
        }
        walk::walk_update_expression(self, update);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete
            && let Some(member) = unary.argument.as_member_expression()
        {
            self.targets.insert(member.span().start);
        }
        self.consume(&unary.argument);
        walk::walk_unary_expression(self, unary);
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        self.consume(&binary.left);
        self.consume(&binary.right);
        walk::walk_binary_expression(self, binary);
    }

    fn visit_logical_expression(&mut self, logical: &LogicalExpression<'a>) {
        // `a && b` yields `a` only where it is falsy: never a proxy.
        if logical.operator == LogicalOperator::And {
            self.consume(&logical.left);
        }
        walk::walk_logical_expression(self, logical);
    }

    fn visit_template_literal(&mut self, template: &TemplateLiteral<'a>) {
        for expression in &template.expressions {
            self.consume(expression);
        }
        walk::walk_template_literal(self, template);
    }

    fn visit_conditional_expression(&mut self, conditional: &ConditionalExpression<'a>) {
        self.consume(&conditional.test);
        walk::walk_conditional_expression(self, conditional);
    }

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.consume(&statement.test);
        walk::walk_if_statement(self, statement);
    }

    fn visit_while_statement(&mut self, statement: &WhileStatement<'a>) {
        self.consume(&statement.test);
        walk::walk_while_statement(self, statement);
    }

    fn visit_do_while_statement(&mut self, statement: &DoWhileStatement<'a>) {
        self.consume(&statement.test);
        walk::walk_do_while_statement(self, statement);
    }

    fn visit_for_statement(&mut self, statement: &ForStatement<'a>) {
        if let Some(test) = &statement.test {
            self.consume(test);
        }
        walk::walk_for_statement(self, statement);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        solid_kernel::work::tick();
        if let Expression::Identifier(object) = &member.object
            && let Some(reference) = object.reference_id.get()
        {
            self.member_refs.insert(reference);
        }
        if !self.targets.contains(&member.span.start) {
            match &member.object {
                // `e.key`, `e.preventDefault` (read).
                Expression::Identifier(object) if self.is_event(object) => {
                    self.event_read(member.span);
                }
                // `e.currentTarget.value`, `e.target.tagName`.
                Expression::StaticMemberExpression(inner)
                    if matches!(inner.property.name.as_str(), "target" | "currentTarget")
                        && matches!(&inner.object, Expression::Identifier(object) if self.is_event(object)) =>
                {
                    self.event_read(member.span);
                }
                _ => {}
            }
        }
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if let Expression::Identifier(object) = &member.object
            && let Some(reference) = object.reference_id.get()
        {
            self.member_refs.insert(reference);
        }
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_private_field_expression(&mut self, member: &PrivateFieldExpression<'a>) {
        if let Expression::Identifier(object) = &member.object
            && let Some(reference) = object.reference_id.get()
        {
            self.member_refs.insert(reference);
        }
        walk::walk_private_field_expression(self, member);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        solid_kernel::work::tick();
        let callee = call.callee.get_inner_expression();
        // `e.preventDefault()`: an event's own method, no argument.
        if let Expression::StaticMemberExpression(member) = callee
            && let Expression::Identifier(object) = &member.object
            && self.is_event(object)
            && EVENT_METHODS.contains(&member.property.name.as_str())
            && call.arguments.is_empty()
            && !call.optional
        {
            self.event_read(call.span);
        }
        let mut setter = None;
        if let Expression::Identifier(identifier) = &call.callee {
            if let Some(reference) = identifier.reference_id.get() {
                self.callee_refs.insert(reference);
            }
            setter = self
                .symbol(identifier)
                .filter(|symbol| self.setter_symbols.contains(symbol));
        }
        let nests = match callee {
            Expression::Identifier(identifier) => Some(identifier.name.as_str()),
            Expression::StaticMemberExpression(member) => Some(member.property.name.as_str()),
            _ => None,
        }
        .is_some_and(|name| {
            matches!(
                name,
                "createStore" | "createOptimisticStore" | "createProjection" | "reconcile"
            )
        });
        if let Some(setter) = setter {
            let callback = (call.arguments.len() == 1 && !call.optional)
                .then(|| call.arguments[0].as_expression())
                .flatten()
                .and_then(|argument| match argument.get_inner_expression() {
                    Expression::ArrowFunctionExpression(arrow) => {
                        self.calls.function(arrow.node_id())
                    }
                    Expression::FunctionExpression(function) => {
                        self.calls.function(function.node_id())
                    }
                    Expression::Identifier(identifier) => {
                        let symbol = self.symbol(identifier)?;
                        (self.scoping.symbol_flags(symbol).is_const_variable()
                            && !self.scoping.symbol_is_mutated(symbol))
                        .then(|| self.calls.bound(symbol))
                        .flatten()
                    }
                    _ => None,
                })
                .filter(|&callback| !self.calls.get(callback).deferred);
            self.setter_calls.entry(setter).or_default().push(callback);
        }
        self.visit_expression(&call.callee);
        let nest = nests as usize;
        let in_setter = setter.is_some() as usize;
        self.nest += nest;
        self.in_setter += in_setter;
        for argument in &call.arguments {
            self.visit_argument(argument);
        }
        self.nest -= nest;
        self.in_setter -= in_setter;
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let Some(reference) = identifier.reference_id.get() else {
            return;
        };
        let Some(symbol) = self.scoping.get_reference(reference).symbol_id() else {
            return;
        };
        // A member chain of the proxy hands on a child proxy unless it is written or consumed
        // where it stands ([`Scan::consumed`]).
        let held = self.member_refs.contains(&reference)
            && (self.consumed.contains(&identifier.span.start)
                || self.targets.contains(&identifier.span.start));
        if self.proxies.contains(&symbol) && !held {
            if self.nest > 0 || self.in_setter > 0 {
                self.nested.insert(symbol);
            } else {
                self.passed.insert(symbol);
            }
        }
        if self.setter_symbols.contains(&symbol) && !self.callee_refs.contains(&reference) {
            self.escaped.insert(symbol);
        }
    }
}

/// The own-code check of one function in one [`Mode`] (OD b, the module documentation).
struct Own<'o> {
    scoping: &'o Scoping,
    calls: &'o Calls,
    reconcile: &'o FxHashSet<SymbolId>,
    /// The function's span: a binding declared inside holds only what its own checked code
    /// put there.
    span: Span,
    /// The bindings holding draft values: the mode's parameters, `const`s initialized with one,
    /// `for … of` bindings over one.
    rooted: FxHashSet<SymbolId>,
    summary: Summary,
}

/// What an expression's value is, as [`Own`] reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Value {
    /// A draft value (a draft's member, an array method's result on one).
    Draft,
    /// A binding's value, not a draft's (a member read off it needs a literal `const`).
    Binding(SymbolId),
    /// A fresh array literal: `Array.prototype`'s methods only.
    Fresh,
    /// Anything else.
    Other,
}

impl Own<'_> {
    fn fail(&mut self) -> Value {
        self.summary.ok = false;
        Value::Other
    }

    fn parameters(&mut self, params: &FormalParameters<'_>, mode: Mode) {
        if params.rest.is_some() && mode != Mode::Plain {
            self.summary.ok = false;
        }
        for (index, param) in params.items.iter().enumerate() {
            let BindingPattern::BindingIdentifier(identifier) = &param.pattern else {
                self.summary.ok = false;
                continue;
            };
            if let Some(initializer) = &param.initializer {
                self.expression(initializer);
            }
            let draft = match mode {
                Mode::Plain => false,
                Mode::Draft => index == 0,
                Mode::Elements => true,
            };
            if draft && let Some(symbol) = identifier.symbol_id.get() {
                self.rooted.insert(symbol);
            }
        }
    }

    fn statements(&mut self, statements: &[Statement<'_>]) {
        for statement in statements {
            if !self.summary.ok {
                return;
            }
            self.statement(statement);
        }
    }

    fn statement(&mut self, statement: &Statement<'_>) {
        solid_kernel::work::tick();
        match statement {
            Statement::ExpressionStatement(statement) => {
                self.expression(&statement.expression);
            }
            Statement::VariableDeclaration(declaration) => self.declaration(declaration),
            Statement::ReturnStatement(statement) => {
                if let Some(argument) = &statement.argument {
                    self.expression(argument);
                }
            }
            // A thrown value reaches the setter's caller: a primitive only (a draft value
            // thrown is a child proxy handed on, OD c).
            Statement::ThrowStatement(statement) => {
                if !primitive(&statement.argument) {
                    self.fail();
                }
            }
            Statement::IfStatement(statement) => {
                self.expression(&statement.test);
                self.statement(&statement.consequent);
                if let Some(alternate) = &statement.alternate {
                    self.statement(alternate);
                }
            }
            Statement::BlockStatement(block) => self.statements(&block.body),
            Statement::EmptyStatement(_)
            | Statement::BreakStatement(_)
            | Statement::ContinueStatement(_) => {}
            Statement::LabeledStatement(statement) => self.statement(&statement.body),
            Statement::WhileStatement(statement) => {
                self.expression(&statement.test);
                self.statement(&statement.body);
            }
            Statement::DoWhileStatement(statement) => {
                self.statement(&statement.body);
                self.expression(&statement.test);
            }
            Statement::ForStatement(statement) => {
                match &statement.init {
                    Some(ForStatementInit::VariableDeclaration(declaration)) => {
                        self.declaration(declaration);
                    }
                    Some(init) => match init.as_expression() {
                        Some(init) => {
                            self.expression(init);
                        }
                        None => {
                            self.fail();
                        }
                    },
                    None => {}
                }
                if let Some(test) = &statement.test {
                    self.expression(test);
                }
                if let Some(update) = &statement.update {
                    self.expression(update);
                }
                self.statement(&statement.body);
            }
            Statement::ForOfStatement(statement) => {
                if statement.r#await {
                    self.fail();
                    return;
                }
                let iterated = match statement.right.get_inner_expression() {
                    Expression::ArrayExpression(_) => {
                        self.expression(&statement.right);
                        false
                    }
                    _ => {
                        let value = self.expression(&statement.right);
                        if value != Value::Draft {
                            self.fail();
                        }
                        true
                    }
                };
                self.left(&statement.left, iterated);
                self.statement(&statement.body);
            }
            Statement::ForInStatement(statement) => {
                self.expression(&statement.right);
                self.left(&statement.left, false);
                self.statement(&statement.body);
            }
            Statement::TryStatement(statement) => {
                self.statements(&statement.block.body);
                if let Some(handler) = &statement.handler {
                    if let Some(param) = &handler.param
                        && !matches!(param.pattern, BindingPattern::BindingIdentifier(_))
                    {
                        self.fail();
                    }
                    self.statements(&handler.body.body);
                }
                if let Some(finalizer) = &statement.finalizer {
                    self.statements(&finalizer.body);
                }
            }
            Statement::SwitchStatement(statement) => {
                self.expression(&statement.discriminant);
                for case in &statement.cases {
                    if let Some(test) = &case.test {
                        self.expression(test);
                    }
                    self.statements(&case.consequent);
                }
            }
            // A nested declaration may be called: checked as a helper.
            Statement::FunctionDeclaration(function) => {
                match self.calls.function(function.node_id()) {
                    Some(id) => self.summary.callees.push((id, Mode::Plain)),
                    None => {
                        self.fail();
                    }
                }
            }
            // Types run nothing.
            Statement::TSTypeAliasDeclaration(_) | Statement::TSInterfaceDeclaration(_) => {}
            _ => {
                self.fail();
            }
        }
    }

    /// A `for … of`/`for … in` left side: one plain binding (a draft's element where
    /// `iterated` is a draft).
    fn left(&mut self, left: &ForStatementLeft<'_>, iterated: bool) {
        match left {
            ForStatementLeft::VariableDeclaration(declaration)
                if declaration.declarations.len() == 1 =>
            {
                let declarator = &declaration.declarations[0];
                match &declarator.id {
                    BindingPattern::BindingIdentifier(identifier) => {
                        if iterated
                            && declaration.kind == VariableDeclarationKind::Const
                            && let Some(symbol) = identifier.symbol_id.get()
                        {
                            self.rooted.insert(symbol);
                        }
                    }
                    _ => {
                        self.fail();
                    }
                }
            }
            _ => {
                self.fail();
            }
        }
    }

    fn declaration(&mut self, declaration: &VariableDeclaration<'_>) {
        if declaration.kind.is_using() {
            self.fail();
            return;
        }
        for declarator in &declaration.declarations {
            let BindingPattern::BindingIdentifier(identifier) = &declarator.id else {
                self.fail();
                return;
            };
            if let Some(init) = &declarator.init {
                let value = self.expression(init);
                if value == Value::Draft
                    && declaration.kind == VariableDeclarationKind::Const
                    && let Some(symbol) = identifier.symbol_id.get()
                {
                    self.rooted.insert(symbol);
                }
            }
        }
    }

    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
    }

    /// A member's object, read: a draft value, or a binding's (one declared outside must be a
    /// primitive `const`, [`Summary::outer`]).
    fn object(&mut self, object: &Expression<'_>) -> Value {
        match self.expression(object) {
            Value::Draft => Value::Draft,
            // A local holds only what the function's checked code put there (an outer
            // binding is recorded where it is read: [`Summary::outer`]).
            Value::Binding(_) => Value::Other,
            Value::Fresh | Value::Other => self.fail(),
        }
    }

    fn member(&mut self, member: &MemberExpression<'_>) -> Value {
        match member {
            MemberExpression::StaticMemberExpression(member) => self.object(&member.object),
            MemberExpression::ComputedMemberExpression(member) => {
                let value = self.object(&member.object);
                self.expression(&member.expression);
                value
            }
            MemberExpression::PrivateFieldExpression(_) => self.fail(),
        }
    }

    fn call(&mut self, call: &CallExpression<'_>) -> Value {
        let arguments = |own: &mut Self, mode: Mode| {
            for argument in &call.arguments {
                match argument {
                    Argument::SpreadElement(spread) => {
                        own.expression(&spread.argument);
                    }
                    argument => {
                        let Some(argument) = argument.as_expression() else {
                            own.fail();
                            continue;
                        };
                        match argument.get_inner_expression() {
                            Expression::ArrowFunctionExpression(arrow) => {
                                own.literal(arrow.r#async, arrow.node_id(), mode);
                            }
                            Expression::FunctionExpression(function) => {
                                own.literal(
                                    function.r#async || function.generator,
                                    function.node_id(),
                                    mode,
                                );
                            }
                            _ => {
                                own.expression(argument);
                            }
                        }
                    }
                }
            }
        };
        match call.callee.get_inner_expression() {
            Expression::Identifier(identifier) => {
                let Some(symbol) = self.symbol(identifier) else {
                    return self.fail();
                };
                if self.reconcile.contains(&symbol) {
                    arguments(self, Mode::Plain);
                    return Value::Other;
                }
                let flags = self.scoping.symbol_flags(symbol);
                let Some(function) = self.calls.bound(symbol) else {
                    return self.fail();
                };
                if !(flags.is_const_variable() || flags.is_function()) {
                    return self.fail();
                }
                self.summary.callees.push((function, Mode::Plain));
                arguments(self, Mode::Plain);
                Value::Other
            }
            // `reconcile(value, key)(draft)`.
            Expression::CallExpression(inner)
                if matches!(
                    inner.callee.get_inner_expression(),
                    Expression::Identifier(identifier)
                        if self.symbol(identifier).is_some_and(|symbol| self.reconcile.contains(&symbol))
                ) =>
            {
                self.call(inner);
                arguments(self, Mode::Plain);
                Value::Other
            }
            Expression::StaticMemberExpression(member) => {
                let name = member.property.name.as_str();
                if let Expression::Identifier(object) = &member.object
                    && self.symbol(object).is_none()
                {
                    let allowed = match object.name.as_str() {
                        "Math" => true,
                        "Object" => matches!(name, "keys" | "values" | "entries"),
                        "Array" => name == "isArray",
                        _ => false,
                    };
                    if !allowed {
                        return self.fail();
                    }
                    arguments(self, Mode::Plain);
                    return Value::Other;
                }
                let receiver = self.expression(&member.object);
                if !ARRAY_METHODS.contains(&name) {
                    return self.fail();
                }
                // A fresh array's methods are the built-ins; its elements may be anything.
                if receiver == Value::Fresh {
                    arguments(self, Mode::Plain);
                    return Value::Other;
                }
                if receiver != Value::Draft {
                    return self.fail();
                }
                self.summary.methods.push(name.to_owned());
                let mode = if ELEMENT_METHODS.contains(&name) {
                    Mode::Elements
                } else {
                    Mode::Plain
                };
                arguments(self, mode);
                Value::Draft
            }
            _ => self.fail(),
        }
    }

    /// A function literal created here: it may be called, in `mode`.
    fn literal(&mut self, lazy: bool, node: oxc_syntax::node::NodeId, mode: Mode) -> Value {
        match self.calls.function(node) {
            Some(id) if !lazy => {
                self.summary.callees.push((id, mode));
                Value::Other
            }
            _ => self.fail(),
        }
    }

    fn target(&mut self, target: &SimpleAssignmentTarget<'_>) {
        match target {
            // A binding declared outside: the callback would hand a draft value (a child
            // proxy) to code that may nest it into another store (OD c).
            SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) => {
                match self.symbol(identifier) {
                    Some(symbol) => {
                        let declared = self.scoping.symbol_span(symbol);
                        if declared.start < self.span.start || declared.end > self.span.end {
                            self.fail();
                        }
                    }
                    None => {
                        self.fail();
                    }
                }
            }
            target => match target.as_member_expression() {
                Some(member) => {
                    self.member(member);
                }
                None => {
                    self.fail();
                }
            },
        }
    }

    fn expression(&mut self, expression: &Expression<'_>) -> Value {
        solid_kernel::work::tick();
        if !self.summary.ok {
            return Value::Other;
        }
        match expression.get_inner_expression() {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::RegExpLiteral(_) => Value::Other,
            Expression::TemplateLiteral(template) => {
                for expression in &template.expressions {
                    self.expression(expression);
                }
                Value::Other
            }
            Expression::Identifier(identifier) => match self.symbol(identifier) {
                Some(symbol) if self.rooted.contains(&symbol) => Value::Draft,
                Some(symbol) => {
                    let declared = self.scoping.symbol_span(symbol);
                    if declared.start < self.span.start || declared.end > self.span.end {
                        self.summary.outer.push(symbol);
                    }
                    Value::Binding(symbol)
                }
                None if matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity") => {
                    Value::Other
                }
                None => self.fail(),
            },
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    match element {
                        ArrayExpressionElement::SpreadElement(spread) => {
                            self.expression(&spread.argument);
                        }
                        ArrayExpressionElement::Elision(_) => {}
                        element => match element.as_expression() {
                            Some(element) => {
                                self.expression(element);
                            }
                            None => {
                                self.fail();
                            }
                        },
                    }
                }
                Value::Fresh
            }
            Expression::ObjectExpression(object) => {
                for property in &object.properties {
                    match property {
                        ObjectPropertyKind::ObjectProperty(property) => {
                            if let Some(key) = property.key.as_expression() {
                                self.expression(key);
                            }
                            self.expression(&property.value);
                        }
                        ObjectPropertyKind::MethodProperty(_) => return self.fail(),
                        ObjectPropertyKind::SpreadProperty(spread) => {
                            self.expression(&spread.argument);
                        }
                    }
                }
                Value::Other
            }
            Expression::ArrowFunctionExpression(arrow) => {
                self.literal(arrow.r#async, arrow.node_id(), Mode::Plain)
            }
            Expression::FunctionExpression(function) => self.literal(
                function.r#async || function.generator,
                function.node_id(),
                Mode::Plain,
            ),
            Expression::UnaryExpression(unary) => {
                if unary.operator == UnaryOperator::Delete {
                    match unary.argument.get_inner_expression().as_member_expression() {
                        Some(member) => {
                            self.member(member);
                        }
                        None => {
                            self.fail();
                        }
                    }
                } else {
                    self.expression(&unary.argument);
                }
                Value::Other
            }
            Expression::BinaryExpression(binary) => {
                self.expression(&binary.left);
                self.expression(&binary.right);
                Value::Other
            }
            Expression::LogicalExpression(logical) => {
                self.expression(&logical.left);
                self.expression(&logical.right);
                Value::Other
            }
            Expression::ConditionalExpression(conditional) => {
                self.expression(&conditional.test);
                self.expression(&conditional.consequent);
                self.expression(&conditional.alternate);
                Value::Other
            }
            Expression::SequenceExpression(sequence) => {
                let mut value = Value::Other;
                for expression in &sequence.expressions {
                    value = self.expression(expression);
                }
                value
            }
            Expression::AssignmentExpression(assignment) => {
                match assignment.left.as_simple_assignment_target() {
                    Some(target) => self.target(target),
                    None => {
                        self.fail();
                    }
                }
                self.expression(&assignment.right);
                Value::Other
            }
            Expression::UpdateExpression(update) => {
                self.target(&update.argument);
                Value::Other
            }
            Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_) => {
                let member = expression
                    .get_inner_expression()
                    .as_member_expression()
                    .expect("a member expression");
                self.member(member)
            }
            Expression::CallExpression(call) => self.call(call),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => self.call(call),
                element => match element.as_member_expression() {
                    Some(member) => self.member(member),
                    None => self.fail(),
                },
            },
            _ => self.fail(),
        }
    }
}

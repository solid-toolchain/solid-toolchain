//! What a signal holds, by how the module builds every value it is given (fact C2,
//! [`Calls::kind`]).
//!
//! The walk records, for each call that may write or create a signal, what its argument builds
//! where it is written ([`Built`]: a primitive, a dense array literal, a plain object literal, a
//! function; the setter's updater read through its parameter), and what is done with the result
//! of each call of a binding given no argument (`items()`: [`Access`]), which is an accessor's read
//! when the binding is one. Nothing else is decided while the facts are built: [`Calls::kind`]
//! joins a signal's values on its first question, for that signal only, behind a `OnceLock`.
//!
//! The proof is syntactic, over values built in place: no type is read, no binding followed but
//! the updater's parameter and the signal's own accessor.

use std::sync::OnceLock;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::{Callee, Calls, SolidPrimitive, Tracked, UseKind, Walk, strip, unparenthesized};

/// What a value is, by how the module builds it ([`Calls::kind`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValueKind {
    /// Not an object: `undefined`, `null`, a boolean, a number, a big integer or a string (a
    /// literal, a template, a unary, binary or update operation, whose result is never an
    /// object; `undefined`, `NaN` and `Infinity` unbound).
    Primitive,
    /// An array every index below whose length holds an own element: an array literal without a
    /// hole, whose spreads are each the signal's own value, itself a dense array. Nothing the
    /// module does with the value may leave a hole in it (see [`Calls::kind`]).
    DenseArray,
    /// An ordinary object whose prototype is `Object.prototype` and whose own properties are all
    /// data properties: an object literal with no spread, getter, setter, computed key or
    /// `__proto__` key. What it inherits is `Object.prototype`'s, which a program may change.
    PlainObject,
    /// A function: an arrow or a `function` expression. A written value's kind, never a
    /// signal's answer: a setter given a function calls it (only an updater's result is written
    /// as one), and a signal given a function first is derived ([`Unkinded::Derived`]), so no
    /// plain signal starts as one.
    Function,
}

/// What every value a signal holds is ([`Calls::kind`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kinded {
    /// Every value it can hold is of this kind.
    Known(ValueKind),
    /// Not decided, and why.
    Unknown(Unkinded),
}

/// Why [`Calls::kind`] does not decide a signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unkinded {
    /// The module is opaque (`eval`, `with`, a classic script).
    Opaque,
    /// Not the accessor of a proven `createSignal` or `createOptimistic` whose tuple is
    /// destructured into `const`s (a memo, a prop, an import, anything else).
    NotSignal,
    /// A store's (`createStore`, `createOptimisticStore`, `createProjection`): its paths are not
    /// followed.
    Store,
    /// Given a function first: a derived signal holds what its function returns.
    Derived,
    /// Its first argument is not a value the facts classify (the unclassified part's span; the
    /// call's when it is spread).
    Initial(Span),
    /// Its setter has a use other than a direct call given exactly one argument, no spread, not
    /// `new` nor tagged: passed on (to a component too), exported, aliased, `.call`, spread
    /// (the use's span). Code the module does not see may write it anything.
    Escapes(Span),
    /// A setter's argument the facts do not classify, or a function written directly (the
    /// setter calls it): the unclassified part's span.
    Written(Span),
    /// Values of more than one kind.
    Mixed,
    /// An array or an object some code may change in place or hand on (the span of the use
    /// that may): a use of the accessor other than a call whose result is only read, iterated
    /// by a spread, called an array method of that keeps it dense (with no callback given the
    /// array) or written back to the signal; an updater whose parameter has another use; or
    /// options given to the creator (an `equals` is handed the values).
    Shared(Span),
}

/// The kinds a value's parts may have, joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Joined {
    /// No part yet.
    Nothing,
    Kind(ValueKind),
    Unknown(Unkinded),
}

impl Joined {
    /// The kinds of both: the first reason wins between two unknowns, so the answer follows the
    /// walk's order alone.
    fn join(self, other: Joined) -> Joined {
        match (self, other) {
            (Joined::Unknown(_), _) | (_, Joined::Nothing) => self,
            (_, Joined::Unknown(_)) | (Joined::Nothing, _) => other,
            (Joined::Kind(a), Joined::Kind(b)) => {
                if a == b {
                    self
                } else {
                    Joined::Unknown(Unkinded::Mixed)
                }
            }
        }
    }
}

/// A value built in place, as the walk classified it: the argument a `const`-bound callee is
/// given alone (a write, if the callee is a setter), or a signal creator's first argument.
#[derive(Clone, Copy, Debug)]
struct Built {
    /// The kinds of the parts the walk settled.
    fixed: Joined,
    /// It may be the value the updater is given (its parameter, returned).
    own: bool,
    /// An array literal of it spreads the value the updater is given.
    spread: bool,
    /// The updater's parameter has a use the classification does not account for: the value
    /// it is given may be changed in place or handed on.
    leaks: bool,
    /// What an updater returns: a function it returns is written, not called.
    updater: bool,
    /// The argument's span.
    span: Span,
    /// Its reads ([`BuiltRead`]), `reads.0..reads.1` in [`Values::reads`].
    reads: (u32, u32),
}

/// A call of a binding with no argument a [`Built`] value consists of (`items()`, `[...items()]`):
/// the signal's own value when the binding is its accessor.
#[derive(Clone, Copy, Debug)]
struct BuiltRead {
    symbol: SymbolId,
    call: NodeId,
    span: Span,
    /// Spread in an array literal, not the value itself.
    spread: bool,
}

/// What is done with the result of a call of a binding with no argument (`items()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    /// A member of it is read (`items().length`, `items()[i]`), or it is iterated or copied by
    /// a spread or `for … of`.
    Read,
    /// A method of it is called; `array`: one of the built-in `Array.prototype` methods that
    /// leaves no hole in a dense array, given no callback that may receive the array itself.
    Method { array: bool },
    /// A member of it is written or deleted (`items().length = 9`, `delete items()[0]`).
    Write,
    /// It is discarded (`items().sort();`, `void items()`, `(items(), 0)`).
    Discarded,
}

impl Access {
    /// The access that decides when a result has several: a write, then a method's call.
    fn rank(self) -> u8 {
        match self {
            Access::Read | Access::Discarded => 0,
            Access::Method { .. } => 1,
            Access::Write => 2,
        }
    }
}

/// What the walk records for [`Calls::kind`].
#[derive(Debug, Default)]
pub(super) struct Values {
    /// Each value built in place, by its call, in the walk's order.
    built: Vec<(NodeId, Built)>,
    reads: Vec<BuiltRead>,
    /// What is done with each result of a call of a binding with no argument, by that call;
    /// and of a call of a method that returns its receiver ([`RETURNS_RECEIVER`]).
    results: Vec<(NodeId, Access)>,
    /// A receiver-returning method's call on a result (`items().sort()`), by the call that
    /// result is: the same array, which must be confined as well.
    aliases: Vec<(NodeId, NodeId)>,
}

/// The walk's records by call, and each signal's answer once asked ([`Calls::kind`]).
#[derive(Debug)]
pub(super) struct KindIndex {
    /// Each value's index in [`Values::built`], by its call.
    built: FxHashMap<NodeId, u32>,
    /// What is done with each result, the decisive access.
    results: FxHashMap<NodeId, Access>,
    /// Each read a value consists of, by its call: the value's index and whether it is spread.
    reads: FxHashMap<NodeId, (u32, bool)>,
    /// [`Values::aliases`]: a result's receiver-returning method call, by the result's call.
    aliases: FxHashMap<NodeId, NodeId>,
    /// The signals by accessor: the creator's call and the slot of its answer.
    signals: FxHashMap<SymbolId, (NodeId, u32)>,
    answers: Vec<OnceLock<Kinded>>,
}

impl Calls {
    /// What every value the signal whose accessor is `getter` can hold is ([`ValueKind`]), by
    /// how the module builds each one:
    ///
    /// - the signal is a proven `createSignal` or `createOptimistic` (Solid 2.0.4's, by the
    ///   import binding itself or a namespace import's member) whose tuple is destructured into
    ///   `const`s; its first argument is classified (missing: `undefined`), never a function (a
    ///   derived signal: [`Unkinded::Derived`]);
    /// - every use of its setter is a direct call given exactly one argument (no spread, not
    ///   `new` nor tagged; any other use, wherever it is, is [`Unkinded::Escapes`]), classified
    ///   too: a primitive, a dense array literal, a plain object literal, joined through `?:`,
    ///   `&&`, `||`, `??` and a sequence's last expression, parentheses and TypeScript's
    ///   wrappers (which keep the value; no type is read). An arrow given to the setter (not
    ///   `async`, at most one plain parameter, no default, no rest, its body one expression or
    ///   one `return`) is an updater: Solid 2.0.4's setter calls it with the value held and
    ///   writes what it returns, which is classified with its parameter, never written, standing
    ///   for that value. The accessor's call with no argument (`items()`) stands for it too;
    ///   an array literal spreading it is a dense array only when the value is one;
    /// - an array or object value ([`ValueKind::DenseArray`], [`ValueKind::PlainObject`]) is kept
    ///   only when nothing may change it in place ([`Unkinded::Shared`]): every use of the
    ///   accessor is a call whose result a member read reads, a spread iterates, a write of
    ///   this signal's setter holds, or (a dense array) an `Array.prototype` method that leaves
    ///   no hole is called on, no callback given the array as an argument; no updater's
    ///   parameter has another use; the creator is given no options.
    ///
    /// The least fixed point over the signal's own writes: above a kind lies only `Unknown`, so
    /// one pass over the writes, the signal's value taken as its first argument's kind, decides
    /// it. A setter use in code that never runs counts as one that does, unless
    /// [`Calls::never`] proves the signal never changes ([`super::Never::Inert`]): then the
    /// first argument's kind (the dormant writes the module holds may write anything).
    ///
    /// The realm's built-ins are intact (an array method's or an iterator's, which a program
    /// may replace); the values Solid's runtime hands back are values the signal was given
    /// (its hydration snapshot, an optimistic signal's revert). Nothing in an opaque module.
    ///
    /// Found on the first question: the walk's records indexed once (linear), then the asked
    /// signal's setter's and accessor's uses and its writes' parts (linear); constant time
    /// after.
    pub fn kind(&self, getter: SymbolId) -> Kinded {
        if self.opaque {
            return Kinded::Unknown(Unkinded::Opaque);
        }
        match self.tracked.get(&getter) {
            Some(Tracked::Accessor) => {}
            Some(Tracked::Store) => return Kinded::Unknown(Unkinded::Store),
            _ => return Kinded::Unknown(Unkinded::NotSignal),
        }
        let index = self.kinds.get_or_init(|| self.kind_index());
        match index.signals.get(&getter) {
            Some(&(call, slot)) => {
                *index.answers[slot as usize].get_or_init(|| self.find_kind(index, getter, call))
            }
            None => Kinded::Unknown(Unkinded::NotSignal),
        }
    }

    /// The walk's records by call, and the signals [`Calls::kind`] answers for.
    fn kind_index(&self) -> KindIndex {
        let values = &self.values;
        let mut built = FxHashMap::default();
        let mut reads = FxHashMap::default();
        for (index, (node, value)) in values.built.iter().enumerate() {
            solid_kernel::work::tick();
            built.insert(*node, index as u32);
            for read in &values.reads[value.reads.0 as usize..value.reads.1 as usize] {
                solid_kernel::work::tick();
                reads.insert(read.call, (index as u32, read.spread));
            }
        }
        let mut results: FxHashMap<NodeId, Access> = FxHashMap::default();
        for &(node, access) in &values.results {
            solid_kernel::work::tick();
            let held = results.entry(node).or_insert(access);
            if access.rank() > held.rank() {
                *held = access;
            }
        }
        let mut signals = FxHashMap::default();
        for (node, call) in &self.primitives {
            solid_kernel::work::tick();
            if call.proven
                && matches!(
                    call.primitive,
                    SolidPrimitive::CreateSignal | SolidPrimitive::CreateOptimistic
                )
                && let Some(getter) = call.getter
            {
                let slot = signals.len() as u32;
                signals.insert(getter, (*node, slot));
            }
        }
        let answers = (0..signals.len()).map(|_| OnceLock::new()).collect();
        let aliases = values.aliases.iter().copied().collect();
        KindIndex {
            built,
            results,
            reads,
            aliases,
            signals,
            answers,
        }
    }

    /// [`Calls::kind`] of the signal `getter` that `call` creates.
    fn find_kind(&self, index: &KindIndex, getter: SymbolId, call: NodeId) -> Kinded {
        let Some(primitive) = self.primitives.get(&call) else {
            return Kinded::Unknown(Unkinded::NotSignal);
        };
        let Some(&initial) = index.built.get(&call) else {
            return Kinded::Unknown(Unkinded::Initial(primitive.span));
        };
        let initial = self.values.built[initial as usize].1;
        let initial = match self.evaluate(&initial, getter, None) {
            Joined::Kind(ValueKind::Function) => return Kinded::Unknown(Unkinded::Derived),
            Joined::Kind(kind) => kind,
            Joined::Unknown(Unkinded::Written(span)) => {
                return Kinded::Unknown(Unkinded::Initial(span));
            }
            Joined::Unknown(reason) => return Kinded::Unknown(reason),
            Joined::Nothing => return Kinded::Unknown(Unkinded::Initial(initial.span)),
        };
        match self.held_kind(index, getter, primitive, initial, false) {
            Kinded::Unknown(_) if self.may_be_inert(getter) && self.never(getter).is_some() => {
                self.held_kind(index, getter, primitive, initial, true)
            }
            found => found,
        }
    }

    /// What the signal `getter`, created by `primitive` with a first argument of the kind
    /// `initial`, holds: its setter's writes joined (none when `inert`: [`Calls::never`] proves
    /// none of them runs and writes another value), then, for an array or an object, whether
    /// anything may change it in place.
    fn held_kind(
        &self,
        index: &KindIndex,
        getter: SymbolId,
        primitive: &super::PrimitiveCall,
        initial: ValueKind,
        inert: bool,
    ) -> Kinded {
        let own = Joined::Kind(initial);
        let mut writes: Vec<(u32, Span)> = Vec::new();
        if !inert && let Some(&setter) = self.setters.get(&getter) {
            for (_, used) in self.uses(setter) {
                solid_kernel::work::tick();
                let UseKind::Call { call } = used.kind else {
                    return Kinded::Unknown(Unkinded::Escapes(used.span));
                };
                let Some(&value) = index.built.get(&call) else {
                    return Kinded::Unknown(Unkinded::Escapes(used.span));
                };
                writes.push((value, used.span));
                // The value taken as the first argument's kind: the least fixed point is that
                // kind exactly when every write keeps it.
                let written =
                    self.evaluate(&self.values.built[value as usize].1, getter, Some(own));
                match own.join(written) {
                    Joined::Unknown(reason) => return Kinded::Unknown(reason),
                    Joined::Kind(_) | Joined::Nothing => {}
                }
            }
        }
        if !matches!(initial, ValueKind::DenseArray | ValueKind::PlainObject) {
            return Kinded::Known(initial);
        }
        // An array or an object: nothing may change it in place. The creator's options (an
        // `equals` is given the values), an updater's parameter used otherwise, and every use
        // of the accessor but a confined call.
        if primitive.arguments != 1 {
            return Kinded::Unknown(Unkinded::Shared(primitive.span));
        }
        if let Some(&(_, span)) = writes
            .iter()
            .find(|(value, _)| self.values.built[*value as usize].1.leaks)
        {
            return Kinded::Unknown(Unkinded::Shared(span));
        }
        let array = initial == ValueKind::DenseArray;
        let own_writes: FxHashSet<u32> = writes.iter().map(|(value, _)| *value).collect();
        for (_, used) in self.uses(getter) {
            solid_kernel::work::tick();
            let UseKind::Call { call } = used.kind else {
                return Kinded::Unknown(Unkinded::Shared(used.span));
            };
            let read = index
                .reads
                .get(&call)
                .map(|&(owner, spread)| spread || own_writes.contains(&owner));
            let kept = |access: &Access| match access {
                Access::Read | Access::Discarded => true,
                Access::Method { array: kept } => array && *kept,
                Access::Write => false,
            };
            let access = index.results.get(&call).map(kept);
            let mut confined = match (read, access) {
                (None, None) => false,
                (read, access) => read.unwrap_or(true) && access.unwrap_or(true),
            };
            // A method that returns the array (`items().sort()`): what is done with that is done
            // with the array, down the chain (`items().sort().reverse()[9] = 1`).
            let mut node = call;
            while confined && let Some(&next) = index.aliases.get(&node) {
                solid_kernel::work::tick();
                confined = index.results.get(&next).is_some_and(kept);
                node = next;
            }
            if !confined {
                return Kinded::Unknown(Unkinded::Shared(used.span));
            }
        }
        Kinded::Known(initial)
    }

    /// The kinds `built` may have, for the signal `getter`: `own` is the signal's value when
    /// `built` is one of its writes (`None`: its first argument, which may read no value of
    /// its own).
    fn evaluate(&self, built: &Built, getter: SymbolId, own: Option<Joined>) -> Joined {
        let unknown = Joined::Unknown(Unkinded::Written(built.span));
        // An array literal spreading the value: dense when the value is a dense array.
        let spread_of = |own: Joined| match own {
            Joined::Kind(ValueKind::DenseArray) | Joined::Nothing | Joined::Unknown(_) => own,
            Joined::Kind(_) => unknown,
        };
        let mut out = built.fixed;
        match own {
            Some(own) => {
                if built.own {
                    out = out.join(own);
                }
                if built.spread {
                    out = out.join(spread_of(own));
                }
            }
            None if built.own || built.spread => out = out.join(unknown),
            None => {}
        }
        for read in &self.values.reads[built.reads.0 as usize..built.reads.1 as usize] {
            solid_kernel::work::tick();
            out = out.join(match own {
                Some(own) if read.symbol == getter => {
                    if read.spread {
                        spread_of(own)
                    } else {
                        own
                    }
                }
                _ => Joined::Unknown(Unkinded::Written(read.span)),
            });
        }
        // A setter given a function calls it: only an updater's result is written as one.
        if own.is_some() && !built.updater && out == Joined::Kind(ValueKind::Function) {
            return unknown;
        }
        out
    }
}

impl Walk<'_> {
    /// Records what the call `node` (neither `new` nor tagged, no spread argument) builds
    /// ([`Calls::kind`]): the argument a `const`-bound callee is given alone, a setter's write
    /// if the callee is one; or the first argument (none: `undefined`) of a call of Solid's
    /// `createSignal` or `createOptimistic` by its import or a namespace import's member.
    pub(super) fn record_value(
        &mut self,
        node: NodeId,
        span: Span,
        callee: &Callee,
        arguments: &[Argument<'_>],
    ) {
        let creator = match callee {
            Callee::Symbol(symbol) => {
                let flags = self.scoping.symbol_flags(*symbol);
                if flags.is_const_variable() {
                    if let [argument] = arguments
                        && let Some(argument) = argument.as_expression()
                    {
                        let built = self.built(argument, true);
                        self.values.built.push((node, built));
                    }
                    return;
                }
                flags.is_import()
                    && self.imports.get(*symbol).is_some_and(|import| {
                        !import.is_namespace()
                            && matches!(
                                SolidPrimitive::exported(&import.source, &import.imported),
                                Some((
                                    SolidPrimitive::CreateSignal | SolidPrimitive::CreateOptimistic,
                                    _
                                ))
                            )
                    })
            }
            Callee::Namespace(primitive, _) => matches!(
                primitive,
                Some((
                    SolidPrimitive::CreateSignal | SolidPrimitive::CreateOptimistic,
                    _
                ))
            ),
            Callee::Other => false,
        };
        if !creator {
            return;
        }
        let built = match arguments.first() {
            None => Built {
                fixed: Joined::Kind(ValueKind::Primitive),
                own: false,
                spread: false,
                leaks: false,
                updater: false,
                span,
                reads: (0, 0),
            },
            Some(argument) => match argument.as_expression() {
                Some(argument) => self.built(argument, false),
                None => return,
            },
        };
        self.values.built.push((node, built));
    }

    /// What `argument` builds ([`Built`]): `write`, a setter's argument, whose function literal
    /// is an updater. Its parts by a worklist, never recursion on its nesting; each part once.
    fn built(&mut self, argument: &Expression<'_>, write: bool) -> Built {
        let span = argument.span();
        let start = self.values.reads.len() as u32;
        let mut built = Built {
            fixed: Joined::Nothing,
            own: false,
            spread: false,
            leaks: false,
            updater: false,
            span,
            reads: (start, start),
        };
        let unknown = |span: Span| Joined::Unknown(Unkinded::Written(span));
        let mut root = Some(argument);
        let mut parameter = None;
        if write {
            match strip(argument) {
                Expression::ArrowFunctionExpression(arrow) => {
                    built.updater = true;
                    match updater(arrow) {
                        Some((body, own)) => {
                            root = body;
                            parameter = own;
                            if body.is_none() {
                                // `return;`: `undefined`.
                                built.fixed = Joined::Kind(ValueKind::Primitive);
                            }
                        }
                        None => {
                            built.fixed = unknown(span);
                            return built;
                        }
                    }
                }
                // An updater the facts do not read (`arguments`, `this`, a generator).
                Expression::FunctionExpression(_) => {
                    built.fixed = unknown(span);
                    return built;
                }
                _ => {}
            }
        }
        // The parameter's uses the classification accounts for (returned, or spread).
        let mut consumed = 0usize;
        let mut next = root.map(|root| (root, false));
        let mut stack = Vec::new();
        let scoping = self.scoping;
        let symbol = |identifier: &IdentifierReference<'_>| {
            identifier
                .reference_id
                .get()
                .and_then(|reference| scoping.get_reference(reference).symbol_id())
        };
        while let Some((part, spread)) = next.take().or_else(|| stack.pop()) {
            solid_kernel::work::tick();
            let part = strip(part);
            if spread {
                // A spread element: the value itself, or the accessor's read; nothing else is
                // known to iterate densely.
                match part {
                    Expression::Identifier(identifier)
                        if parameter.is_some() && symbol(identifier) == parameter =>
                    {
                        built.spread = true;
                        consumed += 1;
                    }
                    _ => match bare_call(part)
                        .and_then(|(call, callee)| Some((call, symbol(callee)?)))
                    {
                        Some((call, symbol)) => self.values.reads.push(BuiltRead {
                            symbol,
                            call,
                            span: part.span(),
                            spread: true,
                        }),
                        None => built.fixed = built.fixed.join(unknown(part.span())),
                    },
                }
                continue;
            }
            let kind = match part {
                Expression::BooleanLiteral(_)
                | Expression::NullLiteral(_)
                | Expression::NumericLiteral(_)
                | Expression::BigIntLiteral(_)
                | Expression::StringLiteral(_)
                | Expression::TemplateLiteral(_)
                | Expression::UnaryExpression(_)
                | Expression::BinaryExpression(_)
                | Expression::PrivateInExpression(_)
                | Expression::UpdateExpression(_) => Joined::Kind(ValueKind::Primitive),
                Expression::Identifier(identifier) => match symbol(identifier) {
                    Some(symbol) if Some(symbol) == parameter => {
                        built.own = true;
                        consumed += 1;
                        Joined::Nothing
                    }
                    None if matches!(
                        identifier.name.as_str(),
                        "undefined" | "NaN" | "Infinity"
                    ) =>
                    {
                        Joined::Kind(ValueKind::Primitive)
                    }
                    _ => unknown(part.span()),
                },
                Expression::CallExpression(_) => {
                    match bare_call(part).and_then(|(call, callee)| Some((call, symbol(callee)?))) {
                        Some((call, symbol)) => {
                            self.values.reads.push(BuiltRead {
                                symbol,
                                call,
                                span: part.span(),
                                spread: false,
                            });
                            Joined::Nothing
                        }
                        None => unknown(part.span()),
                    }
                }
                Expression::ArrayExpression(array) => {
                    if array
                        .elements
                        .iter()
                        .any(|element| matches!(element, ArrayExpressionElement::Elision(_)))
                    {
                        unknown(part.span())
                    } else {
                        for element in &array.elements {
                            if let ArrayExpressionElement::SpreadElement(element) = element {
                                stack.push((&element.argument, true));
                            }
                        }
                        Joined::Kind(ValueKind::DenseArray)
                    }
                }
                Expression::ObjectExpression(object) => {
                    if object.properties.iter().all(plain_property) {
                        Joined::Kind(ValueKind::PlainObject)
                    } else {
                        unknown(part.span())
                    }
                }
                Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
                    Joined::Kind(ValueKind::Function)
                }
                Expression::ConditionalExpression(conditional) => {
                    next = Some((&conditional.consequent, false));
                    stack.push((&conditional.alternate, false));
                    Joined::Nothing
                }
                Expression::LogicalExpression(logical) => {
                    next = Some((&logical.left, false));
                    stack.push((&logical.right, false));
                    Joined::Nothing
                }
                Expression::SequenceExpression(sequence) => {
                    next = sequence.expressions.last().map(|last| (last, false));
                    Joined::Nothing
                }
                _ => unknown(part.span()),
            };
            built.fixed = built.fixed.join(kind);
        }
        built.reads.1 = self.values.reads.len() as u32;
        if let Some(parameter) = parameter {
            let references = self.scoping.get_resolved_reference_ids(parameter);
            if references
                .iter()
                .any(|&reference| self.scoping.get_reference(reference).is_write())
            {
                // Reassigned: neither its returns nor its spreads are the value given.
                built.fixed = unknown(span);
            }
            built.leaks = references.len() > consumed;
        }
        built
    }

    /// Records a member read of a call's result (`items().length`): [`Access::Read`].
    pub(super) fn record_member(&mut self, object: &Expression<'_>) {
        if let Some(call) = held(object) {
            self.values.results.push((call, Access::Read));
        }
    }

    /// Records a call's result iterated or copied (`[...items()]`, `f(...items())`, `{
    /// ...items() }`, `for (… of items())`): the built-in iteration and the own keys' copy read
    /// the array's elements, and change nothing ([`Access::Read`]).
    pub(super) fn record_iterated(&mut self, iterated: &Expression<'_>) {
        if let Some(call) = held(iterated) {
            self.values.results.push((call, Access::Read));
        }
    }

    /// Records a call's result discarded: an expression statement's, `void`'s operand, or a
    /// sequence's expression before its last ([`Access::Discarded`]).
    pub(super) fn record_discarded(&mut self, discarded: &Expression<'_>) {
        if let Some(call) = held(discarded) {
            self.values.results.push((call, Access::Discarded));
        }
    }

    /// Records a method call `node` on a call's result (`items().map(…)`, `(items()?.push)(x)`):
    /// [`Access::Method`]; when the method returns its receiver, `node` is the same array
    /// ([`Values::aliases`]). A tagged template whose tag is `items().reverse` comes here too,
    /// with no argument: `node`, the tagged template, has no use the walk records.
    pub(super) fn record_method(
        &mut self,
        node: NodeId,
        callee: &Expression<'_>,
        arguments: &[Argument<'_>],
    ) {
        if let Some((object, key)) = receiver(callee)
            && let Some(call) = held(object)
        {
            let array = key.is_some_and(|key| array_method(key, arguments));
            self.values.results.push((call, Access::Method { array }));
            if array && key.is_some_and(|key| RETURNS_RECEIVER.contains(&key)) {
                self.values.aliases.push((call, node));
            }
        }
    }

    /// Records a member write or `delete` of a call's result (`items().length = 9`):
    /// [`Access::Write`]. `target`, the written member, through parentheses, TypeScript's
    /// wrappers and an optional chain.
    pub(super) fn record_member_write(&mut self, target: &Expression<'_>) {
        if let Some((object, _)) = receiver(target)
            && let Some(call) = held(object)
        {
            self.values.results.push((call, Access::Write));
        }
    }

    /// [`Walk::record_member_write`] of an assignment's or an update's target.
    pub(super) fn record_target(&mut self, target: &SimpleAssignmentTarget<'_>) {
        let object = match target {
            SimpleAssignmentTarget::TSAsExpression(inner) => Some(&inner.expression),
            SimpleAssignmentTarget::TSSatisfiesExpression(inner) => Some(&inner.expression),
            SimpleAssignmentTarget::TSNonNullExpression(inner) => Some(&inner.expression),
            SimpleAssignmentTarget::TSTypeAssertion(inner) => Some(&inner.expression),
            SimpleAssignmentTarget::AssignmentTargetIdentifier(_) => None,
            member => {
                if let Some(member) = member.as_member_expression()
                    && let Some(call) = held(member.object())
                {
                    self.values.results.push((call, Access::Write));
                }
                None
            }
        };
        if let Some(object) = object {
            self.record_member_write(object);
        }
    }
}

/// An updater's returned expression (`None`: `return;`) and parameter: an arrow, not `async`, at
/// most one parameter, a plain identifier with no default; its body one expression, or a block
/// of one `return` and no directive.
fn updater<'b, 'a>(
    arrow: &'b ArrowFunctionExpression<'a>,
) -> Option<(Option<&'b Expression<'a>>, Option<SymbolId>)> {
    if arrow.r#async || arrow.params.rest.is_some() || arrow.params.items.len() > 1 {
        return None;
    }
    let parameter = match arrow.params.items.first() {
        None => None,
        Some(item) => match &item.pattern {
            BindingPattern::BindingIdentifier(id) if item.initializer.is_none() => {
                Some(id.symbol_id.get()?)
            }
            _ => return None,
        },
    };
    if let Some(expression) = arrow.get_expression() {
        return Some((Some(expression), parameter));
    }
    let body = arrow.get_function_body()?;
    if !body.directives.is_empty() {
        return None;
    }
    match body.statements.as_slice() {
        [Statement::ReturnStatement(statement)] => Some((statement.argument.as_ref(), parameter)),
        _ => None,
    }
}

/// An object literal's property that keeps it plain: `key: value` or a method, at a key written
/// as such (never computed), not `__proto__` (which sets the prototype).
fn plain_property(property: &ObjectPropertyKind<'_>) -> bool {
    let key = match property {
        ObjectPropertyKind::ObjectProperty(property) => &property.key,
        ObjectPropertyKind::MethodProperty(method) if method.kind == ObjectMethodKind::Method => {
            &method.key
        }
        ObjectPropertyKind::MethodProperty(_) | ObjectPropertyKind::SpreadProperty(_) => {
            return false;
        }
    };
    match key {
        PropertyKey::StaticIdentifier(key) => key.name.as_str() != "__proto__",
        PropertyKey::StaticStringLiteral(key) => {
            key.value.as_str().is_some_and(|name| name != "__proto__")
        }
        PropertyKey::StaticNumericLiteral(_) | PropertyKey::StaticBigIntLiteral(_) => true,
        _ => false,
    }
}

/// A call of a binding with no argument, not optional (`items()`), through parentheses and
/// TypeScript's wrappers: the call and its callee.
fn bare_call<'b, 'a>(
    mut expression: &'b Expression<'a>,
) -> Option<(NodeId, &'b IdentifierReference<'a>)> {
    loop {
        expression = match expression {
            Expression::CallExpression(call) => {
                return match &call.callee {
                    Expression::Identifier(callee)
                        if !call.optional && call.arguments.is_empty() =>
                    {
                        Some((call.node_id(), callee))
                    }
                    _ => None,
                };
            }
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return None,
        };
    }
}

/// `Array.prototype`'s methods that return their receiver: the array itself, handed on.
const RETURNS_RECEIVER: [&str; 4] = ["copyWithin", "fill", "reverse", "sort"];

/// The call whose result `expression` is (through parentheses, TypeScript's wrappers and an
/// optional chain) when that call is one an array may be held by: a call of a binding with no
/// argument ([`bare_call`]), or a call of a method that returns its receiver
/// ([`RETURNS_RECEIVER`], `items().sort()`).
fn held(mut expression: &Expression<'_>) -> Option<NodeId> {
    loop {
        expression = match expression {
            Expression::CallExpression(call) => {
                return match &call.callee {
                    Expression::Identifier(_) if !call.optional && call.arguments.is_empty() => {
                        Some(call.node_id())
                    }
                    callee => receiver(callee)
                        .and_then(|(_, key)| key)
                        .filter(|key| RETURNS_RECEIVER.contains(key))
                        .map(|_| call.node_id()),
                };
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => {
                    return receiver(&call.callee)
                        .and_then(|(_, key)| key)
                        .filter(|key| RETURNS_RECEIVER.contains(key))
                        .map(|_| call.node_id());
                }
                _ => return None,
            },
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return None,
        };
    }
}

/// The object of the member `expression` is (through parentheses, TypeScript's wrappers and an
/// optional chain), and its key when static.
fn receiver<'b, 'a>(
    mut expression: &'b Expression<'a>,
) -> Option<(&'b Expression<'a>, Option<&'b str>)> {
    loop {
        expression = match expression {
            Expression::StaticMemberExpression(member) => {
                return Some((&member.object, Some(member.property.name.as_str())));
            }
            Expression::ComputedMemberExpression(member) => return Some((&member.object, None)),
            Expression::PrivateFieldExpression(member) => return Some((&member.object, None)),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => {
                    return Some((&member.object, Some(member.property.name.as_str())));
                }
                ChainElement::ComputedMemberExpression(member) => {
                    return Some((&member.object, None));
                }
                ChainElement::PrivateFieldExpression(member) => {
                    return Some((&member.object, None));
                }
                ChainElement::TSNonNullExpression(inner) => &inner.expression,
                ChainElement::CallExpression(_) => return None,
            },
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            Expression::TSInstantiationExpression(inner) => &inner.expression,
            _ => return None,
        };
    }
}

/// Whether `Array.prototype`'s method `name`, called on a dense array with `arguments`, leaves
/// no hole in it and hands it to no callback: every built-in method keeps a dense array dense
/// (`length` is no method); those given a callback pass the array as its third argument (the
/// fourth for `reduce`), so the callback must be an arrow written in place that declares fewer
/// parameters, no rest. A comparator (`sort`, `toSorted`) is given elements only.
fn array_method(name: &str, arguments: &[Argument<'_>]) -> bool {
    let parameters = match name {
        "at" | "concat" | "copyWithin" | "entries" | "fill" | "flat" | "includes" | "indexOf"
        | "join" | "keys" | "lastIndexOf" | "pop" | "push" | "reverse" | "shift" | "slice"
        | "sort" | "splice" | "toLocaleString" | "toReversed" | "toSorted" | "toSpliced"
        | "toString" | "unshift" | "values" | "with" => return true,
        "every" | "filter" | "find" | "findIndex" | "findLast" | "findLastIndex" | "flatMap"
        | "forEach" | "map" | "some" => 2,
        "reduce" | "reduceRight" => 3,
        _ => return false,
    };
    matches!(
        arguments.first().and_then(Argument::as_expression).map(unparenthesized),
        Some(Expression::ArrowFunctionExpression(arrow))
            if arrow.params.rest.is_none() && arrow.params.items.len() <= parameters
    )
}

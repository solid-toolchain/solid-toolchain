//! Signal tuples: each `const [value, setValue] = createSignal(...)` a module declares whose
//! initial value is a primitive literal or absent, and what the module does with its two halves.
//! The destructured tuple is the only handle on the signal, so the module's uses of its halves
//! settle whether its value can ever change (its setter never used) and whether it is ever
//! observed (its getter never read but by the setter's own writes, the setter only ever called
//! where its result is dropped).
//!
//! Built on the call-graph facts ([`crate::calls::Calls`]), which settle, by symbol and never by
//! name:
//!
//! - **The tuple** ([`SignalTuple`]): a proven `createSignal` call ([`PrimitiveCall::proven`]:
//!   the import binding itself or a namespace import's member, of Solid 2's own packages; never
//!   through an alias) destructured in the standard shape (`const [a, set]`, `const [, set]`,
//!   `const [a]`: plain identifiers, no default, rest, nesting or other hole; through
//!   parentheses and type assertions), with no spread argument. This module adds: no first
//!   argument or a primitive literal one ([`literal`]) and **no second argument**: options may
//!   call back with the value (`equals`, through a prototype too) or name the signal for the dev
//!   tools. `createStore` and `createOptimistic` are not tuples: a store shares its state with
//!   every other store over the same object.
//! - **Every value use of each half** ([`Calls::uses`], classified by [`UseKind`]): references
//!   met before the declaration, aliases, exports, arguments, JSX, `typeof` and member uses
//!   included; type-only references are not uses. A tuple one of whose halves is exported by
//!   its declaration (`export const [a, setA] = …`) is [`SignalTuple::exported`]: another module
//!   can read or write it.
//! - **Opacity** ([`Calls::opaque`]): a module with an `eval` call or a `with` statement, or a
//!   classic script, has no tuple: code may reach any binding by name.
//! - **Where code runs** ([`Calls::enclosing`]): the innermost function holding a call.
//!
//! What stays here is what a call's value does, which the call graph does not describe:
//!
//! - **The getter's uses** ([`Getter`]): each one is a read unless it is an **own read**: the
//!   getter called with no argument (`count()`) inside a primitive expression ([`primitive`])
//!   that is an argument of a contained call of the same tuple's setter (below), in code that
//!   provably does not track: the module body outside any JSX (an element's attributes, spreads
//!   and children compile into effects). A class body (field initializers run wherever `new`
//!   does) and every function may track: a read there would subscribe it and make the write
//!   observable. That includes a native element's event handler: JSX written in it compiles
//!   into effects, and Solid 2 calls a handler with no `untrack`, so a handler dispatched
//!   synchronously from a computation (`el.click()` in a memo, a JSX expression or a render
//!   effect) runs in that computation's tracking scope. (`untrack`'s callback has no role in
//!   the call graph, so it is not proven untracked either.)
//! - **The setter's uses** ([`Setter`]): each one is **contained** when it is the callee
//!   ([`UseKind::Call`]) of a call whose result is dropped (an expression statement, `void`, a
//!   sequence's leading expression, a branch of either of those, or the body of a native
//!   element's event handler arrow, whose result the DOM ignores), not optional, and whose every
//!   argument cannot let the value out: a value that is never a function ([`never_function`]; a
//!   function is an updater, called with the previous value), or an updater written in place (at
//!   most one plain parameter, an expression body or a lone `return`) whose result is a
//!   primitive expression of its parameter. Any other use (passed, stored, returned, exported,
//!   aliased, called for its result, `new`, a tag) lets the setter out.
//! - **Reading the value without running code**: an own read or an updater's parameter only
//!   reads the value inertly when the value is a primitive that is not a bigint (an object's
//!   getter or `valueOf` runs code, and a bigint mixed with a number throws). So a tuple whose
//!   value is read that way is contained only when its initial value and every value written are
//!   [`primitive`] (by induction: operators over such primitives give such primitives).
//! - **The dev tools** ([`SignalTuple::dev_visible`]) may read and write any signal of an owner
//!   whatever the module does: every tuple of a module that imports Solid's `DEV` or `getOwner`
//!   (an owner handle, passed on, reaches the registry of its signals), binds a Solid module as
//!   a whole (a namespace or default import, a dynamic `import()` or `require` of anything but a
//!   string naming a module that is not Solid's), or reads an owner's `sourceMap`, is neither
//!   [`SignalTuple::never_written`] nor [`SignalTuple::never_read`].

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::calls::{Calls, FnId, PrimitiveCall, SolidPrimitive, UseKind};
use crate::imports::{Imports, is_solid_module};
use crate::origins::{Holds, Origins};

/// One half of the tuple, bound to an identifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub symbol: SymbolId,
    pub name: String,
    /// The binding identifier.
    pub span: oxc_span::Span,
    /// How many references the scopes resolve to it (any kind, type positions included): what
    /// TypeScript's unused-binding check (TS6133) counts.
    pub references: usize,
    /// How many value uses it has ([`Calls::uses`]; type positions are not uses).
    pub uses: usize,
}

/// The getter and what reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Getter {
    pub binding: Binding,
    /// Uses that read it (every value use but the own reads).
    pub reads: usize,
    /// Own reads: its value written back into its own state, in untracked code.
    pub own_reads: usize,
}

/// The setter and how it is used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setter {
    pub binding: Binding,
    /// Every use is a contained call (see the module documentation).
    pub contained: bool,
}

/// A destructured `createSignal` tuple over a primitive literal (or nothing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalTuple {
    /// The array pattern.
    pub pattern: oxc_span::Span,
    /// Declared under `export`.
    pub exported: bool,
    /// The dev tools may read or write the state (see the module documentation).
    pub dev_visible: bool,
    pub getter: Option<Getter>,
    pub setter: Option<Setter>,
}

impl SignalTuple {
    /// Nothing can write the state: no setter, or one with no value use, and no dev tools.
    pub fn never_written(&self) -> bool {
        !self.dev_visible
            && self
                .setter
                .as_ref()
                .is_none_or(|setter| setter.binding.uses == 0)
    }

    /// Nothing observes the state: no getter, or one only read by its own writes, every write
    /// a contained call of the setter, and no dev tools.
    pub fn never_read(&self) -> bool {
        !self.dev_visible
            && self.getter.as_ref().is_none_or(|getter| getter.reads == 0)
            && self.setter.as_ref().is_none_or(|setter| setter.contained)
    }
}

/// The module's signal tuples, in source order.
#[derive(Debug, Default)]
pub struct SignalTuples(Vec<SignalTuple>);

impl SignalTuples {
    /// Whether a tuple of `program` may be never written or never read, from a light walk and
    /// the scopes' references alone ([`Prefilter`]): a necessary condition of a report under
    /// the call-graph facts, so a caller may skip building them (and [`SignalTuples::find`])
    /// when it is false. False when the module binds `DEV` or `getOwner`, or a Solid module as
    /// a whole: every tuple is then [`SignalTuple::dev_visible`].
    pub fn may_report(program: &Program<'_>, scoping: &Scoping, imports: &Imports) -> bool {
        imports.imports_solid(&["createSignal"])
            && !imports.imports_solid(&["DEV", "getOwner", "*", "default"])
            && Prefilter::may_report(program, scoping, imports)
    }

    /// The tuples `program` declares (its scopes built), with the uses of their halves, from
    /// the module's call-graph facts ([`Calls::find`] over the same tree).
    pub fn find<'o>(
        program: &Program<'_>,
        scoping: &Scoping,
        imports: &Imports,
        calls: &Calls,
        origins: &dyn Fn() -> &'o Origins,
    ) -> Self {
        if calls.opaque() {
            return Self::default();
        }
        let mut candidates: Vec<(NodeId, &PrimitiveCall)> = calls
            .primitive_calls()
            .filter(|(_, call)| {
                call.primitive == SolidPrimitive::CreateSignal
                    && call.proven
                    && call.arity.is_some_and(|arity| arity <= 1)
                    && (call.getter.is_some() || call.setter.is_some())
            })
            .collect();
        if candidates.is_empty() {
            return Self::default();
        }
        candidates.sort_by_key(|(_, call)| call.span.start);
        let mut halves = FxHashMap::default();
        for (index, (_, call)) in candidates.iter().enumerate() {
            halves.extend(call.getter.map(|symbol| (symbol, (index, Half::Getter))));
            halves.extend(call.setter.map(|symbol| (symbol, (index, Half::Setter))));
        }
        let mut walk = Walk {
            scoping,
            calls,
            origins,
            candidates: candidates
                .iter()
                .enumerate()
                .map(|(index, (node, _))| (*node, index))
                .collect(),
            halves,
            declared: vec![None; candidates.len()],
            values: vec![Values::default(); candidates.len()],
            discarded: FxHashSet::default(),
            jsx: 0,
            own_reads: FxHashSet::default(),
            contained_calls: FxHashSet::default(),
            dev: imports.imports_solid(&["DEV", "getOwner", "*", "default"]),
        };
        walk.visit_program(program);
        let dev_visible = walk.dev;
        let mut tuples = Vec::new();
        for (index, (_, call)) in candidates.iter().enumerate() {
            let Some(pattern) = walk.declared[index] else {
                continue;
            };
            let binding = |symbol: SymbolId| Binding {
                symbol,
                name: scoping.symbol_name(symbol).to_owned(),
                span: scoping.symbol_span(symbol),
                references: scoping.get_resolved_reference_ids(symbol).len(),
                uses: calls.uses(symbol).len(),
            };
            let exported = [call.getter, call.setter]
                .into_iter()
                .flatten()
                .any(|symbol| {
                    let span = scoping.symbol_span(symbol);
                    calls
                        .uses(symbol)
                        .iter()
                        .any(|(_, used)| used.kind == UseKind::Export && used.span == span)
                });
            let getter = call.getter.map(|symbol| {
                let own_reads = calls
                    .uses(symbol)
                    .iter()
                    .filter(|(_, used)| {
                        matches!(used.kind, UseKind::Call { call } if walk.own_reads.contains(&call))
                    })
                    .count();
                let binding = binding(symbol);
                Getter {
                    reads: binding.uses - own_reads,
                    own_reads,
                    binding,
                }
            });
            let values = walk.values[index];
            let reads_value =
                values.updater_reads || getter.as_ref().is_some_and(|getter| getter.own_reads > 0);
            let setter = call.setter.map(|symbol| Setter {
                contained: !(reads_value && values.opaque)
                    && calls.uses(symbol).iter().all(|(_, used)| {
                        matches!(used.kind, UseKind::Call { call } if walk.contained_calls.contains(&call))
                    }),
                binding: binding(symbol),
            });
            tuples.push(SignalTuple {
                pattern,
                exported,
                dev_visible,
                getter,
                setter,
            });
        }
        Self(tuples)
    }

    pub fn iter(&self) -> impl Iterator<Item = &SignalTuple> {
        self.0.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Half {
    Getter,
    Setter,
}

/// How a tuple's value is used and what it may hold, beyond its halves' uses.
#[derive(Clone, Copy, Default)]
struct Values {
    /// An updater reads the previous value through its parameter.
    updater_reads: bool,
    /// The state may hold a value other than a non-bigint primitive: a bigint initial value, or
    /// a write that is not [`primitive`].
    opaque: bool,
}

/// `expression` without parentheses and TypeScript wrappers: what the runtime evaluates.
fn bare<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            Expression::TSInstantiationExpression(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

fn symbol_of(scoping: &Scoping, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
    scoping
        .get_reference(identifier.reference_id.get()?)
        .symbol_id()
}

/// Whether `identifier` is the global `undefined`, `NaN` or `Infinity` (no binding shadows it).
fn global_constant(scoping: &Scoping, identifier: &IdentifierReference<'_>) -> bool {
    symbol_of(scoping, identifier).is_none()
        && matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity")
}

/// Whether `expression` evaluates to a value that is never a function, as the module settles
/// it: a literal (a regular expression included), a template, an array or object literal, a
/// unary, binary or update operator's result, the global `undefined`/`NaN`/`Infinity`, a
/// binding the value origins know holds a value or an array ([`Origins::holds`]); through
/// `?:`, `??`, `&&`, `||` (each operand), sequences and plain assignments (their value), and a
/// compound arithmetic or bitwise assignment (a number or a string). A logical assignment
/// (`??=`, `||=`, `&&=`) may be its target's value: not known. Anything else (a call, a member
/// read, `new`, JSX, `await`, a parameter, an import) is not known.
pub fn never_function<'o>(
    scoping: &Scoping,
    origins: &dyn Fn() -> &'o Origins,
    expression: &Expression<'_>,
) -> bool {
    match bare(expression) {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::RegExpLiteral(_)
        | Expression::TemplateLiteral(_)
        | Expression::ArrayExpression(_)
        | Expression::ObjectExpression(_)
        | Expression::BinaryExpression(_)
        | Expression::UpdateExpression(_)
        | Expression::PrivateInExpression(_) => true,
        // `typeof`, `!`, `-`, `+`, `~`, `void`, `delete`: a primitive.
        Expression::UnaryExpression(_) => true,
        Expression::Identifier(identifier) => match symbol_of(scoping, identifier) {
            Some(symbol) => matches!(origins().holds(symbol), Some(Holds::Value | Holds::Array)),
            None => global_constant(scoping, identifier),
        },
        Expression::ConditionalExpression(conditional) => {
            never_function(scoping, origins, &conditional.consequent)
                && never_function(scoping, origins, &conditional.alternate)
        }
        Expression::LogicalExpression(logical) => {
            never_function(scoping, origins, &logical.left)
                && never_function(scoping, origins, &logical.right)
        }
        Expression::SequenceExpression(sequence) => sequence
            .expressions
            .last()
            .is_some_and(|last| never_function(scoping, origins, last)),
        // A logical assignment's value is either operand: the target's, which may be a
        // function (`f ??= () => x`), is not known.
        Expression::AssignmentExpression(assignment) => match assignment.operator {
            AssignmentOperator::Assign => never_function(scoping, origins, &assignment.right),
            operator => !operator.is_logical(),
        },
        _ => false,
    }
}

/// A primitive literal: a string, number, bigint, boolean or `null`, a negated number or bigint,
/// a template with no expression (not a regular expression, an array or an object), through
/// parentheses and type assertions.
pub fn literal(expression: &Expression<'_>) -> bool {
    match bare(expression) {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        Expression::UnaryExpression(unary) => {
            unary.operator == UnaryOperator::UnaryNegation
                && matches!(
                    bare(&unary.argument),
                    Expression::NumericLiteral(_) | Expression::BigIntLiteral(_)
                )
        }
        _ => false,
    }
}

/// Whether `argument` of a dynamic `import()` or `require` may load a Solid module: anything
/// but a string naming a module that is not one of Solid's.
fn may_load_solid(argument: Option<&Expression<'_>>) -> bool {
    match argument.map(bare) {
        Some(Expression::StringLiteral(source)) => {
            source.value.as_str().is_none_or(is_solid_module)
        }
        _ => true,
    }
}

/// A light walk that proves no tuple can be reported, so that the call-graph facts need not be
/// built. Each check is a necessary condition of a report under the facts (it never drops a
/// tuple they would report): a declarator `[g, s] = createSignal(…)` (through parentheses and
/// type assertions; at most two identifier elements or holes; the callee a binding imported by
/// name from Solid; no spread, at most one argument, a [`literal`] one) where
///
/// - **never written** needs a getter with a value reference and a setter with none (or no
///   setter): every value use of a binding is a value reference;
/// - **never read** needs a setter with a value reference, each one the callee of a call (a
///   contained call is one), and every value reference of the getter the callee of a call with
///   no argument inside the span of one of those setter calls (an own read is one).
struct Prefilter<'s> {
    scoping: &'s Scoping,
    imports: &'s Imports,
    /// `(getter, setter)` of each declarator that may be a tuple.
    tuples: Vec<(Option<SymbolId>, Option<SymbolId>)>,
    /// Each identifier callee's reference: its call's span, and whether it has no argument.
    callees: FxHashMap<oxc_syntax::reference::ReferenceId, (oxc_span::Span, bool)>,
}

impl Prefilter<'_> {
    fn may_report(program: &Program<'_>, scoping: &Scoping, imports: &Imports) -> bool {
        let mut walk = Prefilter {
            scoping,
            imports,
            tuples: Vec::new(),
            callees: FxHashMap::default(),
        };
        walk.visit_program(program);
        walk.tuples
            .iter()
            .any(|&(getter, setter)| walk.may_report_tuple(getter, setter))
    }

    fn values(&self, symbol: SymbolId) -> impl Iterator<Item = oxc_syntax::reference::ReferenceId> {
        self.scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .copied()
            .filter(|&reference| self.scoping.get_reference(reference).flags().is_value())
    }

    fn may_report_tuple(&self, getter: Option<SymbolId>, setter: Option<SymbolId>) -> bool {
        let setter_values: Vec<_> =
            setter.map_or_else(Vec::new, |setter| self.values(setter).collect());
        // Never written.
        if setter_values.is_empty() {
            return getter.is_some_and(|getter| self.values(getter).next().is_some());
        }
        // Never read.
        let mut writes = Vec::with_capacity(setter_values.len());
        for reference in &setter_values {
            match self.callees.get(reference) {
                Some(&(span, _)) => writes.push((span.start, span.end)),
                None => return false,
            }
        }
        // Sorted by start, each with the furthest end among the writes starting at or before
        // it: a span lies in some write when the last write starting at or before it reaches
        // past its end that way. One binary search per getter reference, not a scan.
        writes.sort_unstable();
        let mut furthest = 0;
        for write in &mut writes {
            furthest = furthest.max(write.1);
            write.1 = furthest;
        }
        getter.is_none_or(|getter| {
            self.values(getter).all(|reference| {
                self.callees.get(&reference).is_some_and(|&(span, bare)| {
                    let before = writes.partition_point(|&(start, _)| start <= span.start);
                    bare && before > 0 && span.end <= writes[before - 1].1
                })
            })
        })
    }
}

impl<'a> Visit<'a> for Prefilter<'_> {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let (BindingPattern::ArrayPattern(pattern), Some(init)) =
            (&declarator.id, &declarator.init)
            && let Expression::CallExpression(call) = bare(init)
            && let Expression::Identifier(callee) = bare(&call.callee)
            && symbol_of(self.scoping, callee)
                .is_some_and(|symbol| self.imports.is_solid(symbol, "createSignal"))
            && pattern.rest.is_none()
            && pattern.elements.len() <= 2
            && match call.arguments.as_slice() {
                [] => true,
                [argument] => argument.as_expression().is_some_and(literal),
                _ => false,
            }
        {
            let symbol = |index: usize| match pattern.elements.get(index) {
                Some(Some(BindingPattern::BindingIdentifier(id))) => id.symbol_id.get(),
                _ => None,
            };
            self.tuples.push((symbol(0), symbol(1)));
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::Identifier(callee) = bare(&call.callee)
            && let Some(reference) = callee.reference_id.get()
        {
            self.callees
                .insert(reference, (call.span, call.arguments.is_empty()));
        }
        walk::walk_call_expression(self, call);
    }
}

/// Classifies the setter calls and own reads of the candidate tuples, in one walk.
struct Walk<'s, 'o> {
    scoping: &'s Scoping,
    calls: &'s Calls,
    origins: &'s dyn Fn() -> &'o Origins,
    /// The candidate calls, by node, to their index.
    candidates: FxHashMap<NodeId, usize>,
    /// Each candidate's halves.
    halves: FxHashMap<SymbolId, (usize, Half)>,
    /// Per candidate: its array pattern, when its declarator is met with an allowed initial
    /// value.
    declared: Vec<Option<oxc_span::Span>>,
    /// Per candidate.
    values: Vec<Values>,
    /// Calls whose result is dropped.
    discarded: FxHashSet<NodeId>,
    /// JSX elements and fragments the walk is in.
    jsx: u32,
    /// Getter calls that are own reads.
    own_reads: FxHashSet<NodeId>,
    /// Setter calls that are contained.
    contained_calls: FxHashSet<NodeId>,
    /// The dev tools may reach the module's signals (see the module documentation).
    dev: bool,
}

impl Walk<'_, '_> {
    fn half(&self, identifier: &IdentifierReference<'_>) -> Option<(usize, Half)> {
        self.halves
            .get(&symbol_of(self.scoping, identifier)?)
            .copied()
    }

    /// Marks the calls whose result `expression` drops when it is itself dropped.
    fn drop_result(&mut self, expression: &Expression<'_>) {
        match bare(expression) {
            Expression::CallExpression(call) => {
                self.discarded.insert(call.node_id());
            }
            Expression::SequenceExpression(sequence) => {
                for expression in &sequence.expressions {
                    self.drop_result(expression);
                }
            }
            Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::Void => {
                self.drop_result(&unary.argument);
            }
            Expression::ConditionalExpression(conditional) => {
                self.drop_result(&conditional.consequent);
                self.drop_result(&conditional.alternate);
            }
            Expression::LogicalExpression(logical) => self.drop_result(&logical.right),
            _ => {}
        }
    }

    /// Whether code at `offset` provably does not track: in the module body outside any JSX
    /// (an element's attributes, spreads and children compile into effects). Every function may
    /// run where something tracks: a class body (field initializers run wherever `new` does), and
    /// a native element's event handler too: JSX written in it compiles into effects, and Solid
    /// calls a handler with no `untrack`, so one dispatched synchronously from a computation
    /// (`el.click()` in a memo, a JSX expression or a render effect) runs in its tracking scope.
    fn untracked(&self, offset: u32) -> bool {
        self.jsx == 0 && self.calls.enclosing(offset) == FnId::MODULE
    }

    /// Whether `argument` of a call of tuple `index`'s setter keeps the value in (see the module
    /// documentation), recording what it writes in `values`. Own reads found in it are added to
    /// `reads`.
    fn contained_argument(
        &self,
        index: usize,
        argument: &Argument<'_>,
        values: &mut Values,
        reads: &mut Vec<NodeId>,
    ) -> bool {
        let Some(expression) = argument.as_expression() else {
            return false;
        };
        let own = |identifier: &IdentifierReference<'_>| {
            self.half(identifier) == Some((index, Half::Getter))
        };
        let (params, result) = match bare(expression) {
            Expression::ArrowFunctionExpression(arrow) if !arrow.r#async => (
                &arrow.params,
                arrow
                    .get_expression()
                    .or_else(|| arrow.get_function_body().and_then(lone_return)),
            ),
            Expression::FunctionExpression(function)
                if !function.r#async && !function.generator =>
            {
                (
                    &function.params,
                    function.body.as_deref().and_then(lone_return),
                )
            }
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
                return false;
            }
            value => {
                if let Some(found) =
                    primitive(self.scoping, value, None, &mut |identifier| own(identifier))
                {
                    reads.extend(found);
                    return true;
                }
                // Not a primitive: contained when it is not an updater, but the state may now
                // hold a value whose reads run code. Its getter uses stay reads.
                values.opaque = true;
                return never_function(self.scoping, self.origins, value);
            }
        };
        let Some(result) = result else {
            return false;
        };
        if params.rest.is_some() || params.items.len() > 1 {
            return false;
        }
        let parameter = match params.items.first() {
            None => None,
            Some(param) => match &param.pattern {
                BindingPattern::BindingIdentifier(identifier) if param.initializer.is_none() => {
                    values.updater_reads = true;
                    match identifier.symbol_id.get() {
                        Some(symbol) => Some(symbol),
                        None => return false,
                    }
                }
                _ => return false,
            },
        };
        match primitive(self.scoping, result, parameter, &mut |identifier| {
            own(identifier)
        }) {
            Some(found) => {
                reads.extend(found);
                true
            }
            None => false,
        }
    }
}

/// The expression of a function body that is a lone `return` of one.
fn lone_return<'b, 'a>(body: &'b FunctionBody<'a>) -> Option<&'b Expression<'a>> {
    match body.statements.as_slice() {
        [Statement::ReturnStatement(statement)] => statement.argument.as_ref(),
        _ => None,
    }
}

/// Whether `expression` evaluates, running no code of the program's and throwing nothing, to a
/// primitive that is not a bigint when its operands are such primitives: a string, number,
/// boolean or `null` literal, a template, the global `undefined`/`NaN`/`Infinity`, `parameter`
/// (an updater's previous value), a call with no argument of a getter `own` accepts (an own
/// read, returned in the list by its call), through unary operators (not `delete`), binary
/// operators (not `in` or `instanceof`, which throw on a primitive), `?:`, `??`, `&&`, `||` and
/// sequences. `None` when it is not one.
fn primitive(
    scoping: &Scoping,
    expression: &Expression<'_>,
    parameter: Option<SymbolId>,
    own: &mut dyn FnMut(&IdentifierReference<'_>) -> bool,
) -> Option<Vec<NodeId>> {
    fn walk(
        scoping: &Scoping,
        expression: &Expression<'_>,
        parameter: Option<SymbolId>,
        own: &mut dyn FnMut(&IdentifierReference<'_>) -> bool,
        found: &mut Vec<NodeId>,
    ) -> bool {
        match bare(expression) {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => true,
            Expression::TemplateLiteral(template) => template
                .expressions
                .iter()
                .all(|inner| walk(scoping, inner, parameter, own, found)),
            Expression::Identifier(identifier) => {
                global_constant(scoping, identifier)
                    || parameter
                        .is_some_and(|parameter| symbol_of(scoping, identifier) == Some(parameter))
            }
            Expression::CallExpression(call) => {
                let Expression::Identifier(callee) = bare(&call.callee) else {
                    return false;
                };
                if !call.arguments.is_empty() || call.optional || !own(callee) {
                    return false;
                }
                found.push(call.node_id());
                true
            }
            Expression::UnaryExpression(unary) => {
                unary.operator != UnaryOperator::Delete
                    && walk(scoping, &unary.argument, parameter, own, found)
            }
            Expression::BinaryExpression(binary) => {
                !matches!(
                    binary.operator,
                    BinaryOperator::In | BinaryOperator::Instanceof
                ) && walk(scoping, &binary.left, parameter, own, found)
                    && walk(scoping, &binary.right, parameter, own, found)
            }
            Expression::LogicalExpression(logical) => {
                walk(scoping, &logical.left, parameter, own, found)
                    && walk(scoping, &logical.right, parameter, own, found)
            }
            Expression::ConditionalExpression(conditional) => {
                walk(scoping, &conditional.test, parameter, own, found)
                    && walk(scoping, &conditional.consequent, parameter, own, found)
                    && walk(scoping, &conditional.alternate, parameter, own, found)
            }
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .iter()
                .all(|inner| walk(scoping, inner, parameter, own, found)),
            _ => false,
        }
    }
    let mut found = Vec::new();
    walk(scoping, expression, parameter, own, &mut found).then_some(found)
}

/// Whether a native element's event handler is named: `on` and an uppercase letter.
fn handler_name(name: &JSXAttributeName<'_>) -> bool {
    let JSXAttributeName::Identifier(name) = name else {
        return false;
    };
    name.name
        .strip_prefix("on")
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()))
}

/// A native element: a lowercase identifier tag.
fn native(name: &JSXElementName<'_>) -> bool {
    match name {
        JSXElementName::Identifier(identifier) => identifier
            .name
            .starts_with(|c: char| c.is_ascii_lowercase()),
        _ => false,
    }
}

impl<'a> Visit<'a> for Walk<'_, '_> {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let (BindingPattern::ArrayPattern(pattern), Some(init)) =
            (&declarator.id, &declarator.init)
            && let Expression::CallExpression(call) = bare(init)
            && let Some(&index) = self.candidates.get(&call.node_id())
        {
            match call.arguments.as_slice() {
                [] => self.declared[index] = Some(pattern.span),
                [argument] => {
                    if let Some(expression) = argument.as_expression()
                        && literal(expression)
                    {
                        self.declared[index] = Some(pattern.span);
                        // A bigint: reading it with a number throws.
                        self.values[index].opaque |=
                            primitive(self.scoping, expression, None, &mut |_| false).is_none();
                    }
                }
                _ => {}
            }
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_expression_statement(&mut self, statement: &ExpressionStatement<'a>) {
        self.drop_result(&statement.expression);
        walk::walk_expression_statement(self, statement);
    }

    fn visit_sequence_expression(&mut self, sequence: &SequenceExpression<'a>) {
        if let Some((_, leading)) = sequence.expressions.split_last() {
            for expression in leading {
                self.drop_result(expression);
            }
        }
        walk::walk_sequence_expression(self, sequence);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Void {
            self.drop_result(&unary.argument);
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.jsx += 1;
        walk::walk_jsx_element(self, element);
        self.jsx -= 1;
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.jsx += 1;
        walk::walk_jsx_fragment(self, fragment);
        self.jsx -= 1;
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        if native(&element.name) {
            for attribute in &element.attributes {
                let JSXAttributeItem::Attribute(attribute) = attribute else {
                    continue;
                };
                if !handler_name(&attribute.name) {
                    continue;
                }
                let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
                else {
                    continue;
                };
                let Some(expression) = container.expression.as_expression() else {
                    continue;
                };
                if let Expression::ArrowFunctionExpression(arrow) = bare(expression)
                    && let Some(body) = arrow.get_expression()
                {
                    self.drop_result(body);
                }
            }
        }
        walk::walk_jsx_opening_element(self, element);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        self.dev |= member.property.name == "sourceMap";
        walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        self.dev |= matches!(&member.expression, Expression::StringLiteral(key) if key.value == "sourceMap");
        walk::walk_computed_member_expression(self, member);
    }

    fn visit_import_expression(&mut self, import: &ImportExpression<'a>) {
        self.dev |= may_load_solid(Some(&import.source));
        walk::walk_import_expression(self, import);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::Identifier(callee) = bare(&call.callee) {
            match self.half(callee) {
                Some((index, Half::Setter)) => {
                    let mut reads = Vec::new();
                    let mut values = self.values[index];
                    let contained = self.discarded.contains(&call.node_id())
                        && !call.optional
                        && call.arguments.iter().all(|argument| {
                            self.contained_argument(index, argument, &mut values, &mut reads)
                        });
                    self.values[index] = values;
                    if contained {
                        self.contained_calls.insert(call.node_id());
                        if self.untracked(call.span.start) {
                            self.own_reads.extend(reads);
                        }
                    }
                }
                Some((_, Half::Getter)) => {}
                None => {
                    // `require(…)`, unbound: it may load a Solid module as a whole.
                    if callee.name == "require" && symbol_of(self.scoping, callee).is_none() {
                        self.dev |= may_load_solid(
                            call.arguments.first().and_then(Argument::as_expression),
                        );
                    }
                }
            }
        }
        walk::walk_call_expression(self, call);
    }
}

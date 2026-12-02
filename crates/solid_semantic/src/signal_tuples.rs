//! Signal tuples: each `const [value, setValue] = createSignal(...)` (and `createStore`,
//! `createOptimistic`) a module declares, and what the module does with its two halves. The
//! destructured tuple is the only handle on the signal, so the scopes settle whether its value
//! can ever change (its setter never referenced) and whether it is ever observed (its getter never
//! read but by the setter's own writes, the setter only ever called where its result is dropped).
//!
//! Decided by symbol, from the scopes and Solid's imports ([`crate::imports::Imports`]), never
//! from a name:
//!
//! - **The tuple** ([`SignalTuple`]): a `const` whose initializer calls `createSignal`,
//!   `createOptimistic` or `createStore` imported from Solid (through type assertions), bound to
//!   an array pattern of at most two elements, each a plain identifier or a hole (no default, no
//!   rest, no nested pattern). Its first argument is classified ([`Initial`]): absent, a value
//!   that is never a function ([`never_function`]), a function (Solid 2's writable memo or
//!   derived store, whose value its function computes), or not known. Its options (the second
//!   argument) are [`SignalTuple::inert_options`] when absent or an object literal holding no
//!   function and no spread: `equals` and `unobserved` are callbacks Solid calls with the value.
//!   A declaration under `export` is [`SignalTuple::exported`]: another module can read or
//!   write it.
//! - **The getter's references** ([`Getter`]): each one is a read unless it is an **own read**:
//!   the getter's value written back into its own state, read in an argument of a contained call
//!   of the same tuple's setter (below), in code that does not track (a native element's event
//!   handler, written in place, or the module's top level outside a JSX expression container,
//!   which compiles into an effect, and a class field initializer, which runs wherever `new`
//!   does: a read in a tracking scope would subscribe it and make the write observable). A signal's own read is a call with no
//!   argument (`count()`), a store's a member read (`state.n`); the argument holding it reads
//!   nothing else that leaves it: operators, literals, member reads and other own reads only
//!   ([`pure`]). [`Getter::calls_only`]: every reference is a call with no argument.
//! - **The setter's references** ([`Setter`]): each one is **contained** when it is the callee
//!   of a call whose result is dropped (an expression statement, `void`, a sequence's leading
//!   expression, a branch of either of those, or the body of a native element's event handler
//!   arrow, whose result the DOM ignores) and whose every argument cannot let the value out: a
//!   value that is never a function (a function is an updater, called with the previous
//!   value; a store's setter takes only an updater, and throws on a value), or an updater
//!   written in place whose body only computes the next value from its
//!   parameter (operators, literals, member reads) or, for a store, mutates its draft
//!   (assignments, `++`/`--`, `delete`, the array mutators) with fresh values ([`fresh`]) and
//!   returns nothing, the draft or a fresh value. A store's draft is mutated in place: only a
//!   store whose initial value is fresh shares no object with the rest of the program (two
//!   stores over one object see each other's writes), and a signal's updater mutates nothing
//!   (its previous value may be any object). Any other reference (passed,
//!   stored, returned, exported, called for its result) lets the setter out.
//!
//! - **The dev tools** ([`SignalTuple::dev_visible`]) may read a signal's state whatever the
//!   module does: one its options name (`{ name: "count" }`), or any in a module that reads
//!   Solid's dev registry (an owner's `sourceMap`, Solid's `DEV`). Such a tuple is never
//!   [`SignalTuple::never_read`].
//!
//! A module with a direct `eval` call has no tuple: its scopes do not see every reference (a
//! `with` statement cannot occur: a module importing Solid is strict code).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::imports::Imports;
use crate::origins::{Holds, Origins};

/// The primitive a tuple comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TupleKind {
    /// `createSignal`.
    Signal,
    /// `createOptimistic`.
    Optimistic,
    /// `createStore`.
    Store,
}

impl TupleKind {
    /// What the state is called in a message: `signal`, `optimistic value`, `store`.
    pub fn noun(self) -> &'static str {
        match self {
            TupleKind::Signal => "signal",
            TupleKind::Optimistic => "optimistic value",
            TupleKind::Store => "store",
        }
    }
}

/// The primitive's first argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Initial {
    /// No argument: the state starts `undefined`.
    Absent,
    /// A value that is never a function ([`never_function`]).
    Value,
    /// A function: a writable memo (`createSignal(fn)`) or a derived store, whose value the
    /// function computes, tracked.
    Function,
    /// Anything else: a function or not.
    Unknown,
}

/// One half of the tuple, bound to an identifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub symbol: SymbolId,
    pub name: String,
    /// The binding identifier.
    pub span: oxc_span::Span,
    /// How many references the scopes resolve to it (any kind, type positions included).
    pub references: usize,
}

/// The getter and what reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Getter {
    pub binding: Binding,
    /// References that read it (every reference but the own reads).
    pub reads: usize,
    /// Own reads: its value written back into its own state, in untracked code.
    pub own_reads: usize,
    /// Every reference is a call with no argument (`count()`).
    pub calls_only: bool,
}

/// The setter and how it is used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setter {
    pub binding: Binding,
    /// Every reference is a contained call (see the module documentation).
    pub contained: bool,
}

/// A destructured tuple of one of Solid's writable primitives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalTuple {
    pub kind: TupleKind,
    /// The declarator (`[count, setCount] = createSignal(0)`).
    pub declarator: oxc_span::Span,
    /// The array pattern.
    pub pattern: oxc_span::Span,
    /// The declarator has a type annotation, or the call type arguments.
    pub typed: bool,
    /// Declared under `export`.
    pub exported: bool,
    pub initial: Initial,
    /// The first argument's span, when there is one.
    pub argument: Option<oxc_span::Span>,
    /// The first argument is a literal written in place that evaluates to the same value each
    /// time ([`literal`]).
    pub literal: bool,
    /// The first argument is a fresh value ([`fresh`]): a store over it shares no object
    /// with anything else, so its draft's mutations reach nothing but the store.
    pub fresh: bool,
    /// Whether the call has a second argument.
    pub has_options: bool,
    /// No options, or an object literal holding no function and no spread.
    pub inert_options: bool,
    /// The dev tools may read the state: the options name it (`{ name: "count" }`, for the
    /// dev tools to show), or the module reads Solid's dev registry (an owner's `sourceMap`,
    /// Solid's `DEV`), where every signal of an owner is reachable.
    pub dev_visible: bool,
    pub getter: Option<Getter>,
    pub setter: Option<Setter>,
}

impl SignalTuple {
    /// Nothing can write the state: no setter, or one nothing references.
    pub fn never_written(&self) -> bool {
        self.setter
            .as_ref()
            .is_none_or(|setter| setter.binding.references == 0)
    }

    /// Nothing observes the state: no getter, or one only read by its own writes, and every
    /// write is a contained call of the setter.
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
    /// The tuples `program` declares (its scopes built), with the uses of their halves.
    pub fn find<'o>(
        program: &Program<'_>,
        scoping: &Scoping,
        imports: &Imports,
        origins: &dyn Fn() -> &'o Origins,
    ) -> Self {
        if !imports.imports_solid(&["createSignal", "createOptimistic", "createStore"])
            || opaque_scopes(scoping)
        {
            return Self::default();
        }
        // One walk finds the tuples and classifies their references: a reference the walk meets
        // before its tuple's declaration (in a function declared above it) is not classified,
        // and counts as a read or a use that lets the setter out ([`Uses::finish`]).
        let mut uses = Uses {
            scoping,
            imports,
            origins,
            exported: false,
            tuples: Vec::new(),
            halves: FxHashMap::default(),
            discarded: FxHashSet::default(),
            handlers: FxHashSet::default(),
            functions: Vec::new(),
            own_reads: FxHashSet::default(),
            contained_calls: FxHashSet::default(),
            plain_calls: FxHashSet::default(),
            seen: FxHashSet::default(),
        };
        uses.visit_program(program);
        if uses.tuples.is_empty() {
            return Self::default();
        }
        uses.finish();
        let mut tuples = uses.tuples;
        if imports.imports_solid(&["DEV"]) || reads_source_map(program) {
            for tuple in &mut tuples {
                tuple.dev_visible = true;
            }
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

/// Whether the scopes miss references: a direct `eval` call (it reads and writes the locals
/// it sees). A `with` statement cannot occur: a module importing Solid is strict code.
fn opaque_scopes(scoping: &Scoping) -> bool {
    scoping.root_unresolved_references().contains_key("eval")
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

/// Whether `expression` evaluates to a value that is never a function, as the module settles
/// it: a literal (a regular expression included), a template, an array or object literal, a
/// unary, binary or update operator's result, `undefined`/`NaN`/`Infinity` (the globals), a
/// binding the value origins know holds a value or an array ([`Origins::holds`]); through
/// `?:`, `??`, `&&`, `||` (each operand), sequences and plain assignments (their value), and a
/// compound arithmetic or bitwise assignment (a number or a string). A logical assignment
/// (`??=`, `||=`, `&&=`) may be its target's value: not known. Anything
/// else (a call, a member read, `new`, JSX, `await`, a parameter, an import) is not known.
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
            None => matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity"),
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

/// Finds the tuples (the first pass).
struct Declared<'s, 'o> {
    scoping: &'s Scoping,
    imports: &'s Imports,
    origins: &'s dyn Fn() -> &'o Origins,
    /// Inside an `export` of a variable declaration.
    exported: bool,
}

impl Declared<'_, '_> {
    fn kind(&self, init: &Expression<'_>) -> Option<(TupleKind, bool)> {
        let Expression::CallExpression(call) = bare(init) else {
            return None;
        };
        let Expression::Identifier(callee) = &call.callee else {
            return None;
        };
        let symbol = symbol_of(self.scoping, callee)?;
        let kind = [
            ("createSignal", TupleKind::Signal),
            ("createOptimistic", TupleKind::Optimistic),
            ("createStore", TupleKind::Store),
        ]
        .into_iter()
        .find(|(name, _)| self.imports.is_solid(symbol, name))?
        .1;
        Some((kind, call.type_arguments.is_some()))
    }

    fn binding(&self, element: Option<&BindingPattern<'_>>) -> Result<Option<Binding>, ()> {
        match element {
            None => Ok(None),
            Some(BindingPattern::BindingIdentifier(identifier)) => {
                let symbol = identifier.symbol_id.get().ok_or(())?;
                Ok(Some(Binding {
                    symbol,
                    name: identifier.name.to_string(),
                    span: identifier.span,
                    references: self.scoping.get_resolved_reference_ids(symbol).len(),
                }))
            }
            Some(_) => Err(()),
        }
    }

    fn tuple(&self, declarator: &VariableDeclarator<'_>) -> Option<SignalTuple> {
        let init = declarator.init.as_ref()?;
        let (kind, type_arguments) = self.kind(init)?;
        let BindingPattern::ArrayPattern(pattern) = &declarator.id else {
            return None;
        };
        if pattern.rest.is_some() || pattern.elements.len() > 2 {
            return None;
        }
        let getter = self
            .binding(pattern.elements.first().and_then(Option::as_ref))
            .ok()?;
        let setter = self
            .binding(pattern.elements.get(1).and_then(Option::as_ref))
            .ok()?;
        let Expression::CallExpression(call) = bare(init) else {
            return None;
        };
        let first = call.arguments.first();
        let initial = match first {
            None => Initial::Absent,
            Some(Argument::SpreadElement(_)) => return None,
            Some(argument) => {
                let expression = argument.to_expression();
                match bare(expression) {
                    Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
                        Initial::Function
                    }
                    Expression::Identifier(identifier)
                        if symbol_of(self.scoping, identifier).is_some_and(|symbol| {
                            (self.origins)().holds(symbol) == Some(Holds::Function)
                        }) =>
                    {
                        Initial::Function
                    }
                    _ if never_function(self.scoping, self.origins, expression) => Initial::Value,
                    _ => Initial::Unknown,
                }
            }
        };
        let options = call.arguments.get(1);
        let inert_options = call.arguments.len() <= 2
            && options.is_none_or(|options| match options {
                Argument::SpreadElement(_) => false,
                argument => inert(self.scoping, self.origins, argument.to_expression()),
            });
        Some(SignalTuple {
            kind,
            declarator: declarator.span,
            pattern: pattern.span,
            typed: type_arguments || declarator.type_annotation.is_some(),
            exported: self.exported,
            initial,
            argument: first.map(GetSpan::span),
            literal: first.and_then(Argument::as_expression).is_some_and(literal),
            fresh: first.and_then(Argument::as_expression).is_some_and(fresh),
            has_options: options.is_some(),
            inert_options,
            dev_visible: options.is_some_and(|options| named(options.to_expression())),
            getter: getter.map(|binding| Getter {
                binding,
                reads: 0,
                own_reads: 0,
                calls_only: true,
            }),
            setter: setter.map(|binding| Setter {
                binding,
                contained: true,
            }),
        })
    }
}

/// A literal written in place that evaluates to the same value each time: a string, number,
/// bigint, boolean or `null`, a negated number, a template with no expression (not a regular
/// expression, an array or an object: a new one each time), with no parentheses or type
/// assertion around it.
pub fn literal(expression: &Expression<'_>) -> bool {
    match expression {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        Expression::UnaryExpression(unary) => {
            unary.operator == UnaryOperator::UnaryNegation
                && matches!(
                    unary.argument,
                    Expression::NumericLiteral(_) | Expression::BigIntLiteral(_)
                )
        }
        _ => false,
    }
}

/// Whether `expression` evaluates to a value no other binding can hold: a primitive (a literal,
/// a template, an operator's result, `undefined`/`NaN`/`Infinity`), a regular expression literal,
/// or an array or object literal of such values (no spread, no method, no accessor), through
/// `?:`, `&&`, `||`, `??` and sequences. A store over such a value, and writes of such values
/// into its draft, share no object with the rest of the program.
pub fn fresh(expression: &Expression<'_>) -> bool {
    match bare(expression) {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::RegExpLiteral(_)
        | Expression::TemplateLiteral(_)
        | Expression::UnaryExpression(_)
        | Expression::BinaryExpression(_)
        | Expression::UpdateExpression(_)
        | Expression::PrivateInExpression(_) => true,
        Expression::Identifier(identifier) => {
            matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity")
        }
        Expression::ArrayExpression(array) => array
            .elements
            .iter()
            .all(|element| element.is_elision() || element.as_expression().is_some_and(fresh)),
        Expression::ObjectExpression(object) => {
            object.properties.iter().all(|property| match property {
                ObjectPropertyKind::SpreadProperty(_) => false,
                ObjectPropertyKind::ObjectProperty(property) => {
                    property.kind == PropertyKind::Init
                        && !property.method
                        && fresh(&property.value)
                }
            })
        }
        Expression::ConditionalExpression(conditional) => {
            fresh(&conditional.consequent) && fresh(&conditional.alternate)
        }
        Expression::LogicalExpression(logical) => fresh(&logical.left) && fresh(&logical.right),
        Expression::SequenceExpression(sequence) => {
            sequence.expressions.last().is_some_and(|last| fresh(last))
        }
        _ => false,
    }
}

/// Whether options name the signal (`{ name: ... }`, a dev tools label).
fn named(expression: &Expression<'_>) -> bool {
    let Expression::ObjectExpression(object) = bare(expression) else {
        return false;
    };
    object.properties.iter().any(|property| match property {
        ObjectPropertyKind::SpreadProperty(_) => true,
        ObjectPropertyKind::ObjectProperty(property) => {
            property.key.static_name().is_none_or(|name| name == "name")
        }
    })
}

/// Whether the module reads an owner's `sourceMap`: Solid's dev registry of the signals an
/// owner created (the dev tools' and their tests' way to reach a signal).
fn reads_source_map(program: &Program<'_>) -> bool {
    struct Found(bool);
    impl<'a> Visit<'a> for Found {
        fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
            self.0 |= member.property.name == "sourceMap";
            walk::walk_static_member_expression(self, member);
        }
        fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
            self.0 |= matches!(&member.expression, Expression::StringLiteral(key) if key.value == "sourceMap");
            walk::walk_computed_member_expression(self, member);
        }
    }
    if !program.source_text.contains("sourceMap") {
        return false;
    }
    let mut found = Found(false);
    found.visit_program(program);
    found.0
}

/// An options object Solid calls nothing of: an object literal of values that are never
/// functions, no spread, no method.
fn inert<'o>(
    scoping: &Scoping,
    origins: &dyn Fn() -> &'o Origins,
    expression: &Expression<'_>,
) -> bool {
    let Expression::ObjectExpression(object) = bare(expression) else {
        return false;
    };
    object.properties.iter().all(|property| match property {
        ObjectPropertyKind::SpreadProperty(_) => false,
        ObjectPropertyKind::ObjectProperty(property) => {
            property.kind == PropertyKind::Init
                && !property.method
                && never_function(scoping, origins, &property.value)
        }
    })
}

/// Classifies every reference of the tuples' halves (the second pass).
struct Uses<'s, 'o> {
    scoping: &'s Scoping,
    imports: &'s Imports,
    origins: &'s dyn Fn() -> &'o Origins,
    /// Inside an `export` of a variable declaration.
    exported: bool,
    tuples: Vec<SignalTuple>,
    halves: FxHashMap<SymbolId, (usize, Half)>,
    /// Calls (by span) whose result is dropped.
    discarded: FxHashSet<(u32, u32)>,
    /// Functions (by span start) written in place as a native element's event handler.
    handlers: FxHashSet<u32>,
    /// The functions the walk is in: whether each is an event handler.
    functions: Vec<bool>,
    /// Getter references that are own reads.
    own_reads: FxHashSet<ReferenceId>,
    /// Setter references that are the callee of a contained call.
    contained_calls: FxHashSet<ReferenceId>,
    /// Getter references called with no argument.
    plain_calls: FxHashSet<ReferenceId>,
    /// Every reference of a half the walk met.
    seen: FxHashSet<ReferenceId>,
}

impl Uses<'_, '_> {
    fn half(&self, identifier: &IdentifierReference<'_>) -> Option<(usize, Half)> {
        self.halves
            .get(&symbol_of(self.scoping, identifier)?)
            .copied()
    }

    /// Marks the calls whose result `expression` drops when it is itself dropped.
    fn drop_result(&mut self, expression: &Expression<'_>) {
        match bare(expression) {
            Expression::CallExpression(call) => {
                self.discarded.insert((call.span.start, call.span.end));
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

    /// Whether the walk is in code that does not track: a native event handler written in place,
    /// or the module's top level (outside JSX expression containers and class field
    /// initializers, which push a tracking frame).
    fn untracked(&self) -> bool {
        self.functions.last().is_none_or(|&handler| handler)
    }

    /// Whether `argument` of a call of tuple `index`'s setter keeps the value in: see the module
    /// documentation. Own reads found in it are added to `reads`.
    fn contained_argument(
        &self,
        index: usize,
        argument: &Argument<'_>,
        reads: &mut Vec<ReferenceId>,
    ) -> bool {
        let Some(expression) = argument.as_expression() else {
            return false;
        };
        let mut found = Vec::new();
        let contained = match bare(expression) {
            Expression::ArrowFunctionExpression(arrow) => {
                !arrow.r#async
                    && match arrow.get_expression() {
                        Some(body) => {
                            self.updater(index, &arrow.params, None, Some(body), &mut found)
                        }
                        None => arrow.get_function_body().is_some_and(|body| {
                            self.updater(index, &arrow.params, Some(body), None, &mut found)
                        }),
                    }
            }
            Expression::FunctionExpression(function) => {
                !function.r#async
                    && !function.generator
                    && function.body.as_ref().is_some_and(|body| {
                        self.updater(index, &function.params, Some(body), None, &mut found)
                    })
            }
            // A store's setter takes only a draft updater: a value makes it throw.
            _ if self.tuples[index].kind == TupleKind::Store => false,
            value => {
                if !never_function(self.scoping, self.origins, value) {
                    false
                } else {
                    let mut pure = Pure::new(self, index);
                    pure.visit_expression(value);
                    // A value with no own read lets nothing out, whatever it evaluates (the
                    // evaluation happens with or without the state).
                    if pure.own.is_empty() || pure.pure {
                        found = pure.own;
                    }
                    true
                }
            }
        };
        if contained {
            reads.extend(found);
        }
        contained
    }

    /// Whether an updater only computes the next value from its parameter or mutates it.
    fn updater(
        &self,
        index: usize,
        params: &FormalParameters<'_>,
        body: Option<&FunctionBody<'_>>,
        expression: Option<&Expression<'_>>,
        reads: &mut Vec<ReferenceId>,
    ) -> bool {
        if params.rest.is_some() || params.items.len() > 1 {
            return false;
        }
        let draft = match params.items.first() {
            None => None,
            Some(param) => match &param.pattern {
                BindingPattern::BindingIdentifier(identifier) if param.initializer.is_none() => {
                    identifier.symbol_id.get()
                }
                _ => return false,
            },
        };
        let store = self.tuples[index].kind == TupleKind::Store;
        // A store's draft is its own object only when the store shares none with the program.
        if store && !self.tuples[index].fresh {
            return false;
        }
        let mut pure = Pure::new(self, index);
        // Only a store's draft may be mutated: a signal's previous value may be any object.
        pure.draft = draft.filter(|_| store);
        if let Some(expression) = expression
            && !pure.mutation(expression)
        {
            pure.returned(expression);
        }
        for statement in body.iter().flat_map(|body| &body.statements) {
            match statement {
                Statement::ExpressionStatement(statement) => {
                    if !pure.mutation(&statement.expression) {
                        pure.visit_expression(&statement.expression);
                    }
                }
                Statement::ReturnStatement(statement) => {
                    if let Some(argument) = &statement.argument {
                        pure.returned(argument);
                    }
                }
                _ => return false,
            }
        }
        if pure.pure {
            reads.extend(pure.own);
        }
        pure.pure
    }

    fn finish(&mut self) {
        for tuple in &mut self.tuples {
            if let Some(getter) = &mut tuple.getter {
                for &reference in self
                    .scoping
                    .get_resolved_reference_ids(getter.binding.symbol)
                {
                    if !self.plain_calls.contains(&reference) {
                        getter.calls_only = false;
                    }
                    if self.seen.contains(&reference) && self.own_reads.contains(&reference) {
                        getter.own_reads += 1;
                    } else {
                        getter.reads += 1;
                    }
                }
            }
            if let Some(setter) = &mut tuple.setter {
                setter.contained = self
                    .scoping
                    .get_resolved_reference_ids(setter.binding.symbol)
                    .iter()
                    .all(|reference| {
                        self.seen.contains(reference) && self.contained_calls.contains(reference)
                    });
            }
        }
    }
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

impl<'a> Visit<'a> for Uses<'_, '_> {
    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        let was = self.exported;
        self.exported = true;
        walk::walk_export_declaration(self, export);
        self.exported = was;
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.kind == VariableDeclarationKind::Const && !declaration.declare {
            let declared = Declared {
                scoping: self.scoping,
                imports: self.imports,
                origins: self.origins,
                exported: self.exported,
            };
            for declarator in &declaration.declarations {
                if let Some(tuple) = declared.tuple(declarator) {
                    let index = self.tuples.len();
                    if let Some(getter) = &tuple.getter {
                        self.halves
                            .insert(getter.binding.symbol, (index, Half::Getter));
                    }
                    if let Some(setter) = &tuple.setter {
                        self.halves
                            .insert(setter.binding.symbol, (index, Half::Setter));
                    }
                    self.tuples.push(tuple);
                }
            }
        }
        // A declaration nested in an exported one's initializer is not exported.
        let was = self.exported;
        self.exported = false;
        walk::walk_variable_declaration(self, declaration);
        self.exported = was;
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        let was = self.exported;
        self.exported = false;
        walk::walk_class(self, class);
        self.exported = was;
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
                match bare(expression) {
                    Expression::ArrowFunctionExpression(arrow) => {
                        self.handlers.insert(arrow.span.start);
                        if let Some(body) = arrow.get_expression() {
                            self.drop_result(body);
                        }
                    }
                    Expression::FunctionExpression(function) => {
                        self.handlers.insert(function.span.start);
                    }
                    _ => {}
                }
            }
        }
        walk::walk_jsx_opening_element(self, element);
    }

    // A JSX expression container compiles into an effect (an attribute's or a child's), so
    // the code in it tracks, at the module's top level too (a handler written in place pushes
    // its own frame inside).
    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        self.functions.push(false);
        walk::walk_jsx_expression_container(self, container);
        self.functions.pop();
    }

    // A class field's initializer runs where `new` runs (or, static, where the class is
    // defined), which may track: never taken as untracked.
    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        self.functions.push(false);
        walk::walk_property_definition(self, property);
        self.functions.pop();
    }

    fn visit_accessor_property(&mut self, property: &AccessorProperty<'a>) {
        self.functions.push(false);
        walk::walk_accessor_property(self, property);
        self.functions.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.functions
            .push(self.handlers.contains(&arrow.span.start));
        walk::walk_arrow_function_expression(self, arrow);
        self.functions.pop();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        let was = self.exported;
        self.exported = false;
        self.functions
            .push(self.handlers.contains(&function.span.start));
        walk::walk_function(self, function, flags);
        self.functions.pop();
        self.exported = was;
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Expression::Identifier(callee) = &call.callee
            && let Some((index, half)) = self.half(callee)
            && let Some(reference) = callee.reference_id.get()
        {
            match half {
                Half::Getter => {
                    if call.arguments.is_empty() && !call.optional {
                        self.plain_calls.insert(reference);
                    }
                }
                Half::Setter => {
                    let mut reads = Vec::new();
                    let contained = self.discarded.contains(&(call.span.start, call.span.end))
                        && !call.optional
                        && call
                            .arguments
                            .iter()
                            .all(|argument| self.contained_argument(index, argument, &mut reads));
                    if contained {
                        self.contained_calls.insert(reference);
                        if self.untracked() {
                            self.own_reads.extend(reads);
                        }
                    }
                }
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self.half(identifier).is_some()
            && let Some(reference) = identifier.reference_id.get()
        {
            self.seen.insert(reference);
        }
    }
}

/// Whether an expression lets nothing out of the state: only literals, operators, member reads,
/// names, the updater's parameter and own reads (`pure` stays true), collecting the own reads.
struct Pure<'u, 's, 'o> {
    uses: &'u Uses<'s, 'o>,
    index: usize,
    /// The updater's parameter, whose members may be written (a store's draft).
    draft: Option<SymbolId>,
    pure: bool,
    own: Vec<ReferenceId>,
}

/// The array methods that mutate their receiver and take no callback.
const MUTATORS: [&str; 7] = [
    "push", "pop", "shift", "unshift", "splice", "reverse", "fill",
];

impl<'u, 's, 'o> Pure<'u, 's, 'o> {
    fn new(uses: &'u Uses<'s, 'o>, index: usize) -> Self {
        Self {
            uses,
            index,
            draft: None,
            pure: true,
            own: Vec::new(),
        }
    }

    /// The tuple's getter, when `identifier` is it.
    fn own_getter(&self, identifier: &IdentifierReference<'_>) -> bool {
        self.uses.half(identifier) == Some((self.index, Half::Getter))
    }

    /// Whether `member` is a member chain on the draft parameter (`draft.a.b`, `draft[k]`),
    /// its keys checked.
    fn on_draft(&mut self, member: &MemberExpression<'_>) -> bool {
        let Some(draft) = self.draft else {
            return false;
        };
        if let MemberExpression::ComputedMemberExpression(inner) = member {
            self.visit_expression(&inner.expression);
        }
        match bare(member.object()) {
            Expression::Identifier(identifier) => {
                symbol_of(self.uses.scoping, identifier) == Some(draft)
            }
            other => other
                .as_member_expression()
                .is_some_and(|inner| self.on_draft(inner)),
        }
    }

    /// A mutation of the draft written as a statement: `draft.a = v`, `draft.n++`,
    /// `delete draft.k`, `draft.items.push(v)`; its operands checked.
    fn mutation(&mut self, expression: &Expression<'_>) -> bool {
        match bare(expression) {
            Expression::AssignmentExpression(assignment) => {
                let Some(target) = assignment.left.as_simple_assignment_target() else {
                    return false;
                };
                let Some(member) = target.as_member_expression() else {
                    return false;
                };
                if !self.on_draft(member) {
                    return false;
                }
                self.written(&assignment.right);
                true
            }
            Expression::UpdateExpression(update) => update
                .argument
                .as_member_expression()
                .is_some_and(|member| self.on_draft(member)),
            Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::Delete => {
                bare(&unary.argument)
                    .as_member_expression()
                    .is_some_and(|member| self.on_draft(member))
            }
            Expression::CallExpression(call) => {
                let Expression::StaticMemberExpression(callee) = bare(&call.callee) else {
                    return false;
                };
                if call.optional || !MUTATORS.contains(&callee.property.name.as_str()) {
                    return false;
                }
                let receiver = &callee.object;
                let on_draft = match bare(receiver) {
                    Expression::Identifier(identifier) => {
                        self.draft.is_some()
                            && symbol_of(self.uses.scoping, identifier) == self.draft
                    }
                    other => other
                        .as_member_expression()
                        .is_some_and(|member| self.on_draft(member)),
                };
                if !on_draft {
                    return false;
                }
                for argument in &call.arguments {
                    match argument.as_expression() {
                        Some(expression) => self.written(expression),
                        None => self.pure = false,
                    }
                }
                true
            }
            _ => false,
        }
    }
}

impl<'a> Visit<'a> for Pure<'_, '_, '_> {
    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if !self.pure {
            return;
        }
        match expression {
            Expression::CallExpression(call) => {
                if let Expression::Identifier(callee) = bare(&call.callee)
                    && call.arguments.is_empty()
                    && !call.optional
                    && self.own_getter(callee)
                    && let Some(reference) = callee.reference_id.get()
                {
                    self.own.push(reference);
                } else {
                    self.pure = false;
                }
            }
            Expression::StaticMemberExpression(_) | Expression::ComputedMemberExpression(_)
                if self.store_read(expression) => {}
            Expression::Identifier(identifier) => {
                // A bare getter is a function passed on, not an own read.
                if self.own_getter(identifier) {
                    self.pure = false;
                }
            }
            Expression::NewExpression(_)
            | Expression::AssignmentExpression(_)
            | Expression::UpdateExpression(_)
            | Expression::AwaitExpression(_)
            | Expression::YieldExpression(_)
            | Expression::TaggedTemplateExpression(_)
            | Expression::ImportExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_)
            | Expression::ClassExpression(_)
            | Expression::JSXElement(_)
            | Expression::JSXFragment(_)
            | Expression::ChainExpression(_)
            | Expression::Super(_)
            | Expression::ImportMeta(_)
            | Expression::NewTarget(_)
            | Expression::V8IntrinsicExpression(_) => self.pure = false,
            Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::Delete => {
                self.pure = false;
            }
            _ => walk::walk_expression(self, expression),
        }
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if property.kind != PropertyKind::Init || property.method {
            self.pure = false;
            return;
        }
        walk::walk_object_property(self, property);
    }
}

impl Pure<'_, '_, '_> {
    /// A value written into the draft: pure, and fresh ([`fresh`]) so the store shares no
    /// object it is given.
    fn written(&mut self, expression: &Expression<'_>) {
        if !fresh(expression) {
            self.pure = false;
        }
        self.visit_expression(expression);
    }

    /// An updater's result: the next value. A store takes it in (pure and fresh, or the draft
    /// itself); a signal's next value is any pure expression.
    fn returned(&mut self, expression: &Expression<'_>) {
        if self.uses.tuples[self.index].kind == TupleKind::Store {
            let draft = matches!(bare(expression), Expression::Identifier(identifier)
                if self.draft.is_some() && symbol_of(self.uses.scoping, identifier) == self.draft);
            if !draft && !fresh(expression) {
                self.pure = false;
            }
        }
        self.visit_expression(expression);
    }

    /// A store's own read: a member chain on the tuple's getter (`state.a.b`, keys pure); true
    /// when `expression` is one (recorded), false to walk it as any member read.
    fn store_read(&mut self, expression: &Expression<'_>) -> bool {
        if self.uses.tuples[self.index].kind != TupleKind::Store {
            return false;
        }
        let mut object = expression;
        loop {
            match object {
                Expression::StaticMemberExpression(inner) => object = bare(&inner.object),
                Expression::ComputedMemberExpression(inner) => {
                    self.visit_expression(&inner.expression);
                    object = bare(&inner.object);
                }
                Expression::Identifier(identifier) => {
                    if self.own_getter(identifier)
                        && let Some(reference) = identifier.reference_id.get()
                    {
                        self.own.push(reference);
                        return true;
                    }
                    return false;
                }
                _ => return false,
            }
        }
    }
}

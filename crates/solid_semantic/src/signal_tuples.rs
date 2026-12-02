//! Signal tuples: each `const [value, setValue] = createSignal(...)` a module declares whose
//! initial value is a primitive literal or absent, and what the module does with its two halves.
//! The destructured tuple is the only handle on the signal, so the scopes settle whether its
//! value can ever change (its setter never referenced) and whether it is ever observed (its
//! getter never read but by the setter's own writes, the setter only ever called where its result
//! is dropped).
//!
//! Decided by symbol, from the scopes and Solid's imports ([`crate::imports::Imports`]), never
//! from a name:
//!
//! - **The tuple** ([`SignalTuple`]): a `const` whose initializer calls `createSignal` imported
//!   from Solid (through type assertions), bound to an array pattern of at most two elements,
//!   each a plain identifier or a hole (no default, no rest, no nested pattern), with no first
//!   argument or a primitive literal one ([`literal`]) and **no second argument**: options may
//!   call back with the value (`equals`, through a prototype too) or name the signal for the dev
//!   tools. `createStore` and `createOptimistic` are not tuples: a store shares its state with
//!   every other store over the same object. A declaration under `export` is
//!   [`SignalTuple::exported`]: another module can read or write it.
//! - **The getter's references** ([`Getter`]): each one is a read unless it is an **own read**:
//!   the getter called with no argument (`count()`) inside a primitive expression ([`primitive`])
//!   that is an argument of a contained call of the same tuple's setter (below), in code that
//!   does not track (a native element's event handler, written in place, or the module's top
//!   level outside a JSX expression container, which compiles into an effect, and a class field
//!   initializer, which runs wherever `new` does: a read in a tracking scope would subscribe it
//!   and make the write observable).
//! - **The setter's references** ([`Setter`]): each one is **contained** when it is the callee
//!   of a call whose result is dropped (an expression statement, `void`, a sequence's leading
//!   expression, a branch of either of those, or the body of a native element's event handler
//!   arrow, whose result the DOM ignores) and whose every argument cannot let the value out: a
//!   value that is never a function ([`never_function`]; a function is an updater, called with
//!   the previous value), or an updater written in place (at most one plain parameter, an
//!   expression body or a lone `return`) whose result is a primitive expression of its
//!   parameter. Any other reference (passed, stored, returned, exported, called for its result)
//!   lets the setter out.
//! - **Reading the value without running code**: an own read or an updater's parameter only
//!   reads the value inertly when the value is a primitive that is not a bigint (an object's
//!   getter or `valueOf` runs code, and a bigint mixed with a number throws). So a tuple whose
//!   value is read that way is contained only when its initial value and every value written are
//!   [`primitive`] (by induction: operators over such primitives give such primitives).
//! - **The dev tools** ([`SignalTuple::dev_visible`]) may read and write any signal of an owner
//!   whatever the module does: every tuple of a module that imports Solid's `DEV` or
//!   `getOwner` (an owner handle, passed on, reaches the registry of its signals), or reads an
//!   owner's `sourceMap`, is neither [`SignalTuple::never_written`] nor
//!   [`SignalTuple::never_read`].
//!
//! A module with a direct `eval` call has no tuple: its scopes do not see every reference.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::imports::Imports;
use crate::origins::{Holds, Origins};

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
}

/// The setter and how it is used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setter {
    pub binding: Binding,
    /// Every reference is a contained call (see the module documentation).
    pub contained: bool,
}

/// A destructured `createSignal` tuple over a primitive literal (or nothing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalTuple {
    /// The array pattern.
    pub pattern: oxc_span::Span,
    /// Declared under `export`.
    pub exported: bool,
    /// The dev tools may read or write the state: the module imports Solid's `DEV` or
    /// `getOwner`, or reads an owner's `sourceMap`.
    pub dev_visible: bool,
    pub getter: Option<Getter>,
    pub setter: Option<Setter>,
}

impl SignalTuple {
    /// Nothing can write the state: no setter, or one nothing references, and no dev tools.
    pub fn never_written(&self) -> bool {
        !self.dev_visible
            && self
                .setter
                .as_ref()
                .is_none_or(|setter| setter.binding.references == 0)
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
    /// The tuples `program` declares (its scopes built), with the uses of their halves.
    pub fn find<'o>(
        program: &Program<'_>,
        scoping: &Scoping,
        imports: &Imports,
        origins: &dyn Fn() -> &'o Origins,
    ) -> Self {
        if !imports.imports_solid(&["createSignal"]) || opaque_scopes(scoping) {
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
            values: Vec::new(),
            halves: FxHashMap::default(),
            discarded: FxHashSet::default(),
            handlers: FxHashSet::default(),
            functions: Vec::new(),
            own_reads: FxHashSet::default(),
            contained_calls: FxHashSet::default(),
            seen: FxHashSet::default(),
        };
        uses.visit_program(program);
        if uses.tuples.is_empty() {
            return Self::default();
        }
        uses.finish();
        let mut tuples = uses.tuples;
        if imports.imports_solid(&["DEV", "getOwner"]) || reads_source_map(program) {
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

/// How a tuple's value is used and what it may hold, beyond its halves' references.
#[derive(Clone, Copy, Default)]
struct Values {
    /// An updater reads the previous value through its parameter.
    updater_reads: bool,
    /// The state may hold a value other than a non-bigint primitive: a bigint initial value, or
    /// a write that is not [`primitive`].
    opaque: bool,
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
/// (`??=`, `||=`, `&&=`) may be its target's value: not known. Anything else (a call, a member read, `new`, JSX, `await`, a parameter, an import) is not known.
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

/// Finds the tuples and classifies every reference of their halves, in one walk.
struct Uses<'s, 'o> {
    scoping: &'s Scoping,
    imports: &'s Imports,
    origins: &'s dyn Fn() -> &'o Origins,
    /// Inside an `export` of a variable declaration.
    exported: bool,
    tuples: Vec<SignalTuple>,
    /// Per tuple, by index.
    values: Vec<Values>,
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
    /// Every reference of a half the walk met.
    seen: FxHashSet<ReferenceId>,
}

impl Uses<'_, '_> {
    fn half(&self, identifier: &IdentifierReference<'_>) -> Option<(usize, Half)> {
        self.halves
            .get(&symbol_of(self.scoping, identifier)?)
            .copied()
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

    /// The tuple `declarator` declares, with whether its initial value is a bigint.
    fn tuple(&self, declarator: &VariableDeclarator<'_>) -> Option<(SignalTuple, bool)> {
        let Expression::CallExpression(call) = bare(declarator.init.as_ref()?) else {
            return None;
        };
        let Expression::Identifier(callee) = &call.callee else {
            return None;
        };
        if !self
            .imports
            .is_solid(symbol_of(self.scoping, callee)?, "createSignal")
        {
            return None;
        }
        let BindingPattern::ArrayPattern(pattern) = &declarator.id else {
            return None;
        };
        if pattern.rest.is_some() || pattern.elements.len() > 2 || call.arguments.len() > 1 {
            return None;
        }
        let bigint = match call.arguments.first() {
            None => false,
            Some(argument) => {
                let expression = argument.as_expression()?;
                if !literal(expression) {
                    return None;
                }
                primitive(self.scoping, expression, None, &mut |_| false).is_none()
            }
        };
        let getter = self
            .binding(pattern.elements.first().and_then(Option::as_ref))
            .ok()?;
        let setter = self
            .binding(pattern.elements.get(1).and_then(Option::as_ref))
            .ok()?;
        let tuple = SignalTuple {
            pattern: pattern.span,
            exported: self.exported,
            dev_visible: false,
            getter: getter.map(|binding| Getter {
                binding,
                reads: 0,
                own_reads: 0,
            }),
            setter: setter.map(|binding| Setter {
                binding,
                contained: true,
            }),
        };
        Some((tuple, bigint))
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

    /// Whether `argument` of a call of tuple `index`'s setter keeps the value in (see the module
    /// documentation), recording what it writes in `values`. Own reads found in it are added to
    /// `reads`.
    fn contained_argument(
        &self,
        index: usize,
        argument: &Argument<'_>,
        values: &mut Values,
        reads: &mut Vec<ReferenceId>,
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
                // hold a value whose reads run code. Its getter references stay reads.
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

    fn finish(&mut self) {
        for (tuple, values) in self.tuples.iter_mut().zip(&self.values) {
            if let Some(getter) = &mut tuple.getter {
                for reference in self
                    .scoping
                    .get_resolved_reference_ids(getter.binding.symbol)
                {
                    if self.seen.contains(reference) && self.own_reads.contains(reference) {
                        getter.own_reads += 1;
                    } else {
                        getter.reads += 1;
                    }
                }
            }
            let reads_value =
                values.updater_reads || tuple.getter.as_ref().is_some_and(|g| g.own_reads > 0);
            if let Some(setter) = &mut tuple.setter {
                setter.contained = !(reads_value && values.opaque)
                    && self
                        .scoping
                        .get_resolved_reference_ids(setter.binding.symbol)
                        .iter()
                        .all(|reference| {
                            self.seen.contains(reference)
                                && self.contained_calls.contains(reference)
                        });
            }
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
/// read, returned in the list), through unary operators (not `delete`), binary operators (not
/// `in` or `instanceof`, which throw on a primitive), `?:`, `??`, `&&`, `||` and sequences.
/// `None` when it is not one.
fn primitive(
    scoping: &Scoping,
    expression: &Expression<'_>,
    parameter: Option<SymbolId>,
    own: &mut dyn FnMut(&IdentifierReference<'_>) -> bool,
) -> Option<Vec<ReferenceId>> {
    fn walk(
        scoping: &Scoping,
        expression: &Expression<'_>,
        parameter: Option<SymbolId>,
        own: &mut dyn FnMut(&IdentifierReference<'_>) -> bool,
        found: &mut Vec<ReferenceId>,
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
                match callee.reference_id.get() {
                    Some(reference) => {
                        found.push(reference);
                        true
                    }
                    None => false,
                }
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

impl<'a> Visit<'a> for Uses<'_, '_> {
    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        let was = self.exported;
        self.exported = true;
        walk::walk_export_declaration(self, export);
        self.exported = was;
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.kind == VariableDeclarationKind::Const && !declaration.declare {
            for declarator in &declaration.declarations {
                if let Some((tuple, bigint)) = self.tuple(declarator) {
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
                    self.values.push(Values {
                        updater_reads: false,
                        opaque: bigint,
                    });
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
            && let Some((index, Half::Setter)) = self.half(callee)
            && let Some(reference) = callee.reference_id.get()
        {
            let mut reads = Vec::new();
            let mut values = self.values[index];
            let contained = self.discarded.contains(&(call.span.start, call.span.end))
                && !call.optional
                && call.arguments.iter().all(|argument| {
                    self.contained_argument(index, argument, &mut values, &mut reads)
                });
            self.values[index] = values;
            if contained {
                self.contained_calls.insert(reference);
                if self.untracked() {
                    self.own_reads.extend(reads);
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

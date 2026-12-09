//! Module-closed literals (ruling P, research M9): the bindings whose every read gives a
//! primitive literal this module writes, through bindings nothing outside the module can reach.
//!
//! Question: is a call or a member read one whose value can only be a literal written in this
//! module? [`crate::written`] asks it of each leaf the constants call dynamic, so that a
//! security rule (`solid/no-innerhtml`) calls static what the module provably writes only as
//! literals through a signal, a store or a local function.
//!
//! Answer ([`ModuleClosed::holds`]), for exactly these shapes, each proven by construction:
//!
//! - **A signal's read** `get()`: `const [get, set] = createSignal(literal)` (or `const [get]`),
//!   a proven Solid `createSignal` given a primitive literal (never the function form), no
//!   argument spread, the tuple destructured in place into plain `const`s (no tuple binding, no
//!   rest, no default: [`crate::calls::PrimitiveCall::getter`]), its seed a primitive literal
//!   written as such ([`Calls::holds_literal`]) or a primitive the constants know, and every
//!   use of the setter, wherever it is, a direct call (not `new`, not tagged) given no argument
//!   (`undefined`) or exactly one: a primitive literal, through parentheses and TypeScript's
//!   wrappers (`set("a" as string)`, `satisfies`, `!`, `<T>`), or a primitive the constants
//!   know (M9: `set(c ? A : B)` with `const A = "<b>a</b>"`; [`Values::of`] `Known` or `OneOf`,
//!   no array, nothing resting on a built-in a program may replace: never a function, so never
//!   an updater). An export, a JSX value such as `ref={set}` or `onChange={set}`,
//!   an alias, an argument, `.call`, a spread or an updater (`set(p => p + x)`, even one
//!   returning a literal) leaves the signal open. (`Calls::range` asks the same of bare
//!   literals and accepts an updater returning one; ruling P does neither.) Solid 2.0.4 gives a plain signal
//!   no other writer, and nothing serializes it across hydration: every read returns its seed
//!   or one of those literals.
//! - **A store's member** `store.key`: `const [store] = createStore({ key: literal, … })`, a
//!   proven Solid `createStore` given one object literal and nothing else (no spread), its
//!   setter not bound (the one-element pattern), the literal's every property a plain static
//!   key (an identifier or a string; not computed, not `__proto__`, no getter, setter, method
//!   or spread) holding a primitive literal or a primitive the constants know (M9: `{ html:
//!   A }`, a shorthand `{ html }` of a `const`; a nested object is not followed); every use of
//!   the binding is a member read (never written at any depth, called, passed, aliased,
//!   exported, returned, spread, or
//!   handed to `unwrap`, `snapshot`, `createStore`, `createProjection` or `reconcile`: each of
//!   those is another use kind) written as `store.key` with `key` one of the literal's keys.
//!   The proxy then reads the literal's own data property, which nothing can write: the
//!   setter does not exist, the store rejects a direct write, and the raw object
//!   (`store[$RAW]`, `unwrap(store)`) is never reached.
//! - **A local function's call** `f(…)`: `const f = () => …` / `function () {…}`, or a function
//!   declaration with no write reference and no redeclaration (no `var f`, no overload); not
//!   exported, not `async`, not a generator; its expression body, or every `return` in its own
//!   body (nested functions aside), a primitive literal, nothing (a fall-through or a bare
//!   `return` gives `undefined`), or (M9) an expression the text fact calls constant
//!   ([`crate::written::written_where`]: the constants' values, closed data, operators and
//!   templates of them) whose every other leaf is a call of a closed signal's accessor or a
//!   closed store's `store.key` (a call of another closed function is not followed). Whoever
//!   calls it, with whatever, it returns text this module writes or throws.
//!
//! A primitive literal here: a string, a number, a boolean, `null`, a big integer, a template
//! with no substitution, through parentheses and TypeScript's wrappers. Nothing in an opaque
//! module ([`Calls::opaque`]: `eval`, `with`, a classic script), which may rebind anything.
//! A forwarded prop (a component that only forwards a prop every site of this module passes as
//! such a value) needs the props facts of `solid_check` (`CheckCx::written`).
//!
//! Cost: one walk of the module on first use (each function body's own returns walked once:
//! nested functions are skipped there and walked as their own candidates), one pass over each
//! candidate signal's setter uses and each candidate store's uses; then hash lookups.

use oxc_ast::ast::{
    Argument, ArrayPatternElement, ArrowFunctionBody, ArrowFunctionExpression, BindingPattern,
    Expression, Function, ObjectPropertyKind, Program, PropertyKey, ReturnStatement,
    VariableDeclarationKind, VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_str::CompactStr;
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::calls::{Calls, SolidPrimitive, Tracked, UseKind};
use crate::values::{Const, Values};

/// The module's closed bindings (see the module documentation).
#[derive(Debug, Default)]
pub struct ModuleClosed {
    /// The accessors of the closed signals.
    getters: FxHashSet<SymbolId>,
    /// The closed stores, with the keys of their literal.
    stores: FxHashMap<SymbolId, FxHashSet<CompactStr>>,
    /// The closed local functions.
    functions: FxHashSet<SymbolId>,
}

impl ModuleClosed {
    /// The module's closed bindings: one walk, then one pass over each candidate's uses.
    pub fn find(
        program: &Program<'_>,
        scoping: &Scoping,
        calls: &Calls,
        values: &Values,
        source: &str,
    ) -> Self {
        if calls.opaque() {
            return Self::default();
        }
        // The candidate signals' setters and seeds, judged in the walk.
        let mut setters = FxHashSet::default();
        let mut signals = FxHashSet::default();
        for (node, call) in calls.primitive_calls() {
            solid_kernel::work::tick();
            if call.proven && call.primitive == SolidPrimitive::CreateSignal && !call.spread {
                signals.insert(node);
                setters.extend(call.setter);
            }
        }
        let mut walk = Walk {
            scoping,
            calls,
            values,
            setters,
            signals,
            primitive_writes: FxHashSet::default(),
            primitive_seeds: FxHashSet::default(),
            stores: Vec::new(),
            functions: Vec::new(),
        };
        walk.visit_program(program);
        let Walk {
            primitive_writes,
            primitive_seeds,
            stores,
            functions,
            ..
        } = walk;
        let mut closed = Self::default();

        // Signals: a proven plain `createSignal` given a literal, no spread, every use of the
        // setter a call writing a literal (or nothing).
        for (node, call) in calls.primitive_calls() {
            solid_kernel::work::tick();
            if !call.proven || call.primitive != SolidPrimitive::CreateSignal || call.spread {
                continue;
            }
            let Some(getter) = call.getter else {
                continue;
            };
            if calls.tracked(getter) != Some(Tracked::Accessor) {
                continue;
            }
            // The seed: a literal written as such, or a primitive the constants know (never a
            // function, so the signal is plain, not derived).
            let seeded = (call.value_first && calls.holds_literal(getter))
                || primitive_seeds.contains(&node);
            if !seeded {
                continue;
            }
            let writes_literals = call.setter.is_none_or(|setter| {
                calls.uses(setter).iter().all(|(_, used)| {
                    solid_kernel::work::tick();
                    matches!(used.kind, UseKind::Call { call } if primitive_writes.contains(&call))
                })
            });
            if writes_literals {
                closed.getters.insert(getter);
            }
        }

        // Stores: every use a read of one of the literal's keys, written `store.key`.
        let bytes = source.as_bytes();
        let name = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$';
        for (symbol, keys) in stores {
            solid_kernel::work::tick();
            let uses = calls.uses(symbol);
            let read_only = uses.iter().all(|(_, used)| {
                solid_kernel::work::tick();
                if !matches!(
                    used.kind,
                    UseKind::Member { write: false } | UseKind::MemberEscape
                ) {
                    return false;
                }
                let Some(rest) = bytes
                    .get(used.span.end as usize..)
                    .and_then(|rest| rest.strip_prefix(b"."))
                else {
                    return false;
                };
                let length = rest.iter().take_while(|&&byte| name(byte)).count();
                if length == 0 || rest.get(length).is_some_and(|&byte| byte >= 0x80) {
                    return false;
                }
                std::str::from_utf8(&rest[..length]).is_ok_and(|key| keys.contains(key))
            });
            // Every value reference is one of the call graph's uses: a reference it does not
            // list is no read this answer saw.
            let references = scoping.get_resolved_references(symbol).count();
            if read_only && references == uses.len() {
                closed.stores.insert(symbol, keys);
            }
        }

        // Local functions: a plain binding no code writes or exports, every return's leaf
        // the text fact leaves to us a closed signal's read or a closed store's member.
        for (symbol, deps) in functions {
            solid_kernel::work::tick();
            let deps_closed = deps.iter().all(|dep| match dep {
                Dep::Getter(getter) => closed.getters.contains(getter),
                Dep::Member(store, key) => closed
                    .stores
                    .get(store)
                    .is_some_and(|keys| keys.contains(key)),
            });
            if !deps_closed {
                continue;
            }
            let written = scoping
                .get_resolved_references(symbol)
                .any(|reference| reference.is_write());
            let exported = calls
                .uses(symbol)
                .iter()
                .any(|(_, used)| used.kind == UseKind::Export);
            if !written && !exported && scoping.symbol_redeclarations(symbol).is_empty() {
                closed.functions.insert(symbol);
            }
        }
        closed
    }

    /// Whether `expression` (a leaf the constants call dynamic) can only give a primitive
    /// literal this module writes (see the module documentation): a call of a closed signal's
    /// accessor or of a closed local function, or a closed store's `store.key`. Constant time.
    pub fn holds(&self, scoping: &Scoping, expression: &Expression<'_>) -> bool {
        let symbol = |expression: &Expression<'_>| match strip(expression) {
            Expression::Identifier(identifier) => {
                scoping.get_reference(identifier.reference_id()).symbol_id()
            }
            _ => None,
        };
        match strip(expression) {
            Expression::CallExpression(call) => symbol(&call.callee).is_some_and(|callee| {
                self.getters.contains(&callee) || self.functions.contains(&callee)
            }),
            Expression::StaticMemberExpression(member) if !member.optional => {
                let Expression::Identifier(object) = &member.object else {
                    return false;
                };
                scoping
                    .get_reference(object.reference_id())
                    .symbol_id()
                    .and_then(|store| self.stores.get(&store))
                    .is_some_and(|keys| keys.contains(member.property.name.as_str()))
            }
            _ => false,
        }
    }

    /// Whether the module has no closed binding.
    pub fn is_empty(&self) -> bool {
        self.getters.is_empty() && self.stores.is_empty() && self.functions.is_empty()
    }
}

/// Through parentheses and TypeScript's wrappers, which do not run.
fn strip<'e, 'a>(expression: &'e Expression<'a>) -> &'e Expression<'a> {
    let mut current = expression;
    loop {
        current = match current {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return current,
        };
    }
}

/// Whether the constants know every value `expression` can give, each a primitive (no array:
/// its text is `Array.prototype`'s to write), with no built-in a program may replace.
fn known_primitive(values: &Values, scoping: &Scoping, expression: &Expression<'_>) -> bool {
    values
        .of(scoping, expression)
        .candidates()
        .is_some_and(|candidates| {
            candidates
                .iter()
                .all(|candidate| !matches!(candidate, Const::Array(_)))
        })
        && !values.relies_on_builtins(expression)
}

/// A primitive literal written as such (see the module documentation).
pub(crate) fn literal(expression: &Expression<'_>) -> bool {
    match strip(expression) {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        _ => false,
    }
}

/// The keys of an object literal whose every property is a plain static key holding a
/// primitive this module writes (`primitive`); `None` otherwise.
fn literal_keys(
    expression: &Expression<'_>,
    primitive: impl Fn(&Expression<'_>) -> bool,
) -> Option<FxHashSet<CompactStr>> {
    let Expression::ObjectExpression(object) = strip(expression) else {
        return None;
    };
    let mut keys = FxHashSet::default();
    for property in &object.properties {
        solid_kernel::work::tick();
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return None;
        };
        // A getter, a setter or a method holds a function, no primitive. A shorthand
        // `{ html }` reads the binding `html`: its value is asked as any other.
        if !primitive(&property.value) {
            return None;
        }
        let key = match &property.key {
            PropertyKey::StaticIdentifier(identifier) => identifier.name.as_str(),
            PropertyKey::StaticStringLiteral(string) => string.value.as_str()?,
            // A computed key, a number (whose spelling JavaScript computes), a private name.
            _ => return None,
        };
        if key == "__proto__" {
            return None;
        }
        keys.insert(CompactStr::from(key));
    }
    Some(keys)
}

/// A leaf a closed function's return rests on (M9): a call of what must be a closed signal's
/// accessor, or a member of what must be a closed store.
enum Dep {
    Getter(SymbolId),
    Member(SymbolId, CompactStr),
}

/// Whether every `return` of a function body (its own, nested functions aside) gives text this
/// module writes ([`Returns::judge`]) or nothing, and the leaves that rests on.
struct Returns<'s> {
    scoping: &'s Scoping,
    calls: &'s Calls,
    values: &'s Values,
    literal: bool,
    deps: Vec<Dep>,
}

impl Returns<'_> {
    /// A returned value: a primitive literal, or an expression the text fact calls constant
    /// ([`crate::written::written_where`]: the constants' values, closed data, an operator of
    /// them; M9), each leaf it leaves to us a call of an identifier or a static member of one,
    /// kept as a [`Dep`] the function's closure rests on.
    fn judge(&mut self, expression: &Expression<'_>) -> bool {
        if literal(expression) {
            return true;
        }
        let scoping = self.scoping;
        let deps = &mut self.deps;
        let symbol = |identifier: &oxc_ast::ast::IdentifierReference<'_>| {
            scoping.get_reference(identifier.reference_id()).symbol_id()
        };
        let written = crate::written::written_where(
            self.values,
            self.calls,
            scoping,
            expression,
            &mut |leaf| match strip(leaf) {
                Expression::CallExpression(call) => match strip(&call.callee) {
                    Expression::Identifier(callee) => symbol(callee)
                        .map(|getter| deps.push(Dep::Getter(getter)))
                        .is_some(),
                    _ => false,
                },
                Expression::StaticMemberExpression(member) if !member.optional => {
                    match &member.object {
                        Expression::Identifier(object) => symbol(object)
                            .map(|store| {
                                deps.push(Dep::Member(
                                    store,
                                    CompactStr::from(member.property.name.as_str()),
                                ));
                            })
                            .is_some(),
                        _ => false,
                    }
                }
                _ => false,
            },
        );
        written == crate::written::Written::Constant
    }
}

impl<'a> Visit<'a> for Returns<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        if let Some(argument) = &statement.argument
            && !self.judge(argument)
        {
            self.literal = false;
        }
    }

    // Another function's returns are its own.
    fn visit_function(&mut self, _: &Function<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &oxc_ast::ast::Class<'a>) {}
}

/// Whether a function's every result is text this module writes or `undefined`
/// ([`Returns`]).
fn returns_literals(function: Candidate<'_, '_>, returns: &mut Returns<'_>) -> bool {
    match function {
        Candidate::Arrow(arrow) => {
            if arrow.r#async {
                return false;
            }
            match &arrow.body {
                ArrowFunctionBody::FunctionBody(body) => {
                    for statement in &body.statements {
                        returns.visit_statement(statement);
                    }
                    returns.literal
                }
                body => body.as_expression().is_some_and(|body| returns.judge(body)),
            }
        }
        Candidate::Function(function) => {
            if function.r#async || function.generator {
                return false;
            }
            let Some(body) = &function.body else {
                return false;
            };
            for statement in &body.statements {
                returns.visit_statement(statement);
            }
            returns.literal
        }
    }
}

#[derive(Clone, Copy)]
enum Candidate<'e, 'a> {
    Arrow(&'e ArrowFunctionExpression<'a>),
    Function(&'e Function<'a>),
}

struct Walk<'s> {
    scoping: &'s Scoping,
    calls: &'s Calls,
    values: &'s Values,
    /// The setters of the candidate signals (proven `createSignal`, no spread).
    setters: FxHashSet<SymbolId>,
    /// The candidate signals' `createSignal` calls.
    signals: FxHashSet<NodeId>,
    /// The calls of a candidate setter (not `new`, not tagged) given no argument, or one
    /// primitive this module writes ([`Walk::primitive`]): a primitive write.
    primitive_writes: FxHashSet<NodeId>,
    /// The candidate signals whose first argument is a primitive the constants know.
    primitive_seeds: FxHashSet<NodeId>,
    /// The candidate stores: `const [store] = createStore({ … })`, with the literal's keys.
    stores: Vec<(SymbolId, FxHashSet<CompactStr>)>,
    /// The candidate functions, their every result text this module writes, and the leaves
    /// that rests on; the binding still to check.
    functions: Vec<(SymbolId, Vec<Dep>)>,
}

impl Walk<'_> {
    /// A candidate function: kept when its every result is text this module writes.
    fn candidate(&mut self, symbol: SymbolId, function: Candidate<'_, '_>) {
        let mut returns = Returns {
            scoping: self.scoping,
            calls: self.calls,
            values: self.values,
            literal: true,
            deps: Vec::new(),
        };
        if returns_literals(function, &mut returns) {
            self.functions.push((symbol, returns.deps));
        }
    }
    /// A value every evaluation of which is a primitive this module writes: a literal, or one
    /// the constants know (M9: `const HTML = "<b>a</b>"`, `c ? A : B`, a template of them),
    /// never a function (so never an updater) and never resting on a built-in a program may
    /// replace.
    fn primitive(&self, expression: &Expression<'_>) -> bool {
        literal(expression) || known_primitive(self.values, self.scoping, expression)
    }

    fn declarator(&mut self, kind: VariableDeclarationKind, declarator: &VariableDeclarator<'_>) {
        if kind != VariableDeclarationKind::Const {
            return;
        }
        let Some(init) = &declarator.init else {
            return;
        };
        match &declarator.id {
            BindingPattern::BindingIdentifier(id) => {
                let Some(symbol) = id.symbol_id.get() else {
                    return;
                };
                let candidate = match strip(init) {
                    Expression::ArrowFunctionExpression(arrow) => Candidate::Arrow(arrow),
                    Expression::FunctionExpression(function) => Candidate::Function(function),
                    _ => return,
                };
                self.candidate(symbol, candidate);
            }
            BindingPattern::ArrayPattern(pattern) => {
                let Expression::CallExpression(call) = strip(init) else {
                    return;
                };
                let Some(primitive) = self.calls.primitive(call.node_id()) else {
                    return;
                };
                let [ArrayPatternElement::BindingIdentifier(id)] = pattern.elements.as_slice()
                else {
                    return;
                };
                let Some(symbol) = id.symbol_id.get() else {
                    return;
                };
                // The one-element pattern binds no setter; the tuple is bound in place.
                if !primitive.proven
                    || primitive.primitive != SolidPrimitive::CreateStore
                    || primitive.spread
                    || pattern.rest.is_some()
                    || primitive.setter.is_some()
                    || primitive.getter != Some(symbol)
                    || self.calls.tracked(symbol) != Some(Tracked::Store)
                {
                    return;
                }
                let [argument] = call.arguments.as_slice() else {
                    return;
                };
                let Some(keys) = argument
                    .as_expression()
                    .and_then(|argument| literal_keys(argument, |value| self.primitive(value)))
                else {
                    return;
                };
                self.stores.push((symbol, keys));
            }
            _ => {}
        }
    }
}

impl<'a> Visit<'a> for Walk<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_variable_declaration(&mut self, declaration: &oxc_ast::ast::VariableDeclaration<'a>) {
        for declarator in &declaration.declarations {
            self.declarator(declaration.kind, declarator);
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if function.is_declaration()
            && let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
            && self.scoping.symbol_flags(symbol).is_function()
        {
            self.candidate(symbol, Candidate::Function(function));
        }
        walk::walk_function(self, function, flags);
    }

    fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
        let node = call.node_id();
        if self.signals.contains(&node)
            && let Some(seed) = call.arguments.first().and_then(Argument::as_expression)
            && known_primitive(self.values, self.scoping, seed)
        {
            self.primitive_seeds.insert(node);
        }
        let setter = match strip(&call.callee) {
            Expression::Identifier(callee) => self
                .scoping
                .get_reference(callee.reference_id())
                .symbol_id()
                .is_some_and(|symbol| self.setters.contains(&symbol)),
            _ => false,
        };
        let primitive_write = setter
            && match call.arguments.as_slice() {
                [] => true,
                // A spread is no expression.
                [argument] => argument
                    .as_expression()
                    .is_some_and(|argument| self.primitive(argument)),
                _ => false,
            };
        if primitive_write {
            self.primitive_writes.insert(node);
        }
        walk::walk_call_expression(self, call);
    }
}

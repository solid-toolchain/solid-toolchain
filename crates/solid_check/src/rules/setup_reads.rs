//! Reads a component's setup makes once, before any code of its own can run (#389): what lets
//! `solid/no-destructure` stay silent on a destructuring whose every local is read there.
//!
//! The destructuring reads each prop when it runs (call it T0); `props.key` written at the
//! local's read reads it there (T1). The two give the same value when nothing between T0 and T1
//! can change what the prop's getter returns, and the read runs once, now: not in a function, a
//! JSX expression, an effect or a loop, which may run it later or again. So the walk follows the
//! component's code in evaluation order from just after the destructuring, through a narrow set
//! of steps that run no code but the engine's own ([`Quiet`]: a binding's read, a literal, a
//! function created, a branch's test, a call's callee and arguments evaluated), and stops at the
//! first step that may run any other (a call itself, a member read, a global's read, a
//! conversion, an assignment, JSX, a loop, `await`). A read the walk reaches before it stops ran
//! once, at setup, with nothing between: the local holds what `props.key` would hold there. A
//! read it does not reach keeps the report.
//!
//! Only a read handed to a call counts: the callee, or an argument (inside an object or array
//! literal too: `useHotkeys({ commands: [{ action: onSave }] })`, `createSignal(initial)`,
//! `init()`). Where the value goes then does not matter: it is the value `props.key` returns at
//! that moment either way. A read bound or computed into a local (`const label = name`,
//! `const x = a ? 1 : 2`) is not counted, though it ran as once: `solid/reactivity` reports its
//! property-access twin (`const label = props.name` shown in JSX shows it once), and
//! `solid/no-destructure` stays the report for the destructured form.

use oxc_ast::ast::*;
use oxc_semantic::{ReferenceId, SymbolId};
use rustc_hash::FxHashSet;

use super::static_key;
use crate::{CheckCx, ComponentFn};

/// Where the walk starts: the code that runs right after the destructuring.
pub(crate) enum After<'b, 'a> {
    /// The component's parameter: its whole body (an arrow's expression too).
    Parameter(ComponentFn<'b, 'a>),
    /// A declarator of a top-level declaration of the body: the declarators after it, then the
    /// statements after the declaration.
    Declarator {
        rest: &'b [VariableDeclarator<'a>],
        statements: &'b [Statement<'a>],
    },
}

/// Whether every local `pattern` binds is read at most once, and only where the component's
/// setup runs it once right after the destructuring, with nothing between that can run code
/// ([`After`], the module documentation). Never written. The pattern binds plain locals at
/// static keys (no nested pattern, no rest, which copies a snapshot later code may read as an
/// object); a default, if any, runs no code and reads no local of the pattern. The module is an
/// ES module with no `eval` (`Values::opaque`): no `with` makes a binding's read a getter's. Not
/// a generator or an async function, whose body runs after the parameter binds or in parts.
pub(crate) fn setup_once<'a>(
    cx: &CheckCx<'_, 'a>,
    component: ComponentFn<'_, 'a>,
    pattern: &ObjectPattern<'a>,
    after: After<'_, 'a>,
) -> bool {
    if pattern.rest.is_some() || cx.values().opaque() {
        return false;
    }
    let deferred = match component {
        ComponentFn::Function(function) => function.generator || function.r#async,
        ComponentFn::Arrow(arrow) => arrow.r#async,
    };
    if deferred {
        return false;
    }
    let scoping = &cx.facts.scoping;
    let mut locals = FxHashSet::default();
    let mut defaults = Vec::new();
    for property in &pattern.properties {
        solid_kernel::work::tick();
        if static_key(&property.key).is_none() {
            return false;
        }
        let local = match &property.value {
            BindingPattern::BindingIdentifier(local) => local,
            BindingPattern::AssignmentPattern(assignment) => {
                let BindingPattern::BindingIdentifier(local) = &assignment.left else {
                    return false;
                };
                defaults.push(&assignment.right);
                local
            }
            _ => return false,
        };
        let Some(symbol) = local.symbol_id.get() else {
            return false;
        };
        locals.insert(symbol);
    }
    // A default runs while the pattern binds, between two getters' reads: it must run no code.
    for default in defaults {
        let mut walk = Quiet {
            cx,
            locals: &locals,
            calls: 0,
            seen: false,
            reached: FxHashSet::default(),
        };
        if !walk.expression(default) || walk.seen {
            return false;
        }
    }
    // Every reference of every local: a value read, at most one per local (two reads of
    // `props.key` may return two objects where the local is one).
    let mut wanted: FxHashSet<ReferenceId> = FxHashSet::default();
    for &symbol in &locals {
        let mut reads = 0;
        for &reference in scoping.get_resolved_reference_ids(symbol) {
            solid_kernel::work::tick();
            let flags = scoping.get_reference(reference);
            // A type query (`typeof local` in a type) is erased.
            if !flags.is_value() || flags.flags().is_value_as_type() {
                continue;
            }
            if flags.is_write() {
                return false;
            }
            reads += 1;
            if reads > 1 {
                return false;
            }
            wanted.insert(reference);
        }
    }
    if wanted.is_empty() {
        return true;
    }
    let mut walk = Quiet {
        cx,
        locals: &locals,
        calls: 0,
        seen: false,
        reached: FxHashSet::default(),
    };
    match after {
        After::Parameter(component) => {
            if let ComponentFn::Arrow(arrow) = component
                && let Some(expression) = arrow_expression(arrow)
            {
                walk.expression(expression);
            } else {
                walk.statements(component.statements());
            }
        }
        After::Declarator { rest, statements } => {
            if walk.declarators(rest) {
                walk.statements(statements);
            }
        }
    }
    wanted
        .iter()
        .all(|reference| walk.reached.contains(reference))
}

/// An expression-bodied arrow's expression.
fn arrow_expression<'b, 'a>(arrow: &'b ArrowFunctionExpression<'a>) -> Option<&'b Expression<'a>> {
    arrow.body.as_expression()
}

/// The walk in evaluation order. Each step returns whether the walk goes on: `false` at the
/// first step that may run code other than the engine's (or ends the function), after the
/// reads evaluated before it are recorded.
struct Quiet<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
    locals: &'s FxHashSet<SymbolId>,
    /// The calls whose callee or arguments the walk is in.
    calls: u32,
    /// Whether a local was read at all.
    seen: bool,
    /// The references of the locals read before the walk stopped, as a call's callee or
    /// argument.
    reached: FxHashSet<ReferenceId>,
}

impl<'a> Quiet<'_, '_, 'a> {
    fn statements(&mut self, statements: &[Statement<'a>]) -> bool {
        for statement in statements {
            solid_kernel::work::tick();
            let goes_on = match statement {
                Statement::ExpressionStatement(statement) => self.expression(&statement.expression),
                Statement::VariableDeclaration(declaration) => {
                    !matches!(
                        declaration.kind,
                        VariableDeclarationKind::Using | VariableDeclarationKind::AwaitUsing
                    ) && self.declarators(&declaration.declarations)
                }
                // Hoisted, or erased: they run nothing where they stand.
                Statement::FunctionDeclaration(_)
                | Statement::EmptyStatement(_)
                | Statement::TSTypeAliasDeclaration(_)
                | Statement::TSInterfaceDeclaration(_) => true,
                Statement::ReturnStatement(statement) => {
                    if let Some(argument) = &statement.argument {
                        self.expression(argument);
                    }
                    false
                }
                _ => false,
            };
            if !goes_on {
                return false;
            }
        }
        true
    }

    fn declarators(&mut self, declarators: &[VariableDeclarator<'a>]) -> bool {
        declarators.iter().all(|declarator| {
            // The value first; then a pattern reads members (getters, iterators): only a plain
            // binding goes on.
            declarator
                .init
                .as_ref()
                .is_none_or(|init| self.expression(init))
                && matches!(declarator.id, BindingPattern::BindingIdentifier(_))
        })
    }

    /// A binding's read: a local's recorded. A global's may be a getter of the global object
    /// (`undefined` is not: neither writable nor configurable).
    fn identifier(&mut self, identifier: &IdentifierReference<'a>) -> bool {
        let Some(reference) = identifier.reference_id.get() else {
            return false;
        };
        let Some(symbol) = self.cx.facts.scoping.get_reference(reference).symbol_id() else {
            return identifier.name == "undefined";
        };
        if self.locals.contains(&symbol) {
            self.seen = true;
            if self.calls > 0 {
                self.reached.insert(reference);
            }
        }
        true
    }

    fn arguments(&mut self, arguments: &[Argument<'a>]) -> bool {
        arguments.iter().all(|argument| {
            argument
                .as_expression()
                .is_some_and(|argument| self.expression(argument))
        })
    }

    /// A call or `new`: the callee (a binding's read: a member's may run a getter) and the
    /// arguments are evaluated, then the callee runs code. Always stops, after them.
    fn call(&mut self, callee: &Expression<'a>, arguments: &[Argument<'a>]) -> bool {
        self.calls += 1;
        if let Expression::Identifier(callee) = callee
            && self.identifier(callee)
        {
            self.arguments(arguments);
        }
        self.calls -= 1;
        false
    }

    fn expression(&mut self, expression: &Expression<'a>) -> bool {
        solid_kernel::work::tick();
        match expression {
            Expression::Identifier(identifier) => self.identifier(identifier),
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::ThisExpression(_)
            // A function created runs nothing; a read inside it is not reached.
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_) => true,
            Expression::TemplateLiteral(template) => template.expressions.is_empty(),
            Expression::ParenthesizedExpression(inner) => self.expression(&inner.expression),
            Expression::TSAsExpression(inner) => self.expression(&inner.expression),
            Expression::TSSatisfiesExpression(inner) => self.expression(&inner.expression),
            Expression::TSNonNullExpression(inner) => self.expression(&inner.expression),
            Expression::TSTypeAssertion(inner) => self.expression(&inner.expression),
            Expression::TSInstantiationExpression(inner) => self.expression(&inner.expression),
            Expression::SequenceExpression(sequence) => {
                sequence.expressions.iter().all(|inner| self.expression(inner))
            }
            Expression::ArrayExpression(array) => array.elements.iter().all(|element| {
                match element {
                    ArrayExpressionElement::Elision(_) => true,
                    // Runs the value's iterator.
                    ArrayExpressionElement::SpreadElement(_) => false,
                    element => element
                        .as_expression()
                        .is_some_and(|element| self.expression(element)),
                }
            }),
            Expression::ObjectExpression(object) => {
                object.properties.iter().all(|property| match property {
                    ObjectPropertyKind::ObjectProperty(property) => {
                        // A computed key converts; `__proto__:` sets the prototype.
                        let key = if property.key.is_specific_static_name("__proto__") {
                            None
                        } else if matches!(
                            property.key,
                            PropertyKey::StaticIdentifier(_)
                                | PropertyKey::StringLiteral(_)
                                | PropertyKey::NumericLiteral(_)
                        ) {
                            Some(())
                        } else {
                            None
                        };
                        key.is_some() && self.expression(&property.value)
                    }
                    // A spread runs getters; a method, getter or setter defined runs nothing,
                    // but its key may be computed: refused alike.
                    _ => false,
                })
            }
            // `!` and `void` run no code; `typeof` neither (its operand, a binding or a value
            // already walked).
            Expression::UnaryExpression(unary) => {
                let goes_on = self.expression(&unary.argument);
                goes_on
                    && matches!(
                        unary.operator,
                        UnaryOperator::LogicalNot | UnaryOperator::Void | UnaryOperator::Typeof
                    )
            }
            // The test's truth runs no code; then one branch runs, once: a read in either
            // is reached, and the walk goes on past both only if each does.
            Expression::ConditionalExpression(conditional) => {
                self.expression(&conditional.test) && {
                    let consequent = self.expression(&conditional.consequent);
                    let alternate = self.expression(&conditional.alternate);
                    consequent && alternate
                }
            }
            Expression::LogicalExpression(logical) => {
                self.expression(&logical.left) && self.expression(&logical.right)
            }
            // Both sides evaluated, then compared: only `===` and `!==` convert nothing.
            Expression::BinaryExpression(binary) => {
                let goes_on = self.expression(&binary.left) && self.expression(&binary.right);
                goes_on
                    && matches!(
                        binary.operator,
                        BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
                    )
            }
            Expression::CallExpression(call) if !call.optional => {
                self.call(&call.callee, &call.arguments)
            }
            Expression::NewExpression(new) => self.call(&new.callee, &new.arguments),
            _ => false,
        }
    }
}

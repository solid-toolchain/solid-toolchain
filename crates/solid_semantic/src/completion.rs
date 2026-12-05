//! Normal completion from a function's start (FACTS2: "runs whenever its body runs"): where, in
//! a function body run from its start, evaluation first does something not proven to complete
//! normally.
//!
//! **Question.** Run a function body from its first statement, in one build. Which evaluation
//! is the first one that may throw, never settle, leave the body or run code the module does
//! not show? Everything evaluated before it completes normally on every run of the body, so it
//! is reached whenever the body runs.
//!
//! **Answer.** [`Prefix::first`]: [`First::Global`] when that evaluation is the read of an
//! identifier no binding declares (a lookup on the global object, which throws a
//! `ReferenceError` where the global is missing); [`First::Unproven`] for anything else;
//! [`First::Completes`] when the whole body falls off its end. A rule that claims a read runs
//! whenever its function runs reports only a [`First::Global`]: the read *is* the first
//! unproven evaluation, and everything before it is proven.
//!
//! # The confident core
//!
//! Evaluation order follows ECMA-262. A piece of code completes normally here only when it is
//! one of these, with every part it evaluates proven in turn:
//!
//! - **Statements**: an empty statement; an erased TypeScript declaration (a type alias, an
//!   interface, anything `declare`d); a function declaration (hoisted: nothing runs where it is
//!   written); an expression statement; a block; a `var`, `let` or `const` declaration whose
//!   declarators bind a plain identifier (a pattern reads properties or iterates); an `if`
//!   whose test completes, each branch either proven never to run in the build (the mode
//!   facts, [`crate::modes`]: a test they fold) or run (`Run::Runs`) and completing. A `return`
//!   or `throw` leaves the body, a `switch` and every loop, `try`, labelled or `with` statement
//!   is unproven; their first evaluated part is still followed (a `return`'s argument, a
//!   `switch`'s discriminant and its first case test, an `if`'s test).
//! - **Expressions**: a literal (a template literal's substitutions are each converted to a
//!   string as they are reached: only a primitive literal's conversion is proven); a function
//!   or arrow expression (created, not run); `typeof` of a completing operand (of a name no
//!   binding declares, the global may be an accessor: unproven); `void` and `!` of a completing
//!   operand; `===`
//!   and `!==` of completing operands (no conversion); `&&`, `||`, `??` and `?:`, whose
//!   conditional part is either never run in the build or runs and completes, as an `if`'s
//!   branch; a sequence; an array literal without spread; an object literal without spread
//!   whose computed keys are primitive literals (methods, getters and setters are only
//!   defined); `await` of a primitive literal (it resumes); a parenthesized or TypeScript
//!   wrapper (`as`, `satisfies`, `!`, `<T>`, instantiation), which does not run.
//! - **Identifiers**: a read of a binding initialized wherever the body runs: a `var`, a
//!   parameter, a catch binding, a function (declared or a function expression's own name):
//!   none throws on a read; a `let` or `const` whose plain declarator this walk ran earlier in
//!   the body; a binding the caller vouches for ([`Prefix::ready`]: an import of a module that
//!   cannot be in a cycle with this one); `undefined`, `NaN` and `Infinity` with no binding
//!   (non-writable globals). An ambient binding (`declare`) has no runtime value: unproven.
//!
//! Everything else is unproven: a call (its callee may throw, or never return), `new`, a tagged
//! template, any member read (a getter, a `null` object), an assignment, an update, `delete`,
//! any other operator (a conversion runs `valueOf` or `toString`), `await` of anything but a
//! primitive literal (a thenable may never settle, a rejection throws), `yield`, `this`,
//! `super`, `import()`, `import.meta`, `new.target`, a class (its keys, `extends` and static
//! blocks run), JSX (the renderer decides when it runs). Within an unproven expression, the
//! parts evaluated before the unproven step are still followed in order (a member read's
//! object, a call's callee and arguments, an assignment's target object and its value), so
//! the first unproven evaluation is found wherever it sits: `document.title` stops at
//! `document`, `f(document)` at `document` when `f` is a proven binding.
//!
//! # Cost
//!
//! One walk from the body's start, in evaluation order, that stops at the first unproven
//! evaluation: each node visited at most once, one hash-set lookup per identifier. It descends
//! only along evaluated expressions and statements, never past [`crate::modes::MAX_DEPTH`]
//! levels (deeper is unproven), so it does not recurse without bound.

use oxc_ast::ast::*;
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::{
    operator::{BinaryOperator, LogicalOperator, UnaryOperator},
    symbol::{SymbolFlags, SymbolId},
};
use rustc_hash::FxHashSet;

use crate::modes::{MAX_DEPTH, Run};

/// The first evaluation of a function body not proven to complete normally (module
/// documentation).
#[derive(Clone, Copy, Debug)]
pub enum First<'a> {
    /// The read of an identifier no binding declares: a lookup on the global object.
    Global(&'a IdentifierReference<'a>),
    /// Anything else: a call, a member read, a jump out of the body, a branch the build does
    /// not decide, ...
    Unproven,
    /// The body falls off its end: everything in it completes normally.
    Completes,
}

/// Where in a function body evaluation first leaves the proven core, in one build.
pub struct Prefix<'s> {
    pub scoping: &'s Scoping,
    /// The mode facts in the build ([`crate::modes::Reach`]), asked for the node at a span
    /// when a branch needs them: one never run is skipped, one that runs is followed, any
    /// other is unproven.
    pub reach: &'s dyn Fn(oxc_span::Span) -> Run,
    /// The bindings the caller proves initialized wherever the body runs (an import of a module
    /// that cannot be in a cycle with this one).
    pub ready: &'s dyn Fn(SymbolId) -> bool,
}

/// A step that may stop the walk: `Err` holds the first unproven evaluation.
type Step<'a> = Result<(), Stop<'a>>;

#[derive(Clone, Copy)]
enum Stop<'a> {
    Global(&'a IdentifierReference<'a>),
    Unproven,
}

impl<'s> Prefix<'s> {
    /// The first evaluation of `body`, run from its start, not proven to complete normally.
    pub fn first<'a>(&self, body: &'a FunctionBody<'a>) -> First<'a> {
        let mut walk = Walk {
            prefix: self,
            initialized: FxHashSet::default(),
            depth: 0,
        };
        match walk.statements(&body.statements) {
            Ok(()) => First::Completes,
            Err(Stop::Global(identifier)) => First::Global(identifier),
            Err(Stop::Unproven) => First::Unproven,
        }
    }
}

struct Walk<'p, 's> {
    prefix: &'p Prefix<'s>,
    /// The `let` and `const` bindings whose declarators ran.
    initialized: FxHashSet<SymbolId>,
    depth: usize,
}

impl Walk<'_, '_> {
    /// Runs `step` one level deeper, unproven past the depth bound.
    fn nested<'a>(&mut self, step: impl FnOnce(&mut Self) -> Step<'a>) -> Step<'a> {
        solid_kernel::work::tick();
        if self.depth >= MAX_DEPTH {
            return Err(Stop::Unproven);
        }
        self.depth += 1;
        let result = step(self);
        self.depth -= 1;
        result
    }

    fn statements<'a>(&mut self, statements: &'a [Statement<'a>]) -> Step<'a> {
        for statement in statements {
            self.statement(statement)?;
        }
        Ok(())
    }

    /// A part run only on some condition: skipped where the build never runs it, followed
    /// where it always does, unproven otherwise.
    fn branch<'a>(
        &mut self,
        span: oxc_span::Span,
        step: impl FnOnce(&mut Self) -> Step<'a>,
    ) -> Step<'a> {
        match (self.prefix.reach)(span) {
            Run::Never => Ok(()),
            Run::Runs => step(self),
            Run::Unknown(_) => Err(Stop::Unproven),
        }
    }

    fn statement<'a>(&mut self, statement: &'a Statement<'a>) -> Step<'a> {
        self.nested(|walk| match statement {
            Statement::EmptyStatement(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::TSInterfaceDeclaration(_) => Ok(()),
            // Hoisted: nothing runs where it is written.
            Statement::FunctionDeclaration(_) => Ok(()),
            Statement::ClassDeclaration(class) if class.declare => Ok(()),
            Statement::TSEnumDeclaration(declaration) if declaration.declare => Ok(()),
            Statement::ExpressionStatement(statement) => walk.expression(&statement.expression),
            Statement::BlockStatement(block) => walk.statements(&block.body),
            Statement::VariableDeclaration(declaration) => walk.declaration(declaration),
            Statement::IfStatement(statement) => {
                walk.expression(&statement.test)?;
                walk.branch(statement.consequent.span(), |walk| {
                    walk.statement(&statement.consequent)
                })?;
                if let Some(alternate) = &statement.alternate {
                    walk.branch(alternate.span(), |walk| walk.statement(alternate))?;
                }
                Ok(())
            }
            Statement::ReturnStatement(statement) => {
                if let Some(argument) = &statement.argument {
                    walk.expression(argument)?;
                }
                Err(Stop::Unproven)
            }
            Statement::ThrowStatement(statement) => {
                walk.expression(&statement.argument)?;
                Err(Stop::Unproven)
            }
            // The discriminant, then the case tests in order until one matches: the first test
            // always runs.
            Statement::SwitchStatement(statement) => {
                walk.expression(&statement.discriminant)?;
                if let Some(test) = statement.cases.iter().find_map(|case| case.test.as_ref()) {
                    walk.expression(test)?;
                }
                Err(Stop::Unproven)
            }
            _ => Err(Stop::Unproven),
        })
    }

    fn declaration<'a>(&mut self, declaration: &'a VariableDeclaration<'a>) -> Step<'a> {
        if declaration.declare {
            return Ok(());
        }
        if !matches!(
            declaration.kind,
            VariableDeclarationKind::Var
                | VariableDeclarationKind::Let
                | VariableDeclarationKind::Const
        ) {
            return Err(Stop::Unproven);
        }
        for declarator in &declaration.declarations {
            if let Some(init) = &declarator.init {
                self.expression(init)?;
            }
            // A pattern reads properties or iterates.
            let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                return Err(Stop::Unproven);
            };
            if let Some(symbol) = binding.symbol_id.get() {
                self.initialized.insert(symbol);
            }
        }
        Ok(())
    }

    /// Whether reading `identifier` completes normally, or the global lookup it is.
    fn identifier<'a>(&self, identifier: &'a IdentifierReference<'a>) -> Step<'a> {
        let scoping = self.prefix.scoping;
        let Some(reference) = identifier.reference_id.get() else {
            return Err(Stop::Unproven);
        };
        let Some(symbol) = scoping.get_reference(reference).symbol_id() else {
            return match identifier.name.as_str() {
                "undefined" | "NaN" | "Infinity" => Ok(()),
                _ => Err(Stop::Global(identifier)),
            };
        };
        let flags = scoping.symbol_flags(symbol);
        if flags.contains(SymbolFlags::Ambient) {
            return Err(Stop::Unproven);
        }
        if self.initialized.contains(&symbol)
            || (self.prefix.ready)(symbol)
            || (flags.intersects(
                SymbolFlags::FunctionScopedVariable
                    | SymbolFlags::Function
                    | SymbolFlags::FunctionExpression
                    | SymbolFlags::CatchVariable,
            ) && !flags.intersects(
                SymbolFlags::BlockScopedVariable
                    | SymbolFlags::Class
                    | SymbolFlags::Import
                    | SymbolFlags::Enum,
            ))
        {
            Ok(())
        } else {
            Err(Stop::Unproven)
        }
    }

    fn expression<'a>(&mut self, expression: &'a Expression<'a>) -> Step<'a> {
        self.nested(|walk| walk.expression_here(expression))
    }

    fn expression_here<'a>(&mut self, expression: &'a Expression<'a>) -> Step<'a> {
        match expression {
            Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::FunctionExpression(_)
            | Expression::ArrowFunctionExpression(_) => Ok(()),
            Expression::TemplateLiteral(template) => {
                for substitution in &template.expressions {
                    self.expression(substitution)?;
                    // Converted to a string as it is reached.
                    if !primitive(substitution) {
                        return Err(Stop::Unproven);
                    }
                }
                Ok(())
            }
            Expression::Identifier(identifier) => self.identifier(identifier),
            Expression::ParenthesizedExpression(inner) => self.expression(&inner.expression),
            Expression::TSAsExpression(inner) => self.expression(&inner.expression),
            Expression::TSSatisfiesExpression(inner) => self.expression(&inner.expression),
            Expression::TSNonNullExpression(inner) => self.expression(&inner.expression),
            Expression::TSTypeAssertion(inner) => self.expression(&inner.expression),
            Expression::TSInstantiationExpression(inner) => self.expression(&inner.expression),
            Expression::SequenceExpression(sequence) => {
                for expression in &sequence.expressions {
                    self.expression(expression)?;
                }
                Ok(())
            }
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    match element {
                        ArrayExpressionElement::SpreadElement(_) => return Err(Stop::Unproven),
                        ArrayExpressionElement::Elision(_) => {}
                        element => self.expression(element.to_expression())?,
                    }
                }
                Ok(())
            }
            Expression::ObjectExpression(object) => {
                for property in &object.properties {
                    match property {
                        ObjectPropertyKind::SpreadProperty(_) => return Err(Stop::Unproven),
                        ObjectPropertyKind::ObjectProperty(property) => {
                            self.key(&property.key)?;
                            self.expression(&property.value)?;
                        }
                        ObjectPropertyKind::MethodProperty(method) => self.key(&method.key)?,
                    }
                }
                Ok(())
            }
            Expression::UnaryExpression(unary) => match unary.operator {
                // `typeof` of a binding or a value: the read, then no conversion. Of a name no
                // binding declares it throws nothing where the global is missing, but where it
                // exists it may be an accessor the global object runs: unproven.
                UnaryOperator::Typeof => match unary.argument.get_inner_expression() {
                    Expression::Identifier(identifier) => match self.identifier(identifier) {
                        Err(Stop::Global(_)) => Err(Stop::Unproven),
                        step => step,
                    },
                    argument => self.expression(argument),
                },
                UnaryOperator::Void | UnaryOperator::LogicalNot => self.expression(&unary.argument),
                // The operand is evaluated, then converted (`valueOf`) or deleted.
                UnaryOperator::Delete => {
                    if let Some(member) =
                        unary.argument.get_inner_expression().as_member_expression()
                    {
                        self.expression(member.object())?;
                    }
                    Err(Stop::Unproven)
                }
                _ => {
                    self.expression(&unary.argument)?;
                    Err(Stop::Unproven)
                }
            },
            Expression::BinaryExpression(binary) => {
                self.expression(&binary.left)?;
                self.expression(&binary.right)?;
                match binary.operator {
                    BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => Ok(()),
                    _ => Err(Stop::Unproven),
                }
            }
            Expression::LogicalExpression(logical) => {
                self.expression(&logical.left)?;
                debug_assert!(matches!(
                    logical.operator,
                    LogicalOperator::And | LogicalOperator::Or | LogicalOperator::Coalesce
                ));
                self.branch(logical.right.span(), |walk| walk.expression(&logical.right))
            }
            Expression::ConditionalExpression(conditional) => {
                self.expression(&conditional.test)?;
                self.branch(conditional.consequent.span(), |walk| {
                    walk.expression(&conditional.consequent)
                })?;
                self.branch(conditional.alternate.span(), |walk| {
                    walk.expression(&conditional.alternate)
                })
            }
            Expression::AwaitExpression(expression) => {
                self.expression(&expression.argument)?;
                if primitive(&expression.argument) {
                    Ok(())
                } else {
                    Err(Stop::Unproven)
                }
            }
            // The object, then (computed) the key; the read itself may run a getter or throw.
            Expression::StaticMemberExpression(member) => {
                self.expression(&member.object)?;
                Err(Stop::Unproven)
            }
            Expression::ComputedMemberExpression(member) => {
                self.expression(&member.object)?;
                if !member.optional {
                    self.expression(&member.expression)?;
                }
                Err(Stop::Unproven)
            }
            Expression::PrivateFieldExpression(member) => {
                self.expression(&member.object)?;
                Err(Stop::Unproven)
            }
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::CallExpression(call) => {
                    self.call(&call.callee, &call.arguments, call.optional)
                }
                ChainElement::TSNonNullExpression(inner) => self.expression(&inner.expression),
                element => match element.as_member_expression() {
                    Some(MemberExpression::ComputedMemberExpression(member)) => {
                        self.expression(&member.object)?;
                        if !member.optional {
                            self.expression(&member.expression)?;
                        }
                        Err(Stop::Unproven)
                    }
                    Some(member) => {
                        self.expression(member.object())?;
                        Err(Stop::Unproven)
                    }
                    None => Err(Stop::Unproven),
                },
            },
            Expression::CallExpression(call) => {
                self.call(&call.callee, &call.arguments, call.optional)
            }
            Expression::NewExpression(call) => self.call(&call.callee, &call.arguments, false),
            Expression::TaggedTemplateExpression(tagged) => {
                self.expression(&tagged.tag)?;
                for substitution in &tagged.quasi.expressions {
                    self.expression(substitution)?;
                }
                Err(Stop::Unproven)
            }
            Expression::AssignmentExpression(assignment) => {
                // A member target's object (and computed key) first, then the value; a plain
                // identifier is resolved without a lookup; a pattern is destructured after the
                // value. A compound or logical assignment reads the target before the value.
                let assign = assignment.operator.is_assign();
                match &assignment.left {
                    AssignmentTarget::AssignmentTargetIdentifier(_)
                    | AssignmentTarget::ArrayAssignmentTarget(_)
                    | AssignmentTarget::ObjectAssignmentTarget(_) => {
                        if assign {
                            self.expression(&assignment.right)?;
                        }
                    }
                    target => {
                        if let Some(member) = target.as_member_expression() {
                            self.expression(member.object())?;
                            if let MemberExpression::ComputedMemberExpression(member) = member {
                                self.expression(&member.expression)?;
                            }
                            if assign {
                                self.expression(&assignment.right)?;
                            }
                        }
                    }
                }
                Err(Stop::Unproven)
            }
            Expression::UpdateExpression(update) => {
                if let Some(member) = update.argument.as_member_expression() {
                    self.expression(member.object())?;
                }
                Err(Stop::Unproven)
            }
            _ => Err(Stop::Unproven),
        }
    }

    /// A call's or `new`'s callee, then its arguments in order; the call itself is unproven.
    /// An optional call's arguments run only when the callee is not nullish.
    fn call<'a>(
        &mut self,
        callee: &'a Expression<'a>,
        arguments: &'a [Argument<'a>],
        optional: bool,
    ) -> Step<'a> {
        self.expression(callee)?;
        if !optional {
            for argument in arguments {
                match argument {
                    Argument::SpreadElement(_) => return Err(Stop::Unproven),
                    argument => self.expression(argument.to_expression())?,
                }
            }
        }
        Err(Stop::Unproven)
    }

    /// An object literal's key: a computed one is evaluated, then converted to a key, which
    /// runs no code only for a primitive literal.
    fn key<'a>(&mut self, key: &'a PropertyKey<'a>) -> Step<'a> {
        match key.as_expression() {
            Some(expression) => {
                self.expression(expression)?;
                if primitive(expression) {
                    Ok(())
                } else {
                    Err(Stop::Unproven)
                }
            }
            None => Ok(()),
        }
    }
}

/// A primitive literal (through parentheses): converting it runs no code, awaiting it resumes.
fn primitive(expression: &Expression<'_>) -> bool {
    matches!(
        expression.without_parentheses(),
        Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_)
    )
}

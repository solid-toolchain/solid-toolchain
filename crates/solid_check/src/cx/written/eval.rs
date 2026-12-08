//! The declaration check for the global-read exception (#316), and its stricter form for a
//! literal written in place (`jsx-no-script-url`, [`eval_only_inert`]): no string writes a
//! name either.

use oxc_allocator::Allocator;
use oxc_ast::{
    AstKind,
    ast::{
        Argument, ArrayExpressionElement, ArrowFunctionBody, AssignmentTarget, BindingPattern,
        CallExpression, Expression, ObjectPropertyKind, Program, PropertyKey,
        SimpleAssignmentTarget, Statement,
    },
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::SourceType;
use oxc_syntax::operator::{AssignmentOperator, BinaryOperator, UnaryOperator};
use rustc_hash::FxHashSet;

/// The caller has checked the module's depth. Every use of `eval` must be a call with a
/// literal first argument that cannot declare a binding in the calling scope, and no literal's
/// code assigns or updates a name
/// either (simple, in a pattern, a `for (x in …)` head; at any depth): it touches no binding
/// of the module, in strict code or sloppy, nor one a bundler lowered from `const` to `var`
/// (esbuild's bundler does, where `eval("App = …")` then rebinds an export). Nor can it
/// certainly throw where the same code written in place would be proven to (a `throw`, a read
/// of `null`'s property, a call of a local function that always throws, a strict-mode early
/// error, `eval("break")`): its code is only what [`inert`] admits, names none of the module's
/// bindings (`names`), and parses as strict code too.
pub(super) fn eval_only_inert(program: &Program<'_>, names: &FxHashSet<&str>) -> bool {
    evals_pass(program, Some(names))
}

fn evals_pass(program: &Program<'_>, names: Option<&FxHashSet<&str>>) -> bool {
    let writes = names.is_some();
    let mut check = Check {
        in_eval: false,
        writes,
        scripts: Vec::new(),
        opaque: false,
    };
    check.visit_program(program);
    // Parse after the module walk returns so the parser has its own stack budget.
    !check.opaque
        && !check.scripts.is_empty()
        && check
            .scripts
            .into_iter()
            .all(|script| script_without_declarations(script, names))
}

struct Check<'a> {
    in_eval: bool,
    /// In a literal's code, an assignment to a name makes it opaque too.
    writes: bool,
    scripts: Vec<&'a str>,
    opaque: bool,
}

impl<'a> Visit<'a> for Check<'a> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        solid_kernel::work::tick();
        self.opaque |= match kind {
            AstKind::IdentifierReference(name) => evaluator(name.name.as_str()),
            AstKind::IdentifierName(name) => evaluator(name.name.as_str()),
            AstKind::ComputedMemberExpression(member) => member
                .static_property_name()
                .and_then(|name| name.as_str())
                .is_some_and(evaluator),
            AstKind::WithStatement(_) => true,
            AstKind::VariableDeclaration(decl) => self.in_eval && decl.kind.is_var(),
            AstKind::Function(decl) => self.in_eval && decl.is_declaration(),
            AstKind::Class(decl) => self.in_eval && decl.is_declaration(),
            // `({ x } = o)`; a simple target is judged below.
            AstKind::AssignmentTargetPropertyIdentifier(_) => self.in_eval && self.writes,
            _ => false,
        };
    }

    /// A name assigned or updated (`x = …`, `x++`, `[x] = …`, `for (x in …)`).
    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if self.in_eval
            && self.writes
            && matches!(
                target,
                SimpleAssignmentTarget::AssignmentTargetIdentifier(_)
            )
        {
            self.opaque = true;
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if self.opaque {
            return;
        }
        if !self.in_eval {
            let callee = call.callee.get_inner_expression();
            // A comma followed by `eval` is an indirect call. Walk the other operands
            // as usual: they can contain evals of their own.
            let (callee, before) = match callee {
                Expression::SequenceExpression(sequence) => sequence
                    .expressions
                    .split_last()
                    .map_or((callee, &[][..]), |(last, before)| {
                        (last.get_inner_expression(), before)
                    }),
                _ => (callee, &[][..]),
            };
            if callee.is_specific_id("eval") {
                let source = call
                    .arguments
                    .first()
                    .and_then(|argument| argument.as_expression())
                    .and_then(literal_source);
                match source {
                    Some(source) => self.scripts.push(source),
                    None => self.opaque = true,
                }
                for expression in before {
                    self.visit_expression(expression);
                }
                self.visit_arguments(&call.arguments);
                return;
            }
        }
        walk::walk_call_expression(self, call);
    }
}

fn evaluator(name: &str) -> bool {
    matches!(name, "eval" | "Function")
}

fn literal_source<'a>(expression: &Expression<'a>) -> Option<&'a str> {
    match expression.get_inner_expression() {
        Expression::StringLiteral(literal) => literal.value.as_str(),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
            template.quasis.first()?.value.cooked?.as_str()
        }
        _ => None,
    }
}

/// Bound the parser's stack before it sees a script hidden in a shallow string node.
const MAX_EVAL_SOURCE_BYTES: usize = 256;

fn script_without_declarations(source: &str, names: Option<&FxHashSet<&str>>) -> bool {
    let writes = names.is_some();
    if source.len() > MAX_EVAL_SOURCE_BYTES {
        return false;
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::script()).parse();
    if !parsed.diagnostics.is_empty() || !crate::depth::plannable(&parsed.program) {
        return false;
    }
    // Even a sloppy block function or a var in a loop head can declare a binding. The
    // walk conservatively checks nested functions too and leaves further evaluation opaque.
    let mut check = Check {
        in_eval: true,
        writes,
        scripts: Vec::new(),
        opaque: false,
    };
    check.visit_program(&parsed.program);
    if check.opaque {
        return false;
    }
    let Some(names) = names else {
        return true;
    };
    if !inert(&parsed.program, names) {
        return false;
    }
    // A module's code is strict, and so is a direct eval's there: a string that only sloppy
    // code accepts (`010`, `"\08"`, `yield`) throws. Parsed as a module, the parser's strict
    // goal (stricter still: `await`, an HTML-like comment; never more permissive for what
    // `inert` admits).
    // The parser leaves strict mode's early errors to the semantic checker.
    let allocator = Allocator::default();
    let strict = Parser::new(&allocator, source, SourceType::mjs()).parse();
    strict.diagnostics.is_empty()
        && oxc_semantic::SemanticBuilder::new()
            .with_check_syntax_error(true)
            .build(&strict.program)
            .diagnostics
            .is_empty()
}

/// Whether a literal's code is only expressions that cannot certainly throw where the same code
/// written in place could be proven to: literals (no regular expression, whose pattern the
/// parser may not check), templates of them, reads of names the module binds nowhere (globals),
/// a property of such a name or of what such code yields (never of a literal, of `this` or of
/// `undefined`), a call of such a property or name, a plain `=` to such a property, `!`, `void`,
/// `typeof`, `===`, `!==`, `&&`, `||`, `??`, `?:`, commas, arrays and objects of such code
/// (no spread, no method), and arrows whose parameters are plain names the module binds nowhere
/// and whose body is such code. Statements: expressions and empty ones. Anything else (a `throw`,
/// `new`, a declaration, a block, a label, `break`) is not inert.
fn inert(program: &Program<'_>, names: &FxHashSet<&str>) -> bool {
    program
        .body
        .iter()
        .all(|statement| inert_statement(statement, names))
}

fn inert_statement(statement: &Statement<'_>, names: &FxHashSet<&str>) -> bool {
    match statement {
        Statement::ExpressionStatement(statement) => inert_expression(&statement.expression, names),
        Statement::EmptyStatement(_) => true,
        _ => false,
    }
}

/// A name the module binds nowhere, nor `arguments`, `undefined` (`eval` and `Function` make
/// the module opaque before).
fn global_name(name: &str, names: &FxHashSet<&str>) -> bool {
    !names.contains(name) && !matches!(name, "arguments" | "undefined")
}

/// What may hold a property: a global name, or a read, a call or a property of one.
fn inert_object(expression: &Expression<'_>, names: &FxHashSet<&str>) -> bool {
    match expression {
        Expression::Identifier(name) => global_name(name.name.as_str(), names),
        Expression::StaticMemberExpression(_)
        | Expression::ComputedMemberExpression(_)
        | Expression::CallExpression(_) => inert_expression(expression, names),
        Expression::ParenthesizedExpression(inner) => inert_object(&inner.expression, names),
        _ => false,
    }
}

fn inert_expression(expression: &Expression<'_>, names: &FxHashSet<&str>) -> bool {
    solid_kernel::work::tick();
    let all = |expressions: &[Expression<'_>]| {
        expressions
            .iter()
            .all(|expression| inert_expression(expression, names))
    };
    match expression {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_) => true,
        Expression::TemplateLiteral(template) => all(&template.expressions),
        Expression::Identifier(name) => global_name(name.name.as_str(), names),
        Expression::StaticMemberExpression(member) => inert_object(&member.object, names),
        Expression::ComputedMemberExpression(member) => {
            inert_object(&member.object, names) && inert_expression(&member.expression, names)
        }
        Expression::CallExpression(call) => {
            inert_object(&call.callee, names)
                && call.arguments.iter().all(|argument| match argument {
                    Argument::SpreadElement(_) => false,
                    other => other
                        .as_expression()
                        .is_some_and(|expression| inert_expression(expression, names)),
                })
        }
        Expression::AssignmentExpression(assignment) => {
            assignment.operator == AssignmentOperator::Assign
                && match &assignment.left {
                    AssignmentTarget::StaticMemberExpression(member) => {
                        inert_object(&member.object, names)
                    }
                    AssignmentTarget::ComputedMemberExpression(member) => {
                        inert_object(&member.object, names)
                            && inert_expression(&member.expression, names)
                    }
                    _ => false,
                }
                && inert_expression(&assignment.right, names)
        }
        Expression::UnaryExpression(unary) => {
            matches!(
                unary.operator,
                UnaryOperator::LogicalNot | UnaryOperator::Void | UnaryOperator::Typeof
            ) && inert_expression(&unary.argument, names)
        }
        Expression::BinaryExpression(binary) => {
            matches!(
                binary.operator,
                BinaryOperator::StrictEquality | BinaryOperator::StrictInequality
            ) && inert_expression(&binary.left, names)
                && inert_expression(&binary.right, names)
        }
        Expression::LogicalExpression(logical) => {
            inert_expression(&logical.left, names) && inert_expression(&logical.right, names)
        }
        Expression::ConditionalExpression(conditional) => {
            inert_expression(&conditional.test, names)
                && inert_expression(&conditional.consequent, names)
                && inert_expression(&conditional.alternate, names)
        }
        Expression::SequenceExpression(sequence) => all(&sequence.expressions),
        Expression::ParenthesizedExpression(inner) => inert_expression(&inner.expression, names),
        Expression::ArrayExpression(array) => array.elements.iter().all(|element| match element {
            ArrayExpressionElement::SpreadElement(_) => false,
            ArrayExpressionElement::Elision(_) => true,
            other => other
                .as_expression()
                .is_some_and(|expression| inert_expression(expression, names)),
        }),
        Expression::ObjectExpression(object) => {
            object.properties.iter().all(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    let key = match &property.key {
                        PropertyKey::StaticIdentifier(_)
                        | PropertyKey::StaticStringLiteral(_)
                        | PropertyKey::StaticNumericLiteral(_) => true,
                        PropertyKey::StaticBigIntLiteral(_) | PropertyKey::PrivateIdentifier(_) => {
                            false
                        }
                        other => other
                            .as_expression()
                            .is_some_and(|expression| inert_expression(expression, names)),
                    };
                    key && inert_expression(&property.value, names)
                }
                _ => false,
            })
        }
        Expression::ArrowFunctionExpression(arrow) => {
            !arrow.r#async
                && arrow.params.rest.is_none()
                && arrow.params.items.iter().all(|parameter| {
                    parameter.initializer.is_none()
                        && matches!(&parameter.pattern, BindingPattern::BindingIdentifier(id)
                            if global_name(id.name.as_str(), names))
                })
                && match &arrow.body {
                    ArrowFunctionBody::FunctionBody(body) => body
                        .statements
                        .iter()
                        .all(|statement| inert_statement(statement, names)),
                    other => other
                        .as_expression()
                        .is_some_and(|expression| inert_expression(expression, names)),
                }
        }
        _ => false,
    }
}

//! Closure captures of function-level server functions.
//!
//! An extracted function runs somewhere else than where it was written: hoisted to module top
//! level on the server, replaced by a network proxy on the client. A variable captured from a
//! scope between the module and the function would read garbage there, so it is an error. A
//! server function may reference its own parameters and locals, module top-level bindings, and
//! globals.
//!
//! `this` and `arguments` (and `new.target` and `super`) are the same problem without a
//! declaration: a marked arrow takes them
//! from where it was written, which extraction leaves behind. A marked `function` binds its own,
//! as does any `function` or class nested inside the server function. An arrow outside every
//! function and class takes the module's, which extraction keeps: its `this` is no capture,
//! and its `arguments` is undefined in place as where it runs.
//!
//! A reference that provably never runs is no capture: one in an operand, branch or loop body a
//! literal test rules out (`false && x`, `if (0) x`, `while (false) x`; a regexp, array or
//! object literal is truthy, a template its cooked value), or after a `return`, `throw`,
//! `break` or `continue` in the same statement list, or an `if` whose literal test takes such
//! a branch (`if (true) return;`), or in the body of a nested function declaration nothing
//! references. The proof is syntactic and conservative: anything
//! else, an identifier test included (it may be shadowed), counts as reachable.
//!
//! A direct `eval` reads every scope around it: in a server function nested in a function,
//! class or block it is a capture, as nothing tells what the code it runs names.
//!
//! A private name (`#x`) belongs to the class body that declares it: one declared by a class
//! around the server function is a syntax error where the function is extracted to.
//!
//! A directive on a method, getter or setter is reported too: the transform never extracts
//! those, so the directive would silently do nothing. Eligibility otherwise mirrors the
//! transform, and directives nested inside a server function are ignored as it ignores them.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::Span;
use oxc_syntax::{
    scope::{ScopeFlags, ScopeId},
    symbol::SymbolId,
};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::Cell;

pub enum CaptureError {
    /// A named binding from an enclosing scope between the module and the function.
    Binding {
        name: String,
        reference: Span,
        declaration: Span,
        declared_in_function: bool,
    },
    /// `this` or `arguments`, taken from an enclosing function by a marked arrow, or
    /// `arguments` read by a marked arrow outside every function (`at_module_level`).
    Implicit {
        name: Implicit,
        span: Span,
        at_module_level: bool,
    },
    /// A private name (`obj.#x`, `#x in obj`) declared by a class around the server function:
    /// outside that class body, where the function is extracted to, it is a syntax error.
    PrivateName { name: String, span: Span },
    /// The directive sits on a method, getter or setter.
    Method { name: String, span: Span },
    /// A direct `eval` call in a server function nested in a function, class or block: the
    /// code it runs reads the scopes around it, which extraction leaves behind.
    DirectEval { span: Span },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Implicit {
    This,
    Arguments,
    /// `new.target`: a syntax error outside a function, so the extracted module fails to load.
    NewTarget,
    /// `super.x` or `super[x]`: a syntax error outside a method, likewise.
    Super,
}

/// The first invalid capture in `program`.
pub(crate) fn validate(
    program: &Program<'_>,
    scoping: &Scoping,
    directive: &str,
) -> Option<CaptureError> {
    validator(program, scoping, directive, false)
        .errors
        .into_iter()
        .next()
}

// no-invalid-server-capture: begin
/// Every invalid capture in `program`, in the order the walk meets them: the first is
/// [`validate`]'s (the walk is the same; it only goes on past an error).
pub(crate) fn validate_all(
    program: &Program<'_>,
    scoping: &Scoping,
    directive: &str,
) -> Vec<CaptureError> {
    validator(program, scoping, directive, true).errors
}
// no-invalid-server-capture: end

fn validator<'s>(
    program: &Program<'_>,
    scoping: &'s Scoping,
    directive: &'s str,
    all: bool,
) -> Validator<'s> {
    let mut validator = Validator {
        scoping,
        directive,
        server_scope: None,
        inside: FxHashSet::default(),
        own_name: None,
        this_from: ThisFrom::Module,
        dead: false,
        own_private_names: FxHashMap::default(),
        errors: Vec::new(),
        all,
    };
    validator.visit_program(program);
    validator
}

/// What binds `this` and `arguments` at a point of the walk.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ThisFrom {
    /// No `function` or class encloses it: the module's, the same at module top level.
    Module,
    /// A `function` or class around the server function, which extraction leaves behind.
    Enclosing,
    /// The server function itself (a marked `function`), or a `function` or class inside it.
    Own,
}

struct Validator<'s> {
    scoping: &'s Scoping,
    directive: &'s str,
    /// The scope of the server function being validated; the outermost one wins.
    server_scope: Option<ScopeId>,
    /// The scopes entered since the server function's own, which hold its parameters and
    /// locals: a binding declared in one of them is the server function's. Filled as the walk
    /// enters them, so each reference is decided in constant time (a declaring scope is
    /// entered before any reference to its bindings).
    inside: FxHashSet<ScopeId>,
    /// The name of a marked function declaration nested in a function, when nothing assigns
    /// it. Bubbling turns the declaration into `const f = function f() {}`, which is then
    /// extracted whole: inside the extracted function `f` is the named expression's own name,
    /// the same function it was in place, so reading it is no capture.
    own_name: Option<SymbolId>,
    /// What binds `this` and `arguments` where the walk is.
    this_from: ThisFrom,
    /// Whether the code being walked provably never runs (inside the server function).
    dead: bool,
    /// The private names the class bodies the walk is in inside the server function declare,
    /// each with how many of them declare it: a use is looked up by name, not by scanning every
    /// declared name (which made a class with many private names quadratic).
    own_private_names: FxHashMap<String, u32>,
    errors: Vec<CaptureError>,
    /// Go on past the first error.
    all: bool,
}

impl Validator<'_> {
    /// The walk stops at the first error, unless it collects them all.
    fn done(&self) -> bool {
        !self.all && !self.errors.is_empty()
    }

    fn has_directive(&self, body: Option<&FunctionBody<'_>>) -> bool {
        body.is_some_and(|body| super::has_directive(&body.directives, self.directive))
    }

    fn enter_server_scope(
        &mut self,
        scope: Option<ScopeId>,
        binds_own_this: bool,
        own_name: Option<SymbolId>,
        walk: impl FnOnce(&mut Self),
    ) {
        if self.server_scope.is_some() || scope.is_none() {
            walk(self);
            return;
        }
        self.server_scope = scope;
        let previous = self.this_from;
        if binds_own_this {
            self.this_from = ThisFrom::Own;
        }
        self.own_name = own_name;
        let dead = std::mem::replace(&mut self.dead, false);
        walk(self);
        self.dead = dead;
        self.server_scope = None;
        self.inside.clear();
        self.own_name = None;
        self.this_from = previous;
    }

    /// The symbol of a function declaration's name, when no reference anywhere writes it.
    fn never_assigned(&self, function: &Function<'_>) -> Option<SymbolId> {
        let symbol = function.id.as_ref()?.symbol_id.get()?;
        self.scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .all(|&reference| !self.scoping.get_reference(reference).is_write())
            .then_some(symbol)
    }

    /// Whether `function` is a declaration nothing references, not even itself or a type: then
    /// nothing can call it, and its body never runs. (Only a direct `eval` could name it, and
    /// that is a capture of its own wherever the declaration could capture anything.) Only
    /// that exact case: no call analysis.
    fn never_referenced(&self, function: &Function<'_>) -> bool {
        function.is_declaration()
            && function
                .id
                .as_ref()
                .and_then(|id| id.symbol_id.get())
                .is_some_and(|symbol| self.scoping.get_resolved_reference_ids(symbol).is_empty())
    }

    fn with_own_this(&mut self, walk: impl FnOnce(&mut Self)) {
        let own = if self.server_scope.is_some() {
            ThisFrom::Own
        } else {
            ThisFrom::Enclosing
        };
        let previous = std::mem::replace(&mut self.this_from, own);
        walk(self);
        self.this_from = previous;
    }

    /// Walks code that never runs when `dead`.
    fn with_dead(&mut self, dead: bool, walk: impl FnOnce(&mut Self)) {
        let previous = self.dead;
        self.dead |= dead;
        walk(self);
        self.dead = previous;
    }

    fn check_implicit(&mut self, name: Implicit, span: Span) {
        if self.done() || self.server_scope.is_none() {
            return;
        }
        // `new.target` and `super` outside a function are early errors: extracted, they stop
        // the module from loading even where they never run.
        let early_error = matches!(name, Implicit::NewTarget | Implicit::Super);
        if self.dead && !early_error {
            return;
        }
        let at_module_level = match (self.this_from, name) {
            (ThisFrom::Own, _) | (ThisFrom::Module, Implicit::This) => return,
            (ThisFrom::Module, Implicit::Arguments) => true,
            // Only `this` and `arguments` parse outside every function.
            (ThisFrom::Module | ThisFrom::Enclosing, _) => false,
        };
        self.errors.push(CaptureError::Implicit {
            name,
            span,
            at_module_level,
        });
    }

    /// A directive on a method, getter or setter, outside any server function (inside one, the
    /// whole body ships to the server and the directive changes nothing).
    fn check_method_directive(
        &mut self,
        body: Option<&FunctionBody<'_>>,
        key: &PropertyKey<'_>,
        span: Span,
    ) {
        if self.done() || self.server_scope.is_some() || !self.has_directive(body) {
            return;
        }
        let name = key.static_name().map_or_else(
            || "this method".to_owned(),
            |name| format!("`{}`", name.display()),
        );
        self.errors.push(CaptureError::Method { name, span });
    }

    fn check_reference(&mut self, identifier: &IdentifierReference<'_>) {
        if self.done() || self.dead {
            return;
        }
        if self.server_scope.is_none() {
            return;
        }
        let Some(reference_id) = identifier.reference_id.get() else {
            return;
        };
        let reference = self.scoping.get_reference(reference_id);
        // Type-only references are erased from the output.
        if !reference.flags().is_value() {
            return;
        }
        let Some(symbol) = reference.symbol_id() else {
            // A global, or the implicit `arguments` of an enclosing function.
            if identifier.name == "arguments" {
                self.check_implicit(Implicit::Arguments, identifier.span);
            }
            return;
        };
        let declared_in = self.scoping.symbol_scope_id(symbol);
        if declared_in == self.scoping.root_scope_id() || self.own_name == Some(symbol) {
            return;
        }
        if self.inside.contains(&declared_in) {
            return;
        }
        self.errors.push(CaptureError::Binding {
            name: identifier.name.to_string(),
            reference: identifier.span,
            declaration: self.scoping.symbol_span(symbol),
            declared_in_function: self.scoping.scope_flags(declared_in).is_function(),
        });
    }
}

/// The truthiness of a literal test: `false`, `0`, `""`, `null`, `void x`, `!lit`, ...
/// Identifiers are not answered (`undefined` and `NaN` may be shadowed).
fn literal_truthiness(expression: &Expression<'_>) -> Option<bool> {
    match expression {
        Expression::BooleanLiteral(literal) => Some(literal.value),
        Expression::NullLiteral(_) => Some(false),
        Expression::NumericLiteral(literal) => {
            Some(literal.value != 0.0 && !literal.value.is_nan())
        }
        Expression::BigIntLiteral(literal) => Some(!literal.is_zero()),
        Expression::StringLiteral(literal) => Some(!literal.value.is_empty()),
        // The cooked value, not the raw text: `` `\<newline>` `` is a line continuation, the
        // empty string.
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
            template.quasis.iter().try_fold(false, |truthy, quasi| {
                Some(truthy || !quasi.value.cooked.as_ref()?.is_empty())
            })
        }
        // Objects, whatever they hold.
        Expression::RegExpLiteral(_)
        | Expression::ArrayExpression(_)
        | Expression::ObjectExpression(_) => Some(true),
        Expression::UnaryExpression(unary) => match unary.operator {
            UnaryOperator::Void => Some(false),
            UnaryOperator::LogicalNot => literal_truthiness(&unary.argument).map(|value| !value),
            _ => None,
        },
        Expression::ParenthesizedExpression(parenthesized) => {
            literal_truthiness(&parenthesized.expression)
        }
        _ => None,
    }
}

/// Whether a literal test is `null` or `undefined`.
fn literal_nullish(expression: &Expression<'_>) -> Option<bool> {
    match expression {
        Expression::NullLiteral(_) => Some(true),
        Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::Void => Some(true),
        Expression::ParenthesizedExpression(parenthesized) => {
            literal_nullish(&parenthesized.expression)
        }
        other => literal_truthiness(other).map(|_| false),
    }
}

/// A statement after which the rest of its list never runs: a `return`, `throw`, `break` or
/// `continue`, or an `if` whose literal test takes a branch that is one (or a block holding
/// one in its own list).
fn completes_abruptly(statement: &Statement<'_>) -> bool {
    match statement {
        Statement::ReturnStatement(_)
        | Statement::ThrowStatement(_)
        | Statement::BreakStatement(_)
        | Statement::ContinueStatement(_) => true,
        Statement::IfStatement(it) => {
            let taken = match literal_truthiness(&it.test) {
                Some(true) => Some(&it.consequent),
                Some(false) => it.alternate.as_ref(),
                None => None,
            };
            taken.is_some_and(|branch| match branch {
                Statement::BlockStatement(block) => block.body.iter().any(completes_abruptly),
                other => completes_abruptly(other),
            })
        }
        _ => false,
    }
}

impl<'a> Visit<'a> for Validator<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    /// After an abrupt completion the rest of the list never runs, except the function
    /// declarations, which are hoisted and may be called from before it.
    fn visit_statements(&mut self, statements: &oxc_allocator::Vec<'a, Statement<'a>>) {
        let mut unreachable = false;
        for statement in statements {
            let hoisted = matches!(statement, Statement::FunctionDeclaration(_));
            self.with_dead(unreachable && !hoisted, |validator| {
                validator.visit_statement(statement);
            });
            unreachable |= completes_abruptly(statement);
        }
    }

    fn visit_logical_expression(&mut self, it: &LogicalExpression<'a>) {
        self.visit_expression(&it.left);
        let skipped = match it.operator {
            LogicalOperator::And => literal_truthiness(&it.left) == Some(false),
            LogicalOperator::Or => literal_truthiness(&it.left) == Some(true),
            LogicalOperator::Coalesce => literal_nullish(&it.left) == Some(false),
        };
        self.with_dead(skipped, |validator| validator.visit_expression(&it.right));
    }

    fn visit_conditional_expression(&mut self, it: &ConditionalExpression<'a>) {
        self.visit_expression(&it.test);
        let test = literal_truthiness(&it.test);
        self.with_dead(test == Some(false), |validator| {
            validator.visit_expression(&it.consequent);
        });
        self.with_dead(test == Some(true), |validator| {
            validator.visit_expression(&it.alternate);
        });
    }

    fn visit_if_statement(&mut self, it: &IfStatement<'a>) {
        self.visit_expression(&it.test);
        let test = literal_truthiness(&it.test);
        self.with_dead(test == Some(false), |validator| {
            validator.visit_statement(&it.consequent);
        });
        if let Some(alternate) = &it.alternate {
            self.with_dead(test == Some(true), |validator| {
                validator.visit_statement(alternate);
            });
        }
    }

    /// A literal false test never runs the body.
    fn visit_while_statement(&mut self, it: &WhileStatement<'a>) {
        self.visit_expression(&it.test);
        let never = literal_truthiness(&it.test) == Some(false);
        self.with_dead(never, |validator| validator.visit_statement(&it.body));
    }

    /// A literal false test never runs the body or the update.
    fn visit_for_statement(&mut self, it: &ForStatement<'a>) {
        self.enter_scope(ScopeFlags::empty(), &it.scope_id);
        if let Some(init) = &it.init {
            self.visit_for_statement_init(init);
        }
        let never = it.test.as_ref().and_then(literal_truthiness) == Some(false);
        if let Some(test) = &it.test {
            self.visit_expression(test);
        }
        self.with_dead(never, |validator| {
            if let Some(update) = &it.update {
                validator.visit_expression(update);
            }
            validator.visit_statement(&it.body);
        });
        self.leave_scope();
    }

    fn enter_scope(&mut self, _: ScopeFlags, scope_id: &Cell<Option<ScopeId>>) {
        if self.server_scope.is_some()
            && let Some(scope) = scope_id.get()
        {
            self.inside.insert(scope);
        }
    }

    /// A direct `eval` (an unresolved `eval` called, not optionally) reads every scope around
    /// it. Where the server function is nested in a function, class or block, the code it
    /// runs may name what extraction leaves behind; nothing tells which, so it is a capture.
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if !self.done()
            && !self.dead
            && !call.optional
            && let Some(server_scope) = self.server_scope
            && let Expression::Identifier(callee) = &call.callee
            && callee.name == "eval"
            && !callee.reference_id.get().is_some_and(|reference| {
                self.scoping.get_reference(reference).symbol_id().is_some()
            })
            && self.scoping.scope_parent_id(server_scope) != Some(self.scoping.root_scope_id())
        {
            self.errors
                .push(CaptureError::DirectEval { span: call.span });
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.check_reference(it);
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if self.done() {
            return;
        }
        // A marked `function` binds its own `this`/`arguments`; a marked arrow does not.
        let marked = match expression {
            Expression::ArrowFunctionExpression(arrow)
                if !arrow.is_expression() && self.has_directive(arrow.get_function_body()) =>
            {
                Some((arrow.scope_id.get(), false))
            }
            Expression::FunctionExpression(function)
                if self.has_directive(function.body.as_deref()) =>
            {
                Some((function.scope_id.get(), true))
            }
            _ => None,
        };
        match marked {
            Some((scope, binds_own_this)) => {
                self.enter_server_scope(scope, binds_own_this, None, |validator| {
                    walk::walk_expression(validator, expression);
                });
            }
            None => walk::walk_expression(self, expression),
        }
    }

    /// Function declarations are bubbled into named function expressions, so a marked one is
    /// extracted, and reads its own name as it did in place; any other `function` binds its
    /// own `this` and `arguments`.
    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if self.done() {
            return;
        }
        if function.is_declaration() && self.has_directive(function.body.as_deref()) {
            let own_name = self.never_assigned(function);
            self.enter_server_scope(function.scope_id.get(), true, own_name, |validator| {
                walk::walk_function(validator, function, flags);
            });
            return;
        }
        let never_called = self.server_scope.is_some() && self.never_referenced(function);
        self.with_dead(never_called, |validator| {
            validator.with_own_this(|validator| walk::walk_function(validator, function, flags));
        });
    }

    /// A class binds `this` in its bodies, field initializers and static blocks only: its
    /// decorators, heritage and computed keys are evaluated where the class is written, with the
    /// enclosing `this` and `arguments`. (A static key holds no reference to walk.)
    fn visit_class(&mut self, class: &Class<'a>) {
        if self.done() {
            return;
        }
        self.visit_decorators(&class.decorators);
        if let Some(id) = &class.id {
            self.visit_binding_identifier(id);
        }
        self.enter_scope(ScopeFlags::StrictMode, &class.scope_id);
        if let Some(heritage) = &class.heritage {
            self.visit_expression(&heritage.expression);
        }
        // The heritage sees the enclosing private names; the keys and bodies the class's too.
        // Only the names of classes inside the server function are its own.
        let declared: Vec<String> = if self.server_scope.is_some() {
            class
                .body
                .body
                .iter()
                .filter_map(|element| Some(element.property_key()?.private_name()?.to_string()))
                .collect()
        } else {
            Vec::new()
        };
        for name in &declared {
            *self.own_private_names.entry(name.clone()).or_default() += 1;
        }
        for element in &class.body.body {
            if self.done() {
                break;
            }
            match element {
                ClassElement::MethodDefinition(method) => {
                    self.check_method_directive(
                        method.value.body.as_deref(),
                        &method.key,
                        method.span,
                    );
                    self.visit_decorators(&method.decorators);
                    self.visit_property_key(&method.key);
                    self.visit_function(&method.value, ScopeFlags::Function);
                }
                ClassElement::PropertyDefinition(property) => {
                    self.visit_decorators(&property.decorators);
                    self.visit_property_key(&property.key);
                    if let Some(value) = &property.value {
                        self.with_own_this(|validator| validator.visit_expression(value));
                    }
                }
                ClassElement::AccessorProperty(property) => {
                    self.visit_decorators(&property.decorators);
                    self.visit_property_key(&property.key);
                    if let Some(value) = &property.value {
                        self.with_own_this(|validator| validator.visit_expression(value));
                    }
                }
                ClassElement::StaticBlock(block) => {
                    self.with_own_this(|validator| validator.visit_static_block(block));
                }
                ClassElement::TSIndexSignature(_) => {}
            }
        }
        for name in declared {
            if let Some(count) = self.own_private_names.get_mut(&name) {
                *count -= 1;
                if *count == 0 {
                    self.own_private_names.remove(&name);
                }
            }
        }
        self.leave_scope();
    }

    fn visit_this_expression(&mut self, this: &ThisExpression) {
        self.check_implicit(Implicit::This, this.span);
    }

    fn visit_new_target(&mut self, it: &NewTarget) {
        self.check_implicit(Implicit::NewTarget, it.span);
    }

    fn visit_super(&mut self, it: &Super) {
        self.check_implicit(Implicit::Super, it.span);
    }

    /// Every use of a private name: a member, `#x in obj`, and the declarations of classes
    /// inside the server function, which name their own. An early error, so even where it never
    /// runs.
    fn visit_private_identifier(&mut self, it: &PrivateIdentifier<'a>) {
        if self.done() || self.server_scope.is_none() {
            return;
        }
        let own = self.own_private_names.contains_key(it.name.as_str());
        if !own {
            self.errors.push(CaptureError::PrivateName {
                name: it.name.to_string(),
                span: it.span,
            });
        }
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if !(property.method || property.kind != PropertyKind::Init) {
            walk::walk_object_property(self, property);
            return;
        }
        if let Expression::FunctionExpression(function) = &property.value {
            self.check_method_directive(function.body.as_deref(), &property.key, property.span);
        }
        if self.done() {
            return;
        }
        self.visit_property_key(&property.key);
        match &property.value {
            Expression::FunctionExpression(function) => {
                self.with_own_this(|validator| {
                    walk::walk_function(validator, function, ScopeFlags::Function);
                });
            }
            other => self.visit_expression(other),
        }
    }
}

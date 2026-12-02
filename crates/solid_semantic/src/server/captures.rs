//! Closure captures of function-level server functions.
//!
//! An extracted function runs somewhere else than where it was written: hoisted to module top
//! level on the server, replaced by a network proxy on the client. A variable captured from a
//! scope between the module and the function would read garbage there, so it is an error. A
//! server function may reference its own parameters and locals, module top-level bindings, and
//! globals.
//!
//! `this` and `arguments` are the same problem without a declaration: a marked arrow takes them
//! from where it was written, which extraction leaves behind. A marked `function` binds its own,
//! as does any `function` or class nested inside the server function. An arrow outside every
//! function and class takes the module's, which extraction keeps: its `this` is no capture,
//! and its `arguments` is undefined in place as where it runs.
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
use rustc_hash::FxHashSet;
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
    /// The directive sits on a method, getter or setter.
    Method { name: String, span: Span },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Implicit {
    This,
    Arguments,
}

/// The first invalid capture in `program`.
pub(crate) fn validate(
    program: &Program<'_>,
    scoping: &Scoping,
    directive: &str,
) -> Option<CaptureError> {
    let mut validator = Validator {
        scoping,
        directive,
        server_scope: None,
        inside: FxHashSet::default(),
        own_name: None,
        this_from: ThisFrom::Module,
        error: None,
    };
    validator.visit_program(program);
    validator.error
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
    error: Option<CaptureError>,
}

impl Validator<'_> {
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
        walk(self);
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

    fn check_implicit(&mut self, name: Implicit, span: Span) {
        if self.error.is_some() || self.server_scope.is_none() {
            return;
        }
        let at_module_level = match (self.this_from, name) {
            (ThisFrom::Own, _) | (ThisFrom::Module, Implicit::This) => return,
            (ThisFrom::Module, Implicit::Arguments) => true,
            (ThisFrom::Enclosing, _) => false,
        };
        self.error = Some(CaptureError::Implicit {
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
        if self.error.is_some() || self.server_scope.is_some() || !self.has_directive(body) {
            return;
        }
        let name = key.static_name().map_or_else(
            || "this method".to_owned(),
            |name| format!("`{}`", name.display()),
        );
        self.error = Some(CaptureError::Method { name, span });
    }

    fn check_reference(&mut self, identifier: &IdentifierReference<'_>) {
        if self.error.is_some() {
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
        self.error = Some(CaptureError::Binding {
            name: identifier.name.to_string(),
            reference: identifier.span,
            declaration: self.scoping.symbol_span(symbol),
            declared_in_function: self.scoping.scope_flags(declared_in).is_function(),
        });
    }
}

impl<'a> Visit<'a> for Validator<'_> {
    fn enter_scope(&mut self, _: ScopeFlags, scope_id: &Cell<Option<ScopeId>>) {
        if self.server_scope.is_some()
            && let Some(scope) = scope_id.get()
        {
            self.inside.insert(scope);
        }
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        self.check_reference(it);
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if self.error.is_some() {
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
        if self.error.is_some() {
            return;
        }
        if function.is_declaration() && self.has_directive(function.body.as_deref()) {
            let own_name = self.never_assigned(function);
            self.enter_server_scope(function.scope_id.get(), true, own_name, |validator| {
                walk::walk_function(validator, function, flags);
            });
            return;
        }
        self.with_own_this(|validator| walk::walk_function(validator, function, flags));
    }

    fn visit_class(&mut self, class: &Class<'a>) {
        self.with_own_this(|validator| walk::walk_class(validator, class));
    }

    fn visit_this_expression(&mut self, this: &ThisExpression) {
        self.check_implicit(Implicit::This, this.span);
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if !(property.method || property.kind != PropertyKind::Init) {
            walk::walk_object_property(self, property);
            return;
        }
        if let Expression::FunctionExpression(function) = &property.value {
            self.check_method_directive(function.body.as_deref(), &property.key, property.span);
        }
        if self.error.is_some() {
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

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        self.check_method_directive(method.value.body.as_deref(), &method.key, method.span);
        if self.error.is_none() {
            walk::walk_method_definition(self, method);
        }
    }
}

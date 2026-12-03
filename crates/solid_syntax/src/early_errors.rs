//! The early errors about `arguments` and `super` that oxc's parser leaves to its semantic
//! checker, which the compile does not run: `arguments` in a class field initializer or static
//! block, and `super` outside the members that bind it. JavaScript rejects such a module before
//! it runs; the compile reports it as a parse error ([`crate::parse_source`]) instead of
//! accepting it, or misreading it later (the server-function capture check would call it a
//! capture). The wording is oxc's checker's.
//!
//! The walk runs only when the source spells `super`, or `arguments` and `class`.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::Span;
use oxc_syntax::scope::ScopeFlags;

/// The first such early error in `program`, in source order: its span and message.
pub fn early_error(program: &Program<'_>) -> Option<(Span, String)> {
    let source = program.source_text;
    // `arguments` is only an early error inside a class; `super` anywhere.
    let candidate =
        source.contains("super") || (source.contains("arguments") && source.contains("class"));
    if !candidate {
        return None;
    }
    let mut walk = EarlyErrors {
        context: Context::default(),
        error: None,
    };
    walk.visit_program(program);
    walk.error
}

/// What the innermost enclosing non-arrow function, field initializer or static block allows.
#[derive(Clone, Copy, Default)]
struct Context {
    /// `super.x`: a class or object method, getter, setter or constructor; a class field or
    /// accessor initializer; a static block.
    super_property: bool,
    /// `super()`: the constructor of a class with an `extends` clause.
    super_call: bool,
    /// Where `arguments` is an early error: a field initializer or static block (until a
    /// non-arrow function binds its own).
    no_arguments: Option<&'static str>,
}

struct EarlyErrors {
    context: Context,
    error: Option<(Span, String)>,
}

impl EarlyErrors {
    fn with(&mut self, context: Context, walk: impl FnOnce(&mut Self)) {
        let previous = std::mem::replace(&mut self.context, context);
        walk(self);
        self.context = previous;
    }

    fn report(&mut self, span: Span, message: impl Into<String>) {
        if self.error.is_none() {
            self.error = Some((span, message.into()));
        }
    }

    /// A method's function: `super.x` is allowed, `super()` too in a derived constructor.
    fn method(&mut self, function: &Function<'_>, super_call: bool) {
        let context = Context {
            super_property: true,
            super_call,
            no_arguments: None,
        };
        self.with(context, |walk| {
            walk::walk_function(walk, function, ScopeFlags::Function);
        });
    }

    /// A field or accessor initializer, or a static block.
    fn initializer(&mut self, kind: &'static str, walk: impl FnOnce(&mut Self)) {
        let context = Context {
            super_property: true,
            super_call: false,
            no_arguments: Some(kind),
        };
        self.with(context, walk);
    }
}

impl<'a> Visit<'a> for EarlyErrors {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if self.error.is_some() {
            return;
        }
        self.with(Context::default(), |walk| {
            walk::walk_function(walk, function, flags);
        });
    }

    /// The heritage, decorators and computed keys are in the enclosing context; the members'
    /// values are not.
    fn visit_class(&mut self, class: &Class<'a>) {
        if self.error.is_some() {
            return;
        }
        self.visit_decorators(&class.decorators);
        if let Some(heritage) = &class.heritage {
            self.visit_expression(&heritage.expression);
        }
        let derived = class.heritage.is_some();
        for element in &class.body.body {
            match element {
                ClassElement::MethodDefinition(method) => {
                    self.visit_decorators(&method.decorators);
                    self.visit_property_key(&method.key);
                    let constructor = method.kind == MethodDefinitionKind::Constructor;
                    self.method(&method.value, constructor && derived);
                }
                ClassElement::PropertyDefinition(property) => {
                    self.visit_decorators(&property.decorators);
                    self.visit_property_key(&property.key);
                    if let Some(value) = &property.value {
                        self.initializer("class field initializer", |walk| {
                            walk.visit_expression(value);
                        });
                    }
                }
                ClassElement::AccessorProperty(property) => {
                    self.visit_decorators(&property.decorators);
                    self.visit_property_key(&property.key);
                    if let Some(value) = &property.value {
                        self.initializer("class field initializer", |walk| {
                            walk.visit_expression(value);
                        });
                    }
                }
                ClassElement::StaticBlock(block) => {
                    self.initializer("static initialization block", |walk| {
                        walk.visit_statements(&block.body);
                    });
                }
                ClassElement::TSIndexSignature(_) => {}
            }
        }
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if let (true, Expression::FunctionExpression(function)) = (
            property.method || property.kind != PropertyKind::Init,
            &property.value,
        ) {
            self.visit_property_key(&property.key);
            self.method(function, false);
            return;
        }
        walk::walk_object_property(self, property);
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if it.name == "arguments"
            && let Some(kind) = self.context.no_arguments
        {
            self.report(it.span, format!("'arguments' is not allowed in {kind}"));
        }
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Expression::Super(callee) = &it.callee {
            if !self.context.super_call {
                self.report(
                    callee.span,
                    "Super calls are not permitted outside constructors or in nested functions \
                     inside constructors.",
                );
            }
            self.visit_arguments(&it.arguments);
            return;
        }
        walk::walk_call_expression(self, it);
    }

    fn visit_super(&mut self, it: &Super) {
        if !self.context.super_property {
            self.report(
                it.span,
                "'super' can only be referenced in members of derived classes or object literal \
                 expressions.",
            );
        }
    }

    /// Types are erased: a name in one is no reference.
    fn visit_ts_type(&mut self, _: &TSType<'a>) {}
}

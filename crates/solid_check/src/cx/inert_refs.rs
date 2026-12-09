//! Whether a native element's `ref` runs no code that writes the element
//! ([`CheckCx::ref_writes_nothing`]): what a rule that reads the attributes an element is left
//! with asks before setting aside [`solid_plan::effective::Reasons::REF_MAY_WRITE`], which every
//! client `ref` carries.

use std::cell::OnceCell;

use oxc_ast::ast::{
    ArrowFunctionBody, AssignmentOperator, AssignmentTarget, BindingPattern, Expression,
    JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXElement, ObjectExpression,
    ObjectPropertyKind, PropertyKey, Statement, StaticMemberExpression, TSModuleBlock,
    VariableDeclaration, VariableDeclarationKind,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::symbol::{SymbolFlags, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::calls::SolidPrimitive;
use solid_semantic::intrinsics::Builtin;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Bindings>;

/// The module's bindings a `ref` may name and run no code through.
#[derive(Default)]
pub(crate) struct Bindings {
    /// `let x;` and `var x;`: one name, no initializer, outside a TypeScript namespace.
    unset: FxHashSet<SymbolId>,
    /// The setter of a proven `createSignal` or `createOptimistic` tuple.
    setters: FxHashSet<SymbolId>,
    /// A `const` holding an object literal of plain data properties, read only as the object of
    /// a static member (`r.current`, never passed, spread or returned): its keys.
    objects: FxHashMap<SymbolId, Vec<String>>,
    /// The spans of the JSX elements with a `ref` not answered by
    /// [`CheckCx::ref_writes_nothing`], in source order of their start.
    unanswered: OnceCell<Vec<Span>>,
    /// The module replaces no timer ([`Builtin::Timer`] intact) and writes no member named
    /// `focus`, `blur` or `select` (nor one it cannot name, nor every group's, which leaves
    /// none intact): a timer's global and an element's [`FOCUS_METHODS`] are the platform's.
    builtins: bool,
}

impl CheckCx<'_, '_> {
    /// Whether `value`, a native element's `ref` value, runs no code that writes the element on
    /// a client (Solid 2.0.4's `ref` compiles to `typeof r === "function" ? r(el) : r = el`, an
    /// array of refs to each):
    ///
    /// - a name the module declares with `let` or `var`, alone, with no initializer, before
    ///   the `ref` in source order, never written and never declared again: it holds
    ///   `undefined` or an element a `ref` assigned it, never a function, so the `ref` assigns
    ///   the element and calls nothing;
    /// - the setter of a proven `createSignal` or `createOptimistic` tuple: Solid's setter
    ///   stores the element (no function: no updater) and schedules what reads the signal,
    ///   which runs after the mount, as any effect does;
    /// - an arrow function with one plain parameter whose body only assigns that parameter to
    ///   such a `let` or `var` name (or any other `let` or `var` the module declares, never a
    ///   `const`, which throws) or passes it to such a setter (`(el) => { input = el; }`,
    ///   `(el) => setEl(el)`).
    ///
    /// The arrow may also assign it to a key of a `const` object literal of plain data
    /// properties (no spread, accessor, computed key or `__proto__`), which the module reads
    /// only as the object of a static member (never passed, spread, returned or written): an
    /// own data property, which no setter or freeze can reach (`(el) => (r.current = el)`).
    ///
    /// Anything else (another function, a call, another member assigned, an array) is not
    /// answered. One walk of the module on first use; a lookup after.
    pub(crate) fn ref_writes_nothing(&self, value: &Expression<'_>) -> bool {
        let bindings = self.inert_ref_bindings();
        let scoping = &self.facts.scoping;
        ref_answered(scoping, bindings, value)
    }

    /// Whether every JSX element around `span` (its JSX ancestors, through any expression
    /// between them) has only `ref`s [`CheckCx::ref_writes_nothing`] answers, or none.
    pub(crate) fn refs_around_write_nothing(&self, span: Span) -> bool {
        let bindings = self.inert_ref_bindings();
        let unanswered = bindings.unanswered.get_or_init(|| {
            let mut walk = Refs {
                cx: self,
                scoping: &self.facts.scoping,
                bindings,
                found: Vec::new(),
            };
            walk.visit_program(&self.module.program);
            walk.found
        });
        !unanswered
            .iter()
            .take_while(|around| around.start < span.start)
            .any(|around| span.end <= around.end)
    }

    fn inert_ref_bindings(&self) -> &Bindings {
        self.shared.inert_refs.get_or_init(|| {
            let mut walk = Unset {
                namespaces: 0,
                found: FxHashSet::default(),
                objects: FxHashMap::default(),
                members: FxHashSet::default(),
                focus_written: false,
            };
            walk.visit_program(&self.module.program);
            let focus_written = walk.focus_written;
            let scoping = &self.facts.scoping;
            let members = walk.members;
            let objects = walk
                .objects
                .into_iter()
                .filter(|(symbol, _)| {
                    scoping.symbol_redeclarations(*symbol).is_empty()
                        && scoping
                            .get_resolved_reference_ids(*symbol)
                            .iter()
                            .all(|reference| {
                                members.contains(reference)
                                    && !scoping.get_reference(*reference).is_write()
                            })
                })
                .collect();
            let calls = self.calls();
            let setters = if calls.opaque() {
                FxHashSet::default()
            } else {
                calls
                    .primitive_calls()
                    .filter(|(_, call)| {
                        call.proven
                            && matches!(
                                call.primitive,
                                SolidPrimitive::CreateSignal | SolidPrimitive::CreateOptimistic
                            )
                    })
                    .filter_map(|(_, call)| call.setter)
                    .collect()
            };
            Bindings {
                unset: walk.found,
                setters,
                objects,
                unanswered: OnceCell::new(),
                builtins: {
                    // A group intact: no route writes every group's (a key the module cannot
                    // tell, `Object.defineProperty`, a prototype held), so a method is replaced
                    // only by its name written.
                    let intrinsics = self.intrinsics();
                    intrinsics.intact(Builtin::Timer)
                        && Builtin::ALL.iter().any(|&group| intrinsics.intact(group))
                        && !focus_written
                },
            }
        })
    }
}

/// [`CheckCx::ref_writes_nothing`].
fn ref_answered(scoping: &Scoping, bindings: &Bindings, value: &Expression<'_>) -> bool {
    match crate::rules::unwrap_ts(value) {
        Expression::Identifier(identifier) => {
            let Some(symbol) = resolve(scoping, identifier) else {
                return false;
            };
            bindings.setters.contains(&symbol)
                || (bindings.unset.contains(&symbol)
                    && scoping.symbol_span(symbol).end <= identifier.span.start
                    && unwritten(scoping, symbol))
        }
        Expression::ArrowFunctionExpression(arrow) => {
            let params = &arrow.params;
            let ([parameter], None) = (params.items.as_slice(), &params.rest) else {
                return false;
            };
            let BindingPattern::BindingIdentifier(binding) = &parameter.pattern else {
                return false;
            };
            let Some(element) = binding.symbol_id.get() else {
                return false;
            };
            if arrow.r#async || parameter.initializer.is_some() {
                return false;
            }
            stores(scoping, bindings, &arrow.body, element)
        }
        _ => false,
    }
}

/// Whether `body` (each statement of a block, or the expression) only stores `element` in a
/// `let` or `var` binding or passes it to a proven signal setter.
fn stores(
    scoping: &Scoping,
    bindings: &Bindings,
    body: &ArrowFunctionBody<'_>,
    element: SymbolId,
) -> bool {
    match body {
        ArrowFunctionBody::FunctionBody(body) => {
            !body.statements.is_empty()
                && body.directives.is_empty()
                && body.statements.iter().all(|statement| match statement {
                    Statement::ExpressionStatement(statement) => {
                        stores_one(scoping, bindings, &statement.expression, element)
                    }
                    _ => false,
                })
        }
        body => body
            .as_expression()
            .is_some_and(|expression| stores_one(scoping, bindings, expression, element)),
    }
}

/// `x = element`, `x` a `let` or `var` binding, or `setter(element)`.
fn stores_one(
    scoping: &Scoping,
    bindings: &Bindings,
    expression: &Expression<'_>,
    element: SymbolId,
) -> bool {
    let is_element = |expression: &Expression<'_>| match crate::rules::unwrap_ts(expression) {
        Expression::Identifier(identifier) => resolve(scoping, identifier) == Some(element),
        _ => false,
    };
    match expression.without_parentheses() {
        Expression::AssignmentExpression(assignment) => {
            if assignment.operator != AssignmentOperator::Assign {
                return false;
            }
            // `x = true`: a literal stored in a `let` or `var` binding runs nothing.
            let literal = matches!(
                assignment.right.without_parentheses(),
                Expression::BooleanLiteral(_)
                    | Expression::NumericLiteral(_)
                    | Expression::NullLiteral(_)
                    | Expression::StringLiteral(_)
            );
            if !literal && !is_element(&assignment.right) {
                return false;
            }
            if literal
                && !matches!(
                    &assignment.left,
                    AssignmentTarget::AssignmentTargetIdentifier(_)
                )
            {
                return false;
            }
            if let AssignmentTarget::StaticMemberExpression(member) = &assignment.left {
                return match member.object.without_parentheses() {
                    Expression::Identifier(object) => resolve(scoping, object)
                        .and_then(|symbol| bindings.objects.get(&symbol))
                        .is_some_and(|keys| {
                            keys.iter().any(|key| key == member.property.name.as_str())
                        }),
                    _ => false,
                };
            }
            let AssignmentTarget::AssignmentTargetIdentifier(target) = &assignment.left else {
                return false;
            };
            resolve(scoping, target).is_some_and(|symbol| {
                let flags = scoping.symbol_flags(symbol);
                symbol != element
                    && flags.intersects(
                        SymbolFlags::BlockScopedVariable | SymbolFlags::FunctionScopedVariable,
                    )
                    && !flags.is_const_variable()
                    && !flags.contains(SymbolFlags::CatchVariable)
            })
        }
        Expression::CallExpression(call) => {
            (!call.optional
                && matches!(&call.arguments[..], [argument]
                    if argument.as_expression().is_some_and(is_element))
                && match call.callee.without_parentheses() {
                    Expression::Identifier(callee) => resolve(scoping, callee)
                        .is_some_and(|symbol| bindings.setters.contains(&symbol)),
                    _ => false,
                })
                || (bindings.builtins
                    && (focuses(scoping, call, element) || deferred_focus(scoping, call, element)))
        }
        _ => false,
    }
}

/// `element.focus()`, `element.focus({ preventScroll: true })`, `element.blur()`,
/// `element.select()`: the platform's methods (the module patches no built-in), which move the
/// focus or the selection and write no attribute. What a focus listener does is the
/// listener's, as on a user's own focus.
fn focuses(scoping: &Scoping, call: &oxc_ast::ast::CallExpression<'_>, element: SymbolId) -> bool {
    let Expression::StaticMemberExpression(member) = call.callee.without_parentheses() else {
        return false;
    };
    let Expression::Identifier(object) = member.object.without_parentheses() else {
        return false;
    };
    !call.optional
        && !member.optional
        && resolve(scoping, object) == Some(element)
        && match member.property.name.as_str() {
            "blur" | "select" => call.arguments.is_empty(),
            "focus" => match &call.arguments[..] {
                [] => true,
                [argument] => argument.as_expression().is_some_and(|argument| {
                    matches!(argument.without_parentheses(), Expression::ObjectExpression(options)
                        if options.properties.iter().all(|property| matches!(property,
                            ObjectPropertyKind::ObjectProperty(property)
                                if matches!(property.key, PropertyKey::StaticIdentifier(_))
                                    && matches!(property.value.without_parentheses(),
                                        Expression::BooleanLiteral(_)))))
                }),
                _ => false,
            },
            _ => false,
        }
}

/// `setTimeout(() => element.focus(), 0)`, `queueMicrotask(…)`, `requestAnimationFrame(…)`:
/// the global timer (no binding of the module shadows it) running an arrow that only
/// [`focuses`] the element.
fn deferred_focus(
    scoping: &Scoping,
    call: &oxc_ast::ast::CallExpression<'_>,
    element: SymbolId,
) -> bool {
    let Expression::Identifier(callee) = call.callee.without_parentheses() else {
        return false;
    };
    if call.optional || resolve(scoping, callee).is_some() {
        return false;
    }
    let (callback, rest) = match (callee.name.as_str(), &call.arguments[..]) {
        ("setTimeout", [callback, rest @ ..]) if rest.len() <= 1 => (callback, rest),
        ("queueMicrotask" | "requestAnimationFrame", [callback]) => (callback, &[][..]),
        _ => return false,
    };
    let delay = rest.iter().all(|delay| {
        matches!(
            delay.as_expression().map(Expression::without_parentheses),
            Some(Expression::NumericLiteral(_))
        )
    });
    let Some(Expression::ArrowFunctionExpression(arrow)) = callback
        .as_expression()
        .map(Expression::without_parentheses)
    else {
        return false;
    };
    let only_focus = |expression: &Expression<'_>| {
        matches!(expression.without_parentheses(), Expression::CallExpression(call)
            if focuses(scoping, call, element))
    };
    delay
        && !arrow.r#async
        && arrow.params.items.is_empty()
        && arrow.params.rest.is_none()
        && match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => {
                !body.statements.is_empty()
                    && body.directives.is_empty()
                    && body.statements.iter().all(|statement| {
                        matches!(statement, Statement::ExpressionStatement(statement)
                            if only_focus(&statement.expression))
                    })
            }
            body => body.as_expression().is_some_and(only_focus),
        }
}

fn resolve(
    scoping: &Scoping,
    identifier: &oxc_ast::ast::IdentifierReference<'_>,
) -> Option<SymbolId> {
    scoping
        .get_reference(identifier.reference_id.get()?)
        .symbol_id()
}

/// Never written, and declared once (a later declarator's initializer writes a `var` with no
/// write reference).
fn unwritten(scoping: &Scoping, symbol: SymbolId) -> bool {
    scoping.symbol_redeclarations(symbol).is_empty()
        && !scoping
            .get_resolved_references(symbol)
            .any(|reference| reference.is_write())
}

/// The module's `let x;` and `var x;` declarators, outside TypeScript namespaces (whose members
/// another module may reassign).
struct Unset {
    namespaces: usize,
    found: FxHashSet<SymbolId>,
    objects: FxHashMap<SymbolId, Vec<String>>,
    /// The references read as the object of a static member.
    members: FxHashSet<ReferenceId>,
    /// A member named like one of [`FOCUS_METHODS`] is written on some receiver
    /// (`HTMLElement.prototype.focus = …`).
    focus_written: bool,
}

/// The element methods a `ref` may call ([`focuses`]).
const FOCUS_METHODS: [&str; 3] = ["focus", "blur", "select"];

impl<'a> Visit<'a> for Unset {
    fn visit_simple_assignment_target(
        &mut self,
        target: &oxc_ast::ast::SimpleAssignmentTarget<'a>,
    ) {
        if let Some(member) = target.as_member_expression()
            && member.static_property_name().is_none_or(|name| {
                name.as_str()
                    .is_none_or(|name| FOCUS_METHODS.contains(&name))
            })
        {
            self.focus_written = true;
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_ts_module_block(&mut self, block: &TSModuleBlock<'a>) {
        self.namespaces += 1;
        walk::walk_ts_module_block(self, block);
        self.namespaces -= 1;
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        // Not `declare let x;`, which another script defines.
        if self.namespaces == 0
            && !declaration.declare
            && matches!(
                declaration.kind,
                VariableDeclarationKind::Let | VariableDeclarationKind::Var
            )
        {
            for declarator in &declaration.declarations {
                if declarator.init.is_none()
                    && let BindingPattern::BindingIdentifier(binding) = &declarator.id
                    && let Some(symbol) = binding.symbol_id.get()
                {
                    self.found.insert(symbol);
                }
            }
        }
        if self.namespaces == 0
            && !declaration.declare
            && declaration.kind == VariableDeclarationKind::Const
        {
            for declarator in &declaration.declarations {
                if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                    && let Some(symbol) = binding.symbol_id.get()
                    && let Some(init) = &declarator.init
                    && let Expression::ObjectExpression(object) = crate::rules::unwrap_ts(init)
                    && let Some(keys) = plain_keys(object)
                {
                    self.objects.insert(symbol, keys);
                }
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(object) = &member.object
            && let Some(reference) = object.reference_id.get()
        {
            self.members.insert(reference);
        }
        walk::walk_static_member_expression(self, member);
    }
}

/// The keys of an object literal of plain data properties, each named by an identifier: no
/// spread, method, accessor, computed or quoted key, or `__proto__` (which sets the prototype).
fn plain_keys(object: &ObjectExpression<'_>) -> Option<Vec<String>> {
    object
        .properties
        .iter()
        .map(|property| match property {
            ObjectPropertyKind::ObjectProperty(property) => match &property.key {
                PropertyKey::StaticIdentifier(key) if key.name != "__proto__" => {
                    Some(key.name.to_string())
                }
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The JSX elements with a `ref` [`ref_answered`] does not answer.
struct Refs<'s, 'x, 'y> {
    cx: &'s CheckCx<'x, 'y>,
    scoping: &'s Scoping,
    bindings: &'s Bindings,
    found: Vec<Span>,
}

impl<'a> Visit<'a> for Refs<'_, '_, '_> {
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        let answered = element.opening_element.attributes.iter().all(|item| {
            let JSXAttributeItem::Attribute(attribute) = item else {
                return true;
            };
            if !matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "ref")
            {
                return true;
            }
            match &attribute.value {
                Some(JSXAttributeValue::ExpressionContainer(container)) => container
                    .expression
                    .as_expression()
                    .is_some_and(|value| ref_answered(self.scoping, self.bindings, value)),
                _ => false,
            }
        });
        // A spread whose keys the module spells, each an attribute's, holds no `ref` and no
        // content (`CheckCx::spreads_closed`).
        if !answered || !self.cx.spreads_closed(element, &[]) {
            self.found.push(element.span);
        }
        walk::walk_jsx_element(self, element);
    }
}

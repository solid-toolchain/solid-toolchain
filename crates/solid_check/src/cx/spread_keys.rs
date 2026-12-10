//! The keys a JSX spread may hold, where the module spells every one
//! ([`CheckCx::spread_keys`]).

use oxc_ast::ast::{
    ArrowFunctionBody, BindingPattern, Expression, JSXAttributeItem, JSXElement, LogicalOperator,
    ObjectPropertyKind, PropertyKey, Statement, UnaryOperator, VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::operator::BinaryOperator;
use oxc_syntax::symbol::SymbolId;

use crate::CheckCx;

/// How deep [`CheckCx::spread_keys`] follows calls of local arrows.
const MAX_DEPTH: usize = 4;

impl CheckCx<'_, '_> {
    /// Whether every spread of `element` holds only keys the module spells ([`CheckCx::spread_keys`])
    /// that write none of `sinks` nor anything that runs code or changes what the element is: each
    /// a lowercase attribute name (letters, digits, `-`: no property, no `prop:` or `on:`
    /// prefix), not an event handler's (`on…`), not `ref`, `children`, `is`, nor `spellcheck`,
    /// `contenteditable`, `draggable`, `role`, `type`, `readonly` or `disabled`, which the checks
    /// read; evaluating the spread runs no user code ([`CheckCx::spread_keys`]). Then the spread
    /// writes attributes the check does not read, the same at every update.
    /// `true` with no spread.
    pub(crate) fn spreads_closed(&self, element: &JSXElement<'_>, sinks: &[&str]) -> bool {
        element
            .opening_element
            .attributes
            .iter()
            .all(|item| match item {
                JSXAttributeItem::SpreadAttribute(spread) => {
                    self.spread_keys(&spread.argument).is_some_and(|keys| {
                        keys.iter().all(|key| {
                            !key.is_empty()
                                && key.bytes().all(|byte| {
                                    byte.is_ascii_lowercase()
                                        || byte.is_ascii_digit()
                                        || byte == b'-'
                                })
                                && !key.starts_with("on")
                                && !sinks.iter().any(|sink| sink.eq_ignore_ascii_case(key))
                                && !matches!(
                                    key.as_str(),
                                    "ref"
                                        | "children"
                                        | "is"
                                        | "spellcheck"
                                        | "contenteditable"
                                        | "draggable"
                                        | "role"
                                        | "type"
                                        | "readonly"
                                        | "disabled"
                                )
                        })
                    })
                }
                JSXAttributeItem::Attribute(_) => true,
            })
    }

    /// Whether every JSX element around `span` (its JSX ancestors, through any expression
    /// between them) has only spreads [`CheckCx::spreads_closed`] closes, or none: an
    /// ancestor's spread may hold content (`children`, `innerHTML`, `textContent`) that
    /// replaces what is written below it. One walk of the module on first use.
    pub(crate) fn spreads_around_closed(&self, span: oxc_span::Span) -> bool {
        struct Open<'s, 'x, 'y> {
            cx: &'s CheckCx<'x, 'y>,
            found: Vec<oxc_span::Span>,
        }
        impl<'a> Visit<'a> for Open<'_, '_, '_> {
            fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
                if !self.cx.spreads_closed(element, &[]) {
                    self.found.push(element.span);
                }
                walk::walk_jsx_element(self, element);
            }
        }
        let open = self.shared.open_spreads.get_or_init(|| {
            let mut walk = Open {
                cx: self,
                found: Vec::new(),
            };
            walk.visit_program(&self.module.program);
            walk.found
        });
        !open
            .iter()
            .take_while(|around| around.start < span.start)
            .any(|around| span.end <= around.end)
    }

    /// Every key `value`, a JSX spread's argument, may hold, where the module spells them all
    /// and evaluating the argument runs no user code ([`Self::runs_no_code`]: code run there
    /// may queue a write of anything, review lane-a, twins
    /// `solid_equiv::no_boolean_enumerated_attribute::LATE_WRITERS`):
    ///
    /// - an object literal of plain data properties (no spread, getter, setter, method,
    ///   computed key or `__proto__`), each holding a primitive ([`Self::primitive`]);
    /// - `c ? a : b` (either's), `c && a` (`a`'s: `c` falsy is a falsy primitive, which spreads
    ///   no key, the empty string included), `a || b` and `a ?? b` (both's), where `c` runs no
    ///   user code;
    /// - a call with no arguments of a `const` the module declares once, initialized with a
    ///   non-async arrow whose body (an expression, or a block of one `return`) is one of these.
    ///
    /// `None` where any part is something else (a parameter, an import, a call of anything
    /// else, `undefined` or a string, which a spread keys by its characters).
    pub(crate) fn spread_keys(&self, value: &Expression<'_>) -> Option<Vec<String>> {
        let mut keys = Vec::new();
        self.keys_of(value, &mut keys, 0)?;
        keys.sort_unstable();
        keys.dedup();
        Some(keys)
    }

    /// Whether `value` is a primitive the module writes: a literal (a template with no
    /// substitution), the global `undefined`, or a value the constants know as a primitive
    /// without relying on the realm's built-ins. Coercing it to text runs no user code.
    fn primitive(&self, value: &Expression<'_>) -> bool {
        let value = crate::rules::unwrap_ts(value).without_parentheses();
        // The constants fold `(f(), "s")`, `void f()` and `o.p = "s"` to a primitive, and each
        // runs code first.
        if !self.runs_no_code(value) {
            return false;
        }
        self.known_primitive(value)
    }

    /// Whether the constants know `value` as a primitive without the realm's built-ins.
    fn known_primitive(&self, value: &Expression<'_>) -> bool {
        let value = crate::rules::unwrap_ts(value).without_parentheses();
        match value {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => true,
            Expression::TemplateLiteral(template) => template.expressions.is_empty(),
            _ => {
                let values = self.values();
                !values.relies_on_builtins(value)
                    && matches!(
                        values.of(&self.facts.scoping, value),
                        solid_semantic::values::Value::Known(
                            solid_semantic::values::Const::Undefined
                                | solid_semantic::values::Const::Null
                                | solid_semantic::values::Const::Bool(_)
                                | solid_semantic::values::Const::Number(_)
                                | solid_semantic::values::Const::String(_)
                        )
                    )
            }
        }
    }

    /// Whether evaluating `value` runs no code but the engine's and Solid's: no call (but a
    /// proven plain signal's read, `s()`: [`solid_semantic::calls::Calls::kind`] known, not a
    /// derived signal's, which runs its function), no member read (a getter, a `Proxy`), no
    /// assignment (a setter), no conversion of a value not known as a primitive (`valueOf`,
    /// `toString`, `Symbol.toPrimitive`). Each part is one of:
    ///
    /// - a literal, a template with no substitution, a function or arrow expression (made,
    ///   not run);
    /// - a binding the module declares or imports (a read of a binding runs no code; a global's
    ///   may be a getter of the global object), or the global `undefined`, `NaN`, `Infinity`
    ///   where unshadowed (not writable, not configurable);
    /// - `!`, `typeof`, `void` of one (`typeof` and `!` convert nothing: ToBoolean runs no
    ///   code), or `-`, `+`, `~` of a known primitive;
    /// - `===`, `!==` of two, or any other binary operator (`in` and `instanceof` excepted:
    ///   a `Proxy`'s `has`, `Symbol.hasInstance`) of two known primitives;
    /// - `&&`, `||`, `??`, `?:` and `,` of these, every operand (taken or not).
    pub(crate) fn runs_no_code(&self, value: &Expression<'_>) -> bool {
        let value = crate::rules::unwrap_ts(value).without_parentheses();
        match value {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_) => true,
            Expression::TemplateLiteral(template) => template.expressions.is_empty(),
            Expression::Identifier(identifier) => {
                let scoping = &self.facts.scoping;
                match identifier
                    .reference_id
                    .get()
                    .and_then(|reference| scoping.get_reference(reference).symbol_id())
                {
                    Some(_) => true,
                    None => matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity"),
                }
            }
            Expression::UnaryExpression(unary) => match unary.operator {
                UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void => {
                    self.runs_no_code(&unary.argument)
                }
                UnaryOperator::UnaryNegation
                | UnaryOperator::UnaryPlus
                | UnaryOperator::BitwiseNot => {
                    self.runs_no_code(&unary.argument) && self.known_primitive(&unary.argument)
                }
                UnaryOperator::Delete => false,
            },
            Expression::BinaryExpression(binary) => {
                let both = self.runs_no_code(&binary.left) && self.runs_no_code(&binary.right);
                match binary.operator {
                    BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => both,
                    BinaryOperator::In | BinaryOperator::Instanceof => false,
                    _ => {
                        both && self.known_primitive(&binary.left)
                            && self.known_primitive(&binary.right)
                    }
                }
            }
            Expression::LogicalExpression(logical) => {
                self.runs_no_code(&logical.left) && self.runs_no_code(&logical.right)
            }
            Expression::ConditionalExpression(conditional) => {
                self.runs_no_code(&conditional.test)
                    && self.runs_no_code(&conditional.consequent)
                    && self.runs_no_code(&conditional.alternate)
            }
            Expression::SequenceExpression(sequence) => sequence
                .expressions
                .iter()
                .all(|expression| self.runs_no_code(expression)),
            Expression::CallExpression(call) => {
                // `s()`: a proven plain signal's accessor (`createSignal(value)`), whose read
                // runs Solid's code alone.
                if !call.arguments.is_empty() || call.optional {
                    return false;
                }
                let Expression::Identifier(callee) = call.callee.without_parentheses() else {
                    return false;
                };
                let scoping = &self.facts.scoping;
                callee
                    .reference_id
                    .get()
                    .and_then(|reference| scoping.get_reference(reference).symbol_id())
                    .is_some_and(|symbol| {
                        matches!(
                            self.calls().kind(symbol),
                            solid_semantic::calls::Kinded::Known(_)
                        )
                    })
            }
            _ => false,
        }
    }

    fn keys_of(&self, value: &Expression<'_>, keys: &mut Vec<String>, depth: usize) -> Option<()> {
        match crate::rules::unwrap_ts(value).without_parentheses() {
            Expression::ObjectExpression(object) => {
                for property in &object.properties {
                    let ObjectPropertyKind::ObjectProperty(property) = property else {
                        return None;
                    };
                    // A data property (an accessor or a method is another kind) holding a
                    // primitive: no object whose `toString`/`valueOf` the write's coercion
                    // runs (review-a B4: a `title` object queueing a write of `draggable`).
                    if !self.primitive(&property.value) {
                        return None;
                    }
                    let key = match &property.key {
                        PropertyKey::StaticIdentifier(identifier) => identifier.name.as_str(),
                        PropertyKey::StringLiteral(literal)
                        | PropertyKey::StaticStringLiteral(literal) => literal.value.as_str()?,
                        _ => return None,
                    };
                    if key == "__proto__" {
                        return None;
                    }
                    keys.push(key.to_owned());
                }
                Some(())
            }
            Expression::ConditionalExpression(conditional) => {
                if !self.runs_no_code(&conditional.test) {
                    return None;
                }
                self.keys_of(&conditional.consequent, keys, depth)?;
                self.keys_of(&conditional.alternate, keys, depth)
            }
            Expression::LogicalExpression(logical) => {
                // `c && a`: `c` falsy spreads as itself; only a falsy boolean, `null`,
                // `undefined`, `0`, `NaN` or `""` (none with a key) is: so `a`'s keys.
                if logical.operator == LogicalOperator::And {
                    if !self.runs_no_code(&logical.left) {
                        return None;
                    }
                } else {
                    self.keys_of(&logical.left, keys, depth)?;
                }
                self.keys_of(&logical.right, keys, depth)
            }
            Expression::CallExpression(call) => {
                if depth >= MAX_DEPTH || call.optional || !call.arguments.is_empty() {
                    return None;
                }
                let Expression::Identifier(callee) = call.callee.without_parentheses() else {
                    return None;
                };
                let scoping = &self.facts.scoping;
                let symbol = scoping
                    .get_reference(callee.reference_id.get()?)
                    .symbol_id()?;
                if !scoping.symbol_flags(symbol).is_const_variable()
                    || !scoping.symbol_redeclarations(symbol).is_empty()
                {
                    return None;
                }
                let mut find = Find {
                    cx: self,
                    symbol,
                    depth,
                    keys: Vec::new(),
                    found: None,
                };
                find.visit_program(&self.module.program);
                keys.extend(find.keys);
                find.found?
            }
            _ => None,
        }
    }
}

/// Reads the keys of the `const` declarator that binds `symbol`: its initializer, a non-async
/// arrow whose body is an expression or a block of one `return`.
struct Find<'c, 'x, 'y> {
    cx: &'c CheckCx<'x, 'y>,
    symbol: SymbolId,
    depth: usize,
    keys: Vec<String>,
    found: Option<Option<()>>,
}

impl<'a> Visit<'a> for Find<'_, '_, '_> {
    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let BindingPattern::BindingIdentifier(binding) = &declarator.id
            && binding.symbol_id.get() == Some(self.symbol)
        {
            self.found = Some(self.read(declarator.init.as_ref()));
            return;
        }
        walk::walk_variable_declarator(self, declarator);
    }
}

impl Find<'_, '_, '_> {
    fn read(&mut self, init: Option<&Expression<'_>>) -> Option<()> {
        let Expression::ArrowFunctionExpression(arrow) = init?.without_parentheses() else {
            return None;
        };
        if arrow.r#async {
            return None;
        }
        let body = match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => match body.statements.as_slice() {
                [Statement::ReturnStatement(statement)] if body.directives.is_empty() => {
                    statement.argument.as_ref()?
                }
                _ => return None,
            },
            body => body.as_expression()?,
        };
        self.cx.keys_of(body, &mut self.keys, self.depth + 1)
    }
}

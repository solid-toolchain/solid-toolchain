//! `solid/reactivity`, a narrow and precise subset of eslint-plugin-solid's `reactivity`: a
//! value read once in a component's body and then shown in JSX, where the compiler would have
//! tracked the read itself.
//!
//! Reported: a `const` at the top level of a component's body whose initializer is
//!
//! - a prop read: a member chain on the component's `props` parameter (`props.user.name`; no
//!   call, no computed member), or
//! - a signal or memo read: a call with no argument of a getter declared from Solid's
//!   `createSignal` (`const [count] = createSignal(0)`) or `createMemo`
//!   (`const total = createMemo(...)`),
//!
//! used as a whole value in a JSX attribute or child expression (not inside a function there,
//! not an event handler or a `ref`, not marked `/*@static*/`). A use that reads through it
//! (`node.kind`, `ctx.format()`) is not reported: the value may be a store or a props object,
//! whose members stay reactive however it was reached. The JSX is the compiler's tracked position
//! for that read: `{props.name}` is inserted in an effect, `title={count()}` written in one, a
//! component's `name={props.name}` passed as a getter. Through the `const`, the compiler sees an
//! identifier initialized once and inserts it once. Each such use is reported, with the fix
//! that reads the source there (`{name}` becomes `{props.name}`) when the root (`props`,
//! `count`) means the same binding at the use.
//!
//! Not reported (eslint-plugin-solid's conventions, and what cannot be decided here): names
//! and props spelled `initial*`, `default*` or `static[A-Z]*` (a one-time read on purpose),
//! `props.children` (resolved once on purpose, as `children()` does), `let` (reassigned
//! later), and uses outside JSX.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{Scoping, SymbolId};
use oxc_span::GetSpan;
use oxc_str::Ident;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::{Edit, Span, Suggestion};

use super::{Scopes, snapshot_name, unwrap_ts};
use crate::model::Imports;
use crate::{Check, CheckCx, ComponentFn, Visits};

pub struct Reactivity;

impl Check for Reactivity {
    fn rule(&self) -> &'static str {
        "solid/reactivity"
    }

    fn description(&self) -> &'static str {
        "a prop or signal read once in a component's body and shown in JSX, which then never updates"
    }

    fn visits(&self) -> Visits {
        Visits {
            components: true,
            ..Visits::default()
        }
    }

    fn component(&self, cx: &mut CheckCx<'_, '_>, component: ComponentFn<'_, '_>) {
        if !component.has_block() {
            return;
        }
        let found = Scan { cx: &*cx }.component(component);
        for (span, message, suggestion) in found {
            cx.report(span, message, suggestion.into_iter().collect());
        }
    }
}

type Found = Vec<(Span, String, Option<Suggestion>)>;

/// The getters `createSignal` and `createMemo` (imported from Solid) declare.
struct Getters(FxHashSet<SymbolId>);

impl Getters {
    fn find(cx: &CheckCx<'_, '_>) -> Self {
        struct Find<'s> {
            scoping: &'s Scoping,
            imports: &'s Imports,
            found: FxHashSet<SymbolId>,
        }
        impl Find<'_> {
            fn primitive(&self, init: &Expression<'_>) -> Option<&'static str> {
                let Expression::CallExpression(call) = unwrap_ts(init) else {
                    return None;
                };
                let Expression::Identifier(callee) = &call.callee else {
                    return None;
                };
                let symbol = self
                    .scoping
                    .get_reference(callee.reference_id.get()?)
                    .symbol_id()?;
                ["createSignal", "createMemo"]
                    .into_iter()
                    .find(|name| self.imports.is_solid(symbol, name))
            }
        }
        impl<'a> Visit<'a> for Find<'_> {
            fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
                if let Some(init) = &declarator.init {
                    match (self.primitive(init), &declarator.id) {
                        (Some("createSignal"), BindingPattern::ArrayPattern(pattern)) => {
                            if let Some(Some(BindingPattern::BindingIdentifier(getter))) =
                                pattern.elements.first()
                            {
                                self.found.extend(getter.symbol_id.get());
                            }
                        }
                        (Some("createMemo"), BindingPattern::BindingIdentifier(getter)) => {
                            self.found.extend(getter.symbol_id.get());
                        }
                        _ => {}
                    }
                }
                walk::walk_variable_declarator(self, declarator);
            }
        }
        let mut find = Find {
            scoping: &cx.facts.scoping,
            imports: cx.imports(),
            found: FxHashSet::default(),
        };
        if cx.source().contains("createSignal") || cx.source().contains("createMemo") {
            find.visit_program(&cx.module.program);
        }
        Self(find.found)
    }
}

/// A `const` holding a read made once.
struct Capture {
    name: String,
    /// The read as written (`props.name`, `count()`).
    read: String,
    /// The binding the read starts at, and its name.
    root: SymbolId,
    root_name: String,
    signal: bool,
}

struct Scan<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
}

impl<'a> Scan<'_, '_, 'a> {
    /// The uses of the component's captures in its JSX.
    fn component(&self, component: ComponentFn<'_, 'a>) -> Found {
        let captures = self.captures(component.params(), component.statements());
        if captures.is_empty() {
            return Vec::new();
        }
        let mut uses = Uses::new(self.cx, &captures);
        component.visit(&mut uses);
        uses.found
    }

    /// The module's signal and memo getters, found on the first capture that calls one.
    fn getters(&self) -> &FxHashSet<SymbolId> {
        let cx = self.cx;
        cx.shared.getters.get_or_init(|| Getters::find(cx).0)
    }

    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.cx
            .facts
            .scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()
    }

    /// The component's top-level `const`s that hold a read made once.
    fn captures(
        &self,
        params: &FormalParameters<'a>,
        statements: &[Statement<'a>],
    ) -> FxHashMap<SymbolId, Capture> {
        let scoping = &self.cx.facts.scoping;
        let props = match params.items.first() {
            Some(FormalParameter {
                pattern: BindingPattern::BindingIdentifier(props),
                ..
            }) if params.items.len() == 1 && params.rest.is_none() => props
                .symbol_id
                .get()
                // A reassigned `props` is not the props object any more.
                .filter(|symbol| {
                    !scoping
                        .get_resolved_references(*symbol)
                        .any(|reference| reference.is_write())
                }),
            _ => None,
        };
        let mut captures = FxHashMap::default();
        for statement in statements {
            let Statement::VariableDeclaration(declaration) = statement else {
                continue;
            };
            if declaration.kind != VariableDeclarationKind::Const {
                continue;
            }
            for declarator in &declaration.declarations {
                let (BindingPattern::BindingIdentifier(name), Some(init)) =
                    (&declarator.id, &declarator.init)
                else {
                    continue;
                };
                let Some(symbol) = name.symbol_id.get() else {
                    continue;
                };
                if snapshot_name(&name.name) {
                    continue;
                }
                let init = unwrap_ts(init);
                let capture = match init {
                    Expression::StaticMemberExpression(member) => props.and_then(|props| {
                        let (root, first) = member_chain(member)?;
                        (self.symbol(root) == Some(props)
                            && !snapshot_name(first)
                            && first != "children")
                            .then_some((root, false))
                    }),
                    Expression::CallExpression(call) if call.arguments.is_empty() => {
                        match &call.callee {
                            Expression::Identifier(callee)
                                if self
                                    .symbol(callee)
                                    .is_some_and(|symbol| self.getters().contains(&symbol)) =>
                            {
                                Some((&**callee, true))
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                };
                if let Some((root, signal)) = capture
                    && let Some(root_symbol) = self.symbol(root)
                {
                    captures.insert(
                        symbol,
                        Capture {
                            name: name.name.to_string(),
                            read: self.cx.text(init).to_owned(),
                            root: root_symbol,
                            root_name: root.name.to_string(),
                            signal,
                        },
                    );
                }
            }
        }
        captures
    }
}

/// `props.a.b`: the root identifier and the first member's name, when every link is a plain
/// static member.
fn member_chain<'b, 'a>(
    member: &'b StaticMemberExpression<'a>,
) -> Option<(&'b IdentifierReference<'a>, &'b str)> {
    let mut first = member.property.name.as_str();
    let mut object = &member.object;
    loop {
        match object {
            Expression::Identifier(root) => return Some((root, first)),
            Expression::StaticMemberExpression(inner) if !inner.optional => {
                first = inner.property.name.as_str();
                object = &inner.object;
            }
            _ => return None,
        }
    }
}

/// Where a use sits in the JSX expression being visited.
#[derive(Clone, Copy)]
struct Container {
    /// Functions entered inside the container's expression.
    functions: u32,
}

/// The uses of captures in a component's JSX.
struct Uses<'s, 'c, 'a> {
    cx: &'s CheckCx<'c, 'a>,
    captures: &'s FxHashMap<SymbolId, Capture>,
    scopes: Scopes,
    container: Option<Container>,
    shorthands: FxHashSet<Span>,
    found: Found,
}

impl<'s, 'c, 'a> Uses<'s, 'c, 'a> {
    fn new(cx: &'s CheckCx<'c, 'a>, captures: &'s FxHashMap<SymbolId, Capture>) -> Self {
        Self {
            cx,
            captures,
            scopes: Scopes::default(),
            container: None,
            shorthands: FxHashSet::default(),
            found: Vec::new(),
        }
    }

    fn capture(&self, identifier: &IdentifierReference<'_>) -> Option<&'s Capture> {
        let scoping = &self.cx.facts.scoping;
        let symbol = scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()?;
        self.captures.get(&symbol)
    }

    /// A JSX expression the compiler tracks, visited with `container` set.
    fn tracked(&mut self, expression: &Expression<'a>) {
        let marked = self
            .cx
            .facts
            .jsx()
            .get(expression.node_id())
            .is_some_and(|dynamic| dynamic.marked);
        let outer = self.container.replace(Container { functions: 0 });
        if marked {
            self.container = None;
        }
        self.visit_expression(expression);
        self.container = outer;
    }

    fn report(&mut self, span: Span, capture: &Capture, replacement: String) {
        let scoping = &self.cx.facts.scoping;
        let same_root = scoping.find_binding(
            self.scopes.current(),
            Ident::from(capture.root_name.as_str()),
        ) == Some(capture.root);
        let what = if capture.signal {
            "the signal's value"
        } else {
            "the prop's value"
        };
        let message = format!(
            "`{}` holds `{}`, {what} when the component ran: this JSX shows it once and never updates. Read `{}` here, where the compiler tracks it (or name it `initial{}` if a snapshot is meant)",
            capture.name,
            capture.read,
            capture.read,
            capitalized(&capture.name)
        );
        let suggestion = same_root.then(|| {
            Suggestion::new(
                format!("Read `{}` here", capture.read),
                vec![Edit::new(span, replacement)],
            )
        });
        self.found.push((span, message, suggestion));
    }
}

impl Uses<'_, '_, '_> {
    /// Whether `object` is a capture read through (`capture.member`, `capture()`): not
    /// reported, the value may be reactive itself.
    fn through_capture(&self, object: &Expression<'_>) -> bool {
        matches!(unwrap_ts(object), Expression::Identifier(identifier) if self.capture(identifier).is_some())
    }
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// An attribute whose value is not read in a tracked position: an event handler (`onClick`,
/// `on:click`) or a `ref`.
fn untracked_attribute(name: &JSXAttributeName<'_>) -> bool {
    match name {
        JSXAttributeName::Identifier(name) => {
            name.name == "ref"
                || name
                    .name
                    .strip_prefix("on")
                    .is_some_and(|rest| !rest.is_empty())
        }
        JSXAttributeName::NamespacedName(name) => {
            matches!(name.namespace.name.as_str(), "on" | "oncapture")
        }
    }
}

impl<'a> Visit<'a> for Uses<'_, '_, 'a> {
    fn enter_scope(
        &mut self,
        _: oxc_syntax::scope::ScopeFlags,
        scope: &std::cell::Cell<Option<oxc_syntax::scope::ScopeId>>,
    ) {
        self.scopes.enter(scope);
    }

    fn leave_scope(&mut self) {
        self.scopes.leave();
    }

    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        if let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
            && let Some(expression) = container.expression.as_expression()
        {
            if untracked_attribute(&attribute.name) {
                let outer = self.container.take();
                self.visit_expression(expression);
                self.container = outer;
            } else {
                self.tracked(expression);
            }
            return;
        }
        walk::walk_jsx_attribute(self, attribute);
    }

    fn visit_jsx_child(&mut self, child: &JSXChild<'a>) {
        if let JSXChild::ExpressionContainer(container) = child
            && let Some(expression) = container.expression.as_expression()
        {
            self.tracked(expression);
            return;
        }
        walk::walk_jsx_child(self, child);
    }

    fn visit_jsx_spread_attribute(&mut self, attribute: &JSXSpreadAttribute<'a>) {
        let outer = self.container.take();
        walk::walk_jsx_spread_attribute(self, attribute);
        self.container = outer;
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        if let Some(container) = &mut self.container {
            container.functions += 1;
        }
        walk::walk_function(self, function, flags);
        if let Some(container) = &mut self.container {
            container.functions -= 1;
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        if let Some(container) = &mut self.container {
            container.functions += 1;
        }
        walk::walk_arrow_function_expression(self, arrow);
        if let Some(container) = &mut self.container {
            container.functions -= 1;
        }
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if property.shorthand
            && self
                .container
                .is_some_and(|container| container.functions == 0)
            && let Expression::Identifier(value) = &property.value
            && let Some(capture) = self.capture(value)
        {
            self.shorthands.insert(value.span);
            let replacement = format!("{}: {}", value.name, capture.read);
            self.report(property.span, capture, replacement);
            return;
        }
        walk::walk_object_property(self, property);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        if !self.through_capture(&member.object) {
            walk::walk_static_member_expression(self, member);
        }
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        if !self.through_capture(&member.object) {
            self.visit_expression(&member.object);
        }
        self.visit_expression(&member.expression);
    }

    fn visit_private_field_expression(&mut self, member: &PrivateFieldExpression<'a>) {
        if !self.through_capture(&member.object) {
            walk::walk_private_field_expression(self, member);
        }
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if !self.through_capture(&call.callee) {
            self.visit_expression(&call.callee);
        }
        for argument in &call.arguments {
            self.visit_argument(argument);
        }
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if self
            .container
            .is_some_and(|container| container.functions == 0)
            && !self.shorthands.contains(&identifier.span)
            && let Some(capture) = self.capture(identifier)
        {
            let replacement = capture.read.clone();
            self.report(identifier.span(), capture, replacement);
        }
    }
}

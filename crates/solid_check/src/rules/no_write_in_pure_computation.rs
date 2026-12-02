//! `solid/no-write-in-pure-computation`: a signal's or a store's setter called directly in a
//! pure owned scope: `createMemo`'s compute function, the compute half of `createEffect` or
//! `createRenderEffect`, or a component's setup (eslint-plugin-solid's rule of the same name).
//! Solid 2.0.4's development build throws there (`REACTIVE_WRITE_IN_OWNED_SCOPE`: `setSignal`
//! and `storeSetter` reject a write while an owner that allows children runs, outside a ref
//! callback or a disposal): a pure scope that writes what it, or what reads it, depends on is an
//! update cycle.
//!
//! Decided only from the call-graph facts' confident core (`solid_semantic::calls`,
//! `CheckCx::calls`); anything they leave unknown is silent.
//!
//! - **The scope is proven.** A function literal given in place to a proven `createMemo` (its
//!   compute function, [`Role::Compute`]), or to a proven `createEffect` or `createRenderEffect`
//!   whose effect half is a function literal too (both written in place: the one-argument
//!   `createEffect` throws before computing, and Solid 1's `createEffect(fn, initialValue)` is
//!   TypeScript's error); or a component: a function rendered by a tag naming its own binding
//!   ([`Rendered::Written`]), that does not escape and that no site runs but those tags. In
//!   development every tag's `createComponent` runs the setup under a new root, whatever runs
//!   the tag. Not `createDeferred`, `createProjection` or a derived signal or store (no verified
//!   role), not an exported, passed, stored or directly called component.
//! - **The setter is proven.** The second element of the standard `const [x, setX] = …` tuple
//!   ([`PrimitiveCall::setter`]) of a proven `createStore` (`storeSetter` always guards; no
//!   option turns it off), or of a proven `createSignal` over a value that is provably not a
//!   function (a derived signal's setter is another function) with no options or an object
//!   literal of plain, statically named properties that does not set `ownedWrite` (an
//!   `ownedWrite: false` literal aside). Called directly by that name: no alias, member,
//!   parameter or import. Not `createOptimistic`'s or `createOptimisticStore`'s (not verified).
//! - **The write is reached in the scope** ([`Reach::Yes`]): the call is written in the scope's
//!   own body, which runs whenever execution reaches the call (`Calls::region`; an `async`
//!   function, a generator or a function in a derived class's constructor is never `Yes`). Not
//!   in a function it holds (an IIFE, `untrack`, a helper: never `Yes`; `runWithOwner(null, fn)`
//!   is `Yes` but runs with no owner, where a write is allowed), and not inside JSX the scope
//!   holds (the compiler defers it: a component's prop is a getter the child may read in a
//!   handler).
//! - **Not server code paths.** Nothing in a module that mentions `isServer` or
//!   `import.meta.env.SSR` (a write under such a guard runs only on the server, whose build
//!   never throws this error), nor in server-only code (`CheckCx::report`).
//!
//! **Cost.** A light walk first (a necessary condition: a call by name, directly in a function
//! given in place to an import of `createMemo`, `createEffect` or `createRenderEffect` or bound
//! to a capitalized name, of a name some `[…, set] = …` pattern binds); the call-graph facts are
//! built only in a module where it finds one, and only in a module importing `createSignal` or
//! `createStore` (or a Solid module as a namespace).
//!
//! Report only: where the write belongs (the initial value, a derivation, the effect half, a
//! handler) is the author's choice.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_kernel::Span;
use solid_semantic::calls::{
    Calls, FnId, FunctionKind, PrimitiveCall, Reach, Rendered, Role, SiteKind, SolidPrimitive,
};

use crate::{Check, CheckCx};

pub struct NoWriteInPureComputation;

impl Check for NoWriteInPureComputation {
    fn rule(&self) -> &'static str {
        "solid/no-write-in-pure-computation"
    }

    fn description(&self) -> &'static str {
        "a signal or store written in `createMemo`, the compute half of `createEffect`/`createRenderEffect`, or a component's setup: pure owned scopes, where Solid 2 throws"
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        if !imports_a_setter(cx) {
            return;
        }
        let source = cx.source();
        if source.contains("isServer") || source.contains("env.SSR") {
            return;
        }
        // A light walk first: the call-graph facts are built only where a tuple's setter is
        // called directly in a function that may be a scope (a necessary condition of a report).
        let mut walk = Walk {
            cx,
            scopes: FxHashSet::default(),
            frames: Vec::new(),
            tuples: FxHashSet::default(),
            plain_options: FxHashSet::default(),
            writes: Vec::new(),
            jsx: Vec::new(),
        };
        walk.visit_program(&cx.module.program);
        let Walk {
            tuples,
            plain_options,
            mut writes,
            mut jsx,
            ..
        } = walk;
        writes.retain(|(_, symbol)| tuples.contains(symbol));
        if writes.is_empty() {
            return;
        }
        let calls = cx.calls();
        if calls.opaque() {
            return;
        }
        let mut setters: FxHashMap<SymbolId, SolidPrimitive> = FxHashMap::default();
        for (node, call) in calls.primitive_calls() {
            let Some(setter) = call.setter.filter(|_| call.proven) else {
                continue;
            };
            let proven = match call.primitive {
                SolidPrimitive::CreateStore => true,
                SolidPrimitive::CreateSignal => {
                    call.value_first
                        && match call.arity {
                            Some(0 | 1) => true,
                            Some(2) => plain_options.contains(&node),
                            _ => false,
                        }
                }
                _ => false,
            };
            if proven {
                setters.insert(setter, call.primitive);
            }
        }
        if setters.is_empty() {
            return;
        }
        let contexts = contexts(calls);
        if contexts.is_empty() {
            return;
        }
        jsx.sort_unstable_by_key(|span| span.start);
        let region = calls.region(contexts.keys().copied());
        let mut reports = Vec::new();
        for (span, symbol) in writes {
            let Some(&primitive) = setters.get(&symbol) else {
                continue;
            };
            let function = calls.enclosing(span.start);
            let Some(&scope) = contexts.get(&function) else {
                continue;
            };
            if region.get(function) != Reach::Yes {
                continue;
            }
            // JSX the scope holds is deferred by the compiler.
            let scope_span = calls.get(function).span;
            if jsx.iter().any(|outer| {
                outer.start > scope_span.start && outer.start <= span.start && span.end <= outer.end
            }) {
                continue;
            }
            reports.push((span, message(cx, symbol, primitive, scope)));
        }
        for (span, message) in reports {
            cx.report(Span::new(span.start, span.end), message, Vec::new());
        }
    }
}

/// The module imports `createSignal` or `createStore` from Solid, or binds a Solid module as a
/// namespace.
fn imports_a_setter(cx: &CheckCx<'_, '_>) -> bool {
    cx.imports()
        .imports_solid(&["createSignal", "createStore", "*"])
}

/// A proven pure scope (see the module documentation).
#[derive(Clone, Copy)]
enum Scope {
    Compute(SolidPrimitive),
    Component,
}

/// The proven pure scopes, by function.
fn contexts(calls: &Calls) -> FxHashMap<FnId, Scope> {
    let mut contexts = FxHashMap::default();
    for (function, role, call) in calls.callbacks() {
        if role != Role::Compute {
            continue;
        }
        let Some(call) = calls.primitive(call).filter(|call| call.proven) else {
            continue;
        };
        let proven = match call.primitive {
            SolidPrimitive::CreateMemo => true,
            SolidPrimitive::CreateEffect | SolidPrimitive::CreateRenderEffect => {
                has_effect_half(call)
            }
            _ => false,
        };
        if proven {
            contexts.insert(function, Scope::Compute(call.primitive));
        }
    }
    for function in calls.functions() {
        if function.kind != FunctionKind::Function
            || function.rendered != Rendered::Written
            || function.escape.is_some()
        {
            continue;
        }
        let Some(id) = function.node.and_then(|node| calls.function(node)) else {
            continue;
        };
        if calls
            .sites(id)
            .iter()
            .all(|site| site.kind == SiteKind::Callback(Role::Render))
        {
            contexts.insert(id, Scope::Component);
        }
    }
    contexts
}

/// `createEffect(compute, effect)` with both function literals written in place.
fn has_effect_half(call: &PrimitiveCall) -> bool {
    call.callbacks.iter().any(|(index, _)| *index == 1)
}

fn message(cx: &CheckCx<'_, '_>, setter: SymbolId, of: SolidPrimitive, scope: Scope) -> String {
    let name = cx.facts.scoping.symbol_name(setter);
    let what = match of {
        SolidPrimitive::CreateStore => "store",
        _ => "signal",
    };
    match scope {
        Scope::Compute(SolidPrimitive::CreateMemo) => format!(
            "The {what} setter `{name}` is called inside `createMemo`'s compute function: a pure computation, where Solid 2 throws (REACTIVE_WRITE_IN_OWNED_SCOPE). Derive the value instead of storing it, or move the write to an effect half or an event handler"
        ),
        Scope::Compute(primitive) => format!(
            "The {what} setter `{name}` is called in the compute half of `{}`: it is tracked and must be pure, and Solid 2 throws there (REACTIVE_WRITE_IN_OWNED_SCOPE). Move the write into the effect half (the second argument)",
            primitive.name()
        ),
        Scope::Component => format!(
            "The {what} setter `{name}` is called during component setup: an owned scope, where Solid 2 throws (REACTIVE_WRITE_IN_OWNED_SCOPE). Initialize the state with the right value, or move the write into an effect half or an event handler"
        ),
    }
}

struct Walk<'w, 'c, 'a> {
    cx: &'w CheckCx<'c, 'a>,
    /// The function literals that may be scopes: a compute function given in place to an
    /// import of Solid's `createMemo`, `createEffect` or `createRenderEffect`, or a function
    /// bound to a capitalized name.
    scopes: FxHashSet<NodeId>,
    /// For each function the walk is in, whether it may be a scope.
    frames: Vec<bool>,
    /// The second element of every `[…, set] = call(…)` pattern.
    tuples: FxHashSet<SymbolId>,
    /// The two-argument calls whose options are a plain literal that leaves `ownedWrite` off.
    plain_options: FxHashSet<NodeId>,
    /// Calls by an identifier's name directly in a function that may be a scope, with the
    /// name's symbol.
    writes: Vec<(oxc_span::Span, SymbolId)>,
    /// The JSX elements and fragments.
    jsx: Vec<oxc_span::Span>,
}

impl Walk<'_, '_, '_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        self.cx
            .facts
            .scoping
            .get_reference(identifier.reference_id())
            .symbol_id()
    }

    /// The callee names one of Solid's compute primitives (by import, or a namespace's member).
    fn computes(&self, callee: &Expression<'_>) -> bool {
        const COMPUTES: [&str; 3] = ["createMemo", "createEffect", "createRenderEffect"];
        let imports = self.cx.imports();
        match callee.get_inner_expression() {
            Expression::Identifier(identifier) => self
                .symbol(identifier)
                .is_some_and(|symbol| COMPUTES.iter().any(|name| imports.is_solid(symbol, name))),
            Expression::StaticMemberExpression(member) => {
                COMPUTES.contains(&member.property.name.as_str())
                    && matches!(&member.object, Expression::Identifier(object)
                        if self.symbol(object).is_some_and(|symbol| imports.is_solid(symbol, "*")))
            }
            _ => false,
        }
    }

    fn enter(&mut self, node: NodeId) {
        let scope = self.scopes.contains(&node);
        self.frames.push(scope);
    }
}

/// A capitalized name, as Solid's compiler renders a tag as a component (an ASCII capital, `_`
/// or `$` first).
fn capitalized(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_uppercase() || first == '_' || first == '$')
}

/// The function literal `expression` is, parentheses aside.
fn literal(expression: &Expression<'_>) -> Option<NodeId> {
    match expression.without_parentheses() {
        Expression::FunctionExpression(function) => Some(function.node_id()),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
        _ => None,
    }
}

impl<'a> Visit<'a> for Walk<'_, '_, 'a> {
    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if self.frames.last() == Some(&true)
            && let Expression::Identifier(callee) = call.callee.get_inner_expression()
            && let Some(symbol) = self.symbol(callee)
        {
            self.writes.push((call.span, symbol));
        }
        if self.computes(&call.callee)
            && let Some(node) = call
                .arguments
                .first()
                .and_then(Argument::as_expression)
                .and_then(literal)
        {
            self.scopes.insert(node);
        }
        if call.arguments.len() == 2
            && call
                .arguments
                .get(1)
                .and_then(Argument::as_expression)
                .is_some_and(plain_options)
        {
            self.plain_options.insert(call.node_id());
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        match &declarator.id {
            BindingPattern::ArrayPattern(pattern) => {
                if let Some(Some(BindingPattern::BindingIdentifier(setter))) =
                    pattern.elements.get(1)
                    && let Some(symbol) = setter.symbol_id.get()
                {
                    self.tuples.insert(symbol);
                }
            }
            BindingPattern::BindingIdentifier(name) if capitalized(&name.name) => {
                if let Some(node) = declarator.init.as_ref().and_then(literal) {
                    self.scopes.insert(node);
                }
            }
            _ => {}
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        if function.is_declaration() && function.id.as_ref().is_some_and(|id| capitalized(&id.name))
        {
            self.scopes.insert(function.node_id());
        }
        self.enter(function.node_id());
        walk::walk_function(self, function, flags);
        self.frames.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.enter(arrow.node_id());
        walk::walk_arrow_function_expression(self, arrow);
        self.frames.pop();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.jsx.push(element.span);
        walk::walk_jsx_element(self, element);
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.jsx.push(fragment.span);
        walk::walk_jsx_fragment(self, fragment);
    }
}

/// An object literal of plain properties with static names (no spread, getter, setter,
/// key computed from anything but a string literal, or `__proto__`) that does not set `ownedWrite`, unless to the literal `false`.
fn plain_options(options: &Expression<'_>) -> bool {
    let Expression::ObjectExpression(object) = options.get_inner_expression() else {
        return false;
    };
    object.properties.iter().all(|property| {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return false;
        };
        if property.kind != PropertyKind::Init {
            return false;
        }
        // A computed key other than a string literal may name anything.
        let Some(name) = super::static_key(&property.key) else {
            return false;
        };
        match name {
            "__proto__" => false,
            "ownedWrite" => matches!(
                property.value.get_inner_expression(),
                Expression::BooleanLiteral(value) if !value.value
            ),
            _ => true,
        }
    })
}

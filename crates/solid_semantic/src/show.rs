//! `<Show>` lowering (`lowerShow`): which `<Show>` elements legacy rewrites, before the JSX
//! transform, into the ternary they render (`shared/lower_show.rs`), where, and from what.
//!
//! `<Show when={w} fallback={f}>children</Show>` becomes `w ? <>children</> : f` (`void 0` for
//! a missing part), written where the element stands:
//!
//! - [`ShowForm::Container`]: a child of a native element or a fragment, as `{ternary}`;
//! - [`ShowForm::Fragment`]: the sole child of a component, as `<>{ternary}</>`;
//! - [`ShowForm::Expression`]: an expression outside any JSX expression container, as
//!   `<>{ternary}</>`.
//!
//! A callback child (`{u => <b>{u().name}</b>}`) lowers to its body, each `u()` read as `when`,
//! when legacy's `callback_lowerable` holds ([`ShowCallback`]).
//!
//! Anywhere else (inside an expression container or an attribute, a component's non-sole
//! child), and for a `<Show>` with a spread, another attribute, `keyed`, a `when` that is not an
//! expression, a child that could be a function, or a callback legacy does not lower, it stays
//! a component. The decisions are
//! syntactic plus the import a tag resolves to; the rewrite of inner elements never changes an
//! outer one's.

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeFlags;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::{Dynamic, JsxFacts};

/// The runtime modules a `Show` import is lowered from, besides the configured one.
const SOLID_SOURCES: [&str; 2] = ["solid-js", "@solidjs/web"];

/// Where a lowered `<Show>` stands, which decides how its ternary is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowForm {
    Container,
    Fragment,
    Expression,
}

/// What a lowered `<Show>` renders when `when` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowChildren {
    /// No significant child: `void 0`.
    Empty,
    /// Its children, in a fragment.
    Jsx,
    /// A callback child (`{u => <b>{u().name}</b>}`) legacy lowers to its body, each `u()` read
    /// as a copy of `when` ([`ShowFacts::callback`]).
    Callback,
}

/// What a lowered `<Show>`'s callback child becomes: its body, with the parameter's reads
/// replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShowCallback {
    /// The body, a JSX element or fragment: the ternary's consequent.
    pub body: NodeId,
    /// The child container's expression (the arrow, as written).
    pub container: NodeId,
    /// The arrow, and the last node of its subtree: node ids are pre-order, so the arrow holds
    /// exactly the nodes from `arrow` to `end` (a walk replacing an enclosing callback's reads
    /// skips an arrow whose range holds none of them).
    pub arrow: NodeId,
    pub end: NodeId,
    /// Each `u()` call, read as a copy of `when`.
    pub calls: Vec<NodeId>,
    /// Each bare read of the parameter, which becomes `() => { return when; }`.
    pub bare: Vec<NodeId>,
    /// Every bare read is the whole value of a component's prop (not `ref` or `children`, not
    /// on a lowered `<Show>`), where the arrow is a static prop as the identifier is.
    pub bare_props: bool,
    /// Every `u()` sits where its shape decides nothing: the object of a member, an argument,
    /// an operand of a binary operator, a template literal's expression, a component prop's
    /// whole value (not `ref` or `children`, not on a lowered `<Show>`).
    pub neutral: bool,
}

/// A `fallback` value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallback {
    /// An expression container's expression.
    Expression(NodeId),
    /// A JSX element or fragment written as the attribute value.
    Jsx(NodeId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowLowering {
    pub form: ShowForm,
    /// The `when` expression.
    pub when: NodeId,
    pub fallback: Option<Fallback>,
    pub children: ShowChildren,
}

/// The `<Show>` elements legacy lowers, by element node.
#[derive(Debug, Default)]
pub struct ShowFacts {
    lowered: FxHashMap<NodeId, ShowLowering>,
    callbacks: FxHashMap<NodeId, ShowCallback>,
    /// The `<Show>` elements at a place legacy lowers, that lower but for these attributes
    /// (spans: a spread, `keyed`, any attribute besides `when` and `fallback`).
    blocked: FxHashMap<NodeId, Vec<oxc_span::Span>>,
    /// The `<Show>` elements at a place legacy lowers whose `when` or `fallback` attributes
    /// keep it a component as written (a repeated one, a string or empty value): removing one
    /// of them may lower it, which is decided only by checking the edited element again.
    undecided: rustc_hash::FxHashSet<NodeId>,
}

impl ShowFacts {
    pub fn get(&self, element: NodeId) -> Option<&ShowLowering> {
        self.lowered.get(&element)
    }

    /// The attributes that alone keep a `<Show>` a component (it stands where legacy lowers
    /// and lowers without them); `None` when it lowers, or when something else keeps it a
    /// component.
    pub fn blockers(&self, element: NodeId) -> Option<&[oxc_span::Span]> {
        self.blocked.get(&element).map(Vec::as_slice)
    }

    /// Every lowered `<Show>`, by element, in no order.
    pub fn lowered_elements(&self) -> impl Iterator<Item = (NodeId, &ShowLowering)> + '_ {
        self.lowered
            .iter()
            .map(|(node, lowering)| (*node, lowering))
    }

    /// Every `<Show>` only its attributes keep a component ([`ShowFacts::blockers`]), in no
    /// order.
    pub fn blocked_elements(&self) -> impl Iterator<Item = (NodeId, &[oxc_span::Span])> + '_ {
        self.blocked
            .iter()
            .map(|(node, blockers)| (*node, blockers.as_slice()))
    }

    /// Whether `<Show>` `element` lowers once its attribute `attribute` (span; named `name`)
    /// is removed (`lowerShow`'s verdict on the edit): a lowered one stays lowered without its
    /// `fallback` and not without its `when`; a component lowers when that attribute is the
    /// only one that kept it one. `None` when its `when`/`fallback` attributes already keep it
    /// a component as written (repeated, or a value with no expression): the edit has to be
    /// checked again.
    pub fn lowered_without(
        &self,
        element: NodeId,
        attribute: oxc_span::Span,
        name: &str,
    ) -> Option<bool> {
        if self.lowered.contains_key(&element) {
            return Some(name != "when");
        }
        if self.undecided.contains(&element) {
            return None;
        }
        Some(self.blockers(element) == Some(&[attribute][..]))
    }

    /// The callback child of a lowered `<Show>`.
    pub fn callback(&self, element: NodeId) -> Option<&ShowCallback> {
        self.callbacks.get(&element)
    }

    /// The lowered callbacks, by their child container's expression (the arrow).
    pub fn callback_containers(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.callbacks.values().map(|callback| callback.container)
    }

    /// Each `u()` of a lowered callback, with the `when` it reads as.
    pub fn substitutions(&self) -> impl Iterator<Item = (NodeId, NodeId)> + '_ {
        self.callbacks.iter().flat_map(move |(show, callback)| {
            let when = self.lowered[show].when;
            callback.calls.iter().map(move |&call| (call, when))
        })
    }

    /// Each bare read of a lowered callback's parameter.
    pub fn bare_reads(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.callbacks
            .values()
            .flat_map(|callback| callback.bare.iter().copied())
    }

    pub fn is_empty(&self) -> bool {
        self.lowered.is_empty()
    }

    pub fn len(&self) -> usize {
        self.lowered.len()
    }

    /// The facts `lowerShow` would compute on `module` with its runtime module `module_name`,
    /// whatever the analysis options say: what a check asks of a `<Show>` it would edit, since
    /// `lowerShow` is on by default in production and the same source builds both ways. The
    /// same analysis as a lowering compile's (one walk of the module).
    pub fn as_if_lowered(
        module: &solid_syntax::Module<'_>,
        scoping: &Scoping,
        module_name: &str,
        built_ins: &[String],
        static_marker: &str,
    ) -> ShowFacts {
        analyze(
            module,
            module.is_tsrx() || module.source().contains("Show"),
            scoping,
            module_name,
            built_ins,
            static_marker,
        )
    }

    /// The names whose import from the configured runtime module changes a verdict: a `Show`
    /// tag, and the primitives a lowered callback's `when` may read through (`Reads`). A host
    /// that does not know that module cannot answer for a module that imports any of them from
    /// a module other than [`ShowFacts::SOLID_SOURCES`]: it may be the configured one.
    pub const RUNTIME_NAMES: [&'static str; 6] = [
        "Show",
        "createMemo",
        "createSignal",
        "createProjection",
        "createStore",
        "createOptimisticStore",
    ];

    /// The modules a `Show` is lowered from whatever the configured runtime.
    pub const SOLID_SOURCES: [&'static str; 2] = SOLID_SOURCES;
}

pub(crate) fn analyze(
    module: &solid_syntax::Module<'_>,
    spelled: bool,
    scoping: &Scoping,
    module_name: &str,
    built_ins: &[String],
    static_marker: &str,
) -> ShowFacts {
    let program = &module.program;
    let imports = solid_imports(program, module_name);
    let mut collector = Collector {
        program,
        scoping,
        shows: imports
            .iter()
            .filter(|(_, name)| *name == "Show")
            .map(|(symbol, _)| *symbol)
            .collect(),
        imports,
        // An unbound `<Show>` is spelled in the source (`spelled`, or the tree holds generated
        // ones).
        builtin: built_ins.iter().any(|built_in| built_in == "Show") && spelled,
        reads: std::cell::OnceCell::new(),
        params: std::cell::OnceCell::new(),
        marker: module
            .has_marker(static_marker)
            .then_some((module, static_marker)),
        context: vec![Context::Statement],
        facts: ShowFacts::default(),
    };
    if !collector.shows.is_empty() || collector.builtin {
        collector.visit_program(program);
    }
    collector.facts
}

/// The value imports from the runtime: local symbol, imported name.
fn solid_imports<'a>(program: &Program<'a>, module_name: &str) -> Vec<(SymbolId, &'a str)> {
    let mut imports = Vec::new();
    for statement in &program.body {
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        if import.import_kind.is_type() {
            continue;
        }
        let Some(source) = import.source.value.as_str() else {
            continue;
        };
        if !SOLID_SOURCES.contains(&source) && source != module_name {
            continue;
        }
        for specifier in import.specifiers.iter().flatten() {
            if let ImportDeclarationSpecifier::ImportSpecifier(specifier) = specifier
                && !specifier.import_kind.is_type()
                && let Some(symbol) = specifier.local.symbol_id.get()
            {
                imports.push((symbol, specifier.imported.name().as_str()));
            }
        }
    }
    imports
}

/// The bindings a copy of `when` reads the same as the original: `const` signal and memo
/// getters, and `const` stores, never written.
#[derive(Default)]
struct Reads {
    accessors: FxHashSet<SymbolId>,
    stores: FxHashSet<SymbolId>,
}

impl Reads {
    fn collect(program: &Program<'_>, scoping: &Scoping, imports: &[(SymbolId, &str)]) -> Self {
        struct Find<'s, 'i> {
            scoping: &'s Scoping,
            imports: &'i [(SymbolId, &'i str)],
            reads: Reads,
        }
        impl<'a> Visit<'a> for Find<'_, '_> {
            fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
                solid_kernel::work::tick();
            }

            fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
                if declaration.kind == VariableDeclarationKind::Const {
                    for declarator in &declaration.declarations {
                        self.declarator(declarator);
                    }
                }
                walk::walk_variable_declaration(self, declaration);
            }
        }
        impl Find<'_, '_> {
            fn declarator(&mut self, declarator: &VariableDeclarator<'_>) {
                let Some(Expression::CallExpression(call)) = declarator.init.as_ref().map(unwrap)
                else {
                    return;
                };
                let Expression::Identifier(callee) = &call.callee else {
                    return;
                };
                let Some(factory) = resolve(self.scoping, callee).and_then(|symbol| {
                    self.imports
                        .iter()
                        .find(|(import, _)| *import == symbol)
                        .map(|(_, name)| *name)
                }) else {
                    return;
                };
                let single = || match &declarator.id {
                    BindingPattern::BindingIdentifier(id) => id.symbol_id.get(),
                    _ => None,
                };
                let first = || match &declarator.id {
                    BindingPattern::ArrayPattern(array) => match array.elements.first() {
                        Some(Some(BindingPattern::BindingIdentifier(id))) => id.symbol_id.get(),
                        _ => None,
                    },
                    _ => None,
                };
                let (symbol, store) = match factory {
                    "createMemo" => (single(), false),
                    "createSignal" => (first(), false),
                    "createProjection" => (single(), true),
                    "createStore" | "createOptimisticStore" => (first(), true),
                    _ => (None, false),
                };
                if let Some(symbol) = symbol
                    && !self.scoping.symbol_is_mutated(symbol)
                {
                    if store {
                        self.reads.stores.insert(symbol);
                    } else {
                        self.reads.accessors.insert(symbol);
                    }
                }
            }
        }
        let mut find = Find {
            scoping,
            imports,
            reads: Reads::default(),
        };
        find.visit_program(program);
        find.reads
    }
}

fn resolve(scoping: &Scoping, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
    identifier
        .reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    /// Directly inside a JSX expression container or attribute (no function between).
    JsxExpression,
    Statement,
}

struct Collector<'s, 'p> {
    program: &'s Program<'p>,
    scoping: &'s Scoping,
    shows: FxHashSet<SymbolId>,
    imports: Vec<(SymbolId, &'p str)>,
    /// `Show` is a built-in, so an unbound `<Show>` is the runtime's.
    builtin: bool,
    /// Collected when the first callback child is met.
    reads: std::cell::OnceCell<Reads>,
    /// Collected when the first callback child is checked: every arrow's bindings and every
    /// symbol's reads, from one walk of the module.
    params: std::cell::OnceCell<Params<'p>>,
    /// The module and its static marker, when a comment reads it.
    marker: Option<(&'s solid_syntax::Module<'p>, &'s str)>,
    context: Vec<Context>,
    facts: ShowFacts,
}

/// Whitespace text with a line break, or an empty container.
fn is_insignificant(child: &JSXChild<'_>) -> bool {
    match child {
        JSXChild::Text(text) => {
            text.value.chars().all(char::is_whitespace) && text.value.contains('\n')
        }
        JSXChild::ExpressionContainer(container) => {
            matches!(container.expression, JSXExpression::EmptyExpression(_))
        }
        _ => false,
    }
}

fn is_intrinsic(name: &JSXElementName<'_>) -> bool {
    match name {
        JSXElementName::Identifier(identifier) => identifier
            .name
            .starts_with(|c: char| c.is_ascii_lowercase()),
        JSXElementName::NamespacedName(_) => true,
        _ => false,
    }
}

fn unwrap<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            _ => return expression,
        }
    }
}

/// An expression whose value can never be a function.
fn is_never_function(expression: &Expression<'_>) -> bool {
    match expression {
        Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::RegExpLiteral(_)
        | Expression::StringLiteral(_)
        | Expression::TemplateLiteral(_)
        | Expression::JSXElement(_)
        | Expression::JSXFragment(_)
        | Expression::BinaryExpression(_)
        | Expression::UnaryExpression(_)
        | Expression::UpdateExpression(_) => true,
        Expression::ParenthesizedExpression(inner) => is_never_function(&inner.expression),
        Expression::ConditionalExpression(conditional) => {
            is_never_function(&conditional.consequent) && is_never_function(&conditional.alternate)
        }
        Expression::LogicalExpression(logical) => {
            is_never_function(&logical.left) && is_never_function(&logical.right)
        }
        _ => false,
    }
}

impl<'p> Collector<'_, 'p> {
    fn reads(&self) -> &Reads {
        self.reads
            .get_or_init(|| Reads::collect(self.program, self.scoping, &self.imports))
    }

    fn params(&self) -> &Params<'p> {
        self.params
            .get_or_init(|| Params::collect(self.program, self.scoping))
    }

    fn is_show(&self, element: &JSXElement<'_>) -> bool {
        let JSXElementName::IdentifierReference(identifier) = &element.opening_element.name else {
            return false;
        };
        let symbol = identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
        match symbol {
            Some(symbol) => self.shows.contains(&symbol),
            None => identifier.name == "Show" && self.builtin,
        }
    }

    /// Legacy's `ternary` checks: the parts, when the element lowers.
    fn parts(&mut self, element: &JSXElement<'_>, form: ShowForm) -> Option<ShowLowering> {
        if !self.is_show(element) {
            return None;
        }
        // A static marker before the element would mark the ternary, which would then read
        // `when` once: the component keeps reading it, as written.
        if self
            .marker
            .is_some_and(|(module, marker)| module.is_marked(element.span.start, marker))
        {
            return None;
        }
        let mut when = None;
        let mut fallback = None;
        // The attributes that alone keep it a component: removing every one of them (and
        // nothing else) would lower it.
        let mut blockers = Vec::new();
        for item in &element.opening_element.attributes {
            let attribute = match item {
                JSXAttributeItem::Attribute(attribute) => attribute,
                JSXAttributeItem::SpreadAttribute(spread) => {
                    blockers.push(spread.span);
                    continue;
                }
            };
            let JSXAttributeName::Identifier(name) = &attribute.name else {
                blockers.push(attribute.span);
                continue;
            };
            if !matches!(name.name.as_str(), "when" | "fallback") {
                blockers.push(attribute.span);
                continue;
            }
            // A `when` or `fallback` that keeps it a component as written: whether removing
            // an attribute lowers it is not decided here.
            let undecided = |facts: &mut ShowFacts| {
                facts.undecided.insert(element.node_id());
                None
            };
            let value = match &attribute.value {
                Some(JSXAttributeValue::ExpressionContainer(container)) => {
                    match container.expression.as_expression() {
                        Some(expression) => Some(expression.node_id()),
                        None => return undecided(&mut self.facts),
                    }
                }
                Some(JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_)) => None,
                _ => return undecided(&mut self.facts),
            };
            match name.name.as_str() {
                "when" => {
                    if when.is_some() {
                        return undecided(&mut self.facts);
                    }
                    // `when=<x />` has no expression to test.
                    when = Some(value);
                }
                _ => {
                    if fallback.is_some() {
                        return undecided(&mut self.facts);
                    }
                    fallback = Some(match (&attribute.value, value) {
                        (_, Some(expression)) => Fallback::Expression(expression),
                        (Some(JSXAttributeValue::Element(element)), None) => {
                            Fallback::Jsx(element.node_id())
                        }
                        (Some(JSXAttributeValue::Fragment(fragment)), None) => {
                            Fallback::Jsx(fragment.node_id())
                        }
                        _ => return undecided(&mut self.facts),
                    });
                }
            }
        }
        let when = when??;
        let significant: Vec<&JSXChild<'_>> = element
            .children
            .iter()
            .filter(|child| !is_insignificant(child))
            .collect();
        let sole = match significant.as_slice() {
            [JSXChild::ExpressionContainer(container)] => {
                container.expression.as_expression().map(unwrap)
            }
            _ => None,
        };
        let mut callback = None;
        let children = match sole {
            Some(Expression::ArrowFunctionExpression(arrow)) => {
                let when_expression = attribute_expression(element, "when")?;
                callback = Some(self.callback(arrow, when_expression)?);
                ShowChildren::Callback
            }
            Some(Expression::FunctionExpression(_)) => return None,
            Some(expression) if !is_never_function(expression) => return None,
            _ => {
                let function_child = significant.iter().any(|child| {
                    matches!(child, JSXChild::ExpressionContainer(container)
                        if matches!(
                            container.expression.as_expression().map(unwrap),
                            Some(Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_))
                        ))
                });
                if function_child {
                    return None;
                }
                if significant.is_empty() {
                    ShowChildren::Empty
                } else {
                    ShowChildren::Jsx
                }
            }
        };
        if !blockers.is_empty() {
            self.facts.blocked.insert(element.node_id(), blockers);
            return None;
        }
        if let Some(mut callback) = callback {
            callback.container = significant
                .iter()
                .find_map(|child| match child {
                    JSXChild::ExpressionContainer(container) => container
                        .expression
                        .as_expression()
                        .map(|value| value.node_id()),
                    _ => None,
                })
                .expect("the callback's container");
            self.facts.callbacks.insert(element.node_id(), callback);
        }
        Some(ShowLowering {
            form,
            when,
            fallback,
            children,
        })
    }

    /// Legacy's `callback_lowerable`: one plain identifier parameter, never written, read only
    /// as `u()` or as a value; a JSX body; a `when` read twice the same; no name `when` reads
    /// declared by the callback. `None` keeps the component.
    fn callback(
        &self,
        arrow: &ArrowFunctionExpression<'_>,
        when: &Expression<'_>,
    ) -> Option<ShowCallback> {
        // Each answer below is read from `Params`, collected in one walk of the module: a walk
        // of the arrow per callback walked every nested callback again for each one around it,
        // Θ(depth²) (FACTS2 §5 debt 3).
        if arrow.r#async || arrow.params.items.len() != 1 || arrow.params.rest.is_some() {
            return None;
        }
        let param = &arrow.params.items[0];
        let BindingPattern::BindingIdentifier(id) = &param.pattern else {
            return None;
        };
        if param.initializer.is_some() {
            return None;
        }
        let symbol = id.symbol_id.get()?;
        if self.scoping.symbol_is_mutated(symbol) {
            return None;
        }
        let body = match &arrow.body {
            ArrowFunctionBody::FunctionBody(_) => return None,
            body => unwrap(body.as_expression()?),
        };
        let body_start = oxc_span::GetSpan::span(body).start;
        let body = match body {
            Expression::JSXElement(element) => element.node_id(),
            Expression::JSXFragment(fragment) => fragment.node_id(),
            _ => return None,
        };
        if !self.is_plain_read(when) {
            return None;
        }
        let mut names = Names::default();
        names.visit_expression(when);
        let params = self.params();
        if names.0.iter().any(|name| params.declares(arrow, name)) {
            return None;
        }
        let reads = params.reads(symbol, &self.facts.lowered)?;
        let found = reads.calls.len() + reads.bare.len();
        if found != self.scoping.get_resolved_reference_ids(symbol).len() {
            return None;
        }
        // The component is kept where lowering would change what the callback reads: a bare
        // read of the parameter anywhere but as a component prop's whole value (it would be
        // `() => when`, a new function each time), a `u()` whose shape decides something
        // unless `when` has that shape (a getter call), and a static marker before `when` or
        // the body (the ternary would track what the marker keeps static).
        let call_shaped = matches!(when, Expression::CallExpression(call)
            if call.arguments.is_empty() && matches!(call.callee, Expression::Identifier(_)));
        let marked = |start: u32| {
            self.marker
                .is_some_and(|(module, marker)| module.is_marked(start, marker))
        };
        if !reads.bare_props
            || !call_shaped && !reads.neutral
            || marked(oxc_span::GetSpan::span(when).start)
            || marked(body_start)
        {
            return None;
        }
        let end = params.end(arrow)?;
        Some(ShowCallback {
            body,
            // Set by the caller, which knows the container.
            container: body,
            arrow: arrow.node_id(),
            end,
            calls: reads.calls,
            bare: reads.bare,
            bare_props: reads.bare_props,
            neutral: reads.neutral,
        })
    }

    /// A member chain (or plain read) rooted at a store.
    fn store_rooted(&self, object: &Expression<'_>) -> bool {
        match unwrap(object) {
            Expression::Identifier(identifier) => resolve(self.scoping, identifier)
                .is_some_and(|symbol| self.reads().stores.contains(&symbol)),
            object @ (Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::ChainExpression(_)) => self.is_plain_read(object),
            _ => false,
        }
    }

    /// Whether reading an expression again gives the same value with nothing run in between.
    fn is_plain_read(&self, expression: &Expression<'_>) -> bool {
        match expression {
            Expression::Identifier(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::StringLiteral(_) => true,
            Expression::TemplateLiteral(template) => template.expressions.is_empty(),
            Expression::ParenthesizedExpression(inner) => self.is_plain_read(&inner.expression),
            Expression::TSAsExpression(inner) => self.is_plain_read(&inner.expression),
            Expression::TSSatisfiesExpression(inner) => self.is_plain_read(&inner.expression),
            Expression::TSNonNullExpression(inner) => self.is_plain_read(&inner.expression),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => self.store_rooted(&member.object),
                ChainElement::ComputedMemberExpression(member) => {
                    self.store_rooted(&member.object) && self.is_plain_read(&member.expression)
                }
                _ => false,
            },
            Expression::StaticMemberExpression(member) => self.store_rooted(&member.object),
            Expression::ComputedMemberExpression(member) => {
                self.store_rooted(&member.object) && self.is_plain_read(&member.expression)
            }
            Expression::CallExpression(call) => {
                call.arguments.is_empty()
                    && !call.optional
                    && matches!(&call.callee, Expression::Identifier(callee)
                        if resolve(self.scoping, callee)
                            .is_some_and(|symbol| self.reads().accessors.contains(&symbol)))
            }
            Expression::UnaryExpression(unary) => {
                unary.operator != UnaryOperator::Delete && self.is_plain_read(&unary.argument)
            }
            Expression::BinaryExpression(binary) => {
                self.is_plain_read(&binary.left) && self.is_plain_read(&binary.right)
            }
            Expression::LogicalExpression(logical) => {
                self.is_plain_read(&logical.left) && self.is_plain_read(&logical.right)
            }
            Expression::ConditionalExpression(conditional) => {
                self.is_plain_read(&conditional.test)
                    && self.is_plain_read(&conditional.consequent)
                    && self.is_plain_read(&conditional.alternate)
            }
            _ => false,
        }
    }

    fn lower_children(&mut self, children: &[JSXChild<'_>], form: ShowForm) {
        for child in children {
            if let JSXChild::Element(element) = child
                && let Some(lowering) = self.parts(element, form)
            {
                self.facts.lowered.insert(element.node_id(), lowering);
            }
        }
    }
}

/// The expression of attribute `name`.
fn attribute_expression<'b, 'a>(
    element: &'b JSXElement<'a>,
    name: &str,
) -> Option<&'b Expression<'a>> {
    element.opening_element.attributes.iter().find_map(|item| {
        let JSXAttributeItem::Attribute(attribute) = item else {
            return None;
        };
        match (&attribute.name, &attribute.value) {
            (
                JSXAttributeName::Identifier(identifier),
                Some(JSXAttributeValue::ExpressionContainer(container)),
            ) if identifier.name == name => container.expression.as_expression(),
            _ => None,
        }
    })
}

/// Every name an expression reads.
#[derive(Default)]
struct Names<'a>(FxHashSet<&'a str>);

impl<'a> Visit<'a> for Names<'a> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        self.0.insert(identifier.name.as_str());
    }
}

/// The parameter's reads (legacy's `RefCounter`): `u()` calls and bare reads in expression
/// position; any other (a shorthand property, an optional call) is bad. Notes whether each
/// `u()` sits where its shape decides nothing.
struct ParamReads {
    calls: Vec<NodeId>,
    bare: Vec<NodeId>,
    bare_props: bool,
    neutral: bool,
}

/// An arrow's bindings, as a slice of the module's in visit order, and its subtree's last node.
#[derive(Clone, Copy)]
struct ArrowRange {
    bindings: (u32, u32),
    end: NodeId,
}

/// One read of a symbol, as the parameter check counts it.
struct ParamRead {
    node: NodeId,
    /// `u()` (else a bare read `u`).
    call: bool,
    /// The innermost expression around it is a member, a call, `new`, a binary operator, a
    /// template literal or an optional chain (a `u()` there decides nothing by its shape).
    neutral: bool,
    /// It is the whole value of an attribute (not `ref` or `children`) of this element, and
    /// whether the element is intrinsic: on a component (an element neither intrinsic nor a
    /// lowered `<Show>`) it is a static prop.
    prop_of: Option<(NodeId, bool)>,
}

/// What the callback check asks of an arrow and its parameter, for every arrow and symbol of
/// the module, from one walk: the names each arrow declares (bindings in visit order, each
/// arrow a slice of them), and each symbol's reads (a parameter's are all in its arrow).
struct Params<'a> {
    /// Each binding name's positions in the module's bindings, in visit order.
    bindings: FxHashMap<&'a str, Vec<u32>>,
    /// Each arrow's slice of the module's bindings (its own included), and the last node of
    /// its subtree.
    arrows: FxHashMap<NodeId, ArrowRange>,
    /// Each symbol's reads, in visit order.
    reads: FxHashMap<SymbolId, Vec<ParamRead>>,
    /// The symbols read as a shorthand property or called through an optional chain.
    bad: FxHashSet<SymbolId>,
}

impl<'a> Params<'a> {
    fn collect(program: &Program<'a>, scoping: &Scoping) -> Self {
        let mut walk = ParamWalk {
            scoping,
            params: Params {
                bindings: FxHashMap::default(),
                arrows: FxHashMap::default(),
                reads: FxHashMap::default(),
                bad: FxHashSet::default(),
            },
            count: 0,
            last: NodeId::DUMMY,
            parents: Vec::new(),
            elements: Vec::new(),
            prop_read: None,
            prop_call: None,
        };
        walk.visit_program(program);
        #[cfg(debug_assertions)]
        {
            // The claim the emitters' walks rely on (`CallbackReads::skips`): an arrow's
            // subtree is exactly the nodes from its own id to its `end`. Both bounds, against a
            // walk that skips nothing: no node inside an arrow has an id below the arrow's (a
            // node inserted after the scoping build, or a `DUMMY`, would let `skips` drop a
            // substitution silently), and the arrow's last node is its `end`.
            struct Check<'p> {
                params: &'p Params<'p>,
                last: NodeId,
                arrows: Vec<NodeId>,
            }
            impl<'a> Visit<'a> for Check<'_> {
                fn enter_node(&mut self, kind: AstKind<'a>) {
                    let id = kind.node_id();
                    if let Some(&arrow) = self.arrows.last() {
                        debug_assert!(
                            id != NodeId::DUMMY && id >= arrow,
                            "a node inside an arrow has an id below the arrow's: {id:?} < {arrow:?}"
                        );
                    }
                    self.last = self.last.max(id);
                }
                fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
                    self.arrows.push(arrow.node_id());
                    walk::walk_arrow_function_expression(self, arrow);
                    self.arrows.pop();
                    debug_assert_eq!(
                        self.params
                            .arrows
                            .get(&arrow.node_id())
                            .map(|range| range.end),
                        Some(self.last),
                        "the arrow's last node"
                    );
                }
            }
            Check {
                params: &walk.params,
                last: NodeId::DUMMY,
                arrows: Vec::new(),
            }
            .visit_program(program);
        }
        walk.params
    }

    /// Whether `arrow` (its parameters included) declares `name`.
    fn declares(&self, arrow: &ArrowFunctionExpression<'_>, name: &str) -> bool {
        let (
            Some(&ArrowRange {
                bindings: (start, end),
                ..
            }),
            Some(positions),
        ) = (self.arrows.get(&arrow.node_id()), self.bindings.get(name))
        else {
            return false;
        };
        let first = positions.partition_point(|&position| position < start);
        positions.get(first).is_some_and(|&position| position < end)
    }

    /// The last node of `arrow`'s subtree.
    fn end(&self, arrow: &ArrowFunctionExpression<'_>) -> Option<NodeId> {
        Some(self.arrows.get(&arrow.node_id())?.end)
    }

    /// `symbol`'s reads, with `lowered` the `<Show>` elements lowered so far (every one inside
    /// the callback); `None` when one is bad.
    fn reads(
        &self,
        symbol: SymbolId,
        lowered: &FxHashMap<NodeId, ShowLowering>,
    ) -> Option<ParamReads> {
        if self.bad.contains(&symbol) {
            return None;
        }
        let mut reads = ParamReads {
            calls: Vec::new(),
            bare: Vec::new(),
            bare_props: true,
            neutral: true,
        };
        for read in self.reads.get(&symbol).into_iter().flatten() {
            let prop = read
                .prop_of
                .is_some_and(|(element, intrinsic)| !intrinsic && !lowered.contains_key(&element));
            if read.call {
                reads.calls.push(read.node);
                if !read.neutral && !prop {
                    reads.neutral = false;
                }
            } else {
                reads.bare.push(read.node);
                if !prop {
                    reads.bare_props = false;
                }
            }
        }
        Some(reads)
    }
}

/// The walk [`Params`] is collected in: the parameter check's walk of one callback
/// (`RefCounter`), for every symbol at once, also numbering the bindings.
struct ParamWalk<'s, 'a> {
    scoping: &'s Scoping,
    params: Params<'a>,
    /// Bindings met so far.
    count: u32,
    /// The greatest node id met so far: the walk is in pre-order, as the ids are.
    last: NodeId,
    /// Whether the expression being visited is in a neutral position, innermost last.
    parents: Vec<bool>,
    /// Each element being visited and whether it is intrinsic, innermost last.
    elements: Vec<(NodeId, bool)>,
    /// The expression that is an attribute's whole value, while it is visited, and the
    /// attribute's element.
    prop_read: Option<(NodeId, (NodeId, bool))>,
    /// The `u()` call that is an attribute's whole value, while it is visited.
    prop_call: Option<(NodeId, (NodeId, bool))>,
}

impl ParamWalk<'_, '_> {
    fn symbol(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        match expression {
            Expression::Identifier(identifier) => resolve(self.scoping, identifier),
            _ => None,
        }
    }

    fn met(&mut self, node: NodeId) {
        self.last = self.last.max(node);
    }

    fn read(&mut self, symbol: SymbolId, read: ParamRead) {
        self.params.reads.entry(symbol).or_default().push(read);
    }

    fn prop_of(prop: Option<(NodeId, (NodeId, bool))>, node: NodeId) -> Option<(NodeId, bool)> {
        prop.and_then(|(value, element)| (value == node).then_some(element))
    }
}

impl<'a> Visit<'a> for ParamWalk<'_, 'a> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        solid_kernel::work::tick();
        self.met(kind.node_id());
    }

    fn visit_binding_identifier(&mut self, identifier: &BindingIdentifier<'a>) {
        self.met(identifier.node_id());
        self.params
            .bindings
            .entry(identifier.name.as_str())
            .or_default()
            .push(self.count);
        self.count += 1;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let start = self.count;
        walk::walk_arrow_function_expression(self, arrow);
        self.params.arrows.insert(
            arrow.node_id(),
            ArrowRange {
                bindings: (start, self.count),
                end: self.last,
            },
        );
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if property.shorthand
            && let Some(symbol) = self.symbol(&property.value)
        {
            self.params.bad.insert(symbol);
        }
        walk::walk_object_property(self, property);
    }

    fn visit_chain_expression(&mut self, chain: &ChainExpression<'a>) {
        if let ChainElement::CallExpression(call) = &chain.expression
            && let Some(symbol) = self.symbol(&call.callee)
        {
            self.params.bad.insert(symbol);
        }
        // `u()?.x`: the call is the member's object.
        self.parents.push(true);
        walk::walk_chain_expression(self, chain);
        self.parents.pop();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.elements.push((
            element.node_id(),
            is_intrinsic(&element.opening_element.name),
        ));
        walk::walk_jsx_element(self, element);
        self.elements.pop();
    }

    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        if let Some(&element) = self.elements.last()
            && let JSXAttributeName::Identifier(name) = &attribute.name
            && !matches!(name.name.as_str(), "ref" | "children")
            && let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
            && let Some(value) = container.expression.as_expression()
        {
            if let Expression::Identifier(_) = value {
                self.prop_read = Some((value.node_id(), element));
            }
            if let Expression::CallExpression(call) = value
                && call.arguments.is_empty()
                && !call.optional
                && let Expression::Identifier(_) = &call.callee
            {
                self.prop_call = Some((call.node_id(), element));
            }
        }
        walk::walk_jsx_attribute(self, attribute);
        self.prop_read = None;
        self.prop_call = None;
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        if let Some(symbol) = self.symbol(expression) {
            let node = expression.node_id();
            // Not walked: the reference is a node of its own.
            self.met(node);
            let prop_of = Self::prop_of(self.prop_read, node);
            self.read(
                symbol,
                ParamRead {
                    node,
                    call: false,
                    neutral: false,
                    prop_of,
                },
            );
            return;
        }
        if let Expression::CallExpression(call) = expression
            && call.arguments.is_empty()
            && !call.optional
            && let Some(symbol) = self.symbol(&call.callee)
        {
            // Legacy counts the callee as a read of its own.
            let node = call.node_id();
            // Not walked: the call and its callee are nodes of their own.
            self.met(call.callee.node_id());
            let prop_of = Self::prop_of(self.prop_call, node);
            let neutral = self.parents.last().copied().unwrap_or(false);
            self.read(
                symbol,
                ParamRead {
                    node,
                    call: true,
                    neutral,
                    prop_of,
                },
            );
            // Type arguments read nothing, but may declare names (`u<(x) => void>()`).
            if let Some(arguments) = &call.type_arguments {
                self.visit_ts_type_parameter_instantiation(arguments);
            }
            return;
        }
        let neutral = matches!(
            expression,
            Expression::StaticMemberExpression(_)
                | Expression::ComputedMemberExpression(_)
                | Expression::CallExpression(_)
                | Expression::NewExpression(_)
                | Expression::BinaryExpression(_)
                | Expression::TemplateLiteral(_)
        );
        self.parents.push(neutral);
        walk::walk_expression(self, expression);
        self.parents.pop();
    }
}

impl<'a> Visit<'a> for Collector<'_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.context.push(Context::Statement);
        walk::walk_jsx_element(self, element);
        self.context.pop();
        let significant = element
            .children
            .iter()
            .filter(|child| !is_insignificant(child))
            .count();
        let form = if is_intrinsic(&element.opening_element.name) {
            Some(ShowForm::Container)
        } else if significant == 1 {
            Some(ShowForm::Fragment)
        } else {
            None
        };
        if let Some(form) = form {
            self.lower_children(&element.children, form);
        }
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.context.push(Context::Statement);
        walk::walk_jsx_fragment(self, fragment);
        self.context.pop();
        self.lower_children(&fragment.children, ShowForm::Container);
    }

    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        self.context.push(Context::JsxExpression);
        walk::walk_jsx_expression_container(self, container);
        self.context.pop();
    }

    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        self.context.push(Context::JsxExpression);
        walk::walk_jsx_attribute(self, attribute);
        self.context.pop();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: ScopeFlags) {
        self.context.push(Context::Statement);
        walk::walk_function(self, function, flags);
        self.context.pop();
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.context.push(Context::Statement);
        walk::walk_arrow_function_expression(self, arrow);
        self.context.pop();
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        walk::walk_expression(self, expression);
        if self.context.last() == Some(&Context::JsxExpression) {
            return;
        }
        if let Expression::JSXElement(element) = expression
            && let Some(lowering) = self.parts(element, ShowForm::Expression)
        {
            self.facts.lowered.insert(element.node_id(), lowering);
        }
    }
}

/// How the nodes `lowerShow` produces for one `<Show>` classify.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowDynamics {
    /// The ternary.
    pub ternary: Dynamic,
    /// `<>children</>`, the consequent.
    pub body: Option<Dynamic>,
    /// `<>{ternary}</>`, around the ternary in the fragment and expression forms.
    pub wrapper: Option<Dynamic>,
    /// The consequent reads something reactive, tags checked (what decides the memo).
    pub consequent: bool,
}

/// The classification of a lowered `<Show>`'s generated nodes, from the facts of its parts:
/// what legacy answers about the nodes it built. `None` when a part is unclassified.
pub fn dynamics(
    jsx: &JsxFacts,
    element: &JSXElement<'_>,
    lowering: &ShowLowering,
) -> Option<ShowDynamics> {
    let mut with_tags = false;
    let mut without_tags = false;
    let mut add = |(with, without): (bool, bool)| {
        with_tags |= with;
        without_tags |= without;
    };
    add(contribution(jsx, attribute_expression(element, "when")?)?);
    if let Some(fallback) = lowering.fallback {
        add(match fallback {
            Fallback::Expression(_) => {
                contribution(jsx, attribute_expression(element, "fallback")?)?
            }
            // A nested element is opaque.
            Fallback::Jsx(_) => (true, false),
        });
    }
    let mut consequent = false;
    let body = match lowering.children {
        ShowChildren::Jsx => {
            // Asked about directly, a fragment with children is dynamic with tags checked;
            // without, its children decide (a nested element or fragment contributes nothing).
            let mut without = false;
            for child in &element.children {
                without |= match child {
                    JSXChild::ExpressionContainer(container) => {
                        jsx.get(container.node_id())?.without_tags
                    }
                    JSXChild::Spread(spread) => jsx.get(spread.node_id())?.without_tags,
                    JSXChild::Text(_) | JSXChild::Element(_) | JSXChild::Fragment(_) => false,
                };
            }
            // As the ternary's branch it is opaque.
            add((true, false));
            consequent = true;
            Some(Dynamic {
                with_tags: true,
                without_tags: without,
                marked: false,
                has_jsx: true,
                opens_marked: false,
            })
        }
        // A callback lowers to its body, an element or fragment: opaque as a branch.
        ShowChildren::Callback => {
            let node = match callback_body(element)? {
                CallbackBody::Element(body) => {
                    add((true, false));
                    body.node_id()
                }
                CallbackBody::Fragment(body) => {
                    add((!body.children.is_empty(), false));
                    body.node_id()
                }
            };
            consequent = jsx.get(node)?.with_tags;
            None
        }
        ShowChildren::Empty => None,
    };
    let ternary = Dynamic {
        with_tags,
        without_tags,
        marked: false,
        has_jsx: true,
        opens_marked: false,
    };
    let wrapper = (lowering.form != ShowForm::Container).then_some(Dynamic {
        with_tags: true,
        without_tags,
        marked: false,
        has_jsx: true,
        opens_marked: false,
    });
    Some(ShowDynamics {
        ternary,
        body,
        wrapper,
        consequent,
    })
}

/// A callback child's body.
#[derive(Clone, Copy)]
pub enum CallbackBody<'b, 'a> {
    Element(&'b JSXElement<'a>),
    Fragment(&'b JSXFragment<'a>),
}

/// The body of a `<Show>`'s callback child, through parentheses and TypeScript wrappers.
pub fn callback_body<'b, 'a>(element: &'b JSXElement<'a>) -> Option<CallbackBody<'b, 'a>> {
    let arrow = element.children.iter().find_map(|child| match child {
        JSXChild::ExpressionContainer(container) => {
            match container.expression.as_expression()?.without_parentheses() {
                Expression::ArrowFunctionExpression(arrow) => Some(arrow),
                expression => match unwrap(expression) {
                    Expression::ArrowFunctionExpression(arrow) => Some(arrow),
                    _ => None,
                },
            }
        }
        _ => None,
    })?;
    match unwrap(arrow.get_expression()?) {
        Expression::JSXElement(element) => Some(CallbackBody::Element(element)),
        Expression::JSXFragment(fragment) => Some(CallbackBody::Fragment(fragment)),
        _ => None,
    }
}

/// What an expression contributes to the classification of the node holding it: its own
/// answer, except that nested JSX is opaque and a member is dynamic even off a namespace
/// import (static only when asked about directly).
fn contribution(jsx: &JsxFacts, expression: &Expression<'_>) -> Option<(bool, bool)> {
    Some(match expression {
        Expression::JSXElement(_) => (true, false),
        Expression::JSXFragment(fragment) => (!fragment.children.is_empty(), false),
        Expression::StaticMemberExpression(_)
        | Expression::ComputedMemberExpression(_)
        | Expression::PrivateFieldExpression(_) => (true, true),
        _ => {
            let dynamic = jsx.get(expression.node_id())?;
            (dynamic.with_tags, dynamic.without_tags)
        }
    })
}

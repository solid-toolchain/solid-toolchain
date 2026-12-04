//! Component-shaped functions: the functions eslint-plugin-solid treats as components, by their
//! shape. Computed from the tree alone, on demand (no `Needs` flag: the JSX transform does not
//! read it, so a compile never computes it).
//!
//! The lint rules (`solid_check`: which functions `components-return-once`, `no-destructure` and
//! `reactivity` look at) and the public facts API (`solid_compile::facts`,
//! `Analysis::component_shapes`: an editor's "component" hover) read the same set.
//!
//! **Not the refresh pass's components.** The refresh pass registers another set
//! ([`crate::refresh`], D4 `components`, D8 `component`): top-level only, a capitalized binding
//! name, at most one parameter, not async or a generator, JSX or not (it also registers
//! `createContext()` results and rendered call results). This set is the lint rules' definition
//! (eslint-plugin-solid's): any depth, JSX of its own required. Neither holds the other: an
//! anonymous `export default (props, ref) => <div />` or `HOC(() => <div />)` is shaped like a
//! component and not registered; `function Plain() { return 1; }` is registered and not shaped
//! like one. Each stays what its consumer needs; neither is derived from the other.
//!
//! **One walk.** [`Finder`] decides on the events of a walk (`enter_node`/`leave_node`), so a
//! consumer that walks the tree anyway drives it from its own walk instead of walking again:
//! the lint rules' shared walk, the facts API's table walk. [`ComponentShapes::find`] is the
//! same finder in a walk of its own.
//!
//! **Uses decide first.** The shape rule guesses from names and positions. Where the call graph
//! sees how a function is used ([`crate::calls::FunctionUse`], [`crate::calls::Calls::function_use`]), that
//! decides instead ([`Finder::leave_used`], [`ComponentShapes::find_used`]):
//!
//! - rendered by a proven Solid render site (a tag naming its binding, `<o.k />` of a followed
//!   `const` object, `component={…}` of a proven `Dynamic`, a proven `createComponent`): a
//!   component, whatever its name or position (`const rows = { item: (props) => <li /> }`
//!   rendered as `<rows.item />`);
//! - every use seen and none a render (called directly with fresh arguments, or a row renderer
//!   given to `.map`, a proven `<For>`/`<Repeat>`, a proven `mapArray`): not a component
//!   (`function Row({ label })` used only as `items().map(Row)`);
//! - anything else (exported, passed elsewhere, stored, unused, an opaque module): the shape
//!   rule, unchanged.
//!
//! Removing a function needs every use visible (silence is the safe direction); adding one needs
//! a proven render. Both still need JSX of the function's own.
//!
//! **Server-only code** is not excluded here: a component only a server function renders is
//! still shaped like one. [`crate::server::ServerOnly`] says which code runs only on the server,
//! and the rules report nothing there.

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashSet;

use crate::calls::{Calls as CallGraph, FunctionUse};
use crate::jsx::JsxFacts;

/// The component-shaped functions of a module, eslint-plugin-solid's rule: a function (a
/// declaration, an expression or an arrow) that holds JSX of its own (not only in nested
/// functions), and that is not
///
/// - named with a lowercase initial (its declaration's or its declarator's name: `renderRow`,
///   or the key of the object literal property it is the value of: `{ control: () => <b /> }`;
///   a named function expression's own PascalCase name keeps it a candidate). Such a property
///   stays a candidate where it may be handed to code that renders it: its key names a
///   component (`component`, `errorComponent`: it contains `component`, in any case), or its
///   object literal is passed directly to a call (`createFileRoute(…)({ errorComponent: … })`,
///   which a router renders as a component),
/// - a render prop (directly in a JSX expression container: `{item => <li />}`),
/// - a callback (an argument of a call whose callee is not a PascalCase identifier:
///   `items.map(item => <li />)`, `createMemo(() => <div />)`; `HOC(() => <div />)` stays a
///   component), or the callee of a call (an IIFE, `{(() => { ... })()}`),
/// - a method, getter or setter of a class or an object literal, or a class field's value
///   (eslint-plugin-solid counts these; nothing renders them as components).
#[derive(Debug, Default)]
pub struct ComponentShapes {
    /// The `Function` and `ArrowFunctionExpression` nodes.
    functions: FxHashSet<NodeId>,
    /// Their spans, in the order the functions end (inner before outer).
    spans: Vec<Span>,
}

impl ComponentShapes {
    /// The component-shaped functions of `program` (its scopes built: the functions carry
    /// node ids), in a walk of their own ([`Finder`] decides in a caller's walk).
    pub fn find(program: &Program<'_>) -> Self {
        struct Walk {
            finder: Finder,
            found: ComponentShapes,
        }
        impl<'a> Visit<'a> for Walk {
            fn enter_node(&mut self, kind: AstKind<'a>) {
                solid_kernel::work::tick();
                self.finder.enter(kind);
            }
            fn leave_node(&mut self, kind: AstKind<'a>) {
                if self.finder.leave(kind) {
                    self.found.functions.insert(kind.node_id());
                    self.found.spans.push(kind.span());
                }
            }
        }
        let mut walk = Walk {
            finder: Finder::default(),
            found: Self::default(),
        };
        walk.visit_program(program);
        walk.found
    }

    /// The functions of `program` that are components by their uses where `calls` (built on
    /// this tree) decides, and by their shape elsewhere ([`Finder::leave_used`]): the set the
    /// lint rules read.
    pub fn find_used(program: &Program<'_>, calls: &CallGraph) -> Self {
        struct Walk<'c> {
            finder: Finder,
            calls: &'c CallGraph,
            found: ComponentShapes,
        }
        impl<'a> Visit<'a> for Walk<'_> {
            fn enter_node(&mut self, kind: AstKind<'a>) {
                solid_kernel::work::tick();
                self.finder.enter(kind);
            }
            fn leave_node(&mut self, kind: AstKind<'a>) {
                let calls = self.calls;
                if self
                    .finder
                    .leave_used(kind, |node| calls.function_use(node))
                {
                    self.found.functions.insert(kind.node_id());
                    self.found.spans.push(kind.span());
                }
            }
        }
        let mut walk = Walk {
            finder: Finder::default(),
            calls,
            found: Self::default(),
        };
        walk.visit_program(program);
        walk.found
    }

    /// Whether the function `node` (a `Function` or an `ArrowFunctionExpression`) is
    /// component-shaped.
    pub fn contains(&self, node: NodeId) -> bool {
        self.functions.contains(&node)
    }

    /// The component-shaped functions' spans, inner functions before the functions holding
    /// them.
    pub fn spans(&self) -> &[Span] {
        &self.spans
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }
}

/// Whether the module imports, from Solid, what can render a function by its binding: `Dynamic`
/// or `createComponent` (a named import, or a namespace import of `solid-js` or `@solidjs/web`).
/// Only a prefilter ([`Shape::possible`]): the call graph proves each render. Linear in the
/// imports: a consumer asks it once per module.
pub fn renderers(imports: &crate::imports::Imports) -> bool {
    imports.iter().any(|(_, import)| {
        matches!(&*import.source, "solid-js" | "@solidjs/web")
            && (import.is_namespace()
                || matches!(import.imported.as_str(), "Dynamic" | "createComponent"))
    })
}

/// [`ComponentShapes`]' decision, driven by a caller's walk of the whole program: [`Finder::enter`]
/// from its `enter_node`, [`Finder::leave`] from its `leave_node` (a walk that skips a subtree
/// must skip it for both). `leave` answers for each function as it is left, after its body:
/// inner functions first. Only the nodes [`Finder::reads`] matter: a walk may hand it just
/// those (entering each before its children, leaving each function after its body).
#[derive(Default)]
pub struct Finder {
    /// The context of each function directly under a node entered and not entered itself yet,
    /// by the function's id: a node's children are entered after it, so this stays short and
    /// the function looked for is near the top.
    contexts: Vec<(NodeId, Parent)>,
    frames: Vec<Frame>,
    /// The properties (`key: value`) of the object literals passed directly to a call, not
    /// entered yet: a lowercase key there does not make the value a helper.
    passed: FxHashSet<NodeId>,
}

/// The context a function is found in, from its parent node.
#[derive(Clone, Copy)]
enum Parent {
    /// A declarator binding a name with a lowercase initial.
    LowercaseName,
    /// An object literal's property whose key (written, not computed) has a lowercase initial.
    LowercaseKey,
    JsxContainer,
    /// A class member or an object method, getter or setter.
    Member,
    /// An argument of a call: whether the callee is a PascalCase identifier.
    Argument {
        pascal: bool,
    },
    /// The callee of a call (an IIFE).
    Callee,
}

struct Frame {
    shape: Shape,
    has_jsx: bool,
}

/// What the shape rule says of a function with JSX of its own ([`Finder::leave_shape`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A candidate: a component, unless its uses show none renders it.
    Candidate,
    /// Excluded by a lowercase name only (its declarator's or its own, or `key`: its object
    /// literal key's): a component only when its uses show a proven render. A lowercase binding's
    /// own tag is an element (`<row />`), so only `<Dynamic component>` and `createComponent`
    /// can render it ([`renderers`]); a key's member tag can (`<rows.item />`).
    Named { key: bool },
    /// Excluded by its position (a render prop, a callback, an IIFE, a method or a class
    /// field): nothing names it, so no use of a binding can show it rendered.
    Excluded,
}

impl Shape {
    /// Whether a function of this shape may be a component, whatever its uses: what a consumer
    /// checks before asking the uses ([`Shape::decide`]). `renderers`: the module imports what
    /// can render a function by its binding ([`renderers`]).
    pub fn possible(self, renderers: bool) -> bool {
        match self {
            Shape::Candidate | Shape::Named { key: true } => true,
            Shape::Named { key: false } => renderers,
            Shape::Excluded => false,
        }
    }

    /// The component list's answer: the uses first ([`FunctionUse::component`]), then the shape.
    ///
    /// The proof obligations are [`FunctionUse`]'s: a function leaves the set only when every
    /// use is seen and none renders it, and joins it only when a proven Solid render site
    /// renders it. An undecided use keeps the shape rule.
    pub fn decide(self, used: FunctionUse) -> bool {
        match self {
            Shape::Excluded => false,
            Shape::Candidate | Shape::Named { .. } => {
                used.component().unwrap_or(self == Shape::Candidate)
            }
        }
    }
}

fn lowercase(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_lowercase())
}

fn pascal(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_uppercase())
}

/// Whether `name` contains `component` in any case (`errorComponent`, `COMPONENT`), with no
/// allocation.
fn names_component(name: &str) -> bool {
    name.as_bytes()
        .windows(b"component".len())
        .any(|window| window.eq_ignore_ascii_case(b"component"))
}

/// `expression` without parentheses and type assertions.
fn without_types<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

/// The node id of `expression` when it is a function.
fn function_node(expression: &Expression<'_>) -> Option<NodeId> {
    match expression {
        Expression::FunctionExpression(function) => Some(function.node_id()),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
        _ => None,
    }
}

impl Finder {
    /// Whether the finder reads `kind`: functions and arrows, JSX elements and fragments,
    /// declarators, calls, JSX expression containers, methods, class fields, object methods and
    /// object properties. [`Finder::enter`] and [`Finder::leave`] ignore every other node.
    pub fn reads(kind: AstKind<'_>) -> bool {
        matches!(
            kind,
            AstKind::Function(_)
                | AstKind::ArrowFunctionExpression(_)
                | AstKind::JSXElement(_)
                | AstKind::JSXFragment(_)
                | AstKind::VariableDeclarator(_)
                | AstKind::CallExpression(_)
                | AstKind::JSXExpressionContainer(_)
                | AstKind::MethodDefinition(_)
                | AstKind::PropertyDefinition(_)
                | AstKind::ObjectMethodProperty(_)
                | AstKind::ObjectProperty(_)
        )
    }

    /// A node entered, before its children.
    #[inline]
    pub fn enter(&mut self, kind: AstKind<'_>) {
        match kind {
            AstKind::Function(function) => self.enter_function(
                function.node_id(),
                function.id.as_ref().map(|id| id.name.as_str()),
            ),
            AstKind::ArrowFunctionExpression(arrow) => self.enter_function(arrow.node_id(), None),
            AstKind::JSXElement(_) | AstKind::JSXFragment(_) => {
                if let Some(frame) = self.frames.last_mut() {
                    frame.has_jsx = true;
                }
            }
            AstKind::VariableDeclarator(declarator) => {
                if let (BindingPattern::BindingIdentifier(id), Some(init)) =
                    (&declarator.id, &declarator.init)
                    && lowercase(&id.name)
                {
                    self.context(init, Parent::LowercaseName);
                }
            }
            // Only a function value can be a component: every other property (most of them) costs
            // one match, no hashing and no allocation.
            AstKind::ObjectProperty(property) if function_node(&property.value).is_some() => {
                let name = match &property.key {
                    PropertyKey::StaticIdentifier(key) => Some(key.name.as_str()),
                    PropertyKey::StaticStringLiteral(key) => key.value.as_str(),
                    _ => None,
                };
                let passed = self.passed.remove(&property.node_id());
                if !passed && name.is_some_and(|name| lowercase(name) && !names_component(name)) {
                    self.context(&property.value, Parent::LowercaseKey);
                }
            }
            AstKind::CallExpression(call) => {
                self.context(&call.callee, Parent::Callee);
                let pascal = matches!(&call.callee, Expression::Identifier(id) if pascal(&id.name));
                for argument in &call.arguments {
                    if let Some(argument) = argument.as_expression() {
                        if let Expression::ObjectExpression(object) = without_types(argument) {
                            self.passed
                                .extend(object.properties.iter().filter_map(|property| {
                                    match property {
                                        ObjectPropertyKind::ObjectProperty(property)
                                            if function_node(&property.value).is_some() =>
                                        {
                                            Some(property.node_id())
                                        }
                                        _ => None,
                                    }
                                }));
                        }
                        self.context(argument, Parent::Argument { pascal });
                    }
                }
            }
            AstKind::JSXExpressionContainer(container) => {
                if let Some(expression) = container.expression.as_expression() {
                    self.context(expression, Parent::JsxContainer);
                }
            }
            AstKind::MethodDefinition(method) => {
                self.contexts.push((method.value.node_id(), Parent::Member));
            }
            AstKind::PropertyDefinition(property) => {
                if let Some(value) = &property.value {
                    self.context(value, Parent::Member);
                }
            }
            AstKind::ObjectMethodProperty(property) => {
                self.contexts
                    .push((property.value.node_id(), Parent::Member));
            }
            _ => {}
        }
    }

    /// A node left, after its children: whether it is a component-shaped function.
    #[inline]
    pub fn leave(&mut self, kind: AstKind<'_>) -> bool {
        self.leave_shape(kind) == Some(Shape::Candidate)
    }

    /// [`Finder::leave`], with the function's uses deciding first ([`Shape::decide`]; see the
    /// module documentation): `used` is asked only for a function with JSX of its own that may
    /// be a component ([`Shape::possible`]), by the function's node.
    #[inline]
    pub fn leave_used(
        &mut self,
        kind: AstKind<'_>,
        used: impl FnOnce(NodeId) -> FunctionUse,
    ) -> bool {
        self.leave_shape(kind)
            .is_some_and(|shape| shape.possible(true) && shape.decide(used(kind.node_id())))
    }

    /// A node left, after its children: for a function with JSX of its own, what its shape
    /// says ([`Shape`]); `None` for any other node. A consumer that can wait asks the uses
    /// only when it needs the answer ([`Shape::decide`]).
    #[inline]
    pub fn leave_shape(&mut self, kind: AstKind<'_>) -> Option<Shape> {
        if !matches!(
            kind,
            AstKind::Function(_) | AstKind::ArrowFunctionExpression(_)
        ) {
            return None;
        }
        let frame = self.frames.pop().expect("entered");
        frame.has_jsx.then_some(frame.shape)
    }

    fn context(&mut self, expression: &Expression<'_>, parent: Parent) {
        if let Some(node) = function_node(expression) {
            self.contexts.push((node, parent));
        }
    }

    fn enter_function(&mut self, node: NodeId, own_name: Option<&str>) {
        let context = self
            .contexts
            .iter()
            .rposition(|(function, _)| *function == node)
            .map(|index| self.contexts.remove(index).1);
        let shape = match context {
            Some(Parent::JsxContainer | Parent::Member | Parent::Callee) => Shape::Excluded,
            // An argument of a PascalCase call (a HOC); never the callee (an IIFE runs where it
            // is written, in whatever evaluates it).
            Some(Parent::Argument { pascal: false }) => Shape::Excluded,
            Some(Parent::LowercaseKey) if !own_name.is_some_and(|name| !lowercase(name)) => {
                Shape::Named { key: true }
            }
            Some(Parent::LowercaseName) if !own_name.is_some_and(|name| !lowercase(name)) => {
                Shape::Named { key: false }
            }
            _ if own_name.is_some_and(lowercase) => Shape::Named {
                key: matches!(context, Some(Parent::LowercaseKey)),
            },
            _ => Shape::Candidate,
        };
        self.frames.push(Frame {
            shape,
            has_jsx: false,
        });
    }
}

/// The component-shaped functions that are never rendered as components: called by name, and
/// only directly at the top of a JSX child the compiler re-evaluates (`{Row({ get v() {
/// return v(); } })}`), never a tag, never passed on, never exported. Their body runs inside
/// that child's effect: every read it makes is tracked there and a change runs it again, so
/// what a component's rules say ("it runs once") does not hold. Decided from the scopes (every
/// reference of the binding) and the JSX facts (the child is dynamic, not marked static).
#[derive(Debug, Default)]
pub struct ReRendered {
    functions: FxHashSet<NodeId>,
}

impl ReRendered {
    pub fn find(program: &Program<'_>, scoping: &oxc_semantic::Scoping, jsx: &JsxFacts) -> Self {
        let mut collect = Calls {
            jsx,
            candidates: Vec::new(),
            exported: FxHashSet::default(),
            calls: FxHashSet::default(),
            child: None,
        };
        collect.visit_program(program);
        let functions = collect
            .candidates
            .into_iter()
            .filter(|(symbol, _)| !collect.exported.contains(symbol))
            .filter(|(symbol, _)| {
                let mut references = scoping.get_resolved_references(*symbol).peekable();
                references.peek().is_some()
                    && references.all(|reference| {
                        !reference.is_write() && collect.calls.contains(&reference.node_id())
                    })
            })
            .map(|(_, function)| function)
            .collect();
        Self { functions }
    }

    /// Whether the function `node` (a `Function` or an `ArrowFunctionExpression`) is one.
    pub fn contains(&self, node: NodeId) -> bool {
        self.functions.contains(&node)
    }
}

struct Calls<'j> {
    jsx: &'j JsxFacts,
    /// Named functions: the binding and the function's node.
    candidates: Vec<(SymbolId, NodeId)>,
    exported: FxHashSet<SymbolId>,
    /// The callee identifiers of the direct calls at the top of a re-evaluated JSX child.
    calls: FxHashSet<NodeId>,
    /// Inside a re-evaluated JSX child: the functions entered there.
    child: Option<u32>,
}

impl Calls<'_> {
    fn exported_declaration(&mut self, declaration: &Declaration<'_>) {
        match declaration {
            Declaration::FunctionDeclaration(function) => {
                if let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get()) {
                    self.exported.insert(symbol);
                }
            }
            Declaration::VariableDeclaration(declaration) => {
                for declarator in &declaration.declarations {
                    for id in declarator.id.get_binding_identifiers() {
                        if let Some(symbol) = id.symbol_id.get() {
                            self.exported.insert(symbol);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn nested(&mut self, walk: impl FnOnce(&mut Self)) {
        if let Some(depth) = &mut self.child {
            *depth += 1;
        }
        walk(self);
        if let Some(depth) = &mut self.child {
            *depth -= 1;
        }
    }
}

impl<'a> Visit<'a> for Calls<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        self.exported_declaration(&export.declaration);
        oxc_ast_visit::walk::walk_export_declaration(self, export);
    }

    fn visit_export_default_declaration(&mut self, export: &ExportDefaultDeclaration<'a>) {
        if let ExportDefaultDeclarationKind::FunctionDeclaration(function) = &export.declaration
            && let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
        {
            self.exported.insert(symbol);
        }
        oxc_ast_visit::walk::walk_export_default_declaration(self, export);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        if function.is_declaration()
            && let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
        {
            self.candidates.push((symbol, function.node_id()));
        }
        self.nested(|this| oxc_ast_visit::walk::walk_function(this, function, flags));
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.nested(|this| oxc_ast_visit::walk::walk_arrow_function_expression(this, arrow));
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let BindingPattern::BindingIdentifier(id) = &declarator.id
            && let Some(symbol) = id.symbol_id.get()
        {
            match declarator
                .init
                .as_ref()
                .map(Expression::without_parentheses)
            {
                Some(Expression::ArrowFunctionExpression(arrow)) => {
                    self.candidates.push((symbol, arrow.node_id()));
                }
                Some(Expression::FunctionExpression(function)) => {
                    self.candidates.push((symbol, function.node_id()));
                }
                _ => {}
            }
        }
        oxc_ast_visit::walk::walk_variable_declarator(self, declarator);
    }

    fn visit_jsx_attribute(&mut self, attribute: &JSXAttribute<'a>) {
        // An attribute's value: an event handler, a ref or a component's getter, read when
        // something else decides.
        let outer = self.child.take();
        oxc_ast_visit::walk::walk_jsx_attribute(self, attribute);
        self.child = outer;
    }

    fn visit_jsx_child(&mut self, child: &JSXChild<'a>) {
        let JSXChild::ExpressionContainer(container) = child else {
            let outer = self.child.take();
            oxc_ast_visit::walk::walk_jsx_child(self, child);
            self.child = outer;
            return;
        };
        let re_evaluated = container
            .expression
            .as_expression()
            .is_some_and(|expression| {
                self.jsx
                    .get(expression.node_id())
                    .is_some_and(|dynamic| dynamic.without_tags && !dynamic.marked)
            });
        let outer = std::mem::replace(&mut self.child, re_evaluated.then_some(0));
        oxc_ast_visit::walk::walk_jsx_child(self, child);
        self.child = outer;
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if self.child == Some(0)
            && let Expression::Identifier(callee) = call.callee.without_parentheses()
        {
            self.calls.insert(callee.node_id());
        }
        oxc_ast_visit::walk::walk_call_expression(self, call);
    }
}

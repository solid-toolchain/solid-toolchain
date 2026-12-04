//! What the rules read the facts layer through: the components (`ComponentShapes`) handed to
//! the shared walk's hooks, the imports, the value origins, server-only code, and where a
//! built-in the compiler imports is in reach.

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::scope::ScopeId;
use solid_semantic::components;
use solid_syntax::Module;

pub use solid_semantic::components::ComponentShapes;
pub use solid_semantic::server::ServerOnly;

/// A function the rules treat as a component: one the facts layer finds component-shaped
/// (`solid_semantic::components`, eslint-plugin-solid's rule: it holds JSX of
/// its own, and it is not lowercase-named, a render prop, a callback of a non-PascalCase call,
/// an IIFE, a method or a class field's value), or a lowercase-named one a proven Solid render
/// site renders (`solid_semantic::calls::FunctionUse::rendered`: `<rows.item />`).
#[derive(Clone, Copy)]
pub enum ComponentFn<'b, 'a> {
    Function(&'b Function<'a>),
    Arrow(&'b ArrowFunctionExpression<'a>),
}

impl<'b, 'a> ComponentFn<'b, 'a> {
    pub fn params(self) -> &'b FormalParameters<'a> {
        match self {
            Self::Function(function) => &function.params,
            Self::Arrow(arrow) => &arrow.params,
        }
    }

    /// The body's statements; empty for an expression-bodied arrow.
    pub fn statements(self) -> &'b [Statement<'a>] {
        match self {
            Self::Function(function) => function
                .body
                .as_ref()
                .map_or(&[][..], |body| &body.statements),
            Self::Arrow(arrow) => arrow
                .body
                .as_function_body()
                .map_or(&[][..], |body| &body.statements),
        }
    }

    /// Whether it has a block body (`function`, `() => { ... }`).
    pub fn has_block(self) -> bool {
        match self {
            Self::Function(function) => function.body.is_some(),
            Self::Arrow(arrow) => arrow.body.is_function_body(),
        }
    }

    pub fn node_id(self) -> oxc_syntax::node::NodeId {
        match self {
            Self::Function(function) => function.node_id(),
            Self::Arrow(arrow) => arrow.node_id(),
        }
    }

    /// The function's span, its parameters and body included.
    pub fn span(self) -> oxc_span::Span {
        match self {
            Self::Function(function) => function.span,
            Self::Arrow(arrow) => arrow.span,
        }
    }

    pub fn scope(self) -> Option<ScopeId> {
        match self {
            Self::Function(function) => function.scope_id.get(),
            Self::Arrow(arrow) => arrow.scope_id.get(),
        }
    }

    /// Visits the whole function with `visitor`.
    pub fn visit<V: Visit<'a>>(self, visitor: &mut V) {
        match self {
            Self::Function(function) => {
                visitor.visit_function(function, oxc_syntax::scope::ScopeFlags::Function);
            }
            Self::Arrow(arrow) => visitor.visit_arrow_function_expression(arrow),
        }
    }
}

/// What the shared walk ([`walk_module`]) calls the checks with.
pub(crate) trait Hooks<'a> {
    /// A function that may be a component, after its body was walked (inner ones first), with
    /// what its shape says ([`components::Shape`]: a candidate, or excluded by its name only).
    /// Whether it is one is decided by its uses first ([`components::Shape::decide`]), which the
    /// hook asks only when a check has something to say about it.
    fn component(&mut self, component: ComponentFn<'_, 'a>, shape: components::Shape);
    fn jsx_element(&mut self, element: &JSXOpeningElement<'a>);
    /// A JSX element with its children, before they are walked.
    fn jsx_whole_element(&mut self, element: &JSXElement<'a>);
    /// A JSX child, in the scope it is written in.
    fn jsx_child(&mut self, child: &JSXChild<'a>, scope: ScopeId);
    /// A call expression, before its callee and arguments are walked.
    fn call(&mut self, call: &CallExpression<'a>);
}

/// One walk of `module` for every check (`renderers`: [`components::renderers`] of its
/// imports): the components among its functions (decided by the
/// facts layer's [`components::Finder`] on this walk's events, when `components`: each function
/// that may be one is handed over after its body was walked, with its shape, and the hook asks
/// its uses lazily), JSX elements and children.
pub(crate) fn walk_module<'a>(
    module: &Module<'a>,
    components: bool,
    renderers: bool,
    hooks: &mut impl Hooks<'a>,
) {
    let mut walk = Walk {
        finder: components.then(components::Finder::default),
        renderers,
        scopes: Vec::new(),
        hooks,
    };
    walk.visit_program(&module.program);
}

struct Walk<'h, H> {
    finder: Option<components::Finder>,
    /// The module imports what renders a function by its binding ([`components::renderers`]).
    renderers: bool,
    scopes: Vec<ScopeId>,
    hooks: &'h mut H,
}

impl<'a, H: Hooks<'a>> Walk<'_, H> {
    /// Hands the finder a node it reads ([`components::Finder::reads`]) as it is entered: only
    /// those, so the other nodes cost the walk nothing.
    fn enter(&mut self, kind: AstKind<'_>) {
        debug_assert!(components::Finder::reads(kind));
        if let Some(finder) = &mut self.finder {
            finder.enter(kind);
        }
    }

    /// What the shape rule says of the function `kind`, just walked, when it may be a
    /// component.
    fn leave(&mut self, kind: AstKind<'_>) -> Option<components::Shape> {
        self.finder
            .as_mut()
            .and_then(|finder| finder.leave_shape(kind))
            .filter(|shape| shape.possible(self.renderers))
    }
}

/// The finder's nodes but functions: each handed over, then walked.
macro_rules! entered {
    ($($visit:ident, $walk:ident, $node:ident: $ty:ty, $kind:ident;)*) => {
        $(
            fn $visit(&mut self, $node: &$ty) {
                self.enter(AstKind::$kind($node));
                walk::$walk(self, $node);
            }
        )*
    };
}

impl<'a, H: Hooks<'a>> Visit<'a> for Walk<'_, H> {
    /// The scaling gate's work counter (`solid_kernel::work`): one unit per node entered.
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    entered! {
        visit_jsx_fragment, walk_jsx_fragment, fragment: JSXFragment<'a>, JSXFragment;
        visit_variable_declarator, walk_variable_declarator, declarator: VariableDeclarator<'a>, VariableDeclarator;
        visit_jsx_expression_container, walk_jsx_expression_container, container: JSXExpressionContainer<'a>, JSXExpressionContainer;
        visit_method_definition, walk_method_definition, method: MethodDefinition<'a>, MethodDefinition;
        visit_property_definition, walk_property_definition, property: PropertyDefinition<'a>, PropertyDefinition;
        visit_object_method_property, walk_object_method_property, property: ObjectMethodProperty<'a>, ObjectMethodProperty;
        visit_object_property, walk_object_property, property: ObjectProperty<'a>, ObjectProperty;
    }

    fn enter_scope(
        &mut self,
        _: oxc_syntax::scope::ScopeFlags,
        scope: &std::cell::Cell<Option<ScopeId>>,
    ) {
        let id = scope
            .get()
            .unwrap_or_else(|| self.scopes.last().copied().unwrap_or(ScopeId::new(0)));
        self.scopes.push(id);
    }

    fn leave_scope(&mut self) {
        self.scopes.pop();
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.enter(AstKind::CallExpression(call));
        self.hooks.call(call);
        walk::walk_call_expression(self, call);
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.enter(AstKind::JSXElement(element));
        self.hooks.jsx_whole_element(element);
        walk::walk_jsx_element(self, element);
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        self.hooks.jsx_element(element);
        walk::walk_jsx_opening_element(self, element);
    }

    fn visit_jsx_child(&mut self, child: &JSXChild<'a>) {
        let scope = self.scopes.last().copied().unwrap_or(ScopeId::new(0));
        self.hooks.jsx_child(child, scope);
        walk::walk_jsx_child(self, child);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        self.enter(AstKind::Function(function));
        walk::walk_function(self, function, flags);
        if let Some(shape) = self.leave(AstKind::Function(function)) {
            self.hooks.component(ComponentFn::Function(function), shape);
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.enter(AstKind::ArrowFunctionExpression(arrow));
        walk::walk_arrow_function_expression(self, arrow);
        if let Some(shape) = self.leave(AstKind::ArrowFunctionExpression(arrow)) {
            self.hooks.component(ComponentFn::Arrow(arrow), shape);
        }
    }
}

pub use solid_semantic::imports::{Import, Imports, is_solid_module};

/// Whether `<name>` written in `scope` renders the runtime's built-in `name`: the compiler
/// imports it (it is one of `builtIns` and nothing there shadows it, the compiler's own rule:
/// `solid_semantic::shadowing::shadowing_at`), or the name there is that component imported
/// from Solid.
pub fn built_in_in_scope(
    scoping: &Scoping,
    imports: &Imports,
    built_ins: &[String],
    scope: ScopeId,
    name: &str,
) -> bool {
    match solid_semantic::shadowing::shadowing_at(scoping, scope, name) {
        Some(symbol) => imports.is_solid(symbol, name),
        None => built_ins.iter().any(|built_in| built_in == name),
    }
}

pub use solid_semantic::origins::{Origins, Primitive, primitive};

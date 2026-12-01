//! What several rules derive from the tree: which functions are components, what each import
//! binds, and where a built-in the compiler imports is in reach.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{Scoping, SymbolFlags, SymbolId};
use oxc_span::{GetSpan, Span};
use oxc_str::Ident;
use oxc_syntax::node::NodeId;
use oxc_syntax::scope::ScopeId;
use rustc_hash::FxHashMap;
use solid_syntax::Module;

/// A function the rules treat as a component, eslint-plugin-solid's rule: it holds JSX of its
/// own (not only in nested functions), and it is not
///
/// - named with a lowercase initial (its declaration's or its declarator's name: `renderRow`),
/// - a render prop (directly in a JSX expression container: `{item => <li />}`),
/// - a callback (an argument of a call whose callee is not a PascalCase identifier:
///   `items.map(item => <li />)`, `createMemo(() => <div />)`; `HOC(() => <div />)` stays a
///   component), or the callee of a call (an IIFE, `{(() => { ... })()}`),
/// - a method, getter or setter of a class or an object literal, or a class field's value
///   (eslint-plugin-solid counts these; nothing renders them as components).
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
    /// A component, after its body was walked (inner components first).
    fn component(&mut self, component: ComponentFn<'_, 'a>);
    fn jsx_element(&mut self, element: &JSXOpeningElement<'a>);
    /// A JSX child, in the scope it is written in.
    fn jsx_child(&mut self, child: &JSXChild<'a>, scope: ScopeId);
}

/// One walk of `module` for every check: components found on the way, JSX elements and
/// children.
pub(crate) fn walk_module<'a>(module: &Module<'a>, hooks: &mut impl Hooks<'a>) {
    let mut walk = FindComponents {
        contexts: FxHashMap::default(),
        frames: Vec::new(),
        scopes: Vec::new(),
        hooks,
    };
    walk.visit_program(&module.program);
}

/// The context a function is found in, from its parent node.
#[derive(Clone, Copy)]
enum Parent {
    /// A declarator binding a name with a lowercase initial.
    LowercaseDeclarator,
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
    candidate: bool,
    has_jsx: bool,
}

/// One walk: each node that can hold a function records the context of the function directly
/// under it, by the function's node id; each function reads its own.
struct FindComponents<'h, H> {
    contexts: FxHashMap<NodeId, Parent>,
    frames: Vec<Frame>,
    scopes: Vec<ScopeId>,
    hooks: &'h mut H,
}

fn lowercase(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_lowercase())
}

fn pascal(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_uppercase())
}

/// The node id of `expression` when it is a function.
fn function_node(expression: &Expression<'_>) -> Option<NodeId> {
    match expression {
        Expression::FunctionExpression(function) => Some(function.node_id()),
        Expression::ArrowFunctionExpression(arrow) => Some(arrow.node_id()),
        _ => None,
    }
}

impl<H> FindComponents<'_, H> {
    fn context(&mut self, expression: &Expression<'_>, parent: Parent) {
        if let Some(node) = function_node(expression) {
            self.contexts.insert(node, parent);
        }
    }

    fn enter_function(&mut self, node: NodeId, own_name: Option<&str>) {
        let candidate = match self.contexts.remove(&node) {
            Some(Parent::JsxContainer | Parent::Member | Parent::Callee) => false,
            // An argument of a PascalCase call (a HOC); never the callee (an IIFE runs where it
            // is written, in whatever evaluates it).
            Some(Parent::Argument { pascal }) => pascal,
            Some(Parent::LowercaseDeclarator) => own_name.is_some_and(|name| !lowercase(name)),
            None => true,
        } && !own_name.is_some_and(lowercase);
        self.frames.push(Frame {
            candidate,
            has_jsx: false,
        });
    }

    /// Whether the function just left is a component.
    fn leave_function(&mut self) -> bool {
        let frame = self.frames.pop().expect("entered");
        frame.candidate && frame.has_jsx
    }

    fn holds_jsx(&mut self) {
        if let Some(frame) = self.frames.last_mut() {
            frame.has_jsx = true;
        }
    }
}

impl<'a, H: Hooks<'a>> Visit<'a> for FindComponents<'_, H> {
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
        self.enter_function(
            function.node_id(),
            function.id.as_ref().map(|id| id.name.as_str()),
        );
        walk::walk_function(self, function, flags);
        if self.leave_function() {
            self.hooks.component(ComponentFn::Function(function));
        }
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.enter_function(arrow.node_id(), None);
        walk::walk_arrow_function_expression(self, arrow);
        if self.leave_function() {
            self.hooks.component(ComponentFn::Arrow(arrow));
        }
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.holds_jsx();
        walk::walk_jsx_element(self, element);
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.holds_jsx();
        walk::walk_jsx_fragment(self, fragment);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) =
            (&declarator.id, &declarator.init)
            && lowercase(&id.name)
        {
            self.context(init, Parent::LowercaseDeclarator);
        }
        walk::walk_variable_declarator(self, declarator);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.context(&call.callee, Parent::Callee);
        let pascal = matches!(&call.callee, Expression::Identifier(id) if pascal(&id.name));
        for argument in &call.arguments {
            if let Some(argument) = argument.as_expression() {
                self.context(argument, Parent::Argument { pascal });
            }
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_jsx_expression_container(&mut self, container: &JSXExpressionContainer<'a>) {
        if let Some(expression) = container.expression.as_expression() {
            self.context(expression, Parent::JsxContainer);
        }
        walk::walk_jsx_expression_container(self, container);
    }

    fn visit_method_definition(&mut self, method: &MethodDefinition<'a>) {
        self.contexts.insert(method.value.node_id(), Parent::Member);
        walk::walk_method_definition(self, method);
    }

    fn visit_property_definition(&mut self, property: &PropertyDefinition<'a>) {
        if let Some(value) = &property.value {
            self.context(value, Parent::Member);
        }
        walk::walk_property_definition(self, property);
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        if property.method || property.kind != PropertyKind::Init {
            self.context(&property.value, Parent::Member);
        }
        walk::walk_object_property(self, property);
    }
}

/// The code that runs only on the server: the bodies of functions whose first statements hold
/// the server directive (`"use server"`, `AnalysisOptions::server`), or the whole module when
/// its own directives do; and, to a fixed point, every function of the module that is not
/// exported and is referenced only from server code (or from itself): a markup helper or a
/// component only a server function renders. JSX there is rendered once, on the server:
/// nothing in it is reactive, and no rule reports in it.
#[derive(Debug, Default)]
pub struct ServerCode {
    module: bool,
    spans: Vec<Span>,
}

/// A function bound to a name: its symbol, its node's span, whether the module exports it.
struct Named {
    symbol: SymbolId,
    span: Span,
    exported: bool,
}

struct FindServer<'d> {
    directive: &'d str,
    scoping: &'d Scoping,
    directives: Vec<Span>,
    named: Vec<Named>,
    references: FxHashMap<SymbolId, Vec<Span>>,
    exporting: bool,
}

impl FindServer<'_> {
    fn has_directive(&self, directives: &[Directive<'_>]) -> bool {
        directives
            .iter()
            .any(|found| found.directive.as_str() == self.directive)
    }
}

impl<'a> Visit<'a> for FindServer<'_> {
    fn visit_export_declaration(&mut self, declaration: &ExportDeclaration<'a>) {
        self.exporting = true;
        walk::walk_export_declaration(self, declaration);
        self.exporting = false;
    }

    fn visit_export_default_declaration(&mut self, declaration: &ExportDefaultDeclaration<'a>) {
        self.exporting = true;
        walk::walk_export_default_declaration(self, declaration);
        self.exporting = false;
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        if function.is_declaration()
            && let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
        {
            self.named.push(Named {
                symbol,
                span: function.span,
                exported: self.exporting,
            });
        }
        let exporting = std::mem::take(&mut self.exporting);
        walk::walk_function(self, function, flags);
        self.exporting = exporting;
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        if let (BindingPattern::BindingIdentifier(id), Some(init)) =
            (&declarator.id, &declarator.init)
            && matches!(
                init.without_parentheses(),
                Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
            )
            && let Some(symbol) = id.symbol_id.get()
        {
            self.named.push(Named {
                symbol,
                span: init.span(),
                exported: self.exporting,
            });
        }
        let exporting = std::mem::take(&mut self.exporting);
        walk::walk_variable_declarator(self, declarator);
        self.exporting = exporting;
    }

    fn visit_function_body(&mut self, body: &FunctionBody<'a>) {
        if self.has_directive(&body.directives) {
            self.directives.push(body.span);
        }
        walk::walk_function_body(self, body);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(symbol) = identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        {
            self.references
                .entry(symbol)
                .or_default()
                .push(identifier.span);
        }
    }
}

fn within(spans: &[Span], span: Span) -> bool {
    spans
        .iter()
        .any(|outer| outer.start <= span.start && span.end <= outer.end)
}

impl ServerCode {
    pub(crate) fn find(module: &Module<'_>, scoping: &Scoping, directive: &str) -> Self {
        if directive.is_empty() || !module.source().contains(directive) {
            return Self::default();
        }
        let mut find = FindServer {
            directive,
            scoping,
            directives: Vec::new(),
            named: Vec::new(),
            references: FxHashMap::default(),
            exporting: false,
        };
        if find.has_directive(&module.program.directives) {
            return Self {
                module: true,
                spans: Vec::new(),
            };
        }
        find.visit_program(&module.program);
        let mut spans = find.directives;
        if spans.is_empty() {
            return Self::default();
        }
        let mut pending: Vec<&Named> = find.named.iter().filter(|named| !named.exported).collect();
        loop {
            let before = pending.len();
            pending.retain(|named| {
                let references = find
                    .references
                    .get(&named.symbol)
                    .map_or(&[][..], Vec::as_slice);
                let server = !references.is_empty()
                    && references.iter().all(|reference| {
                        within(&spans, *reference) || within(&[named.span], *reference)
                    });
                if server {
                    spans.push(named.span);
                }
                !server
            });
            if pending.len() == before {
                break;
            }
        }
        Self {
            module: false,
            spans,
        }
    }

    /// Whether `span` lies in server-only code.
    pub fn holds(&self, span: Span) -> bool {
        self.module || within(&self.spans, span)
    }
}

/// What an import binds: the module and the name imported (`default`, `*` for a namespace).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Import {
    pub source: String,
    pub imported: String,
}

/// The module's value imports, by local symbol.
#[derive(Debug, Default)]
pub struct Imports(FxHashMap<SymbolId, Import>);

impl Imports {
    pub(crate) fn find(module: &Module<'_>) -> Self {
        let mut found = FxHashMap::default();
        for statement in &module.program.body {
            let Statement::ImportDeclaration(declaration) = statement else {
                continue;
            };
            if declaration.import_kind.is_type() {
                continue;
            }
            for specifier in declaration.specifiers.iter().flatten() {
                let (local, imported) = match specifier {
                    ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                        if specifier.import_kind.is_type() {
                            continue;
                        }
                        (&specifier.local, specifier.imported.name().to_string())
                    }
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier) => {
                        (&specifier.local, "default".to_owned())
                    }
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier) => {
                        (&specifier.local, "*".to_owned())
                    }
                };
                if let Some(symbol) = local.symbol_id.get() {
                    found.insert(
                        symbol,
                        Import {
                            source: declaration.source.value.display().to_string(),
                            imported,
                        },
                    );
                }
            }
        }
        Self(found)
    }

    pub fn get(&self, symbol: SymbolId) -> Option<&Import> {
        self.0.get(&symbol)
    }

    /// Whether `symbol` is `name` imported from one of Solid's runtime modules.
    pub fn is_solid(&self, symbol: SymbolId, name: &str) -> bool {
        self.get(symbol)
            .is_some_and(|import| import.imported == name && is_solid_module(&import.source))
    }
}

/// The modules Solid's primitives and control flow are imported from.
pub fn is_solid_module(source: &str) -> bool {
    matches!(
        source,
        "solid-js" | "solid-js/web" | "solid-js/store" | "@solidjs/web" | "@solidjs/signals"
    )
}

/// Whether `<name>` written in `scope` renders the runtime's built-in `name`: the compiler
/// imports it (it is one of `builtIns` and nothing there binds the name as a value, the
/// compiler's own shadowing rule), or the name there is that component imported from Solid.
pub fn built_in_in_scope(
    scoping: &Scoping,
    imports: &Imports,
    built_ins: &[String],
    scope: ScopeId,
    name: &str,
) -> bool {
    match scoping.find_binding(scope, Ident::from(name)) {
        Some(symbol)
            if scoping.symbol_flags(symbol).intersects(
                SymbolFlags::Value | SymbolFlags::CatchVariable | SymbolFlags::Import,
            ) =>
        {
            imports.is_solid(symbol, name)
        }
        _ => built_ins.iter().any(|built_in| built_in == name),
    }
}

/// What a binding declared from one of Solid's primitives holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primitive {
    /// An accessor: a signal's getter (`const [count] = createSignal(0)`, `createOptimistic`,
    /// `createResource`), a memo (`createMemo`, `createDeferred`).
    Accessor,
    /// A store proxy, whose members are reactive (`const [state] = createStore({})`,
    /// `createOptimisticStore`, `createProjection`, `createMutable`).
    Store,
}

/// The module's bindings declared from Solid's primitives (imported from one of Solid's modules,
/// [`is_solid_module`]), by symbol: `const [count, setCount] = createSignal(0)` binds `count`, an
/// [`Primitive::Accessor`]. Only `const` declarations, through TypeScript's wrappers; a binding
/// that is ever written is left out.
#[derive(Debug, Default)]
pub struct Primitives(FxHashMap<SymbolId, Primitive>);

/// The primitives and where their result holds the binding: the first element of the tuple they
/// return, or the result itself.
const PRIMITIVES: [(&str, Primitive, bool); 9] = [
    ("createSignal", Primitive::Accessor, true),
    ("createOptimistic", Primitive::Accessor, true),
    ("createResource", Primitive::Accessor, true),
    ("createMemo", Primitive::Accessor, false),
    ("createDeferred", Primitive::Accessor, false),
    ("createStore", Primitive::Store, true),
    ("createOptimisticStore", Primitive::Store, true),
    ("createProjection", Primitive::Store, false),
    ("createMutable", Primitive::Store, false),
];

impl Primitives {
    pub(crate) fn find(module: &Module<'_>, scoping: &Scoping, imports: &Imports) -> Self {
        let source = module.source();
        if !PRIMITIVES.iter().any(|(name, ..)| source.contains(name)) {
            return Self::default();
        }
        struct Find<'s> {
            scoping: &'s Scoping,
            imports: &'s Imports,
            found: FxHashMap<SymbolId, Primitive>,
        }
        impl Find<'_> {
            fn bind(&mut self, identifier: &BindingIdentifier<'_>, primitive: Primitive) {
                if let Some(symbol) = identifier.symbol_id.get()
                    && !self
                        .scoping
                        .get_resolved_references(symbol)
                        .any(|reference| reference.is_write())
                {
                    self.found.insert(symbol, primitive);
                }
            }
        }
        impl<'a> Visit<'a> for Find<'_> {
            fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
                if declaration.kind == VariableDeclarationKind::Const {
                    for declarator in &declaration.declarations {
                        let Some(init) = &declarator.init else {
                            continue;
                        };
                        let Some((primitive, tuple)) =
                            primitive_call(self.scoping, self.imports, init)
                        else {
                            continue;
                        };
                        match (&declarator.id, tuple) {
                            (BindingPattern::ArrayPattern(pattern), true) => {
                                if let Some(Some(BindingPattern::BindingIdentifier(first))) =
                                    pattern.elements.first()
                                {
                                    self.bind(first, primitive);
                                }
                            }
                            (BindingPattern::BindingIdentifier(result), false) => {
                                self.bind(result, primitive);
                            }
                            _ => {}
                        }
                    }
                }
                walk::walk_variable_declaration(self, declaration);
            }
        }
        let mut find = Find {
            scoping,
            imports,
            found: FxHashMap::default(),
        };
        find.visit_program(&module.program);
        Self(find.found)
    }

    pub fn get(&self, symbol: SymbolId) -> Option<Primitive> {
        self.0.get(&symbol).copied()
    }
}

/// What Solid's primitive `name` binds, and whether it returns a tuple (the binding its first
/// element): `createSignal` an [`Primitive::Accessor`] in a tuple.
pub fn primitive(name: &str) -> Option<(Primitive, bool)> {
    PRIMITIVES
        .iter()
        .find(|(primitive, ..)| *primitive == name)
        .map(|(_, primitive, tuple)| (*primitive, *tuple))
}

/// The primitive `init` calls (through TypeScript's wrappers), and whether it returns a tuple.
fn primitive_call(
    scoping: &Scoping,
    imports: &Imports,
    init: &Expression<'_>,
) -> Option<(Primitive, bool)> {
    let Expression::CallExpression(call) = crate::rules::unwrap_ts(init) else {
        return None;
    };
    let Expression::Identifier(callee) = &call.callee else {
        return None;
    };
    let symbol = scoping
        .get_reference(callee.reference_id.get()?)
        .symbol_id()?;
    PRIMITIVES
        .iter()
        .find(|(name, ..)| imports.is_solid(symbol, name))
        .map(|(_, primitive, tuple)| (*primitive, *tuple))
}

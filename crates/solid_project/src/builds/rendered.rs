//! What one module renders, read for the per-request render fact ([`super::Builds::rendered`]):
//! each function it exports with the component tags its body renders whenever it runs, and, for
//! an SSR entry, the tags its per-request handlers render.
//!
//! Read as written, with the module's scopes (`oxc_semantic`):
//!
//! - **A function's rendered tags.** Its body returns one JSX tree on every run: an arrow with
//!   a JSX expression body, or a body whose last statement is `return <jsx>` and whose earlier
//!   statements are declarations or expression statements (none of them returns, throws, breaks
//!   or branches away from the `return`). Not `async`, not a generator. In that tree, a tag the
//!   function's run evaluates: the root, and, under a native element (`<main>`, `<div>`) or a
//!   fragment, its element children, written in place or as a `{<X />}` container's whole
//!   expression (Solid 2.0.4's server build, in production and development, runs them while it
//!   renders the parent; a fragment written as a child does not compile, and is skipped; a
//!   `{<>…</>}` container is read). Not a void element's children (`<input>`, `<br>`: the
//!   server's template drops them, and `ssrElement` skips them with a spread). Not a component
//!   element's children (props the receiving component may never read), not a
//!   branch (`{a && <X />}`), not an attribute's value.
//! - **A component tag** is `<Name>` where `Name` resolves to a value import of the module
//!   (`import Name from`, `import { name as Name } from`): the specifier and the name it imports
//!   (`default` for a default import). A local component, a namespace member (`<ns.X>`), or any
//!   other binding is not followed: unknown.
//! - **An exported function**: `export function Name`, `export const Name = <function>`,
//!   `export default function`, `export default <function>`, and `export default Name` /
//!   `export { Name as exported }` of a top-level function declaration or a `const` bound to a
//!   function, whose binding nothing assigns. A re-export (`export { X } from`, `export *`) is
//!   not followed: unknown.
//! - **An entry's per-request handler.** The one function the entry exports (as above) whose own
//!   body (not a nested function's) calls `@solidjs/web`'s `renderToString` or `renderToStream`
//!   (resolved through the scopes), exported as `render` or as the default export: the names a
//!   server or an adapter calls (the premise #139 states: it calls it per request). Nothing when
//!   the module's evaluation calls a renderer (a top-level call renders once per process: a
//!   script or a prerender, not a handler), when more than one exported function calls one
//!   (which one the server calls is not read: a dead export would decide), or when the one that
//!   does has another name. Its render calls count where a run reaches them: its statements
//!   up to the first that may end the run (a `return` or `throw`, a branch that may, a `try`,
//!   or a statement not read: a loop, a `switch`, a label); a branch whose test does not fold
//!   (some requests take it); never one whose test folds to a skipped constant (`if (false)`,
//!   `false && …`) or reads the environment (`typeof`, `window`, `document`, `globalThis`,
//!   `self`, `isServer`, `import.meta`: false on the server, or not decided here). With a
//!   function written in place as its first argument, that function's rendered tags.
//! - **Each function once.** A function exported under several names (`export { f as a, f as
//!   b }`) is read once, by its span; the names map to it.
//!
//! A module deeper than the checks plan (`solid_check::depth::MAX_PLANNED_DEPTH`) is not read:
//! unknown.

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrowFunctionBody, ArrowFunctionExpression, BindingPattern, Declaration,
    ExportDefaultDeclarationKind, Expression, Function, ImportDeclarationSpecifier, JSXChild,
    JSXElement, JSXElementName, ModuleExportName, Statement, VariableDeclarationKind,
};
use oxc_ast_visit::Visit;
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;
use solid_kernel::Span;

/// A component tag a function renders: the import its name resolves to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Tag {
    pub specifier: String,
    /// The exported name the import reads (`default` for a default import).
    pub imported: String,
}

/// What one module renders (see the module documentation).
#[derive(Debug, Default)]
pub(super) struct Rendered {
    /// Each exported name: the index of its function in `functions`.
    pub exports: FxHashMap<String, usize>,
    /// Each distinct exported function, once whatever the number of names it is exported
    /// under: its span (the function's node, as `solid_semantic::calls::FnInfo::span` spells
    /// it) and the tags it renders, each once.
    pub functions: Vec<(Span, Vec<Tag>)>,
    /// The tags the entry's per-request handler's render calls render, each once.
    pub handlers: Vec<Tag>,
}

/// A function's node: its span and body.
#[derive(Clone, Copy)]
enum Body<'b, 'a> {
    Function(&'b Function<'a>),
    Arrow(&'b ArrowFunctionExpression<'a>),
}

impl<'b, 'a> Body<'b, 'a> {
    fn of(expression: &'b Expression<'a>) -> Option<Self> {
        match expression.without_parentheses() {
            Expression::FunctionExpression(function) => Some(Body::Function(function)),
            Expression::ArrowFunctionExpression(arrow) => Some(Body::Arrow(arrow)),
            _ => None,
        }
    }

    fn span(self) -> Span {
        match self {
            Body::Function(function) => function.span,
            Body::Arrow(arrow) => arrow.span,
        }
    }

    /// The JSX tree the body returns on every run (see the module documentation).
    fn returned(self) -> Option<&'b Expression<'a>> {
        let body = match self {
            Body::Function(function) if !function.r#async && !function.generator => {
                function.body.as_deref()?
            }
            Body::Arrow(arrow) if !arrow.r#async => match &arrow.body {
                ArrowFunctionBody::FunctionBody(body) => body,
                expression => return expression.as_expression(),
            },
            _ => return None,
        };
        let (last, before) = body.statements.split_last()?;
        let plain = before.iter().all(|statement| {
            solid_kernel::work::tick();
            matches!(
                statement,
                Statement::VariableDeclaration(_)
                    | Statement::ExpressionStatement(_)
                    | Statement::FunctionDeclaration(_)
                    | Statement::EmptyStatement(_)
            )
        });
        match last {
            Statement::ReturnStatement(statement) if plain => statement.argument.as_ref(),
            _ => None,
        }
    }
}

/// The module's scopes and import table, for the tags.
struct Module<'s> {
    scoping: &'s Scoping,
    imports: FxHashMap<SymbolId, Tag>,
}

impl Module<'_> {
    /// The component tags a run of `body` renders (see the module documentation), added to
    /// `tags`: a worklist over the returned tree, no recursion on its nesting.
    fn tags(&self, body: Body<'_, '_>, tags: &mut Vec<Tag>) {
        let Some(root) = body.returned() else {
            return;
        };
        let mut stack: Vec<Node<'_, '_>> = vec![Node::Expression(root)];
        while let Some(node) = stack.pop() {
            solid_kernel::work::tick();
            let element = match node {
                Node::Expression(expression) => match expression.without_parentheses() {
                    Expression::JSXElement(element) => &**element,
                    Expression::JSXFragment(fragment) => {
                        push_children(&fragment.children, &mut stack);
                        continue;
                    }
                    _ => continue,
                },
                Node::Element(element) => element,
            };
            match &element.opening_element.name {
                // A void element's children are never rendered: Solid's server output drops
                // them (the template is `<input>`, and `ssrElement` skips them with a spread).
                JSXElementName::Identifier(name) => {
                    if !solid_html::is_void_element(name.name.as_str()) {
                        push_children(&element.children, &mut stack);
                    }
                }
                JSXElementName::IdentifierReference(name) => {
                    if let Some(tag) = name
                        .reference_id
                        .get()
                        .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                        .and_then(|symbol| self.imports.get(&symbol))
                    {
                        tags.push(tag.clone());
                    }
                }
                _ => {}
            }
        }
    }
}

/// A node of a returned JSX tree ([`Module::tags`]).
#[derive(Clone, Copy)]
enum Node<'b, 'a> {
    Expression(&'b Expression<'a>),
    Element(&'b JSXElement<'a>),
}

/// The children a native element or a fragment evaluates with it: elements written in place,
/// and a container's whole expression when it is an element or a fragment.
fn push_children<'b, 'a>(children: &'b [JSXChild<'a>], stack: &mut Vec<Node<'b, 'a>>) {
    for child in children {
        solid_kernel::work::tick();
        match child {
            JSXChild::Element(element) => stack.push(Node::Element(element)),
            // A fragment written as a child does not compile ("Fragments can only be used top
            // level in JSX", @solidjs/babel-plugin 2.0.3): never claimed.
            JSXChild::Fragment(_) => {}
            JSXChild::ExpressionContainer(container) => {
                if let Some(expression) = container.expression.as_expression()
                    && matches!(
                        expression.without_parentheses(),
                        Expression::JSXElement(_) | Expression::JSXFragment(_)
                    )
                {
                    stack.push(Node::Expression(expression));
                }
            }
            JSXChild::Text(_) | JSXChild::Spread(_) => {}
        }
    }
}

/// What the module at `path` (`text`) renders; `None` when it does not parse.
pub(super) fn rendered(path: &str, text: &str) -> Option<Rendered> {
    // The parse and the scopes: linear in the text (the meter's view of them).
    solid_kernel::work::add(text.len());
    let allocator = Allocator::default();
    let source_type = solid_syntax::source_type(path).ok()?;
    let module = solid_syntax::parse_source(&allocator, text, source_type).ok()?;
    let program = &module.program;
    // The handlers' walk recurses on the tree (oxc's `Visit`): a module deeper than the
    // checks plan is unknown, as their facts are (`solid_check::depth`).
    if !solid_semantic::depth::within(program, solid_check::depth::MAX_PLANNED_DEPTH) {
        return None;
    }
    let semantic = SemanticBuilder::new()
        .with_build_nodes(false)
        .build(program)
        .semantic;
    let scoping = semantic.scoping();
    let mut imports: FxHashMap<SymbolId, Tag> = FxHashMap::default();
    let mut renderers: Vec<SymbolId> = Vec::new();
    // The module's top-level functions, by binding: a function declaration, or a `const`
    // declarator bound to one.
    let mut locals: FxHashMap<SymbolId, Body<'_, '_>> = FxHashMap::default();
    for statement in &program.body {
        solid_kernel::work::tick();
        match statement {
            Statement::ImportDeclaration(import) if !import.import_kind.is_type() => {
                let Some(specifier) = import.source.value.as_str() else {
                    continue;
                };
                for item in import.specifiers.iter().flatten() {
                    let (local, imported) = match item {
                        ImportDeclarationSpecifier::ImportSpecifier(named)
                            if !named.import_kind.is_type() =>
                        {
                            (&named.local, named.imported.name().as_str())
                        }
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => {
                            (&default.local, "default")
                        }
                        _ => continue,
                    };
                    let Some(symbol) = local.symbol_id.get() else {
                        continue;
                    };
                    if specifier == "@solidjs/web"
                        && matches!(imported, "renderToString" | "renderToStream")
                    {
                        renderers.push(symbol);
                    }
                    imports.insert(
                        symbol,
                        Tag {
                            specifier: specifier.to_owned(),
                            imported: imported.to_owned(),
                        },
                    );
                }
            }
            _ => {
                let declaration = match statement {
                    Statement::ExportDeclaration(export) => Some(&export.declaration),
                    _ => statement.as_declaration(),
                };
                match declaration {
                    Some(Declaration::FunctionDeclaration(function)) => {
                        if let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
                        {
                            locals.insert(symbol, Body::Function(function));
                        }
                    }
                    Some(Declaration::VariableDeclaration(variables))
                        if variables.kind == VariableDeclarationKind::Const =>
                    {
                        for declarator in &variables.declarations {
                            if let BindingPattern::BindingIdentifier(id) = &declarator.id
                                && let Some(symbol) = id.symbol_id.get()
                                && let Some(body) = declarator.init.as_ref().and_then(Body::of)
                            {
                                locals.insert(symbol, body);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    // A local, unless something assigns its binding (a function declaration's may be).
    let local = |symbol: Option<SymbolId>| {
        let symbol = symbol?;
        (!scoping.symbol_is_mutated(symbol))
            .then(|| locals.get(&symbol).copied())
            .flatten()
    };
    let mut exported: Vec<(String, Body<'_, '_>)> = Vec::new();
    for statement in &program.body {
        solid_kernel::work::tick();
        match statement {
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::FunctionDeclaration(function) => {
                    if let Some(id) = &function.id
                        && let Some(body) = local(id.symbol_id.get())
                    {
                        exported.push((id.name.to_string(), body));
                    }
                }
                Declaration::VariableDeclaration(variables)
                    if variables.kind == VariableDeclarationKind::Const =>
                {
                    for declarator in &variables.declarations {
                        if let BindingPattern::BindingIdentifier(id) = &declarator.id
                            && let Some(body) = local(id.symbol_id.get())
                        {
                            exported.push((id.name.to_string(), body));
                        }
                    }
                }
                _ => {}
            },
            Statement::ExportNamedDeclaration(export) if !export.export_kind.is_type() => {
                for specifier in &export.specifiers {
                    if specifier.export_kind.is_type() {
                        continue;
                    }
                    let ModuleExportName::IdentifierReference(name) = &specifier.local else {
                        continue;
                    };
                    let symbol = name
                        .reference_id
                        .get()
                        .and_then(|reference| scoping.get_reference(reference).symbol_id());
                    if let Some(body) = local(symbol) {
                        exported.push((specifier.exported.name().to_string(), body));
                    }
                }
            }
            Statement::ExportDefaultDeclaration(export) => {
                let body = match &export.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                        // Its binding, when named, nothing assigns (the export reads it).
                        let assigned = function
                            .id
                            .as_ref()
                            .and_then(|id| id.symbol_id.get())
                            .is_some_and(|symbol| scoping.symbol_is_mutated(symbol));
                        (!assigned).then_some(Body::Function(function))
                    }
                    declaration => match declaration
                        .as_expression()
                        .map(Expression::without_parentheses)
                    {
                        Some(Expression::Identifier(name)) => local(
                            name.reference_id
                                .get()
                                .and_then(|reference| scoping.get_reference(reference).symbol_id()),
                        ),
                        Some(expression) => Body::of(expression),
                        None => None,
                    },
                };
                if let Some(body) = body {
                    exported.push(("default".to_owned(), body));
                }
            }
            _ => {}
        }
    }
    let module = Module { scoping, imports };
    // Each distinct function once (`export { f as a, f as b }` is one function), by span.
    let mut out = Rendered::default();
    let mut bodies: Vec<Body<'_, '_>> = Vec::new();
    let mut index_of: FxHashMap<Span, usize> = FxHashMap::default();
    for (name, body) in exported {
        solid_kernel::work::tick();
        let index = *index_of.entry(body.span()).or_insert_with(|| {
            let mut tags = Vec::new();
            module.tags(body, &mut tags);
            dedup(&mut tags);
            out.functions.push((body.span(), tags));
            bodies.push(body);
            out.functions.len() - 1
        });
        out.exports.insert(name, index);
    }
    if !renderers.is_empty() {
        out.handlers = handlers(program, &module, &renderers, &bodies, &out.exports);
    }
    Some(out)
}

/// Keeps the first of each tag (a set, so the walk pushes each import once per function).
fn dedup(tags: &mut Vec<Tag>) {
    let mut seen: rustc_hash::FxHashSet<Tag> = rustc_hash::FxHashSet::default();
    tags.retain(|tag| {
        solid_kernel::work::tick();
        seen.insert(tag.clone())
    });
}

/// The tags the entry's per-request handler renders (see the module documentation): its one
/// exported function that calls a renderer, exported as `render` or as the default export
/// (the names a server or an adapter calls); the render calls in code its runs reach. Nothing
/// when the module's evaluation calls a renderer (a script or a prerender, not a handler), or
/// when more than one exported function calls one (which the server calls is not read).
fn handlers(
    program: &oxc_ast::ast::Program<'_>,
    module: &Module<'_>,
    renderers: &[SymbolId],
    bodies: &[Body<'_, '_>],
    exports: &FxHashMap<String, usize>,
) -> Vec<Tag> {
    // Any call of a renderer, in code the module's evaluation runs or not.
    let mut top = Calls {
        module,
        renderers,
        depth: 0,
        found: false,
    };
    top.visit_program(program);
    if top.found {
        return Vec::new();
    }
    let mut rendering: Option<usize> = None;
    for (index, body) in bodies.iter().enumerate() {
        solid_kernel::work::tick();
        let mut calls = Calls {
            module,
            renderers,
            depth: 0,
            found: false,
        };
        visit_own(*body, &mut calls);
        if calls.found {
            if rendering.is_some() {
                return Vec::new();
            }
            rendering = Some(index);
        }
    }
    let Some(index) = rendering else {
        return Vec::new();
    };
    let handler_name = exports
        .iter()
        .any(|(name, &at)| at == index && matches!(name.as_str(), "render" | "default"));
    if !handler_name {
        return Vec::new();
    }
    let mut reachable = Reachable {
        module,
        renderers,
        tags: Vec::new(),
    };
    match bodies[index] {
        Body::Function(function) => {
            if let Some(body) = &function.body {
                reachable.statements(&body.statements);
            }
        }
        Body::Arrow(arrow) => match &arrow.body {
            ArrowFunctionBody::FunctionBody(body) => {
                reachable.statements(&body.statements);
            }
            expression => {
                if let Some(expression) = expression.as_expression() {
                    reachable.visit_expression(expression);
                }
            }
        },
    }
    let mut tags = reachable.tags;
    dedup(&mut tags);
    tags
}

/// Walks `body`'s own body (not its parameters) with `visitor`.
fn visit_own<'a, V: Visit<'a>>(body: Body<'_, 'a>, visitor: &mut V) {
    match body {
        Body::Function(function) => {
            if let Some(statements) = &function.body {
                visitor.visit_function_body(statements);
            }
        }
        Body::Arrow(arrow) => visitor.visit_arrow_function_body(&arrow.body),
    }
}

/// Whether a call of one of `renderers` (by binding) is written in the code walked, outside
/// any nested function.
struct Calls<'m, 's> {
    module: &'m Module<'s>,
    renderers: &'m [SymbolId],
    depth: u32,
    found: bool,
}

impl Calls<'_, '_> {
    fn renderer(&self, call: &oxc_ast::ast::CallExpression<'_>) -> bool {
        is_renderer(self.module, self.renderers, call)
    }
}

/// Whether `call` calls one of `renderers`, by binding.
fn is_renderer(
    module: &Module<'_>,
    renderers: &[SymbolId],
    call: &oxc_ast::ast::CallExpression<'_>,
) -> bool {
    let Expression::Identifier(callee) = call.callee.without_parentheses() else {
        return false;
    };
    callee
        .reference_id
        .get()
        .and_then(|reference| module.scoping.get_reference(reference).symbol_id())
        .is_some_and(|symbol| renderers.contains(&symbol))
}

impl<'a> Visit<'a> for Calls<'_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        self.depth += 1;
        oxc_ast_visit::walk::walk_function(self, function, flags);
        self.depth -= 1;
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        self.depth += 1;
        oxc_ast_visit::walk::walk_arrow_function_expression(self, arrow);
        self.depth -= 1;
    }

    fn visit_class(&mut self, class: &oxc_ast::ast::Class<'a>) {
        self.depth += 1;
        oxc_ast_visit::walk::walk_class(self, class);
        self.depth -= 1;
    }

    fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
        if self.depth == 0 && self.renderer(call) {
            self.found = true;
        }
        oxc_ast_visit::walk::walk_call_expression(self, call);
    }
}

/// The tags rendered by the render calls a run of the handler reaches (see the module
/// documentation): its statements up to the first that may end the run (a `return` or `throw`,
/// a branch, a `try`, or a statement not read: a loop, a `switch`, a label), each branch whose
/// test does not fold to a constant (some requests take it), never one whose test folds to a
/// skipped constant or reads the environment (`typeof`, `window`, `document`, `isServer`,
/// `import.meta`: false on the server, or not decided here). Nested functions are not walked
/// (a callback runs when its caller decides).
struct Reachable<'m, 's> {
    module: &'m Module<'s>,
    renderers: &'m [SymbolId],
    tags: Vec<Tag>,
}

impl Reachable<'_, '_> {
    /// Walks `list` in order; whether it may end the run.
    fn statements(&mut self, list: &[Statement<'_>]) -> bool {
        for statement in list {
            if self.statement(statement) {
                return true;
            }
        }
        false
    }

    /// Walks the statement; whether it may end the run (so what follows may not run).
    fn statement(&mut self, statement: &Statement<'_>) -> bool {
        solid_kernel::work::tick();
        match statement {
            Statement::ReturnStatement(statement) => {
                if let Some(argument) = &statement.argument {
                    self.visit_expression(argument);
                }
                true
            }
            Statement::ThrowStatement(statement) => {
                self.visit_expression(&statement.argument);
                true
            }
            Statement::ExpressionStatement(statement) => {
                self.visit_expression(&statement.expression);
                false
            }
            Statement::VariableDeclaration(variables) => {
                for declarator in &variables.declarations {
                    if let Some(init) = &declarator.init {
                        self.visit_expression(init);
                    }
                }
                false
            }
            Statement::BlockStatement(block) => self.statements(&block.body),
            Statement::IfStatement(branch) => {
                self.visit_expression(&branch.test);
                match truth(&branch.test) {
                    Some(true) => self.statement(&branch.consequent),
                    Some(false) => branch
                        .alternate
                        .as_ref()
                        .is_some_and(|alternate| self.statement(alternate)),
                    None if environment(&branch.test) => true,
                    None => {
                        let consequent = self.statement(&branch.consequent);
                        let alternate = branch
                            .alternate
                            .as_ref()
                            .is_some_and(|alternate| self.statement(alternate));
                        consequent || alternate
                    }
                }
            }
            Statement::TryStatement(statement) => {
                let block = self.statements(&statement.block.body);
                let handler = statement
                    .handler
                    .as_ref()
                    .is_some_and(|handler| self.statements(&handler.body.body));
                let finalizer = statement
                    .finalizer
                    .as_ref()
                    .is_some_and(|finalizer| self.statements(&finalizer.body));
                block || handler || finalizer
            }
            Statement::EmptyStatement(_)
            | Statement::DebuggerStatement(_)
            | Statement::FunctionDeclaration(_)
            | Statement::ClassDeclaration(_) => false,
            // Not read (a loop, a `switch`, a label, a jump): it may end the run.
            _ => true,
        }
    }
}

impl<'a> Visit<'a> for Reachable<'_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(&mut self, _: &Function<'a>, _: oxc_syntax::scope::ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &oxc_ast::ast::Class<'a>) {}

    fn visit_conditional_expression(
        &mut self,
        conditional: &oxc_ast::ast::ConditionalExpression<'a>,
    ) {
        self.visit_expression(&conditional.test);
        match truth(&conditional.test) {
            Some(true) => self.visit_expression(&conditional.consequent),
            Some(false) => self.visit_expression(&conditional.alternate),
            None if environment(&conditional.test) => {}
            None => {
                self.visit_expression(&conditional.consequent);
                self.visit_expression(&conditional.alternate);
            }
        }
    }

    fn visit_logical_expression(&mut self, logical: &oxc_ast::ast::LogicalExpression<'a>) {
        use oxc_syntax::operator::LogicalOperator;
        self.visit_expression(&logical.left);
        let skipped = match (logical.operator, truth(&logical.left)) {
            (LogicalOperator::And, Some(false)) | (LogicalOperator::Or, Some(true)) => true,
            (LogicalOperator::Coalesce, Some(_)) => true,
            _ => environment(&logical.left),
        };
        if !skipped {
            self.visit_expression(&logical.right);
        }
    }

    fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
        if is_renderer(self.module, self.renderers, call)
            && let Some(first) = call
                .arguments
                .first()
                .and_then(|argument| argument.as_expression())
            && let Some(callback) = Body::of(first)
        {
            self.module.tags(callback, &mut self.tags);
        }
        oxc_ast_visit::walk::walk_call_expression(self, call);
    }
}

/// The truth of a test that folds to a constant by its literals alone: `true`, `0`, `""`,
/// `null`, `void x`, and `!` of one. `undefined` and every other name: not folded (a binding
/// may shadow it).
fn truth(expression: &Expression<'_>) -> Option<bool> {
    match expression.without_parentheses() {
        Expression::BooleanLiteral(literal) => Some(literal.value),
        Expression::NumericLiteral(literal) => {
            Some(literal.value != 0.0 && !literal.value.is_nan())
        }
        Expression::StringLiteral(literal) => literal.value.as_str().map(|value| !value.is_empty()),
        Expression::NullLiteral(_) => Some(false),
        Expression::UnaryExpression(unary) => match unary.operator {
            oxc_syntax::operator::UnaryOperator::Void => Some(false),
            oxc_syntax::operator::UnaryOperator::LogicalNot => {
                truth(&unary.argument).map(|value| !value)
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether a test reads the environment the code runs in (`typeof x`, `window`, `document`,
/// `globalThis`, `self`, `isServer`, `import.meta`): false on the server for a browser guard,
/// or not decided here; a branch it guards is never claimed.
fn environment(expression: &Expression<'_>) -> bool {
    let mut reads = Environment { found: false };
    reads.visit_expression(expression);
    reads.found
}

struct Environment {
    found: bool,
}

impl<'a> Visit<'a> for Environment {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_unary_expression(&mut self, unary: &oxc_ast::ast::UnaryExpression<'a>) {
        if unary.operator == oxc_syntax::operator::UnaryOperator::Typeof {
            self.found = true;
        }
        oxc_ast_visit::walk::walk_unary_expression(self, unary);
    }

    fn visit_identifier_reference(&mut self, identifier: &oxc_ast::ast::IdentifierReference<'a>) {
        if matches!(
            identifier.name.as_str(),
            "window" | "document" | "globalThis" | "self" | "isServer"
        ) {
            self.found = true;
        }
    }

    fn visit_import_meta(&mut self, _: &oxc_ast::ast::ImportMeta) {
        self.found = true;
    }
}

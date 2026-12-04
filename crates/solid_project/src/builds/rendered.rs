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
//!   renders the parent; a fragment written as a child does not compile). Not a component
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
//! - **An entry's per-request handlers.** A function it exports (as above) whose own body (not a
//!   nested function's) calls `@solidjs/web`'s `renderToString` or `renderToStream`, resolved
//!   through the scopes, with a function written in place as its first argument: that
//!   function's rendered tags. The server calls the export per request (the premise #139
//!   states). A call where the module's evaluation runs it (a top-level `renderToString`)
//!   renders once per process, not per request: nothing.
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
    /// Each exported function, by its exported name: its span (the function's node, as
    /// `solid_semantic::calls::FnInfo::span` spells it) and the tags it renders.
    pub exports: FxHashMap<String, (Span, Vec<Tag>)>,
    /// The tags an exported function's own render call renders, per request.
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
                JSXElementName::Identifier(_) => push_children(&element.children, &mut stack),
                JSXElementName::IdentifierReference(name) => {
                    if let Some(tag) = name
                        .reference_id
                        .get()
                        .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                        .and_then(|symbol| self.imports.get(&symbol))
                    {
                        // Repeats are kept: the walk visits each export once.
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
    let mut out = Rendered::default();
    for (name, body) in exported {
        solid_kernel::work::tick();
        if !renderers.is_empty() {
            let mut calls = RenderCalls {
                module: &module,
                renderers: &renderers,
                depth: 0,
                tags: &mut out.handlers,
            };
            // Its own body, as if at the top level.
            match body {
                Body::Function(function) => {
                    if let Some(statements) = &function.body {
                        calls.visit_function_body(statements);
                    }
                }
                Body::Arrow(arrow) => calls.visit_arrow_function_body(&arrow.body),
            }
        }
        let mut tags = Vec::new();
        module.tags(body, &mut tags);
        out.exports.entry(name).or_insert((body.span(), tags));
    }
    Some(out)
}

/// The tags rendered by the functions written in place as the first argument of a call of
/// one of `renderers` (by binding) in a function's own body, outside any nested function.
struct RenderCalls<'m, 's, 't> {
    module: &'m Module<'s>,
    renderers: &'m [SymbolId],
    depth: u32,
    tags: &'t mut Vec<Tag>,
}

impl<'a> Visit<'a> for RenderCalls<'_, '_, '_> {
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
        if self.depth == 0
            && let Expression::Identifier(callee) = call.callee.without_parentheses()
            && callee
                .reference_id
                .get()
                .and_then(|reference| self.module.scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| self.renderers.contains(&symbol))
            && let Some(first) = call
                .arguments
                .first()
                .and_then(|argument| argument.as_expression())
            && let Some(callback) = Body::of(first)
        {
            self.module.tags(callback, self.tags);
        }
        oxc_ast_visit::walk::walk_call_expression(self, call);
    }
}

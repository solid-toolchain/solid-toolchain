//! A module-level directive: every export is a server function. The pass registers each
//! export's evaluated value (the terminal initializer its binding traces to) and the client
//! build is rebuilt from those exports alone, so an export it cannot trace is an error.
//!
//! The pass bubbles the top-level function declarations first (an exported one as `const f =
//! function f() {}` hoisted, `export { f }` or `export default f` left in place, any other
//! hoisted as itself, and a generated binding for an anonymous default export), then traces. This walks the original statements in that order.
//! A declaration whose name another top-level declaration binds stays where it is
//! ([`super::Hoist::Kept`]): no `const` holds it, so it is not a binding the trace can end on.
//!
//! What TypeScript erases is no export: an ambient declaration (`export declare const x = 1`)
//! and a type (`export interface I {}`, `export default interface I {}`, `export { T }` of a
//! local type or of a type-only import), and a type-only specifier (`export { type n }`, of a
//! value too). A name a type and a value both bind (a `var` in a nested statement included) is
//! the value's export.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_syntax::node::NodeId;
use rustc_hash::{FxHashMap, FxHashSet};

use super::{Hoist, List, bubbled, hoist, plan};

pub struct ModuleExports {
    /// Each traced binding once, in the order the exports reach it.
    pub bindings: Vec<ExportedBinding>,
    /// `(exported name, index into bindings)`, in export order.
    pub exported: Vec<(String, usize)>,
    /// `export default <anonymous value>` gets a generated binding (`defaultExport_1`).
    pub synthesizes_default: bool,
}

pub struct ExportedBinding {
    pub binding: Binding,
    /// The function's name in its id. `None` names it after the generated default binding.
    pub name: Option<String>,
    /// How many bindings before this one share its name; non-zero values suffix the id.
    pub ordinal: u32,
    /// The registered value, when its expression alone proves it is not a function (a
    /// literal, a template, an array or object literal, a unary, binary or update
    /// expression), TS wrappers looked through: the runtime's `registerServerReference`
    /// throws on it. `None` for a function, and for anything else (a call, an identifier the
    /// trace could not follow, a conditional, `new`): not known.
    pub not_a_function: Option<Span>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Binding {
    /// A top-level declarator.
    Variable(NodeId),
    /// A top-level function declaration (by its `Function`), bubbled to a `const`.
    Function(NodeId),
    /// The binding generated for an anonymous default export.
    DefaultExport,
}

/// An export a module-level directive cannot register.
pub struct UnsupportedExport {
    pub span: Span,
    pub name: String,
    pub reason: UnsupportedReason,
}

pub enum UnsupportedReason {
    ReExport {
        source: String,
    },
    /// A runtime declaration that is not a registrable binding; `kind` carries its article.
    Declaration {
        kind: &'static str,
    },
    NoInitializer,
    DestructuringPattern,
    NotABinding,
    /// `module.exports`, `exports.x` or TypeScript's `export =` (#205): the runtime registers
    /// ES module exports only, so a CommonJS one is never a server function, and the client
    /// build, rebuilt from the ES module exports, would lack it.
    CommonJs,
}

/// A top-level statement as bubbling leaves it.
pub(crate) enum Top<'s, 'a> {
    Hoisted(&'s Function<'a>),
    Kept(&'s Statement<'a>),
    /// `export { f }`, left where `export function f() {}` was. It has no span.
    ExportName(&'s str),
    /// `export default f`, left where `export default function f() {}` was.
    ExportDefaultName(&'s str, Span),
    /// `export default defaultExport_1`, after `const defaultExport_1 = <value>`.
    ExportDefaultGenerated,
}

#[derive(Clone, Copy)]
enum Declared<'s, 'a> {
    Variable(&'s VariableDeclarator<'a>),
    Function(&'s Function<'a>),
    DefaultExport(&'s ExportDefaultDeclarationKind<'a>),
}

impl Declared<'_, '_> {
    fn binding(self) -> Binding {
        match self {
            Declared::Variable(declarator) => Binding::Variable(declarator.node_id()),
            Declared::Function(function) => Binding::Function(function.node_id()),
            Declared::DefaultExport(_) => Binding::DefaultExport,
        }
    }

    /// The registered value's span when it is provably not a function
    /// ([`ExportedBinding::not_a_function`]).
    fn not_a_function(self) -> Option<Span> {
        let expression = match self {
            Declared::Variable(declarator) => declarator.init.as_ref()?,
            Declared::Function(_) => return None,
            Declared::DefaultExport(value) => value.as_expression()?,
        };
        match unwrap_expression(expression) {
            value @ (Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BigIntLiteral(_)
            | Expression::RegExpLiteral(_)
            | Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
            | Expression::ArrayExpression(_)
            | Expression::ObjectExpression(_)
            | Expression::UnaryExpression(_)
            | Expression::BinaryExpression(_)
            | Expression::UpdateExpression(_)) => Some(value.span()),
            _ => None,
        }
    }

    /// A named function expression names it, otherwise its binding does.
    fn name(self) -> Option<String> {
        let named = |expression: &Expression<'_>| match unwrap_expression(expression) {
            Expression::FunctionExpression(function) => {
                function.id.as_ref().map(|id| id.name.to_string())
            }
            _ => None,
        };
        match self {
            Declared::Variable(declarator) => {
                declarator
                    .init
                    .as_ref()
                    .and_then(named)
                    .or_else(|| match &declarator.id {
                        BindingPattern::BindingIdentifier(id) => Some(id.name.to_string()),
                        _ => Some("anonymous".to_owned()),
                    })
            }
            Declared::Function(function) => function.id.as_ref().map(|id| id.name.to_string()),
            Declared::DefaultExport(value) => value.as_expression().and_then(named),
        }
    }
}

/// Parentheses are gone from the tree; the TS wrappers are what is left to look through.
pub(crate) fn unwrap_expression<'e, 'a>(expression: &'e Expression<'a>) -> &'e Expression<'a> {
    match expression {
        Expression::TSAsExpression(inner) => unwrap_expression(&inner.expression),
        Expression::TSSatisfiesExpression(inner) => unwrap_expression(&inner.expression),
        Expression::TSNonNullExpression(inner) => unwrap_expression(&inner.expression),
        Expression::TSTypeAssertion(inner) => unwrap_expression(&inner.expression),
        Expression::TSInstantiationExpression(inner) => unwrap_expression(&inner.expression),
        other => other,
    }
}

/// Whether bubbling gives this default export a generated binding: an anonymous function
/// declaration, or any value that is not (a TS wrapper around) an identifier.
pub fn synthesizes_default(export: &ExportDefaultDeclaration<'_>) -> bool {
    match &export.declaration {
        ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
            function.id.is_none() && function.body.is_some()
        }
        declaration => declaration.as_expression().is_some_and(|expression| {
            !matches!(unwrap_expression(expression), Expression::Identifier(_))
        }),
    }
}

/// The top-level [`plan`] of a module-level directive file: its declarations bound twice stay.
/// No function there is a site (the exports are the server functions).
pub fn top_level_plan(program: &Program<'_>) -> Option<Vec<Hoist>> {
    plan(&program.body, List::Scope, None, |_| false)
}

fn bubbled_top_level<'s, 'a>(program: &'s Program<'a>) -> Vec<Top<'s, 'a>> {
    let plan = top_level_plan(program);
    let plan = plan.as_deref();
    let hoisted = |index: usize, statement: &'s Statement<'a>| {
        (hoist(plan, index, statement) == Hoist::Const)
            .then(|| bubbled(statement))
            .flatten()
    };
    let mut top: Vec<Top<'s, 'a>> = program
        .body
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(index, statement)| hoisted(index, statement))
        .map(Top::Hoisted)
        .collect();
    // Overload signatures go with their implementation, named or the default export's.
    for (index, statement) in program
        .body
        .iter()
        .enumerate()
        .filter(|(_, statement)| super::overload_signature(statement).is_none())
    {
        let item = match (statement, hoisted(index, statement)) {
            (Statement::ExportDeclaration(_), Some(function)) => {
                Top::ExportName(function_name(function))
            }
            (Statement::ExportDefaultDeclaration(export), Some(function)) => {
                Top::ExportDefaultName(function_name(function), export.span)
            }
            (_, Some(_)) => continue,
            (Statement::ExportDefaultDeclaration(export), None) if synthesizes_default(export) => {
                Top::ExportDefaultGenerated
            }
            (statement, None) => Top::Kept(statement),
        };
        top.push(item);
    }
    top
}

fn function_name<'s>(function: &'s Function<'_>) -> &'s str {
    function.id.as_ref().map_or("", |id| id.name.as_str())
}

fn variable_declaration<'s, 'a>(
    statement: &'s Statement<'a>,
) -> Option<&'s VariableDeclaration<'a>> {
    match statement {
        Statement::VariableDeclaration(declaration) => Some(declaration),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::VariableDeclaration(declaration) => Some(declaration),
            _ => None,
        },
        _ => None,
    }
}

struct Tracer<'s, 'a> {
    /// Top-level single-name bindings; a later declaration of a name replaces an earlier one.
    bindings: FxHashMap<&'s str, Declared<'s, 'a>>,
    /// Top-level names that are only types (an interface, a type alias, a type-only import):
    /// TypeScript erases their exports.
    types: FxHashSet<&'s str>,
    default_value: Option<&'s ExportDefaultDeclarationKind<'a>>,
    unique: Vec<(Binding, Declared<'s, 'a>)>,
    /// Each binding's index in `unique`, so pushing an export costs one lookup.
    indices: FxHashMap<Binding, usize>,
    exported: Vec<(String, usize)>,
    /// The names in `exported`, for [`Tracer::is_traced`].
    traced: FxHashSet<String>,
    /// Each name [`Tracer::trace`] has walked through, and its answer.
    traces: FxHashMap<&'s str, Option<Declared<'s, 'a>>>,
}

impl<'s, 'a> Tracer<'s, 'a> {
    /// Follows identifier initializers to the declarator holding the terminal value. Every
    /// name the walk passes gets the same answer and keeps it in `traces`, so a later walk
    /// stops at the first name already answered: n exports along one chain cost O(n), not one
    /// re-walk of the chain each.
    fn trace(&mut self, name: &'s str) -> Option<Declared<'s, 'a>> {
        let mut path = Vec::new();
        let mut seen = FxHashSet::default();
        let mut current = name;
        let answer = loop {
            solid_kernel::work::tick();
            if let Some(&known) = self.traces.get(current) {
                break known;
            }
            // A cycle: no terminal value, for every name on it and every name leading to it.
            if !seen.insert(current) {
                break None;
            }
            path.push(current);
            let Some(&declared) = self.bindings.get(current) else {
                break None;
            };
            if let Declared::Variable(declarator) = declared {
                let Some(init) = declarator.init.as_ref() else {
                    break None;
                };
                if let Expression::Identifier(identifier) = unwrap_expression(init) {
                    current = identifier.name.as_str();
                    continue;
                }
            }
            break Some(declared);
        };
        for name in path {
            self.traces.insert(name, answer);
        }
        answer
    }

    fn push(&mut self, exported: String, declared: Declared<'s, 'a>) {
        let binding = declared.binding();
        let index = *self.indices.entry(binding).or_insert_with(|| {
            self.unique.push((binding, declared));
            self.unique.len() - 1
        });
        self.traced.insert(exported.clone());
        self.exported.push((exported, index));
    }

    fn push_traced(&mut self, exported: String, name: &'s str) {
        if let Some(declared) = self.trace(name) {
            self.push(exported, declared);
        }
    }

    fn is_traced(&self, name: &str) -> bool {
        self.traced.contains(name)
    }

    /// A name only a type binds (and no value): TypeScript erases its export.
    fn is_type(&self, name: &str) -> bool {
        self.types.contains(name)
    }
}

/// `export { type n }`, or `export { T }` of a name only a type binds: TypeScript erases the
/// specifier, whatever else the name binds, so nothing registers it.
fn erased_specifier(specifier: &ExportSpecifier<'_>, tracer: &Tracer<'_, '_>) -> bool {
    specifier.export_kind == ImportOrExportKind::Type
        || specifier
            .local
            .identifier_name()
            .is_some_and(|local| tracer.is_type(&local))
}

/// `export default interface I {}`, or `export default T` of a name only a type binds.
fn erased_default(declaration: &ExportDefaultDeclarationKind<'_>, tracer: &Tracer<'_, '_>) -> bool {
    match declaration {
        ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => true,
        declaration => declaration.as_expression().is_some_and(|expression| {
            matches!(expression, Expression::Identifier(identifier) if tracer.is_type(&identifier.name))
        }),
    }
}

/// The top-level names only a type binds: an interface, a type alias or a type-only import,
/// and no value (a merged `class C {}` and `interface C {}` export the class, and so does a
/// merged type and `var`, the `var` in a nested statement included: it is module-scoped).
fn type_names<'s>(program: &'s Program<'_>) -> FxHashSet<&'s str> {
    let mut types = FxHashSet::default();
    let mut values = FxHashSet::default();
    super::bubbling::var_names(&program.body, &mut |name| {
        values.insert(name);
    });
    for statement in &program.body {
        solid_kernel::work::tick();
        match statement {
            Statement::ImportDeclaration(import) => {
                let all = import.import_kind == ImportOrExportKind::Type;
                for specifier in import.specifiers.iter().flatten() {
                    let typed = match specifier {
                        ImportDeclarationSpecifier::ImportSpecifier(it) => {
                            all || it.import_kind == ImportOrExportKind::Type
                        }
                        _ => all,
                    };
                    let name = specifier.local().name.as_str();
                    if typed {
                        types.insert(name);
                    } else {
                        values.insert(name);
                    }
                }
            }
            Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                    values.extend(function.id.as_ref().map(|id| id.name.as_str()));
                }
                ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                    values.extend(class.id.as_ref().map(|id| id.name.as_str()));
                }
                _ => {}
            },
            Statement::ExportDeclaration(export) => {
                declared_names(&export.declaration, &mut types, &mut values);
            }
            statement => {
                if let Some(declaration) = statement.as_declaration() {
                    declared_names(declaration, &mut types, &mut values);
                }
            }
        }
    }
    types.retain(|name| !values.contains(name));
    types
}

/// Sorts the names a top-level declaration binds into types and values.
fn declared_names<'s>(
    declaration: &'s Declaration<'_>,
    types: &mut FxHashSet<&'s str>,
    values: &mut FxHashSet<&'s str>,
) {
    match declaration {
        Declaration::TSInterfaceDeclaration(it) => {
            types.insert(it.id.name.as_str());
        }
        Declaration::TSTypeAliasDeclaration(it) => {
            types.insert(it.id.name.as_str());
        }
        Declaration::VariableDeclaration(it) => {
            for declarator in &it.declarations {
                for id in declarator.id.get_binding_identifiers() {
                    values.insert(id.name.as_str());
                }
            }
        }
        Declaration::FunctionDeclaration(it) => {
            values.extend(it.id.as_ref().map(|id| id.name.as_str()));
        }
        Declaration::ClassDeclaration(it) => {
            values.extend(it.id.as_ref().map(|id| id.name.as_str()));
        }
        Declaration::TSEnumDeclaration(it) => {
            values.insert(it.id.name.as_str());
        }
        Declaration::TSNamespaceDeclaration(it) => {
            values.insert(it.id.name.as_str());
        }
        Declaration::TSImportEqualsDeclaration(it) => {
            values.insert(it.id.name.as_str());
        }
        Declaration::TSGlobalDeclaration(_) | Declaration::TSExternalModuleDeclaration(_) => {}
    }
}

pub(crate) fn analyze(program: &Program<'_>) -> (ModuleExports, Option<UnsupportedExport>) {
    let top = bubbled_top_level(program);
    let mut tracer = Tracer {
        bindings: FxHashMap::default(),
        types: type_names(program),
        default_value: None,
        unique: Vec::new(),
        indices: FxHashMap::default(),
        exported: Vec::new(),
        traced: FxHashSet::default(),
        traces: FxHashMap::default(),
    };
    for item in &top {
        match item {
            Top::Hoisted(function) => {
                tracer
                    .bindings
                    .insert(function_name(function), Declared::Function(function));
            }
            Top::Kept(statement) => {
                for declarator in variable_declaration(statement)
                    // `declare const x = 1` is erased: no binding at run time.
                    .filter(|declaration| !declaration.declare)
                    .into_iter()
                    .flat_map(|declaration| &declaration.declarations)
                {
                    if let BindingPattern::BindingIdentifier(id) = &declarator.id {
                        tracer
                            .bindings
                            .insert(id.name.as_str(), Declared::Variable(declarator));
                    }
                }
            }
            _ => {}
        }
    }
    tracer.default_value = program.body.iter().find_map(|statement| match statement {
        Statement::ExportDefaultDeclaration(export) if synthesizes_default(export) => {
            Some(&export.declaration)
        }
        _ => None,
    });

    for item in &top {
        match item {
            Top::Kept(Statement::ExportDefaultDeclaration(export)) => {
                if let Some(expression) = export.declaration.as_expression()
                    && let Expression::Identifier(identifier) = unwrap_expression(expression)
                {
                    tracer.push_traced("default".to_owned(), identifier.name.as_str());
                }
            }
            Top::ExportDefaultName(name, _) => tracer.push_traced("default".to_owned(), name),
            Top::ExportDefaultGenerated => {
                let value = tracer
                    .default_value
                    .expect("a synthesized default has a value");
                tracer.push("default".to_owned(), Declared::DefaultExport(value));
            }
            Top::Kept(Statement::ExportNamedDeclaration(export)) => {
                if export.export_kind == ImportOrExportKind::Type {
                    continue;
                }
                for specifier in &export.specifiers {
                    if erased_specifier(specifier, &tracer) {
                        continue;
                    }
                    if let Some(local) = specifier.local.identifier_name() {
                        tracer.push_traced(export_specifier_name(specifier), local.as_str());
                    }
                }
            }
            Top::ExportName(name) => tracer.push_traced((*name).to_owned(), name),
            Top::Kept(Statement::ExportDeclaration(export)) => match &export.declaration {
                Declaration::VariableDeclaration(declaration) if !declaration.declare => {
                    for declarator in &declaration.declarations {
                        if let BindingPattern::BindingIdentifier(id) = &declarator.id {
                            tracer.push_traced(id.name.to_string(), id.name.as_str());
                        }
                    }
                }
                // A function declaration bubbling left in place (its name is bound twice):
                // the export is whatever else binds the name.
                Declaration::FunctionDeclaration(function) => {
                    if let Some(id) = &function.id
                        && function.body.is_some()
                    {
                        tracer.push_traced(id.name.to_string(), id.name.as_str());
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    let unsupported = check_supported_exports(&top, &tracer);
    let mut seen: FxHashMap<String, u32> = FxHashMap::default();
    let bindings = tracer
        .unique
        .iter()
        .map(|&(binding, declared)| {
            let name = declared.name();
            // The generated default binding's name is unique by construction.
            let ordinal = match &name {
                None => 0,
                Some(name) => match seen.get_mut(name) {
                    Some(count) => {
                        *count += 1;
                        *count
                    }
                    None => {
                        seen.insert(name.clone(), 0);
                        0
                    }
                },
            };
            ExportedBinding {
                binding,
                name,
                ordinal,
                not_a_function: declared.not_a_function(),
            }
        })
        .collect();
    let exports = ModuleExports {
        bindings,
        exported: tracer.exported,
        synthesizes_default: tracer.default_value.is_some(),
    };
    (exports, unsupported)
}

/// The first export the pass cannot register, in bubbled order.
fn check_supported_exports(
    top: &[Top<'_, '_>],
    tracer: &Tracer<'_, '_>,
) -> Option<UnsupportedExport> {
    for item in top {
        let statement = match item {
            Top::Kept(statement) => statement,
            Top::ExportName(name) => {
                if !tracer.is_traced(name) {
                    return Some(UnsupportedExport {
                        span: Span::default(),
                        name: (*name).to_owned(),
                        reason: UnsupportedReason::NotABinding,
                    });
                }
                continue;
            }
            Top::ExportDefaultName(_, span) => {
                if !tracer.is_traced("default") {
                    return Some(UnsupportedExport {
                        span: *span,
                        name: "default".to_owned(),
                        reason: UnsupportedReason::NotABinding,
                    });
                }
                continue;
            }
            Top::Hoisted(_) | Top::ExportDefaultGenerated => continue,
        };
        match statement {
            Statement::ExportAllDeclaration(export) => {
                if export.export_kind == ImportOrExportKind::Type {
                    continue;
                }
                let name = export
                    .exported
                    .as_ref()
                    .and_then(|exported| exported.identifier_name())
                    .map_or_else(|| "*".to_owned(), |name| name.to_string());
                return Some(UnsupportedExport {
                    span: export.span,
                    name,
                    reason: UnsupportedReason::ReExport {
                        source: export.source.value.display().to_string(),
                    },
                });
            }
            Statement::ExportFromDeclaration(export) => {
                if export.export_kind == ImportOrExportKind::Type {
                    continue;
                }
                if let Some(specifier) = export
                    .specifiers
                    .iter()
                    .find(|specifier| specifier.export_kind != ImportOrExportKind::Type)
                {
                    return Some(UnsupportedExport {
                        span: specifier.span,
                        name: export_specifier_name(specifier),
                        reason: UnsupportedReason::ReExport {
                            source: export.source.value.display().to_string(),
                        },
                    });
                }
            }
            Statement::ExportNamedDeclaration(export) => {
                if export.export_kind == ImportOrExportKind::Type {
                    continue;
                }
                for specifier in &export.specifiers {
                    if erased_specifier(specifier, tracer) {
                        continue;
                    }
                    let name = export_specifier_name(specifier);
                    if !tracer.is_traced(&name) {
                        return Some(UnsupportedExport {
                            span: specifier.span,
                            name,
                            reason: UnsupportedReason::NotABinding,
                        });
                    }
                }
            }
            Statement::ExportDeclaration(export) => {
                if let Some(unsupported) = check_exported_declaration(&export.declaration, tracer) {
                    return Some(unsupported);
                }
            }
            Statement::ExportDefaultDeclaration(export) => {
                if tracer.is_traced("default") || erased_default(&export.declaration, tracer) {
                    continue;
                }
                let reason = match &export.declaration {
                    ExportDefaultDeclarationKind::ClassDeclaration(_) => {
                        UnsupportedReason::Declaration { kind: "a class" }
                    }
                    // Every other default form got a binding from bubbling, so what is left
                    // untraced is a TS declaration with no runtime value.
                    _ => UnsupportedReason::NotABinding,
                };
                return Some(UnsupportedExport {
                    span: export.span,
                    name: "default".to_owned(),
                    reason,
                });
            }
            _ => {}
        }
    }
    None
}

fn check_exported_declaration(
    declaration: &Declaration<'_>,
    tracer: &Tracer<'_, '_>,
) -> Option<UnsupportedExport> {
    match declaration {
        // Left in place by bubbling (its name is bound twice), so only what else binds the
        // name can be registered.
        Declaration::FunctionDeclaration(function)
            if function.body.is_some()
                && function
                    .id
                    .as_ref()
                    .is_some_and(|id| !tracer.is_traced(&id.name)) =>
        {
            Some(UnsupportedExport {
                span: function.span,
                name: function
                    .id
                    .as_ref()
                    .map_or_else(String::new, |id| id.name.to_string()),
                reason: UnsupportedReason::NotABinding,
            })
        }
        Declaration::VariableDeclaration(variable) => {
            // `export declare const x: number` is ambient and erased.
            if variable.declare {
                return None;
            }
            for declarator in &variable.declarations {
                let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                    return Some(UnsupportedExport {
                        span: declarator.span,
                        name: "this export".to_owned(),
                        reason: UnsupportedReason::DestructuringPattern,
                    });
                };
                let reason = if declarator.init.is_none() {
                    UnsupportedReason::NoInitializer
                } else if !tracer.is_traced(&id.name) {
                    UnsupportedReason::NotABinding
                } else {
                    continue;
                };
                return Some(UnsupportedExport {
                    span: declarator.span,
                    name: id.name.to_string(),
                    reason,
                });
            }
            None
        }
        Declaration::ClassDeclaration(class) => (!class.declare).then(|| UnsupportedExport {
            span: class.span,
            name: class
                .id
                .as_ref()
                .map_or_else(|| "this class".to_owned(), |id| id.name.to_string()),
            reason: UnsupportedReason::Declaration { kind: "a class" },
        }),
        // Ambient (`export declare enum`, `export declare namespace`) and type-only namespaces
        // are erased.
        Declaration::TSEnumDeclaration(declared) if declared.declare => None,
        Declaration::TSNamespaceDeclaration(declared) if !is_instantiated(declared) => None,
        Declaration::TSEnumDeclaration(declared) => Some(UnsupportedExport {
            span: declared.span,
            name: declared.id.name.to_string(),
            reason: UnsupportedReason::Declaration { kind: "an enum" },
        }),
        Declaration::TSNamespaceDeclaration(declared) => Some(UnsupportedExport {
            span: declared.span,
            name: declared.id.name.to_string(),
            reason: UnsupportedReason::Declaration {
                kind: "a namespace",
            },
        }),
        Declaration::TSExternalModuleDeclaration(_) | Declaration::TSImportEqualsDeclaration(_) => {
            Some(UnsupportedExport {
                span: declaration.span(),
                name: "this export".to_owned(),
                reason: UnsupportedReason::NotABinding,
            })
        }
        // Function declarations are bubbled away; `type` and `interface` are erased.
        _ => None,
    }
}

/// Whether a namespace has a runtime value (TypeScript's "instantiated" namespace): it is not
/// ambient and declares a value. Types, interfaces, ambient declarations, type-only
/// exports and nested type-only namespaces are erased with it.
fn is_instantiated(namespace: &TSNamespaceDeclaration<'_>) -> bool {
    if namespace.declare {
        return false;
    }
    let block = match &namespace.body {
        TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => return is_instantiated(inner),
        TSNamespaceDeclarationBody::TSModuleBlock(block) => block,
    };
    block.body.iter().any(|statement| match statement {
        Statement::TSTypeAliasDeclaration(_) | Statement::TSInterfaceDeclaration(_) => false,
        Statement::TSNamespaceDeclaration(inner) => is_instantiated(inner),
        Statement::ExportNamedDeclaration(export) => {
            export.export_kind != ImportOrExportKind::Type
                && export
                    .specifiers
                    .iter()
                    .any(|specifier| specifier.export_kind != ImportOrExportKind::Type)
        }
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::TSTypeAliasDeclaration(_) | Declaration::TSInterfaceDeclaration(_) => {
                false
            }
            Declaration::TSNamespaceDeclaration(inner) => is_instantiated(inner),
            declaration => !declaration.declare(),
        },
        Statement::FunctionDeclaration(function) => !function.declare,
        Statement::ClassDeclaration(class) => !class.declare,
        Statement::VariableDeclaration(variable) => !variable.declare,
        Statement::TSEnumDeclaration(declared) => !declared.declare,
        Statement::EmptyStatement(_) => false,
        _ => true,
    })
}

fn export_specifier_name(specifier: &ExportSpecifier<'_>) -> String {
    match &specifier.exported {
        ModuleExportName::StringLiteral(literal) => literal.value.display().to_string(),
        other => other
            .identifier_name()
            .map(|name| name.to_string())
            .unwrap_or_default(),
    }
}

/// Whether [`commonjs_export`] reads the module's scopes: a file that is not an ES module (a
/// classic script, or CommonJS: `.cjs`, `.cts`), has no ES `import` or `export`, and spells
/// `exports`. Only there can a reference be CommonJS's.
pub(crate) fn reads_commonjs_scopes(program: &Program<'_>) -> bool {
    !program.source_type.is_module()
        && !has_es_module_syntax(program)
        && program.source_text.contains("exports")
}

/// An ES `import` or `export` (not TypeScript's `export =` or `export as namespace`): the
/// file's ES exports are what registers, whatever else it does.
fn has_es_module_syntax(program: &Program<'_>) -> bool {
    program.body.iter().any(|statement| {
        statement
            .as_module_declaration()
            .is_some_and(|declaration| {
                !matches!(
                    declaration,
                    ModuleDeclaration::TSExportAssignment(_)
                        | ModuleDeclaration::TSNamespaceExportDeclaration(_)
                )
            })
    })
}

/// The first CommonJS export of a module-level directive file, in source order (#205):
/// TypeScript's `export = value`, or, in a file [`reads_commonjs_scopes`] holds, a reference to
/// CommonJS's own `exports` or `module` (`exports.x = …`, `module.exports = …`): one no
/// declaration of the file binds, or only an ambient one (`declare const module: any`, how
/// TypeScript types CommonJS's). A name the file binds (a parameter, a `catch` parameter, a
/// local, an import, `import exports = require(…)`) is its own, and a `typeof` test of the
/// global alone (`typeof exports === "object"`) exports nothing. Such a file has no ES export,
/// so it registers nothing and its client build exports nothing, while its server build runs
/// as written: every call from the client would fail. `scoping` is the module's, built where
/// [`reads_commonjs_scopes`] holds.
pub(crate) fn commonjs_export(
    program: &Program<'_>,
    scoping: &Scoping,
) -> Option<UnsupportedExport> {
    let unsupported = |span, name: &str| UnsupportedExport {
        span,
        name: name.to_owned(),
        reason: UnsupportedReason::CommonJs,
    };
    let assignment = program.body.iter().find_map(|statement| match statement {
        Statement::TSExportAssignment(assignment) => Some(unsupported(assignment.span, "export =")),
        _ => None,
    });
    if !reads_commonjs_scopes(program) {
        return assignment;
    }
    struct First<'s> {
        scoping: &'s Scoping,
        found: Option<(Span, &'static str)>,
    }
    impl First<'_> {
        /// CommonJS's own `name`: bound by no declaration of the file, or by an ambient one.
        fn global(&self, identifier: &IdentifierReference<'_>, name: &str) -> bool {
            if identifier.name != name {
                return false;
            }
            // Scopes are built wherever this walk runs; without them, nothing is proven bound.
            let Some(reference) = identifier.reference_id.get() else {
                return true;
            };
            match self.scoping.get_reference(reference).symbol_id() {
                None => true,
                Some(symbol) => self.scoping.symbol_flags(symbol).is_ambient(),
            }
        }

        /// `exports`, or `module.exports` (`module["exports"]` too).
        fn commonjs(&self, expression: &Expression<'_>) -> Option<(Span, &'static str)> {
            match expression {
                Expression::Identifier(identifier) if self.global(identifier, "exports") => {
                    Some((identifier.span, "exports"))
                }
                expression => {
                    let member = expression.as_member_expression()?;
                    let Expression::Identifier(object) = member.object() else {
                        return None;
                    };
                    (self.global(object, "module")
                        && member
                            .static_property_name()
                            .is_some_and(|key| key == "exports"))
                    .then(|| (member.span(), "module.exports"))
                }
            }
        }
    }
    impl<'a> Visit<'a> for First<'_> {
        fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
            solid_kernel::work::tick();
        }

        fn visit_expression(&mut self, expression: &Expression<'a>) {
            if self.found.is_some() {
                return;
            }
            if let Expression::UnaryExpression(unary) = expression
                && unary.operator == UnaryOperator::Typeof
                && self.commonjs(&unary.argument).is_some()
            {
                return;
            }
            if let Some(found) = self.commonjs(expression) {
                self.found = Some(found);
                return;
            }
            walk::walk_expression(self, expression);
        }

        fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
            if self.found.is_some() {
                return;
            }
            let found = match target {
                SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier)
                    if self.global(identifier, "exports") =>
                {
                    Some((identifier.span, "exports"))
                }
                target => target
                    .as_member_expression()
                    .and_then(|member| match member.object() {
                        Expression::Identifier(object)
                            if self.global(object, "module")
                                && member
                                    .static_property_name()
                                    .is_some_and(|key| key == "exports") =>
                        {
                            Some((member.span(), "module.exports"))
                        }
                        _ => None,
                    }),
            };
            if found.is_some() {
                self.found = found;
                return;
            }
            walk::walk_simple_assignment_target(self, target);
        }
    }
    let mut first = First {
        scoping,
        found: None,
    };
    first.visit_program(program);
    let reference = first.found.map(|(span, name)| unsupported(span, name));
    [reference, assignment]
        .into_iter()
        .flatten()
        .min_by_key(|found| found.span.start)
}

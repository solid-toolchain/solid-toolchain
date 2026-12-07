//! Ruling UC's summaries of a module (`IMPLEMENTER-CHECKLIST.md`, "Ruling UC"): its exported
//! context hooks ([`context_hooks`]) and the context providers its JSX renders
//! ([`providers`]). Both depend on the module's text alone: a project host keeps them in the
//! module's summary, resolves them across modules and answers an importer's question about a
//! hook's call (`solid_project::query::ConstantQuery::provided_hook`).
//!
//! **A context hook** is an exported function with no parameter whose call, in its own module,
//! F1 proves completes normally ([`crate::effects::Oracle`]'s `returns` proof, with the
//! module's own reach, its own built-ins, its own imports: none of another module's is
//! initialized or completes, parameters none), under ruling UC's oracle ([`Uc`]) and nothing
//! else:
//!
//! - every `useContext(C)` of `solid-js` it (or a function of the module it calls by name, at
//!   most [`WRAPPERS`] calls deep) makes reads a context `C` this module declares as a `const`
//!   that `solid-js`'s `createContext` creates with no default, or an `undefined` or `null`
//!   one ([`contexts`]); under UC (an importer renders the hook's caller beneath a provider of
//!   `C` whose value is neither `undefined` nor `null`) Solid 2.0.4's `getContext` returns that
//!   value;
//! - a branch guarding against a `const` holding such a result (`if (v === undefined)`,
//!   `== null`, `=== null`, either side; `v` through `?? undefined`, `?? null` or a call of
//!   such a function of the module) never runs under UC (`Completion`'s guards); `!v` is none
//!   (a provided `0`, `""` or `false` takes it);
//! - the module finished evaluating before the hook runs (an importer's call of it runs after
//!   its import is initialized as `Initialized::Evaluated` is: the host checks that), so its
//!   module-level bindings are initialized;
//! - nothing else that may complete abruptly: no member read of the value (a getter), no
//!   call of another module's code (another module's hook included), no argument, no
//!   `try`/`finally`, no loop, no other `throw`.
//!
//! It records nothing about the returned value. It holds in the client build and in the server
//! build (both proven), development and production alike: the server's `useContext` rethrows
//! only what `getContext` throws.
//!
//! Whether `useContext`, `createContext` and the module's other Solid imports are Solid 2.0.4's
//! is the host's to prove (the module's resolver sends `solid-js` to the installed package):
//! the summary assumes it, the host checks it before answering.
//!
//! **A provider** is a tag `<C value={…}>` naming an import (its specifier and imported name)
//! or a module-level binding, with a `value` attribute that is not visibly `undefined`, `null`
//! or `void …`, and no spread attribute (which may override it).

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::{operator::UnaryOperator, symbol::SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::calls::{Calls, FnId, Host};
use crate::effects::{Ask, Builds, Completion, Context, Oracle, Uc};
use crate::imports::Imports;
use crate::jsx::JsxFacts;
use crate::modes::{Modes, Run};

/// How many calls of the module's own functions a hook may make below it (a wrapper hook over
/// `useContext(C) ?? undefined`, …).
pub const WRAPPERS: u32 = 3;

/// An exported context hook ([module documentation](self)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextHook {
    /// Its export name (`"default"` for the default export).
    pub name: String,
    /// The names this module exports each context it reads under (empty where it exports
    /// one under none: a provider must then be this module's own), with the context's own
    /// name: `(local, exported names)`, sorted.
    pub contexts: Vec<(String, Vec<String>)>,
}

/// A provider tag ([module documentation](self)).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Provider {
    /// `<C value={…}>`, `C` imported as `name` from `specifier`.
    Import { specifier: String, name: String },
    /// `<C value={…}>`, `C` a module-level binding of this module.
    Local(String),
}

/// Whether [`context_hooks`] may find one in a module of this text: it calls `useContext`.
pub fn wants_hooks(source: &str) -> bool {
    source.contains("useContext") && source.contains("createContext")
}

/// Whether [`providers`] may find one: a `value` attribute.
pub fn wants_providers(source: &str) -> bool {
    source.contains("value")
}

/// The module's exported context hooks ([module documentation](self)), sorted by name.
pub fn context_hooks(program: &Program<'_>, scoping: &Scoping) -> Vec<ContextHook> {
    let imports = Imports::find(program);
    if !imports.imports_solid(&["useContext"]) {
        return Vec::new();
    }
    let contexts = contexts(program, scoping, &imports);
    if contexts.is_empty() {
        return Vec::new();
    }
    let exports = exports(program, scoping);
    let calls = Calls::find(program, scoping, &imports, Host::SOLID);
    if calls.opaque() {
        return Vec::new();
    }
    let intrinsics = crate::intrinsics::Intrinsics::find(program, scoping);
    let jsx = JsxFacts::default();
    let completion = Completion::of(
        program,
        scoping,
        &calls,
        &imports,
        &jsx,
        crate::effects::Attests::default(),
        &|group| intrinsics.intact(group),
    );
    let modes = Modes::find(program, scoping, &imports, None);
    let context = Context::default();
    let is_context = |symbol: SymbolId| contexts.contains_key(&symbol);
    let uc = Uc {
        hook: &|_| false,
        context: &is_context,
        settled: true,
    };
    let ready = |symbol: SymbolId| {
        imports
            .get(symbol)
            .is_some_and(|import| &*import.source == "solid-js")
    };
    let proven = |function: FnId| {
        [Builds::Client, Builds::Server].into_iter().all(|builds| {
            let reach = |span| {
                let reach = modes.of(span);
                match builds {
                    Builds::Client => reach.client,
                    _ => reach.server,
                }
            };
            let oracle = Oracle {
                scoping,
                context: &context,
                reach: &reach as &dyn Fn(oxc_span::Span) -> Run,
                ready: &ready,
                foreign: &|_| false,
                suspends: false,
                allow: None,
                contextual: false,
                flushing: false,
                loaded: false,
                uc: Some(&uc),
            };
            oracle.returns_within(
                &completion,
                function,
                Ask {
                    builds,
                    suspends: false,
                },
                WRAPPERS,
            )
        })
    };
    let functions = functions(program, &calls);
    let mut hooks: Vec<ContextHook> = Vec::new();
    for (name, symbol) in &exports {
        solid_kernel::work::tick();
        let Some(&(function, parameters)) = functions.get(symbol) else {
            continue;
        };
        // A parameter, or a binding written anywhere (`useX = …`): no hook.
        if parameters || scoping.symbol_is_mutated(*symbol) {
            continue;
        }
        let mut read = Vec::new();
        if completion
            .contexts_read(function, WRAPPERS, &mut read)
            .is_none()
            || read.is_empty()
            || !read.iter().all(|symbol| is_context(*symbol))
            || !proven(function)
        {
            continue;
        }
        read.sort_unstable();
        read.dedup();
        let mut named: Vec<(String, Vec<String>)> = read
            .iter()
            .map(|symbol| {
                let (local, _) = &contexts[symbol];
                let mut names: Vec<String> = exports
                    .iter()
                    .filter(|(_, exported)| exported == symbol)
                    .map(|(name, _)| name.clone())
                    .collect();
                names.sort_unstable();
                (local.clone(), names)
            })
            .collect();
        named.sort_unstable();
        hooks.push(ContextHook {
            name: name.clone(),
            contexts: named,
        });
    }
    hooks.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    hooks.dedup_by(|a, b| a.name == b.name);
    hooks
}

/// The module-level function declarations and `const` bindings of a function or arrow
/// literal, by binding, with their function and whether they declare a parameter.
fn functions(program: &Program<'_>, calls: &Calls) -> FxHashMap<SymbolId, (FnId, bool)> {
    let mut found = FxHashMap::default();
    for statement in &program.body {
        solid_kernel::work::tick();
        match statement {
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::FunctionDeclaration(function) => {
                    declared(function, calls, &mut found);
                }
                Declaration::VariableDeclaration(variables) => {
                    bound(variables, calls, &mut found);
                }
                _ => {}
            },
            Statement::ExportDefaultDeclaration(export) => {
                if let ExportDefaultDeclarationKind::FunctionDeclaration(function) =
                    &export.declaration
                {
                    declared(function, calls, &mut found);
                }
            }
            Statement::FunctionDeclaration(function) => declared(function, calls, &mut found),
            Statement::VariableDeclaration(variables) => bound(variables, calls, &mut found),
            _ => {}
        }
    }
    found
}

/// A function's binding, its function, and whether it declares a parameter.
fn entry(
    id: &BindingIdentifier<'_>,
    node: oxc_syntax::node::NodeId,
    parameters: &FormalParameters<'_>,
    calls: &Calls,
    found: &mut FxHashMap<SymbolId, (FnId, bool)>,
) {
    if let Some(symbol) = id.symbol_id.get()
        && let Some(function) = calls.function(node)
    {
        let declares = !parameters.items.is_empty() || parameters.rest.is_some();
        found.insert(symbol, (function, declares));
    }
}

fn declared(function: &Function<'_>, calls: &Calls, found: &mut FxHashMap<SymbolId, (FnId, bool)>) {
    if let Some(id) = &function.id {
        entry(id, function.node_id(), &function.params, calls, found);
    }
}

fn bound(
    variables: &VariableDeclaration<'_>,
    calls: &Calls,
    found: &mut FxHashMap<SymbolId, (FnId, bool)>,
) {
    if variables.kind != VariableDeclarationKind::Const {
        return;
    }
    for declarator in &variables.declarations {
        let BindingPattern::BindingIdentifier(id) = &declarator.id else {
            continue;
        };
        match declarator
            .init
            .as_ref()
            .map(Expression::get_inner_expression)
        {
            Some(Expression::ArrowFunctionExpression(arrow)) => {
                entry(id, arrow.node_id(), &arrow.params, calls, found);
            }
            Some(Expression::FunctionExpression(literal)) => {
                entry(id, literal.node_id(), &literal.params, calls, found);
            }
            _ => {}
        }
    }
}

/// The module's contexts ([module documentation](self)): each module-level `const C =
/// createContext()` (or `createContext(undefined)`, `createContext(null)`, any type
/// arguments) of `solid-js`, by binding, with its name.
fn contexts(
    program: &Program<'_>,
    scoping: &Scoping,
    imports: &Imports,
) -> FxHashMap<SymbolId, (String, ())> {
    let mut found = FxHashMap::default();
    for statement in &program.body {
        let declaration = match statement {
            Statement::VariableDeclaration(declaration) => declaration,
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::VariableDeclaration(declaration) => declaration,
                _ => continue,
            },
            _ => continue,
        };
        if declaration.kind != VariableDeclarationKind::Const || declaration.declare {
            continue;
        }
        for declarator in &declaration.declarations {
            let (BindingPattern::BindingIdentifier(identifier), Some(init)) =
                (&declarator.id, &declarator.init)
            else {
                continue;
            };
            let Some(symbol) = identifier.symbol_id.get() else {
                continue;
            };
            let Expression::CallExpression(call) = init.get_inner_expression() else {
                continue;
            };
            let Expression::Identifier(callee) = call.callee.get_inner_expression() else {
                continue;
            };
            let creates = !call.optional
                && scoping
                    .get_reference(callee.reference_id())
                    .symbol_id()
                    .and_then(|callee| imports.get(callee))
                    .is_some_and(|import| {
                        &*import.source == "solid-js" && import.imported == "createContext"
                    });
            let default_nullish = match call.arguments.as_slice() {
                [] => true,
                [argument] => argument
                    .as_expression()
                    .is_some_and(|argument| nullish(scoping, argument)),
                _ => false,
            };
            if creates && default_nullish {
                found.insert(symbol, (identifier.name.to_string(), ()));
            }
        }
    }
    found
}

/// The global `undefined` (unshadowed) or `null`.
fn nullish(scoping: &Scoping, expression: &Expression<'_>) -> bool {
    match expression.get_inner_expression() {
        Expression::NullLiteral(_) => true,
        Expression::Identifier(identifier) => {
            identifier.name == "undefined"
                && scoping
                    .get_reference(identifier.reference_id())
                    .symbol_id()
                    .is_none()
        }
        _ => false,
    }
}

/// The module's own value exports, by export name, with the module-level binding each names:
/// `export function f`, `export const f = …` (a plain identifier), `export default function f`,
/// `export { f as g }` (no `from`). A re-export is the other module's.
fn exports(program: &Program<'_>, scoping: &Scoping) -> Vec<(String, SymbolId)> {
    let mut found = Vec::new();
    for statement in &program.body {
        match statement {
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::FunctionDeclaration(function) => {
                    if let Some(id) = &function.id
                        && let Some(symbol) = id.symbol_id.get()
                    {
                        found.push((id.name.to_string(), symbol));
                    }
                }
                Declaration::VariableDeclaration(declaration) => {
                    for declarator in &declaration.declarations {
                        if let BindingPattern::BindingIdentifier(id) = &declarator.id
                            && let Some(symbol) = id.symbol_id.get()
                        {
                            found.push((id.name.to_string(), symbol));
                        }
                    }
                }
                _ => {}
            },
            Statement::ExportNamedDeclaration(export) => {
                if export.export_kind.is_type() {
                    continue;
                }
                for specifier in &export.specifiers {
                    if specifier.export_kind.is_type() {
                        continue;
                    }
                    let ModuleExportName::IdentifierReference(local) = &specifier.local else {
                        continue;
                    };
                    if let Some(symbol) = scoping.get_reference(local.reference_id()).symbol_id() {
                        found.push((specifier.exported.name().to_string(), symbol));
                    }
                }
            }
            Statement::ExportDefaultDeclaration(export) => {
                if let ExportDefaultDeclarationKind::FunctionDeclaration(function) =
                    &export.declaration
                    && let Some(id) = &function.id
                    && let Some(symbol) = id.symbol_id.get()
                {
                    found.push(("default".to_owned(), symbol));
                }
            }
            _ => {}
        }
    }
    found
}

/// The provider tags of the module ([module documentation](self)), sorted and deduplicated.
pub fn providers(program: &Program<'_>, scoping: &Scoping) -> Vec<Provider> {
    let imports = Imports::find(program);
    let mut scan = Providers {
        scoping,
        imports: &imports,
        root: scoping.root_scope_id(),
        found: FxHashSet::default(),
    };
    scan.visit_program(program);
    let mut found: Vec<Provider> = scan.found.into_iter().collect();
    found.sort_unstable();
    found
}

struct Providers<'p> {
    scoping: &'p Scoping,
    imports: &'p Imports,
    root: oxc_syntax::scope::ScopeId,
    found: FxHashSet<Provider>,
}

impl Providers<'_> {
    /// `value`'s attribute value is not visibly `undefined`, `null` or `void …`.
    fn provided(&self, value: Option<&JSXAttributeValue<'_>>) -> bool {
        match value {
            None | Some(JSXAttributeValue::StringLiteral(_)) => true,
            Some(JSXAttributeValue::ExpressionContainer(container)) => {
                match container.expression.as_expression() {
                    None => false,
                    Some(expression) => {
                        !nullish(self.scoping, expression)
                            && !matches!(
                                expression.get_inner_expression(),
                                Expression::UnaryExpression(unary)
                                    if unary.operator == UnaryOperator::Void
                            )
                    }
                }
            }
            Some(JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_)) => true,
        }
    }
}

impl<'a> Visit<'a> for Providers<'_> {
    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        solid_kernel::work::tick();
        if let JSXElementName::IdentifierReference(name) = &element.name
            && !element
                .attributes
                .iter()
                .any(|attribute| matches!(attribute, JSXAttributeItem::SpreadAttribute(_)))
        {
            let value = element
                .attributes
                .iter()
                .find_map(|attribute| match attribute {
                    JSXAttributeItem::Attribute(attribute)
                        if matches!(&attribute.name, JSXAttributeName::Identifier(id)
                        if id.name == "value") =>
                    {
                        Some(attribute.value.as_ref())
                    }
                    _ => None,
                });
            if let Some(value) = value
                && self.provided(value)
                && let Some(symbol) = self.scoping.get_reference(name.reference_id()).symbol_id()
            {
                if let Some(import) = self.imports.get(symbol) {
                    if !import.is_namespace() {
                        self.found.insert(Provider::Import {
                            specifier: import.source.to_string(),
                            name: import.imported.clone(),
                        });
                    }
                } else if self.scoping.symbol_scope_id(symbol) == self.root {
                    self.found
                        .insert(Provider::Local(self.scoping.symbol_name(symbol).to_owned()));
                }
            }
        }
        walk::walk_jsx_opening_element(self, element);
    }
}

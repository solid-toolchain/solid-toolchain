//! `solid/removed-api`, the context part: `<Theme.Provider>` where `Theme` is the result of
//! Solid's `createContext` (eslint-plugin-solid 0.20.1's removed-api invalid #25 and #26).
//!
//! Solid 2.0.4's `createContext` returns the provider itself, a function with `id` and
//! `defaultValue` (`solid-js`'s `dist/solid.js`, `solid.dev.js`, `server.js`): it has no
//! `Provider`. `<Theme.Provider>` compiles to `createComponent(Theme.Provider, …)`, which calls
//! `undefined` (a `TypeError` in production, `createComponent: expected a component function`
//! in development, on the client and the server): the element throws wherever it is created,
//! at module evaluation for one written at the top level (the 2026-12-09 evaluation's twins
//! `ctx-025`, `ctx-026`, on the official compiler and ours). The Solid 2 form is `<Theme
//! value={…}>`.
//!
//! The facts:
//!
//! - **The context** (syntax and the imports): a module-level `const` (not exported, never
//!   written) whose initializer is a call of a value import of `createContext` from `solid-js`
//!   (or another such `const`: `const Alias = Theme` names the same object),
//!   under any local name (`import { createContext as cc }`), where the host attests the
//!   specifier Solid 2.0.4's (`CheckCx::solid_host`, `Host::resolves`: no bundler alias or
//!   resolver redirect).
//! - **Nothing gives it a `Provider`**: every value reference to the binding is a JSX tag
//!   (`<Theme>`, `<Theme.X>`) or the argument of Solid's `useContext` (same identity): no
//!   member write, no export, nothing it is handed to. (A program that defines `Provider` on
//!   `Function.prototype` is not modeled: no Solid program does.)
//! - **TypeScript** (TS2339 on the member, `report_where_accepted`): with Solid's types the
//!   member is TypeScript's error in a file it checks; reported in a file it does not check,
//!   and elsewhere only where the type layer says it reports none there.
//!
//! No fix: the `value` prop moves to the context's own tag, but its children and closing tag
//! too; the message says what to write.
//!
//! Cost: the module's top-level statements; only with such a context, one walk of the module
//! counting the references in JSX tags and `useContext` calls.

use oxc_ast::ast::{
    Argument, BindingPattern, CallExpression, Expression, JSXElementName,
    JSXMemberExpressionObject, Statement, VariableDeclarationKind,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::SymbolId;
use oxc_span::GetSpan;
use rustc_hash::FxHashMap;

use crate::CheckCx;

/// TypeScript's error for a member the type does not declare.
const TS_NO_PROPERTY: u32 = 2339;

pub(super) fn run(cx: &mut CheckCx<'_, '_>) {
    if !cx.source().contains("createContext") || !cx.source().contains(".Provider") {
        return;
    }
    let host = cx.solid_host();
    // The import bindings of Solid's `createContext` and `useContext`.
    let solid = |name: &str| -> Vec<SymbolId> {
        cx.imports()
            .iter()
            .filter(|(_, import)| {
                import.imported == name
                    && &*import.source == "solid-js"
                    && host.resolves(&import.source)
            })
            .map(|(symbol, _)| symbol)
            .collect()
    };
    let create = solid("createContext");
    if create.is_empty() {
        return;
    }
    let use_context = solid("useContext");
    let scoping = &cx.facts.scoping;
    // Module-level `const`s bound to a `createContext(…)` call (not exported), or to another
    // such `const` (`const Alias = Theme`: the same object, review-a), each with its group's
    // first context.
    let mut contexts: FxHashMap<SymbolId, usize> = FxHashMap::default();
    let mut groups: FxHashMap<SymbolId, SymbolId> = FxHashMap::default();
    for statement in &cx.module.program.body {
        let Statement::VariableDeclaration(declaration) = statement else {
            continue;
        };
        if declaration.kind != VariableDeclarationKind::Const {
            continue;
        }
        for declarator in &declaration.declarations {
            let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                continue;
            };
            let Some(symbol) = id.symbol_id.get() else {
                continue;
            };
            // An alias of a context declared above: its reference here gives it nothing.
            if let Some(Expression::Identifier(aliased)) = declarator.init.as_ref()
                && let Some(aliased) = aliased
                    .reference_id
                    .get()
                    .and_then(|reference| scoping.get_reference(reference).symbol_id())
                && let Some(&group) = groups.get(&aliased)
            {
                *contexts.entry(aliased).or_default() += 1;
                contexts.insert(symbol, 0);
                groups.insert(symbol, group);
                continue;
            }
            let Some(Expression::CallExpression(call)) = declarator.init.as_ref() else {
                continue;
            };
            let Expression::Identifier(callee) = call.callee.without_parentheses() else {
                continue;
            };
            let called = callee
                .reference_id
                .get()
                .and_then(|reference| scoping.get_reference(reference).symbol_id());
            if !called.is_some_and(|symbol| create.contains(&symbol)) {
                continue;
            }
            contexts.insert(symbol, 0);
            groups.insert(symbol, symbol);
        }
    }
    if contexts.is_empty() {
        return;
    }
    let mut walk = Uses {
        scoping,
        contexts: &mut contexts,
        use_context: &use_context,
        providers: Vec::new(),
        opening: true,
    };
    walk.visit_program(&cx.module.program);
    let providers = std::mem::take(&mut walk.providers);
    // Every value reference of every name of the object is one counted: nothing else may give
    // it a `Provider`.
    let counted = |symbol: SymbolId| {
        let values = scoping
            .get_resolved_references(symbol)
            .filter(|reference| reference.is_value())
            .count();
        contexts.get(&symbol) == Some(&values)
    };
    for (symbol, span, name) in providers {
        let group = groups[&symbol];
        if !groups
            .iter()
            .filter(|(_, other)| **other == group)
            .all(|(member, _)| counted(*member))
        {
            continue;
        }
        let message = format!(
            "`{name}.Provider` is `undefined` in Solid 2: a context is its own provider \
             (`createContext` returns it), so creating this element throws; write \
             `<{name} value={{…}}>`."
        );
        let diagnostic = cx.diagnostic(span, message, Vec::new());
        cx.report_where_accepted(&[TS_NO_PROPERTY], span, diagnostic);
    }
}

/// The walk counting each context's references in JSX tags and `useContext(context)` calls,
/// and finding the `<Context.Provider>` tags.
struct Uses<'u> {
    scoping: &'u oxc_semantic::Scoping,
    contexts: &'u mut FxHashMap<SymbolId, usize>,
    use_context: &'u [SymbolId],
    /// Each `<Context.Provider>` opening tag: the context, the tag's span, its name.
    providers: Vec<(SymbolId, oxc_span::Span, String)>,
    /// The name walked is an opening tag's (a closing tag's is counted, not reported).
    opening: bool,
}

impl Uses<'_> {
    fn context(&self, reference: Option<oxc_syntax::reference::ReferenceId>) -> Option<SymbolId> {
        reference
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
            .filter(|symbol| self.contexts.contains_key(symbol))
    }

    fn count(&mut self, symbol: SymbolId) {
        if let Some(count) = self.contexts.get_mut(&symbol) {
            *count += 1;
        }
    }
}

impl<'a> Visit<'a> for Uses<'_> {
    fn visit_jsx_opening_element(&mut self, element: &oxc_ast::ast::JSXOpeningElement<'a>) {
        self.opening = true;
        walk::walk_jsx_opening_element(self, element);
    }

    fn visit_jsx_closing_element(&mut self, element: &oxc_ast::ast::JSXClosingElement<'a>) {
        self.opening = false;
        walk::walk_jsx_closing_element(self, element);
    }

    fn visit_jsx_element_name(&mut self, name: &JSXElementName<'a>) {
        solid_kernel::work::tick();
        match name {
            JSXElementName::IdentifierReference(identifier) => {
                if let Some(symbol) = self.context(identifier.reference_id.get()) {
                    self.count(symbol);
                }
            }
            JSXElementName::MemberExpression(member) => {
                // `<Theme.Provider>` (one level: `Theme.a.b` reads a member's member).
                if let JSXMemberExpressionObject::IdentifierReference(object) = &member.object
                    && let Some(symbol) = self.context(object.reference_id.get())
                {
                    self.count(symbol);
                    if self.opening && member.property.name == "Provider" {
                        self.providers
                            .push((symbol, member.span(), object.name.to_string()));
                    }
                }
            }
            _ => {}
        }
        walk::walk_jsx_element_name(self, name);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        solid_kernel::work::tick();
        if let Expression::Identifier(callee) = &call.callee
            && let [Argument::Identifier(argument)] = call.arguments.as_slice()
        {
            let solid = callee
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| self.use_context.contains(&symbol));
            if solid && let Some(symbol) = self.context(argument.reference_id.get()) {
                self.count(symbol);
            }
        }
        walk::walk_call_expression(self, call);
    }
}

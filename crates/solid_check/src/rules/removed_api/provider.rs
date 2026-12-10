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
//! - **A holder** (review lane-a F5; review 4 F5: a key may hold a `createContext(…)` call
//!   in place, a context only the holder reaches): a module-level `const` (not exported) bound to an object
//!   literal of plain data properties with static keys (no spread, method, accessor or computed
//!   key) one or more of which holds a context (`{ Theme }`, `{ t: Theme }`), every value
//!   reference to which is `holder.key` for such a key, as a JSX tag's object
//!   (`<holder.key.Provider>`, `<holder.key>`), a call's callee object
//!   (`holder.key.Provider(…)`) or the argument of Solid's `useContext`: nothing else reads the
//!   holder, so nothing writes the context through it (no `this` of a method call either).
//! - **Nothing gives it a `Provider`**: every value reference to the binding is a JSX tag
//!   (`<Theme>`, `<Theme.X>`), the object of a call's callee (`Theme.Provider(…)`), a holder's
//!   property value or the argument of Solid's `useContext` (same identity): no member write,
//!   no export, nothing it is handed to. (A program that defines `Provider` on
//!   `Function.prototype` is not modeled: no Solid program does.)
//! - **Solid 2 runs it**: every copy of `solid-js` the module can load is proven Solid 2
//!   ([`Ask::SolidTwo`]: each exports `isEqual`, which no 1.x release does; the project host's
//!   resolver), in a compile host too, whose `createContext` is still the installed package's
//!   (review 5 B6: a legacy package of a mixed workspace links 1.x). A Solid 1 module, or one
//!   with no Solid installed (a lint fixture), has a context with a `Provider`, or runs
//!   nowhere: silent.
//! - **TypeScript** (TS2339 on the member, `report_where_accepted`): with Solid's types the
//!   member is TypeScript's error in a file it checks; reported in a file it does not check,
//!   and elsewhere only where the type layer says it reports none there.
//!
//! A call `Theme.Provider(…)` (or through a holder) calls `undefined` as well. Neither is
//! reported in code no build runs (`if (false) …`, a local function nothing calls:
//! `CheckCx::dead`; an exported component is not), and the message says
//! what Solid 2 lacks (no `Provider` to call or render), not when a throw comes (an argument
//! may throw first: review 6 B10).
//!
//! No fix: the `value` prop moves to the context's own tag, but its children and closing tag
//! too; the message says what to write.
//!
//! Cost: the module's top-level statements; only with such a context, one walk of the module
//! counting the references in JSX tags and `useContext` calls.

use oxc_ast::ast::{
    BindingPattern, CallExpression, Expression, JSXElementName, JSXMemberExpressionObject,
    ObjectPropertyKind, PropertyKey, Statement, VariableDeclarationKind,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::SymbolId;
use oxc_span::GetSpan;
use rustc_hash::FxHashMap;

use crate::CheckCx;
use crate::types::{Ask, Question, TypeScope};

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
    let Some(&first) = create.first() else {
        return;
    };
    // The import's token, where the host proves which Solid the module loads (`Ask::SolidTwo`).
    let create_import = cx
        .imports()
        .iter()
        .find(|(symbol, _)| *symbol == first)
        .map(|(symbol, import)| (cx.facts.scoping.symbol_span(symbol), import.clone()));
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
    // Holders (review lane-a F5): a module-level `const` object literal of plain data
    // properties, some holding a context; each such property counts as the context's use.
    let mut holders: FxHashMap<SymbolId, Holder> = FxHashMap::default();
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
            let (Some(symbol), Some(Expression::ObjectExpression(object))) =
                (id.symbol_id.get(), declarator.init.as_ref())
            else {
                continue;
            };
            let mut keys: FxHashMap<String, SymbolId> = FxHashMap::default();
            let mut seen: rustc_hash::FxHashSet<&str> = rustc_hash::FxHashSet::default();
            let plain = object.properties.iter().all(|property| {
                let ObjectPropertyKind::ObjectProperty(property) = property else {
                    return false;
                };
                let key = match &property.key {
                    PropertyKey::StaticIdentifier(key) => key.name.as_str(),
                    PropertyKey::StaticStringLiteral(key) => match key.value.as_str() {
                        Some(key) => key,
                        None => return false,
                    },
                    _ => return false,
                };
                // `__proto__` sets the prototype; a key written twice keeps its last value.
                if key == "__proto__" || !seen.insert(key) {
                    return false;
                }
                if let Expression::Identifier(value) = property.value.without_parentheses()
                    && let Some(context) = value
                        .reference_id
                        .get()
                        .and_then(|reference| scoping.get_reference(reference).symbol_id())
                        .filter(|context| contexts.contains_key(context))
                {
                    keys.insert(key.to_owned(), context);
                }
                // `{ ctx: createContext(…) }` (review 4 F5): a context only this holder holds,
                // named by the holder itself.
                if let Expression::CallExpression(call) = property.value.without_parentheses()
                    && let Expression::Identifier(callee) = call.callee.without_parentheses()
                    && callee
                        .reference_id
                        .get()
                        .and_then(|reference| scoping.get_reference(reference).symbol_id())
                        .is_some_and(|called| create.contains(&called))
                {
                    keys.insert(key.to_owned(), symbol);
                }
                true
            });
            if plain && !keys.is_empty() {
                for context in keys.values().filter(|context| **context != symbol) {
                    *contexts.entry(*context).or_default() += 1;
                }
                holders.insert(symbol, Holder { keys, uses: 0 });
            }
        }
    }
    if contexts.is_empty() && holders.is_empty() {
        return;
    }
    let mut walk = Uses {
        scoping,
        contexts: &mut contexts,
        holders: &mut holders,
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
    // Every holder's every value reference is a counted `holder.key`.
    let holder_counted = |symbol: SymbolId| {
        let values = scoping
            .get_resolved_references(symbol)
            .filter(|reference| reference.is_value())
            .count();
        holders
            .get(&symbol)
            .is_some_and(|holder| holder.uses == values)
    };
    // A context some holder holds: that holder must be counted too.
    let held_by = |context: SymbolId| -> Vec<SymbolId> {
        holders
            .iter()
            .filter(|(_, holder)| holder.keys.values().any(|held| *held == context))
            .map(|(symbol, _)| *symbol)
            .collect()
    };
    for Provider {
        context: symbol,
        holder,
        span,
        name,
        call,
    } in providers
    {
        // A context created in place in a holder: only the holder reaches it.
        if holder == Some(symbol) {
            if !holder_counted(symbol) {
                continue;
            }
        } else {
            let group = groups[&symbol];
            let members: Vec<SymbolId> = groups
                .iter()
                .filter(|(_, other)| **other == group)
                .map(|(member, _)| *member)
                .collect();
            if !members.iter().all(|member| counted(*member))
                || !members
                    .iter()
                    .flat_map(|member| held_by(*member))
                    .chain(holder)
                    .all(holder_counted)
            {
                continue;
            }
        }
        // Code no build runs (`if (false) …`, a function nothing calls: review 6 B10).
        if [
            solid_semantic::host::Build::Client,
            solid_semantic::host::Build::Server,
        ]
        .into_iter()
        .all(|build| cx.dead(span, build))
        {
            continue;
        }
        // What Solid 2 lacks, not when a throw comes (an argument may throw first: review 6
        // B10).
        let message = if call {
            format!(
                "`{name}.Provider` is `undefined` in Solid 2: a context is its own provider \
                 (`createContext` returns it), so there is no `Provider` function to call; \
                 render `<{name} value={{…}}>` instead."
            )
        } else {
            format!(
                "`{name}.Provider` is `undefined` in Solid 2: a context is its own provider \
                 (`createContext` returns it), so there is no `Provider` component to \
                 render; write `<{name} value={{…}}>`."
            )
        };
        let diagnostic = cx.diagnostic(span, message, Vec::new());
        // Every copy of `solid-js` the module can load must be Solid 2: a 1.x context has its
        // `Provider` (a Solid 1 fixture with no Solid installed is not a Solid 2 program). A
        // compile host too: it emits JSX for Solid 2.0.4's runtime, but `createContext` is the
        // installed package's, which a legacy package of a mixed workspace links to 1.x
        // (review 5 B6; a plain call is left as written).
        let Some((token, import)) = &create_import else {
            continue;
        };
        cx.imported_token(*token, import);
        let solid_two = Question::new(Ask::SolidTwo, *token);
        if cx.type_scope() == TypeScope::Unchecked {
            cx.ask(vec![solid_two], Some(diagnostic), None, None);
        } else if let Some(rejected) = Question::rejected(&[TS_NO_PROPERTY], span) {
            // Reported where TypeScript reports no TS2339 there, as `report_where_accepted`.
            cx.ask(vec![solid_two, rejected], None, Some(diagnostic), None);
        }
    }
}

/// A holder of contexts (see the module documentation): its keys holding one, and its value
/// references counted.
struct Holder {
    keys: FxHashMap<String, SymbolId>,
    uses: usize,
}

/// A `.Provider` read of a context: as a JSX tag, or a call's callee.
struct Provider {
    context: SymbolId,
    /// Read through this holder (`holder.key.Provider`).
    holder: Option<SymbolId>,
    span: oxc_span::Span,
    /// As written (`Theme`, `nested.Theme`).
    name: String,
    call: bool,
}

/// The walk counting each context's references in JSX tags, `.Provider` calls and
/// `useContext(context)` calls, and finding the `<Context.Provider>` tags and calls.
struct Uses<'u> {
    scoping: &'u oxc_semantic::Scoping,
    contexts: &'u mut FxHashMap<SymbolId, usize>,
    holders: &'u mut FxHashMap<SymbolId, Holder>,
    use_context: &'u [SymbolId],
    providers: Vec<Provider>,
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

    /// `holder.key` (a key holding a context): the context, the holder, counted as a holder use.
    fn held(
        &mut self,
        reference: Option<oxc_syntax::reference::ReferenceId>,
        key: &str,
    ) -> Option<(SymbolId, SymbolId)> {
        let symbol =
            reference.and_then(|reference| self.scoping.get_reference(reference).symbol_id())?;
        let holder = self.holders.get_mut(&symbol)?;
        let context = *holder.keys.get(key)?;
        holder.uses += 1;
        Some((context, symbol))
    }

    /// A context read as `expression`: `Theme` (counted) or `holder.key` (the holder's use).
    fn read(
        &mut self,
        expression: &Expression<'_>,
    ) -> Option<(SymbolId, Option<SymbolId>, String)> {
        match expression.without_parentheses() {
            Expression::Identifier(identifier) => {
                let symbol = self.context(identifier.reference_id.get())?;
                self.count(symbol);
                Some((symbol, None, identifier.name.to_string()))
            }
            Expression::StaticMemberExpression(member) if !member.optional => {
                let Expression::Identifier(object) = &member.object else {
                    return None;
                };
                let (context, holder) =
                    self.held(object.reference_id.get(), &member.property.name)?;
                Some((
                    context,
                    Some(holder),
                    format!("{}.{}", object.name, member.property.name),
                ))
            }
            _ => None,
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
                if let JSXMemberExpressionObject::IdentifierReference(object) = &member.object {
                    if let Some(symbol) = self.context(object.reference_id.get()) {
                        self.count(symbol);
                        if self.opening && member.property.name == "Provider" {
                            self.providers.push(Provider {
                                context: symbol,
                                holder: None,
                                span: member.span(),
                                name: object.name.to_string(),
                                call: false,
                            });
                        }
                    } else if let Some((context, holder)) =
                        self.held(object.reference_id.get(), &member.property.name)
                    {
                        // `<holder.key>`: the context's own tag.
                        let _ = (context, holder);
                    }
                }
                // `<holder.key.Provider>`.
                if let JSXMemberExpressionObject::MemberExpression(inner) = &member.object
                    && let JSXMemberExpressionObject::IdentifierReference(object) = &inner.object
                    && let Some((context, holder)) =
                        self.held(object.reference_id.get(), &inner.property.name)
                    && self.opening
                    && member.property.name == "Provider"
                {
                    self.providers.push(Provider {
                        context,
                        holder: Some(holder),
                        span: member.span(),
                        name: format!("{}.{}", object.name, inner.property.name),
                        call: false,
                    });
                }
            }
            _ => {}
        }
        walk::walk_jsx_element_name(self, name);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        solid_kernel::work::tick();
        if let Expression::Identifier(callee) = &call.callee
            && let [argument] = call.arguments.as_slice()
            && let Some(argument) = argument.as_expression()
        {
            let solid = callee
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| self.use_context.contains(&symbol));
            if solid {
                self.read(argument);
            }
        }
        // `Theme.Provider(…)`, `holder.key.Provider(…)`: not optional, so it calls `undefined`.
        if !call.optional
            && let Expression::StaticMemberExpression(member) = call.callee.without_parentheses()
            && !member.optional
            && member.property.name == "Provider"
            && let Some((context, holder, name)) = self.read(&member.object)
        {
            self.providers.push(Provider {
                context,
                holder,
                span: member.span(),
                name,
                call: true,
            });
        }
        walk::walk_call_expression(self, call);
    }
}

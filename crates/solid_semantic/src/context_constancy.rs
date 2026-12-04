//! Context constancy (facts-gaps F5, L3): whether a read of a context value at a key,
//! `useContext(C).k` (or through a `const` holding the value, an alias of one, or a key
//! destructured from it), holds the same value at every read, at every provider.
//!
//! Question: may `useContext(C).k` read a different value later than when it was first read?
//! Answer: [`ContextRead::Constant`] (never, under any provider or none), or
//! [`ContextRead::Unknown`] with the reason ([`Unproven`]).
//!
//! # What Solid 2.0.4 does
//!
//! `createContext(defaultValue)` returns the provider component itself (`<C value={…}>`; there
//! is no `C.Provider`). The provider reads `props.value` **once**, when it runs, and stores it
//! on its owner (`setContext`); `useContext(C)` walks the owner chain to the nearest provider
//! and returns the value it stored, or `C.defaultValue` when none did (or the one found is
//! `undefined`), and throws `ContextNotFoundError` when that is `undefined` too (the server
//! build's `useContext` is the same `getContext`). A component's owner chain is fixed when it
//! runs, so every read it makes gets the value of one provider, or the default: the value of
//! `useContext(C).k` changes only if that object is written at `k` (or `k` is a getter), or if
//! the provider's `value` expression could have given another value.
//!
//! # The confident core
//!
//! `Constant` needs **every provider visible**, **every value proven constant at the key** and
//! **the value object never written**; one unproven step is `Unknown`.
//!
//! - **The context is this module's.** `C` is a top-level `const C = createContext(…)` (not
//!   under `export`), the callee a value import of `createContext` from `solid-js` (or a member
//!   of a namespace import of it, written directly) that the host proves is Solid 2.0.4's
//!   ([`Host::resolves`]); the module is not opaque ([`Calls::opaque`]: no `eval`, no `with`,
//!   not past the depth gate) and Solid's transform compiles its JSX ([`Calls::solid_jsx`]).
//!   (Contexts imported through module summaries are a later, cross-module step.)
//! - **No provider is outside this module** (why a non-exported context cannot be provided
//!   elsewhere). A provider needs the context object: `<C value>` compiles to
//!   `createComponent(C, …)`, `setContext(C, …)` and `<Dynamic component={C}>` take it as a
//!   value. Another module gets a value of this one only through its exports or through a value
//!   this module hands out (passes, stores, returns, assigns to a global). Every value
//!   reference of `C` (type-only ones carry no value) is counted, and must be one of:
//!   - the name of a JSX element, opening or closing (`<C …>`, `</C>`): a provider site, looked
//!     at below;
//!   - the one argument of a proven `useContext(C)` call (`useContext` imported from
//!     `solid-js`, proven like `createContext`) whose value is used as below.
//!
//!   Any other reference (`export { C }`, `export default C`, `<Dynamic component={C}>`,
//!   `createComponent(C, …)`, `setContext(C, …)`, `C.Provider`, `C.defaultValue`, `f(C)`, a
//!   useContext call whose value escapes) leaves the context `Unknown`
//!   ([`Unproven::Escapes`]): the references are counted against the scoping's resolved
//!   references, so a use this fact does not recognize is never missed.
//! - **What makes a provider site visible.** Each JSX element named `C` (by the symbol its
//!   name resolves to) is one provider site. Its `value` is:
//!   - absent, `null` or the global `undefined`: no object; the default (or `null`) is what the
//!     consumers read, and the default is counted on its own;
//!   - an object literal (through parentheses and TypeScript wrappers): counted, see below;
//!   - anything else (a binding, a call, a string, a bare attribute's `true`) is
//!     [`Unproven::Provider`]. A spread attribute (it may carry `value`), a namespaced
//!     attribute (the compiler's choice of key) or a second `value` attribute is too.
//! - **The default** (`createContext`'s first argument) is absent, `null`, `undefined` or an
//!   object literal: a component rendered under no provider reads it. Anything else is
//!   [`Unproven::Default`].
//! - **Every counted object literal is constant at the key.** Every literal (each provider's
//!   and the default's) has the key as a plain data property (`k: v` or shorthand, a static
//!   identifier or string key, not computed, not `__proto__`), once, whose value the
//!   evaluation fact answers [`Settled::Constant`](crate::evaluation::Settled::Constant) (the
//!   caller's `constant`). A key absent from one literal is [`Unproven::Changing`] (an absent
//!   key reads the prototype chain: not attempted). A literal with a spread, a computed key or a
//!   `__proto__` key leaves every key of the context unknown (its keys are not fixed), and so
//!   does a getter or setter anywhere in it (reading any key may run code that writes another).
//! - **The value object is never written** (mutation of the provided object). The literals are
//!   written in place, so the only way to reach one is a value `useContext(C)` returned. Each
//!   such value is used only as (in this module: a `const` declared under `export`, at the top
//!   level or in a TypeScript namespace, hands its binding to other modules without a
//!   reference here, so it is never a holder, and the value it holds escapes):
//!   - the object of a static member read (`useContext(C).k`, `ctx.k`, `ctx?.k`), not a write
//!     target (`ctx.k = …`, `ctx.k++`, `delete ctx.k`, `[ctx.k] = …`, `for (ctx.k of …)`), and
//!     not the callee of a call or a tagged template (`ctx.f()` runs `f` with `this` the
//!     object: it may write it);
//!   - the initializer of a `const` binding (the value's holder, checked the same way, use by
//!     use), of a `const` alias of such a binding (`const c2 = ctx`), or of a `const` object
//!     pattern (`const { k, j: alias } = …`: each key a binding of its own, a copy);
//!   - a test that converts nothing (`!ctx`, `typeof ctx`, `if (ctx)`, `ctx ? … : …`, the left
//!     of `&&`, whose result is never the object, and `===`/`!==`, or `==`/`!=` against `null`
//!     or `undefined`).
//!
//!   Any other use (passed to a call, `Object.assign(ctx, …)`, spread, stored, returned,
//!   `in`, a computed member, a `let` holding it, `ctx || …`) is [`Unproven::Escapes`]: other code
//!   could write it. A write target or a member call is [`Unproven::Written`]. Every holder's
//!   references are counted against the scoping's, so no use in this module is missed; a use
//!   in another module needs an export, and an exported declaration is never a holder.
//!
//! Premises: the realm's built-ins are intact (as for [`Calls`] and the constants), and nothing
//! reaches Solid's owner records directly (a context's slot is keyed by `C.id`, which needs
//! `C`). One version of the module runs (a hot update re-renders its components).
//!
//! The answer is stricter than Solid needs: the provider reads `value` once, so even a
//! non-constant expression at the key would be one value per provider. The constant values
//! are asked for anyway (the decision for this fact), so a provider that computes its value
//! from a prop or a signal stays `Unknown`.
//!
//! # Cost
//!
//! Built once per module, on first use, by a rule about to report (components-return-once,
//! asked last of a condition leaf nothing else decides). When the module declares no context
//! (one pass over its top-level statements, after the imports), nothing is walked. Otherwise
//! one walk of the module: a hash update per member read, test or `const` declarator whose
//! object is an identifier, per JSX element named by a context, and per object-literal
//! property of a provider (its keys sorted once to find duplicates); then one pass over the
//! holders' references. Aliases are followed at most [`MAX_ALIASES`] steps, each answer kept.
//! Answers are hash lookups.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::{GetSpan, Span};
use oxc_str::CompactStr;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use crate::calls::{Calls, Host};
use crate::imports::Imports;

/// How many `const` aliases a holder is followed through (`const b = a`, `const c = b`, …).
pub const MAX_ALIASES: usize = 16;

/// Whether a context read never changes (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextRead {
    /// The same value at every read, under every provider and none.
    Constant,
    /// Not proven, and why.
    Unknown(Unproven),
}

impl ContextRead {
    pub fn is_constant(self) -> bool {
        self == ContextRead::Constant
    }
}

/// Why a context read is not proven constant ([`ContextRead::Unknown`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unproven {
    /// The expression is no read of this module's context at a static key.
    NotRead,
    /// The context, or a value `useContext` returned, is used in a way this fact does not
    /// follow: another module or other code may provide it or write the value.
    Escapes,
    /// The value is written, or a method of it is called (the first such place).
    Written(Span),
    /// A provider's `value` (or its attributes) is not an object literal this fact reads.
    Provider(Span),
    /// The default is not an object literal, `null` or `undefined`.
    Default(Span),
    /// One literal (a provider's or the default) has the key absent, duplicated or not proven
    /// constant: the first one found.
    Changing(Span),
}

/// One context of the module.
#[derive(Debug, Default)]
struct Context {
    /// The first reason every key is unknown.
    unknown: Option<Unproven>,
    /// The object literals counted: each provider's and the default's.
    literals: u32,
    /// Each key some literal has: how many literals hold it as a constant, and the first place
    /// it is not one.
    keys: FxHashMap<CompactStr, Key>,
    /// The references of `C` the walk recognized.
    accounted: u32,
    /// The first literal, for [`Unproven::Changing`] when a key is absent from it.
    first: Option<Span>,
}

#[derive(Debug, Default)]
struct Key {
    constant: u32,
    changing: Option<Span>,
}

impl Context {
    fn fail(&mut self, why: Unproven) {
        self.unknown.get_or_insert(why);
    }
}

/// What a binding holds ([`ContextConstancy`]'s holders).
#[derive(Clone, Debug)]
enum Held {
    /// The value of the context (a `useContext(C)` result, or an alias of a holder).
    Value(SymbolId),
    /// The value's key, copied by a destructuring `const`.
    Key(SymbolId, CompactStr),
}

/// The module's contexts and the bindings that hold their values (see the module
/// documentation).
#[derive(Debug, Default)]
pub struct ContextConstancy {
    contexts: FxHashMap<SymbolId, Context>,
    holders: FxHashMap<SymbolId, Held>,
    /// The bindings of `useContext` (a value import from `solid-js` the host proves).
    use_context: Vec<SymbolId>,
    /// The namespace imports of `solid-js` the host proves (`S.useContext`).
    namespaces: Vec<SymbolId>,
}

impl ContextConstancy {
    /// The module's contexts, from its top-level statements and one walk of `program`;
    /// `constant` is the evaluation fact's
    /// [`Settled::Constant`](crate::evaluation::Settled::Constant) for a property's value.
    pub fn find(
        program: &Program<'_>,
        scoping: &Scoping,
        calls: &Calls,
        imports: &Imports,
        host: Host,
        constant: &dyn Fn(&Expression<'_>) -> bool,
    ) -> Self {
        let mut fact = Self::default();
        if calls.opaque() || !calls.solid_jsx() {
            return fact;
        }
        let mut create_context = Vec::new();
        for (symbol, import) in imports.iter() {
            solid_kernel::work::tick();
            if &*import.source != "solid-js" || !host.resolves(&import.source) {
                continue;
            }
            match import.imported.as_str() {
                "createContext" => create_context.push(symbol),
                "useContext" => fact.use_context.push(symbol),
                "*" => fact.namespaces.push(symbol),
                _ => {}
            }
        }
        if create_context.is_empty() && fact.namespaces.is_empty() {
            return fact;
        }
        // The contexts: top-level `const C = createContext(…)`, not exported. Found before the
        // walk, so a use written before the declaration (in a hoisted function) is recognized.
        for statement in &program.body {
            solid_kernel::work::tick();
            let Statement::VariableDeclaration(declaration) = statement else {
                continue;
            };
            if declaration.kind != VariableDeclarationKind::Const || declaration.declare {
                continue;
            }
            for declarator in &declaration.declarations {
                let BindingPattern::BindingIdentifier(id) = &declarator.id else {
                    continue;
                };
                let Some(symbol) = id.symbol_id.get() else {
                    continue;
                };
                let Some(Expression::CallExpression(call)) = declarator
                    .init
                    .as_ref()
                    .map(Expression::get_inner_expression)
                else {
                    continue;
                };
                if !fact.callee_is(scoping, &call.callee, &create_context, "createContext") {
                    continue;
                }
                let mut context = Context::default();
                match call.arguments.first() {
                    Some(Argument::SpreadElement(spread)) => {
                        context.fail(Unproven::Default(spread.span));
                    }
                    Some(argument) => {
                        let argument = argument.to_expression();
                        match nothing_or_literal(scoping, argument) {
                            Some(Some(object)) => context.literal(object, constant),
                            Some(None) => {}
                            None => context.fail(Unproven::Default(argument.span())),
                        }
                    }
                    None => {}
                }
                if call.arguments.iter().any(Argument::is_spread) {
                    context.fail(Unproven::Default(call.span));
                }
                fact.contexts.insert(symbol, context);
            }
        }
        if fact.contexts.is_empty() {
            return fact;
        }
        let mut walk = Uses {
            scoping,
            constant,
            fact: &mut fact,
            seen: FxHashMap::default(),
            written: FxHashMap::default(),
            aliases: Vec::new(),
            destructures: Vec::new(),
            roots: Vec::new(),
            exported: false,
        };
        walk.visit_program(program);
        let Uses {
            seen,
            mut written,
            aliases,
            destructures,
            roots,
            ..
        } = walk;
        fact.holders(scoping, seen, &mut written, aliases, destructures, roots);
        // Every value reference of each context must be one the walk recognized.
        for (&symbol, context) in fact.contexts.iter_mut() {
            solid_kernel::work::tick();
            if values(scoping, symbol) != context.accounted {
                context.fail(Unproven::Escapes);
            }
        }
        fact
    }

    /// The holders: each `useContext(C)` result's binding, its aliases (each followed at most
    /// [`MAX_ALIASES`] steps, answers kept) and the keys destructured from them; then every
    /// holder's references against the uses the walk recognized.
    fn holders(
        &mut self,
        scoping: &Scoping,
        mut seen: FxHashMap<SymbolId, u32>,
        written: &mut FxHashMap<SymbolId, Span>,
        aliases: Vec<(SymbolId, SymbolId)>,
        destructures: Vec<(SymbolId, Vec<(CompactStr, SymbolId)>)>,
        roots: Vec<(SymbolId, SymbolId)>,
    ) {
        let mut root: FxHashMap<SymbolId, Option<SymbolId>> = roots
            .iter()
            .map(|&(holder, context)| (holder, Some(context)))
            .collect();
        let alias_of: FxHashMap<SymbolId, SymbolId> = aliases.iter().copied().collect();
        let mut resolve = |start: SymbolId| -> Option<SymbolId> {
            let mut path = Vec::new();
            let mut at = start;
            let found = loop {
                solid_kernel::work::tick();
                if let Some(&known) = root.get(&at) {
                    break known;
                }
                if path.len() >= MAX_ALIASES {
                    break None;
                }
                path.push(at);
                match alias_of.get(&at) {
                    Some(&next) => at = next,
                    None => break None,
                }
            };
            for symbol in path {
                root.insert(symbol, found);
            }
            found
        };
        // Every holder (each `useContext(C)` result's binding, each alias that resolves to
        // one), its context, and the references it must account for.
        let mut held: FxHashMap<SymbolId, SymbolId> = roots.iter().copied().collect();
        for &(alias, of) in &aliases {
            if let Some(context) = resolve(of) {
                *seen.entry(of).or_default() += 1;
                held.insert(alias, context);
            }
        }
        for (of, keys) in destructures {
            let Some(context) = resolve(of) else {
                continue;
            };
            *seen.entry(of).or_default() += 1;
            for (key, binding) in keys {
                self.holders.insert(binding, Held::Key(context, key));
            }
        }
        // In symbol order: the first reason a context keeps does not depend on hashing.
        let mut held: Vec<(SymbolId, SymbolId)> = held.into_iter().collect();
        held.sort_unstable();
        for &(holder, context) in &held {
            self.holders.insert(holder, Held::Value(context));
        }
        for (holder, context) in held {
            solid_kernel::work::tick();
            let Some(entry) = self.contexts.get_mut(&context) else {
                continue;
            };
            if let Some(span) = written.remove(&holder) {
                entry.fail(Unproven::Written(span));
            }
            if values(scoping, holder) != seen.get(&holder).copied().unwrap_or(0) {
                entry.fail(Unproven::Escapes);
            }
        }
    }

    /// Whether `callee` (through parentheses and TypeScript wrappers) is one of `bindings`, or
    /// `name` of one of the proven namespace imports, written directly.
    fn callee_is(
        &self,
        scoping: &Scoping,
        callee: &Expression<'_>,
        bindings: &[SymbolId],
        name: &str,
    ) -> bool {
        match callee.get_inner_expression() {
            Expression::Identifier(identifier) => {
                symbol_of(scoping, identifier).is_some_and(|symbol| bindings.contains(&symbol))
            }
            Expression::StaticMemberExpression(member) => {
                member.property.name == name
                    && match &member.object {
                        Expression::Identifier(identifier) => symbol_of(scoping, identifier)
                            .is_some_and(|symbol| self.namespaces.contains(&symbol)),
                        _ => false,
                    }
            }
            _ => false,
        }
    }

    /// The context `expression` (through parentheses and TypeScript wrappers) reads with a
    /// proven `useContext(C)` call, `C` one of the module's contexts.
    fn use_context_of(&self, scoping: &Scoping, expression: &Expression<'_>) -> Option<SymbolId> {
        let Expression::CallExpression(call) = expression.get_inner_expression() else {
            return None;
        };
        if call.arguments.len() != 1 {
            return None;
        }
        if !self.callee_is(scoping, &call.callee, &self.use_context, "useContext") {
            return None;
        }
        let argument = call.arguments[0].as_expression()?.get_inner_expression();
        let Expression::Identifier(identifier) = argument else {
            return None;
        };
        let symbol = symbol_of(scoping, identifier)?;
        self.contexts.contains_key(&symbol).then_some(symbol)
    }

    /// Whether `expression` (through parentheses, TypeScript wrappers and an optional chain)
    /// reads a context's value at a key that never changes: `useContext(C).k`, `holder.k` (a
    /// `const` holding `useContext(C)`, or an alias of one), or a key destructured from one.
    pub fn read(&self, scoping: &Scoping, expression: &Expression<'_>) -> ContextRead {
        let unknown = ContextRead::Unknown(Unproven::NotRead);
        if self.contexts.is_empty() {
            return unknown;
        }
        let expression = expression.get_inner_expression();
        let member = match expression {
            Expression::StaticMemberExpression(member) => &**member,
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => &**member,
                _ => return unknown,
            },
            Expression::Identifier(identifier) => {
                return match symbol_of(scoping, identifier).and_then(|s| self.holders.get(&s)) {
                    Some(Held::Key(context, key)) => self.key(*context, key),
                    _ => unknown,
                };
            }
            _ => return unknown,
        };
        let object = member.object.get_inner_expression();
        let context = match object {
            Expression::Identifier(identifier) => {
                match symbol_of(scoping, identifier).and_then(|s| self.holders.get(&s)) {
                    Some(Held::Value(context)) => Some(*context),
                    _ => None,
                }
            }
            _ => self.use_context_of(scoping, object),
        };
        match context {
            Some(context) => self.key(context, &member.property.name),
            None => unknown,
        }
    }

    /// Whether the key `key` of the context `context` never changes.
    fn key(&self, context: SymbolId, key: &str) -> ContextRead {
        let Some(found) = self.contexts.get(&context) else {
            return ContextRead::Unknown(Unproven::NotRead);
        };
        if let Some(why) = found.unknown {
            return ContextRead::Unknown(why);
        }
        if found.literals == 0 {
            // No object anywhere: every read throws or reads `null`/`undefined` (not
            // attempted).
            return ContextRead::Unknown(Unproven::Changing(Span::default()));
        }
        match found.keys.get(key) {
            Some(Key {
                changing: Some(span),
                ..
            }) => ContextRead::Unknown(Unproven::Changing(*span)),
            Some(Key { constant, .. }) if *constant == found.literals => ContextRead::Constant,
            _ => ContextRead::Unknown(Unproven::Changing(found.first.unwrap_or_default())),
        }
    }
}

impl Context {
    /// Counts one object literal (a provider's value or the default).
    fn literal(
        &mut self,
        object: &ObjectExpression<'_>,
        constant: &dyn Fn(&Expression<'_>) -> bool,
    ) {
        self.literals += 1;
        self.first.get_or_insert(object.span);
        let mut found: Vec<(&str, Option<Span>)> = Vec::with_capacity(object.properties.len());
        for property in &object.properties {
            solid_kernel::work::tick();
            // A method, getter or setter (a getter runs on a read, and may write another key),
            // or a spread (its keys are not fixed): every key unknown.
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                self.fail(Unproven::Provider(property.span()));
                return;
            };
            // A computed key (an `Expression` variant), a numeric one, or `__proto__` (it sets
            // the prototype).
            let Some(key) = static_key(&property.key).filter(|key| *key != "__proto__") else {
                self.fail(Unproven::Provider(property.span));
                return;
            };
            let fixed = constant(&property.value);
            found.push((key, (!fixed).then_some(property.span)));
        }
        // A key written twice in one literal: not attempted.
        found.sort_unstable_by(|a, b| a.0.cmp(b.0));
        let mut index = 0;
        while index < found.len() {
            solid_kernel::work::tick();
            let (key, changing) = found[index];
            let mut end = index + 1;
            while end < found.len() && found[end].0 == key {
                end += 1;
            }
            let changing = if end - index > 1 {
                Some(found[index + 1].1.unwrap_or(object.span))
            } else {
                changing
            };
            let slot = self.keys.entry(CompactStr::from(key)).or_default();
            match changing {
                Some(span) => {
                    slot.changing.get_or_insert(span);
                }
                None => slot.constant += 1,
            }
            index = end;
        }
    }
}

/// A key written as an identifier or a string, not computed.
fn static_key<'b>(key: &'b PropertyKey<'_>) -> Option<&'b str> {
    match key {
        PropertyKey::StaticIdentifier(key) => Some(key.name.as_str()),
        PropertyKey::StaticStringLiteral(key) => key.value.as_str(),
        _ => None,
    }
}

/// `Some(None)` for no object (absent is the caller's: `null`, the global `undefined`),
/// `Some(Some(literal))` for an object literal, through parentheses and TypeScript wrappers;
/// `None` for anything else.
fn nothing_or_literal<'b, 'a>(
    scoping: &Scoping,
    expression: &'b Expression<'a>,
) -> Option<Option<&'b ObjectExpression<'a>>> {
    match expression.get_inner_expression() {
        Expression::NullLiteral(_) => Some(None),
        Expression::Identifier(identifier)
            if identifier.name == "undefined" && symbol_of(scoping, identifier).is_none() =>
        {
            Some(None)
        }
        Expression::ObjectExpression(object) => Some(Some(object)),
        _ => None,
    }
}

fn symbol_of(scoping: &Scoping, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
    identifier
        .reference_id
        .get()
        .and_then(|reference| scoping.get_reference(reference).symbol_id())
}

/// The value references of `symbol` (a type-only one, `typeof C` in a type, carries no value).
fn values(scoping: &Scoping, symbol: SymbolId) -> u32 {
    let mut count = 0;
    for &reference in scoping.get_resolved_reference_ids(symbol) {
        solid_kernel::work::tick();
        let flags = scoping.get_reference(reference).flags();
        if flags.is_value() && !flags.is_value_as_type() {
            count += 1;
        }
    }
    count
}

/// The walk: provider sites, `useContext` results and the holders' uses.
struct Uses<'w, 's> {
    scoping: &'s Scoping,
    constant: &'w dyn Fn(&Expression<'_>) -> bool,
    fact: &'w mut ContextConstancy,
    /// The uses recognized of each identifier (a member read's object, a test): compared with
    /// a holder's references.
    seen: FxHashMap<SymbolId, u32>,
    /// The first write or member call through each identifier.
    written: FxHashMap<SymbolId, Span>,
    /// `const alias = of`, both identifiers.
    aliases: Vec<(SymbolId, SymbolId)>,
    /// `const { key: binding, … } = of`.
    destructures: Vec<(SymbolId, Vec<(CompactStr, SymbolId)>)>,
    /// `const holder = useContext(C)`.
    roots: Vec<(SymbolId, SymbolId)>,
    /// The next variable declaration is the declaration of an `export` (top level, or in a
    /// TypeScript namespace): its declarators are never holders.
    exported: bool,
}

impl Uses<'_, '_> {
    /// The non-context symbol an identifier (through parentheses and TypeScript wrappers)
    /// names.
    fn identifier(&self, expression: &Expression<'_>) -> Option<SymbolId> {
        let Expression::Identifier(identifier) = expression.get_inner_expression() else {
            return None;
        };
        symbol_of(self.scoping, identifier)
            .filter(|symbol| !self.fact.contexts.contains_key(symbol))
    }

    /// A recognized use of an identifier, or of a `useContext(C)` result.
    fn use_of(&mut self, expression: &Expression<'_>) {
        if let Some(symbol) = self.identifier(expression) {
            *self.seen.entry(symbol).or_default() += 1;
        } else if let Some(context) = self.fact.use_context_of(self.scoping, expression) {
            self.context(context).accounted += 1;
        }
    }

    /// A write or a member call whose object is `object`.
    fn write(&mut self, object: &Expression<'_>, span: Span) {
        if let Some(symbol) = self.identifier(object) {
            self.written.entry(symbol).or_insert(span);
        } else if let Some(context) = self.fact.use_context_of(self.scoping, object) {
            self.context(context).fail(Unproven::Written(span));
        }
    }

    fn context(&mut self, symbol: SymbolId) -> &mut Context {
        self.fact.contexts.get_mut(&symbol).expect("a context")
    }

    /// The object of a member expression a target or a callee is (through parentheses and
    /// TypeScript wrappers).
    fn member_object<'b, 'a>(expression: &'b Expression<'a>) -> Option<&'b Expression<'a>> {
        match expression.get_inner_expression() {
            Expression::StaticMemberExpression(member) => Some(&member.object),
            Expression::ComputedMemberExpression(member) => Some(&member.object),
            Expression::PrivateFieldExpression(member) => Some(&member.object),
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => Some(&member.object),
                ChainElement::ComputedMemberExpression(member) => Some(&member.object),
                ChainElement::PrivateFieldExpression(member) => Some(&member.object),
                _ => None,
            },
            _ => None,
        }
    }

    /// A provider site: `<C …>`.
    fn provider(&mut self, context: SymbolId, element: &JSXElement<'_>) {
        let constant = self.constant;
        let scoping = self.scoping;
        let mut value: Option<&JSXAttribute<'_>> = None;
        let mut unknown = None;
        for attribute in &element.opening_element.attributes {
            solid_kernel::work::tick();
            match attribute {
                JSXAttributeItem::SpreadAttribute(spread) => {
                    unknown.get_or_insert(Unproven::Provider(spread.span));
                }
                JSXAttributeItem::Attribute(attribute) => match &attribute.name {
                    JSXAttributeName::NamespacedName(_) => {
                        unknown.get_or_insert(Unproven::Provider(attribute.span));
                    }
                    JSXAttributeName::Identifier(name) if name.name == "value" => {
                        if value.is_some() {
                            unknown.get_or_insert(Unproven::Provider(attribute.span));
                        }
                        value = Some(attribute);
                    }
                    JSXAttributeName::Identifier(_) => {}
                },
            }
        }
        let found = self.context(context);
        if let Some(why) = unknown {
            found.fail(why);
            return;
        }
        let Some(attribute) = value else {
            return;
        };
        let expression = match &attribute.value {
            Some(JSXAttributeValue::ExpressionContainer(container)) => {
                container.expression.as_expression()
            }
            _ => None,
        };
        match expression.and_then(|expression| nothing_or_literal(scoping, expression)) {
            Some(Some(object)) => found.literal(object, constant),
            Some(None) => {}
            None => found.fail(Unproven::Provider(attribute.span)),
        }
    }

    /// A `const` declarator: a holder (`const ctx = useContext(C)`), an alias
    /// (`const c2 = ctx`) or keys destructured from either.
    fn declarator(&mut self, declarator: &VariableDeclarator<'_>) {
        let Some(init) = &declarator.init else {
            return;
        };
        let context = self.fact.use_context_of(self.scoping, init);
        let of = self.identifier(init);
        if context.is_some() || of.is_some() {
            match &declarator.id {
                BindingPattern::BindingIdentifier(id) => {
                    if let Some(alias) = id.symbol_id.get() {
                        match (context, of) {
                            (Some(context), _) => {
                                self.context(context).accounted += 1;
                                self.fact.holders.insert(alias, Held::Value(context));
                                self.roots.push((alias, context));
                            }
                            (None, Some(of)) => self.aliases.push((alias, of)),
                            (None, None) => {}
                        }
                    }
                }
                BindingPattern::ObjectPattern(pattern) => {
                    let mut keys = Vec::new();
                    for property in &pattern.properties {
                        solid_kernel::work::tick();
                        let key = static_key(&property.key);
                        // A nested pattern, a default or a computed key reads more, or
                        // something else: it holds no key of the value this fact answers
                        // for (a read, never a write).
                        if let (Some(key), BindingPattern::BindingIdentifier(binding)) =
                            (key, &property.value)
                            && let Some(binding) = binding.symbol_id.get()
                        {
                            keys.push((CompactStr::from(key), binding));
                        }
                    }
                    match (context, of) {
                        (Some(context), _) => {
                            self.context(context).accounted += 1;
                            for (key, binding) in keys {
                                self.fact.holders.insert(binding, Held::Key(context, key));
                            }
                        }
                        (None, Some(of)) => self.destructures.push((of, keys)),
                        (None, None) => {}
                    }
                }
                // An array pattern iterates the value: not followed, so the reference is
                // not counted and the context is `Unknown` (`Escapes`).
                _ => {}
            }
        }
    }

    /// The context a JSX element name names.
    fn tag(&self, name: &JSXElementName<'_>) -> Option<SymbolId> {
        let JSXElementName::IdentifierReference(name) = name else {
            return None;
        };
        symbol_of(self.scoping, name).filter(|symbol| self.fact.contexts.contains_key(symbol))
    }
}

impl<'a> Visit<'a> for Uses<'_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if let Some(context) = self.tag(&element.opening_element.name) {
            self.context(context).accounted += 1;
            self.provider(context, element);
        }
        if let Some(closing) = &element.closing_element
            && let Some(context) = self.tag(&closing.name)
        {
            self.context(context).accounted += 1;
        }
        walk::walk_jsx_element(self, element);
    }

    fn visit_export_declaration(&mut self, export: &ExportDeclaration<'a>) {
        // `export const ctx = useContext(C)`, `export const alias = ctx` (also inside an
        // `export namespace`): the binding is handed to other modules with no reference in
        // this one, so its uses cannot be counted. Not a holder: the reference of `C` (or of
        // the holder it aliases) stays unaccounted, and the context is `Unknown` (`Escapes`).
        self.exported = matches!(export.declaration, Declaration::VariableDeclaration(_));
        walk::walk_export_declaration(self, export);
        self.exported = false;
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        // Only this declaration is the export's: the flag is cleared before its initializers
        // (which may hold declarations of their own) are walked.
        let exported = std::mem::take(&mut self.exported);
        if declaration.kind == VariableDeclarationKind::Const && !exported {
            for declarator in &declaration.declarations {
                self.declarator(declarator);
            }
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        self.use_of(&member.object);
        walk::walk_static_member_expression(self, member);
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        let member = match target {
            SimpleAssignmentTarget::StaticMemberExpression(member) => Some(&member.object),
            SimpleAssignmentTarget::ComputedMemberExpression(member) => Some(&member.object),
            SimpleAssignmentTarget::PrivateFieldExpression(member) => Some(&member.object),
            SimpleAssignmentTarget::TSAsExpression(inner) => Self::member_object(&inner.expression),
            SimpleAssignmentTarget::TSSatisfiesExpression(inner) => {
                Self::member_object(&inner.expression)
            }
            SimpleAssignmentTarget::TSNonNullExpression(inner) => {
                Self::member_object(&inner.expression)
            }
            SimpleAssignmentTarget::TSTypeAssertion(inner) => {
                Self::member_object(&inner.expression)
            }
            SimpleAssignmentTarget::AssignmentTargetIdentifier(_) => None,
        };
        if let Some(object) = member {
            self.write(object, target.span());
        }
        walk::walk_simple_assignment_target(self, target);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        match unary.operator {
            UnaryOperator::Delete => {
                if let Some(object) = Self::member_object(&unary.argument) {
                    self.write(object, unary.span);
                }
            }
            UnaryOperator::LogicalNot | UnaryOperator::Typeof | UnaryOperator::Void => {
                self.use_of(&unary.argument);
            }
            _ => {}
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if let Some(object) = Self::member_object(&call.callee) {
            self.write(object, call.span);
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        if let Some(object) = Self::member_object(&tagged.tag) {
            self.write(object, tagged.span);
        }
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_if_statement(&mut self, statement: &IfStatement<'a>) {
        self.use_of(&statement.test);
        walk::walk_if_statement(self, statement);
    }

    fn visit_conditional_expression(&mut self, conditional: &ConditionalExpression<'a>) {
        self.use_of(&conditional.test);
        walk::walk_conditional_expression(self, conditional);
    }

    fn visit_logical_expression(&mut self, logical: &LogicalExpression<'a>) {
        // `ctx && …` is `ctx` only when it is falsy: never the object.
        if logical.operator == LogicalOperator::And {
            self.use_of(&logical.left);
        }
        walk::walk_logical_expression(self, logical);
    }

    fn visit_binary_expression(&mut self, binary: &BinaryExpression<'a>) {
        let nullish = |side: &Expression<'_>| match side.get_inner_expression() {
            Expression::NullLiteral(_) => true,
            Expression::Identifier(identifier) => {
                identifier.name == "undefined" && symbol_of(self.scoping, identifier).is_none()
            }
            _ => false,
        };
        let compares = match binary.operator {
            BinaryOperator::StrictEquality | BinaryOperator::StrictInequality => true,
            BinaryOperator::Equality | BinaryOperator::Inequality => {
                nullish(&binary.left) || nullish(&binary.right)
            }
            _ => false,
        };
        if compares {
            self.use_of(&binary.left);
            self.use_of(&binary.right);
        }
        walk::walk_binary_expression(self, binary);
    }
}

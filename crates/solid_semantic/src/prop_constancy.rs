//! Per-prop constancy (facts-gaps F12, L7): for a component this module alone renders, whether
//! a prop holds the same value at every render site, so that nothing a component reads from its
//! props object at that key can ever change.
//!
//! Question: may `props.key` of the component `id` read a different value later than when it
//! was first read? Answer: [`Constancy::Constant`] (never, at any site), or
//! [`Constancy::Unknown`] with the reason ([`Unproven`]): the props premise ("a component's
//! props may change") stays.
//!
//! # The confident core
//!
//! `Constant` needs **every render site visible** and **every value proven constant**; one site
//! not seen, or one value not proven, is `Unknown`.
//!
//! - **Every render site is a tag of this module** ([`Calls::function_use`]: rendered by a
//!   proven Solid render site, never called; [`Calls::rendered`] is [`Rendered::Written`]: a tag
//!   naming its binding): the function neither escapes ([`Calls::escapes`]: not exported,
//!   passed on, stored, read as a member, rendered through `<Dynamic>`, `createComponent` or a
//!   member tag, reassigned; the module not opaque) nor is run by anything but a tag (every
//!   [`Calls::sites`] entry is [`Role::Render`]: a direct call `Row({ … })`, or a row callback
//!   `items.map(Row)`, is no render site, and its argument is whatever the call passes). Each
//!   tag found by this fact's walk is matched to a site by its name's span, and the counts must
//!   agree. An exported component stays `Unknown`: its render sites in other modules are not
//!   seen (a later, cross-module fact).
//! - **No tag can supply an unknown key**: a spread attribute (`{...rest}`) makes every prop of
//!   the component unknown ([`Unproven::Spread`]), except a spread of an object literal whose
//!   every property is a plain data property at a static key other than `__proto__` (no getter,
//!   no method, no computed key, no spread inside): each of its keys counts as an attribute.
//!   A namespaced attribute (`on:click`, `prop:x`, `attr:x`) makes every prop unknown too
//!   ([`Unproven::Namespaced`]): its key is the compiler's choice.
//! - **At every tag, the prop's value never changes for that instance**: the compiler passes it
//!   as a plain data property (`{ key: value }`, never `get key() { … }`), or its value is
//!   constant; or the key is **absent at every tag** (absent is the constant `undefined`).
//!   - **Plain** is the compiler's own decision ([`JsxFacts`], the classification the render
//!     plan reads for a component's prop: `Dynamic::is_dynamic(true, _)`): an expression with
//!     no call, member access, `in` test, tagged template or JSX outside a nested function (an
//!     identifier such as a keyed `<For>` item, a `<Show keyed>` parameter or a forwarded
//!     `ctx={ctx}`; an object or array literal of such; a function) is written `key: value`,
//!     evaluated once when the tag runs, in every mode (DOM, SSR, universal, dynamic,
//!     hydratable, dev). The props object then holds that value for the component's life,
//!     however the binding it was read from changes later. The static marker
//!     (`/*@static*/`) is not honored here: whether a build reads it is an option
//!     (`staticMarker`) the check may not share, so a marked dynamic expression stays a getter.
//!   - **Constant**: a string attribute, an attribute without a value (`true`), or an
//!     expression the evaluation fact answers
//!     [`Settled::Constant`](crate::evaluation::Settled::Constant) (a literal, a binding the
//!     constants fold, a module or imported constant, closed data no code writes: the caller's
//!     `constant`), passed as a getter or not.
//!
//!   A `ref` attribute never counts (the compiler passes a function that assigns), nor does an
//!   element or a fragment given as a value (a getter: each read builds new nodes).
//! - **`children`** is a prop too: an element's children count when every child is JSX text
//!   (the compiler passes the string), or when the one child is an expression container whose
//!   expression the compiler passes plain (`children: value`, as for an attribute). Any other
//!   children do not: an element child, or several children (a getter of an array built at
//!   each read). A `children` attribute is an attribute like any other.
//! - **A spread of an object literal** whose every property is a plain data property at a
//!   static key: its properties count as attributes. When the compiler passes the whole literal
//!   plain (no call, member access, … in it: `Dynamic::is_dynamic(false, false)`, the render
//!   plan's test for a spread), the props object reads its properties from that one object,
//!   so each one counts; otherwise the literal is behind a function evaluated at each read
//!   (`mergeProps(() => ({ … }))`), and only a constant value counts.
//!
//! Neither "plain" nor "constant" says anything of the members of the value: a plain object
//! passed down keeps its identity while its fields change (a store row, a context object). The
//! readers ask only whether `props.key` itself reads the same value (`crate::snapshots`: a
//! member of a prop's value is never a source).
//!
//! A key passed at some tags and absent at others is constant when every value passed is: each
//! render of the component reads one fixed value at the key (the props object's keys are fixed
//! per tag). Constant means the value a read returns is the same at every read of one render,
//! not that every render gets the same value: `<Label text="a" />` and `<Label text="b" />`
//! render two components, each of which never sees a change.
//!
//! `merge(defaults, props)` and `omit(props, …)` are the reader's: a merged key is constant when
//! both the default and every site's value are (`crate::snapshots::Captures::props_constant`).
//!
//! # Cost
//!
//! Built once per module, on first use, by a consumer about to report on the props premise (a
//! rule never asks before its own cheaper checks passed). When no function qualifies, nothing is
//! walked. Otherwise one walk of the module, attributes of the qualifying components' tags only:
//! one map entry per (component, key) (keys inline up to 24 bytes). Whether a value is plain is
//! a lookup in the JSX facts (computed once per module, by node), asked before the evaluation
//! fact. Answers are hash lookups.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_str::CompactStr;
use rustc_hash::FxHashMap;

use oxc_semantic::Scoping;
use oxc_syntax::symbol::SymbolId;

use crate::calls::{Calls, Escape, FnId, Rendered, Role, SiteKind, UseKind};
use crate::jsx::JsxFacts;

/// Whether a prop never changes (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Constancy {
    /// The same value at every read, at every render site.
    Constant,
    /// Not proven, and why.
    Unknown(Unproven),
}

impl Constancy {
    pub fn is_constant(self) -> bool {
        self == Constancy::Constant
    }
}

/// Why a prop is not proven constant ([`Constancy::Unknown`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unproven {
    /// Some render site is not seen: the function is exported, passed on, stored, called,
    /// rendered through an alias, `<Dynamic>` or `createComponent`, unused, or the module is
    /// opaque.
    Sites,
    /// A tag spreads an object whose keys are not proven.
    Spread(Span),
    /// A tag has a namespaced attribute.
    Namespaced(Span),
    /// A tag passes a value at the key as a getter, and the value is not proven constant: the
    /// first one found.
    Changing(Span),
}

/// One component's tags, as the walk found them.
#[derive(Debug, Default)]
struct Component {
    /// The render sites the call graph lists.
    sites: u32,
    /// The binding its tags name.
    symbol: Option<SymbolId>,
    /// Its closing tags' names, by start (the call graph counts each as a use that escapes).
    closing: Vec<u32>,
    /// The tags the walk matched to them.
    seen: u32,
    /// The first spread or namespaced attribute: every key unknown.
    unknown: Option<Unproven>,
    /// Each key passed at some tag: `None` while every value is constant, else the first value
    /// that is not.
    keys: FxHashMap<CompactStr, Option<Span>>,
}

/// Per-prop constancy of the module's components (see the module documentation).
#[derive(Debug, Default)]
pub struct PropConstancy {
    components: FxHashMap<FnId, Component>,
}

impl PropConstancy {
    /// The components' props, over the call graph and one walk of `program`; `jsx` is the
    /// module's JSX facts (whether the compiler passes a value plain), `constant` the evaluation
    /// fact's [`Settled::Constant`](crate::evaluation::Settled::Constant) for an attribute's
    /// expression.
    pub fn find(
        program: &Program<'_>,
        scoping: &Scoping,
        calls: &Calls,
        jsx: &JsxFacts,
        constant: &dyn Fn(&Expression<'_>) -> bool,
    ) -> Self {
        let mut components: FxHashMap<FnId, Component> = FxHashMap::default();
        // The tags' name spans, by start: each one a render site of a qualifying component.
        let mut tags: FxHashMap<u32, FnId> = FxHashMap::default();
        if calls.opaque() {
            return Self { components };
        }
        for id in calls.ids() {
            solid_kernel::work::tick();
            if !Self::qualifies(calls, id) {
                continue;
            }
            let sites = calls.sites(id);
            tags.extend(sites.iter().map(|site| (site.span.start, id)));
            components.insert(
                id,
                Component {
                    sites: sites.len() as u32,
                    ..Component::default()
                },
            );
        }
        if components.is_empty() {
            return Self { components };
        }
        let mut walk = Tags {
            scoping,
            jsx,
            constant,
            tags: &tags,
            components: &mut components,
        };
        walk.visit_program(program);
        // The call graph records a closing tag's name as a use that escapes (`Escape::Other`),
        // and keeps the first escape only: a component with a closing tag is kept only when
        // every use of its binding is one of its matched tags or one of their closing tags.
        for (&id, component) in components.iter_mut() {
            solid_kernel::work::tick();
            if calls.get(id).escape.is_none() || component.seen != component.sites {
                continue;
            }
            component.closing.sort_unstable();
            let accounted = component.symbol.is_some_and(|symbol| {
                calls.uses(symbol).iter().all(|(used, found)| {
                    solid_kernel::work::tick();
                    *used == symbol
                        && match found.kind {
                            UseKind::Tag { component: true } => {
                                tags.get(&found.span.start) == Some(&id)
                            }
                            UseKind::Other => {
                                component.closing.binary_search(&found.span.start).is_ok()
                            }
                            _ => false,
                        }
                })
            });
            if !accounted {
                component.seen = u32::MAX;
            }
        }
        Self { components }
    }

    /// Whether every render site of `id` may be a tag of this module, from the call graph
    /// alone: rendered by a tag ([`Rendered::Written`]), escaping nowhere but maybe through a
    /// closing tag ([`Escape::Other`], which [`PropConstancy::find`] then checks use by use),
    /// run by nothing but tags (see the module documentation). Linear in its sites.
    pub fn qualifies(calls: &Calls, id: FnId) -> bool {
        // How the function is used (`calls::function_use`): rendered by a proven Solid render
        // site, never called directly. Its `escapes` also counts a closing tag's name, so the
        // uses are checked one by one instead ([`PropConstancy::find`]).
        let used = calls
            .get(id)
            .node
            .map(|node| calls.function_use(node))
            .unwrap_or_default();
        !calls.opaque()
            && used.rendered
            && !used.called
            && calls.rendered(id) == Rendered::Written
            && matches!(calls.get(id).escape, None | Some(Escape::Other))
            && calls.sites(id).iter().all(|site| {
                solid_kernel::work::tick();
                site.kind == SiteKind::Callback(Role::Render)
            })
    }

    /// Whether the prop `key` of the component `id` never changes.
    pub fn prop(&self, id: FnId, key: &str) -> Constancy {
        let Some(component) = self.seen(id) else {
            return Constancy::Unknown(Unproven::Sites);
        };
        if let Some(why) = component.unknown {
            return Constancy::Unknown(why);
        }
        match component.keys.get(key) {
            Some(Some(span)) => Constancy::Unknown(Unproven::Changing(*span)),
            // Constant wherever passed, absent elsewhere.
            Some(None) | None => Constancy::Constant,
        }
    }

    /// Whether every prop of the component `id` never changes (a rest pattern's object holds
    /// them all), and its keys are fixed at every tag (no spread).
    pub fn every(&self, id: FnId) -> Constancy {
        let Some(component) = self.seen(id) else {
            return Constancy::Unknown(Unproven::Sites);
        };
        if let Some(why) = component.unknown {
            return Constancy::Unknown(why);
        }
        match component
            .keys
            .values()
            .flatten()
            .min_by_key(|span| span.start)
        {
            Some(span) => Constancy::Unknown(Unproven::Changing(*span)),
            None => Constancy::Constant,
        }
    }

    /// The component's tags, when every render site was matched to one.
    fn seen(&self, id: FnId) -> Option<&Component> {
        self.components
            .get(&id)
            .filter(|component| component.seen == component.sites)
    }
}

/// The walk over the qualifying components' tags.
struct Tags<'w> {
    scoping: &'w Scoping,
    jsx: &'w JsxFacts,
    constant: &'w dyn Fn(&Expression<'_>) -> bool,
    tags: &'w FxHashMap<u32, FnId>,
    components: &'w mut FxHashMap<FnId, Component>,
}

impl Tags<'_> {
    /// The qualifying component a tag renders, when its name is one of the sites.
    fn component(&self, element: &JSXOpeningElement<'_>) -> Option<FnId> {
        let JSXElementName::IdentifierReference(name) = &element.name else {
            return None;
        };
        self.tags.get(&name.span.start).copied()
    }

    fn element(&mut self, id: FnId, element: &JSXElement<'_>) {
        let constant = self.constant;
        let mut found: Vec<(&str, Option<Span>)> = Vec::new();
        let mut unknown = None;
        for attribute in &element.opening_element.attributes {
            solid_kernel::work::tick();
            match attribute {
                JSXAttributeItem::Attribute(attribute) => {
                    let JSXAttributeName::Identifier(name) = &attribute.name else {
                        unknown.get_or_insert(Unproven::Namespaced(attribute.span));
                        continue;
                    };
                    let key = name.name.as_str();
                    let fixed = key != "ref"
                        && match &attribute.value {
                            None | Some(JSXAttributeValue::StringLiteral(_)) => true,
                            Some(JSXAttributeValue::ExpressionContainer(container)) => {
                                match container.expression.as_expression() {
                                    Some(expression) => {
                                        self.plain(expression, true) || constant(expression)
                                    }
                                    None => false,
                                }
                            }
                            Some(
                                JSXAttributeValue::Element(_) | JSXAttributeValue::Fragment(_),
                            ) => false,
                        };
                    found.push((key, (!fixed).then_some(attribute.span)));
                }
                JSXAttributeItem::SpreadAttribute(spread) => {
                    if !self.literal_spread(&spread.argument, &mut found) {
                        unknown.get_or_insert(Unproven::Spread(spread.span));
                    }
                }
            }
        }
        if !element.children.is_empty() {
            let text = match element.children.as_slice() {
                // One expression the compiler passes as it is: `children: value`.
                [JSXChild::ExpressionContainer(container)] => container
                    .expression
                    .as_expression()
                    .is_some_and(|expression| self.plain(expression, true)),
                children => children.iter().all(|child| {
                    solid_kernel::work::tick();
                    matches!(child, JSXChild::Text(_))
                }),
            };
            let span = element
                .children
                .first()
                .map(GetSpan::span)
                .unwrap_or(element.span);
            found.push(("children", (!text).then_some(span)));
        }
        let symbol = match &element.opening_element.name {
            JSXElementName::IdentifierReference(name) => name
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id()),
            _ => None,
        };
        let closing = match element
            .closing_element
            .as_ref()
            .map(|closing| &closing.name)
        {
            Some(JSXElementName::IdentifierReference(name)) => Some(name.span.start),
            _ => None,
        };
        let component = self
            .components
            .get_mut(&id)
            .expect("a qualifying component");
        component.seen += 1;
        if component.symbol.is_none() {
            component.symbol = symbol;
        } else if symbol != component.symbol {
            component.seen = u32::MAX;
        }
        component.closing.extend(closing);
        if component.unknown.is_none() {
            component.unknown = unknown;
        }
        for (key, changing) in found {
            let slot = component.keys.entry(CompactStr::from(key)).or_insert(None);
            if slot.is_none() {
                *slot = changing;
            }
        }
    }

    /// Whether the compiler passes `expression` as it is, evaluated once when the tag runs: a
    /// plain data property for an attribute or the one child (`tags`, the render plan's
    /// `isDynamic(value, { checkMember: true, checkTags: true })`), a source object of its own
    /// for a spread (not `tags`). Never through the static marker (see the module
    /// documentation). An expression the JSX facts do not answer is not plain.
    fn plain(&self, expression: &Expression<'_>, tags: bool) -> bool {
        self.jsx
            .get(expression.node_id())
            .is_some_and(|dynamic| !dynamic.is_dynamic(tags, false))
    }

    /// A spread of an object literal of plain data properties at static keys: each its own
    /// attribute. `false` for anything else.
    fn literal_spread<'b>(
        &self,
        argument: &'b Expression<'_>,
        found: &mut Vec<(&'b str, Option<Span>)>,
    ) -> bool {
        let Expression::ObjectExpression(object) = argument.without_parentheses() else {
            return false;
        };
        // The literal passed as it is, one source object: every value read from it is the one
        // evaluated when the tag ran.
        let plain = self.plain(argument, false);
        let start = found.len();
        for property in &object.properties {
            solid_kernel::work::tick();
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                found.truncate(start);
                return false;
            };
            // A data property at a static key (a getter or a method is another kind).
            let key = match &property.key {
                PropertyKey::StaticIdentifier(key) => Some(key.name.as_str()),
                PropertyKey::StaticStringLiteral(key) => key.value.as_str(),
                _ => None,
            };
            let Some(key) = key.filter(|key| *key != "__proto__") else {
                found.truncate(start);
                return false;
            };
            let fixed = key != "ref" && (plain || (self.constant)(&property.value));
            found.push((key, (!fixed).then_some(property.span)));
        }
        true
    }
}

impl<'a> Visit<'a> for Tags<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        if let Some(id) = self.component(&element.opening_element) {
            self.element(id, element);
        }
        walk::walk_jsx_element(self, element);
    }
}

/// How each binding of the module is used where a props object could be handed on
/// (opus-pr151 B1): the bindings with a reference anywhere but a read of one of its members, an
/// object pattern's initializer or a JSX spread's argument ([`HandedOn::escapes`]), and the
/// bindings a `const`/`let` declarator's initializer hands one on to, as the whole initializer
/// (an alias, `const p = props`) or as an argument of the call that is the whole initializer
/// (`const m = merge(d, props)`) ([`HandedOn::into`]).
///
/// A props object used only these ways is never written through code the component does not
/// show: a member read reads (never a method's receiver: `props.f()` hands `this` on), an object
/// pattern reads, a JSX spread is read by `mergeProps`, and a binding it flows into is the
/// asker's to check (Solid's `merge`/`omit` results and aliases are props objects of their own;
/// any other binding is a hand-off). Any other use (an argument, `Object.assign(props, …)`,
/// `[props]`, `q = props`, `p={props}`, a returned or stored value, a member as an assignment,
/// update, `delete` or destructuring target, a method's receiver) is an escape.
///
/// One walk of the module, built on first use by a reader about to drop a report; a hash-set
/// insertion per escaping reference, nothing per other node.
#[derive(Debug, Default)]
pub struct HandedOn {
    escapes: rustc_hash::FxHashSet<SymbolId>,
    into: FxHashMap<SymbolId, Vec<SymbolId>>,
}

impl HandedOn {
    pub fn find(program: &Program<'_>, scoping: &Scoping) -> Self {
        let mut walk = Handing {
            scoping,
            found: HandedOn::default(),
            target: 0,
        };
        walk.visit_program(program);
        walk.found
    }

    /// Whether some reference to `symbol` may hand it on (see the type's documentation).
    pub fn escapes(&self, symbol: SymbolId) -> bool {
        self.escapes.contains(&symbol)
    }

    /// The bindings a declarator's initializer hands `symbol` on to.
    pub fn into(&self, symbol: SymbolId) -> &[SymbolId] {
        self.into.get(&symbol).map_or(&[], Vec::as_slice)
    }
}

/// The walk of [`HandedOn::find`].
struct Handing<'s> {
    scoping: &'s Scoping,
    found: HandedOn,
    /// Inside an assignment, update or `delete` target: a member's object there is written.
    target: u32,
}

/// `expression` through parentheses and TypeScript's wrappers.
fn unwrapped<'b, 'a>(mut expression: &'b Expression<'a>) -> &'b Expression<'a> {
    loop {
        expression = match expression {
            Expression::ParenthesizedExpression(inner) => &inner.expression,
            Expression::TSAsExpression(inner) => &inner.expression,
            Expression::TSSatisfiesExpression(inner) => &inner.expression,
            Expression::TSNonNullExpression(inner) => &inner.expression,
            Expression::TSTypeAssertion(inner) => &inner.expression,
            _ => return expression,
        };
    }
}

impl Handing<'_> {
    fn symbol(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        let reference = identifier.reference_id.get()?;
        self.scoping.get_reference(reference).symbol_id()
    }

    fn escape(&mut self, identifier: &IdentifierReference<'_>) {
        if let Some(symbol) = self.symbol(identifier) {
            self.found.escapes.insert(symbol);
        }
    }

    /// A member's object: read, unless the member is written (an escape then).
    fn object(&mut self, object: &Expression<'_>) -> bool {
        match object {
            Expression::Identifier(identifier) => {
                if self.target > 0 {
                    self.escape(identifier);
                }
                true
            }
            _ => false,
        }
    }

    /// A callee whose member hands its object on as `this` (`props.f()`, `(props.f)()`,
    /// `props.f?.()`, ``props.f`…` ``).
    fn receiver(&mut self, callee: &Expression<'_>) {
        let object = match unwrapped(callee) {
            Expression::StaticMemberExpression(member) => &member.object,
            Expression::ComputedMemberExpression(member) => &member.object,
            Expression::PrivateFieldExpression(member) => &member.object,
            Expression::ChainExpression(chain) => match &chain.expression {
                ChainElement::StaticMemberExpression(member) => &member.object,
                ChainElement::ComputedMemberExpression(member) => &member.object,
                ChainElement::PrivateFieldExpression(member) => &member.object,
                _ => return,
            },
            _ => return,
        };
        if let Expression::Identifier(identifier) = unwrapped(object) {
            self.escape(identifier);
        }
    }

    /// A call, its arguments' identifiers handed on to `into` when it is a declarator's whole
    /// initializer.
    fn call<'a>(&mut self, call: &CallExpression<'a>, into: Option<SymbolId>) {
        solid_kernel::work::tick();
        self.receiver(&call.callee);
        self.visit_expression(&call.callee);
        for argument in &call.arguments {
            solid_kernel::work::tick();
            match (into, argument.as_expression().map(unwrapped)) {
                (Some(into), Some(Expression::Identifier(identifier))) => {
                    if let Some(symbol) = self.symbol(identifier) {
                        self.found.into.entry(symbol).or_default().push(into);
                    }
                }
                _ => self.visit_argument(argument),
            }
        }
    }
}

impl<'a> Visit<'a> for Handing<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        solid_kernel::work::tick();
        self.escape(identifier);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        solid_kernel::work::tick();
        if !self.object(&member.object) {
            self.visit_expression(&member.object);
        }
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        solid_kernel::work::tick();
        if !self.object(&member.object) {
            self.visit_expression(&member.object);
        }
        // The key is read whatever the member is.
        let target = std::mem::take(&mut self.target);
        self.visit_expression(&member.expression);
        self.target = target;
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        self.call(call, None);
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        self.receiver(&tagged.tag);
        walk::walk_tagged_template_expression(self, tagged);
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        self.target += 1;
        walk::walk_simple_assignment_target(self, target);
        self.target -= 1;
    }

    fn visit_assignment_target(&mut self, target: &AssignmentTarget<'a>) {
        self.target += 1;
        walk::walk_assignment_target(self, target);
        self.target -= 1;
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        let delete = unary.operator == UnaryOperator::Delete;
        self.target += u32::from(delete);
        walk::walk_unary_expression(self, unary);
        self.target -= u32::from(delete);
    }

    fn visit_jsx_spread_attribute(&mut self, spread: &JSXSpreadAttribute<'a>) {
        // `mergeProps` reads the spread object's keys and values.
        if !matches!(unwrapped(&spread.argument), Expression::Identifier(_)) {
            walk::walk_jsx_spread_attribute(self, spread);
        }
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        let Some(init) = &declarator.init else {
            return walk::walk_variable_declarator(self, declarator);
        };
        match (&declarator.id, unwrapped(init)) {
            // An object pattern reads the keys it names (a rest copies the rest).
            (BindingPattern::ObjectPattern(pattern), Expression::Identifier(_)) => {
                self.visit_object_pattern(pattern);
            }
            (BindingPattern::BindingIdentifier(id), init) => {
                let into = id.symbol_id.get();
                match (into, init) {
                    (Some(into), Expression::Identifier(identifier)) => {
                        if let Some(symbol) = self.symbol(identifier) {
                            self.found.into.entry(symbol).or_default().push(into);
                        }
                    }
                    (into, Expression::CallExpression(call)) => self.call(call, into),
                    _ => walk::walk_variable_declarator(self, declarator),
                }
            }
            _ => walk::walk_variable_declarator(self, declarator),
        }
    }
}

//! How each function of the module is used ([`Calls::function_use`]): rendered by Solid, only
//! called, only handed out as a row renderer, or escaping where the module cannot follow it.
//! The component list (`crate::components`) reads it on top of the shape rule.
//!
//! Built in the call graph's own walk and linear pass: the walk records the few positions a
//! use's kind ([`UseKind`]) does not tell apart (a call's arguments, a `.map` callee, a JSX
//! child of `<For>`, a `component={…}` of `<Dynamic>`, a member tag, the object literal a
//! `const` holds), and [`Derive`] classifies each recorded use of a binding that holds a
//! function, or of a `const` object literal that holds functions under static keys, once.
//!
//! # Proof obligations
//!
//! - **Rendered** ([`FunctionUse::rendered`]) needs a render site that is Solid's, proven: a
//!   component tag naming the function's own binding under Solid's JSX (the call graph's
//!   [`Rendered::Written`](super::Rendered::Written)); a member tag `<o.k />` of a `const` `o`
//!   whose object literal holds the function at the static key `k`, once, with every use of
//!   `o` followed (nothing else can replace `o.k`); `component={…}` of a `Dynamic` imported from
//!   `@solidjs/web` (the host resolves it: [`Calls::component`]); or argument 0 of a proven
//!   `createComponent`. A rendered function is a component whatever its name or position.
//! - **Not rendered** ([`FunctionUse::component`] answers `Some(false)`) needs **every** use
//!   seen and none a render: each is a direct call whose arguments are fresh (an object literal
//!   with no getter, setter, spread or `__proto__`, a primitive literal: [`fresh_arguments`]),
//!   so a parameter read once reads what a later member read would; or a row: argument 0 of a
//!   `.map` call (it receives the item, not props), a child of a proven `<For>`/`<Repeat>`
//!   (Solid calls it per row), argument 1 of a proven `mapArray`. An export, a write, an alias,
//!   any other argument, a member read that passes the function on, a call with any other
//!   argument: the function escapes, and the shape rule decides as before. An unused
//!   function, or one in an opaque module, is undecided too.
//! - A cross-module export escapes: importers are not chased.

use oxc_ast::ast::*;
use oxc_span::Span;
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use super::{FnId, UseKind};

/// How a function is used ([`Calls::function_use`](super::Calls::function_use)). Each flag is
/// one kind of use seen; [`FunctionUse::component`] is the decision the component list takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FunctionUse {
    /// A proven Solid render site renders it (see the module documentation).
    pub rendered: bool,
    /// Called directly with fresh arguments ([`fresh_arguments`]).
    pub called: bool,
    /// Handed out as a row renderer: `.map`'s callback, a proven `<For>`/`<Repeat>` child, a
    /// proven `mapArray`'s mapping function.
    pub row: bool,
    /// Used any other way (exported, stored, passed, written, aliased, called with other
    /// arguments), or its module is opaque: what runs it is not known here.
    pub escapes: bool,
}

impl FunctionUse {
    /// Whether the function is a component by its uses: `Some(true)` when rendered (any other
    /// use aside), `Some(false)` when every use is seen and is a call or a row, `None` when it
    /// escapes or is unused (the shape rule decides).
    pub fn component(self) -> Option<bool> {
        if self.rendered {
            Some(true)
        } else if !self.escapes && (self.called || self.row) {
            Some(false)
        } else {
            None
        }
    }
}

/// Whether a call's arguments are fresh: no spread, and each an object literal of plain
/// `key: value` properties or methods (no getter, setter, spread or `__proto__`: reading a
/// member of it runs no code and finds what was written), or a primitive literal. A parameter
/// destructured from such an object reads what a later member read would.
pub(super) fn fresh_arguments(arguments: &[Argument<'_>]) -> bool {
    arguments.iter().all(|argument| {
        let Some(argument) = argument.as_expression() else {
            return false;
        };
        match super::strip(argument) {
            Expression::ObjectExpression(object) => {
                object.properties.iter().all(|property| match property {
                    ObjectPropertyKind::ObjectProperty(property) => {
                        static_key(&property.key).is_none_or(|key| key != "__proto__")
                    }
                    ObjectPropertyKind::MethodProperty(method) => {
                        method.kind == ObjectMethodKind::Method
                    }
                    ObjectPropertyKind::SpreadProperty(_) => false,
                })
            }
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_)
            | Expression::BigIntLiteral(_) => true,
            Expression::TemplateLiteral(template) => template.expressions.is_empty(),
            _ => false,
        }
    })
}

/// A property key's name, when written statically (an identifier, or a string with no escape).
fn static_key<'b>(key: &'b PropertyKey<'_>) -> Option<&'b str> {
    match key {
        PropertyKey::StaticIdentifier(key) => Some(key.name.as_str()),
        PropertyKey::StaticStringLiteral(key) => key.value.as_str(),
        _ => None,
    }
}

/// Where a JSX use stands, by the start of its identifier (a member chain's root).
#[derive(Clone, Copy)]
pub(super) struct JsxUse {
    /// The member read at the use (`o.k`'s `k`), when it is one: one level, static.
    key: Option<Span>,
    kind: JsxPosition,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JsxPosition {
    /// A member tag `<o.k />` (the compiler renders every member tag as a component).
    Tag,
    /// A child of a proven `<For>` or `<Repeat>`: a row renderer.
    Row,
    /// `component={…}` of a proven `<Dynamic>`: rendered.
    Dynamic,
}

/// One property of a recorded object literal.
#[derive(Clone, Copy)]
struct Entry {
    /// The key's text: an identifier's name, or a string's contents.
    key: Span,
    /// The function literal written as the value, when it is one.
    function: Option<NodeId>,
}

/// What the walk records for [`Derive`].
#[derive(Default)]
pub(super) struct Recorder {
    jsx: FxHashMap<u32, JsxUse>,
    /// `const o = { … }` with a function literal among its values, by `o`: its entries' range.
    objects: FxHashMap<SymbolId, (u32, u32)>,
    entries: Vec<Entry>,
    /// The Solid component the element whose opening element the walk enters next is (proven
    /// by import and host), set by the element.
    pub(super) opening: Option<super::SolidComponent>,
}

/// A static one-level member of an identifier (`o.k`): the identifier and the key's span.
fn one_level<'b, 'a>(
    expression: &'b Expression<'a>,
) -> Option<(&'b IdentifierReference<'a>, Option<Span>)> {
    match super::strip(expression) {
        Expression::Identifier(identifier) => Some((identifier, None)),
        Expression::StaticMemberExpression(member) => match super::strip(&member.object) {
            Expression::Identifier(identifier) => Some((identifier, Some(member.property.span))),
            _ => None,
        },
        _ => None,
    }
}

impl Recorder {
    fn jsx(&mut self, expression: &Expression<'_>, kind: JsxPosition) {
        if let Some((identifier, key)) = one_level(expression) {
            self.jsx.insert(identifier.span.start, JsxUse { key, kind });
        }
    }

    /// The children of an element: rows when it is a proven `<For>` or `<Repeat>`.
    pub(super) fn children(
        &mut self,
        component: Option<super::SolidComponent>,
        children: &[JSXChild<'_>],
    ) {
        if !matches!(
            component,
            Some(super::SolidComponent::For | super::SolidComponent::Repeat)
        ) {
            return;
        }
        for child in children {
            if let JSXChild::ExpressionContainer(container) = child
                && let Some(expression) = container.expression.as_expression()
            {
                self.jsx(expression, JsxPosition::Row);
            }
        }
    }

    /// A member tag `<o.k />`: a render of `o.k`.
    pub(super) fn tag(&mut self, member: &JSXMemberExpression<'_>) {
        if let JSXMemberExpressionObject::IdentifierReference(object) = &member.object {
            self.jsx.insert(
                object.span.start,
                JsxUse {
                    key: Some(member.property.span),
                    kind: JsxPosition::Tag,
                },
            );
        }
    }

    /// An attribute of an element that is the proven Solid component `opening`:
    /// `component={…}` of a proven `<Dynamic>` renders its value.
    pub(super) fn attribute(
        &mut self,
        opening: Option<super::SolidComponent>,
        attribute: &JSXAttribute<'_>,
        value: &Expression<'_>,
    ) {
        if opening == Some(super::SolidComponent::Dynamic)
            && matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "component")
        {
            self.jsx(value, JsxPosition::Dynamic);
        }
    }

    /// `const o = <init>`: records the object literal when it holds a function literal under a
    /// key; one that also holds a method, accessor, spread or computed key is not recorded (a
    /// key could not be matched to one value).
    pub(super) fn object(&mut self, symbol: SymbolId, init: &Expression<'_>) {
        let Expression::ObjectExpression(object) = super::strip(init) else {
            return;
        };
        // The cheapest test first: most object literals hold no function literal.
        if !object.properties.iter().any(|property| {
            matches!(property, ObjectPropertyKind::ObjectProperty(property)
                if super::function_node(&property.value).is_some())
        }) {
            return;
        }
        let start = self.entries.len() as u32;
        for property in &object.properties {
            solid_kernel::work::tick();
            let ObjectPropertyKind::ObjectProperty(property) = property else {
                self.entries.truncate(start as usize);
                return;
            };
            let key = match &property.key {
                PropertyKey::StaticIdentifier(key) => key.span,
                // A string written without an escape: its contents are its text.
                PropertyKey::StaticStringLiteral(key)
                    if key
                        .value
                        .as_str()
                        .is_some_and(|value| key.span.size() == value.len() as u32 + 2) =>
                {
                    Span::new(key.span.start + 1, key.span.end - 1)
                }
                PropertyKey::StaticNumericLiteral(key) => key.span,
                _ => {
                    self.entries.truncate(start as usize);
                    return;
                }
            };
            self.entries.push(Entry {
                key,
                function: super::function_node(&property.value),
            });
        }
        self.objects
            .insert(symbol, (start, self.entries.len() as u32));
    }
}

/// The call graph's view [`Derive`] needs.
pub(super) struct Graph<'g> {
    pub source: &'g str,
    pub by_node: &'g FxHashMap<NodeId, FnId>,
    /// Whether the call at a node is a proven primitive, and which.
    pub primitive: &'g dyn Fn(NodeId) -> Option<super::SolidPrimitive>,
    pub solid_jsx: bool,
}

/// What each object's uses decided, by key: kept until every use is seen.
struct ObjectState {
    /// Any use that is not followed: every function it holds escapes.
    spoiled: bool,
}

/// The classification, fed every use of a binding in the call graph's linear pass.
pub(super) struct Derive<'r> {
    recorder: &'r Recorder,
    uses: Vec<FunctionUse>,
    objects: FxHashMap<SymbolId, ObjectState>,
    /// `(object, key span, use)` for each followed member use, applied once the object is known
    /// not to be spoiled.
    members: Vec<(SymbolId, Span, Seen)>,
}

#[derive(Clone, Copy)]
enum Seen {
    Rendered,
    Called,
    Row,
    Escapes,
}

impl FunctionUse {
    fn see(&mut self, seen: Seen) {
        match seen {
            Seen::Rendered => self.rendered = true,
            Seen::Called => self.called = true,
            Seen::Row => self.row = true,
            Seen::Escapes => self.escapes = true,
        }
    }
}

impl<'r> Derive<'r> {
    pub(super) fn new(recorder: &'r Recorder, functions: usize) -> Self {
        Derive {
            recorder,
            uses: vec![FunctionUse::default(); functions],
            objects: FxHashMap::default(),
            members: Vec::new(),
        }
    }

    /// A use of a binding that holds the function `id` (through aliases). `rendered`: the call
    /// graph proved it a render site (a component tag naming the function's own binding under
    /// Solid's JSX).
    pub(super) fn binding(
        &mut self,
        graph: &Graph<'_>,
        id: FnId,
        kind: UseKind,
        span: Span,
        call: Option<&super::CallRecord>,
        rendered: bool,
    ) {
        let seen = match kind {
            UseKind::Call { .. } => match call {
                Some(call) if !call.construct && call.fresh => Seen::Called,
                _ => Seen::Escapes,
            },
            UseKind::Argument { call: node, index } => match ((graph.primitive)(node), index) {
                (Some(super::SolidPrimitive::CreateComponent), 0) => Seen::Rendered,
                (Some(super::SolidPrimitive::MapArray), 1) => Seen::Row,
                _ if index == 0 && call.is_some_and(|call| call.map && !call.construct) => {
                    Seen::Row
                }
                _ => Seen::Escapes,
            },
            UseKind::Tag { .. } if rendered => Seen::Rendered,
            UseKind::JsxAttribute | UseKind::Other => match self.recorder.jsx.get(&span.start) {
                Some(JsxUse {
                    key: None,
                    kind: JsxPosition::Dynamic,
                }) if kind == UseKind::JsxAttribute => Seen::Rendered,
                Some(JsxUse {
                    key: None,
                    kind: JsxPosition::Row,
                }) if kind == UseKind::Other => Seen::Row,
                _ => Seen::Escapes,
            },
            // `typeof f` passes nothing on.
            UseKind::Typeof => return,
            _ => Seen::Escapes,
        };
        self.uses[id.index()].see(seen);
    }

    /// Whether `symbol` holds a recorded object literal.
    pub(super) fn is_object(&self, symbol: SymbolId) -> bool {
        self.recorder.objects.contains_key(&symbol)
    }

    /// A use of a `const` holding a recorded object literal: a followed member use, or one that
    /// spoils every function it holds.
    pub(super) fn object(
        &mut self,
        graph: &Graph<'_>,
        symbol: SymbolId,
        kind: UseKind,
        span: Span,
        call: Option<&super::CallRecord>,
    ) {
        let followed =
            match kind {
                // A read whose value goes nowhere (a condition, `typeof`): passes nothing on.
                UseKind::Member { write: false } | UseKind::Typeof => return,
                UseKind::MethodCall => call.and_then(|call| {
                    let seen = if !call.construct && call.fresh {
                        Seen::Called
                    } else {
                        Seen::Escapes
                    };
                    call.key.map(|key| (key, seen))
                }),
                UseKind::MemberEscape => self.recorder.jsx.get(&span.start).and_then(|position| {
                    match (position.key, position.kind) {
                        (Some(key), JsxPosition::Tag) if graph.solid_jsx => {
                            Some((key, Seen::Rendered))
                        }
                        (Some(key), JsxPosition::Row) => Some((key, Seen::Row)),
                        (Some(key), JsxPosition::Dynamic) => Some((key, Seen::Rendered)),
                        _ => None,
                    }
                }),
                _ => None,
            };
        let state = self
            .objects
            .entry(symbol)
            .or_insert(ObjectState { spoiled: false });
        match followed {
            Some((key, seen)) => self.members.push((symbol, key, seen)),
            None => state.spoiled = true,
        }
    }

    /// Every function's use, by `FnId`; `opaque`: nothing is decided.
    pub(super) fn finish(mut self, graph: &Graph<'_>, opaque: bool) -> Vec<FunctionUse> {
        if opaque {
            return Vec::new();
        }
        let source = graph.source;
        let text = |span: Span| source.get(span.start as usize..span.end as usize);
        for (symbol, &(start, end)) in &self.recorder.objects {
            solid_kernel::work::tick();
            let entries = &self.recorder.entries[start as usize..end as usize];
            let spoiled = self.objects.get(symbol).is_some_and(|state| state.spoiled);
            // An object never used holds functions nothing here runs: undecided, as an unused
            // function's. A spoiled one's escape.
            for entry in entries {
                solid_kernel::work::tick();
                if let Some(id) = entry
                    .function
                    .and_then(|node| graph.by_node.get(&node).copied())
                    && spoiled
                {
                    self.uses[id.index()].escapes = true;
                }
            }
        }
        // Each followed member use, matched to its key: exactly one entry of that text (a
        // repeated key is decided by the last, which a reader matching by text must not
        // guess: every function under it escapes). Each object's table is built once, on its
        // first member use.
        let recorder = self.recorder;
        let mut tables: FxHashMap<SymbolId, FxHashMap<&str, Option<NodeId>>> = FxHashMap::default();
        for &(symbol, key, seen) in &self.members {
            solid_kernel::work::tick();
            if self.objects.get(&symbol).is_some_and(|state| state.spoiled) {
                continue;
            }
            let uses = &mut self.uses;
            let table = tables.entry(symbol).or_insert_with(|| {
                let (start, end) = recorder.objects[&symbol];
                let entries = &recorder.entries[start as usize..end as usize];
                let mut table: FxHashMap<&str, Option<NodeId>> = FxHashMap::default();
                for entry in entries {
                    solid_kernel::work::tick();
                    if let Some(name) = text(entry.key)
                        && table.insert(name, entry.function).is_some()
                    {
                        table.insert(name, None);
                    }
                }
                for entry in entries {
                    solid_kernel::work::tick();
                    if let Some(name) = text(entry.key)
                        && table.get(name) == Some(&None)
                        && let Some(id) = entry
                            .function
                            .and_then(|node| graph.by_node.get(&node).copied())
                    {
                        uses[id.index()].escapes = true;
                    }
                }
                table
            });
            // A key the literal does not write (an inherited member) holds none of its
            // functions; a repeated one escaped above.
            if let Some(Some(node)) = text(key).and_then(|name| table.get(name))
                && let Some(&id) = graph.by_node.get(node)
            {
                self.uses[id.index()].see(seen);
            }
        }
        self.uses
    }
}

//! How each function of the module is used ([`Calls::function_use`]): rendered by Solid, only
//! called with primitive arguments, or used any other way.
//!
//! Built in the call graph's own walk and linear pass: the walk records the few positions a
//! use's kind ([`UseKind`]) does not tell apart (a call's arguments, a `component={…}` of
//! `<Dynamic>`, a member tag, the object literal a `const` holds), and [`Derive`] classifies each
//! recorded use of a binding that holds a function, or of a `const` object literal that holds
//! functions under static keys, once.
//!
//! # Proof obligations
//!
//! - **Rendered** ([`FunctionUse::rendered`]) needs a render site that is Solid's, proven: a
//!   component tag naming the function's own binding under Solid's JSX (the call graph's
//!   [`Rendered::Written`](super::Rendered::Written)); a member tag `<o.k />` of a `const` `o`
//!   whose object literal holds the function at the static key `k`, once, with every use of
//!   `o` followed (nothing else can replace `o.k`); `component={…}` of a `Dynamic` imported from
//!   `@solidjs/web` (the host resolves it: [`Calls::component`]); or argument 0 of a proven
//!   `createComponent`. A rendered function is a component whatever its name or position: the
//!   component list adds it (`crate::components::Shape::decide`).
//! - **Nothing removes a function from the component list.** Being only called, or only handed
//!   out as a row (`.map`, `<For>`, `mapArray`), says nothing of *when* the function runs: a
//!   `<For>` or `mapArray` row and a call in setup code run untracked, once, as a component
//!   does, so an early return or a value read once is as stale (opus-pr116 B1, B2).
//! - **Called with primitives only** ([`FunctionUse::primitive_calls_only`]) needs every use to
//!   be a direct call (`f(…)`, `o.k(…)` of a followed object) whose every argument is a
//!   primitive literal or an object literal of primitive literals ([`primitive_arguments`]):
//!   its parameter then holds values nothing can change, so destructuring the parameter reads
//!   what a later member read would. That proves nothing else (the function may read signals):
//!   `solid/no-destructure`'s report on the parameter and `solid/components-return-once`'s
//!   props premise (its props hold no getters) read it.
//! - Anything else escapes: an export, a write, an alias, an argument, a member read that
//!   passes the function on, any other call. A cross-module export escapes: importers are not
//!   chased.

use oxc_ast::ast::*;
use oxc_span::Span;
use oxc_syntax::node::NodeId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::FxHashMap;

use super::{FnId, UseKind};

/// How a function is used ([`Calls::function_use`](super::Calls::function_use)). Each flag is
/// one kind of use seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FunctionUse {
    /// A proven Solid render site renders it (see the module documentation).
    pub rendered: bool,
    /// Called directly with primitive arguments ([`primitive_arguments`]).
    pub called: bool,
    /// Used any other way (exported, stored, passed, written, aliased, called with other
    /// arguments), or its module is opaque: what runs it is not known here.
    pub escapes: bool,
}

impl FunctionUse {
    /// Every use is a direct call with primitive arguments, and there is one: its parameter
    /// holds what was written at the call, which nothing changes. What `solid/no-destructure`
    /// reads before it reports the parameter, and `solid/components-return-once` before it
    /// takes the parameter for props (the props premise); no other answer follows from it.
    pub fn primitive_calls_only(self) -> bool {
        self.called && !self.rendered && !self.escapes
    }
}

/// Whether a call's arguments are primitive: no spread, and each a primitive literal (a string,
/// a number, a boolean, `null`, a big integer, a template without substitutions) or an object
/// literal of `key: value` properties whose values are such literals (no getter, setter,
/// method, spread, nested object, shorthand or `__proto__`).
pub(super) fn primitive_arguments(arguments: &[Argument<'_>]) -> bool {
    arguments.iter().all(|argument| {
        let Some(argument) = argument.as_expression() else {
            return false;
        };
        match super::strip(argument) {
            Expression::ObjectExpression(object) => {
                object.properties.iter().all(|property| match property {
                    ObjectPropertyKind::ObjectProperty(property) => {
                        !property.shorthand
                            && static_key(&property.key).is_none_or(|key| key != "__proto__")
                            && primitive_literal(&property.value)
                    }
                    ObjectPropertyKind::MethodProperty(_)
                    | ObjectPropertyKind::SpreadProperty(_) => false,
                })
            }
            argument => primitive_literal(argument),
        }
    })
}

/// A literal whose value is a primitive.
fn primitive_literal(expression: &Expression<'_>) -> bool {
    match super::strip(expression) {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_)
        | Expression::BigIntLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        _ => false,
    }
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
    Escapes,
}

impl FunctionUse {
    fn see(&mut self, seen: Seen) {
        match seen {
            Seen::Rendered => self.rendered = true,
            Seen::Called => self.called = true,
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
                Some(call) if !call.construct && call.primitive => Seen::Called,
                _ => Seen::Escapes,
            },
            UseKind::Argument { call: node, index } => match ((graph.primitive)(node), index) {
                (Some(super::SolidPrimitive::CreateComponent), 0) => Seen::Rendered,
                _ => Seen::Escapes,
            },
            UseKind::Tag { .. } if rendered => Seen::Rendered,
            UseKind::JsxAttribute | UseKind::Other => match self.recorder.jsx.get(&span.start) {
                Some(JsxUse {
                    key: None,
                    kind: JsxPosition::Dynamic,
                }) if kind == UseKind::JsxAttribute => Seen::Rendered,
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
        // Most modules record no object: no hash lookup per use then.
        !self.recorder.objects.is_empty() && self.recorder.objects.contains_key(&symbol)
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
                    let seen = if !call.construct && call.primitive {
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

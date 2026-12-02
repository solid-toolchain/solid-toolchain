//! The render fact of one native element in one output mode ([`Effective`]), read from the same
//! attribute planning the emitters lay the element out with ([`super::dom`], [`super::ssr`],
//! [`super::universal`]).

use oxc_span::Span;

use super::dom::{self, Disposition, DomAttrOptions, PlanValue, Synthesized, WriteShape};
use super::ssr::{self, Classified, WriteForm};
use super::universal;
use crate::{
    AttrSlot, ChildrenSource, Confident, ConfidentValue, Element, ExprRef, InlineValue, PlanExpr,
    SpreadEntry, SpreadValue,
};

/// An output mode: what the emitters are asked to generate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// `generate: "dom"`.
    Dom,
    /// `generate: "dom"`, `hydratable: true`.
    DomHydratable,
    /// `generate: "ssr"`.
    Ssr,
    /// `generate: "ssr"`, `hydratable: true`.
    SsrHydratable,
    /// `generate: "universal"`: every native element is its renderer's.
    Universal,
}

impl Mode {
    pub const ALL: [Mode; 5] = [
        Mode::Dom,
        Mode::DomHydratable,
        Mode::Ssr,
        Mode::SsrHydratable,
        Mode::Universal,
    ];

    pub fn hydratable(self) -> bool {
        matches!(self, Mode::DomHydratable | Mode::SsrHydratable)
    }

    pub fn server(self) -> bool {
        matches!(self, Mode::Ssr | Mode::SsrHydratable)
    }
}

/// The output options besides the mode that change what an element writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModeOptions {
    /// Dev output (`setStatefulProperty`).
    pub dev: bool,
    /// `inlineStyles`.
    pub inline_styles: bool,
    /// `delegateEvents`.
    pub delegate_events: bool,
    /// Events delegated beyond the built-in list.
    pub delegated_events: Vec<String>,
    /// `effectWrapper` is on: reactive values are bound in an effect.
    pub effect_wrapper: bool,
}

impl Default for ModeOptions {
    /// The compiler's defaults.
    fn default() -> Self {
        Self {
            dev: false,
            inline_styles: true,
            delegate_events: true,
            delegated_events: Vec::new(),
            effect_wrapper: true,
        }
    }
}

/// Which planning lays the element out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renderer {
    /// The DOM template transform.
    Dom,
    /// The server's string templates.
    Server,
    /// The universal renderer (`generate: "universal"`, or a universal element of dynamic
    /// mode in any mode).
    Universal,
}

/// What one native element writes in one mode.
#[derive(Clone, Debug, PartialEq)]
pub struct Effective {
    pub mode: Mode,
    pub renderer: Renderer,
    /// The element has a spread: `attributes` are its spread's entries (props and sources, in
    /// source order), and its `ref`s after them; the runtime's `spread` applies them.
    pub spread: bool,
    /// One per attribute as written, in source order: `Element::attrs`, or, with a spread, the
    /// spread's entries followed by the element's refs.
    pub attributes: Vec<EffectiveAttr>,
    /// Writes no single attribute owns: the `style` the DOM merges static styles into.
    pub merged: Vec<Write>,
    /// What provides the element's content.
    pub content: Content,
}

/// One attribute as written, and what the mode makes of it.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectiveAttr {
    /// As written (`prop:href`, `onClick`, `children`); `...` for a spread source.
    pub name: String,
    pub span: Span,
    pub fate: Fate,
    /// What it compiles to, in order; empty when it writes nothing (its fate says why). A style
    /// or class object can split into several writes.
    pub writes: Vec<Write>,
}

impl EffectiveAttr {
    /// Its writes are output and nothing later is known to replace them.
    pub fn is_final(&self) -> bool {
        self.fate == Fate::Final
    }

    /// Its value is evaluated in this mode (written, or read by a later spread's runtime).
    pub fn evaluated(&self) -> bool {
        matches!(self.fate, Fate::Final | Fate::MaybeOverridden) && !self.writes.is_empty()
    }
}

/// Whether an attribute's writes are the last of their targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Written, and the last writer of its target(s).
    Final,
    /// A later attribute (its index in [`Effective::attributes`]) writes the same target: this
    /// one is dropped, its value never evaluated.
    ShadowedBy(usize),
    /// Joined into another write: a static `class` into the first `class` (its index), a
    /// static `style` into the merged `style` ([`Effective::merged`], `None`).
    MergedInto(Option<usize>),
    /// A spread entry a later spread source may override at runtime.
    MaybeOverridden,
    /// Nothing is written in this mode.
    Omitted(Omission),
}

/// Why an attribute writes nothing in a mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Omission {
    /// `$key` on the client: server markup identity.
    Key,
    /// `xmlns` on a namespace root, which its wrapper declares.
    Xmlns,
    /// `$ServerOnly` (a marker), or its element on a hydrating client.
    ServerOnly,
    /// `prop:` on the server: a client property.
    ClientProperty,
    /// An event handler on the server, or `ref` in a server spread.
    ServerEvent,
    /// A value that folds to `false`.
    False,
    /// An empty style object, or a class object whose every property is falsy.
    Empty,
    /// A child property written without a value (on the server).
    BareChildProperty,
    /// Content that JSX children replace: `textContent` on the DOM, a child property or a
    /// spread's `children` on the server.
    BesideJsxChildren,
    /// `children` on a void element.
    Void,
    /// A `ref` in a server spread that calls nothing: the server never runs it.
    ServerRef,
    /// Content a textarea's literal default value replaces (a promoted `children`).
    ReplacedByTextareaValue,
}

/// One write.
#[derive(Clone, Debug, PartialEq)]
pub struct Write {
    /// The name written after normalization (`href`, `prop:href`, `value` for a literal
    /// `defaultValue`, `style:color`, `class:active`, an event's lowercase name).
    pub target: String,
    pub path: WritePath,
    pub value: WriteValue,
}

/// How a write reaches the output.
#[derive(Clone, Debug, PartialEq)]
pub enum WritePath {
    /// In the template markup (DOM) or the static server markup.
    Template,
    /// A DOM runtime write: once, or in the root's effect.
    Dom {
        shape: WriteShape,
        effect: bool,
    },
    /// An event listener, delegated or attached.
    Listener {
        delegated: bool,
    },
    Ref,
    /// The element's content (see [`Content`]).
    Content(ContentKey),
    /// A server attribute written at runtime, in a hoisted thunk when it reads something
    /// reactive.
    Server {
        form: WriteForm,
        hoisted: bool,
    },
    /// A `<select>`'s value, read into the state its options are marked from.
    Selection,
    /// A prop of the runtime's `spread`.
    Spread,
    /// A universal renderer's prop: at creation, or in the root's effect.
    Prop {
        effect: bool,
    },
}

/// What a write writes.
#[derive(Clone, Debug, PartialEq)]
pub enum WriteValue {
    /// Written without a value.
    Bare,
    /// A string, entities decoded.
    Text(String),
    /// A value folded at compile time.
    Folded(Confident),
    /// `null` or `undefined`, known at compile time.
    Nullish,
    /// Not known at compile time: its expression, and whether it reads something reactive.
    Dynamic {
        source: Option<ExprRef>,
        reactive: bool,
    },
}

/// The child property or attribute that provides content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentKey {
    InnerHtml,
    TextContent,
    InnerText,
    Children,
    /// A textarea's default value.
    TextareaValue,
}

impl ContentKey {
    fn of(key: &str) -> Option<Self> {
        match key {
            "innerHTML" => Some(ContentKey::InnerHtml),
            "textContent" => Some(ContentKey::TextContent),
            "innerText" => Some(ContentKey::InnerText),
            "children" => Some(ContentKey::Children),
            _ => None,
        }
    }
}

/// What provides an element's content in a mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    /// The last writer of the content.
    pub writer: ContentWriter,
    /// The indexes in `Element::children` of the children that render (their JSX, or the
    /// promoted `children` attribute's on the client).
    pub children: Vec<usize>,
    /// Every attribute that writes content, in the order the mode runs them (DOM: each child
    /// property is written; server: only the last one).
    pub writers: Vec<usize>,
    /// The server writes the children unescaped (`<script>`, `<style>`, or any `innerHTML`).
    pub raw: bool,
}

/// What writes the content last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentWriter {
    /// Nothing: no child renders and no attribute writes content.
    None,
    /// The JSX children.
    Children,
    /// An attribute ([`Effective::attributes`] index).
    Attribute { index: usize, key: ContentKey },
    /// A spread, which may supply `children` or a child property at runtime.
    Spread,
}

impl Effective {
    /// What `element` writes in `mode`. A universal element (dynamic mode) is its renderer's in
    /// every mode.
    pub fn of(element: &Element, mode: Mode, options: &ModeOptions) -> Effective {
        if element.universal || mode == Mode::Universal {
            universal_fact(element, mode, options)
        } else if mode.server() {
            server_fact(element, mode)
        } else {
            dom_fact(element, mode, options)
        }
    }

    /// The final writers of `target` (an attribute index and the write), last first.
    pub fn writers_of<'e>(
        &'e self,
        target: &'e str,
    ) -> impl Iterator<Item = (usize, &'e Write)> + 'e {
        self.attributes
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, attribute)| attribute.is_final())
            .flat_map(move |(index, attribute)| {
                attribute
                    .writes
                    .iter()
                    .rev()
                    .filter(move |write| write.target == target)
                    .map(move |write| (index, write))
            })
    }

    /// Whether a spread source after attribute `index` may override it at runtime.
    pub fn maybe_overridden(&self, index: usize) -> bool {
        self.attributes[index].fate == Fate::MaybeOverridden
    }
}

/// The value a planned DOM attribute writes.
fn dom_value(value: &PlanValue<'_>) -> WriteValue {
    match value {
        PlanValue::None => WriteValue::Bare,
        PlanValue::Literal(text) => WriteValue::Text(text.clone()),
        PlanValue::Folded(folded, ..) => WriteValue::Folded((*folded).clone()),
        PlanValue::Slot(slot) => slot_value(slot),
        PlanValue::Object {
            slot, container, ..
        } => WriteValue::Dynamic {
            source: Some(*container),
            reactive: matches!(slot, AttrSlot::Write { dynamic: true, .. }),
        },
        PlanValue::Part { property, .. } => match &property.evaluated {
            Some(ConfidentValue::Str(text)) => WriteValue::Folded(Confident::Str(text.clone())),
            Some(ConfidentValue::Num(number)) => WriteValue::Folded(Confident::Num(*number)),
            Some(ConfidentValue::Bool(value)) => WriteValue::Folded(Confident::Bool(*value)),
            Some(ConfidentValue::Nullish | ConfidentValue::Object) | None => WriteValue::Dynamic {
                source: Some(property.value),
                reactive: property.dynamic,
            },
        },
        PlanValue::NoInline(inner) => dom_value(inner),
    }
}

/// The value an attribute slot writes as written.
fn slot_value(slot: &AttrSlot) -> WriteValue {
    let source = |value: &PlanExpr| match value {
        PlanExpr::Source(value) => Some(*value),
        PlanExpr::Folded(_) | PlanExpr::Synth(_) | PlanExpr::Show(_) => None,
    };
    match slot {
        AttrSlot::Inline { value, .. } => inline_value(value),
        AttrSlot::Write { nullish: true, .. } => WriteValue::Nullish,
        AttrSlot::Write { value, dynamic, .. } => WriteValue::Dynamic {
            source: source(value),
            reactive: *dynamic,
        },
        AttrSlot::Event {
            handler, dynamic, ..
        } => WriteValue::Dynamic {
            source: source(&handler.value),
            reactive: *dynamic,
        },
        AttrSlot::Ref(shape) => WriteValue::Dynamic {
            source: source(&shape.value),
            reactive: false,
        },
        AttrSlot::Children(children) => match &children.folded {
            Some(value) => inline_value(value),
            None => WriteValue::Dynamic {
                source: children
                    .child
                    .as_ref()
                    .and_then(|child| source(&child.value)),
                reactive: children
                    .child
                    .as_ref()
                    .is_some_and(|child| child.kind == crate::InsertKind::Dynamic),
            },
        },
    }
}

fn inline_value(value: &InlineValue) -> WriteValue {
    match value {
        InlineValue::Bare => WriteValue::Bare,
        InlineValue::Text(text) => WriteValue::Text(text.clone()),
        InlineValue::Folded(folded) => WriteValue::Folded(folded.clone()),
    }
}

/// The name and span of each attribute slot as written.
fn slot_name(slot: &AttrSlot) -> (String, Span) {
    match slot {
        AttrSlot::Inline { name, span, .. }
        | AttrSlot::Write { name, span, .. }
        | AttrSlot::Event { name, span, .. } => (name.clone(), *span),
        AttrSlot::Ref(shape) => ("ref".to_owned(), shape.span),
        AttrSlot::Children(children) => ("children".to_owned(), children.span),
    }
}

fn blank(element: &Element) -> Vec<EffectiveAttr> {
    element
        .attrs
        .iter()
        .map(|slot| {
            let (name, span) = slot_name(slot);
            EffectiveAttr {
                name,
                span,
                fate: Fate::Final,
                writes: Vec::new(),
            }
        })
        .collect()
}

/// The children of `element` that render when its JSX children do.
fn all_children(element: &Element) -> Vec<usize> {
    (0..element.children.len()).collect()
}

/// The last `children` attribute, which the client renders when the plan promoted it.
fn promoted_children(element: &Element) -> Option<usize> {
    if element.children_source != ChildrenSource::ChildrenAttribute {
        return None;
    }
    element
        .attrs
        .iter()
        .rposition(|slot| matches!(slot, AttrSlot::Children(_)))
}

fn dom_fact(element: &Element, mode: Mode, options: &ModeOptions) -> Effective {
    if let Some(spread) = &element.spread {
        return spread_fact(element, spread, mode, Renderer::Dom);
    }
    let attr_options = DomAttrOptions {
        hydratable: mode.hydratable(),
        dev: options.dev,
        inline_styles: options.inline_styles,
    };
    let tag = element.tag.as_str();
    let mut attributes = blank(element);
    // The planning refuses only on input no valid module reaches; the fact is then unknown.
    let skip_xmlns = solid_html::xml_wrapper(tag, element.xmlns.as_deref()).is_some()
        || tag == "svg"
        || tag == "math";
    let Ok(planned) = dom::plan_attributes(element, skip_xmlns, attr_options) else {
        return Effective {
            mode,
            renderer: Renderer::Dom,
            spread: false,
            attributes,
            merged: Vec::new(),
            content: Content {
                writer: ContentWriter::None,
                children: Vec::new(),
                writers: Vec::new(),
                raw: false,
            },
        };
    };
    let mut planned_slots = vec![false; element.attrs.len()];
    let mut merged = Vec::new();
    let mut writers = Vec::new();
    for plan in &planned.attributes {
        let value = dom_value(&plan.value);
        let write = |path: WritePath, target: String| Write {
            target,
            path,
            value: value.clone(),
        };
        let written = match dom::disposition(plan, tag, attr_options) {
            Disposition::Skip => Err(if plan.key == "$ServerOnly" {
                Omission::ServerOnly
            } else {
                Omission::False
            }),
            Disposition::Inline(_) => Ok(write(WritePath::Template, plan.key.clone())),
            // Explicit JSX children win over `textContent`.
            Disposition::Runtime if element.flags.has_jsx_children && plan.key == "textContent" => {
                Err(Omission::BesideJsxChildren)
            }
            Disposition::Runtime => Ok(match plan.value {
                PlanValue::Slot(AttrSlot::Event { .. }) => {
                    let event = plan.key[2..].to_ascii_lowercase();
                    let delegated =
                        dom::delegates(&event, options.delegate_events, &options.delegated_events);
                    write(WritePath::Listener { delegated }, event)
                }
                PlanValue::Slot(AttrSlot::Ref(_)) => write(WritePath::Ref, plan.key.clone()),
                _ => {
                    let effect = dom::bound_in_effect(plan, options.effect_wrapper);
                    let (literal, assigns_identifier) = match &plan.value {
                        PlanValue::Literal(_)
                        | PlanValue::Folded(Confident::Str(_) | Confident::Num(_), ..) => {
                            (true, false)
                        }
                        PlanValue::Part { property, .. } => (
                            false,
                            property.assigns_identifier && property.fold.is_none(),
                        ),
                        _ => (false, false),
                    };
                    let shape = if effect {
                        dom::write_shape(
                            &plan.key,
                            tag,
                            true,
                            false,
                            element.flags.maybe_checkable,
                            plan.synthesized,
                            false,
                            attr_options,
                        )
                    } else {
                        dom::write_shape(
                            &plan.key,
                            tag,
                            false,
                            literal,
                            element.flags.maybe_checkable,
                            plan.synthesized,
                            assigns_identifier,
                            attr_options,
                        )
                    };
                    write(WritePath::Dom { shape, effect }, plan.key.clone())
                }
            }),
        };
        let Some(slot) = plan.slot else {
            if let Ok(write) = written {
                merged.push(write);
            }
            continue;
        };
        planned_slots[slot] = true;
        match written {
            Ok(write) => {
                // Each child property the DOM writes is content, in the order it is written.
                if plan.synthesized == Synthesized::No
                    && solid_html::is_child_property(&plan.key)
                    && !writers.contains(&slot)
                {
                    writers.push(slot);
                }
                attributes[slot].writes.push(write);
            }
            Err(omission) => {
                if attributes[slot].writes.is_empty() {
                    attributes[slot].fate = Fate::Omitted(omission);
                }
            }
        }
    }
    for &(slot, winner) in &planned.shadowed {
        planned_slots[slot] = true;
        attributes[slot].fate = match winner {
            Some(winner) => Fate::ShadowedBy(winner),
            None => Fate::MergedInto(None),
        };
    }
    for &(slot, into) in &planned.merged {
        planned_slots[slot] = true;
        attributes[slot].fate = Fate::MergedInto(into);
    }
    // A slot written and omitted in parts (a class object's falsy properties) is written.
    for attribute in &mut attributes {
        if !attribute.writes.is_empty() {
            attribute.fate = Fate::Final;
        }
    }
    let textarea = planned.content.as_ref().and_then(|content| content.slot);
    if let Some(slot) = textarea {
        planned_slots[slot] = true;
        attributes[slot].writes.push(Write {
            target: "value".to_owned(),
            path: WritePath::Content(ContentKey::TextareaValue),
            value: dom_value(&planned.content.as_ref().expect("a content").value),
        });
    }
    let promoted = promoted_children(element);
    for (slot, attribute) in element.attrs.iter().enumerate() {
        if planned_slots[slot] {
            continue;
        }
        let fate = match attribute {
            // A textarea's literal default value replaces its children, a promoted one too.
            AttrSlot::Children(_) if textarea.is_some() => {
                Fate::Omitted(Omission::ReplacedByTextareaValue)
            }
            AttrSlot::Children(_) => match promoted {
                Some(promoted) if promoted == slot => {
                    attributes[slot].writes.push(Write {
                        target: "children".to_owned(),
                        path: WritePath::Content(ContentKey::Children),
                        value: slot_value(attribute),
                    });
                    Fate::Final
                }
                Some(promoted) => Fate::ShadowedBy(promoted),
                None => Fate::Omitted(Omission::BesideJsxChildren),
            },
            _ => {
                let (name, _) = slot_name(attribute);
                match name.as_str() {
                    "$key" => Fate::Omitted(Omission::Key),
                    "xmlns" => Fate::Omitted(Omission::Xmlns),
                    // Planned into nothing: a class object whose every property is falsy.
                    _ => Fate::Omitted(Omission::Empty),
                }
            }
        };
        attributes[slot].fate = fate;
    }
    // A slot every part of which folded away (a class object of falsy values) writes nothing.
    for (slot, attribute) in attributes.iter_mut().enumerate() {
        if attribute.fate == Fate::Final && attribute.writes.is_empty() && planned_slots[slot] {
            attribute.fate = Fate::Omitted(Omission::Empty);
        }
    }
    let void = solid_html::is_void_element(tag);
    let children = if void || textarea.is_some() || tag == "noscript" {
        Vec::new()
    } else {
        all_children(element)
    };
    let writer = if let Some(slot) = textarea {
        ContentWriter::Attribute {
            index: slot,
            key: ContentKey::TextareaValue,
        }
    } else if let Some(&slot) = writers.last() {
        ContentWriter::Attribute {
            index: slot,
            key: ContentKey::of(&attributes[slot].name).unwrap_or(ContentKey::Children),
        }
    } else if let Some(slot) = promoted.filter(|_| !children.is_empty()) {
        ContentWriter::Attribute {
            index: slot,
            key: ContentKey::Children,
        }
    } else if !children.is_empty() {
        ContentWriter::Children
    } else {
        ContentWriter::None
    };
    let mut writers = writers;
    if let Some(slot) = textarea {
        writers.push(slot);
    }
    Effective {
        mode,
        renderer: Renderer::Dom,
        spread: false,
        attributes,
        merged,
        content: Content {
            writer,
            children,
            writers,
            raw: false,
        },
    }
}

fn server_fact(element: &Element, mode: Mode) -> Effective {
    if let Some(spread) = &element.spread {
        return spread_fact(element, spread, mode, Renderer::Server);
    }
    let tag = element.tag.as_str();
    let mut attributes = blank(element);
    let bound = ssr::bound_slots(element);
    let planned = ssr::plan(element, bound);
    let mut content = ssr::Content::default();
    let mut content_slots = Vec::new();
    for attribute in &planned.attributes {
        let slot = attribute.slot;
        let value = match &attribute.value {
            ssr::Value::Bare => WriteValue::Bare,
            ssr::Value::Text(text) => WriteValue::Text((*text).to_owned()),
            ssr::Value::Folded(folded) => WriteValue::Folded((*folded).clone()),
            ssr::Value::Runtime(slot) => slot_value(slot),
        };
        let target = attribute.key.clone();
        let write = |path| Write {
            target: target.clone(),
            path,
            value: value.clone(),
        };
        let fate_or_write = match ssr::classify(attribute) {
            Classified::Omitted(omission) => Err(match omission {
                ssr::Omission::Prop => Omission::ClientProperty,
                ssr::Omission::Event => Omission::ServerEvent,
                ssr::Omission::ServerOnly => Omission::ServerOnly,
                ssr::Omission::BareChildProperty => Omission::BareChildProperty,
                ssr::Omission::False => Omission::False,
                ssr::Omission::EmptyStyle => Omission::Empty,
            }),
            Classified::Bare | Classified::Static { .. } => Ok(write(WritePath::Template)),
            Classified::Content(value) => {
                if content.record(tag, &attribute.key, value) {
                    content_slots.push(slot);
                    Ok(write(WritePath::Content(
                        ContentKey::of(&attribute.key).unwrap_or(ContentKey::Children),
                    )))
                } else {
                    Err(Omission::Void)
                }
            }
            Classified::Ref(_) => Ok(write(WritePath::Ref)),
            Classified::Runtime(AttrSlot::Write {
                object,
                template,
                dynamic_with_tags,
                marked,
                ..
            }) => {
                let form = ssr::write_form(&attribute.key, object.as_deref(), *template);
                if form == WriteForm::EmptyStyle {
                    Err(Omission::Empty)
                } else {
                    Ok(write(WritePath::Server {
                        form,
                        hoisted: *dynamic_with_tags && !marked,
                    }))
                }
            }
            Classified::Runtime(_) => unreachable!("only writes are written at runtime"),
        };
        match fate_or_write {
            Ok(write) => attributes[slot].writes.push(write),
            Err(omission) => attributes[slot].fate = Fate::Omitted(omission),
        }
    }
    for &(slot, winner) in &planned.shadowed {
        attributes[slot].fate = Fate::ShadowedBy(winner);
    }
    for &slot in bound {
        attributes[slot].fate = Fate::Final;
        attributes[slot].writes.push(Write {
            target: "value".to_owned(),
            path: WritePath::Selection,
            value: slot_value(&element.attrs[slot]),
        });
    }
    // Only the last bound `value` is read.
    if let Some((&last, earlier)) = bound.split_last() {
        for &slot in earlier {
            attributes[slot].fate = Fate::ShadowedBy(last);
            attributes[slot].writes.clear();
        }
    }
    let textarea = planned.content.as_ref().map(|content| content.slot);
    if let Some(slot) = textarea {
        attributes[slot].writes.push(Write {
            target: "value".to_owned(),
            path: WritePath::Content(ContentKey::TextareaValue),
            value: slot_value(&element.attrs[slot]),
        });
    }
    let void = solid_html::is_void_element(tag);
    let replaces = ssr::Content::replaces_children(element);
    // Only the last child property is written, and none beside JSX children.
    let last = content_slots.last().copied();
    for &slot in &content_slots {
        if !replaces || textarea.is_some() {
            attributes[slot].fate = Fate::Omitted(Omission::BesideJsxChildren);
            attributes[slot].writes.clear();
        } else if Some(slot) != last {
            attributes[slot].fate = Fate::ShadowedBy(last.expect("a last child property"));
            attributes[slot].writes.clear();
        }
    }
    // The children the plan promoted from a `children` attribute render when that attribute
    // is the content the server writes.
    let promoted_written = promoted_children(element)
        .is_some_and(|promoted| replaces && textarea.is_none() && last == Some(promoted));
    let children = if void
        || textarea.is_some()
        || (element.children_source != ChildrenSource::Jsx && !promoted_written)
    {
        Vec::new()
    } else {
        all_children(element)
    };
    let writer = match (textarea, last) {
        (Some(slot), _) => ContentWriter::Attribute {
            index: slot,
            key: ContentKey::TextareaValue,
        },
        (None, Some(slot)) if replaces => ContentWriter::Attribute {
            index: slot,
            key: ContentKey::of(&attributes[slot].name).unwrap_or(ContentKey::Children),
        },
        _ if !children.is_empty() => ContentWriter::Children,
        _ => ContentWriter::None,
    };
    let writers = match writer {
        ContentWriter::Attribute { index, .. } => vec![index],
        ContentWriter::None | ContentWriter::Children | ContentWriter::Spread => Vec::new(),
    };
    Effective {
        mode,
        renderer: Renderer::Server,
        spread: false,
        attributes,
        merged: Vec::new(),
        content: Content {
            writer,
            children,
            writers,
            raw: (matches!(tag, "script" | "style") && !element.flags.foreign_raw_text)
                || content.raw,
        },
    }
}

fn universal_fact(element: &Element, mode: Mode, options: &ModeOptions) -> Effective {
    if let Some(spread) = &element.spread {
        return spread_fact(element, spread, mode, Renderer::Universal);
    }
    let mut attributes = blank(element);
    let promoted = promoted_children(element);
    // Every attribute is a prop, in source order: the renderer decides what a repeated one
    // does, so none shadows another here.
    for (index, slot) in element.attrs.iter().enumerate() {
        let (name, _) = slot_name(slot);
        let path = match slot {
            AttrSlot::Ref(_) => WritePath::Ref,
            AttrSlot::Children(_) => {
                if Some(index) == promoted {
                    WritePath::Content(ContentKey::Children)
                } else {
                    attributes[index].fate = match promoted {
                        Some(promoted) => Fate::ShadowedBy(promoted),
                        None => Fate::Omitted(Omission::BesideJsxChildren),
                    };
                    continue;
                }
            }
            AttrSlot::Inline { .. } | AttrSlot::Write { .. } | AttrSlot::Event { .. } => {
                WritePath::Prop {
                    effect: universal::in_effect(slot, options.effect_wrapper),
                }
            }
        };
        attributes[index].writes.push(Write {
            target: name,
            path,
            value: slot_value(slot),
        });
    }
    let children = all_children(element);
    let writer = match promoted {
        Some(index) => ContentWriter::Attribute {
            index,
            key: ContentKey::Children,
        },
        None if !children.is_empty() => ContentWriter::Children,
        None => ContentWriter::None,
    };
    Effective {
        mode,
        renderer: Renderer::Universal,
        spread: false,
        attributes,
        merged: Vec::new(),
        content: Content {
            writer,
            writers: promoted.into_iter().collect(),
            children,
            raw: false,
        },
    }
}

/// A spread element: every entry is a prop of the runtime's `spread`, in order; a later prop of
/// the same name shadows an earlier one, and a later source may override any. Refs follow.
fn spread_fact(
    element: &Element,
    spread: &crate::Spread,
    mode: Mode,
    renderer: Renderer,
) -> Effective {
    let server = renderer == Renderer::Server;
    let tag = element.tag.as_str();
    let mut attributes = Vec::with_capacity(spread.entries.len());
    let last_source = spread
        .entries
        .iter()
        .rposition(|entry| matches!(entry, SpreadEntry::Source { .. }));
    // The last index of each prop's target, to find what shadows what (linear).
    let mut last_of: rustc_hash::FxHashMap<String, usize> = rustc_hash::FxHashMap::default();
    for (index, entry) in spread.entries.iter().enumerate() {
        let (name, span, write) = match entry {
            SpreadEntry::Source {
                value,
                span,
                dynamic,
                ..
            } => (
                "...".to_owned(),
                *span,
                Some(Write {
                    target: "...".to_owned(),
                    path: WritePath::Spread,
                    value: WriteValue::Dynamic {
                        source: Some(*value),
                        reactive: *dynamic,
                    },
                }),
            ),
            SpreadEntry::Prop {
                name, span, value, ..
            } => {
                let omitted = if server {
                    ssr::spread_omits(name, element.flags.has_jsx_children)
                } else {
                    renderer == Renderer::Dom
                        && name == "children"
                        && element.flags.has_jsx_children
                };
                let target = if renderer == Renderer::Dom {
                    dom::spread_key(tag, name).to_owned()
                } else {
                    name.clone()
                };
                let write = (!omitted).then(|| Write {
                    target,
                    path: WritePath::Spread,
                    value: spread_value(value),
                });
                (name.clone(), *span, write)
            }
            // Server markup identity: the client's spread drops it.
            SpreadEntry::Key { span, value, .. } => (
                "$key".to_owned(),
                *span,
                server.then(|| Write {
                    target: "_key".to_owned(),
                    path: WritePath::Spread,
                    value: spread_value(value),
                }),
            ),
        };
        let fate = match &write {
            None => Fate::Omitted(if name == "children" {
                Omission::BesideJsxChildren
            } else if name == "$key" {
                Omission::Key
            } else if name.starts_with("prop:") {
                Omission::ClientProperty
            } else {
                Omission::ServerEvent
            }),
            Some(_) if last_source.is_some_and(|last| last > index) => Fate::MaybeOverridden,
            Some(_) => Fate::Final,
        };
        if let Some(write) = &write
            && write.target != "..."
        {
            last_of.insert(write.target.clone(), index);
        }
        attributes.push(EffectiveAttr {
            name,
            span,
            fate,
            writes: write.into_iter().collect(),
        });
    }
    for (index, attribute) in attributes.iter_mut().enumerate() {
        let Some(write) = attribute.writes.first() else {
            continue;
        };
        if write.target == "..." {
            continue;
        }
        if let Some(&last) = last_of.get(&write.target)
            && last != index
        {
            attribute.fate = Fate::ShadowedBy(last);
            attribute.writes.clear();
        }
    }
    for slot in &element.attrs {
        if let AttrSlot::Ref(shape) = slot {
            // The server runs a ref only when evaluating it calls something (its setup).
            let applied = !server || shape.calls;
            attributes.push(EffectiveAttr {
                name: "ref".to_owned(),
                span: shape.span,
                fate: if applied {
                    Fate::Final
                } else {
                    Fate::Omitted(Omission::ServerRef)
                },
                writes: applied
                    .then(|| Write {
                        target: "ref".to_owned(),
                        path: WritePath::Ref,
                        value: slot_value(slot),
                    })
                    .into_iter()
                    .collect(),
            });
        }
    }
    let void = solid_html::is_void_element(tag);
    let children = if void {
        Vec::new()
    } else {
        all_children(element)
    };
    let raw = server && matches!(tag, "script" | "style") && !element.flags.foreign_raw_text;
    Effective {
        mode,
        renderer,
        spread: true,
        attributes,
        merged: Vec::new(),
        content: Content {
            writer: ContentWriter::Spread,
            children,
            writers: Vec::new(),
            raw,
        },
    }
}

fn spread_value(value: &SpreadValue) -> WriteValue {
    match value {
        SpreadValue::Bare => WriteValue::Bare,
        SpreadValue::Text(text) => WriteValue::Text(text.clone()),
        SpreadValue::Expression {
            value,
            dynamic,
            literal,
            ..
        } => match literal {
            Some(literal) => WriteValue::Folded(literal.clone()),
            None => WriteValue::Dynamic {
                source: Some(*value),
                reactive: *dynamic,
            },
        },
    }
}

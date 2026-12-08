//! SSR's attribute planning, moved here from `solid_emit_ssr` so that the emitter and the render
//! facts ([`super::Effective`]) run the same code: Babel's shared preprocessing with
//! `willBeSSR` ([`plan`]), what each planned attribute writes into the markup ([`classify`],
//! [`write_form`]), which child property is the content ([`Content`]), and what a spread's
//! runtime leaves out ([`spread_omits`]).

use oxc_span::Span;
use solid_semantic::static_value::format_number;

use crate::{AttrSlot, Confident, Element, ExprRef, InlineValue, ObjectKey, ObjectValue, PlanExpr};

/// An attribute after the SSR planning.
#[derive(Debug)]
pub struct Planned<'p> {
    pub key: String,
    pub value: Value<'p>,
    pub span: Span,
    /// The index in `Element::attrs` of the slot it was planned from.
    pub slot: usize,
}

#[derive(Debug)]
pub enum Value<'p> {
    /// Written without a value.
    Bare,
    /// A string attribute, entities decoded.
    Text(&'p str),
    /// A literal, or an expression folded to one.
    Folded(&'p Confident),
    /// Anything else: written, dropped or turned into a hole at runtime.
    Runtime(&'p AttrSlot),
}

impl solid_html::NamedAttribute for Planned<'_> {
    fn key(&self) -> &str {
        &self.key
    }

    fn set_key(&mut self, key: String) {
        self.key = key;
    }

    fn literal(&self) -> solid_html::Literal {
        let (literal, null) = match &self.value {
            Value::Bare | Value::Text(_) | Value::Folded(_) => (true, false),
            Value::Runtime(AttrSlot::Write { null, .. }) => (*null, *null),
            Value::Runtime(
                AttrSlot::Event { .. }
                | AttrSlot::Ref(_)
                | AttrSlot::Inline { .. }
                | AttrSlot::Children(_),
            ) => (false, false),
        };
        solid_html::Literal { literal, null }
    }
}

/// The SSR attribute planning of one element without a spread.
#[derive(Debug)]
pub struct SsrPlanned<'p> {
    /// What the element writes, in order.
    pub attributes: Vec<Planned<'p>>,
    /// The element is a link-claim anchor.
    pub link_claim: bool,
    /// A textarea's default value, taken out: its content.
    pub content: Option<Planned<'p>>,
    /// The slots the dedupe dropped, each with the slot of the attribute that shadows it.
    pub shadowed: Vec<(usize, usize)>,
}

/// The SSR attribute planning: `$key` becomes `_key` (server markup identity), the stateful
/// properties' special case renames every default to its attribute (a textarea's default is
/// its content, taken out), then the last attribute of a name wins. No style or class
/// splitting. Also whether the element is a link-claim anchor. The slots at the indexes `bound`
/// (a bound select's `value` attributes; the last is the value read) are not planned at all.
pub fn plan<'e>(element: &'e Element, bound: &[usize]) -> SsrPlanned<'e> {
    debug_assert!(bound.is_sorted(), "the bound slots are in source order");
    // A cursor over the bound slots (in source order, as the slots are walked).
    let mut bound = bound.iter().peekable();
    let mut attributes = Vec::with_capacity(element.attrs.len());
    for (index, slot) in element.attrs.iter().enumerate() {
        solid_kernel::work::tick();
        let (key, span, value) = match slot {
            AttrSlot::Inline {
                name, value, span, ..
            } => (
                name.as_str(),
                *span,
                match value {
                    InlineValue::Bare => Value::Bare,
                    InlineValue::Text(text) => Value::Text(text),
                    InlineValue::Folded(folded) => Value::Folded(folded),
                },
            ),
            AttrSlot::Write { name, span, .. } | AttrSlot::Event { name, span, .. } => {
                (name.as_str(), *span, Value::Runtime(slot))
            }
            AttrSlot::Ref(shape) => ("ref", shape.span, Value::Runtime(slot)),
            AttrSlot::Children(children) => (
                "children",
                children.span,
                match &children.folded {
                    Some(InlineValue::Text(text)) => Value::Text(text),
                    Some(InlineValue::Folded(folded)) => Value::Folded(folded),
                    Some(InlineValue::Bare) | None => Value::Runtime(slot),
                },
            ),
        };
        if bound.next_if_eq(&&index).is_some() {
            continue;
        }
        let key = if key == "$key" { "_key" } else { key };
        attributes.push(Planned {
            key: key.to_owned(),
            value,
            span,
            slot: index,
        });
    }
    let content = solid_html::special_case_properties(&element.tag, &mut attributes, true)
        .map(|index| attributes.remove(index));
    let mut shadowed = Vec::new();
    solid_html::dedupe(&mut attributes, |dropped, winner| {
        shadowed.push((dropped.slot, winner.slot));
    });
    let link_claim = element.tag == "a" && is_link_claim_candidate(&attributes);
    SsrPlanned {
        attributes,
        link_claim,
        content,
        shadowed,
    }
}

/// Why the server writes nothing for an attribute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Omission {
    /// A `prop:` attribute: a client property.
    Prop,
    /// An event handler: the value is never evaluated.
    Event,
    /// `$ServerOnly`, a marker.
    ServerOnly,
    /// A child property written without a value.
    BareChildProperty,
    /// A value that folds to `false`.
    False,
    /// A `style` object with no property.
    EmptyStyle,
}

/// What the server writes for one planned attribute ([`classify`]).
#[derive(Debug)]
pub enum Classified<'p> {
    /// Nothing; the value is never evaluated.
    Omitted(Omission),
    /// ` key`.
    Bare,
    /// ` key="markup"` (` key` when empty): `text` as the link claim records it, `markup` as
    /// the template writes it before escaping.
    Static { text: String, markup: String },
    /// A child property: content, not an attribute ([`Content::record`]).
    Content(ChildPropertyValue<'p>),
    /// A ref, evaluated into a temp.
    Ref(ExprRef),
    /// A value written at runtime ([`write_form`]): the slot it comes from.
    Runtime(&'p AttrSlot),
}

/// What the server writes for `attribute` (Babel's SSR `transformAttributes`): a static one into
/// the markup; `prop:` and event handlers are dropped, their values never evaluated; a ref is
/// evaluated into a temp; a child property is content; any other value is written at runtime.
pub fn classify<'p>(attribute: &Planned<'p>) -> Classified<'p> {
    let key = attribute.key.as_str();
    let reserved = key
        .split_once(':')
        .is_some_and(|(prefix, _)| prefix == "prop");
    let child = solid_html::is_child_property(key);
    match &attribute.value {
        Value::Bare if reserved => Classified::Omitted(Omission::Prop),
        Value::Bare if child => Classified::Omitted(Omission::BareChildProperty),
        Value::Bare if key == "$ServerOnly" => Classified::Omitted(Omission::ServerOnly),
        Value::Bare => Classified::Bare,
        // A `prop:` value or a child property takes the runtime branch even when static.
        Value::Text(_) | Value::Folded(_) if reserved => Classified::Omitted(Omission::Prop),
        Value::Text(text) if child => Classified::Content(ChildPropertyValue::Text(text)),
        Value::Folded(folded) if child => Classified::Content(ChildPropertyValue::Folded(folded)),
        Value::Text(_) | Value::Folded(_) if key == "$ServerOnly" => {
            Classified::Omitted(Omission::ServerOnly)
        }
        Value::Text(text) => Classified::Static {
            text: (*text).to_owned(),
            markup: solid_html::normalize_attribute_value(key, text),
        },
        Value::Folded(Confident::Bool(true)) => Classified::Bare,
        Value::Folded(Confident::Bool(false)) => Classified::Omitted(Omission::False),
        Value::Folded(Confident::Str(text)) => Classified::Static {
            text: text.clone(),
            markup: solid_html::normalize_attribute_value(key, text),
        },
        Value::Folded(Confident::Num(number)) => {
            let text = format_number(*number);
            Classified::Static {
                markup: text.clone(),
                text,
            }
        }
        Value::Runtime(AttrSlot::Event { .. }) => Classified::Omitted(Omission::Event),
        Value::Runtime(AttrSlot::Ref(shape)) => {
            let PlanExpr::Source(value) = &shape.value else {
                unreachable!("a ref is written");
            };
            Classified::Ref(*value)
        }
        Value::Runtime(AttrSlot::Write { .. }) if reserved => Classified::Omitted(Omission::Prop),
        Value::Runtime(AttrSlot::Write {
            child: planned,
            nullish,
            object,
            ..
        }) if child => {
            let insert = planned
                .as_deref()
                .expect("a child property is planned as a child");
            Classified::Content(ChildPropertyValue::Hole(
                insert,
                *nullish,
                object.as_deref(),
            ))
        }
        // An object is written as it is (legacy's server transform folded its values in place).
        Value::Runtime(AttrSlot::Children(children)) => {
            let insert = children
                .child
                .as_ref()
                .expect("planned as a child when not folded");
            Classified::Content(ChildPropertyValue::Hole(insert, false, None))
        }
        Value::Runtime(slot @ AttrSlot::Write { .. }) => Classified::Runtime(slot),
        Value::Runtime(AttrSlot::Inline { .. }) => unreachable!("planned as a value"),
    }
}

/// How the server writes an attribute value at runtime (Babel's SSR dynamic branch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteForm {
    /// `ssrClassName`/`ssrStyle` behind `ssrAttribute`: a nullish value omits the attribute.
    Nullable { class: bool },
    /// A style object written whole (a spread or a key with no text in it).
    StyleSpread,
    /// A style object with no property: nothing is written.
    EmptyStyle,
    /// A style object, property by property.
    StyleObject { single: bool },
    /// A class object written whole.
    ClassSpread,
    /// A class object, property by property.
    ClassObject,
    /// A template literal whose parts all have text, quoted in place.
    Quoted,
    /// `ssrAttribute(name, value)`: escaped, omitted when nullish or `false`.
    Escaped,
}

/// How the server writes `key`'s runtime value, an object literal or not, a template literal
/// or not.
pub fn write_form(key: &str, object: Option<&ObjectValue>, template: bool) -> WriteForm {
    // A spread, or a key with no text (a BigInt, a string with a lone surrogate), leaves no
    // property list to write: the object is written whole, for the runtime to read.
    let whole = object.is_some_and(|object| {
        object
            .properties
            .iter()
            .any(|property| matches!(property.key, ObjectKey::Spread | ObjectKey::Unnamed { .. }))
    });
    match (key, object) {
        ("class" | "style", None) => WriteForm::Nullable {
            class: key == "class",
        },
        ("style", Some(_)) if whole => WriteForm::StyleSpread,
        ("style", Some(object)) if object.properties.is_empty() => WriteForm::EmptyStyle,
        ("style", Some(object)) => WriteForm::StyleObject {
            single: object.properties.len() == 1,
        },
        ("class", Some(_)) if whole => WriteForm::ClassSpread,
        ("class", Some(_)) => WriteForm::ClassObject,
        _ if template => WriteForm::Quoted,
        _ => WriteForm::Escaped,
    }
}

/// What an element's child properties (`innerHTML`, `textContent`, `innerText`, `children`)
/// make of its content (Babel's SSR `transformAttributes`): the last one with a value is the
/// content when the element has no JSX children, and any `innerHTML` leaves the children
/// unescaped.
#[derive(Debug, Default)]
pub struct Content<'p> {
    pub last: Option<ChildProperty<'p>>,
    pub raw: bool,
}

/// A child property with a value.
#[derive(Debug)]
pub struct ChildProperty<'p> {
    pub key: ChildKey,
    pub value: ChildPropertyValue<'p>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildKey {
    InnerHtml,
    TextContent,
    InnerText,
    Children,
}

impl ChildKey {
    /// The child property `key` names, else `children`.
    pub fn of(key: &str) -> Self {
        match key {
            "innerHTML" => ChildKey::InnerHtml,
            "textContent" => ChildKey::TextContent,
            "innerText" => ChildKey::InnerText,
            _ => ChildKey::Children,
        }
    }
}

#[derive(Debug)]
pub enum ChildPropertyValue<'p> {
    Text(&'p str),
    Folded(&'p Confident),
    /// Written at runtime: the value planned as a child, whether it evaluates to `null` or
    /// `undefined` at compile time, and the value as an object literal (folded when written).
    Hole(&'p crate::Insert, bool, Option<&'p crate::ObjectValue>),
}

impl<'p> Content<'p> {
    /// Records the child property `key` of a `tag` element; returns whether it counts (a void
    /// element has no content: its `children` is dropped).
    pub fn record(&mut self, tag: &str, key: &str, value: ChildPropertyValue<'p>) -> bool {
        let key = ChildKey::of(key);
        if key == ChildKey::Children && solid_html::is_void_element(tag) {
            return false;
        }
        self.raw |= key == ChildKey::InnerHtml;
        self.last = Some(ChildProperty { key, value });
        true
    }

    /// Whether the last child property is the content: the element has no JSX children (a
    /// `children` attribute the DOM renders counts as none).
    pub fn replaces_children(element: &Element) -> bool {
        !(element.flags.has_jsx_children && element.children_source == crate::ChildrenSource::Jsx)
    }
}

/// The slots of a `<select>`'s `value` attributes, which the server reads into the select's
/// state rather than writes (the last is the value read).
pub fn bound_slots(element: &Element) -> &[usize] {
    match element.selection.as_deref() {
        Some(crate::Selection::Select { slots, .. }) if element.tag == "select" => slots,
        _ => &[],
    }
}

/// Whether a spread's server runtime leaves the prop `name` out: `children` beside JSX
/// children, `ref`, a `prop:` attribute, an event handler.
pub fn spread_omits(name: &str, has_jsx_children: bool) -> bool {
    (name == "children" && has_jsx_children)
        || name == "ref"
        || name.starts_with("prop:")
        || solid_semantic::jsx::is_event_name(name)
}

/// The default forms of stateful properties a spread element writes as attributes (by name as
/// written), read once per element for [`SpreadFormDefaults::key`].
#[derive(Clone, Copy, Default)]
pub struct SpreadFormDefaults(u8);

const FORM_PAIRS: [(&str, &str); 4] = [
    ("value", "defaultValue"),
    ("checked", "defaultChecked"),
    ("selected", "defaultSelected"),
    ("muted", "defaultMuted"),
];

impl SpreadFormDefaults {
    pub fn of(entries: &[crate::SpreadEntry]) -> Self {
        let mut present = 0;
        for entry in entries {
            solid_kernel::work::tick();
            if let crate::SpreadEntry::Prop { name, .. } = entry
                && let Some(i) = FORM_PAIRS.iter().position(|(_, default)| name == default)
            {
                present |= 1 << i;
            }
        }
        Self(present)
    }

    /// The key a server spread writes the attribute `name` under (upstream c70acfd,
    /// solidjs/solid#5347), as the template path's special case does: on a tag where the
    /// default form is a DOM property (`defaultValue`/`defaultChecked` on `<input>`,
    /// `defaultValue` on `<textarea>`, `defaultSelected` on `<option>`, `defaultMuted` on
    /// `<video>`/`<audio>`), the default supplies the initial HTML under the attribute's name
    /// (`defaultChecked` -> `checked`), and the live property written beside an attribute of the
    /// default's name (before or after any source) is client-only: `None`, the server never
    /// evaluates it. Any other name is kept. A source's keys are the runtime's (`ssrElement`).
    pub fn key<'n>(self, tag: &str, name: &'n str) -> Option<&'n str> {
        let Some(i) = FORM_PAIRS
            .iter()
            .position(|(key, default)| name == *key || name == *default)
        else {
            return Some(name);
        };
        let (key, default) = FORM_PAIRS[i];
        if solid_html::dom_with_state(tag, default) != Some(solid_html::State::Locked) {
            Some(name)
        } else if name == default {
            Some(key)
        } else if self.0 & (1 << i) != 0 {
            None
        } else {
            Some(name)
        }
    }
}

/// Which of a server spread's entries are baked into the markup after it (Babel's SSR
/// `createElement` tail): the props after the last source that the server writes as markup
/// rather than passing them to `ssrElement`, whose keys it then skips in the sources. A lone
/// source has none.
pub fn spread_tail(element: &Element, spread: &crate::Spread) -> Vec<bool> {
    let mut tail = vec![false; spread.entries.len()];
    if let [crate::SpreadEntry::Source { .. }] = spread.entries.as_slice() {
        return tail;
    }
    let tag = element.tag.as_str();
    let last = spread
        .entries
        .iter()
        .rposition(|entry| matches!(entry, crate::SpreadEntry::Source { .. }))
        .unwrap_or(0);
    let defaults = SpreadFormDefaults::of(&spread.entries);
    for (index, entry) in spread.entries.iter().enumerate().skip(last + 1) {
        solid_kernel::work::tick();
        let (key, value) = match entry {
            crate::SpreadEntry::Source { .. } => continue,
            crate::SpreadEntry::Prop { name, value, .. } => {
                if spread_omits(name, element.flags.has_jsx_children) {
                    continue;
                }
                let Some(key) = defaults.key(tag, name) else {
                    continue;
                };
                (key, value)
            }
            crate::SpreadEntry::Key { value, .. } => ("_key", value),
        };
        // An anchor's link attributes stay sources: `ssrElement` collects them for the
        // render's link handler.
        tail[index] = !(tag == "a" && is_link_attribute(key)) && in_spread_tail(tag, key, value);
    }
    tail
}

/// Whether an attribute after a server spread's last source is markup (Babel's
/// `tailAttribute`): not content (a child property, a textarea's value), not `$ServerOnly`,
/// not a JSX value, which stay sources.
pub fn in_spread_tail(tag: &str, key: &str, value: &crate::SpreadValue) -> bool {
    !(solid_html::is_child_property(key)
        || key == "$ServerOnly"
        || (tag == "textarea" && matches!(key, "value" | "defaultValue"))
        || matches!(value, crate::SpreadValue::Expression { jsx: true, .. }))
}

/// Whether the attribute is one a link claim reads.
pub fn is_link_attribute(key: &str) -> bool {
    matches!(
        key,
        "href" | "target" | "rel" | "download" | "link" | "aria-current"
    )
}

/// What a link attribute's value is at compile time.
enum LinkStatic<'v> {
    Bare,
    Text(std::borrow::Cow<'v, str>),
    Omitted,
}

fn link_static<'v>(value: &Value<'v>) -> Option<LinkStatic<'v>> {
    match value {
        Value::Bare | Value::Folded(Confident::Bool(true)) => Some(LinkStatic::Bare),
        Value::Folded(Confident::Bool(false)) => Some(LinkStatic::Omitted),
        Value::Text(text) => Some(LinkStatic::Text((*text).into())),
        Value::Folded(Confident::Str(text)) => Some(LinkStatic::Text(text.as_str().into())),
        Value::Folded(Confident::Num(number)) => {
            Some(LinkStatic::Text(format_number(*number).into()))
        }
        Value::Runtime(_) => None,
    }
}

/// Whether an anchor gets the `ssrLinkClaim` hole (Babel's `isLinkClaimCandidate`): it has an
/// `href`, and nothing the compiler can see rules it out as the current page (a static
/// non-empty `target`, a `download`, a `rel` naming `external`, an author's `aria-current`, an
/// empty `href` or one with a scheme other than HTTP's).
fn is_link_claim_candidate(attributes: &[Planned<'_>]) -> bool {
    let mut href = false;
    for attribute in attributes {
        solid_kernel::work::tick();
        let key = attribute.key.as_str();
        if !is_link_attribute(key) {
            continue;
        }
        let value = link_static(&attribute.value);
        if key == "href" {
            match value {
                Some(LinkStatic::Omitted) => continue,
                None => href = true,
                Some(LinkStatic::Bare) => return false,
                Some(LinkStatic::Text(text)) => {
                    href = true;
                    if text.is_empty() {
                        return false;
                    }
                    if let Some(scheme) = href_scheme(&text)
                        && !scheme.eq_ignore_ascii_case("http")
                        && !scheme.eq_ignore_ascii_case("https")
                    {
                        return false;
                    }
                }
            }
            continue;
        }
        match (key, value) {
            (_, None | Some(LinkStatic::Omitted)) | ("link", _) => {}
            ("target", Some(LinkStatic::Text(text))) if !text.is_empty() => return false,
            ("rel", Some(LinkStatic::Text(text)))
                if text.split_whitespace().any(|token| token == "external") =>
            {
                return false;
            }
            ("download" | "aria-current", Some(_)) => return false,
            _ => {}
        }
    }
    href
}

/// The URL scheme at the start of an href (`^[a-zA-Z][a-zA-Z0-9+.-]*:`), without the colon.
fn href_scheme(href: &str) -> Option<&str> {
    let bytes = href.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
        return None;
    }
    let end = bytes
        .iter()
        .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-')))?;
    (bytes[end] == b':').then(|| &href[..end])
}

/// The source subtree an attribute slot's value is, if it has one.
pub fn slot_source(slot: &AttrSlot, found: &mut impl FnMut(oxc_syntax::node::NodeId)) {
    let value = match slot {
        AttrSlot::Inline { expression, .. } => {
            if let Some((value, _)) = expression {
                found(value.0);
            }
            return;
        }
        AttrSlot::Write { value, .. } => value,
        AttrSlot::Event { handler, .. } => &handler.value,
        AttrSlot::Ref(reference) => &reference.value,
        AttrSlot::Children(children) => match &children.child {
            Some(child) => &child.value,
            None => return,
        },
    };
    if let PlanExpr::Source(value) = value {
        found(value.0);
    }
}

//! The DOM's attribute planning, moved here from `solid_emit_dom` so that the emitter and the
//! render facts ([`super::Effective`]) run the same code: which attributes an element writes
//! after `$key`/`xmlns` are dropped, the stateful-property special case, the dedupe and Babel's
//! style and class passes; which of them the template carries and which are written at runtime
//! ([`disposition`]); and how each runtime write compiles ([`write_shape`]).

use oxc_span::{SPAN, Span};
use solid_html::{State, dom_with_state, is_child_property};

use crate::{
    AttrSlot, Confident, ConfidentValue, Element, ExprRef, InlineValue, ObjectKey, ObjectProperty,
    ObjectValue, PlanExpr, Unsupported,
};

/// What the DOM attribute planning reads of the output options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DomAttrOptions {
    pub hydratable: bool,
    pub dev: bool,
    pub inline_styles: bool,
}

/// An attribute value as the DOM attribute planning moves it around.
#[derive(Debug)]
pub enum PlanValue<'p> {
    None,
    Literal(String),
    /// A folded value, the expression it came from, and whether that was a literal.
    Folded(&'p Confident, ExprRef, bool),
    Slot(&'p AttrSlot),
    /// An object literal (from the write `slot`), with the properties `keep` (all when `None`);
    /// `container` is the attribute's expression (an object, or a class array ending in it).
    Object {
        slot: &'p AttrSlot,
        object: &'p ObjectValue,
        container: ExprRef,
        keep: Option<Vec<u32>>,
    },
    /// A property's value split out of an object.
    Part {
        property: &'p ObjectProperty,
        container: ExprRef,
    },
    /// `(() => { return value; })()`: a style under `inlineStyles: false`.
    NoInline(Box<PlanValue<'p>>),
}

impl PlanValue<'_> {
    /// The source subtrees the value writes when it is written: none for a literal or a folded
    /// value, which replaces its expression.
    pub fn sources(&self, found: &mut impl FnMut(oxc_syntax::node::NodeId)) {
        match self {
            PlanValue::None | PlanValue::Literal(_) | PlanValue::Folded(..) => {}
            PlanValue::Slot(slot) => slot_source(slot, found),
            PlanValue::Object {
                object,
                container,
                keep,
                ..
            } => match keep {
                None => found(container.0),
                Some(keep) => {
                    for &index in keep {
                        solid_kernel::work::tick();
                        found(object.properties[index as usize].value.0);
                    }
                }
            },
            PlanValue::Part { property, .. } => found(property.value.0),
            PlanValue::NoInline(inner) => inner.sources(found),
        }
    }
}

/// The last `children` attribute, which the client renders when the plan promoted it.
pub fn promoted_children(element: &crate::Element) -> Option<usize> {
    if element.children_source != crate::ChildrenSource::ChildrenAttribute {
        return None;
    }
    element
        .attrs
        .iter()
        .rposition(|slot| matches!(slot, AttrSlot::Children(_)))
}

/// The source subtree an attribute slot's value is, if it has one. A `children` attribute's is
/// its expression: the DOM renders the [promoted](promoted_children) one from the element's
/// children (planned there), and none other (#353).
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

/// What a planned attribute was synthesized as (Babel's `_styleProperty` / `_classProperty`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Synthesized {
    No,
    StyleProperty,
    ClassProperty,
}

#[derive(Debug)]
pub struct PlannedAttribute<'p> {
    pub key: String,
    pub value: PlanValue<'p>,
    pub span: Span,
    /// Where the attribute it came from starts, for `sourceNames.locations`.
    pub offset: u32,
    pub synthesized: Synthesized,
    /// A static-marker comment precedes the value.
    pub marked: bool,
    /// The index in `Element::attrs` of the slot it was planned from; `None` for the `style`
    /// the static styles merge into.
    pub slot: Option<usize>,
}

/// The DOM attribute planning of one element without a spread.
#[derive(Debug)]
pub struct Planned<'p> {
    /// What the element writes, in the order the DOM writes it.
    pub attributes: Vec<PlannedAttribute<'p>>,
    /// A textarea's literal default value, moved into its content: the markup that replaces
    /// its children.
    pub content: Option<PlannedAttribute<'p>>,
    /// The slots the dedupe dropped, each with the slot of the attribute that shadows it.
    pub shadowed: Vec<(usize, Option<usize>)>,
    /// The slots merged into another attribute: a static `style` into the merged `style`
    /// (`None`), a static `class` into the first `class` (its slot).
    pub merged: Vec<(usize, Option<usize>)>,
}

/// What one planned attribute contributes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Disposition {
    Skip,
    /// On the template: bare (`None`) or `key=value`.
    Inline(Option<String>),
    Runtime,
}

/// How one attribute write compiles (Babel's `setAttr`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteShape {
    /// `_$style(el, v[, prev])`.
    Style,
    /// `_$className(el, v[, prev])`.
    ClassName,
    /// `text.data = v` (a dynamic `textContent`).
    Data,
    /// `_$setProperty(el, name, v)`.
    SetProperty(String),
    /// `el.name = v`, with `?? ""` for an input or textarea value.
    Member { name: String, coalesce: bool },
    /// `_$setStatefulProperty(el, name, v)` (dev), with `?? ""` for an input value.
    Stateful { name: String, coalesce: bool },
    /// `_$setAttributeNS(el, namespace, name, v)`.
    SetAttributeNs {
        namespace: &'static str,
        name: String,
    },
    /// `_$setAttribute(el, name, v)`.
    SetAttribute(String),
    /// `_$setStyleProperty(el, name, v)`; `unwrap` writes the right side of `x = v`.
    StyleProperty { name: String, unwrap: bool },
    /// `el.classList.toggle(name, v)`, the value `!!`-coerced when `coerce`.
    ClassToggle { name: String, coerce: bool },
}

impl solid_html::NamedAttribute for PlannedAttribute<'_> {
    fn key(&self) -> &str {
        &self.key
    }

    fn set_key(&mut self, key: String) {
        self.key = key;
    }

    fn literal(&self) -> solid_html::Literal {
        let (literal, null) = match &self.value {
            PlanValue::None | PlanValue::Literal(_) | PlanValue::Folded(..) => (true, false),
            PlanValue::Slot(AttrSlot::Write { null, .. }) => (*null, *null),
            PlanValue::Slot(_)
            | PlanValue::Object { .. }
            | PlanValue::Part { .. }
            | PlanValue::NoInline(_) => (false, false),
        };
        solid_html::Literal { literal, null }
    }
}

/// The DOM attribute planning: `$key` and (on namespace roots) `xmlns` dropped, the special
/// case for stateful properties, dedupe, then Babel's style and class passes: wrapping styles
/// when `inlineStyles` is off, merging static styles, splitting style objects, class arrays and
/// class objects, and combining the classes left. A textarea's literal default value is moved
/// out into [`Planned::content`].
pub fn plan_attributes<'p>(
    element: &'p Element,
    skip_xmlns: bool,
    options: DomAttrOptions,
) -> Result<Planned<'p>, Unsupported> {
    let mut plans = Vec::with_capacity(element.attrs.len());
    for (index, slot) in element.attrs.iter().enumerate() {
        solid_kernel::work::tick();
        let (name, span, value, marked) = match slot {
            AttrSlot::Inline {
                name,
                value,
                span,
                expression,
                ..
            } => (
                name,
                *span,
                match (value, expression) {
                    (InlineValue::Bare, _) => PlanValue::None,
                    (InlineValue::Text(text), _) => PlanValue::Literal(text.clone()),
                    (InlineValue::Folded(folded), Some((source, literal))) => {
                        PlanValue::Folded(folded, *source, *literal)
                    }
                    (InlineValue::Folded(_), None) => {
                        unreachable!("a folded value comes from an expression")
                    }
                },
                false,
            ),
            AttrSlot::Write {
                name,
                span,
                value,
                object,
                marked,
                ..
            } => {
                let value = match (object, value) {
                    (Some(object), PlanExpr::Source(container)) => PlanValue::Object {
                        slot,
                        object,
                        container: *container,
                        keep: None,
                    },
                    _ => PlanValue::Slot(slot),
                };
                (name, *span, value, *marked)
            }
            AttrSlot::Event { name, span, .. } => (name, *span, PlanValue::Slot(slot), false),
            // Content, which the DOM renders from the element's children.
            AttrSlot::Children(_) => continue,
            AttrSlot::Ref(shape) => {
                plans.push(PlannedAttribute {
                    key: "ref".to_owned(),
                    value: PlanValue::Slot(slot),
                    span: shape.span,
                    offset: shape.span.start,
                    synthesized: Synthesized::No,
                    marked: false,
                    slot: Some(index),
                });
                continue;
            }
        };
        // `$key` is server markup identity; client-owned DOM drops it.
        if name == "$key" || (skip_xmlns && name == "xmlns") {
            continue;
        }
        plans.push(PlannedAttribute {
            key: name.clone(),
            value,
            span,
            offset: span.start,
            synthesized: Synthesized::No,
            marked,
            slot: Some(index),
        });
    }
    let content = match solid_html::special_case_properties(&element.tag, &mut plans, false) {
        Some(index) => {
            let content = plans.remove(index);
            match content.value {
                PlanValue::Literal(_) | PlanValue::Folded(..) | PlanValue::None => {}
                PlanValue::Slot(_)
                | PlanValue::Object { .. }
                | PlanValue::Part { .. }
                | PlanValue::NoInline(_) => {
                    return Err(Unsupported::internal(
                        element.span,
                        "textarea value not folded",
                    ));
                }
            }
            Some(content)
        }
        None => None,
    };
    let mut shadowed = Vec::new();
    solid_html::dedupe(&mut plans, |dropped, winner| {
        if let Some(slot) = dropped.slot {
            shadowed.push((slot, winner.slot));
        }
    });
    let mut merged = Vec::new();
    let styled = plans.iter().any(|plan| plan.key == "style");
    if styled && !options.inline_styles {
        wrap_styles_for_no_inline(&mut plans);
    }
    if styled {
        merge_static_styles(&mut plans, &mut merged);
        split_style_object(&mut plans);
    }
    if plans.iter().any(|plan| plan.key == "class") {
        split_class_array(&mut plans);
        split_class_list(&mut plans);
        combine_class_attributes(&mut plans, element.span, &mut merged)?;
    }
    Ok(Planned {
        attributes: plans,
        content,
        shadowed,
        merged,
    })
}

/// Whether the template carries a planned attribute, it is written at runtime, or neither.
pub fn disposition(plan: &PlannedAttribute<'_>, tag: &str, options: DomAttrOptions) -> Disposition {
    // A hydrating client never renders a server-only element's markup.
    if options.hydratable && plan.key == "$ServerOnly" {
        return Disposition::Skip;
    }
    let reserved = plan.synthesized != Synthesized::No || plan.key.starts_with("prop:");
    let runtime =
        reserved || is_child_property(&plan.key) || (tag == "select" && plan.key == "value");
    match &plan.value {
        PlanValue::None if reserved => Disposition::Runtime,
        PlanValue::None => Disposition::Inline(None),
        PlanValue::Literal(text) if !runtime => Disposition::Inline(Some(text.clone())),
        PlanValue::Folded(Confident::Bool(true), ..) if !reserved => Disposition::Inline(None),
        PlanValue::Folded(Confident::Bool(false), ..) if !reserved => Disposition::Skip,
        PlanValue::Folded(Confident::Str(text), ..) if !runtime => {
            Disposition::Inline(Some(text.clone()))
        }
        PlanValue::Folded(Confident::Num(value), ..) if !runtime => {
            Disposition::Inline(Some(solid_semantic::static_value::format_number(*value)))
        }
        PlanValue::Literal(_)
        | PlanValue::Folded(..)
        | PlanValue::Slot(_)
        | PlanValue::Object { .. }
        | PlanValue::Part { .. }
        | PlanValue::NoInline(_) => Disposition::Runtime,
    }
}

/// Babel's `setAttr`: how one write compiles.
#[allow(clippy::too_many_arguments)]
pub fn write_shape(
    key: &str,
    tag: &str,
    dynamic: bool,
    literal: bool,
    checkable: bool,
    synthesized: Synthesized,
    assigns_identifier: bool,
    options: DomAttrOptions,
) -> WriteShape {
    let (name, prop) = match key.split_once(':') {
        Some(("prop", rest)) if !rest.is_empty() => (rest, true),
        Some(("style", rest)) if !rest.is_empty() && synthesized == Synthesized::StyleProperty => {
            (rest, false)
        }
        Some(("class", rest)) if !rest.is_empty() && synthesized == Synthesized::ClassProperty => {
            (rest, false)
        }
        _ => (key, false),
    };
    match synthesized {
        Synthesized::StyleProperty => {
            return WriteShape::StyleProperty {
                name: name.to_owned(),
                unwrap: assigns_identifier,
            };
        }
        Synthesized::ClassProperty => {
            return WriteShape::ClassToggle {
                name: name.to_owned(),
                coerce: !dynamic,
            };
        }
        Synthesized::No => {}
    }
    if name == "style" {
        return WriteShape::Style;
    }
    if name == "class" {
        return WriteShape::ClassName;
    }
    let hydratable = options.hydratable;
    if dynamic && name == "textContent" {
        return if hydratable {
            WriteShape::SetProperty("data".to_owned())
        } else {
            WriteShape::Data
        };
    }
    let state = dom_with_state(tag, name);
    if is_child_property(name) || prop || state.is_some() {
        // `<select value>` waits for its options, and a checkable input's nullish value
        // removes the attribute: both go through the runtime. So does every locked or child
        // property when hydrating, so that hydration can adopt what the user typed before.
        if (hydratable && (state.is_some() || !prop))
            || (name == "value" && tag == "select")
            || (checkable && (name == "value" || name == "defaultValue") && !literal)
        {
            return WriteShape::SetProperty(name.to_owned());
        }
        let coalesce = (name == "value" || name == "defaultValue")
            && (tag == "input" || tag == "textarea")
            && !literal;
        if options.dev && state == Some(State::Stateful) {
            return WriteShape::Stateful {
                name: name.to_owned(),
                coalesce,
            };
        }
        return WriteShape::Member {
            name: name.to_owned(),
            coalesce,
        };
    }
    if let Some(namespace) = name
        .split_once(':')
        .and_then(|(prefix, _)| namespace(prefix))
    {
        return WriteShape::SetAttributeNs {
            namespace,
            name: name.to_owned(),
        };
    }
    WriteShape::SetAttribute(name.to_owned())
}

/// The namespace URI of an attribute prefix the DOM writes with `setAttributeNS`.
pub fn namespace(prefix: &str) -> Option<&'static str> {
    match prefix {
        "svg" => Some("http://www.w3.org/2000/svg"),
        "mathml" => Some("http://www.w3.org/1998/Math/MathML"),
        "xlink" => Some("http://www.w3.org/1999/xlink"),
        "xml" => Some("http://www.w3.org/XML/1998/namespace"),
        _ => None,
    }
}

/// Whether the DOM delegates `event` (lowercase, without `on`): delegation is on, and the
/// event is a built-in delegated one or one of `delegated_events`.
pub fn delegates(event: &str, delegate_events: bool, delegated_events: &[String]) -> bool {
    delegate_events
        && (is_delegated_event(event) || delegated_events.iter().any(|name| name == event))
}

pub fn is_delegated_event(name: &str) -> bool {
    matches!(
        name,
        "beforeinput"
            | "click"
            | "dblclick"
            | "contextmenu"
            | "focusin"
            | "focusout"
            | "input"
            | "keydown"
            | "keyup"
            | "mousedown"
            | "mousemove"
            | "mouseout"
            | "mouseover"
            | "mouseup"
            | "pointerdown"
            | "pointermove"
            | "pointerout"
            | "pointerover"
            | "pointerup"
            | "touchend"
            | "touchmove"
            | "touchstart"
    )
}

/// The key a spread's runtime receives for the prop `name`: a stateful property's `prop:` form
/// as the property itself.
pub fn spread_key<'n>(tag: &str, name: &'n str) -> &'n str {
    match name.strip_prefix("prop:") {
        Some(local) if dom_with_state(tag, local).is_some() => local,
        _ => name,
    }
}

/// `inlineStyles: false`: every `style` value is wrapped in an arrow called in place, so the
/// passes below leave it whole; the wrap drops a static marker.
fn wrap_styles_for_no_inline(plans: &mut [PlannedAttribute<'_>]) {
    for plan in plans.iter_mut().filter(|plan| plan.key == "style") {
        solid_kernel::work::tick();
        if matches!(plan.value, PlanValue::None) {
            continue;
        }
        let value = std::mem::replace(&mut plan.value, PlanValue::None);
        plan.value = PlanValue::NoInline(Box::new(value));
        plan.marked = false;
    }
}

/// The properties of an object value still in it, as indices.
pub fn kept<'k>(
    object: &ObjectValue,
    keep: &'k Option<Vec<u32>>,
) -> impl Iterator<Item = u32> + 'k {
    let all = 0..object.properties.len() as u32;
    let (some, none) = match keep {
        Some(keep) => (Some(keep.iter().copied()), None),
        None => (None, Some(all)),
    };
    some.into_iter().flatten().chain(none.into_iter().flatten())
}

/// String styles and the static properties of style objects merge into one `style`, appended
/// last; what is left of an object stays in place.
fn merge_static_styles(
    plans: &mut Vec<PlannedAttribute<'_>>,
    merged: &mut Vec<(usize, Option<usize>)>,
) {
    let mut inlined = String::new();
    plans.retain_mut(|plan| {
        if plan.key != "style" {
            return true;
        }
        match &mut plan.value {
            PlanValue::Literal(text) => {
                inlined.push_str(text.trim_end_matches(';'));
                inlined.push(';');
                if let Some(slot) = plan.slot {
                    merged.push((slot, None));
                }
                false
            }
            PlanValue::Object { object, keep, .. } => {
                let mut retained = Vec::new();
                for index in kept(object, keep) {
                    solid_kernel::work::tick();
                    let property = &object.properties[index as usize];
                    let ObjectKey::Static { name, .. } = &property.key else {
                        retained.push(index);
                        continue;
                    };
                    if property.nullish {
                        continue;
                    }
                    match &property.evaluated {
                        Some(ConfidentValue::Str(text)) => {
                            inlined.push_str(&format!("{name}:{text};"));
                        }
                        Some(ConfidentValue::Num(value)) => inlined.push_str(&format!(
                            "{name}:{};",
                            solid_semantic::static_value::format_number(*value)
                        )),
                        _ => retained.push(index),
                    }
                }
                if retained.is_empty() {
                    if let Some(slot) = plan.slot {
                        merged.push((slot, None));
                    }
                    return false;
                }
                *keep = Some(retained);
                true
            }
            PlanValue::None
            | PlanValue::Folded(..)
            | PlanValue::Slot(_)
            | PlanValue::Part { .. }
            | PlanValue::NoInline(_) => true,
        }
    });
    if !inlined.is_empty() {
        plans.push(PlannedAttribute {
            key: "style".to_owned(),
            value: PlanValue::Literal(inlined.trim_end_matches(';').to_owned()),
            span: SPAN,
            offset: 0,
            synthesized: Synthesized::No,
            marked: false,
            slot: None,
        });
    }
}

/// The first spread-free style object splits into `style:name` properties
/// (`setStyleProperty`); properties without a static key stay in the object.
fn split_style_object(plans: &mut Vec<PlannedAttribute<'_>>) {
    let Some(index) = plans.iter().position(|plan| {
        plan.key == "style"
            && matches!(&plan.value, PlanValue::Object { object, keep, .. }
                if kept(object, keep).all(|i| object.properties[i as usize].key != ObjectKey::Spread))
    }) else {
        return;
    };
    let plan = &plans[index];
    let PlanValue::Object {
        object,
        keep,
        container,
        ..
    } = &plan.value
    else {
        unreachable!("found as an object");
    };
    let (object, container) = (*object, *container);
    let mut split = Vec::new();
    let mut retained = Vec::new();
    for property_index in kept(object, keep) {
        solid_kernel::work::tick();
        let property = &object.properties[property_index as usize];
        let ObjectKey::Static { name, .. } = &property.key else {
            retained.push(property_index);
            continue;
        };
        split.push(PlannedAttribute {
            key: format!("style:{name}"),
            value: PlanValue::Part {
                property,
                container,
            },
            span: property.span,
            offset: plan.offset,
            synthesized: Synthesized::StyleProperty,
            marked: plan.marked || property.marked,
            slot: plan.slot,
        });
    }
    if retained.is_empty() {
        plans.splice(index..=index, split);
    } else {
        if let PlanValue::Object { keep, .. } = &mut plans[index].value {
            *keep = Some(retained);
        }
        plans.splice(index + 1..index + 1, split);
    }
}

/// `class={["a", { b: c }]}` becomes `class="a"` and `class={{ b: c }}`, unless a key could
/// clash with the strings.
fn split_class_array(plans: &mut Vec<PlannedAttribute<'_>>) {
    // After dedupe there is one `class` at most.
    let Some(index) = plans.iter().position(|plan| {
        plan.key == "class"
            && matches!(
                plan.value,
                PlanValue::Slot(AttrSlot::Write {
                    class_array: Some(_),
                    ..
                })
            )
    }) else {
        return;
    };
    let PlanValue::Slot(
        slot @ AttrSlot::Write {
            class_array: Some(array),
            value: PlanExpr::Source(container),
            ..
        },
    ) = &plans[index].value
    else {
        return;
    };
    let (slot, array, container) = (*slot, &**array, *container);
    let classes: rustc_hash::FxHashSet<&str> = array
        .strings
        .iter()
        .flat_map(|class| class.split_whitespace())
        .collect();
    let conflicting = array
        .object
        .properties
        .iter()
        .any(|property| match &property.key {
            ObjectKey::Static { name, .. } => {
                name.contains(' ') || name.contains(':') || classes.contains(&name.as_str())
            }
            ObjectKey::Unnamed { .. } | ObjectKey::Computed { .. } | ObjectKey::Spread => true,
        });
    if conflicting {
        return;
    }
    let plan = &mut plans[index];
    plan.value = PlanValue::Literal(array.strings.join(" "));
    let object = PlannedAttribute {
        key: "class".to_owned(),
        value: PlanValue::Object {
            slot,
            object: &array.object,
            container,
            keep: None,
        },
        span: plan.span,
        offset: plan.offset,
        synthesized: Synthesized::No,
        marked: plan.marked,
        slot: plan.slot,
    };
    plans.insert(index + 1, object);
}

/// The first class object whose keys are all static (string keys without spaces or colons)
/// splits per property: a confident truthy value becomes a static class, a falsy one goes, the
/// rest become `class:name` toggles. A key with no text (a BigInt) leaves the object whole.
fn split_class_list(plans: &mut Vec<PlannedAttribute<'_>>) {
    let Some(index) = plans.iter().position(|plan| {
        plan.key == "class"
            && matches!(&plan.value, PlanValue::Object { object, keep, .. }
                if kept(object, keep).all(|i| match &object.properties[i as usize].key {
                    ObjectKey::Spread | ObjectKey::Computed { .. } => false,
                    ObjectKey::Static { name, quoted: true } => !name.contains(' ') && !name.contains(':'),
                    ObjectKey::Unnamed { .. } => false,
                    ObjectKey::Static { quoted: false, .. } => true,
                }))
    }) else {
        return;
    };
    let plan = &plans[index];
    let PlanValue::Object {
        object,
        keep,
        container,
        ..
    } = &plan.value
    else {
        unreachable!("found as an object");
    };
    let (object, container) = (*object, *container);
    let mut split = Vec::new();
    for property_index in kept(object, keep) {
        solid_kernel::work::tick();
        let property = &object.properties[property_index as usize];
        let ObjectKey::Static { name, .. } = &property.key else {
            continue;
        };
        let marked = plan.marked || property.marked;
        match &property.evaluated {
            Some(value) => {
                if value.truthy() {
                    split.push(PlannedAttribute {
                        key: "class".to_owned(),
                        value: PlanValue::Literal(name.clone()),
                        span: property.span,
                        offset: plan.offset,
                        synthesized: Synthesized::No,
                        marked,
                        slot: plan.slot,
                    });
                }
            }
            None => split.push(PlannedAttribute {
                key: format!("class:{name}"),
                value: PlanValue::Part {
                    property,
                    container,
                },
                span: property.span,
                offset: plan.offset,
                synthesized: Synthesized::ClassProperty,
                marked,
                slot: plan.slot,
            }),
        }
    }
    plans.splice(index..=index, split);
}

/// Several `class` attributes join into the first. Only static ones can be left by now.
fn combine_class_attributes(
    plans: &mut Vec<PlannedAttribute<'_>>,
    span: Span,
    merged: &mut Vec<(usize, Option<usize>)>,
) -> Result<(), Unsupported> {
    let classes: Vec<usize> = plans
        .iter()
        .enumerate()
        .filter(|(_, plan)| plan.key == "class")
        .map(|(index, _)| index)
        .collect();
    if classes.len() < 2 {
        return Ok(());
    }
    let mut joined = String::new();
    for (position, &index) in classes.iter().enumerate() {
        solid_kernel::work::tick();
        match &plans[index].value {
            PlanValue::Literal(text) => joined.push_str(text),
            PlanValue::None => {}
            PlanValue::Folded(..)
            | PlanValue::Slot(_)
            | PlanValue::Object { .. }
            | PlanValue::Part { .. }
            | PlanValue::NoInline(_) => {
                return Err(Unsupported::internal(span, "dynamic class combination"));
            }
        }
        if position + 1 < classes.len() {
            joined.push(' ');
        }
    }
    plans[classes[0]].value = PlanValue::Literal(joined);
    let first = plans[classes[0]].slot;
    // Last first, as the merges were always recorded; then one compaction pass (removing each
    // in turn moves the tail every time).
    for &index in classes[1..].iter().rev() {
        solid_kernel::work::tick();
        if let Some(slot) = plans[index].slot
            && Some(slot) != first
        {
            merged.push((slot, first));
        }
    }
    let mut removed = classes[1..].iter().peekable();
    let mut at = 0;
    plans.retain(|_| {
        let keep = removed.next_if_eq(&&at).is_none();
        at += 1;
        keep
    });
    Ok(())
}

/// Whether a runtime write of `plan` is bound in the root's effect (re-run when what it reads
/// changes) rather than written once; `effect` is whether the effect wrapper is on. A `class`
/// or `style` whose value is not known at compile time is bound even when it reads nothing
/// reactive (it may be a proxy). Not for events and refs, which have their own paths.
pub fn bound_in_effect(plan: &PlannedAttribute<'_>, effect: bool) -> bool {
    let (dynamic, confident) = match &plan.value {
        PlanValue::None | PlanValue::Literal(_) | PlanValue::Folded(..) => return false,
        PlanValue::Slot(AttrSlot::Write {
            dynamic, confident, ..
        }) => (*dynamic, *confident),
        PlanValue::Slot(_) => return false,
        PlanValue::Object {
            slot, object, keep, ..
        } => {
            let AttrSlot::Write { dynamic, .. } = slot else {
                unreachable!("objects are writes");
            };
            // What is left of an object reads what its properties read.
            let mut dynamic = keep.is_none() && *dynamic;
            let mut confident = true;
            for index in kept(object, keep) {
                solid_kernel::work::tick();
                let property = &object.properties[index as usize];
                let (key_confident, key_dynamic) = match property.key {
                    ObjectKey::Spread => (false, true),
                    ObjectKey::Computed { confident, dynamic } => (confident, dynamic),
                    ObjectKey::Static { .. } | ObjectKey::Unnamed { .. } => (true, false),
                };
                confident &= key_confident && property.evaluated.is_some();
                dynamic |= keep.is_some() && (key_dynamic || property.dynamic);
            }
            (dynamic, confident)
        }
        PlanValue::Part { property, .. } => (property.dynamic, property.evaluated.is_some()),
        // The arrow called in place reads as a call: dynamic, never confident.
        PlanValue::NoInline(_) => (true, false),
    };
    let class_or_style = plan.key == "class" || plan.key == "style";
    effect && !plan.marked && (dynamic || (class_or_style && !confident))
}

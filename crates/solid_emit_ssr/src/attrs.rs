//! Attributes: what each planned attribute writes into the template (`transformAttributes`).
//! The planning itself ([`plan`], [`classify`], [`write_form`]) is `solid_plan::effective::ssr`,
//! which the render facts read too.

use oxc_span::Span;
pub(crate) use solid_plan::effective::ssr::{
    ChildKey, ChildProperty, ChildPropertyValue, Content, Planned, SsrPlanned, Value,
    is_link_attribute, plan, slot_source,
};
use solid_plan::effective::ssr::{Classified, WriteForm, classify, write_form};
use solid_plan::{AttrSlot, PlanExpr};

use crate::lower::Lowering;
use crate::template::Parts;
use crate::{Attribute, AttributeForm, Init, LinkEntry, OptionArgument, Refusal};

/// An option's `_$ssrOption` hole (Babel's `optionHole`), and whether it reads something at
/// runtime (then a groupable thunk): its value is its `value` attribute (a string as written, an
/// expression's static text, else a copy of it) or its text, its own `selected` a `1` or a copy;
/// `None` for an option whose value the markup does not tell.
pub(crate) fn option<'p>(
    lowering: &mut Lowering<'_, '_, '_, '_, 'p>,
    span: Span,
    value: &'p solid_plan::OptionValue,
    selected: Option<&'p solid_plan::SelectionValue>,
    select: Option<&str>,
) -> Option<(Attribute<'p>, bool)> {
    use solid_plan::{OptionValue, SelectionValue};
    let mut dynamic = false;
    let mut copy = |value: solid_plan::ExprRef| {
        dynamic = true;
        OptionArgument::Copy(value)
    };
    let value = match value {
        OptionValue::Attribute(SelectionValue::Bare) => OptionArgument::Text(String::new()),
        OptionValue::Attribute(SelectionValue::Text { text, .. }) | OptionValue::Text(text) => {
            OptionArgument::Text(text.clone())
        }
        OptionValue::Attribute(SelectionValue::Expression {
            folded: Some(folded),
            ..
        }) => OptionArgument::Text(folded.clone().into_text()),
        OptionValue::Attribute(SelectionValue::Expression { value, .. })
        | OptionValue::Child(value) => copy(*value),
        OptionValue::Attribute(SelectionValue::Empty) => unreachable!("an empty value is skipped"),
        OptionValue::Unknown => return None,
    };
    let own = match selected {
        None
        | Some(SelectionValue::Expression {
            boolean: Some(false),
            ..
        }) => None,
        Some(
            SelectionValue::Bare
            | SelectionValue::Text { .. }
            | SelectionValue::Expression {
                boolean: Some(true),
                ..
            },
        ) => Some(OptionArgument::One),
        Some(SelectionValue::Expression { value, .. }) => Some(copy(*value)),
        Some(SelectionValue::Empty) => unreachable!("an empty selected is skipped"),
    };
    lowering.request("ssrOption");
    let form = AttributeForm::Option {
        value,
        select: select.map(str::to_owned),
        own,
    };
    Some((
        Attribute {
            span,
            form,
            link: None,
        },
        dynamic,
    ))
}

/// A link-claim anchor's hole, after its attributes (Babel's `linkEntries`): `_$ssrLinkClaim`
/// of the hoisted object of its static link attributes, or of an object reading each dynamic
/// one's temp, behind a groupable thunk when one of those reads something reactive.
pub(crate) fn link_claim(
    lowering: &mut Lowering<'_, '_, '_, '_, '_>,
    span: Span,
    entries: Vec<(String, LinkEntry, bool)>,
    parts: &mut Parts,
) {
    lowering.request("ssrLinkClaim");
    let dynamic = entries.iter().any(|(_, _, dynamic)| *dynamic);
    let statics: Option<Vec<(String, String)>> = entries
        .iter()
        .map(|(key, entry, _)| match entry {
            LinkEntry::Static(text) => Some((key.clone(), text.clone())),
            LinkEntry::Temp(_) => None,
        })
        .collect();
    let hoisted = statics.map(|statics| lowering.link_object(statics));
    let attribute = Attribute {
        span,
        form: AttributeForm::LinkClaim {
            hoisted,
            entries: entries
                .into_iter()
                .map(|(key, entry, _)| (key, entry))
                .collect(),
        },
        link: None,
    };
    if dynamic {
        lowering.hoist(parts, span, Init::Attribute(attribute), true, false);
    } else {
        lowering.inline_attribute(parts, attribute);
    }
}

/// Writes one planned attribute ([`classify`]): a static one into the markup; `prop:` and event
/// handlers are dropped, their values never evaluated; a ref is evaluated into a temp; any other
/// value is a hole, behind a thunk in a temp when it reads something reactive (tags count).
pub(crate) fn append<'p>(
    lowering: &mut Lowering<'_, '_, '_, '_, 'p>,
    tag: &str,
    attribute: &Planned<'p>,
    parts: &mut Parts,
    mut links: Option<&mut Vec<(String, LinkEntry, bool)>>,
    content: &mut Content<'p>,
) -> Result<(), Refusal> {
    let key = attribute.key.as_str();
    // A candidate anchor's link attribute is recorded for its hole: a static one as the string
    // it carries, a dynamic one as the temp its hole assigns.
    let link = links.is_some() && is_link_attribute(key);
    let mut record = |text: String| {
        if link && let Some(links) = links.as_deref_mut() {
            links.push((key.to_owned(), LinkEntry::Static(text), false));
        }
    };
    match classify(attribute) {
        Classified::Omitted(_) => {}
        Classified::Bare => {
            record(String::new());
            push_bare(parts, key);
        }
        Classified::Static { text, markup } => {
            record(text);
            push_static(parts, key, &markup);
        }
        Classified::Content(value) => {
            content.record(tag, key, value);
        }
        Classified::Ref(value) => {
            lowering.keep_source(value.0);
            let name = lowering.names.fresh("_ref$");
            lowering.declare(name, Init::Ref(value));
        }
        Classified::Runtime(AttrSlot::Write {
            value,
            span,
            dynamic_with_tags,
            marked,
            object,
            template,
            ..
        }) => {
            let PlanExpr::Source(value) = value else {
                unreachable!("an attribute value is written");
            };
            lowering.keep_source(value.0);
            let dynamic = *dynamic_with_tags && !marked;
            // A link attribute's value is evaluated once into a temp the link hole reads.
            let link = match links {
                Some(links) if link => {
                    let temp = lowering.names.fresh("_lv$");
                    lowering.bare_temp(&temp);
                    links.push((key.to_owned(), LinkEntry::Temp(temp.clone()), dynamic));
                    Some(temp)
                }
                Some(_) | None => None,
            };
            write(
                lowering,
                tag,
                key,
                *span,
                *value,
                object.as_deref(),
                *template,
                dynamic,
                link,
                parts,
            )?;
        }
        Classified::Runtime(_) => unreachable!("only writes are written at runtime"),
    }
    Ok(())
}

/// An attribute value written at runtime (Babel's SSR dynamic branch, [`write_form`]).
#[allow(clippy::too_many_arguments)]
fn write<'p>(
    lowering: &mut Lowering<'_, '_, '_, '_, 'p>,
    tag: &str,
    key: &str,
    span: Span,
    value: solid_plan::ExprRef,
    object: Option<&'p solid_plan::ObjectValue>,
    template: bool,
    dynamic: bool,
    link: Option<String>,
    parts: &mut Parts,
) -> Result<(), Refusal> {
    let form = match (write_form(key, object, template), object) {
        // A nullish `class` or `style` omits the attribute.
        (WriteForm::Nullable { class }, _) => {
            let parameter = lowering.names.fresh("_v$");
            lowering.request("ssrAttribute");
            lowering.request(if class { "ssrClassName" } else { "ssrStyle" });
            AttributeForm::Nullable {
                class,
                parameter,
                value,
            }
        }
        (WriteForm::StyleSpread, Some(object)) => {
            lowering.request("ssrStyle");
            AttributeForm::StyleSpread { value, object }
        }
        // An empty style writes nothing.
        (WriteForm::EmptyStyle, _) => return Ok(()),
        (WriteForm::StyleObject { single }, Some(object)) => {
            lowering.request(if single {
                "ssrStyleProperty"
            } else {
                "ssrStyleProperties"
            });
            AttributeForm::StyleObject { value, object }
        }
        (WriteForm::ClassSpread, Some(object)) => {
            lowering.request("ssrClassName");
            AttributeForm::ClassSpread { value, object }
        }
        (WriteForm::ClassObject, Some(object)) => AttributeForm::ClassObject { value, object },
        (WriteForm::Quoted, _) => AttributeForm::Quoted(value),
        (WriteForm::Escaped, _) => {
            lowering.request("ssrAttribute");
            AttributeForm::Escaped {
                name: key.to_owned(),
                value,
                object,
            }
        }
        (
            WriteForm::StyleSpread
            | WriteForm::StyleObject { .. }
            | WriteForm::ClassSpread
            | WriteForm::ClassObject,
            None,
        ) => unreachable!("an object form has an object"),
    };
    let quoted = form.quoted();
    if quoted {
        parts.push_str(" ");
        parts.push_str(key);
        parts.push_str("=\"");
    }
    let attribute = Attribute { span, form, link };
    if dynamic {
        // A stateful property is assigned after the other temps, and never grouped.
        let post = !quoted
            && !matches!(attribute.form, AttributeForm::Nullable { .. })
            && solid_html::dom_with_state(tag, key) == Some(solid_html::State::Stateful);
        lowering.hoist(parts, span, Init::Attribute(attribute), !post, post);
    } else {
        lowering.inline_attribute(parts, attribute);
    }
    if quoted {
        parts.push_str("\"");
    }
    Ok(())
}

fn push_bare(parts: &mut Parts, key: &str) {
    parts.push_str(" ");
    parts.push_str(key);
}

/// ` key="value"`, or ` key` for an empty value.
fn push_static(parts: &mut Parts, key: &str, value: &str) {
    if value.is_empty() {
        return push_bare(parts, key);
    }
    parts.push_str(" ");
    parts.push_str(key);
    parts.push_str("=\"");
    parts.push_str(&solid_html::escape_attribute(value));
    parts.push_str("\"");
}

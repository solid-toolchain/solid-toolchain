//! `solid/no-boolean-enumerated-attribute`: a boolean written to `draggable`, an enumerated
//! attribute whose keywords are `"true"` and `"false"`, where what Solid 2.0.4 prints for the
//! boolean is not the keyword it names (eslint-plugin-solid's rule of the same name, narrowed
//! to what the facts prove).
//!
//! Solid writes a boolean to an attribute as `setAttribute` does on the client and
//! `ssrAttribute` on the server (`effective::print`: `true` prints `""`, `false` removes the
//! attribute). Neither is a keyword of `draggable`: the attribute is then in its `auto` state,
//! where the element's own default decides (HTML, "The `draggable` attribute"). The report
//! states only that (the printed value is no keyword), nothing of the drag behaviour, which
//! CSS (`-webkit-user-drag`) may decide either way (sol-pr22-r2 B2). Two cases are reported,
//! the ones where the element's default is the other state than the boolean names:
//!
//! - **`true`** (bare, or a value the constants fold to `true`) on an HTML element whose
//!   `auto` state is not draggable: every element checked but `img` and `embed` (an `a`/`area`
//!   with an `href` is draggable too, and is no breakout tag: never checked).
//! - **`false`** on an `<img>`, whose `auto` state is draggable.
//!
//! # What the facts decide
//!
//! - **The element is an HTML element** in every parse: its tag leaves foreign content for
//!   HTML wherever it is written (`solid_plan::breaks_out`, the tree builder's list). Not an
//!   SVG or MathML element (which has no `draggable`), a custom element, a component, nor a
//!   universal renderer's tag (`universal_tag`, `RenderConfig::dom_tag`).
//! - **The value is the boolean**: the constants (`CheckCx::attribute_value`) know it as one
//!   value, `Value::Known(Const::Bool(..))`, or the attribute is bare. A choice of values
//!   (`Value::OneOf`) is not proof that the boolean is ever written, nor a fold that holds only
//!   while the realm's built-ins are intact (`Values::relies_on_builtins`: `String(x)`,
//!   `.join()`, ...), which a program may replace.
//! - **The element is built**: it is in its template's tree as a fresh client builds it
//!   (`Render::built_where_placed`: a component's JSX child or prop, imported or not, a
//!   conditional's branch, read from that template's root down, as the client clones it and
//!   the component inserts the clone through the DOM; whether the component renders it is the
//!   reach question, as for any root. Not where the parser drops or replaces it, `<select>`,
//!   an `<option>` a `select` may be open around, an ancestor's `innerHTML` or spread,
//!   `<template>`, `<noscript>`, a family with an HTML element in foreign content, a client
//!   property that may replace children). Code a `ref`, a spread or a custom element
//!   elsewhere in the module runs at mount is not asked
//!   (#85 item 4): it may move the element or write the attribute afterwards, as any later
//!   code may, and the report states what Solid prints for the boolean, not what later code
//!   does. The element's own `ref` or spread is a writer of the attribute (below).
//! - **The attribute is what the element keeps**, in each web mode (DOM, hydratable DOM, SSR,
//!   hydratable SSR): the mode emits the element (`Render::emitted`), and the `draggable`
//!   sink's writers (`Render::writers`) decide this attribute with no reason that anything else
//!   on the element writes it (a spread, a ref, another spelling, a custom element, a family
//!   the parser may rebuild: JSX in an attribute value of it, HTML in foreign content; a
//!   hydrating client that adopts the server's markup writes nothing of its own, and that
//!   markup is the hydratable server's). The reasons are read per cause in each mode (C8):
//!   raw server HTML elsewhere in the module (`MARKUP_RAW`: a spread or a custom element
//!   anywhere, an `innerHTML`, a `<script>`) is no such reason. It may keep the parser from
//!   building the element (a `<plaintext>` before it reads the rest as text), never build it
//!   with another `draggable`: an element built from the start tag holds the attributes the
//!   tag writes (a clone the adoption agency makes too), so in every run that builds it the
//!   state is the one reported.
//! - **Nothing hydrates**: the host says `hydratable: false` or `serverRender: false`. A
//!   hydrating client adopts whatever element the server printed at that place, which another
//!   JSX branch (`isServer`, a prop) may have printed with the keyword: the writers of this
//!   node do not decide it (sol-pr22-r2 B1). Silent where the project may hydrate.
//! - **What it prints**: `effective::print`'s attribute row, in that mode: `""` for `true`,
//!   absent for `false`.
//! - **A build may render it**: the mode facts (`CheckCx::reach`, `Run::possible`) do not rule
//!   out both builds.
//! - **TypeScript**: Solid 2.0.4's JSX types declare `draggable?: "true" | "false" | undefined
//!   | false`; a project's own JSX types may reject `false` too. Every value goes through the
//!   gate (`report_where_accepted`): reported in a file TypeScript does not check, and in a
//!   checked one only where the type layer says TypeScript reports none of [`REJECTED`] in the
//!   attribute (TS2322, and the value diagnostics a folding expression may raise there, as
//!   TS2367 or TS2352: sol-pr22-r2 B3).
//!
//! No fix: the keyword is not what Solid prints for the boolean, so not an equivalent
//! rewrite.
//!
//! # `autocorrect`
//!
//! `false` on `autocorrect` removes it, and an element that does not take it from a form owner
//! (not `button`, `fieldset`, `input`, `output`, `select`, `textarea`: HTML's
//! "autocapitalize-and-autocorrect inheriting" elements) is then On (HTML, "used autocorrection
//! state"), the other state than `false` names; `true` prints `""`, its empty value default,
//! On. The same facts decide the rest.
//!
//! # Not reported
//!
//! The other attributes the plugin names (`spellcheck`, `contenteditable`, `translate`,
//! `writingsuggestions`, `aria-*`, and `autocorrect` on an inheriting element): `true` prints
//! `""`, the true state's empty value default (for all but `aria-*`, which has none), and a
//! removed one inherits from an ancestor or a form owner, or the role or a native state decides
//! it, which no fact here does (sol-pr22 P2). An
//! `<a>`/`<area>` (whether it has an `href`), an element in an SVG or MathML parent, a value
//! the constants do not know.
//!
//! # Cost
//!
//! One pass over the element's attributes; for a `draggable` with a known boolean, the mode
//! facts' lookup and, per mode, a hash lookup for the sink's writers. Linear in the element.

use oxc_ast::ast::{
    JSXAttribute, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXElement, JSXElementName,
};
use solid_plan::effective::print::{Printed, print};
use solid_plan::effective::{Mode, Reasons, Sink};
use solid_semantic::Needs;
use solid_semantic::values::{Const, Value};

use crate::{Check, CheckCx, Visits};

pub struct NoBooleanEnumeratedAttribute;

pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&NoBooleanEnumeratedAttribute, crate::Presets::v2(2, 2));

/// What TypeScript reports in a JSX attribute value it does not accept: the assignment
/// (TS2322), and the diagnostics of an expression that still folds to a boolean (a conversion,
/// TS2352; an operator, TS2365; a comparison, TS2367, TS2839, TS2845; an always truthy or
/// nullish operand, TS2872, TS2873).
const REJECTED: [u32; 8] = [2322, 2352, 2365, 2367, 2839, 2845, 2872, 2873];

/// Breakout tags whose `auto` state may be draggable (`img`), or whose element embeds content
/// that may decide it (`embed`): `true` is not reported on them. (`a`, `area`, `object` and
/// `iframe` are no breakout tags: never checked.)
const DRAGGABLE_BY_DEFAULT: [&str; 2] = ["img", "embed"];

/// The web modes a build may render the element in.
const MODES: [Mode; 4] = [
    Mode::Dom,
    Mode::DomHydratable,
    Mode::Ssr,
    Mode::SsrHydratable,
];

impl Check for NoBooleanEnumeratedAttribute {
    fn rule(&self) -> &'static str {
        "solid/no-boolean-enumerated-attribute"
    }

    fn description(&self) -> &'static str {
        "a boolean written to `draggable`, which Solid prints as `\"\"` or nothing: no `draggable` keyword"
    }

    fn needs(&self) -> Needs {
        // `CheckCx::render` plans the module on first use, for a candidate only.
        Needs::JSX | Needs::TYPES | Needs::COVERAGE
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_whole_elements: true,
            ..Visits::default()
        }
    }

    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        let opening = &element.opening_element;
        let JSXElementName::Identifier(tag) = &opening.name else {
            return;
        };
        let tag = tag.name.as_str();
        if !solid_plan::breaks_out(tag) {
            return;
        }
        for item in &opening.attributes {
            solid_kernel::work::tick();
            let JSXAttributeItem::Attribute(attribute) = item else {
                continue;
            };
            let JSXAttributeName::Identifier(name) = &attribute.name else {
                continue;
            };
            if let Some(attribute_name) = ENUMERATED.iter().find(|known| **known == name.name) {
                check(cx, element, tag, attribute_name, attribute);
            }
        }
    }
}

/// The enumerated attributes checked (`AUTOCORRECT_INHERITING` for `autocorrect`).
const ENUMERATED: [&str; 2] = ["draggable", "autocorrect"];

/// The elements that take `autocorrect` from their form owner when they have none of their own
/// (HTML, "autocapitalize-and-autocorrect inheriting" elements): the form owner may be any
/// form of the document (`form="id"`), which no fact decides.
const AUTOCORRECT_INHERITING: [&str; 6] = [
    "button", "fieldset", "input", "output", "select", "textarea",
];

fn check(
    cx: &mut CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    tag: &str,
    name: &str,
    attribute: &JSXAttribute<'_>,
) {
    let value = match attribute.value.as_ref() {
        None => true,
        Some(value) => match cx.attribute_value(value) {
            Value::Known(Const::Bool(known)) => {
                // Not a fold that holds only while the realm's built-ins are intact
                // (`String(true) === "true"`): a program may replace them.
                if let JSXAttributeValue::ExpressionContainer(container) = value
                    && let Some(expression) = container.expression.as_expression()
                    && cx.values().relies_on_builtins(expression)
                {
                    return;
                }
                known
            }
            _ => return,
        },
    };
    let reported = match (name, value) {
        // `true` on an element whose `auto` state is not draggable; `false` on an `<img>`.
        ("draggable", true) => !DRAGGABLE_BY_DEFAULT.contains(&tag),
        ("draggable", false) => tag == "img",
        // `""` is `autocorrect`'s empty value default, On, as `true` means. With no attribute,
        // an element that does not inherit it from a form owner is On ("used autocorrection
        // state", whose first step, Off for some `<input>` types, is an inheriting element's).
        ("autocorrect", false) => !AUTOCORRECT_INHERITING.contains(&tag),
        _ => false,
    };
    if !reported {
        return;
    }
    if cx.options.universal_tag(tag) || cx.render_config().dom_tag(tag) == Some(false) {
        return;
    }
    // A hydrating client adopts the server's element, which another branch may have printed
    // with the keyword: only where the host says nothing hydrates.
    let config = cx.render_config();
    if config.hydratable.known() != Some(&false) && config.server_render.known() != Some(&false) {
        return;
    }
    let reach = cx.reach(attribute.span);
    if reach.client.possible() != Some(true) && reach.server.possible() != Some(true) {
        return;
    }
    if !kept_everywhere(cx, element, name, attribute, value) {
        return;
    }
    let message = match (name, value) {
        ("draggable", true) => {
            "`true` on `draggable` renders `draggable=\"\"`, which is not a `draggable` keyword; write `draggable=\"true\"`."
        }
        ("draggable", false) => {
            "`false` on `draggable` renders no `draggable` attribute, so no `draggable` keyword; write `draggable=\"false\"`."
        }
        _ => {
            "`false` on `autocorrect` renders no `autocorrect` attribute, which leaves autocorrection on; write `autocorrect=\"off\"`."
        }
    };
    let diagnostic = cx.diagnostic(attribute.span, message.to_owned(), Vec::new());
    cx.report_where_accepted(&REJECTED, attribute.span, diagnostic);
}

/// Whether, in every web mode, the mode emits the element, the attribute is what the element
/// leaves in its `draggable` sink with nothing else on it that may write there, and it prints
/// the boolean's text (`""` for `true`, nothing for `false`).
fn kept_everywhere(
    cx: &CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    name: &str,
    attribute: &JSXAttribute<'_>,
    value: bool,
) -> bool {
    let Some(render) = cx.render() else {
        return false;
    };
    let node = element.node_id();
    // The parser makes an element of it where it is written: not dropped in a `<select>` or an
    // `<option>` a `select` may be open around, replaced by an ancestor's `innerHTML`, inert
    // in a `<template>`, text in a `<noscript>` (the render facts' tree membership as the
    // fresh client builds it, before user code at mount, which may change anything
    // afterwards; the server's markup is the same layout, parsed by the same rules, but for an
    // `<option>` a caller may write in a `select`).
    // In a component's JSX child or prop (imported or not), read from the template's own root:
    // whether the component renders it is not asked, as for any root, and the report is of
    // the attribute wherever the element renders.
    if render.built_where_placed(node, Mode::Dom) != Some(true) {
        return false;
    }
    let sink = Sink::Attribute(name.to_owned());
    let expected = if value {
        Printed::Text("".into())
    } else {
        Printed::Absent
    };
    let constant = Value::Known(Const::Bool(value));
    MODES.into_iter().all(|mode| {
        // A hydrating client adopts the server's markup, whose emission the hydratable
        // server's answer decides.
        if mode != Mode::DomHydratable && render.emitted(node, mode) != Some(true) {
            return false;
        }
        let (Some(effective), Some(writers)) =
            (render.effective(node, mode), render.writers(node, mode))
        else {
            return false;
        };
        let writers = writers.of(&sink);
        // Raw server HTML elsewhere in the module (`MARKUP_RAW`, in the markup modes: a spread
        // or a custom element anywhere, an `innerHTML`, a `<script>`) may keep the parser from
        // building the element, never give it another `draggable`: an element built from its
        // start tag holds the attributes the tag writes.
        let reasons = writers.reasons.without(Reasons::MARKUP_RAW);
        let reasons = if mode == Mode::DomHydratable {
            reasons.without(Reasons::ADOPTED)
        } else {
            reasons
        };
        let kept = reasons.is_empty()
            && writers.winner.is_some_and(|index| {
                effective
                    .attributes
                    .get(index)
                    .is_some_and(|written| written.span == attribute.span)
            });
        kept && print(&sink, mode, &constant) == expected
    })
}

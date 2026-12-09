//! `solid/no-boolean-enumerated-attribute`: a boolean written to `draggable`, `autocorrect`,
//! `spellcheck` on a text field or an ARIA state, enumerated attributes whose keywords are
//! `"true"` and `"false"` (`"on"`/`"off"`), where what Solid 2.0.4 prints for the boolean is not
//! the keyword it names (eslint-plugin-solid's rule of the same name, narrowed to what the facts
//! prove).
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
//! # A boolean of unknown value
//!
//! An expression whose operator always yields a boolean (`!x`, `===`, `<`, `in`, `instanceof`,
//! `&&`/`||` of such: syntax alone, each converts its result whatever user code a `valueOf`, a
//! `Symbol.hasInstance` or a proxy runs) prints `""` or nothing, never a keyword. On `draggable`
//! both leave the element in its `auto` state, so the value changes nothing; on an ARIA state
//! below, `true` is never written. Reported on the elements each attribute is checked on, with
//! the same facts, both printed values checked. Not `??`, a conditional, a call, nor a type's
//! word (Solid 2.0.4's types reject `boolean` on these attributes: TS2322 reports it in a
//! checked file).
//!
//! # ARIA states
//!
//! `aria-hidden`, `aria-checked`, `aria-expanded`, `aria-pressed` and `aria-selected` (the
//! plugin's list): `true` prints `""`, which WAI-ARIA 1.2 ("State and Property Attribute
//! Processing") reads as no value, the state's default (`undefined`: not hidden, not checked,
//! not pressed, not selected, not expandable), not `"true"`. `false` removes the attribute:
//! `undefined`, which for `aria-expanded` ("not expandable"), `aria-pressed` ("not a toggle
//! button") and `aria-selected` ("not selectable") is another state than `"false"`; for
//! `aria-hidden` the same exposure as `"false"`, and `aria-checked` a required state of its
//! roles whose absence user agents read as they choose: `false` is silent there. Reported where
//! the element's role supports the state (`aria-hidden`: every element): one `role` attribute
//! the constants know as one token, or with none a `<button>`'s implicit role (an HTML element
//! in the client's template; the server's markup in an `<svg>` or `<math>` a caller prints it
//! in renders no `button`), and the element keeps that `role` (no spread, ref or other writer of
//! it). A custom element (its own code may read the state) and a component are not checked.
//! The same host, hydration, emission, writers and TypeScript facts as `draggable`.
//!
//! # `spellcheck`
//!
//! `false` on a text field, an `<input>` with no `type` or a constant `text`/`search` one, or a
//! `<textarea>`, neither `readonly` nor `disabled` nor `contenteditable`: removed, the field's
//! spelling is checked as its ancestors' `spellcheck` or, with none, the browser's default for a
//! text field (on) says, not off. `true` prints `""`, the true state. Silent where a JSX element
//! around it (across nested roots) writes `spellcheck` in any case or spreads: inherited. An
//! ancestor a component renders around it is not known; the message says the ancestors decide.
//! Silent where the host's browser checks no spelling (`RenderConfig::spell_checker` known
//! `false`: the project says so, or its manifests make it a VS Code extension, whose webviews
//! wire no spell checker: microsoft/vscode#214367). The element must be an HTML one in the
//! client's template, and the same host, hydration, emission, writers and TypeScript facts as
//! `draggable` hold.
//!
//! # Not reported
//!
//! The other attributes the plugin names (`contenteditable`, `translate`,
//! `writingsuggestions`, `spellcheck` but on a text field, and `autocorrect` on an inheriting
//! element): `true` prints `""`, the true state's empty value default, and a removed one
//! inherits from an ancestor or a form owner, which no fact here decides (sol-pr22 P2). An
//! `<a>`/`<area>` (whether it has an `href`), an element in an SVG or MathML parent, a value
//! the constants do not know and no operator makes a boolean.
//!
//! # Cost
//!
//! One pass over the element's attributes; for a candidate, the mode facts' lookup and, per
//! mode, hash lookups for the sinks' writers. Linear in the element. `spellcheck`: one walk of
//! a module whose text names it, with a counter of the elements around.

use oxc_ast::ast::{
    BinaryOperator, Expression, JSXAttribute, JSXAttributeItem, JSXAttributeName,
    JSXAttributeValue, JSXElement, JSXElementName, LogicalOperator, UnaryOperator,
};
use oxc_ast_visit::{Visit, walk};
use solid_html::namespace::Namespace;
use solid_kernel::Span;
use solid_plan::effective::print::{Printed, print};
use solid_plan::effective::{Mode, Reasons, Sink};
use solid_semantic::Needs;
use solid_semantic::host::Known;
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

/// The ARIA states checked, and the roles where each is supported (WAI-ARIA 1.2's "Used in
/// Roles" and "Inherits into Roles", the ones a `role` attribute names): a state on an element
/// whose role does not support it means nothing whatever its value. `aria-hidden` is global.
const ARIA: [(&str, &[&str]); 5] = [
    ("aria-hidden", &[]),
    (
        "aria-checked",
        &[
            "checkbox",
            "menuitemcheckbox",
            "menuitemradio",
            "option",
            "radio",
            "switch",
            "treeitem",
        ],
    ),
    (
        "aria-expanded",
        &[
            "application",
            "button",
            "checkbox",
            "columnheader",
            "combobox",
            "gridcell",
            "link",
            "listbox",
            "menuitem",
            "menuitemcheckbox",
            "menuitemradio",
            "row",
            "rowheader",
            "switch",
            "tab",
            "treeitem",
        ],
    ),
    ("aria-pressed", &["button"]),
    (
        "aria-selected",
        &[
            "columnheader",
            "gridcell",
            "option",
            "row",
            "rowheader",
            "tab",
            "treeitem",
        ],
    ),
];

/// The ARIA states whose removal (`false`) is another state than `"false"`: `undefined`, "not
/// expandable", "not a toggle button", "not selectable" (WAI-ARIA 1.2's value tables). Not
/// `aria-hidden` (`undefined` and `"false"` both leave the element exposed) nor `aria-checked`
/// (a required state of its roles, whose absence user agents read as they choose).
const ARIA_FALSE_DIFFERS: [&str; 3] = ["aria-expanded", "aria-pressed", "aria-selected"];

/// The `<input>` types whose field is a text field the spell checker reads (HTML's
/// "Text, Search" state), with no `type` the Text state.
const SPELLCHECKED_INPUTS: [&str; 2] = ["text", "search"];

impl Check for NoBooleanEnumeratedAttribute {
    fn rule(&self) -> &'static str {
        "solid/no-boolean-enumerated-attribute"
    }

    fn description(&self) -> &'static str {
        "a boolean written to `draggable`, `spellcheck`, `autocorrect` or an ARIA state, which Solid prints as `\"\"` or nothing: not the keyword the boolean names"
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

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // `spellcheck`: its own walk, which knows the elements around each one (a `spellcheck`
        // there is inherited). Only in a module that writes it.
        if !cx.source().contains("spellcheck") {
            return;
        }
        let mut walk = Spellcheck { cx, around: 0 };
        let program = &walk.cx.module.program;
        walk.visit_program(program);
    }

    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        let opening = &element.opening_element;
        let JSXElementName::Identifier(tag) = &opening.name else {
            return;
        };
        let tag = tag.name.as_str();
        for item in &opening.attributes {
            solid_kernel::work::tick();
            let JSXAttributeItem::Attribute(attribute) = item else {
                continue;
            };
            let JSXAttributeName::Identifier(name) = &attribute.name else {
                continue;
            };
            let name = name.name.as_str();
            if ENUMERATED.contains(&name) {
                if solid_plan::breaks_out(tag) {
                    check(cx, element, tag, name, attribute);
                }
            } else if let Some((name, roles)) = ARIA.iter().find(|(known, _)| *known == name) {
                check_aria(cx, element, tag, name, roles, attribute);
            }
        }
    }
}

/// The enumerated attributes checked on breakout tags (`AUTOCORRECT_INHERITING` for
/// `autocorrect`).
const ENUMERATED: [&str; 2] = ["draggable", "autocorrect"];

/// The elements that take `autocorrect` from their form owner when they have none of their own
/// (HTML, "autocapitalize-and-autocorrect inheriting" elements): the form owner may be any
/// form of the document (`form="id"`), which no fact decides.
const AUTOCORRECT_INHERITING: [&str; 6] = [
    "button", "fieldset", "input", "output", "select", "textarea",
];

/// What the attribute's value is known to be.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Written {
    /// One boolean: bare (`true`), or a value the constants fold to it.
    Const(bool),
    /// A boolean whose value is not known: an expression whose operator always yields one
    /// (`!x`, a comparison, `in`, `instanceof`, `&&`/`||` of such).
    Either,
}

impl Written {
    /// The booleans it may be.
    fn values(self) -> &'static [bool] {
        match self {
            Written::Const(true) => &[true],
            Written::Const(false) => &[false],
            Written::Either => &[true, false],
        }
    }
}

/// The attribute's value as a boolean, when it is one: bare, a constant (not a fold that holds
/// only while the realm's built-ins are intact: `String(true) === "true"`, which a program may
/// replace), or with `either`, an expression that always yields a boolean.
fn written(cx: &CheckCx<'_, '_>, attribute: &JSXAttribute<'_>, either: bool) -> Option<Written> {
    let Some(value) = attribute.value.as_ref() else {
        return Some(Written::Const(true));
    };
    let expression = match value {
        JSXAttributeValue::ExpressionContainer(container) => container.expression.as_expression(),
        _ => None,
    };
    match cx.attribute_value(value) {
        Value::Known(Const::Bool(known)) => {
            if expression.is_some_and(|expression| cx.values().relies_on_builtins(expression)) {
                return None;
            }
            Some(Written::Const(known))
        }
        Value::Known(_) => None,
        _ if either && expression.is_some_and(boolean_kind) => Some(Written::Either),
        _ => None,
    }
}

/// Whether `expression` always yields a boolean, by its operator alone: `!`, the equality and
/// relational operators, `in`, `instanceof` (each converts its result: a `Symbol.hasInstance`
/// or a proxy's `has` trap returning another value is converted too), and `&&`/`||` of such.
/// Not `??` (its right side may be anything), nor anything a type says.
fn boolean_kind(expression: &Expression<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::BooleanLiteral(_) => true,
        Expression::UnaryExpression(unary) => unary.operator == UnaryOperator::LogicalNot,
        Expression::BinaryExpression(binary) => {
            binary.operator.is_equality()
                || binary.operator.is_compare()
                || matches!(
                    binary.operator,
                    BinaryOperator::In | BinaryOperator::Instanceof
                )
        }
        Expression::LogicalExpression(logical) => {
            logical.operator != LogicalOperator::Coalesce
                && boolean_kind(&logical.left)
                && boolean_kind(&logical.right)
        }
        _ => false,
    }
}

fn check(
    cx: &mut CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    tag: &str,
    name: &str,
    attribute: &JSXAttribute<'_>,
) {
    let Some(value) = written(cx, attribute, name == "draggable") else {
        return;
    };
    let reported = match (name, value) {
        // `true` on an element whose `auto` state is not draggable; `false` on an `<img>`.
        ("draggable", Written::Const(true)) => !DRAGGABLE_BY_DEFAULT.contains(&tag),
        ("draggable", Written::Const(false)) => tag == "img",
        // Either boolean leaves the element in its `auto` state: the value changes nothing.
        ("draggable", Written::Either) => true,
        // `""` is `autocorrect`'s empty value default, On, as `true` means. With no attribute,
        // an element that does not inherit it from a form owner is On ("used autocorrection
        // state", whose first step, Off for some `<input>` types, is an inheriting element's).
        ("autocorrect", Written::Const(false)) => !AUTOCORRECT_INHERITING.contains(&tag),
        _ => false,
    };
    if !reported || !host_decides(cx, tag, attribute.span) {
        return;
    }
    if !kept_everywhere(cx, element, name, attribute.span, value, false, None) {
        return;
    }
    let message = match (name, value) {
        ("draggable", Written::Const(true)) => {
            "`true` on `draggable` renders `draggable=\"\"`, which is not a `draggable` keyword; write `draggable=\"true\"`."
        }
        ("draggable", Written::Const(false)) => {
            "`false` on `draggable` renders no `draggable` attribute, so no `draggable` keyword; write `draggable=\"false\"`."
        }
        ("draggable", Written::Either) => {
            "a boolean on `draggable` renders `draggable=\"\"` for `true` and no attribute for `false`, neither a `draggable` keyword, so the element keeps its default whatever the value; map it to `\"true\"`/`\"false\"`."
        }
        _ => {
            "`false` on `autocorrect` renders no `autocorrect` attribute, which leaves autocorrection on; write `autocorrect=\"off\"`."
        }
    };
    let diagnostic = cx.diagnostic(attribute.span, message.to_owned(), Vec::new());
    cx.report_where_accepted(&REJECTED, attribute.span, diagnostic);
}

/// An ARIA state: `true` prints `""`, which WAI-ARIA reads as no value, the state's default
/// (`undefined`: not hidden, not checked, not pressed, not selected, not expandable), and
/// `false` removes it (for [`ARIA_FALSE_DIFFERS`], another state than `"false"`). Reported
/// where the element's role supports the state.
fn check_aria(
    cx: &mut CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    tag: &str,
    name: &str,
    roles: &[&str],
    attribute: &JSXAttribute<'_>,
) {
    let Some(value) = written(cx, attribute, true) else {
        return;
    };
    if value == Written::Const(false) && !ARIA_FALSE_DIFFERS.contains(&name) {
        return;
    }
    // A native element of the DOM, not a custom one (whose own code may read the state).
    if tag.contains('-') || tag.bytes().any(|byte| byte.is_ascii_uppercase()) {
        return;
    }
    let role = match role_of(cx, element, tag) {
        Some(role) => role,
        None => return,
    };
    if !roles.is_empty() && !role.is_some_and(|role| roles.contains(&role)) {
        return;
    }
    if !host_decides(cx, tag, attribute.span) {
        return;
    }
    let role_span = role_attribute(element).map(|attribute| attribute.span);
    // The implicit role (`<button>`) is an HTML element's.
    let html = !roles.is_empty() && role_span.is_none();
    let role = (!roles.is_empty()).then_some(role_span);
    if !kept_everywhere(cx, element, name, attribute.span, value, html, role) {
        return;
    }
    let message = match value {
        Written::Const(true) => format!(
            "`true` on `{name}` renders `{name}=\"\"`, an empty value, which ARIA reads as the state's default, not `\"true\"`; write `{name}=\"true\"`."
        ),
        Written::Const(false) => format!(
            "`false` on `{name}` renders no `{name}` attribute, the `undefined` state, not `\"false\"`; write `{name}=\"false\"`."
        ),
        Written::Either => format!(
            "a boolean on `{name}` renders `{name}=\"\"` for `true` and no attribute for `false`, never `\"true\"`; map it to `\"true\"`/`\"false\"`."
        ),
    };
    let diagnostic = cx.diagnostic(attribute.span, message, Vec::new());
    cx.report_where_accepted(&REJECTED, attribute.span, diagnostic);
}

/// The element's one `role` attribute, by its lowercased name (the HTML parser lowercases it).
fn role_attribute<'e, 'a>(element: &'e JSXElement<'a>) -> Option<&'e JSXAttribute<'a>> {
    element
        .opening_element
        .attributes
        .iter()
        .find_map(|item| match item {
            JSXAttributeItem::Attribute(attribute) => match &attribute.name {
                JSXAttributeName::Identifier(name) if name.name.eq_ignore_ascii_case("role") => {
                    Some(&**attribute)
                }
                _ => None,
            },
            JSXAttributeItem::SpreadAttribute(_) => None,
        })
}

/// The element's role: `Some(Some(role))` for one written as one constant token, or the
/// implicit role of a `<button>`; `Some(None)` for none known to support anything (no `role`
/// and another tag); `None` when it is not known (a value the constants do not know, several
/// tokens, several `role` attributes).
fn role_of<'r>(
    cx: &CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    tag: &'r str,
) -> Option<Option<&'r str>> {
    let mut written = element
        .opening_element
        .attributes
        .iter()
        .filter(|item| match item {
            JSXAttributeItem::Attribute(attribute) => matches!(
                &attribute.name,
                JSXAttributeName::Identifier(name) if name.name.eq_ignore_ascii_case("role")
            ),
            JSXAttributeItem::SpreadAttribute(_) => false,
        });
    let Some(JSXAttributeItem::Attribute(attribute)) = written.next() else {
        return Some((tag == "button").then_some("button"));
    };
    if written.next().is_some() {
        return None;
    }
    let value = attribute.value.as_ref()?;
    let Value::Known(Const::String(role)) = cx.attribute_value(value) else {
        return None;
    };
    let mut tokens = role.split_ascii_whitespace();
    let (Some(token), None) = (tokens.next(), tokens.next()) else {
        return None;
    };
    // Roles are compared ASCII case-insensitively, and only these are asked.
    ARIA.iter()
        .flat_map(|(_, roles)| roles.iter())
        .find(|known| known.eq_ignore_ascii_case(token))
        .map(|known| Some(*known))
        .or(Some(None))
}

/// The host facts every report rests on: a DOM tag of the renderer, and a host where nothing
/// hydrates (a hydrating client adopts the server's element, which another branch may have
/// printed with the keyword), and a build that may render it.
fn host_decides(cx: &mut CheckCx<'_, '_>, tag: &str, span: Span) -> bool {
    if cx.options.universal_tag(tag) || cx.render_config().dom_tag(tag) == Some(false) {
        return false;
    }
    let config = cx.render_config();
    if config.hydratable.known() != Some(&false) && config.server_render.known() != Some(&false) {
        return false;
    }
    let reach = cx.reach(span);
    reach.client.possible() == Some(true) || reach.server.possible() == Some(true)
}

/// Whether, in every web mode, the mode emits the element, the attribute at `span` is what the
/// element leaves in its `name` sink with nothing else on it that may write there, and it
/// prints each boolean `value` may be as that boolean's text (`""` for `true`, nothing for
/// `false`). With `html`, the element is an HTML one in each mode; with `role`, the element's
/// `role` sink is the one `role` attribute's (or, `Some(None)`, no attribute's) too.
fn kept_everywhere(
    cx: &CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    name: &str,
    span: Span,
    value: Written,
    html: bool,
    role: Option<Option<Span>>,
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
    let role_sink = Sink::Attribute("role".to_owned());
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
        // Raw server HTML elsewhere in the module (`MARKUP_RAW`, in the markup modes: a spread
        // or a custom element anywhere, an `innerHTML`, a `<script>`) may keep the parser from
        // building the element, never give it other attributes: an element built from its
        // start tag holds the attributes the tag writes.
        let settled = |sink: &Sink, span: Option<Span>| {
            let writers = writers.of(sink);
            let reasons = writers.reasons.without(Reasons::MARKUP_RAW);
            let reasons = if mode == Mode::DomHydratable {
                reasons.without(Reasons::ADOPTED)
            } else {
                reasons
            };
            reasons.is_empty()
                && match (writers.winner, span) {
                    (Some(index), Some(span)) => effective
                        .attributes
                        .get(index)
                        .is_some_and(|written| written.span == span),
                    (None, None) => true,
                    _ => false,
                }
        };
        if !settled(&sink, Some(span)) {
            return false;
        }
        if role.is_some_and(|role| !settled(&role_sink, role)) {
            return false;
        }
        // An HTML element: in the client's template, known one. The server's markup is parsed
        // where a caller prints it, whose namespace a root that does not break out of foreign
        // content leaves unknown: a caller printing it in an `<svg>` or a `<math>` makes an
        // element of that namespace, which renders nothing (neither draws an `input`, a
        // `textarea` or a `button`, nor exposes one), so nothing is claimed of it there.
        let namespace = render.namespace(node, mode);
        if html
            && match mode {
                Mode::Dom => namespace != Some(Namespace::Html),
                Mode::DomHydratable => false,
                _ => namespace.is_some_and(|namespace| namespace != Namespace::Html),
            }
        {
            return false;
        }
        value.values().iter().all(|value| {
            let expected = if *value {
                Printed::Text("".into())
            } else {
                Printed::Absent
            };
            print(&sink, mode, &Value::Known(Const::Bool(*value))) == expected
        })
    })
}

/// `spellcheck={false}` on a text field: removed, the field's spell checking is its
/// ancestors' or, with none, the browser's default for a text field, on (Chromium, Firefox and
/// WebKit check an `<input>`'s and a `<textarea>`'s spelling by default), not off. The walk
/// counts the JSX elements around each one that write `spellcheck` or spread (inherited by the
/// field): silent within any.
struct Spellcheck<'x, 'c, 'a> {
    cx: &'x mut CheckCx<'c, 'a>,
    /// The JSX elements around the current one that may write `spellcheck`.
    around: usize,
}

impl<'a> Visit<'a> for Spellcheck<'_, '_, 'a> {
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        solid_kernel::work::tick();
        let writes = element
            .opening_element
            .attributes
            .iter()
            .any(|item| match item {
                JSXAttributeItem::SpreadAttribute(_) => true,
                JSXAttributeItem::Attribute(attribute) => match &attribute.name {
                    JSXAttributeName::Identifier(name) => {
                        name.name.eq_ignore_ascii_case("spellcheck")
                    }
                    JSXAttributeName::NamespacedName(_) => false,
                },
            });
        if self.around == 0 {
            spellcheck(self.cx, element);
        }
        if writes {
            self.around += 1;
        }
        walk::walk_jsx_element(self, element);
        if writes {
            self.around -= 1;
        }
    }
}

fn spellcheck(cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
    let opening = &element.opening_element;
    let JSXElementName::Identifier(tag) = &opening.name else {
        return;
    };
    let tag = tag.name.as_str();
    if tag != "input" && tag != "textarea" {
        return;
    }
    let mut candidate = None;
    let mut kind = None;
    for item in &opening.attributes {
        let JSXAttributeItem::Attribute(attribute) = item else {
            return;
        };
        let JSXAttributeName::Identifier(name) = &attribute.name else {
            continue;
        };
        let name = name.name.as_str();
        if name == "spellcheck" {
            candidate = Some(&**attribute);
        } else if name.eq_ignore_ascii_case("type") {
            if kind.is_some() {
                return;
            }
            kind = Some(&**attribute);
        } else if name.eq_ignore_ascii_case("readonly")
            || name.eq_ignore_ascii_case("disabled")
            || name.eq_ignore_ascii_case("contenteditable")
        {
            // A field the user cannot edit: its spelling is not checked either way.
            return;
        }
    }
    let Some(attribute) = candidate else {
        return;
    };
    // An `<input>` with no `type`, or one constant text type (compared ASCII
    // case-insensitively, as HTML does): a `<textarea>` takes none.
    if tag == "input"
        && let Some(kind) = kind
    {
        let Some(value) = kind.value.as_ref() else {
            return;
        };
        let Value::Known(Const::String(kind)) = cx.attribute_value(value) else {
            return;
        };
        if !SPELLCHECKED_INPUTS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(&kind))
        {
            return;
        }
    }
    if written(cx, attribute, false) != Some(Written::Const(false)) {
        return;
    }
    // A host whose browser checks no spelling (a VS Code webview) shows nothing either way.
    if cx.render_config().spell_checker == Known::Known(false) {
        return;
    }
    if !host_decides(cx, tag, attribute.span) {
        return;
    }
    if !kept_everywhere(
        cx,
        element,
        "spellcheck",
        attribute.span,
        Written::Const(false),
        true,
        None,
    ) {
        return;
    }
    let diagnostic = cx.diagnostic(
        attribute.span,
        "`false` on `spellcheck` renders no `spellcheck` attribute, so the field's spelling is checked as its ancestors or the browser's default say (on for a text field), not turned off; write `spellcheck=\"false\"`.".to_owned(),
        Vec::new(),
    );
    cx.report_where_accepted(&REJECTED, attribute.span, diagnostic);
}

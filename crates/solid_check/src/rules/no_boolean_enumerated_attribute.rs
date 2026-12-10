//! `solid/no-boolean-enumerated-attribute`: a boolean written to `autocorrect`, `spellcheck`
//! on a text field or an ARIA state, enumerated attributes whose keywords are `"true"` and
//! `"false"` (`"on"`/`"off"`), where what Solid 2.0.4 prints for the boolean is not the keyword
//! it names and the state it leaves is observable (eslint-plugin-solid's rule of the same name,
//! narrowed to what the facts prove).
//!
//! Solid writes a boolean to an attribute as `setAttribute` does on the client and
//! `ssrAttribute` on the server (`effective::print`: `true` prints `""`, `false` removes the
//! attribute).
//!
//! **`draggable` is not reported** (owner, 2026-12-10). A boolean there leaves the element in
//! its `auto` state, but whether that state is observable is whether a press on the element
//! starts a drag: the page's styles and layout decide it (`pointer-events`, `display`, an
//! overlay, a cancelling listener, an image that does not load), which no static fact here
//! reads. A browser-backed check may revisit it.
//!
//! # What the facts decide
//!
//! - **The element is an HTML element** in every parse: its tag leaves foreign content for
//!   HTML wherever it is written (`solid_plan::breaks_out`, the tree builder's list) for
//!   `autocorrect`; a native tag in the client's template for the others. Not an SVG or
//!   MathML element, a custom element, a component, nor a universal renderer's tag
//!   (`universal_tag`, `RenderConfig::dom_tag`).
//! - **The value is the boolean**: the constants (`CheckCx::attribute_value`) know it as one
//!   value, `Value::Known(Const::Bool(..))`, or the attribute is bare. A choice of values
//!   (`Value::OneOf`) is not proof that the boolean is ever written, nor a fold that holds only
//!   while the realm's built-ins are intact (`Values::relies_on_builtins`).
//! - **The element is built**: it is in its template's tree as a fresh client builds it
//!   (`Render::built_where_placed`). Not where the parser drops or replaces it (`<select>`, an
//!   `<option>` a `select` may be open around, an ancestor's `innerHTML`, `<template>`,
//!   `<noscript>`, a family with an HTML element in foreign content, a client property that
//!   may replace children). An ancestor's `ref` or spread is read as the render facts'
//!   `placed_unless_refs`, where the rule proves it writes nothing: a `ref` that only keeps
//!   the element (no code may write the sinks: `CheckCx::outside_writers`) and a closed spread
//!   (`CheckCx::spreads_closed`: keys the module spells, each a plain attribute's, primitive
//!   values, no user code run to evaluate it).
//! - **The attribute is what the element keeps**, in each web mode (DOM, hydratable DOM, SSR,
//!   hydratable SSR): the mode emits the element (`Render::emitted`), and the sink's writers
//!   (`Render::writers`) decide this attribute with no reason that anything else on the
//!   element writes it (a spread, a ref, another spelling, a custom element, a family the
//!   parser may rebuild). The element's own `ref` is a writer unless it only keeps the element
//!   (`CheckCx::outside_writers`), and its spread unless closed. Raw server HTML elsewhere
//!   in the module (`MARKUP_RAW`) is no such reason: an element built from its start tag holds
//!   the attributes the tag writes.
//! - **What a hydrating client adopts**: where the project may hydrate (neither
//!   `hydratable: false` nor `serverRender: false`), the client adopts whatever element the
//!   server printed at that place. There the element's JSX must run whenever its function
//!   runs, in the client's build and the server's (`CheckCx::reach`: `Run::Runs` in both),
//!   and no module of the program branches on the build (`ProgramScan::builds_agree`:
//!   `isServer`, `import.meta.env.SSR`, `typeof window`, an import of a package not Solid's
//!   own, a module the scan does not read, ...); with no root read, silent. Where the host
//!   attests one build, the client's (`serverRender: false`), only that build runs it.
//! - **What it prints**: `effective::print`'s attribute row, in that mode: `""` for `true`,
//!   absent for `false`.
//! - **TypeScript**: Solid 2.0.4's JSX types reject a boolean on most of these attributes;
//!   every value goes through the gate (`report_where_accepted`): reported in a file
//!   TypeScript does not check, and in a checked one only where the type layer says
//!   TypeScript reports none of [`REJECTED`] in the attribute.
//! - **The root's facts**: with no root read (`CheckCx::program_facts` none: a bare
//!   `transform` or `check` without `projectRoot`), nothing is reported unless the host itself
//!   compiles the module with Solid's transform (`Host::compiles`), and `spellcheck` and the
//!   ARIA states, which need the page, are silent.
//! - **Where the element is mounted** (`spellcheck`, ARIA; review 4 B2): an ancestor decides
//!   what the attribute shows (`spellcheck` is inherited; under `aria-hidden="true"`, `hidden`
//!   or `inert` no state is exposed at all). Reported only where every element around it up to
//!   the page is known (`CheckCx::mounted_marks`): the module renders it, through components it
//!   owns and does not export, each used only as a JSX tag, up to its own `render`/`hydrate`
//!   call into a mount point a page under the root holds (`document.getElementById("root")`,
//!   `document.body`); no element on the way writes the mark (an attribute that may, a spread
//!   that is not closed, a `ref` no fact answers), nor does the element itself (`hidden`,
//!   `inert`); no other component stands around it (it renders its children where it
//!   chooses) but Solid's control flow (`Show`, `For`, ...), which inserts them in place;
//!   no page under the root writes the mark on any element, and no module writes it through
//!   the DOM (`ProgramScan::marks`: `el.hidden = …`, `setAttribute("aria-hidden", …)`). An
//!   exported component, rendered by another module, is not followed: silent.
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
//! `&&`/`||` of such: syntax alone, each converts its result) prints `""` or nothing, never a
//! keyword: on an ARIA state, `true` is never written. Reported on the elements each state is
//! checked on, with the same facts, both printed values checked. Not `??`, a conditional, a
//! call, nor a type's word.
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
//! the constants know as one token, or with none a `<button>`'s implicit role, and the element
//! keeps that `role` (no spread, ref or other writer of it), where the element is exposed (above,
//! "Where the element is mounted"). A custom element (its own code may read the state) and a
//! component are not checked.
//!
//! # `spellcheck`
//!
//! `false` on a text field, an `<input>` with no `type` or a constant `text`/`search`/`url`
//! one, or a `<textarea>`, neither always `readonly` nor always `disabled`; or on an editing
//! host, an HTML element whose constant `contenteditable` is bare, `""`, `"true"` or
//! `"plaintext-only"`: removed, the field's spelling is checked as its ancestors' `spellcheck`
//! or, with none, the browser's default for a text field (on) says, not off. `true` prints
//! `""`, the true state. Reported where no element around it up to the page writes
//! `spellcheck` or hides it (above, "Where the element is mounted"). Silent where the host's
//! browser checks no spelling (`RenderConfig::spell_checker` known `false`: the project says
//! so, or its manifests make it a VS Code extension, whose webviews wire no spell checker:
//! microsoft/vscode#214367), and with no root read.
//!
//! # Not reported
//!
//! `draggable` (above). The other attributes the plugin names (`contenteditable`,
//! `translate`, `writingsuggestions`, `spellcheck` but on a text field, and `autocorrect` on
//! an inheriting element): `true` prints `""`, the true state's empty value default, and a
//! removed one inherits from an ancestor or a form owner, which no fact here decides (sol-pr22
//! P2). An element in an SVG or MathML parent, a value the constants do not know and no
//! operator makes a boolean.
//!
//! # Cost
//!
//! One pass over the element's attributes; for a candidate, the mode facts' lookup and, per
//! mode, hash lookups for the sinks' writers. Linear in the element. `spellcheck`: one walk of
//! a module whose text names it. The mount positions (`spellcheck`, ARIA): one walk of the
//! module on first use, a lookup per candidate after.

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
use solid_semantic::host::{Build, Known};
use solid_semantic::modes::{Run, Why};
use solid_semantic::program::flags;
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
/// "Text, Search" and URL states, which its spelling checking lists; Chromium reports a URL
/// field's spelling state on), with no `type` the Text state. Not the Email state, which HTML
/// lists too, whose checking no browser was seen to do.
const SPELLCHECKED_INPUTS: [&str; 3] = ["text", "search", "url"];

impl Check for NoBooleanEnumeratedAttribute {
    fn rule(&self) -> &'static str {
        "solid/no-boolean-enumerated-attribute"
    }

    fn description(&self) -> &'static str {
        "a boolean written to `spellcheck`, `autocorrect` or an ARIA state, which Solid prints as `\"\"` or nothing: not the keyword the boolean names"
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
/// `autocorrect`). Not `draggable`: whether its state is observable needs the page's styles
/// and layout (whether a press reaches the element and starts a drag), which no fact here
/// reads (owner, 2026-12-10).
const ENUMERATED: [&str; 1] = ["autocorrect"];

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

/// Whether Solid 2.0.4 always renders `attribute` (a boolean attribute such as `disabled`):
/// written without a value, or every value the facts know of it is one it prints (anything but
/// `false`, `null` and `undefined`, which remove it). A value they do not know may be absent.
fn always_present(cx: &CheckCx<'_, '_>, attribute: &JSXAttribute<'_>) -> bool {
    let Some(value) = attribute.value.as_ref() else {
        return true;
    };
    let printed =
        |value: &Const| !matches!(value, Const::Bool(false) | Const::Null | Const::Undefined);
    match cx.attribute_value(value) {
        Value::Known(known) => printed(&known),
        Value::OneOf(values) => values.iter().all(printed),
        _ => false,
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
    let Some(value) = written(cx, attribute, false) else {
        return;
    };
    // `""` is `autocorrect`'s empty value default, On, as `true` means. With no attribute, an
    // element that does not inherit it from a form owner is On ("used autocorrection state",
    // whose first step, Off for some `<input>` types, is an inheriting element's).
    let reported = value == Written::Const(false) && !AUTOCORRECT_INHERITING.contains(&tag);
    if !reported {
        return;
    }
    // Base's report (main's facts, unchanged: review 6's base floor), else this branch's
    // wider one, on its proofs.
    if !base_kept(cx, element, tag, name, attribute)
        && !(host_decides(cx, tag, attribute.span)
            && kept_everywhere(cx, element, name, attribute.span, value, false, None))
    {
        return;
    }
    let diagnostic = cx.diagnostic(
        attribute.span,
        "`false` on `autocorrect` renders no `autocorrect` attribute, which leaves autocorrection on; write `autocorrect=\"off\"`.".to_owned(),
        Vec::new(),
    );
    cx.report_where_accepted(&REJECTED, attribute.span, diagnostic);
}

/// Base's (main's) `autocorrect={false}` report, its facts as main read them (review 6's base
/// floor: a fact this branch adds withholds no report base makes): a DOM tag of the renderer, a
/// host that says nothing hydrates, a build that may run the attribute, and in every web mode
/// the attribute the element keeps in its sink, with no reason that anything else writes it
/// (but raw server HTML elsewhere, and the hydrating client's adoption), printing nothing.
fn base_kept(
    cx: &mut CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    tag: &str,
    name: &str,
    attribute: &JSXAttribute<'_>,
) -> bool {
    if cx.options.universal_tag(tag) || cx.render_config().dom_tag(tag) == Some(false) {
        return false;
    }
    let config = cx.render_config();
    if config.hydratable.known() != Some(&false) && config.server_render.known() != Some(&false) {
        return false;
    }
    let reach = cx.reach(attribute.span);
    if reach.client.possible() != Some(true) && reach.server.possible() != Some(true) {
        return false;
    }
    let Some(render) = cx.render() else {
        return false;
    };
    let node = element.node_id();
    if render.built_where_placed(node, Mode::Dom) != Some(true) {
        return false;
    }
    let sink = Sink::Attribute(name.to_owned());
    let constant = Value::Known(Const::Bool(false));
    MODES.into_iter().all(|mode| {
        if mode != Mode::DomHydratable && render.emitted(node, mode) != Some(true) {
            return false;
        }
        let (Some(effective), Some(writers)) =
            (render.effective(node, mode), render.writers(node, mode))
        else {
            return false;
        };
        let writers = writers.of(&sink);
        let reasons = writers.reasons.without(Reasons::MARKUP_RAW);
        let reasons = if mode == Mode::DomHydratable {
            reasons.without(Reasons::ADOPTED)
        } else {
            reasons
        };
        reasons.is_empty()
            && writers.winner.is_some_and(|index| {
                effective
                    .attributes
                    .get(index)
                    .is_some_and(|written| written.span == attribute.span)
            })
            && print(&sink, mode, &constant) == Printed::Absent
    })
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
    // Exposed: neither the element nor anything around it up to the page hides the subtree
    // (`aria-hidden`, `hidden`, `inert`), where the module proves where it is mounted
    // (`CheckCx::mounted_marks`, review 4 B2: an ancestor's `aria-hidden="true"` exposes no
    // state below it, in the same JSX, a parent component or the page).
    if !exposed(cx, element, &[name], flags::HIDES) {
        return;
    }
    let role_span = role_attribute(element).map(|attribute| attribute.span);
    // The implicit role (`<button>`) is an HTML element's.
    let html = !roles.is_empty() && role_span.is_none();
    let role = (!roles.is_empty()).then_some(("role", role_span));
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

/// The host facts every report rests on: a DOM tag of the renderer, Solid's JSX, and a build
/// that may render it. Where the client may hydrate (neither `hydratable` nor `server_render` known
/// `false`), it adopts the element the server printed at the same place, which may be another
/// branch's (`props.hydrating ? <div draggable /> : <div draggable="true" />`, sol-pr22-r2
/// B1): there only where the element's JSX runs whenever its function does, in the client's
/// build and the server's (`Run::Runs`: no condition, no component between them), so the
/// server, rendering that function, prints this element, as the client would (every mode is
/// `kept_everywhere`'s). That the server renders the same functions at the same places as the
/// client is hydration's own premise: a tree that differs above is a mismatch of its own.
fn host_decides(cx: &mut CheckCx<'_, '_>, tag: &str, span: Span) -> bool {
    if cx.options.universal_tag(tag) || cx.render_config().dom_tag(tag) == Some(false) {
        return false;
    }
    // The root's facts: whether another JSX runtime owns the module's package (and the rest
    // of the program, below) are unknown where the host read no root, unless the host itself
    // compiles the module with Solid's transform.
    let facts = cx.program_facts();
    if facts.is_none() && !cx.options.host.compiles {
        return false;
    }
    // Solid's transform compiles the JSX (`Calls::solid_jsx`): no `@jsx…` pragma naming
    // another runtime, no package of React's or Preact's (`CheckCx::jsx_elsewhere`), whose
    // transform prints a boolean as `"true"`/`"false"`.
    if !cx.calls().solid_jsx() || cx.jsx_elsewhere() {
        return false;
    }
    let config = cx.render_config();
    let hydrates =
        config.hydratable.known() != Some(&false) && config.server_render.known() != Some(&false);
    let reach = cx.reach(span);
    if hydrates {
        // The client adopts the element the server printed at the same place: this JSX's only
        // where no module of the program renders another tree per build (`isServer`,
        // `import.meta.env.SSR`, `typeof window`, ...: `ProgramScan::builds_agree`, read from
        // the root; review-a B1, `isServer ? Server : Client`).
        return facts.is_some_and(|facts| facts.builds_agree)
            && reach.client == Run::Runs
            && reach.server == Run::Runs;
    }
    // One build, the client's (`RenderConfig::module_build`: no server render): a condition
    // that may depend on the build through state the facts do not follow (`Why::Entangled`, a
    // component's in such a module) is runtime data of that build, as `Why::Data` is (no
    // bundler folds a condition read through state; a state the environment leaves constant
    // there is a constant the facts do not fold, as any signal never written is).
    if config.module_build() == Ok(Build::Client) {
        return matches!(
            reach.client,
            Run::Runs | Run::Unknown(Why::Data(_) | Why::Entangled(_) | Why::Component { .. })
        );
    }
    reach.client.possible() == Some(true) || reach.server.possible() == Some(true)
}

/// Whether no mark of `marks` ([`flags::SPELLCHECK`], [`flags::HIDES`]) is written on
/// `element` (but by its attributes named in `except`) or on anything around it up to the
/// page: the module proves where it is mounted and every element on the way
/// (`CheckCx::mounted_marks`).
fn exposed(cx: &CheckCx<'_, '_>, element: &JSXElement<'_>, except: &[&str], marks: u8) -> bool {
    cx.element_marks(element, except) & marks == 0
        && cx
            .mounted_marks(element)
            .is_some_and(|around| around & marks == 0)
}

/// Whether, in every web mode, the mode emits the element, the attribute at `span` is what the
/// element leaves in its `name` sink with nothing else on it that may write there, and it
/// prints each boolean `value` may be as that boolean's text (`""` for `true`, nothing for
/// `false`). With `html`, the element is an HTML one in each mode; with `other`, that sink of
/// the element (`role`, `contenteditable`) is the one attribute's at its span (or, `None`, no
/// attribute's) too.
fn kept_everywhere(
    cx: &CheckCx<'_, '_>,
    element: &JSXElement<'_>,
    name: &str,
    span: Span,
    value: Written,
    html: bool,
    other: Option<(&str, Option<Span>)>,
) -> bool {
    let Some(render) = cx.render() else {
        return false;
    };
    // Code outside the element (its own `ref`, a parent's through `firstElementChild`, a query
    // in `onSettled`, a page's script) may write its attributes after Solid does, `role` too:
    // only where the program scan proves no code writes either name and none may reach an
    // element by other means (`CheckCx::outside_writers`; review 6's directive).
    let outside = cx.outside_writers();
    if outside.writes(name) || other.is_some_and(|(other, _)| outside.writes(other)) {
        return false;
    }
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
    // An ancestor's `ref` changes nothing of what is inserted below it where no code may
    // replace or move a subtree (`Outside::any`: `innerHTML`, `append`, ... are its).
    // So does a spread of the element or of an ancestor whose keys the module spells, each
    // an attribute's (`CheckCx::spreads_closed`, `CheckCx::spreads_around_closed`: no
    // content, no `outerHTML`).
    if render.built_where_placed(node, Mode::Dom) != Some(true)
        && !(render.placed_unless_refs(node, Mode::Dom) == Some(true)
            && !outside.any()
            && cx.spreads_closed(element, &[])
            && cx.spreads_around_closed(element.span))
    {
        return false;
    }
    let sink = Sink::Attribute(name.to_owned());
    // Only a static `contenteditable` (an editing host's, `editing_host`) is read in any case.
    let cased = other.is_some_and(|(name, _)| name == "contenteditable");
    let other = other.map(|(name, span)| (Sink::Attribute(name.to_owned()), span));
    // A client `ref` runs user code with the element after its attributes are written
    // (`REF_MAY_WRITE`): its code is the program's, which writes neither sink (above).
    let refs_inert = true;
    // Closed spreads (`CheckCx::spreads_closed`) write no sink read here and hold no `ref`.
    let spreads_closed = cx.spreads_closed(
        element,
        &[
            name,
            other.as_ref().map_or("", |(other, _)| match other {
                Sink::Attribute(other) => other.as_str(),
                _ => "",
            }),
        ],
    );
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
        // `cased`: a spelling of the sink in another case alone (`ALIAS`) writes the same
        // attribute: static markup on an HTML element, whose name the parser lowercases.
        let settled = |sink: &Sink, span: Option<Span>, cased: bool| {
            let writers = writers.of(sink);
            let reasons = writers.reasons.without(Reasons::MARKUP_RAW);
            let reasons = match (&sink, writers.winner) {
                (Sink::Attribute(name), Some(index))
                    if cased
                        && effective
                            .attributes
                            .get(index)
                            .is_some_and(|written| written.name.eq_ignore_ascii_case(name)) =>
                {
                    reasons.without(Reasons::ALIAS)
                }
                _ => reasons,
            };
            let reasons = if refs_inert {
                reasons.without(Reasons::REF_MAY_WRITE)
            } else {
                reasons
            };
            let reasons = if spreads_closed {
                reasons
                    .without(Reasons::SPREAD_BEFORE)
                    .without(Reasons::SPREAD_AFTER)
            } else {
                reasons
            };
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
        if !settled(&sink, Some(span), false) {
            return false;
        }
        if other
            .as_ref()
            .is_some_and(|(other, span)| !settled(other, *span, cased && html))
        {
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
/// counts the JSX elements around each one that write `spellcheck` or spread other than a closed
/// spread (`CheckCx::spreads_closed`; `spellcheck` is inherited by the
/// field): silent within any.
struct Spellcheck<'x, 'c, 'a> {
    cx: &'x mut CheckCx<'c, 'a>,
    /// The JSX elements around the current one that may write `spellcheck`.
    around: usize,
}

impl<'a> Visit<'a> for Spellcheck<'_, '_, 'a> {
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        solid_kernel::work::tick();
        // A spread whose keys the module spells, none `spellcheck` (`CheckCx::spreads_closed`), writes
        // no `spellcheck`.
        let spreads_closed = self.cx.spreads_closed(element, &["spellcheck"]);
        let writes = element
            .opening_element
            .attributes
            .iter()
            .any(|item| match item {
                JSXAttributeItem::SpreadAttribute(_) => !spreads_closed,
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

/// Whether a `contenteditable` attribute, in any case, makes its element an editing host as
/// static markup: bare (`""`), or a string literal `""`, `"true"` or `"plaintext-only"` (ASCII
/// case-insensitive, as HTML reads the keyword). Not an expression, which Solid may write as
/// the `contentEditable` property.
fn editing_host(attribute: &JSXAttribute<'_>) -> bool {
    match &attribute.value {
        None => true,
        // No character reference: the text is the value.
        Some(JSXAttributeValue::StringLiteral(text)) => text.value.as_str().is_some_and(|text| {
            !text.contains('&')
                && (text.is_empty()
                    || text.eq_ignore_ascii_case("true")
                    || text.eq_ignore_ascii_case("plaintext-only"))
        }),
        _ => false,
    }
}

fn spellcheck(cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
    let opening = &element.opening_element;
    let JSXElementName::Identifier(tag) = &opening.name else {
        return;
    };
    let tag = tag.name.as_str();
    // A text field, or an editing host: an HTML element (no custom one, no void one) whose
    // constant `contenteditable` makes it editable.
    let field = tag == "input" || tag == "textarea";
    if !field
        && (!tag
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
            || solid_html::is_void_element(tag))
    {
        return;
    }
    let mut candidate = None;
    let mut kind = None;
    let mut editable = None;
    // A spread whose keys the module spells, none of which this reads
    // (`CheckCx::spreads_closed`), adds nothing read here.
    if !cx.spreads_closed(element, &["spellcheck", "contenteditable"]) {
        return;
    }
    for item in &opening.attributes {
        let JSXAttributeItem::Attribute(attribute) = item else {
            continue;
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
        } else if name.eq_ignore_ascii_case("readonly") || name.eq_ignore_ascii_case("disabled") {
            // A field the user can never edit: its spelling is not checked either way. One
            // whose value may be absent (a value the facts do not know, `false`, `null`,
            // `undefined`) is edited in that state.
            if always_present(cx, attribute) {
                return;
            }
        } else if name.eq_ignore_ascii_case("contenteditable") {
            if field || editable.is_some() || !editing_host(attribute) {
                return;
            }
            editable = Some(&**attribute);
        }
    }
    let Some(attribute) = candidate else {
        return;
    };
    if !field && editable.is_none() {
        return;
    }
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
    // A host whose browser checks no spelling (a VS Code webview) shows nothing either way;
    // where the host read no root, whether the manifests make it one is unknown.
    if cx.render_config().spell_checker == Known::Known(false)
        || (cx.program_facts().is_none() && cx.render_config().spell_checker.known().is_none())
    {
        return;
    }
    if !host_decides(cx, tag, attribute.span) {
        return;
    }
    // No element around it up to the page writes `spellcheck` (inherited) or hides it, where
    // the module proves where it is mounted (`CheckCx::mounted_marks`, review 4 B2: a parent
    // component's `spellcheck="false"`, the page's `<body spellcheck="false">`).
    if !exposed(
        cx,
        element,
        &["spellcheck"],
        flags::SPELLCHECK | flags::HIDES,
    ) {
        return;
    }
    if !kept_everywhere(
        cx,
        element,
        "spellcheck",
        attribute.span,
        Written::Const(false),
        true,
        editable.map(|editable| ("contenteditable", Some(editable.span))),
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

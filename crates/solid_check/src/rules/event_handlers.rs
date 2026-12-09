//! `solid/event-handlers`: an attribute on a native element that is named like an event handler
//! but that Solid 2 does not bind as one, or binds to an event no browser fires
//! (eslint-plugin-solid's rule of the same name, its Solid 2 behavior: "only camelCase `onClick`
//! is an event handler; lowercase forms are literal attributes").
//!
//! Decided from the compiler's own event rule and the runtime's (`solid_semantic::events`): a
//! name with an upper-case third letter is a listener for `name[2..]` lowercased, whether the
//! compiler binds it or a spread hands it to the runtime; any other name is written as an
//! attribute. Reported, on a native element the DOM or SSR output lays out (not a component's
//! props, not a universal renderer's element: neither under the compile's `universal` option
//! nor where the host's `render.generate` is `"universal"` or a `{ dynamic }` list without the
//! tag, whose renderer receives the props as written; and, the output mode unknown, not on a
//! lower-case name without a dash that no HTML, SVG or MathML element has, as `<mesh>`):
//!
//! - **A function written as an attribute**: `onclick={() => ...}` (a lower-case third letter),
//!   the value a function or Solid's bound `[handler, data]` form of one, by the tree and the
//!   value origins, the name an event Solid's JSX types declare (`onclick`, `oninput`) or a
//!   React spelling (`ondoubleclick`, `onclickcapture`). Solid writes its source text as the
//!   attribute (`setAttribute(el, "onclick", fn)`, the server's HTML too): it never runs (2.0.4's
//!   dev build warns at run time, `lowercaseEventAttribute`; this is its static counterpart).
//!   Fix: the declared spelling (`onClick`), unless the element already has it. A name that
//!   merely starts with `on` (`once`, `only`, `onfoobar`) is no event Solid's types declare, but
//!   the function is still written as its text (eslint-plugin-solid's invalid #1 and #18, proven
//!   on Solid 2.0.4: the attribute holds the arrow's source, a dispatched `foobar` runs nothing):
//!   reported with no fix, but on a custom element (whose code may read it as a property).
//! - **React's spellings**: `onDoubleClick` (Solid listens for `doubleclick`; the DOM's event is
//!   `dblclick`: fix `onDblClick`) and `on<Event>Capture` (Solid listens for `clickcapture`; no
//!   capture-phase prop exists in Solid 2: no fix, a `ref` that calls `addEventListener` with
//!   `true` is the replacement), on a native element that is no custom element (one may fire
//!   such an event itself). The value is a handler or a read the compiler never folds (a member,
//!   a call): a constant is written as an attribute, not bound.
//! - **A constant bound as a listener**: on an element with a spread, every attribute reaches
//!   the runtime as a prop, and its event rule binds `onClick="code"` (a non-empty string, a
//!   non-zero number, `true`) as a listener, which throws when the event comes (or when it is
//!   added). Without a spread the compiler writes the same constant into the template as the
//!   attribute `onclick` (an inline handler), as `onclick="code"` would: not reported. A later
//!   object literal spread setting the name replaces the constant: not reported; a later spread
//!   the rule cannot see may (the message says so). Fix: the lower-case name, the attribute.
//!
//! **Fixes** only where the rename keeps the author's handler (review of #14): the name is a
//! declared event or a React spelling; the element has no spread other than object literals
//! (`{...props}` may carry the handler itself, which a rename would replace or run alongside);
//! and the event is not an SVG animation's (`begin`/`end`/`repeat`: Solid binds `onEnd` to
//! `end`, the browser fires `endEvent`, so no handler prop works: a `ref` does). Elsewhere the
//! case is reported without a fix.
//!
//! **Never duplicating TypeScript** (D12, `TypeScope`): with Solid's JSX types every one of these
//! attributes is TypeScript's error in a file it checks (`onclick` and `onDoubleClick` are not
//! declared; `onClick` does not accept a string), so attributes are looked at only in a file
//! TypeScript does not check (`TypeScope::Unchecked`: a file with `// @ts-nocheck`, as
//! TypeScript reads the pragmas, or JavaScript with no pragma that the host knows no checking
//! program holds); a file whose coverage the host cannot tell is read as checked. An object
//! literal spread on the element (`{...{ onclick: fn }}`) is
//! looked at in every file for the names TypeScript does not check there (it checks a spread's
//! declared props only: `onclick`, `onDoubleClick`, an undeclared `onFoo="code"`), and in a file
//! it does not check for all of them.
//!
//! Server-only code is left out centrally (`CheckCx::report` and `CheckCx::ask`).
//!
//! Not reported: `on:click`/`oncapture:click` (the compiler's error: removed in Solid 2); a
//! lower-case name whose value is not known to be a function (a prop, an import, a call's
//! result: it may hold the inline handler's code, which the attribute runs); a component's
//! attributes; the plugin's `onClick="code"` without a spread (the same inline handler as
//! `onclick="code"`).

use oxc_ast::ast::*;
use rustc_hash::FxHashMap;
use solid_kernel::{Edit, Span, Suggestion};
use solid_semantic::events::{
    self, AttributePath, Binding, ReactSpelling, Value, attribute_path, binding,
    is_lowercase_handler_name, react_spelling,
};

use crate::types::{Ask, Question, TypeScope};
use crate::{Check, CheckCx, Needs, Visits};

pub struct EventHandlers;

/// The rule's registration (`build.rs` collects it): its presets' levels and options.
pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&EventHandlers, crate::Presets::split(1, 2));

impl Check for EventHandlers {
    fn rule(&self) -> &'static str {
        "solid/event-handlers"
    }

    fn description(&self) -> &'static str {
        "An attribute named like an event handler that Solid 2 does not bind as one (`onclick`), or binds to an event no browser fires (`onDoubleClick`, `onClickCapture`)"
    }

    fn needs(&self) -> Needs {
        Needs::JSX | Needs::TYPES | Needs::COVERAGE
    }

    fn visits(&self) -> Visits {
        Visits {
            jsx_elements: true,
            ..Visits::default()
        }
    }

    fn jsx_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXOpeningElement<'_>) {
        let JSXElementName::Identifier(tag) = &element.name else {
            return;
        };
        if cx.options.universal_tag(&tag.name) {
            return;
        }
        // Cheap first: an element with no `on` name and no object literal spread.
        let candidate = element.attributes.iter().any(|item| match item {
            JSXAttributeItem::Attribute(attribute) => match &attribute.name {
                JSXAttributeName::Identifier(name) => name.name.starts_with("on"),
                JSXAttributeName::NamespacedName(_) => false,
            },
            JSXAttributeItem::SpreadAttribute(spread) => matches!(
                crate::rules::unwrap_ts(&spread.argument),
                Expression::ObjectExpression(_)
            ),
        });
        if !candidate {
            return;
        }
        // A universal renderer's element (the host's `render.generate`: `"universal"`, a tag
        // `{ dynamic }` does not list, or, the mode unknown, a name no HTML, SVG or MathML
        // element has, as `mesh`): its `createElement` receives the props as written. No
        // attribute, no browser event: the DOM's advice, and a rename, would be wrong there.
        if cx.render_config().may_be_universal(&tag.name) {
            return;
        }
        // Unknown is read as checked: only what TypeScript would not report. What the file
        // decides alone first (its pragma, its dialect); JavaScript with no pragma is read as
        // unchecked until the element has a finding, and the host's answer (it may cost a
        // search of the workspace's configs) is asked only then (below).
        let known = cx.file_type_scope().map(TypeScope::may_be_checked);
        let mut checked = known.unwrap_or(false);
        // In a file TypeScript checks, an element whose one spread is `any` has none of its
        // attributes checked: those cases are asked about (a gate), never reported unasked.
        let mut gate = if checked { any_spread(element) } else { None };
        // A checked file with no such spread: only an object literal spread's props are left.
        if checked
            && gate.is_none()
            && !element.attributes.iter().any(|item| {
                matches!(item, JSXAttributeItem::SpreadAttribute(spread)
                    if matches!(crate::rules::unwrap_ts(&spread.argument), Expression::ObjectExpression(_)))
            })
        {
            return;
        }
        let custom = tag.name.contains('-')
            || element.attributes.iter().any(|item| {
                matches!(item, JSXAttributeItem::Attribute(attribute) if attribute.is_identifier("is"))
            });
        let element_cx = Element {
            tag: tag.name.as_str(),
            custom,
            path: attribute_path(element),
            attributes: &element.attributes,
            opaque_spread: element.attributes.iter().rposition(is_opaque_spread),
            names: std::cell::OnceCell::new(),
            set_by_spreads: std::cell::OnceCell::new(),
            last_writers: std::cell::OnceCell::new(),
        };
        let mut found = Vec::new();
        for (index, item) in element.attributes.iter().enumerate() {
            solid_kernel::work::tick();
            match item {
                JSXAttributeItem::Attribute(attribute) => {
                    let JSXAttributeName::Identifier(name) = &attribute.name else {
                        continue;
                    };
                    if !name.name.starts_with("on") || (checked && gate.is_none()) {
                        continue;
                    }
                    let value = Value::of_attribute(
                        attribute.value.as_ref(),
                        &cx.facts.scoping,
                        cx.origins(),
                    );
                    let never_folded = match &attribute.value {
                        Some(JSXAttributeValue::ExpressionContainer(container)) => container
                            .expression
                            .as_expression()
                            .is_some_and(never_folded),
                        _ => false,
                    };
                    found.push(Found {
                        name: name.name.as_str(),
                        key: Key::Attribute(name.span),
                        value,
                        never_folded,
                        span: attribute.span,
                        index,
                        spread_literal: false,
                    });
                }
                JSXAttributeItem::SpreadAttribute(spread) => {
                    let Expression::ObjectExpression(object) =
                        crate::rules::unwrap_ts(&spread.argument)
                    else {
                        continue;
                    };
                    for property in &object.properties {
                        // `onClick() {}` is a function value; an accessor is not a handler.
                        let (key, shorthand, value, never, span) = match property {
                            ObjectPropertyKind::ObjectProperty(property) => (
                                &property.key,
                                property.shorthand,
                                Value::of(&property.value, &cx.facts.scoping, cx.origins()),
                                never_folded(&property.value),
                                property.span,
                            ),
                            ObjectPropertyKind::MethodProperty(method)
                                if method.kind == ObjectMethodKind::Method =>
                            {
                                (&method.key, false, Value::Function, false, method.span)
                            }
                            ObjectPropertyKind::MethodProperty(_)
                            | ObjectPropertyKind::SpreadProperty(_) => continue,
                        };
                        let Some(name) = crate::rules::static_key(key) else {
                            continue;
                        };
                        if !name.starts_with("on") {
                            continue;
                        }
                        let key = match key {
                            PropertyKey::StaticIdentifier(key) if shorthand => {
                                Key::Shorthand(key.span)
                            }
                            PropertyKey::StaticIdentifier(key) => Key::Identifier(key.span),
                            key => Key::String(oxc_span::GetSpan::span(key)),
                        };
                        found.push(Found {
                            name,
                            key,
                            value,
                            never_folded: never,
                            span,
                            index,
                            spread_literal: true,
                        });
                    }
                }
            }
        }
        if known.is_none()
            && found
                .iter()
                .any(|found| finding(&element_cx, found).is_some())
            && cx.type_scope().may_be_checked()
        {
            // Checked (or may be) after all: only what a checked file looks at (above).
            checked = true;
            gate = any_spread(element);
            found.retain(|found| found.spread_literal || gate.is_some());
        }
        let mut findings: Vec<(&Found<'_>, Finding)> = found
            .iter()
            .filter_map(|found| Some((found, finding(&element_cx, found)?)))
            .collect();
        // Two renames to one name (in any spelling) would leave the element with the name
        // twice, and a fix-all applies both: the first handler would be dropped (merge gate
        // B2). Neither is offered; both stay reported.
        let mut targets: FxHashMap<Folded<'_>, u32> = FxHashMap::default();
        for (_, finding) in &findings {
            if let Some(target) = &finding.target {
                *targets.entry(Folded(target)).or_default() += 1;
            }
        }
        let clashing: Vec<bool> = findings
            .iter()
            .map(|(_, finding)| {
                finding
                    .target
                    .as_deref()
                    .is_some_and(|target| targets[&Folded(target)] > 1)
            })
            .collect();
        for ((_, finding), clashing) in findings.iter_mut().zip(clashing) {
            if clashing {
                finding.suggestions.clear();
            }
        }
        for (found, finding) in findings {
            // What TypeScript checks in a file it checks: every attribute, and a spread's
            // declared handler props.
            let typescript = checked && (!found.spread_literal || finding.declared);
            if !typescript {
                cx.report(found.span, finding.message, finding.suggestions);
            } else if let Some(token) = gate {
                let diagnostic = cx.diagnostic(found.span, finding.message, finding.suggestions);
                cx.ask(
                    vec![Question::new(Ask::Any, token)],
                    Some(diagnostic),
                    None,
                    None,
                );
            }
        }
    }
}

/// The token to ask [`Ask::Any`] about: the element's one spread that is no object literal, an
/// identifier (`{...rest}`) or a member (`{...props.rest}`: its name). Several such spreads, or
/// another expression: none (not asked).
fn any_spread(element: &JSXOpeningElement<'_>) -> Option<Span> {
    let mut token = None;
    for item in &element.attributes {
        let JSXAttributeItem::SpreadAttribute(spread) = item else {
            continue;
        };
        let span = match crate::rules::unwrap_ts(&spread.argument) {
            Expression::ObjectExpression(_) => continue,
            Expression::Identifier(identifier) => identifier.span,
            Expression::StaticMemberExpression(member) => member.property.span,
            _ => return None,
        };
        if token.replace(span).is_some() {
            return None;
        }
    }
    token
}

/// Whether `item` is a spread that is no object literal: props the rule cannot see, which may
/// hold any handler.
fn is_opaque_spread(item: &JSXAttributeItem<'_>) -> bool {
    matches!(item, JSXAttributeItem::SpreadAttribute(spread)
        if !matches!(crate::rules::unwrap_ts(&spread.argument), Expression::ObjectExpression(_)))
}

/// The element an attribute is on.
struct Element<'e, 'a> {
    tag: &'e str,
    custom: bool,
    path: AttributePath,
    attributes: &'e [JSXAttributeItem<'a>],
    /// The index of the last spread that is no object literal, if any.
    opaque_spread: Option<usize>,
    /// The names already there, built only for a rename.
    names: std::cell::OnceCell<Names<'e>>,
    /// Per name an object literal spread sets, the index of the last such spread; built only
    /// for a constant on the spread path.
    set_by_spreads: std::cell::OnceCell<FxHashMap<&'e str, usize>>,
    /// Per name (lowercased) the last writer's position (item index, start), and the last
    /// item that may write any name ([`Element::replaced_later`]); built only for a function
    /// on an attribute.
    #[allow(clippy::type_complexity)]
    last_writers: std::cell::OnceCell<(FxHashMap<String, (usize, u32)>, Option<(usize, u32)>)>,
}

impl<'e> Element<'e, '_> {
    fn names(&self) -> &Names<'e> {
        self.names.get_or_init(|| Names::of(self.attributes))
    }

    /// Whether an object literal spread after the item at `index` sets `name`: it replaces the
    /// item's value. One map per element (merge gate B1: not a scan per finding).
    fn set_later(&self, index: usize, name: &str) -> bool {
        self.set_by_spreads
            .get_or_init(|| {
                let mut last = FxHashMap::default();
                for (index, item) in self.attributes.iter().enumerate() {
                    solid_kernel::work::tick();
                    let JSXAttributeItem::SpreadAttribute(spread) = item else {
                        continue;
                    };
                    let Expression::ObjectExpression(object) =
                        crate::rules::unwrap_ts(&spread.argument)
                    else {
                        continue;
                    };
                    for property in &object.properties {
                        if let Some(key) = property.key()
                            && let Some(name) = crate::rules::static_key(key)
                        {
                            last.insert(name, index);
                        }
                    }
                }
                last
            })
            .get(name)
            .is_some_and(|&last| last > index)
    }

    /// Whether anything after the found item may write its name in any case (an HTML
    /// element's attribute names are ASCII case-insensitive; a listener, `onClick`, binds an
    /// event and writes none): a later attribute of that name,
    /// a later property of an object literal spread (in the same spread too), or a later
    /// spread the rule cannot see. The last writer is what the element keeps (the plan's
    /// writer order), so the item's value may never be written (review-a B3:
    /// `{...{ onfoo: fn }} {...{ onfoo: "x" }}`). One map per element.
    fn replaced_later(&self, found: &Found<'_>) -> bool {
        let (last, any) = self.last_writers.get_or_init(|| {
            let mut last: FxHashMap<String, (usize, u32)> = FxHashMap::default();
            let mut any = None;
            for (index, item) in self.attributes.iter().enumerate() {
                solid_kernel::work::tick();
                match item {
                    JSXAttributeItem::Attribute(attribute) => {
                        // A listener (`onClick`) binds an event, never the attribute.
                        if let JSXAttributeName::Identifier(name) = &attribute.name
                            && binding(&name.name) == Binding::Attribute
                        {
                            last.insert(
                                name.name.to_ascii_lowercase(),
                                (index, attribute.span.start),
                            );
                        }
                        // `prop:onclick` writes the handler the attribute sets (`attr:` is
                        // removed in Solid 2: the compile refuses it).
                        if let JSXAttributeName::NamespacedName(name) = &attribute.name
                            && name.namespace.name == "prop"
                        {
                            last.insert(
                                name.name.name.to_ascii_lowercase(),
                                (index, attribute.span.start),
                            );
                        }
                    }
                    JSXAttributeItem::SpreadAttribute(spread) => {
                        let Expression::ObjectExpression(object) =
                            crate::rules::unwrap_ts(&spread.argument)
                        else {
                            any = Some((index, spread.span.start));
                            continue;
                        };
                        for property in &object.properties {
                            let start = oxc_span::GetSpan::span(property).start;
                            match property.key().and_then(crate::rules::static_key) {
                                Some(key) => {
                                    if binding(key) == Binding::Attribute {
                                        last.insert(key.to_ascii_lowercase(), (index, start));
                                    }
                                }
                                None => any = Some((index, start)),
                            }
                        }
                    }
                }
            }
            (last, any)
        });
        let at = (found.index, found.span.start);
        any.is_some_and(|any| any > at)
            || last
                .get(&found.name.to_ascii_lowercase())
                .is_some_and(|&last| last > at)
    }

    /// Whether a rename to the handler for `event` is safe: no spread that may carry the
    /// handler itself (review L3), an event Solid's JSX types declare or a React spelling (a
    /// name merely starting with `on` is no event), and not an SVG animation event, which Solid
    /// binds under a name the browser never fires (`end`, not `endEvent`).
    fn fixable(&self, event: &str) -> bool {
        self.opaque_spread.is_none()
            && !is_animation_event(event)
            && (events::declared_handler(event).is_some() || react_spelling(event).is_some())
    }
}

/// SVG animation events: Solid's JSX types declare `onBegin`/`onEnd`/`onRepeat`, which bind
/// `begin`/`end`/`repeat`; the browser fires `beginEvent`/`endEvent`/`repeatEvent`.
fn is_animation_event(event: &str) -> bool {
    matches!(event, "begin" | "end" | "repeat")
}

/// One attribute, or one property of an object literal spread on the element.
struct Found<'f> {
    name: &'f str,
    key: Key,
    value: Value,
    /// A member read or a call: never a value the compiler folds into the template.
    never_folded: bool,
    span: Span,
    /// The index of the attribute (or the spread holding the property) on the element.
    index: usize,
    /// A property of an object literal spread on the element.
    spread_literal: bool,
}

/// What `found` is reported with.
struct Finding {
    message: String,
    suggestions: Vec<Suggestion>,
    /// A handler name Solid's JSX types declare holding a constant: TypeScript checks it in a
    /// spread's props too.
    declared: bool,
    /// The name a rename would write, whenever one was considered (even if withheld because
    /// the name is already there): two findings meeting on one name offer neither.
    target: Option<String>,
}

/// Where a rename writes.
#[derive(Clone, Copy)]
enum Key {
    /// An attribute's name.
    Attribute(Span),
    /// An object property's identifier key.
    Identifier(Span),
    /// A shorthand property (`{ onclick }`): written out as `name: onclick`.
    Shorthand(Span),
    /// A string key, quotes included.
    String(Span),
}

impl Key {
    fn rename(self, to: &str, from: &str) -> Edit {
        match self {
            Key::Attribute(span) | Key::Identifier(span) => Edit::new(span, to),
            Key::Shorthand(span) => Edit::new(span, format!("{to}: {from}")),
            Key::String(span) => Edit::new(span, crate::rules::quote(to)),
        }
    }
}

/// A name compared as Solid's event rule reads it for a clash: ASCII case folded (`onCLICK`
/// and `onClick` both bind `click`; `onclick` and `ONCLICK` are one HTML attribute).
#[derive(Clone, Copy)]
struct Folded<'n>(&'n str);

impl PartialEq for Folded<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(other.0)
    }
}

impl Eq for Folded<'_> {}

impl std::hash::Hash for Folded<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        for byte in self.0.bytes() {
            state.write_u8(byte.to_ascii_lowercase());
        }
        state.write_u8(0xff);
    }
}

/// The names the element already has (attributes and object literal spread keys), each with
/// how many times it is there in any spelling ([`Folded`]), so a rename never writes one twice
/// (merge gate B1: one map per element, borrowed from the tree).
struct Names<'n>(FxHashMap<Folded<'n>, u32>);

impl<'n> Names<'n> {
    fn of(attributes: &'n [JSXAttributeItem<'_>]) -> Names<'n> {
        let mut names: FxHashMap<Folded<'n>, u32> = FxHashMap::default();
        let mut add = |name: &'n str| *names.entry(Folded(name)).or_default() += 1;
        for item in attributes {
            solid_kernel::work::tick();
            match item {
                JSXAttributeItem::Attribute(attribute) => {
                    if let JSXAttributeName::Identifier(name) = &attribute.name {
                        add(name.name.as_str());
                    }
                }
                JSXAttributeItem::SpreadAttribute(spread) => {
                    if let Expression::ObjectExpression(object) =
                        crate::rules::unwrap_ts(&spread.argument)
                    {
                        for property in &object.properties {
                            if let Some(key) = property.key()
                                && let Some(name) = crate::rules::static_key(key)
                            {
                                add(name);
                            }
                        }
                    }
                }
            }
        }
        Names(names)
    }

    /// Whether renaming `from` (one of the element's names) to `to` meets a name already
    /// there, in any spelling, other than `from` itself.
    fn taken(&self, to: &str, from: &str) -> bool {
        let here = self.0.get(&Folded(to)).copied().unwrap_or(0);
        let own = u32::from(Folded(to) == Folded(from));
        here > own
    }
}

/// A member read or a call (through parentheses and TypeScript's wrappers): the compiler never
/// folds one into the template, so a handler name holding one is bound as a listener.
fn never_folded(expression: &Expression<'_>) -> bool {
    matches!(
        crate::rules::unwrap_ts(expression),
        Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::CallExpression(_)
            | Expression::ChainExpression(_)
    )
}

/// What `found` on `element` is reported with, if it is reported (see the module
/// documentation).
fn finding(element: &Element<'_, '_>, found: &Found<'_>) -> Option<Finding> {
    let name = found.name;
    let tag = element.tag;
    let rename = |to: &str, label: String| -> Vec<Suggestion> {
        if element.names().taken(to, name) {
            return Vec::new();
        }
        vec![Suggestion::new(label, vec![found.key.rename(to, name)])]
    };

    match binding(name) {
        Binding::Attribute => {
            if !is_lowercase_handler_name(name) || !found.value.is_handler() {
                return None;
            }
            // A later writer of the name replaces the function before Solid writes it.
            if element.replaced_later(found) {
                return None;
            }
            let event = name[2..].to_ascii_lowercase();
            let (fixed, advice) = match react_spelling(&event) {
                Some(ReactSpelling::DoubleClick) => {
                    (Some("onDblClick".to_owned()), "Use `onDblClick`".to_owned())
                }
                Some(ReactSpelling::Capture { event: base }) => (
                    None,
                    format!(
                        "Solid 2 has no capture-phase handler prop: add the listener in a `ref` (`el.addEventListener(\"{base}\", handler, true)`)"
                    ),
                ),
                // `once`, `only`, `onfoobar`: no event Solid's types declare, but the function
                // is still written as the attribute's text. No fix (no declared name to write);
                // not on a custom element, whose own code may read it as a property.
                None if events::declared_handler(&event).is_none() => {
                    if element.custom {
                        return None;
                    }
                    (
                        None,
                        "For a listener, write `on` and an upper-case letter (`onFoo`)".to_owned(),
                    )
                }
                None if is_animation_event(&event) => (
                    None,
                    format!(
                        "The browser fires `{event}Event` here, which no handler prop binds: add the listener in a `ref` (`el.addEventListener(\"{event}Event\", handler)`)"
                    ),
                ),
                None => {
                    let fixed = events::handler_name(&event);
                    let advice = format!("Use `{fixed}`");
                    (Some(fixed), advice)
                }
            };
            let fixed = fixed.filter(|_| element.fixable(&event));
            let what = if found.value == Value::Bound {
                "this bound handler"
            } else {
                "this function"
            };
            let message = format!(
                "`{name}` is not an event handler in Solid 2 (only `on` and an upper-case letter is): on <{tag}> Solid writes {what} as the attribute `{name}`, as text, and it never runs. {advice}"
            );
            let suggestions = fixed
                .as_deref()
                .map(|fixed| rename(fixed, format!("Rename `{name}` to `{fixed}`")))
                .unwrap_or_default();
            Some(Finding {
                target: fixed,
                message,
                suggestions,
                declared: false,
            })
        }
        Binding::Listener { event } => {
            // A truthy constant reaching the runtime as a listener: whatever the name.
            if element.path == AttributePath::Spread && found.value == Value::Truthy {
                // A later object literal spread setting the name replaces the constant.
                if element.set_later(found.index, name) {
                    return None;
                }
                let lower = name.to_ascii_lowercase();
                // A later spread the rule cannot see may supply the handler instead.
                let unless = if element.opaque_spread.is_some_and(|last| last > found.index) {
                    format!(" unless the spread after it supplies `{name}`")
                } else {
                    String::new()
                };
                let message = format!(
                    "`{name}` is an event handler: with the spread on <{tag}>, Solid binds this constant as the listener for `{event}`{unless}, and it throws (when the listener is added, or when the event comes). For the inline handler attribute, write `{lower}`"
                );
                let fixable = element.fixable(&event);
                let suggestions = if fixable {
                    rename(&lower, format!("Rename `{name}` to `{lower}`"))
                } else {
                    Vec::new()
                };
                return Some(Finding {
                    target: fixable.then_some(lower),
                    message,
                    suggestions,
                    declared: events::declared_handler(&event).is_some(),
                });
            }
            let spelling = react_spelling(&event)?;
            // A custom element may fire such an event itself.
            if element.custom {
                return None;
            }
            // A constant on the planned path is written as an attribute, not bound.
            if !(element.path == AttributePath::Spread
                || found.value.is_handler()
                || found.never_folded)
            {
                return None;
            }
            // The rename is the author's handler only when the value is one: a string may be
            // the inline handler's code.
            let fixable = found.value.is_handler() && element.fixable(&event);
            let double_click = matches!(spelling, ReactSpelling::DoubleClick);
            let (message, suggestions) = match spelling {
                ReactSpelling::DoubleClick => (
                    format!(
                        "`{name}` is React's name: Solid listens for an event named `doubleclick`, which no browser fires on <{tag}>. The double-click event is `dblclick`: use `onDblClick`"
                    ),
                    if fixable {
                        rename("onDblClick", format!("Rename `{name}` to `onDblClick`"))
                    } else {
                        Vec::new()
                    },
                ),
                ReactSpelling::Capture { event: base } => (
                    format!(
                        "`{name}` is React's capture-phase handler: Solid listens for an event named `{event}`, which no browser fires on <{tag}>. Solid 2 has no capture-phase handler prop: add the listener in a `ref` (`el.addEventListener(\"{base}\", handler, true)`)"
                    ),
                    Vec::new(),
                ),
            };
            Some(Finding {
                target: (fixable && double_click).then(|| "onDblClick".to_owned()),
                message,
                suggestions,
                declared: false,
            })
        }
    }
}

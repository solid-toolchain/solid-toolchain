//! The last writer of a name on a native element, in the order Solid 2.0.4's compiler writes
//! them (review lane-a B4, B5, F2): what the element keeps.
//!
//! - **No spread on the element**: the attributes the template holds (a string or no value)
//!   are written when it is parsed, before any other; the dynamic writes follow in source
//!   order. `<div onfoo={h} ONFOO="x">` keeps the function: the template's `onfoo="x"` is
//!   replaced by the dynamic write.
//! - **A spread on the element**: every attribute and key is one prop of the merged props, in
//!   source order; the last wins (`{...{ onClick: 1, onClick: h }}` keeps `h`; a nested literal
//!   spread's keys are the outer literal's, at its place).
//! - **Names**: an HTML element's attribute names are ASCII case-insensitive (the parser and
//!   `setAttribute` lower-case them); an SVG element's are not (`ONFOO` is another
//!   attribute). A listener (`onClick`, `onCLICK`: `click`) writes no attribute and an
//!   attribute no listener. `prop:X` (an attribute or a spread key) writes the property `X`,
//!   which writes the attribute only where the property reflects it: never for an `on…`
//!   handler property (`prop:onfoo`: an expando); any other name may. A `prop:` write is
//!   never the template's: it follows the statics.
//! - **Keys a spread may write**: an object literal's static keys (a method or an accessor
//!   too), its nested literal spreads', a module `const` object literal's that nothing but
//!   spreads and member reads ever reads (`const text = { title: "c" }`). Anything else (a
//!   computed key, another spread, a call) may write any name: unknown.

use oxc_ast::ast::{
    Expression, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, ObjectExpression,
    ObjectPropertyKind, Program, PropertyKey, UnaryOperator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_syntax::reference::ReferenceId;
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::events::{Binding, binding};

/// What a writer writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sink<'s> {
    /// The attribute of this name.
    Attribute(&'s str),
    /// The listener for this event (lowercased).
    Listener(&'s str),
}

/// A writer's place: its item on the element, its own start (a key's, in a spread) and, for a
/// key of a `const` object spread there, its rank in that object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct At {
    pub index: usize,
    pub start: u32,
    pub rank: u32,
}

impl At {
    /// An attribute's or a literal key's place.
    pub fn new(index: usize, start: u32) -> At {
        At {
            index,
            start,
            rank: 0,
        }
    }
}

/// A writer's value.
#[derive(Clone, Copy, Debug)]
pub enum Written<'e, 'a> {
    /// No value (`<div hidden>`).
    Bare,
    /// A string the template holds.
    Text,
    /// An expression.
    Expression(&'e Expression<'a>),
    /// A method or an accessor of a spread literal.
    Code,
    /// A key of a `const` object spread ([`ConstObjects`]): whether its value is nullish.
    Held { nullish: bool },
}

impl Written<'_, '_> {
    /// `null`, `undefined` or `void …`: no listener is bound, no attribute kept.
    pub fn nullish(&self) -> bool {
        match self {
            Written::Expression(expression) => nullish(expression),
            Written::Held { nullish } => *nullish,
            _ => false,
        }
    }
}

fn nullish(expression: &Expression<'_>) -> bool {
    match crate::rules::unwrap_ts(expression) {
        Expression::NullLiteral(_) => true,
        Expression::Identifier(identifier) => identifier.name == "undefined",
        Expression::UnaryExpression(unary) => unary.operator == UnaryOperator::Void,
        _ => false,
    }
}

/// The last writer of a sink: the last the model names, and whether a writer it cannot name
/// (another spread, a computed key, code outside the element) comes after it.
///
/// Two questions, for two kinds of report (review 6's base floor):
///
/// - [`Last::kept`], a **proof** that the writer at a place is what the element keeps: what a
///   report base (main) does not make needs.
/// - [`Last::replaced`], a **proof** that it is not: the only reason to withhold a report base
///   makes. Unknown (a spread, a `ref`, code outside) is never one.
#[derive(Clone, Copy, Debug)]
pub struct Last<'e, 'a> {
    pub known: Option<(At, Written<'e, 'a>)>,
    pub unknown_after: bool,
    /// A writer the model cannot name anywhere on the element, before the last too (a spread
    /// may hold a `ref` whose code writes after Solid: review 7 B7).
    pub unknown_any: bool,
}

impl Last<'_, '_> {
    /// Whether the writer at `at` is proven what the element keeps, its value not nullish, on
    /// an element with no writer the model cannot name.
    pub fn kept(&self, at: At) -> bool {
        !self.unknown_after
            && !self.unknown_any
            && matches!(self.known, Some((last, written)) if last == at && !written.nullish())
    }

    /// Whether the writer at `at` is proven not what the element keeps: a writer the model
    /// names follows it (a later attribute or key of the name, the compile dropping a repeated
    /// one), or it is that writer and its value is nullish (no listener bound, no attribute
    /// kept). Whatever the model cannot name is not a proof.
    pub fn replaced(&self, at: At) -> bool {
        matches!(self.known, Some((last, written)) if last != at || written.nullish())
    }
}

/// The SVG elements by tag (an element named so is built in the SVG namespace, whose
/// attribute names keep their case); `a`, `title`, `script`, `style`, `image` aside (either).
const SVG_TAGS: [&str; 30] = [
    "svg",
    "g",
    "path",
    "circle",
    "rect",
    "line",
    "polyline",
    "polygon",
    "ellipse",
    "defs",
    "use",
    "symbol",
    "text",
    "tspan",
    "textPath",
    "mask",
    "pattern",
    "clipPath",
    "linearGradient",
    "radialGradient",
    "stop",
    "filter",
    "foreignObject",
    "marker",
    "desc",
    "switch",
    "animate",
    "animateMotion",
    "animateTransform",
    "set",
];

/// Whether `tag` may be an HTML element (its attribute names then fold case).
fn may_fold(tag: &str) -> bool {
    !SVG_TAGS.contains(&tag) && !tag.starts_with("fe")
}

/// Whether `prop:name` may write an attribute (its property may reflect one): not an `on…`
/// handler property (an event handler's IDL attribute, or an expando, reflects none). A name
/// with `-` is no property either, but the official compiler writes `el.data-x = v`, which
/// does not parse: nothing is claimed of it.
fn prop_may_reflect(name: &str) -> bool {
    !name.starts_with("on")
}

/// The global HTML properties, spelled exactly as their IDL attribute, that reflect the content
/// attribute of their lowercased name on every HTML element (review 7 B1: `prop:TITLE` is an
/// expando, `prop:className` writes `class`, `prop:ariaPressed` writes `aria-pressed`; only
/// these are a proof of which attribute a forced property writes).
const REFLECTING: [&str; 15] = [
    "title",
    "lang",
    "dir",
    "hidden",
    "id",
    "accessKey",
    "tabIndex",
    "draggable",
    "spellcheck",
    "translate",
    "inert",
    "autocapitalize",
    "enterKeyHint",
    "inputMode",
    "slot",
];

/// The attributes `prop:name` on `tag` may write, where no reflection is proven
/// ([`prop_reflects`]): on a plain HTML element its name lowercased, and the attribute an IDL
/// attribute of another spelling reflects (`className`, `htmlFor`, `ariaPressed`, ...);
/// `None` (any attribute) for a content or token-list setter, `dataset`, or another element.
fn prop_may_write(tag: &str, name: &str) -> Option<Vec<String>> {
    let html = !tag.is_empty()
        && tag
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && may_fold(tag);
    let content = [
        "innerHTML",
        "outerHTML",
        "textContent",
        "innerText",
        "outerText",
        "dataset",
        "attributes",
    ];
    if !html || content.contains(&name) {
        return None;
    }
    let mut names = vec![name.to_ascii_lowercase()];
    let renamed = match name {
        "className" | "classList" => Some("class".to_owned()),
        "htmlFor" => Some("for".to_owned()),
        "httpEquiv" => Some("http-equiv".to_owned()),
        "acceptCharset" => Some("accept-charset".to_owned()),
        "defaultValue" => Some("value".to_owned()),
        "defaultChecked" => Some("checked".to_owned()),
        "defaultSelected" => Some("selected".to_owned()),
        "relList" => Some("rel".to_owned()),
        _ => name
            .strip_prefix("aria")
            .filter(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()))
            .map(|rest| format!("aria-{}", rest.to_ascii_lowercase())),
    };
    names.extend(renamed);
    Some(names)
}

/// The attribute `prop:name` on `tag` is proven to write: a plain HTML element (lowercase, no
/// `-`, not SVG) and a [`REFLECTING`] property spelled exactly.
fn prop_reflects(tag: &str, name: &str) -> Option<String> {
    let html = !tag.is_empty()
        && tag
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && may_fold(tag);
    (html && REFLECTING.contains(&name)).then(|| name.to_ascii_lowercase())
}

/// The module's `const` object literals a spread may read keys from ([`ConstObjects::of`]).
#[derive(Default)]
pub struct ConstObjects(FxHashMap<SymbolId, Vec<(String, Written<'static, 'static>)>>);

impl ConstObjects {
    /// Each module-level `const` declared once with an object literal of static keys (nested
    /// literal spreads and such `const`s' keys read in place), every read of which is a JSX
    /// spread's argument, an object spread's or a static member's object read (never
    /// written, deleted, passed or returned: no code may change its keys): its keys in order,
    /// a method or accessor as code.
    pub fn of(program: &Program<'_>, scoping: &Scoping) -> ConstObjects {
        let mut uses = ConstUses::default();
        uses.visit_program(program);
        let mut literals: FxHashMap<SymbolId, &ObjectExpression<'_>> = FxHashMap::default();
        for statement in &program.body {
            let declaration = match statement {
                oxc_ast::ast::Statement::VariableDeclaration(declaration) => declaration,
                oxc_ast::ast::Statement::ExportNamedDeclaration(_) => continue,
                _ => continue,
            };
            if declaration.kind != oxc_ast::ast::VariableDeclarationKind::Const
                || declaration.declare
            {
                continue;
            }
            for declarator in &declaration.declarations {
                if let oxc_ast::ast::BindingPattern::BindingIdentifier(binding) = &declarator.id
                    && let Some(symbol) = binding.symbol_id.get()
                    && let Some(Expression::ObjectExpression(object)) =
                        declarator.init.as_ref().map(crate::rules::unwrap_ts)
                    && scoping.symbol_redeclarations(symbol).is_empty()
                    && scoping
                        .get_resolved_reference_ids(symbol)
                        .iter()
                        .all(|reference| {
                            uses.allowed.contains(reference) && !uses.changed.contains(reference)
                        })
                {
                    literals.insert(symbol, object);
                }
            }
        }
        let mut found = FxHashMap::default();
        for (&symbol, object) in &literals {
            let mut keys = Vec::new();
            if flatten(object, scoping, &literals, &mut keys, 0) {
                found.insert(symbol, keys);
            }
        }
        ConstObjects(found)
    }

    fn keys(
        &self,
        value: &Expression<'_>,
        scoping: &Scoping,
    ) -> Option<&[(String, Written<'static, 'static>)]> {
        let Expression::Identifier(identifier) = crate::rules::unwrap_ts(value) else {
            return None;
        };
        let symbol = scoping
            .get_reference(identifier.reference_id.get()?)
            .symbol_id()?;
        self.0.get(&symbol).map(Vec::as_slice)
    }
}

/// An object literal's keys in order, into `keys`; `false` where one is not named.
fn flatten(
    object: &ObjectExpression<'_>,
    scoping: &Scoping,
    literals: &FxHashMap<SymbolId, &ObjectExpression<'_>>,
    keys: &mut Vec<(String, Written<'static, 'static>)>,
    depth: usize,
) -> bool {
    if depth > 8 {
        return false;
    }
    for property in &object.properties {
        match property {
            ObjectPropertyKind::ObjectProperty(property) => {
                let Some(name) = static_key(&property.key) else {
                    return false;
                };
                if name == "__proto__" && !property.shorthand {
                    continue;
                }
                keys.push((
                    name.to_owned(),
                    Written::Held {
                        nullish: nullish(&property.value),
                    },
                ));
            }
            ObjectPropertyKind::MethodProperty(method) => {
                let Some(name) = static_key(&method.key) else {
                    return false;
                };
                keys.push((name.to_owned(), Written::Code));
            }
            ObjectPropertyKind::SpreadProperty(inner) => {
                let inner = match crate::rules::unwrap_ts(&inner.argument) {
                    Expression::ObjectExpression(inner) => &**inner,
                    Expression::Identifier(identifier) => {
                        let Some(inner) = identifier
                            .reference_id
                            .get()
                            .and_then(|reference| scoping.get_reference(reference).symbol_id())
                            .and_then(|symbol| literals.get(&symbol))
                        else {
                            return false;
                        };
                        *inner
                    }
                    _ => return false,
                };
                if !flatten(inner, scoping, literals, keys, depth + 1) {
                    return false;
                }
            }
        }
    }
    true
}

/// [`ConstObjects::of`]'s walk: the references read where no key can change.
#[derive(Default)]
struct ConstUses {
    allowed: FxHashSet<ReferenceId>,
    changed: FxHashSet<ReferenceId>,
}

impl ConstUses {
    fn allow(&mut self, expression: &Expression<'_>) {
        if let Expression::Identifier(identifier) = crate::rules::unwrap_ts(expression)
            && let Some(reference) = identifier.reference_id.get()
        {
            self.allowed.insert(reference);
        }
    }
}

impl<'a> Visit<'a> for ConstUses {
    fn visit_jsx_spread_attribute(&mut self, spread: &oxc_ast::ast::JSXSpreadAttribute<'a>) {
        self.allow(&spread.argument);
        walk::walk_jsx_spread_attribute(self, spread);
    }

    fn visit_spread_element(&mut self, spread: &oxc_ast::ast::SpreadElement<'a>) {
        // `{ ...x }` copies; `f(...x)` and `[...x]` iterate (no key changes either).
        self.allow(&spread.argument);
        walk::walk_spread_element(self, spread);
    }

    fn visit_object_property_kind(&mut self, property: &ObjectPropertyKind<'a>) {
        if let ObjectPropertyKind::SpreadProperty(spread) = property {
            self.allow(&spread.argument);
        }
        walk::walk_object_property_kind(self, property);
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        match expression {
            Expression::StaticMemberExpression(member) => self.allow(&member.object),
            Expression::UnaryExpression(unary) if unary.operator == UnaryOperator::Delete => {
                if let Some(member) =
                    crate::rules::unwrap_ts(&unary.argument).as_member_expression()
                    && let Expression::Identifier(identifier) =
                        crate::rules::unwrap_ts(member.object())
                    && let Some(reference) = identifier.reference_id.get()
                {
                    self.changed.insert(reference);
                }
            }
            _ => {}
        }
        walk::walk_expression(self, expression);
    }
}

/// Whether `setAttribute` takes `name` under any reading of the DOM's name rules: an ASCII
/// letter or `_`, then ASCII letters, digits, `-`, `_`, `.`, `:`.
fn plain_attribute_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

/// Every sink's last writer on one native element, found in one pass ([`Writers::of`]).
pub struct Writers<'e, 'a> {
    /// Per attribute name (ASCII-lowercased where the element may be HTML), the last writer.
    attributes: FxHashMap<String, (Key, Written<'e, 'a>)>,
    /// Per event (lowercased), the last writer of its listener.
    listeners: FxHashMap<String, (Key, Written<'e, 'a>)>,
    /// The last writer the model cannot name (it may write any sink).
    unknown: Option<Key>,
    /// The last forced property not proven to reflect a named attribute ([`prop_reflects`])
    /// that may write any attribute ([`prop_may_write`]: content, a non-HTML element's).
    unknown_attribute: Option<Key>,
    /// Per attribute name (folded), the last forced property not proven to reflect it that
    /// may write it ([`prop_may_write`]): no proof, never a replacement (review 7 B1).
    maybe: FxHashMap<String, Key>,
    tag: String,
    fold: bool,
    /// What code outside the element may write after it is rendered (a `ref`, a query, ...).
    outside: &'e crate::Outside,
}

/// A writer's order: dynamic after the template's statics, then its place.
type Key = (bool, At);

impl<'e, 'a> Writers<'e, 'a> {
    /// The writers of a native element `tag` with `items`, in the compiler's order (the
    /// [module documentation](self)); `consts`: the module's [`ConstObjects`]. An attribute
    /// whose exact name a later attribute repeats is dropped by the compile, unevaluated (the
    /// equivalence twin `solid_equiv::writes`, "a read only in a repeated title").
    ///
    /// `outside`: what code outside the element may write after Solid does
    /// (`CheckCx::outside_writers`: the element's own `ref`, a parent's through
    /// `firstElementChild`, a query in `onSettled`, a page's script): a sink it may write has
    /// a writer the model cannot name after every attribute.
    pub fn of(
        items: &'e [JSXAttributeItem<'a>],
        tag: &str,
        scoping: &Scoping,
        consts: &ConstObjects,
        outside: &'e crate::Outside,
    ) -> Writers<'e, 'a> {
        let spread = items
            .iter()
            .any(|item| matches!(item, JSXAttributeItem::SpreadAttribute(_)));
        let mut writers = Writers {
            attributes: FxHashMap::default(),
            listeners: FxHashMap::default(),
            unknown: None,
            unknown_attribute: None,
            maybe: FxHashMap::default(),
            tag: tag.to_owned(),
            fold: may_fold(tag),
            outside,
        };
        let mut halted = false;
        // The compile keeps the last attribute of each exact name.
        let mut last_of: FxHashMap<String, usize> = FxHashMap::default();
        let name_of = |attribute: &oxc_ast::ast::JSXAttribute<'_>| match &attribute.name {
            JSXAttributeName::Identifier(name) => Some(name.name.to_string()),
            JSXAttributeName::NamespacedName(name) if name.namespace.name == "prop" => {
                Some(format!("prop:{}", name.name.name))
            }
            // `attr:`, `bool:`, `on:`, `use:`: removed in Solid 2, refused by the compile.
            JSXAttributeName::NamespacedName(_) => None,
        };
        for (index, item) in items.iter().enumerate() {
            if let JSXAttributeItem::Attribute(attribute) = item
                && let Some(name) = name_of(attribute)
            {
                last_of.insert(name, index);
            }
        }
        for (index, item) in items.iter().enumerate() {
            solid_kernel::work::tick();
            match item {
                JSXAttributeItem::Attribute(attribute) => {
                    let Some(name) = name_of(attribute) else {
                        continue;
                    };
                    if last_of.get(&name) != Some(&index) {
                        continue;
                    }
                    let written = match &attribute.value {
                        None => Written::Bare,
                        Some(JSXAttributeValue::StringLiteral(_)) => Written::Text,
                        Some(JSXAttributeValue::ExpressionContainer(container)) => {
                            match container.expression.as_expression() {
                                Some(expression) => Written::Expression(expression),
                                None => continue,
                            }
                        }
                        Some(_) => Written::Code,
                    };
                    // A `prop:` write is code after the clone, never the template's.
                    let dynamic = spread
                        || name.starts_with("prop:")
                        || !matches!(written, Written::Bare | Written::Text);
                    writers.add(
                        &name,
                        (dynamic, At::new(index, attribute.span.start)),
                        written,
                    );
                }
                JSXAttributeItem::SpreadAttribute(item) => {
                    let mut found = Vec::new();
                    if keys(&item.argument, scoping, consts, index, &mut found, 0) {
                        for (name, at, written) in found {
                            // A key no attribute may be named (`"title "`): `setAttribute`
                            // throws and the render stops there (review 3 nit).
                            if matches!(binding(&name), Binding::Attribute)
                                && !name.starts_with("prop:")
                                && !plain_attribute_name(&name)
                            {
                                halted = true;
                            }
                            writers.add(&name, (true, at), written);
                        }
                    } else {
                        let key = (true, At::new(index, item.span.start));
                        if writers.unknown.is_none_or(|unknown| key > unknown) {
                            writers.unknown = Some(key);
                        }
                    }
                }
            }
        }
        if halted {
            writers.unknown = Some((true, At::new(items.len(), u32::MAX)));
        }
        writers
    }

    fn add(&mut self, name: &str, key: Key, written: Written<'e, 'a>) {
        let (table, name) = if let Some(property) = name.strip_prefix("prop:") {
            if !prop_may_reflect(property) {
                return;
            }
            let Some(attribute) = prop_reflects(&self.tag, property) else {
                match prop_may_write(&self.tag, property) {
                    Some(names) => {
                        for name in names {
                            let entry = self.maybe.entry(self.folded(&name)).or_insert(key);
                            if key > *entry {
                                *entry = key;
                            }
                        }
                    }
                    None => {
                        if self.unknown_attribute.is_none_or(|unknown| key > unknown) {
                            self.unknown_attribute = Some(key);
                        }
                    }
                }
                return;
            };
            (&mut self.attributes, attribute)
        } else {
            match binding(name) {
                Binding::Listener { event } => (&mut self.listeners, event),
                Binding::Attribute => {
                    let name = self.folded(name);
                    (&mut self.attributes, name)
                }
            }
        };
        let entry = table.entry(name).or_insert((key, written));
        if key > entry.0 {
            *entry = (key, written);
        }
    }

    fn folded(&self, name: &str) -> String {
        if self.fold {
            name.to_ascii_lowercase()
        } else {
            name.to_owned()
        }
    }

    /// The last writer of `sink`.
    pub fn last(&self, sink: Sink<'_>) -> Last<'e, 'a> {
        let best = match sink {
            Sink::Attribute(name) => self.attributes.get(&self.folded(name)),
            Sink::Listener(event) => self.listeners.get(event),
        };
        let outside = match sink {
            Sink::Attribute(name) => self.outside.writes(name),
            Sink::Listener(event) => self.outside.writes(&format!("on{event}")),
        };
        let unknown = match sink {
            Sink::Attribute(name) => self
                .unknown
                .max(self.unknown_attribute)
                .max(self.maybe.get(&self.folded(name)).copied()),
            Sink::Listener(_) => self.unknown,
        };
        Last {
            unknown_after: outside
                || unknown.is_some_and(|unknown| best.is_none_or(|(best, _)| unknown > *best)),
            unknown_any: unknown.is_some(),
            known: best.map(|((_, at), written)| (*at, *written)),
        }
    }
}

/// Each key a spread's `value` writes, in order, into `found`; `false` where it may write a
/// key not named (the [module documentation](self)).
fn keys<'e, 'a>(
    value: &'e Expression<'a>,
    scoping: &Scoping,
    consts: &ConstObjects,
    index: usize,
    found: &mut Vec<(String, At, Written<'e, 'a>)>,
    depth: usize,
) -> bool {
    if depth > 8 {
        return false;
    }
    if let Some(held) = consts.keys(value, scoping) {
        let start = oxc_span::GetSpan::span(value).start;
        for (rank, (name, written)) in held.iter().enumerate() {
            found.push((
                name.clone(),
                At {
                    index,
                    start,
                    rank: rank as u32 + 1,
                },
                *written,
            ));
        }
        return true;
    }
    let Expression::ObjectExpression(object) = crate::rules::unwrap_ts(value) else {
        return false;
    };
    for property in &object.properties {
        match property {
            ObjectPropertyKind::ObjectProperty(property) => {
                let Some(name) = static_key(&property.key) else {
                    return false;
                };
                if name == "__proto__" && !property.shorthand {
                    // Sets the prototype: its keys are inherited, never spread.
                    continue;
                }
                found.push((
                    name.to_owned(),
                    At::new(index, property.span.start),
                    Written::Expression(&property.value),
                ));
            }
            ObjectPropertyKind::MethodProperty(method) => {
                let Some(name) = static_key(&method.key) else {
                    return false;
                };
                found.push((
                    name.to_owned(),
                    At::new(index, method.span.start),
                    Written::Code,
                ));
            }
            ObjectPropertyKind::SpreadProperty(inner) => {
                if !keys(&inner.argument, scoping, consts, index, found, depth + 1) {
                    return false;
                }
            }
        }
    }
    true
}

fn static_key<'a>(key: &PropertyKey<'a>) -> Option<&'a str> {
    match key {
        PropertyKey::NumericLiteral(_) => None,
        key => crate::rules::static_key(key),
    }
}

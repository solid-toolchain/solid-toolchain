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
//!   `setAttribute` lower-case them); a foreign (SVG, MathML) element's are not (`ONFOO` is another
//!   attribute). The namespace is the one the element's JSX ancestry proves ([`Namespaces`]);
//!   where none is, another spelling of a name is a writer the model cannot name (review 8 B1:
//!   an `<a>`, a `<title>` inside an `<svg>` are SVG elements). A listener (`onClick`, `onCLICK`: `click`) writes no attribute and an
//!   attribute no listener; two spellings of a non-delegated event are two listeners
//!   ([`Writers::slot`]). `prop:X` (an attribute or a spread key) writes the property `X`,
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
    /// The listener the handler prop of this name (`onClick`) binds.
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

/// What an element's namespace is proven to be ([`Namespaces`], review 8 B1): an HTML element's
/// attribute names fold case and its global properties reflect ([`REFLECTING`]); a foreign
/// (SVG, MathML) element's keep their case; an unknown one may be either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Html,
    Foreign,
    Unknown,
}

/// Each native JSX element's namespace where its JSX ancestry proves it (by its opening
/// element's span start), the HTML parser's rules ([`solid_html::namespace`]): a template
/// root's from its own tag (the wrapper Solid's DOM compiler parses it in) in a client-only
/// build, else (server markup, printed into an element a caller may write: an `<svg>`) only a
/// breakout tag; a child written directly inside a native element from its parent's
/// (`<svg>`, `<math>`, `foreignObject` and the other integration points). A child of a
/// fragment inside a native element is decided only by a breakout tag.
#[derive(Default)]
pub struct Namespaces(FxHashMap<u32, solid_html::namespace::Namespace>);

impl Namespaces {
    /// `server_markup`: the elements may be the server's markup, hydrated (the build's
    /// `hydratable` not known `false`).
    pub fn of(program: &Program<'_>, server_markup: bool) -> Namespaces {
        let mut walk = SpaceWalk {
            server_markup,
            context: SpaceContext::Root,
            found: FxHashMap::default(),
        };
        walk.visit_program(program);
        Namespaces(walk.found)
    }

    /// The namespace of the native element whose opening element starts at `start`.
    pub fn space(&self, start: u32) -> Space {
        match self.0.get(&start) {
            Some(solid_html::namespace::Namespace::Html) => Space::Html,
            Some(_) => Space::Foreign,
            None => Space::Unknown,
        }
    }
}

/// Where a JSX element is written ([`Namespaces::of`]'s walk).
#[derive(Clone)]
enum SpaceContext {
    /// A template's root: in an expression, an attribute, a component's children, a fragment
    /// that is itself a root.
    Root,
    /// Directly inside a native element: its namespace (if known), its tag, whether a
    /// `select` may be open around it.
    Native(Option<solid_html::namespace::Namespace>, String, bool),
    /// Inside a fragment inside a native element.
    Uncertain(bool),
}

struct SpaceWalk {
    server_markup: bool,
    context: SpaceContext,
    found: FxHashMap<u32, solid_html::namespace::Namespace>,
}

impl SpaceWalk {
    fn children(&mut self, children: &[oxc_ast::ast::JSXChild<'_>], inside: &SpaceContext) {
        for child in children {
            self.context = match child {
                oxc_ast::ast::JSXChild::Element(_) | oxc_ast::ast::JSXChild::Fragment(_) => {
                    inside.clone()
                }
                _ => SpaceContext::Root,
            };
            self.visit_jsx_child(child);
        }
    }
}

impl<'a> Visit<'a> for SpaceWalk {
    fn visit_jsx_element(&mut self, element: &oxc_ast::ast::JSXElement<'a>) {
        use solid_html::namespace::{child_namespace, root_namespace};
        solid_kernel::work::tick();
        let context = std::mem::replace(&mut self.context, SpaceContext::Root);
        let opening = &element.opening_element;
        let oxc_ast::ast::JSXElementName::Identifier(tag) = &opening.name else {
            // A component, a member or namespaced name: its props and children are roots.
            walk::walk_jsx_element(self, element);
            self.context = context;
            return;
        };
        let tag = tag.name.as_str();
        // A root's static `xmlns` picks its wrapper; one not a plain string, or an object
        // literal spread that may hold one (a compile may read its keys as attributes), leaves
        // it undecided. Another spread's keys are the runtime's, after the template is parsed.
        let xmlns = opening.attributes.iter().find_map(|item| match item {
            JSXAttributeItem::Attribute(attribute) if attribute.is_identifier("xmlns") => {
                match &attribute.value {
                    Some(JSXAttributeValue::StringLiteral(value)) => Some(value.value.as_str()),
                    _ => Some(None),
                }
            }
            JSXAttributeItem::SpreadAttribute(spread) => {
                match crate::rules::unwrap_ts(&spread.argument) {
                    Expression::ObjectExpression(object)
                        if object.properties.iter().any(|property| match property {
                            ObjectPropertyKind::SpreadProperty(_) => true,
                            property => property
                                .key()
                                .and_then(static_key)
                                .is_none_or(|key| key.eq_ignore_ascii_case("xmlns")),
                        }) =>
                    {
                        Some(None)
                    }
                    _ => None,
                }
            }
            _ => None,
        });
        let (namespace, select) = match &context {
            // Server markup printed into a caller's element: a breakout tag is HTML anywhere,
            // an `svg` or `math` start tag never is (the caller's namespace or its own).
            SpaceContext::Root if self.server_markup => (
                match tag {
                    "svg" => Some(solid_html::namespace::Namespace::Svg),
                    "math" => Some(solid_html::namespace::Namespace::MathMl),
                    _ => child_namespace(None, "", tag, true),
                },
                true,
            ),
            SpaceContext::Root => (
                match xmlns {
                    Some(None) => None,
                    xmlns => Some(root_namespace(tag, xmlns.flatten())),
                },
                false,
            ),
            SpaceContext::Native(parent, parent_tag, select) => {
                (child_namespace(*parent, parent_tag, tag, *select), *select)
            }
            SpaceContext::Uncertain(select) => (child_namespace(None, "", tag, *select), *select),
        };
        if let Some(namespace) = namespace {
            self.found.insert(opening.span.start, namespace);
        }
        self.visit_jsx_opening_element(opening);
        let inside = SpaceContext::Native(namespace, tag.to_owned(), select || tag == "select");
        self.children(&element.children, &inside);
        self.context = context;
    }

    fn visit_jsx_fragment(&mut self, fragment: &oxc_ast::ast::JSXFragment<'a>) {
        let context = std::mem::replace(&mut self.context, SpaceContext::Root);
        let inside = match &context {
            SpaceContext::Root => SpaceContext::Root,
            SpaceContext::Native(_, _, select) | SpaceContext::Uncertain(select) => {
                SpaceContext::Uncertain(*select)
            }
        };
        self.children(&fragment.children, &inside);
        self.context = context;
    }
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
/// ([`prop_reflects`]): on a plain HTML element ([`plain_html`]) its name lowercased, and the attribute an IDL
/// attribute of another spelling reflects (`className`, `htmlFor`, `ariaPressed`, ...);
/// `None` (any attribute) for a content or token-list setter, `dataset`, or another element.
fn prop_may_write(tag: &str, space: Space, name: &str) -> Option<Vec<String>> {
    let html = plain_html(tag, space);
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

/// A plain HTML element: proven in the HTML namespace ([`Namespaces`]), lowercase, no `-` (a
/// custom element's own properties may write anything).
fn plain_html(tag: &str, space: Space) -> bool {
    space == Space::Html
        && !tag.is_empty()
        && tag
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// The attribute `prop:name` on `tag` is proven to write: a plain HTML element ([`plain_html`])
/// and a [`REFLECTING`] property spelled exactly.
fn prop_reflects(tag: &str, space: Space, name: &str) -> Option<String> {
    (plain_html(tag, space) && REFLECTING.contains(&name)).then(|| name.to_ascii_lowercase())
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
                let keys = first_place_last_value(
                    keys,
                    |(name, _)| name,
                    |kept, (_, written)| kept.1 = written,
                );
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
                // Sets the prototype: `null` gives no keys; any other may give keys the runtime
                // reads (review 12 G2).
                if name == "__proto__" && !property.shorthand {
                    if matches!(
                        crate::rules::unwrap_ts(&property.value),
                        Expression::NullLiteral(_)
                    ) {
                        continue;
                    }
                    return false;
                }
                keys.push((
                    name.to_owned(),
                    Written::Held {
                        nullish: nullish(&property.value),
                    },
                ));
            }
            ObjectPropertyKind::MethodProperty(method) => {
                // An accessor's value is not read (a setter alone gives `undefined`: review 12
                // G1).
                if method.kind != oxc_ast::ast::ObjectMethodKind::Method {
                    return false;
                }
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
    /// Each with its writer's own place (a repeated spread key's last occurrence, placed at
    /// its first: review 11 F1).
    attributes: FxHashMap<String, (Key, At, Written<'e, 'a>)>,
    /// Per listener slot ([`Writers::slot`]), the last writer of its listener.
    listeners: FxHashMap<String, (Key, At, Written<'e, 'a>)>,
    /// A spread merges the element's props: the runtime binds every handler (`assignProp`).
    spread: bool,
    /// The last writer the model cannot name (it may write any sink).
    unknown: Option<Key>,
    /// Per delegated listener slot, the last `const` nullish value the model cannot place
    /// (review 12 G1).
    unknown_listeners: FxHashMap<String, Key>,
    /// Per delegated listener slot (`$$click`), each key written to it: the slot's last writer
    /// is decided in [`Writers::last`] (review 13 G1').
    delegated: FxHashMap<String, Vec<(String, Key, At, Written<'e, 'a>)>>,
    /// The last forced property not proven to reflect a named attribute ([`prop_reflects`])
    /// that may write any attribute ([`prop_may_write`]: content, a non-HTML element's).
    unknown_attribute: Option<Key>,
    /// Per attribute name (ASCII-lowercased: any spelling may be the attribute, review 10 B1),
    /// the last forced property not proven to reflect it that
    /// may write it ([`prop_may_write`]): no proof, never a replacement (review 7 B1).
    maybe: FxHashMap<String, Key>,
    /// On an element whose namespace is not proven ([`Space::Unknown`]) or whose printed
    /// markup may stand ([`Markup::printed`]), per lowercased attribute name, its spellings
    /// (a reflecting `prop:` as its own, `prop:name`) and their last writers: another spelling
    /// may be the same attribute or not, so it is a writer the model cannot name. Each with
    /// its last writer in the compiler's order and its first place in the source (the server
    /// prints in source order).
    spellings: FxHashMap<String, Vec<(String, Key, At)>>,
    tag: String,
    space: Space,
    /// Which builds the config allows ([`Markup`]).
    markup: Markup,
    /// What code outside the element may write after it is rendered (a `ref`, a query, ...).
    outside: &'e crate::Outside,
}

/// A writer's order: dynamic after the template's statics, then its place.
type Key = (bool, At);

/// Which builds the config allows for an element's markup (review 10): a client-only build
/// (every writer applied in the compiler's order), a server's (Solid's server compile drops a
/// `prop:` write and prints each spelling of a name as its own attribute, of which the HTML
/// parser keeps the first) and a server's hydrated (`@solidjs/web` 2.0.4 skips `setAttribute`
/// while hydrating, so the printed attribute stays, but applies a `prop:` write). A proof
/// holds only where it holds in every build allowed; unknown allows every build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Markup {
    /// A server may print the markup: `render.generate` not known `"dom"`.
    pub server: bool,
    /// Printed markup may stand: a server's, or one the client hydrates (`render.hydratable`
    /// not known `false`).
    pub printed: bool,
}

impl Markup {
    /// The builds `render` allows.
    pub fn of(render: &solid_semantic::host::RenderConfig) -> Markup {
        let server = render.generate.known() != Some(&solid_semantic::host::OutputMode::Dom);
        Markup {
            server,
            printed: server || render.hydratable.known() != Some(&false),
        }
    }

    /// A client-only build: every writer applied in the compiler's order.
    pub const CLIENT: Markup = Markup {
        server: false,
        printed: false,
    };
}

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
        space: Space,
        markup: Markup,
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
            unknown_listeners: FxHashMap::default(),
            delegated: FxHashMap::default(),
            unknown_attribute: None,
            maybe: FxHashMap::default(),
            spellings: FxHashMap::default(),
            spread,
            tag: tag.to_owned(),
            space,
            markup,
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
                    let at = At::new(index, attribute.span.start);
                    writers.add(&name, (dynamic, at), at, written);
                }
                JSXAttributeItem::SpreadAttribute(item) => {
                    let mut found = Vec::new();
                    if keys(&item.argument, scoping, consts, index, &mut found, 0) {
                        // Placed at its first occurrence, the writer its last (review 11 F1).
                        let found = first_place_last_value(
                            found
                                .into_iter()
                                .map(|(name, at, written)| (name, at, at, written))
                                .collect(),
                            |(name, _, _, _)| name,
                            |kept, (_, _, own, written)| {
                                kept.2 = own;
                                kept.3 = written;
                            },
                        );
                        for (name, at, own, written) in found {
                            // A key no attribute may be named (`"title "`): `setAttribute`
                            // throws and the render stops there (review 3 nit).
                            if matches!(binding(&name), Binding::Attribute)
                                && !name.starts_with("prop:")
                                && !plain_attribute_name(&name)
                            {
                                halted = true;
                            }
                            writers.add(&name, (true, at), own, written);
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

    fn add(&mut self, name: &str, key: Key, own: At, written: Written<'e, 'a>) {
        let (table, name) = if let Some(property) = name.strip_prefix("prop:") {
            if !prop_may_reflect(property) {
                return;
            }
            // The server's markup keeps the attribute the property would have replaced: a
            // writer of it, never a proof (review 9 B1).
            if self.markup.server {
                let names = prop_reflects(&self.tag, self.space, property)
                    .map(|name| vec![name])
                    .or_else(|| prop_may_write(&self.tag, self.space, property));
                match names {
                    Some(names) => {
                        for name in names {
                            let entry = self.maybe.entry(name.to_ascii_lowercase()).or_insert(key);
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
            }
            let Some(attribute) = prop_reflects(&self.tag, self.space, property) else {
                match prop_may_write(&self.tag, self.space, property) {
                    Some(names) => {
                        for name in names {
                            let entry = self.maybe.entry(name.to_ascii_lowercase()).or_insert(key);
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
            // Hydrated, the property applies whatever its order, and the attribute it
            // reflects may be printed in another spelling: a writer of every spelling.
            if self.markup.printed {
                self.spell(&format!("prop:{property}"), &attribute, key);
            }
            (&mut self.attributes, attribute)
        } else {
            match binding(name) {
                Binding::Listener { event } => {
                    let slot = self.slot(name, &event);
                    // A delegated slot any spelling writes: kept per key ([`Writers::delegated`]).
                    // A `const` object's nullish value may be `null` (clears the slot) or
                    // `undefined` (writes nothing): a writer the model cannot name (review 12 G1).
                    if slot.starts_with("$$") {
                        if matches!(written, Written::Held { nullish: true }) {
                            let entry = self.unknown_listeners.entry(slot).or_insert(key);
                            if key > *entry {
                                *entry = key;
                            }
                        } else {
                            self.delegated.entry(slot).or_default().push((
                                name.to_owned(),
                                key,
                                own,
                                written,
                            ));
                        }
                        return;
                    }
                    (&mut self.listeners, slot)
                }
                Binding::Attribute => {
                    if self.space == Space::Unknown || self.markup.printed {
                        self.spell(name, name, key);
                    }
                    let name = self.folded(name);
                    (&mut self.attributes, name)
                }
            }
        };
        let entry = table.entry(name).or_insert((key, own, written));
        if key > entry.0 {
            *entry = (key, own, written);
        }
    }

    /// Records `spelling`'s writer at `key` of the attribute `name` (any spelling).
    fn spell(&mut self, spelling: &str, name: &str, key: Key) {
        let spellings = self.spellings.entry(name.to_ascii_lowercase()).or_default();
        match spellings.iter_mut().find(|(known, _, _)| known == spelling) {
            Some((_, last, first)) => {
                *last = (*last).max(key);
                *first = (*first).min(key.1);
            }
            None => spellings.push((spelling.to_owned(), key, key.1)),
        }
    }

    /// The slot the handler prop `name` (for `event`) binds its listener in (review 8 B2).
    /// Solid's runtime (`assignProp`, `@solidjs/web` 2.0.4) keeps the previous value per prop
    /// key: a non-delegated event's listener is added with `addEventListener` and removed only
    /// by its own key's next value, so two spellings (`onDoubleClick`, `onDoubleclick`) are two
    /// listeners, and a `null` under one removes nothing of the other's. A delegated event's
    /// handler is the element's one `$$event` property, which any spelling writes: one slot,
    /// but only where a spread sends every prop through the runtime (without one, the compile
    /// decides delegation by its `delegateEvents` option, whose default is no attestation).
    fn slot(&self, name: &str, event: &str) -> String {
        if self.spread && solid_plan::effective::dom::is_delegated_event(event) {
            format!("$${event}")
        } else {
            name.to_owned()
        }
    }

    /// An HTML element's attribute name, ASCII-lowercased: the same attribute in every
    /// spelling. Not where printed markup may stand: there each spelling is its own attribute
    /// until the parser keeps the first, and hydration does not write it (review 9 B1, review
    /// 10 B3).
    fn folded(&self, name: &str) -> String {
        if self.space == Space::Html && !self.markup.printed {
            name.to_ascii_lowercase()
        } else {
            name.to_owned()
        }
    }

    /// The last writer of `sink`.
    pub fn last(&self, sink: Sink<'_>) -> Last<'e, 'a> {
        let best = match sink {
            Sink::Attribute(name) => self.attributes.get(&self.folded(name)).copied(),
            Sink::Listener(name) => match binding(name) {
                Binding::Listener { event } => {
                    let slot = self.slot(name, &event);
                    match self.delegated.get(&slot) {
                        Some(writes) => delegated_last(writes),
                        None => self.listeners.get(&slot).copied(),
                    }
                }
                Binding::Attribute => None,
            },
        };
        let outside = match sink {
            Sink::Attribute(name) => self.outside.writes(name),
            Sink::Listener(name) => match binding(name) {
                Binding::Listener { event } => self.outside.writes(&format!("on{event}")),
                Binding::Attribute => true,
            },
        };
        let unknown = match sink {
            Sink::Attribute(name) => self
                .unknown
                .max(self.unknown_attribute)
                .max(self.maybe.get(&name.to_ascii_lowercase()).copied()),
            Sink::Listener(name) => match binding(name) {
                Binding::Listener { event } => self.unknown.max(
                    self.unknown_listeners
                        .get(&self.slot(name, &event))
                        .copied(),
                ),
                Binding::Attribute => self.unknown,
            },
        };
        // Another spelling on an element whose namespace is not proven: the same attribute or
        // another, written where it stands (no code of its own, so never after it is placed).
        let others: &[(String, Key, At)] = match sink {
            Sink::Attribute(name) => self
                .spellings
                .get(&name.to_ascii_lowercase())
                .map_or(&[], Vec::as_slice),
            Sink::Listener(_) => &[],
        };
        let others = || {
            others.iter().filter(move |(spelling, _, _)| match sink {
                Sink::Attribute(name) => spelling != name,
                Sink::Listener(_) => false,
            })
        };
        let after =
            |key: Option<Key>| key.is_some_and(|key| best.is_none_or(|(best, _, _)| key > best));
        // Another spelling after it in the compiler's order (the client's last, where the
        // element may be HTML: a foreign one keeps the case). Where printed markup may stand,
        // also one before it in the source (the tokenizer folds every name and the parser
        // keeps the first) and a `prop:` anywhere (hydration applies it whatever its order;
        // review 10 B2).
        let spelling_unknown = (self.space != Space::Foreign
            && after(others().map(|(_, key, _)| *key).max()))
            || (self.markup.printed
                && others().any(|(spelling, _, first)| {
                    spelling.starts_with("prop:") || best.is_none_or(|((_, at), _, _)| *first < at)
                }));
        Last {
            unknown_after: outside || after(unknown) || spelling_unknown,
            unknown_any: unknown.is_some(),
            known: best.map(|(_, own, written)| (own, written)),
        }
    }
}

/// A delegated slot's last writer (review 13 G1'): the props merge first, so a key's later
/// value supersedes its earlier one (never written); on the first run `assignProp` writes
/// nothing for `undefined`, and a binding of another key stays; `null` clears the slot. So the
/// last of the keys whose final value is not `undefined`, else the last `undefined` (nothing
/// is bound).
fn delegated_last<'e, 'a>(
    writes: &[(String, Key, At, Written<'e, 'a>)],
) -> Option<(Key, At, Written<'e, 'a>)> {
    let last_of = |name: &str| {
        writes
            .iter()
            .filter(|(other, _, _, _)| other == name)
            .map(|(_, key, _, _)| *key)
            .max()
    };
    let finals = writes
        .iter()
        .filter(|(name, key, _, _)| last_of(name) == Some(*key));
    let undefined = |written: &Written<'_, '_>| {
        written.nullish()
            && !matches!(written, Written::Expression(value)
                if matches!(crate::rules::unwrap_ts(value), Expression::NullLiteral(_)))
    };
    finals
        .clone()
        .filter(|(_, _, _, written)| !undefined(written))
        .max_by_key(|(_, key, _, _)| *key)
        .or_else(|| finals.max_by_key(|(_, key, _, _)| *key))
        .map(|(_, key, own, written)| (*key, *own, *written))
}

/// Each key a spread's `value` writes, in order, into `found`; `false` where it may write a
/// key not named (the [module documentation](self)).
/// The keys of the object one spread item builds, each once: a JS object keeps a repeated key
/// where it first came (through a nested literal spread too) with its last value (review 11
/// F1). `name` reads an entry's key, `value` its value.
fn first_place_last_value<T>(
    found: Vec<T>,
    name: impl Fn(&T) -> &str,
    mut take: impl FnMut(&mut T, T),
) -> Vec<T> {
    let mut place: FxHashMap<String, usize> = FxHashMap::default();
    let mut kept: Vec<T> = Vec::with_capacity(found.len());
    for entry in found {
        match place.get(name(&entry)) {
            Some(&at) => take(&mut kept[at], entry),
            None => {
                place.insert(name(&entry).to_owned(), kept.len());
                kept.push(entry);
            }
        }
    }
    kept
}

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
                // Sets the prototype: `null` gives no keys; any other may give keys the runtime
                // reads (review 12 G2).
                if name == "__proto__" && !property.shorthand {
                    if matches!(
                        crate::rules::unwrap_ts(&property.value),
                        Expression::NullLiteral(_)
                    ) {
                        continue;
                    }
                    return false;
                }
                found.push((
                    name.to_owned(),
                    At::new(index, property.span.start),
                    Written::Expression(&property.value),
                ));
            }
            ObjectPropertyKind::MethodProperty(method) => {
                // An accessor's value is not read (a setter alone gives `undefined`: review 12
                // G1).
                if method.kind != oxc_ast::ast::ObjectMethodKind::Method {
                    return false;
                }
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

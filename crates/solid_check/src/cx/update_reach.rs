//! What a live update at a JSX position can reach ([`CheckCx::update_reach`], #241).
//!
//! Question: if the value at this reference's JSX position changed after the first render,
//! would only the text of a native element the module renders change, with nothing in the
//! module able to run because of it or to observe it? A fix that makes such a position live
//! (`solid/reactivity`'s: `{name}` becomes `{props.name}`) is the same program on the first
//! render, and its purpose is that the DOM then follows the source. Anything else an update
//! sets off is a change the fix may not make.
//!
//! The answer is a whitelist: a position is inert only when every condition below holds.
//! Anything the walk does not recognise answers no.
//!
//! The premises: code the module does not show (another module, a stylesheet, a test harness)
//! observes only what it is given and does not walk the document to reach what it was not
//! given; a built-in is intact unless this module writes it.
//!
//! # A closed module ([`UpdateReach::closed`])
//!
//! The module has no way to reach an element, run code because of an update, or replace a
//! built-in:
//!
//! - every group of F4 is intact ([`CheckCx::intrinsics`], `solid_semantic::intrinsics`, M11):
//!   no built-in replaced or observed (an observer named anywhere, a prototype held, written
//!   or reached by reflection, `Reflect`, `__defineGetter__`, `__proto__` written, a conversion
//!   method written on any receiver), the global object not reached (`constructor`,
//!   `defaultView`, ...), no code from a string. Until M11 this was a private list of names
//!   and a search of the text for `Observer` (W8);
//! - every unbound name is one of [`GLOBAL_MEMBERS`] (`Math.random()`, `console.log(...)`, read
//!   as the object of a member, never written), `Array.isArray`, one of [`GLOBAL_CALLS`]
//!   called (`setTimeout`, `setInterval` and `queueMicrotask` with a function written there:
//!   a string would be evaluated), one of [`GLOBAL_CONSTRUCTORS`] after `new`, or `undefined`,
//!   `NaN`, `Infinity` read. So no `document`, `window`, `globalThis`, `self`, `Reflect`,
//!   `customElements`, `Function`, an observer, `Element`, `Object`, `Symbol`, `Proxy`, ...;
//! - no name of [`BANNED_REFERENCES`], bound or not, and no name of [`BANNED_NAMES`] anywhere: as a
//!   reference, a member's or a key's name, an import's or a computed key's string
//!   (`toString`, `valueOf`, `toJSON`, `toPrimitive` (an object's own, which F4 does not
//!   count), `createElement`, `createElementNS`, `addEventListener`, `children` (a
//!   component's children are another component's nodes), ...); a computed member or key
//!   only with a literal key (`a[0]`, `a["x"]`, never `a[k]`: a name assembled at run time);
//!   no `this`, no `import()`, no `delete`;
//! - no element is given away or custom: no `ref`, directive (`use:`) or spread on any tag, no
//!   custom element (a tag with `-` or a namespace, `is`, `<slot>`), no element of
//!   [`OPENING_TAGS`] (`<style>`, `<script>`, `<iframe>`, `<object>`, ...: a stylesheet, code,
//!   another document whose script reaches this one), no `javascript:` string (code a click
//!   runs);
//! - every event handler (an `on…` attribute, on any tag) is a function written there or the
//!   name of a function declared in the module and never reassigned, whose parameters are
//!   plain names used only as [`EVENT_READS`] (`e.preventDefault()`, `e.key`,
//!   `e.target.checked`, ...: never the element itself, nor a `value`, which an `<output>` or a
//!   `<select>` reads from its text), and listens to one of [`EVENTS`], what a
//!   person does: never what a change of style, layout or state dispatches (`transition*`,
//!   `animation*`, `toggle`, `beforetoggle`, `slotchange`, `scroll`, a lazy image's `load`,
//!   `mouseover`);
//! - an inline `style` is a string or an object literal with static keys, and neither names a
//!   `transition` or an `animation`.
//!
//! # An inert position ([`UpdateReach::inert`])
//!
//! In a closed module, a reference is inert when it is the whole expression of
//!
//! - an attribute of [`ATTRIBUTES`] on its element ([`attribute_allowed`]: `title`, `class`,
//!   `lang`, `dir`, `role`, `aria-*`, `data-*` (when the module names no `dataset` or
//!   `getAttribute`) on any [`INERT_TAGS`] tag, `alt` on `<img>`, `placeholder` on `<input>`
//!   and `<textarea>`, `colspan` and `rowspan` on `<td>` and `<th>`), or a child of a
//!   [`TEXT_TAGS`] element (no `<script>`, `<style>`, `<textarea>`, `<title>`, `<option>`);
//! - of a calm element: each other attribute and child expression on it is a literal or the
//!   read of a bound name (no call, member, function or JSX), handlers included;
//! - in a calm template: every tracked attribute of every native element of the same template
//!   (the native elements nested in one another, which the compiler updates in one effect) is
//!   a literal or the read of a bound name;
//! - in the JSX the function returns as it is: `return <div>...</div>` or an arrow's body,
//!   through parentheses, TypeScript's wrappers, fragments and native elements' children
//!   only (no `?:`, `&&` or child expression on the way, no component around it).
//!
//! A child, and `class` (which takes an object or an array), also need a primitive source
//! ([`UpdateReach::calm_source`]).
//!
//! # A calm source ([`UpdateReach::calm_source`])
//!
//! The binding the fix replaces holds either
//!
//! - a member of the component's own props parameter (`const v = props.v`), the parameter
//!   used only as a member's object, read; the component a function declaration or a `const`
//!   arrow or function, its binding used only as a JSX tag and in an `export`, and every such
//!   tag passing at the key, with no spread, a primitive literal, a bound name (not for a
//!   primitive source) or a calm signal's accessor called with no arguments; with no tag in
//!   the module, a caller the module does not show passes what it passes (the premise);
//! - or a calm signal's accessor called with no arguments (`const v = count()`).
//!
//! A calm signal is `const [get, set] = createSignal(init)` with Solid's `createSignal`
//! (imported from `solid-js`), at most one argument, an initial value of literals (no
//! function: that would be a derived signal); it is primitive when its initial value is a
//! primitive literal (no `BigInt`) or absent and every use of its setter is a call with no
//! argument or one such literal.
//!
//! # Cost
//!
//! One walk of the module, on first use, by a rule with a fix to decide; then a pass over the
//! references of the handlers' parameters. Answers are a hash lookup, and a source's answer
//! reads its component's references and render sites. Asked within the depth gate only
//! ([`CheckCx::depth`]): the walk recurses on the tree.

use std::cell::OnceCell;

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::{ReferenceId, Scoping, SymbolId};
use rustc_hash::{FxHashMap, FxHashSet};
use solid_semantic::calls::{Calls, FnId};
use solid_semantic::intrinsics::Builtin;
use solid_semantic::snapshots::placements::untracked_attribute;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<UpdateReach>;

/// Unbound names the module may read a member of (never write one).
pub const GLOBAL_MEMBERS: &[&str] = &["Math", "JSON", "Number", "String", "console"];

/// Unbound functions the module may call (`setTimeout`, `setInterval` and `queueMicrotask`
/// only with a function written as the first argument).
pub const GLOBAL_CALLS: &[&str] = &[
    "Boolean",
    "Number",
    "String",
    "clearInterval",
    "clearTimeout",
    "isFinite",
    "isNaN",
    "parseFloat",
    "parseInt",
    "queueMicrotask",
    "setInterval",
    "setTimeout",
];

/// Unbound constructors the module may call with `new`.
pub const GLOBAL_CONSTRUCTORS: &[&str] = &["Date", "Error", "Map", "Promise", "Set"];

/// Names the module may not refer to, bound or not.
pub const BANNED_REFERENCES: &[&str] = &[
    "Function",
    "IntersectionObserver",
    "MutationObserver",
    "Reflect",
    "ResizeObserver",
    "arguments",
    "customElements",
    "document",
    "eval",
    "frames",
    "globalThis",
    "parent",
    "self",
    "top",
    "window",
];

/// Names the module may not write anywhere: as a reference, a member's, a key's or an import's
/// name, or a computed key's string.
/// A prototype, reflection, `constructor` and the observers are F4's (M11: the module is closed
/// only where every [`Builtin`] is intact).
pub const BANNED_NAMES: &[&str] = &[
    "addEventListener",
    "children",
    "createElement",
    "createElementNS",
    "customElements",
    "defaultView",
    "document",
    "getRootNode",
    "globalThis",
    "ownerDocument",
    "toJSON",
    "toPrimitive",
    "toString",
    "valueOf",
];

/// Native elements that leave the module open: a stylesheet, a slot (a shadow root's), code or
/// another document (a frame's script reaches `parent.document`).
pub const OPENING_TAGS: &[&str] = &[
    "embed",
    "fencedframe",
    "frame",
    "frameset",
    "iframe",
    "object",
    "portal",
    "script",
    "slot",
    "style",
];

/// Names that read an element's `data-*` attributes: a module that writes one keeps no fix on
/// a `data-*` attribute.
const DATA_READERS: &[&str] = &["dataset", "getAttribute"];

/// What an event handler may read of its event, by the member chain after the parameter.
pub const EVENT_READS: &[&[&str]] = &[
    &["key"],
    &["code"],
    // Not `value`: an `<output>`'s value is its text content, and a `<select>`'s is its chosen
    // `<option>`'s text when the option has no `value` (review of #241, round 2).
    &["target", "checked"],
    &["currentTarget", "checked"],
];

/// What an event handler may call on its event, with no argument.
const EVENT_CALLS: &[&str] = &["preventDefault", "stopPropagation"];

/// Native elements whose attributes of [`ATTRIBUTES`] may be inert.
pub const INERT_TAGS: &[&str] = &[
    "a",
    "abbr",
    "address",
    "article",
    "aside",
    "b",
    "bdi",
    "blockquote",
    "button",
    "caption",
    "cite",
    "code",
    "dd",
    "del",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "i",
    "img",
    "input",
    "ins",
    "kbd",
    "label",
    "li",
    "main",
    "mark",
    "nav",
    "ol",
    "p",
    "pre",
    "q",
    "s",
    "samp",
    "section",
    "small",
    "span",
    "strong",
    "sub",
    "sup",
    "table",
    "tbody",
    "td",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "tr",
    "u",
    "ul",
    "var",
];

/// Native elements whose text children may be inert: [`INERT_TAGS`] but void and raw-text
/// elements (`<img>`, `<input>`, `<textarea>`).
pub const TEXT_TAGS: &[&str] = &[
    "a",
    "abbr",
    "address",
    "article",
    "aside",
    "b",
    "bdi",
    "blockquote",
    "button",
    "caption",
    "cite",
    "code",
    "dd",
    "del",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "i",
    "ins",
    "kbd",
    "label",
    "li",
    "main",
    "mark",
    "nav",
    "ol",
    "p",
    "pre",
    "q",
    "s",
    "samp",
    "section",
    "small",
    "span",
    "strong",
    "sub",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "u",
    "ul",
    "var",
];

/// Attributes whose write has no effect but the attribute's own text, on any [`INERT_TAGS`]
/// tag (with `aria-*` and `data-*`; see [`attribute_allowed`] for the tag-bound ones).
pub const ATTRIBUTES: &[&str] = &["class", "dir", "lang", "role", "title"];

/// Whether a live `name` on `<tag>` writes only its own text ([`ATTRIBUTES`], `aria-*`,
/// `data-*`, `alt` on `<img>`, `placeholder` on `<input>` and `<textarea>`, `colspan` and
/// `rowspan` on `<td>` and `<th>`). Not `value`, `checked`, `selected`, `name`, `style`, `id`,
/// `for`, `href`, `src`, `width`, `height`, ...: each may set off something else (a live
/// property, an exclusive accordion, a label's target, a load, a resize).
pub fn attribute_allowed(tag: &str, name: &str) -> bool {
    if !INERT_TAGS.contains(&tag) {
        return false;
    }
    match name {
        "alt" => tag == "img",
        "placeholder" => matches!(tag, "input" | "textarea"),
        "colspan" | "rowspan" => matches!(tag, "td" | "th"),
        _ if matches!(tag, "input" | "textarea") => false,
        _ => {
            ATTRIBUTES.contains(&name)
                || name
                    .strip_prefix("aria-")
                    .is_some_and(|rest| !rest.is_empty())
                || name
                    .strip_prefix("data-")
                    .is_some_and(|rest| !rest.is_empty())
        }
    }
}

/// An inert position ([`UpdateReach::inert`]).
#[derive(Debug, Clone, Copy)]
struct Position {
    /// The function whose returned JSX holds it.
    function: FnId,
    template: usize,
    /// A child or `class`: the source must be primitive.
    primitive: bool,
    /// A `data-*` attribute.
    data: bool,
}

/// `const [get, set] = create(init)` ([`UpdateReach::calm_source`]).
#[derive(Debug)]
struct Signal {
    create: SymbolId,
    /// The initial value holds literals only (no function).
    calm: bool,
    /// The initial value is a primitive literal, or absent.
    primitive: bool,
    setter: Option<SymbolId>,
}

/// A binding's initializer, as [`UpdateReach::calm_source`] asks it.
#[derive(Debug)]
enum Read {
    /// `object.key`.
    Member { object: SymbolId, key: String },
    /// `callee()`.
    Call { callee: SymbolId },
}

/// A component's binding and props parameter.
#[derive(Debug, Default, Clone, Copy)]
struct Component {
    binding: Option<SymbolId>,
    param: Option<SymbolId>,
}

/// What a render site passes at a key.
#[derive(Debug)]
enum SiteValue {
    Primitive,
    Local,
    Accessor(SymbolId),
    Other,
}

/// A JSX tag of a bound component.
#[derive(Debug)]
struct Site {
    component: SymbolId,
    spread: bool,
    props: Vec<(String, SiteValue)>,
}

/// What a live update at each JSX position reaches (see the module documentation).
#[derive(Debug, Default)]
pub struct UpdateReach {
    closed: bool,
    reads_data: bool,
    positions: FxHashMap<ReferenceId, Position>,
    /// By template: whether every tracked attribute in it is a literal or a read.
    templates: Vec<bool>,
    signals: FxHashMap<SymbolId, Signal>,
    reads: FxHashMap<SymbolId, Read>,
    components: FxHashMap<FnId, Component>,
    sites: Vec<Site>,
    /// The local bindings of `createSignal` imported from `solid-js`.
    create_signal: FxHashSet<SymbolId>,
    /// References of a component binding that are a JSX tag or an `export`'s.
    tags_and_exports: FxHashSet<ReferenceId>,
    /// Callees of a call with no argument or one primitive literal.
    primitive_calls: FxHashSet<ReferenceId>,
    /// References read as a member's object.
    member_objects: FxHashSet<ReferenceId>,
}

impl UpdateReach {
    /// Whether the module is closed (see the module documentation).
    pub fn closed(&self) -> bool {
        self.closed
    }

    /// Whether `reference` sits in an inert position of the JSX `function` returns: `Some`
    /// with whether its source must be primitive.
    pub fn inert(&self, reference: ReferenceId, function: FnId) -> Option<bool> {
        if !self.closed {
            return None;
        }
        let position = self.positions.get(&reference)?;
        (position.function == function
            && self.templates[position.template]
            && !(position.data && self.reads_data))
            .then_some(position.primitive)
    }

    /// Whether the binding `symbol` of `component` holds a calm source (see the module
    /// documentation), primitive when `primitive`.
    pub fn calm_source(
        &self,
        scoping: &Scoping,
        component: FnId,
        symbol: SymbolId,
        primitive: bool,
    ) -> bool {
        match self.reads.get(&symbol) {
            Some(Read::Member { object, key }) => {
                let Some(found) = self.components.get(&component) else {
                    return false;
                };
                let (Some(binding), Some(param)) = (found.binding, found.param) else {
                    return false;
                };
                if *object != param {
                    return false;
                }
                let value_references = |symbol: SymbolId| {
                    scoping
                        .get_resolved_reference_ids(symbol)
                        .iter()
                        .copied()
                        .filter(|&reference| scoping.get_reference(reference).is_value())
                };
                if !value_references(param)
                    .all(|reference| self.member_objects.contains(&reference))
                    || !value_references(binding)
                        .all(|reference| self.tags_and_exports.contains(&reference))
                {
                    return false;
                }
                self.sites
                    .iter()
                    .filter(|site| site.component == binding)
                    .all(|site| {
                        solid_kernel::work::tick();
                        !site.spread
                            && site.props.iter().filter(|(name, _)| name == key).all(
                                |(_, value)| match value {
                                    SiteValue::Primitive => true,
                                    SiteValue::Local => !primitive,
                                    SiteValue::Accessor(accessor) => {
                                        self.calm_signal(scoping, *accessor, primitive)
                                    }
                                    SiteValue::Other => false,
                                },
                            )
                    })
            }
            Some(Read::Call { callee }) => self.calm_signal(scoping, *callee, primitive),
            None => false,
        }
    }

    fn calm_signal(&self, scoping: &Scoping, accessor: SymbolId, primitive: bool) -> bool {
        let Some(signal) = self.signals.get(&accessor) else {
            return false;
        };
        self.create_signal.contains(&signal.create)
            && signal.calm
            && (!primitive
                || signal.primitive
                    && signal.setter.is_none_or(|setter| {
                        scoping
                            .get_resolved_reference_ids(setter)
                            .iter()
                            .all(|reference| {
                                !scoping.get_reference(*reference).is_value()
                                    || self.primitive_calls.contains(reference)
                            })
                    }))
    }
}

impl CheckCx<'_, '_> {
    /// What a live update at each JSX position reaches ([`UpdateReach`]), computed on first
    /// use: one walk. Asked within the depth gate only ([`CheckCx::depth`]).
    pub fn update_reach(&self) -> &UpdateReach {
        self.shared.update_reach.get_or_init(|| {
            let program = &self.module.program;
            let scoping = &self.facts.scoping;
            let mut walk = Walk {
                scoping,
                calls: self.calls(),
                functions: vec![FnId::MODULE],
                // F4 (M11, W8): no built-in replaced or observed, no global object reached, no
                // code from a string.
                found: UpdateReach {
                    closed: Builtin::ALL
                        .iter()
                        .all(|&group| self.intrinsics().intact(group)),
                    ..UpdateReach::default()
                },
                handler_bindings: Vec::new(),
                handler_params: Vec::new(),
                function_params: FxHashMap::default(),
                event_reads: FxHashSet::default(),
                globals: FxHashSet::default(),
            };
            walk.visit_program(program);
            walk.finish();
            walk.found
        })
    }
}

/// Where JSX sits: the function whose output holds it as it is (`None`: anywhere), whether a
/// component encloses it, its template, and whether it is reached from the function's return
/// through elements alone.
#[derive(Clone, Copy)]
struct Frame {
    returned_by: Option<FnId>,
    in_component: bool,
    template: Option<usize>,
    direct: bool,
}

const LOOSE: Frame = Frame {
    returned_by: None,
    in_component: false,
    template: None,
    direct: false,
};

struct Walk<'s> {
    scoping: &'s Scoping,
    calls: &'s Calls,
    /// The functions around the walk, innermost last.
    functions: Vec<FnId>,
    found: UpdateReach,
    /// Bindings named as an event handler: each must be a function whose parameters only read
    /// the event.
    handler_bindings: Vec<SymbolId>,
    /// Parameters of a handler: each reference must be one of [`EVENT_READS`].
    handler_params: Vec<SymbolId>,
    /// A function declaration's or a `const` function's parameters (`None`: not plain names).
    function_params: FxHashMap<SymbolId, Option<Vec<SymbolId>>>,
    /// References that read the event as [`EVENT_READS`] or [`EVENT_CALLS`] allow.
    event_reads: FxHashSet<ReferenceId>,
    /// Unbound references in an allowed use.
    globals: FxHashSet<ReferenceId>,
}

/// The expression without parentheses and TypeScript's wrappers.
fn strip<'b, 'a>(expression: &'b Expression<'a>) -> &'b Expression<'a> {
    match expression {
        Expression::ParenthesizedExpression(inner) => strip(&inner.expression),
        Expression::TSAsExpression(inner) => strip(&inner.expression),
        Expression::TSSatisfiesExpression(inner) => strip(&inner.expression),
        Expression::TSNonNullExpression(inner) => strip(&inner.expression),
        Expression::TSTypeAssertion(inner) => strip(&inner.expression),
        _ => expression,
    }
}

/// A primitive literal: a string, a number (signed), a boolean, `null`, `undefined`, a
/// template with no expression. Not a `BigInt`.
fn primitive_literal(expression: &Expression<'_>) -> bool {
    match strip(expression) {
        Expression::StringLiteral(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => true,
        Expression::TemplateLiteral(template) => template.expressions.is_empty(),
        Expression::UnaryExpression(unary) => {
            matches!(
                unary.operator,
                UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus
            ) && matches!(strip(&unary.argument), Expression::NumericLiteral(_))
        }
        Expression::Identifier(identifier) => identifier.name == "undefined",
        _ => false,
    }
}

/// Literals only, nested in array and object literals with static keys (no function, method,
/// accessor, spread or name).
fn literal_value(expression: &Expression<'_>) -> bool {
    solid_kernel::work::tick();
    if primitive_literal(expression) {
        return true;
    }
    match strip(expression) {
        Expression::ArrayExpression(array) => array.elements.iter().all(|element| match element {
            ArrayExpressionElement::SpreadElement(_) => false,
            ArrayExpressionElement::Elision(_) => true,
            element => element.as_expression().is_some_and(literal_value),
        }),
        Expression::ObjectExpression(object) => {
            object.properties.iter().all(|property| match property {
                ObjectPropertyKind::ObjectProperty(property) => {
                    !property.shorthand
                        && property.key.as_expression().is_none()
                        && literal_value(&property.value)
                }
                ObjectPropertyKind::MethodProperty(_) | ObjectPropertyKind::SpreadProperty(_) => {
                    false
                }
            })
        }
        _ => false,
    }
}

/// A string that names a `transition` or an `animation`, in any case.
fn names_motion(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.contains("transition") || text.contains("animation")
}

/// Events a handler may listen to: what a person does (a click, a key, an edit, focus), never
/// what a change of style, layout or state dispatches (`transition*`, `animation*`, `toggle`,
/// `beforetoggle`, `slotchange`, `scroll`, `load`, `mouseover`, ...).
pub const EVENTS: &[&str] = &[
    "auxclick",
    "beforeinput",
    "blur",
    "change",
    "click",
    "compositionend",
    "compositionstart",
    "compositionupdate",
    "contextmenu",
    "copy",
    "cut",
    "dblclick",
    "doubleclick",
    "focus",
    "focusin",
    "focusout",
    "input",
    "keydown",
    "keypress",
    "keyup",
    "mousedown",
    "mouseup",
    "paste",
    "pointerdown",
    "pointerup",
    "reset",
    "submit",
    "touchend",
    "touchstart",
];

impl<'a> Walk<'_> {
    /// The parameters' bindings, when each is a plain name (no pattern, default or rest).
    fn plain_params(params: &FormalParameters<'a>) -> Option<Vec<SymbolId>> {
        if params.rest.is_some() {
            return None;
        }
        params
            .items
            .iter()
            .map(|param| match &param.pattern {
                BindingPattern::BindingIdentifier(identifier) if param.initializer.is_none() => {
                    identifier.symbol_id.get()
                }
                _ => None,
            })
            .collect()
    }

    fn resolved(&self, identifier: &IdentifierReference<'_>) -> Option<SymbolId> {
        identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
    }

    fn unbound(&self, identifier: &IdentifierReference<'_>) -> bool {
        identifier
            .reference_id
            .get()
            .is_some_and(|reference| self.scoping.get_reference(reference).symbol_id().is_none())
    }

    /// A literal, or the read of a bound name nothing writes (a written one would show its new
    /// value when the effect it shares with the fixed position runs again).
    fn calm_leaf(&self, expression: &Expression<'_>) -> bool {
        primitive_literal(expression)
            || matches!(strip(expression), Expression::Identifier(identifier)
                if self.resolved(identifier).is_some_and(|symbol| self.unwritten(symbol)))
    }

    fn unwritten(&self, symbol: SymbolId) -> bool {
        self.scoping
            .get_resolved_reference_ids(symbol)
            .iter()
            .all(|&reference| !self.scoping.get_reference(reference).is_write())
    }

    fn name(&mut self, name: &str) {
        if BANNED_NAMES.contains(&name) {
            self.found.closed = false;
        }
        if DATA_READERS.contains(&name) {
            self.found.reads_data = true;
        }
    }

    fn new_template(&mut self) -> usize {
        self.found.templates.push(true);
        self.found.templates.len() - 1
    }

    /// The handlers' parameters read the event only; each handler binding is a function so
    /// checked.
    fn finish(&mut self) {
        let scoping = self.scoping;
        for &binding in &self.handler_bindings {
            solid_kernel::work::tick();
            let reassigned = scoping
                .get_resolved_reference_ids(binding)
                .iter()
                .any(|&reference| scoping.get_reference(reference).is_write());
            match self.function_params.get(&binding) {
                Some(Some(params)) if !reassigned => {
                    self.handler_params.extend(params.iter().copied());
                }
                _ => self.found.closed = false,
            }
        }
        for &param in &self.handler_params {
            for reference in scoping.get_resolved_reference_ids(param) {
                solid_kernel::work::tick();
                if scoping.get_reference(*reference).is_value()
                    && !self.event_reads.contains(reference)
                {
                    self.found.closed = false;
                }
            }
        }
    }

    /// An expression whose value the enclosing JSX or function returns as it is: JSX met through
    /// parentheses and TypeScript's wrappers is placed in `frame`, through the operators that
    /// pass a value on in `frame` but not directly, any other is loose.
    fn returned(&mut self, expression: &Expression<'a>, frame: Frame) {
        let indirect = Frame {
            direct: false,
            template: None,
            ..frame
        };
        match expression {
            Expression::JSXElement(element) => self.element(element, frame),
            Expression::JSXFragment(fragment) => {
                let template = frame.template.unwrap_or_else(|| self.new_template());
                self.children(
                    &fragment.children,
                    Frame {
                        template: Some(template),
                        ..frame
                    },
                );
            }
            Expression::ParenthesizedExpression(inner) => self.returned(&inner.expression, frame),
            Expression::TSAsExpression(inner) => self.returned(&inner.expression, frame),
            Expression::TSSatisfiesExpression(inner) => self.returned(&inner.expression, frame),
            Expression::TSNonNullExpression(inner) => self.returned(&inner.expression, frame),
            Expression::TSTypeAssertion(inner) => self.returned(&inner.expression, frame),
            Expression::ConditionalExpression(conditional) => {
                self.visit_expression(&conditional.test);
                self.returned(&conditional.consequent, indirect);
                self.returned(&conditional.alternate, indirect);
            }
            Expression::LogicalExpression(logical) => {
                self.returned(&logical.left, indirect);
                self.returned(&logical.right, indirect);
            }
            Expression::SequenceExpression(sequence) => {
                if let Some((last, rest)) = sequence.expressions.split_last() {
                    for expression in rest {
                        self.visit_expression(expression);
                    }
                    self.returned(last, indirect);
                }
            }
            _ => self.visit_expression(expression),
        }
    }

    /// An `on…` attribute: what it listens to, and what its handler is.
    fn handler(&mut self, attribute: &JSXAttribute<'a>) {
        let event = match &attribute.name {
            JSXAttributeName::Identifier(name) => name.name.strip_prefix("on").unwrap_or(""),
            JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
        };
        if !EVENTS.contains(&event.to_ascii_lowercase().as_str()) {
            self.found.closed = false;
        }
        let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
            // `onclick="code"`: code the attribute's text holds.
            self.found.closed = false;
            return;
        };
        let Some(expression) = container.expression.as_expression() else {
            return;
        };
        match strip(expression) {
            Expression::ArrowFunctionExpression(arrow) => match Self::plain_params(&arrow.params) {
                Some(params) => self.handler_params.extend(params),
                None => self.found.closed = false,
            },
            Expression::FunctionExpression(function) => {
                match Self::plain_params(&function.params) {
                    Some(params) => self.handler_params.extend(params),
                    None => self.found.closed = false,
                }
            }
            Expression::Identifier(identifier) => match self.resolved(identifier) {
                Some(symbol) => self.handler_bindings.push(symbol),
                None => self.found.closed = false,
            },
            _ => self.found.closed = false,
        }
    }

    /// An inline `style`: a string or an object literal with static keys, naming no
    /// `transition` or `animation`.
    fn style(&mut self, value: Option<&JSXAttributeValue<'a>>) {
        let calm = match value {
            None => true,
            Some(JSXAttributeValue::StringLiteral(text)) => {
                text.value.as_str().is_some_and(|text| !names_motion(text))
            }
            Some(JSXAttributeValue::ExpressionContainer(container)) => {
                match container.expression.as_expression().map(strip) {
                    None => true,
                    Some(Expression::StringLiteral(text)) => {
                        text.value.as_str().is_some_and(|text| !names_motion(text))
                    }
                    Some(Expression::ObjectExpression(object)) => {
                        object.properties.iter().all(|property| match property {
                            ObjectPropertyKind::ObjectProperty(property) => {
                                property.key.as_expression().is_none()
                                    && property.key.static_name().is_some_and(|name| {
                                        name.as_str().is_some_and(|name| !names_motion(name))
                                    })
                            }
                            _ => false,
                        })
                    }
                    Some(_) => false,
                }
            }
            Some(_) => false,
        };
        if !calm {
            self.found.closed = false;
        }
    }

    fn element(&mut self, element: &JSXElement<'a>, frame: Frame) {
        let opening = &element.opening_element;
        let tag = match &opening.name {
            JSXElementName::Identifier(name) => Some(name.name.as_str()),
            _ => None,
        };
        match &opening.name {
            JSXElementName::Identifier(name)
                if name.name.contains('-') || OPENING_TAGS.contains(&name.name.as_str()) =>
            {
                self.found.closed = false;
            }
            JSXElementName::NamespacedName(_) | JSXElementName::ThisExpression(_) => {
                self.found.closed = false;
            }
            JSXElementName::IdentifierReference(identifier) => {
                if let Some(component) = self.resolved(identifier) {
                    self.site(component, opening);
                }
            }
            _ => {}
        }
        // Every attribute and child expression a literal or a read (handlers included), and
        // every tracked attribute so for the template.
        let mut calm_element = true;
        let mut calm_template = true;
        for attribute in &opening.attributes {
            match attribute {
                JSXAttributeItem::SpreadAttribute(_) => {
                    self.found.closed = false;
                    calm_element = false;
                    calm_template = false;
                }
                JSXAttributeItem::Attribute(attribute) => {
                    let local = match &attribute.name {
                        JSXAttributeName::Identifier(name) => name.name.as_str(),
                        JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
                    };
                    let given_away = match &attribute.name {
                        JSXAttributeName::Identifier(name) => {
                            matches!(name.name.as_str(), "ref" | "is")
                        }
                        JSXAttributeName::NamespacedName(name) => {
                            name.namespace.name == "use" || name.name.name == "is"
                        }
                    };
                    if given_away {
                        self.found.closed = false;
                    }
                    let handler = untracked_attribute(&attribute.name) && local != "ref";
                    if handler {
                        self.handler(attribute);
                    }
                    if local.eq_ignore_ascii_case("style") {
                        self.style(attribute.value.as_ref());
                    }
                    let calm = match &attribute.value {
                        None | Some(JSXAttributeValue::StringLiteral(_)) => true,
                        Some(JSXAttributeValue::ExpressionContainer(container)) => container
                            .expression
                            .as_expression()
                            .is_none_or(|expression| self.calm_leaf(expression)),
                        Some(_) => false,
                    };
                    calm_element &= calm;
                    if !handler {
                        calm_template &= calm;
                    }
                }
            }
        }
        for child in &element.children {
            match child {
                JSXChild::ExpressionContainer(container) => {
                    if let Some(expression) = container.expression.as_expression() {
                        calm_element &= self.calm_leaf(expression);
                    }
                }
                JSXChild::Spread(_) => calm_element = false,
                JSXChild::Text(_) | JSXChild::Element(_) | JSXChild::Fragment(_) => {}
            }
        }
        let template = match tag {
            Some(_) => {
                let template = frame.template.unwrap_or_else(|| self.new_template());
                if !calm_template {
                    self.found.templates[template] = false;
                }
                Some(template)
            }
            None => None,
        };
        // The inert positions: bare reads at an allowed attribute or child.
        if let (Some(tag), Some(template), Some(function)) = (tag, template, frame.returned_by)
            && frame.direct
            && !frame.in_component
            && calm_element
        {
            for attribute in &opening.attributes {
                let JSXAttributeItem::Attribute(attribute) = attribute else {
                    continue;
                };
                let (
                    JSXAttributeName::Identifier(name),
                    Some(JSXAttributeValue::ExpressionContainer(container)),
                ) = (&attribute.name, &attribute.value)
                else {
                    continue;
                };
                let name = name.name.as_str();
                if !attribute_allowed(tag, name) {
                    continue;
                }
                if let Some(Expression::Identifier(identifier)) =
                    container.expression.as_expression().map(strip)
                    && self.resolved(identifier).is_some()
                    && let Some(reference) = identifier.reference_id.get()
                {
                    self.found.positions.insert(
                        reference,
                        Position {
                            function,
                            template,
                            primitive: name == "class",
                            data: name.starts_with("data-"),
                        },
                    );
                }
            }
            if TEXT_TAGS.contains(&tag) {
                for child in &element.children {
                    if let JSXChild::ExpressionContainer(container) = child
                        && let Some(Expression::Identifier(identifier)) =
                            container.expression.as_expression().map(strip)
                        && self.resolved(identifier).is_some()
                        && let Some(reference) = identifier.reference_id.get()
                    {
                        self.found.positions.insert(
                            reference,
                            Position {
                                function,
                                template,
                                primitive: true,
                                data: false,
                            },
                        );
                    }
                }
            }
        }
        // The walk: names, attribute values (JSX there is loose), children.
        self.visit_jsx_element_name(&opening.name);
        if let Some(closing) = &element.closing_element
            && let JSXElementName::IdentifierReference(identifier) = &closing.name
        {
            self.tag_reference(identifier);
            self.visit_jsx_element_name(&closing.name);
        }
        for attribute in &opening.attributes {
            match attribute {
                JSXAttributeItem::SpreadAttribute(spread) => {
                    self.visit_expression(&spread.argument)
                }
                JSXAttributeItem::Attribute(attribute) => match &attribute.value {
                    Some(JSXAttributeValue::ExpressionContainer(container)) => {
                        if let Some(expression) = container.expression.as_expression() {
                            self.returned(expression, LOOSE);
                        }
                    }
                    Some(value) => self.visit_jsx_attribute_value(value),
                    None => {}
                },
            }
        }
        let inside = match template {
            Some(template) => Frame {
                template: Some(template),
                ..frame
            },
            None => Frame {
                in_component: true,
                template: None,
                ..frame
            },
        };
        self.children(&element.children, inside);
    }

    fn tag_reference(&mut self, identifier: &IdentifierReference<'_>) {
        if let Some(reference) = identifier.reference_id.get() {
            self.found.tags_and_exports.insert(reference);
        }
    }

    /// A component's tag: what it passes at each key.
    fn site(&mut self, component: SymbolId, opening: &JSXOpeningElement<'a>) {
        if let JSXElementName::IdentifierReference(identifier) = &opening.name {
            self.tag_reference(identifier);
        }
        let mut site = Site {
            component,
            spread: false,
            props: Vec::new(),
        };
        for attribute in &opening.attributes {
            match attribute {
                JSXAttributeItem::SpreadAttribute(_) => site.spread = true,
                JSXAttributeItem::Attribute(attribute) => {
                    let name = match &attribute.name {
                        JSXAttributeName::Identifier(name) => name.name.to_string(),
                        JSXAttributeName::NamespacedName(name) => {
                            format!("{}:{}", name.namespace.name, name.name.name)
                        }
                    };
                    let value = match &attribute.value {
                        None | Some(JSXAttributeValue::StringLiteral(_)) => SiteValue::Primitive,
                        Some(JSXAttributeValue::ExpressionContainer(container)) => {
                            match container.expression.as_expression() {
                                None => SiteValue::Primitive,
                                Some(expression) if primitive_literal(expression) => {
                                    SiteValue::Primitive
                                }
                                Some(expression) => match strip(expression) {
                                    Expression::Identifier(identifier) => {
                                        match self.resolved(identifier) {
                                            Some(symbol) if self.unwritten(symbol) => {
                                                SiteValue::Local
                                            }
                                            _ => SiteValue::Other,
                                        }
                                    }
                                    Expression::CallExpression(call)
                                        if call.arguments.is_empty() =>
                                    {
                                        match &call.callee {
                                            Expression::Identifier(callee) => {
                                                match self.resolved(callee) {
                                                    Some(symbol) => SiteValue::Accessor(symbol),
                                                    None => SiteValue::Other,
                                                }
                                            }
                                            _ => SiteValue::Other,
                                        }
                                    }
                                    _ => SiteValue::Other,
                                },
                            }
                        }
                        Some(_) => SiteValue::Other,
                    };
                    site.props.push((name, value));
                }
            }
        }
        self.found.sites.push(site);
    }

    fn children(&mut self, children: &[JSXChild<'a>], frame: Frame) {
        let indirect = Frame {
            direct: false,
            template: None,
            ..frame
        };
        for child in children {
            match child {
                JSXChild::Element(element) => self.element(element, frame),
                JSXChild::Fragment(fragment) => self.children(&fragment.children, frame),
                JSXChild::ExpressionContainer(container) => {
                    if let Some(expression) = container.expression.as_expression() {
                        self.returned(expression, indirect);
                    }
                }
                JSXChild::Spread(spread) => self.visit_expression(&spread.expression),
                JSXChild::Text(_) => {}
            }
        }
    }

    /// The uses of an unbound name, a handler's event, or a member's object this expression
    /// makes allowed (see the module documentation), before its parts are walked.
    fn allow(&mut self, expression: &Expression<'a>) {
        match expression {
            Expression::Identifier(identifier)
                if matches!(identifier.name.as_str(), "undefined" | "NaN" | "Infinity") =>
            {
                if let Some(reference) = identifier.reference_id.get() {
                    self.globals.insert(reference);
                }
            }
            Expression::StaticMemberExpression(member) => {
                if let Expression::Identifier(object) = &member.object
                    && let Some(reference) = object.reference_id.get()
                {
                    self.found.member_objects.insert(reference);
                    let name = object.name.as_str();
                    if self.unbound(object)
                        && (GLOBAL_MEMBERS.contains(&name)
                            || name == "Array" && member.property.name == "isArray")
                    {
                        self.globals.insert(reference);
                    }
                }
                // The event's reads: `e.key`, `e.target.value`, ...
                let mut chain = vec![member.property.name.as_str()];
                let mut object = &member.object;
                while let Expression::StaticMemberExpression(inner) = object {
                    chain.push(inner.property.name.as_str());
                    object = &inner.object;
                }
                chain.reverse();
                if let Expression::Identifier(event) = object
                    && EVENT_READS.contains(&chain.as_slice())
                    && let Some(reference) = event.reference_id.get()
                {
                    self.event_reads.insert(reference);
                }
            }
            Expression::CallExpression(call) => match &call.callee {
                Expression::Identifier(callee) => {
                    if let Some(reference) = callee.reference_id.get() {
                        if call.arguments.is_empty()
                            || call.arguments.len() == 1
                                && call.arguments[0]
                                    .as_expression()
                                    .is_some_and(primitive_literal)
                        {
                            self.found.primitive_calls.insert(reference);
                        }
                        let name = callee.name.as_str();
                        let function_first = call.arguments.first().is_some_and(|first| {
                            matches!(
                                first.as_expression().map(strip),
                                Some(
                                    Expression::ArrowFunctionExpression(_)
                                        | Expression::FunctionExpression(_)
                                )
                            )
                        });
                        let allowed = match name {
                            "setTimeout" | "setInterval" | "queueMicrotask" => function_first,
                            _ => GLOBAL_CALLS.contains(&name),
                        };
                        if self.unbound(callee) && allowed {
                            self.globals.insert(reference);
                        }
                    }
                }
                Expression::StaticMemberExpression(member)
                    if call.arguments.is_empty()
                        && EVENT_CALLS.contains(&member.property.name.as_str()) =>
                {
                    if let Expression::Identifier(event) = &member.object
                        && let Some(reference) = event.reference_id.get()
                    {
                        self.event_reads.insert(reference);
                    }
                }
                _ => {}
            },
            Expression::NewExpression(new) => {
                if let Expression::Identifier(callee) = &new.callee
                    && self.unbound(callee)
                    && GLOBAL_CONSTRUCTORS.contains(&callee.name.as_str())
                    && let Some(reference) = callee.reference_id.get()
                {
                    self.globals.insert(reference);
                }
            }
            _ => {}
        }
    }

    /// A declarator: a binding's read ([`Read`]), a `const` function's binding and parameters,
    /// a signal.
    fn declarator(&mut self, declarator: &VariableDeclarator<'a>, constant: bool) {
        let Some(init) = &declarator.init else {
            return;
        };
        let init = strip(init);
        match &declarator.id {
            BindingPattern::BindingIdentifier(binding) => {
                let Some(symbol) = binding.symbol_id.get() else {
                    return;
                };
                match init {
                    Expression::StaticMemberExpression(member) => {
                        if let Expression::Identifier(object) = &member.object
                            && let Some(object) = self.resolved(object)
                        {
                            self.found.reads.insert(
                                symbol,
                                Read::Member {
                                    object,
                                    key: member.property.name.to_string(),
                                },
                            );
                        }
                    }
                    Expression::CallExpression(call) if call.arguments.is_empty() => {
                        if let Expression::Identifier(callee) = &call.callee
                            && let Some(callee) = self.resolved(callee)
                        {
                            self.found.reads.insert(symbol, Read::Call { callee });
                        }
                    }
                    Expression::ArrowFunctionExpression(arrow) if constant => {
                        let params = Self::plain_params(&arrow.params);
                        self.component(arrow.node_id(), symbol, params.as_deref());
                        self.function_params.insert(symbol, params);
                    }
                    Expression::FunctionExpression(function) if constant => {
                        let params = Self::plain_params(&function.params);
                        self.component(function.node_id(), symbol, params.as_deref());
                        self.function_params.insert(symbol, params);
                    }
                    _ => {}
                }
            }
            BindingPattern::ArrayPattern(pattern) if constant => {
                let Expression::CallExpression(call) = init else {
                    return;
                };
                let Expression::Identifier(callee) = &call.callee else {
                    return;
                };
                let Some(create) = self.resolved(callee) else {
                    return;
                };
                if pattern.rest.is_some() || call.arguments.len() > 1 || pattern.elements.len() > 2
                {
                    return;
                }
                let binding = |element: Option<&ArrayPatternElement<'a>>| match element {
                    Some(ArrayPatternElement::BindingIdentifier(identifier)) => {
                        identifier.symbol_id.get().map(Some)
                    }
                    None | Some(ArrayPatternElement::Elision(_)) => Some(None),
                    Some(_) => None,
                };
                let (Some(Some(accessor)), Some(setter)) = (
                    binding(pattern.elements.first()),
                    binding(pattern.elements.get(1)),
                ) else {
                    return;
                };
                let init = call
                    .arguments
                    .first()
                    .map(|argument| argument.as_expression());
                let (calm, primitive) = match init {
                    None => (true, true),
                    Some(Some(init)) => (literal_value(init), primitive_literal(init)),
                    Some(None) => (false, false),
                };
                self.found.signals.insert(
                    accessor,
                    Signal {
                        create,
                        calm,
                        primitive,
                        setter,
                    },
                );
            }
            _ => {}
        }
    }

    fn component(
        &mut self,
        node: oxc_syntax::node::NodeId,
        binding: SymbolId,
        params: Option<&[SymbolId]>,
    ) {
        if let Some(id) = self.calls.function(node) {
            self.found.components.insert(
                id,
                Component {
                    binding: Some(binding),
                    param: params.and_then(|params| params.first().copied()),
                },
            );
        }
    }
}

impl<'a> Visit<'a> for Walk<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        self.allow(expression);
        walk::walk_expression(self, expression);
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let Some(reference) = identifier.reference_id.get() else {
            return;
        };
        let found = self.scoping.get_reference(reference);
        if !found.is_value() {
            return;
        }
        let name = identifier.name.as_str();
        if BANNED_REFERENCES.contains(&name) {
            self.found.closed = false;
        }
        self.name(name);
        if found.symbol_id().is_none() && !self.globals.contains(&reference) {
            self.found.closed = false;
        }
    }

    fn visit_identifier_name(&mut self, name: &IdentifierName<'a>) {
        self.name(name.name.as_str());
    }

    fn visit_property_key(&mut self, key: &PropertyKey<'a>) {
        match key {
            PropertyKey::StaticIdentifier(_)
            | PropertyKey::StaticStringLiteral(_)
            | PropertyKey::StaticNumericLiteral(_)
            | PropertyKey::StaticBigIntLiteral(_)
            | PropertyKey::PrivateIdentifier(_) => {}
            // Computed: a literal only.
            _ => {
                let literal = key.as_expression().is_some_and(|expression| {
                    matches!(
                        strip(expression),
                        Expression::StringLiteral(_) | Expression::NumericLiteral(_)
                    ) || matches!(strip(expression), Expression::TemplateLiteral(template)
                        if template.expressions.is_empty())
                });
                if !literal {
                    self.found.closed = false;
                }
            }
        }
        if let Some(name) = key
            .static_name()
            .and_then(|name| name.as_str().map(str::to_owned))
        {
            self.name(&name);
        }
        walk::walk_property_key(self, key);
    }

    fn visit_computed_member_expression(&mut self, member: &ComputedMemberExpression<'a>) {
        match strip(&member.expression) {
            Expression::NumericLiteral(_) => {}
            Expression::StringLiteral(text) => match text.value.as_str() {
                Some(text) => self.name(text),
                None => self.found.closed = false,
            },
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                match template.single_quasi().and_then(|text| text.as_str()) {
                    Some(text) => self.name(text),
                    None => self.found.closed = false,
                }
            }
            _ => self.found.closed = false,
        }
        walk::walk_computed_member_expression(self, member);
    }

    // A `javascript:` URL is code a click runs.
    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        if literal
            .value
            .as_str()
            .is_none_or(|text| text.to_ascii_lowercase().contains("javascript:"))
        {
            self.found.closed = false;
        }
    }

    fn visit_template_element(&mut self, element: &TemplateElement<'a>) {
        if element
            .value
            .raw
            .to_ascii_lowercase()
            .contains("javascript:")
        {
            self.found.closed = false;
        }
    }

    fn visit_this_expression(&mut self, _: &ThisExpression) {
        self.found.closed = false;
    }

    fn visit_import_expression(&mut self, expression: &ImportExpression<'a>) {
        self.found.closed = false;
        walk::walk_import_expression(self, expression);
    }

    fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
        if unary.operator == UnaryOperator::Delete {
            self.found.closed = false;
        }
        walk::walk_unary_expression(self, unary);
    }

    fn visit_import_declaration(&mut self, declaration: &ImportDeclaration<'a>) {
        if declaration.source.value == "solid-js"
            && let Some(specifiers) = &declaration.specifiers
        {
            for specifier in specifiers {
                if let ImportDeclarationSpecifier::ImportSpecifier(specifier) = specifier
                    && specifier.imported.name() == "createSignal"
                    && let Some(local) = specifier.local.symbol_id.get()
                {
                    self.found.create_signal.insert(local);
                }
            }
        }
        walk::walk_import_declaration(self, declaration);
    }

    fn visit_export_named_declaration(&mut self, declaration: &ExportNamedDeclaration<'a>) {
        for specifier in &declaration.specifiers {
            if let ModuleExportName::IdentifierReference(local) = &specifier.local {
                self.tag_reference(local);
            }
        }
        walk::walk_export_named_declaration(self, declaration);
    }

    fn visit_export_default_declaration(&mut self, declaration: &ExportDefaultDeclaration<'a>) {
        if let Some(Expression::Identifier(identifier)) = declaration.declaration.as_expression() {
            self.tag_reference(identifier);
        }
        walk::walk_export_default_declaration(self, declaration);
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        let constant = declaration.kind == VariableDeclarationKind::Const;
        for declarator in &declaration.declarations {
            self.declarator(declarator, constant);
        }
        walk::walk_variable_declaration(self, declaration);
    }

    // JSX met anywhere else: loose.
    fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
        self.element(element, LOOSE);
    }

    fn visit_jsx_fragment(&mut self, fragment: &JSXFragment<'a>) {
        self.children(&fragment.children, LOOSE);
    }

    fn visit_return_statement(&mut self, statement: &ReturnStatement<'a>) {
        let Some(argument) = &statement.argument else {
            return;
        };
        let frame = Frame {
            returned_by: self.functions.last().copied(),
            in_component: false,
            template: None,
            direct: true,
        };
        self.returned(argument, frame);
    }

    fn visit_function(&mut self, function: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        let id = self.calls.function(function.node_id());
        if function.r#type == FunctionType::FunctionDeclaration
            && let Some(binding) = function.id.as_ref().and_then(|id| id.symbol_id.get())
        {
            let params = Self::plain_params(&function.params);
            self.component(function.node_id(), binding, params.as_deref());
            self.function_params.insert(binding, params);
        }
        let functions = self.functions.len();
        self.functions.push(id.unwrap_or(FnId::MODULE));
        walk::walk_function(self, function, flags);
        self.functions.truncate(functions);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &ArrowFunctionExpression<'a>) {
        let functions = self.functions.len();
        let id = self.calls.function(arrow.node_id());
        self.functions.push(id.unwrap_or(FnId::MODULE));
        self.visit_formal_parameters(&arrow.params);
        match arrow.body.as_function_body() {
            Some(body) => self.visit_function_body(body),
            None => {
                if let Some(body) = arrow.body.as_expression() {
                    let frame = Frame {
                        returned_by: id,
                        in_component: false,
                        template: None,
                        direct: true,
                    };
                    self.returned(body, frame);
                }
            }
        }
        self.functions.truncate(functions);
    }
}

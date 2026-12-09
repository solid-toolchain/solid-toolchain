//! The render fact of one native element in one output mode ([`Effective`]), read from the same
//! attribute planning the emitters lay the element out with ([`super::dom`], [`super::ssr`],
//! [`super::universal`]).

use oxc_span::Span;

use super::dom::{
    self, Disposition, DomAttrOptions, PlanValue, Synthesized, WriteShape, promoted_children,
};
use super::ssr::{self, Classified, WriteForm};
use super::universal;
use super::writers::Reasons;
use crate::{
    AttrSlot, ChildrenSource, Confident, ConfidentValue, Element, ExprRef, InlineValue, PlanExpr,
    SpreadEntry, SpreadValue,
};

/// An output mode: what the emitters are asked to generate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// `generate: "dom"`.
    Dom,
    /// `generate: "dom"`, `hydratable: true`.
    DomHydratable,
    /// `generate: "ssr"`.
    Ssr,
    /// `generate: "ssr"`, `hydratable: true`.
    SsrHydratable,
    /// `generate: "universal"`: every native element is its renderer's.
    Universal,
}

impl Mode {
    pub const ALL: [Mode; 5] = [
        Mode::Dom,
        Mode::DomHydratable,
        Mode::Ssr,
        Mode::SsrHydratable,
        Mode::Universal,
    ];

    pub fn hydratable(self) -> bool {
        matches!(self, Mode::DomHydratable | Mode::SsrHydratable)
    }

    pub fn server(self) -> bool {
        matches!(self, Mode::Ssr | Mode::SsrHydratable)
    }
}

/// The output options besides the mode that change what an element writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModeOptions {
    /// Dev output (`setStatefulProperty`).
    pub dev: bool,
    /// `inlineStyles`.
    pub inline_styles: bool,
    /// `delegateEvents`.
    pub delegate_events: bool,
    /// Events delegated beyond the built-in list.
    pub delegated_events: Vec<String>,
    /// `effectWrapper` is on: reactive values are bound in an effect.
    pub effect_wrapper: bool,
}

impl Default for ModeOptions {
    /// The compiler's defaults.
    fn default() -> Self {
        Self {
            dev: false,
            inline_styles: true,
            delegate_events: true,
            delegated_events: Vec::new(),
            effect_wrapper: true,
        }
    }
}

/// Which planning lays the element out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renderer {
    /// The DOM template transform.
    Dom,
    /// The server's string templates.
    Server,
    /// The universal renderer (`generate: "universal"`, or a universal element of dynamic
    /// mode in any mode).
    Universal,
}

/// Where an element sits in its template, which changes what some modes emit for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    /// It is the root of a template of its own (a JSX root, a component's or a fragment's
    /// child): the DOM leaves a namespace root's `xmlns` to the template's wrapper.
    pub template_root: bool,
    /// A hydrating client adopts it as the server rendered it, without a template: it is a
    /// server-only root or a document shell root (`html`, `head`, `body`), or inside one.
    pub adopted: bool,
    /// No `select` may be open around it (`false`, the default, where one may: the parsers
    /// disagree on an `option`'s children there, [`parser_keeps`]).
    pub outside_select: bool,
    /// A `p` may be open around it in button scope (review 3 of lane B, B5): an ancestor in its
    /// template is a `p` with no `button`, table cell, `table`, `caption`, `object`, `applet`,
    /// `marquee`, `template` or `html` between, or the template is the server's markup (a
    /// caller may write it inside a `p`). A `<div>` or `<p>` start tag in its children then
    /// closes that `p`, and what follows leaves the element. `false` (the default) only where
    /// none may.
    pub p_open: bool,
}

/// Whether a `p` may be open around the children of `tag` (an element `p_open` says of):
/// it opens one, a scope boundary of "has a `p` element in button scope" hides any, and any
/// other element keeps what is open around it (review 3 of lane B, B5).
pub(super) fn p_open_in(tag: &str, p_open: bool) -> bool {
    if tag.eq_ignore_ascii_case("p") {
        true
    } else if one_of(
        tag,
        &[
            "button", "applet", "caption", "html", "table", "td", "th", "marquee", "object",
            "template",
        ],
    ) {
        false
    } else {
        p_open
    }
}

/// What one native element writes in one mode.
///
/// Every affirmative answer agrees with what the mode emits and runs, and is given only in the
/// confident core (see the module documentation of [`super`]): an element with no spread (nor
/// a client `ref` or custom element anywhere in its module), one writer per sink in
/// every spelling, a value known at compile time; of the server's markup (on a hydrating
/// client too), no raw server HTML in the module and no JSX in an attribute value of the
/// family, and no content writer but a text content operation of a string or a number known
/// at compile time (never a `<selectedcontent>`'s, which the platform fills).
/// Elsewhere the answer is [`Fate::Unknown`] or [`ContentWriter::Unknown`].
#[derive(Clone, Debug, PartialEq)]
pub struct Effective {
    pub mode: Mode,
    pub renderer: Renderer,
    /// `DomHydratable`: the client adopts the server's markup for this element without a
    /// template of its own ([`Placement::adopted`]); its attributes are then unknown.
    pub adopted: bool,
    /// The element has a spread: `attributes` are its spread's entries (props and sources, in
    /// source order), and its `ref`s after them; the runtime's `spread` applies them.
    pub spread: bool,
    /// One per attribute as written, in source order: `Element::attrs`, or, with a spread, the
    /// spread's entries followed by the element's refs.
    pub attributes: Vec<EffectiveAttr>,
    /// Writes no single attribute owns: the `style` the DOM merges static styles into.
    pub merged: Vec<Write>,
    /// What provides the element's content.
    pub content: Content,
}

/// One attribute as written, and what the mode makes of it.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectiveAttr {
    /// As written (`prop:href`, `onClick`, `children`); `...` for a spread source.
    pub name: String,
    pub span: Span,
    pub fate: Fate,
    /// What it compiles to, in order; empty when it writes nothing (its fate says why). A style
    /// or class object can split into several writes. With [`Fate::Unknown`], the operations
    /// the output performs, whose result is not known.
    pub writes: Vec<Write>,
    /// `false`: the output holds no copy of its value's code (nor of the JSX in it). `true`
    /// claims nothing: the output may hold it, whether or not it runs (a shadowed spread
    /// prop's getter, a spread's `children` the runtime skips, a statically adopted element).
    pub emitted: bool,
}

impl EffectiveAttr {
    /// Its writes are output and nothing later is known to replace them.
    pub fn is_final(&self) -> bool {
        self.fate == Fate::Final
    }

    /// Whether its value is evaluated in this mode (written, or read by a spread's runtime)
    /// when the element is built; `None` when that is not known. Whether the element is built
    /// at all (its root's code runs: not in a dead branch, `false && <b/>`, `<Show
    /// when={false}>`) is not answered.
    pub fn evaluated(&self) -> Option<bool> {
        match self.fate {
            Fate::Final | Fate::MaybeOverridden => Some(!self.writes.is_empty()),
            Fate::MergedInto(_) => Some(true),
            Fate::ShadowedBy(_) | Fate::Omitted(_) => Some(false),
            Fate::Unknown { evaluated } => evaluated,
        }
    }
}

/// Whether an attribute's writes are the last of their targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Written, and the last writer of its target(s).
    Final,
    /// A later attribute (its index in [`Effective::attributes`]) writes the same target: this
    /// one is dropped, its value never evaluated. (A planning stage's answer: outside the
    /// confident core, never returned; the fact says `Unknown { evaluated: Some(false) }`.)
    ShadowedBy(usize),
    /// Joined into another write: a static `class` into the first `class` (its index), a
    /// static `style` into the merged `style` ([`Effective::merged`], `None`).
    MergedInto(Option<usize>),
    /// A spread source a later spread entry that writes (a source, a prop, a key) may override
    /// at runtime: which of its keys survive is not known (a spread prop's fate is
    /// [`Fate::Unknown`]: any source may hold its key). [`Fate::Final`] on a source: no later
    /// entry writes. (A planning stage's answer: a spread element's facts are unknown, so it is
    /// never returned.)
    MaybeOverridden,
    /// Nothing is written in this mode.
    Omitted(Omission),
    /// Whether its writes reach their sink last is not known (see [`Effective`]); `evaluated`
    /// is whether its value is evaluated, when known.
    Unknown { evaluated: Option<bool> },
}

/// Why an attribute writes nothing in a mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Omission {
    /// `$key` on a fresh client: server markup identity (a hydrating client adopts the
    /// server's `_key`: unknown there).
    Key,
    /// `xmlns` on a namespace root, which its wrapper declares (a hydrating client adopts the
    /// server's: unknown there).
    Xmlns,
    /// `$ServerOnly` (a marker), or its element on a hydrating client.
    ServerOnly,
    /// `prop:` on the server: a client property; in a server spread, also a stateful property
    /// written beside its default (`checked` beside `defaultChecked`), which the default's
    /// attribute stands for.
    ClientProperty,
    /// An event handler on the server, or `ref` in a server spread.
    ServerEvent,
    /// A value that folds to `false`.
    False,
    /// An empty style object, or a class object whose every property is falsy.
    Empty,
    /// A child property written without a value (on the server).
    BareChildProperty,
    /// Content that JSX children replace: `textContent` on the DOM, a child property or a
    /// spread's `children` on the server.
    BesideJsxChildren,
    /// `children` on a void element.
    Void,
    /// A `ref` in a server spread that calls nothing: the server never runs it.
    ServerRef,
    /// Content a textarea's literal default value replaces (a promoted `children`).
    ReplacedByTextareaValue,
}

/// One write.
#[derive(Clone, Debug, PartialEq)]
pub struct Write {
    /// The name written after normalization (`href`, `prop:href`, `value` for a literal
    /// `defaultValue`, `style:color`, `class:active`, an event's lowercase name).
    pub target: String,
    pub path: WritePath,
    pub value: WriteValue,
}

/// How a write reaches the output.
#[derive(Clone, Debug, PartialEq)]
pub enum WritePath {
    /// In the template markup (DOM) or the static server markup.
    Template,
    /// A DOM runtime write: once, or in the root's effect.
    Dom {
        shape: WriteShape,
        effect: bool,
    },
    /// An event listener, delegated or attached.
    Listener {
        delegated: bool,
    },
    Ref,
    /// The element's content (see [`Content`]).
    Content(ContentKey),
    /// A server attribute written at runtime, in a hoisted thunk when it reads something
    /// reactive.
    Server {
        form: WriteForm,
        hoisted: bool,
    },
    /// A `<select>`'s value, read into the state its options are marked from.
    Selection,
    /// A prop of the runtime's `spread`.
    Spread,
    /// A universal renderer's prop: at creation, or in the root's effect.
    Prop {
        effect: bool,
    },
    /// A runtime write whose helper and timing depend on output options the facts were not
    /// given ([`super::RenderFacts::without_options`]). `effect`: whether a DOM write or a
    /// universal prop is bound in the root's effect (run again when what it reads changes),
    /// when the caller knew the `effectWrapper` option alone; `None` when it did not, and for
    /// a listener.
    Unknown {
        effect: Option<bool>,
    },
}

/// What a write writes.
#[derive(Clone, Debug, PartialEq)]
pub enum WriteValue {
    /// Written without a value.
    Bare,
    /// A string, entities decoded.
    Text(String),
    /// A value folded at compile time.
    Folded(Confident),
    /// `null` or `undefined`, known at compile time.
    Nullish,
    /// Not known at compile time: its expression, and whether it reads something reactive.
    Dynamic {
        source: Option<ExprRef>,
        reactive: bool,
        /// A static-marker comment (`/*@static*/`, the configured marker) precedes the value
        /// (an attribute's, or a class or style object's property's): the compiler writes it
        /// once, outside any effect, whatever it reads. The emitters read the marker on those
        /// values only: `false` for an event handler, a ref, a spread source or the content.
        marked: bool,
    },
}

/// The child property or attribute that provides content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentKey {
    InnerHtml,
    TextContent,
    InnerText,
    Children,
    /// A textarea's default value.
    TextareaValue,
}

impl ContentKey {
    fn of(key: &str) -> Option<Self> {
        match key.strip_prefix("prop:").unwrap_or(key) {
            "innerHTML" => Some(ContentKey::InnerHtml),
            "textContent" => Some(ContentKey::TextContent),
            "innerText" => Some(ContentKey::InnerText),
            "children" => Some(ContentKey::Children),
            _ => None,
        }
    }
}

/// What provides an element's content in a mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    /// The last writer of the content.
    pub writer: ContentWriter,
    /// The indexes in `Element::children` of the children the mode emits (their JSX, or the
    /// promoted `children` attribute's on the client). They are the content that remains when
    /// `writer` is [`ContentWriter::Children`] (or the promoted `children` attribute); with
    /// another writer, whether they remain is not known.
    pub children: Vec<usize>,
    /// Every attribute that writes content, in source order (DOM: each child property is
    /// written; server: only the last one), when the writer is known; empty when it is not.
    pub writers: Vec<usize>,
    /// The server writes the children unescaped (`<script>`, `<style>`, or any `innerHTML`).
    pub raw: bool,
}

/// What writes the content last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentWriter {
    /// Nothing: no child renders and no attribute writes content, in any spelling or through a
    /// property (`prop:text` writes a `<script>`'s; unknown then) (a hydrating client's
    /// `<noscript>` holds the server's children: unknown there).
    None,
    /// The JSX children.
    Children,
    /// An attribute ([`Effective::attributes`] index).
    Attribute { index: usize, key: ContentKey },
    /// A spread, which may supply `children` or a child property at runtime. (A planning
    /// stage's answer: never returned, a spread element's content is unknown.)
    Spread,
    /// Not known: several writers whose run order or adoption decides (a child property beside
    /// JSX children or another child property on the client, but a fresh client's `innerHTML`
    /// over static children its template holds, hydration, a universal renderer's props).
    Unknown,
}

impl Effective {
    /// What `element`, placed in its template as `placement` says, writes in `mode`. A
    /// universal element (dynamic mode) is its renderer's in every mode.
    pub fn of(
        element: &Element,
        mode: Mode,
        options: &ModeOptions,
        placement: Placement,
    ) -> Effective {
        let (mut effective, _) = Self::planned(element, mode, options, placement);
        effective.reduce(element, mode, placement);
        effective
    }

    /// [`Effective::of`], with the plan's own fates before they are reduced to the confident
    /// core (what the element's writers read, [`super::Writers`]), the reasons the writers
    /// take from the planning and the placement ([`Reasons::UNPLANNED`],
    /// [`Reasons::ADOPTED`]), and whether the planning merged a `style` the core may clear
    /// ([`Effective::merged`]: a style object's static properties, fable-pr50 D1).
    pub(super) fn with_planned_fates(
        element: &Element,
        mode: Mode,
        options: &ModeOptions,
        placement: Placement,
    ) -> (Effective, Box<[Fate]>, Reasons, bool) {
        let (mut effective, planned) = Self::planned(element, mode, options, placement);
        let fates = effective
            .attributes
            .iter()
            .map(|attribute| attribute.fate)
            .collect();
        let merged_style = effective.merged.iter().any(|write| write.target == "style");
        let mut reasons = Reasons::NONE;
        if !planned {
            reasons |= Reasons::UNPLANNED;
        }
        if mode == Mode::DomHydratable && placement.adopted {
            reasons |= Reasons::ADOPTED;
        }
        effective.reduce(element, mode, placement);
        (effective, fates, reasons, merged_style)
    }

    /// The fact as the planning leaves it (the shadowed and merged attributes' fates kept), and
    /// whether the planning laid the element out.
    fn planned(
        element: &Element,
        mode: Mode,
        options: &ModeOptions,
        placement: Placement,
    ) -> (Effective, bool) {
        let (mut effective, planned) = if element.universal || mode == Mode::Universal {
            (universal_fact(element, mode, options), true)
        } else if mode.server() {
            (server_fact(element, mode), true)
        } else {
            dom_fact(element, mode, options, placement)
        };
        // Without a spread, the emitters drop the value of an attribute they do not write (with
        // the JSX in it).
        if !effective.spread {
            for attribute in &mut effective.attributes {
                solid_kernel::work::tick();
                attribute.emitted =
                    !matches!(attribute.fate, Fate::ShadowedBy(_) | Fate::Omitted(_));
            }
        }
        (effective, planned)
    }

    /// Reduces the planned fact to the confident core (see [`confine`]).
    fn reduce(&mut self, element: &Element, mode: Mode, placement: Placement) {
        let effective = self;
        if effective.renderer == Renderer::Universal {
            confine(element, effective, placement);
            return;
        }
        resolve_collisions(&mut effective.attributes, &mut effective.merged);
        if effective.renderer == Renderer::Dom {
            if !effective.spread {
                dom_content_sources(element, effective, placement.p_open);
            }
            if mode == Mode::DomHydratable {
                adopted_server_writes(element, effective);
            }
            // The template parser drops a document shell's tags (and their attributes) unless
            // the client adopts them from the server's markup.
            if matches!(element.tag.as_str(), "html" | "head" | "body")
                || (mode == Mode::DomHydratable && placement.adopted)
            {
                effective.adopted = mode == Mode::DomHydratable && placement.adopted;
                forget(effective);
            } else if mode == Mode::DomHydratable {
                hydration(effective);
            }
        }
        confine(element, effective, placement);
        normalize_markup(effective);
        // The server's document shell tags merge into the page's own (the parser adds only the
        // attributes the page's lack), and a hydrating client adopts the page's.
        if mode != Mode::Dom && matches!(element.tag.as_str(), "html" | "head" | "body") {
            for attribute in &mut effective.attributes {
                solid_kernel::work::tick();
                unknown(attribute);
            }
            effective.merged.clear();
            effective.content.writer = ContentWriter::Unknown;
            effective.content.writers.clear();
        }
    }

    /// The final writers of `target` (an attribute index and the write), last first.
    pub fn writers_of<'e>(
        &'e self,
        target: &'e str,
    ) -> impl Iterator<Item = (usize, &'e Write)> + 'e {
        self.attributes
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, attribute)| attribute.is_final())
            .flat_map(move |(index, attribute)| {
                attribute
                    .writes
                    .iter()
                    .rev()
                    .filter(move |write| write.target == target)
                    .map(move |write| (index, write))
            })
    }

    /// Whether a later spread entry may override (a key of) attribute `index` at runtime.
    pub fn maybe_overridden(&self, index: usize) -> bool {
        self.attributes[index].fate == Fate::MaybeOverridden
    }
}

/// Reduces the fact to its confident core (see the module documentation): every answer
/// outside it becomes unknown.
///
/// - A universal renderer gives props its own meaning, and a spread may hold any key, read or
///   skip any getter: nothing is known of their attributes (nor, with a spread, of what they
///   evaluate) or content.
/// - A `ref` on a client runs user code on the element after its attributes and content are
///   written, a custom element's lifecycle callbacks too: nothing is known of what they leave.
/// - Attributes whose names land in one sink under any spelling (case, dashes,
///   `prop:`/`attr:`/`bool:`, a namespace, a reflected property: `className`, `htmlFor`,
///   `defaultValue`, `defaultChecked`, `defaultSelected`, `defaultMuted`, `classList`) leave
///   the winner to the parser or the runtime: all of them are unknown.
/// - Events and refs are unknown.
/// - [`Fate::Final`] needs a value known at compile time that the parser reads back as written
///   (no control character), one write per target (no repeated key, a `style` string's
///   declarations included, no two non-custom style keys a shorthand may join), no client
///   property write but the content writer's, and is not a `<select>`'s `value` (its options
///   change the live value) nor, outside the fresh client, an `<option>`'s `selected` (the
///   server marks it from the select's value).
/// - Omissions are kept for `false`, an empty style or class, a client property on the
///   server, `$key` and a namespace root's `xmlns`.
/// - The content writer is known only with exactly one content source (a content attribute
///   in any spelling, a textarea's value, JSX children): an unprefixed `innerHTML` or
///   `textContent` on an element that is not void, a `template` or a `noscript` (nor a
///   `textarea` on the server), written by a content operation of content ([`writes_content`]), not in a
///   raw-text element on the server nor falsy on a hydratable server; or JSX
///   children that are all text and elements the parser keeps ([`parser_keeps`]). No source:
///   none. On a fresh client, static JSX children its template holds are no source beside a
///   lone `innerHTML` written after the clone ([`over_static_children`]): it is the writer.
fn confine(element: &Element, effective: &mut Effective, placement: Placement) {
    let client = !effective.mode.server();
    let opaque = effective.spread
        || effective.renderer == Renderer::Universal
        || (client
            && (element.flags.custom_element
                || element
                    .attrs
                    .iter()
                    .any(|slot| matches!(slot, AttrSlot::Ref(_)))));
    if opaque {
        for attribute in &mut effective.attributes {
            solid_kernel::work::tick();
            // A universal renderer may never read a child property it is given.
            let evaluated = if effective.spread
                || (effective.renderer == Renderer::Universal
                    && name_sink(&attribute.name, &element.tag) == CONTENT)
            {
                None
            } else {
                attribute.evaluated()
            };
            attribute.fate = Fate::Unknown { evaluated };
        }
        effective.merged.clear();
        effective.content.writer = ContentWriter::Unknown;
        effective.content.writers.clear();
        return;
    }
    let tag = element.tag.as_str();
    // Every attribute's sink.
    let names: Vec<String> = effective
        .attributes
        .iter()
        .map(|attribute| name_sink(&attribute.name, tag))
        .collect();
    let mut known = vec![true; effective.attributes.len()];
    // The content's sources, and the `innerHTML` written over a `<textarea>`'s static default
    // value (`over_default_value`: the template holds the default, its pair is known).
    let content_sources: Vec<usize> = (0..effective.attributes.len())
        .filter(|&index| names[index] == CONTENT)
        .collect();
    let defaulted = over_default_value(element, effective, &content_sources, placement.p_open);
    // Two attributes in one sink (a `prop:` the server leaves out writes nothing there).
    let mut written: Vec<usize> = (0..effective.attributes.len())
        .filter(|&index| {
            effective.attributes[index].fate != Fate::Omitted(Omission::ClientProperty)
        })
        .collect();
    written.sort_unstable_by(|a, b| names[*a].cmp(&names[*b]));
    for pair in written.windows(2) {
        solid_kernel::work::tick();
        if names[pair[0]] == names[pair[1]] && !(defaulted.is_some() && names[pair[0]] == CONTENT) {
            known[pair[0]] = false;
            known[pair[1]] = false;
        }
    }
    // The server marks an option from its select's value (`ssrOption`), whatever the option's
    // own `selected` says, and a hydrating client adopts that markup.
    if tag == "option" && effective.mode != Mode::Dom {
        for (index, name) in names.iter().enumerate() {
            solid_kernel::work::tick();
            if name == "selected" {
                known[index] = false;
            }
        }
    }
    // What the browser itself rewrites when it inserts the element (an insertion step of the
    // HTML standard), on a fresh client and in the server's markup alike: a `nonce` on any
    // element (hidden, set to `""`, once connected under a header-delivered CSP), and a named
    // `details`' `open` (the exclusive accordion closes it when another open `details` of the
    // group is in the document).
    let named_details = tag.eq_ignore_ascii_case("details")
        && effective
            .attributes
            .iter()
            .zip(&names)
            .any(|(attribute, name)| {
                name == "name"
                    && !matches!(attribute.fate, Fate::Omitted(_))
                    && attribute.writes.iter().any(|write| {
                        !matches!(&write.value, WriteValue::Nullish | WriteValue::Bare)
                            && !matches!(
                                &write.value,
                                WriteValue::Text(text) | WriteValue::Folded(Confident::Str(text))
                                    if text.is_empty()
                            )
                    })
            });
    for (index, name) in names.iter().enumerate() {
        solid_kernel::work::tick();
        if name == "nonce" || (named_details && name == "open") {
            known[index] = false;
        }
    }
    // The server's own attributes, which it writes first (the parser keeps the first of two
    // spellings): a hydratable server's `_hk`, and `$key` as `_key`. A hydrating client adopts
    // them.
    if effective.mode != Mode::Dom {
        let keyed = effective
            .attributes
            .iter()
            .any(|attribute| attribute.name == "$key");
        for (index, name) in names.iter().enumerate() {
            solid_kernel::work::tick();
            if (name == "hk" && effective.mode.hydratable()) || (name == "key" && keyed) {
                known[index] = false;
            }
        }
    }
    // The content.
    let children = &effective.content.children;
    // Static children the fresh client's template holds are written before a lone
    // `innerHTML`, which replaces them: no source of their own then.
    let templated = matches!(
        content_sources[..],
        [only] if over_static_children(element, effective, only, placement.p_open)
    );
    // A `<textarea>`'s static default value is its template's text too.
    let sources = match defaulted {
        Some(_) => 1,
        None => content_sources.len() + usize::from(!children.is_empty() && !templated),
    };
    let first = defaulted.as_ref().or(content_sources.first());
    let writer = match (sources, first) {
        (0, _) => match effective.content.writer {
            ContentWriter::None => ContentWriter::None,
            _ => ContentWriter::Unknown,
        },
        (1, None)
            if children
                .iter()
                .all(|&index| match element.children.get(index) {
                    Some(crate::PlanNode::Element(child)) => {
                        parser_keeps(tag, &child.tag, !placement.outside_select)
                    }
                    Some(crate::PlanNode::Text { .. }) => true,
                    _ => false,
                })
                && effective.content.writer == ContentWriter::Children =>
        {
            ContentWriter::Children
        }
        (1, Some(&index))
            if matches!(
                effective.content.writer,
                ContentWriter::Attribute {
                    index: at,
                    key: ContentKey::InnerHtml | ContentKey::TextContent,
                } if at == index
            ) && matches!(
                effective.attributes[index].name.as_str(),
                "innerHTML" | "textContent"
            ) && writes_content(&effective.attributes[index])
                && !solid_html::is_void_element(tag)
                && !one_of(tag, &["template", "noscript"])
                // The server escapes text in a raw-text element (`xmp`, `iframe`…, a
                // `textarea`), which the parser does not decode; `script` and `style` it writes
                // raw. In the DOM a `textarea`'s `innerHTML` parses its value as the element's
                // RCDATA: its children, as for any element (its live value, a separate state,
                // follows them while not dirty; twin `jsx-leading-newlines`).
                && !(effective.mode.server() && raw_text(tag))
                // A hydratable server writes a space for falsy content.
                && !(effective.mode == Mode::SsrHydratable
                    && !nonempty_content(&effective.attributes[index])) =>
        {
            effective.content.writer
        }
        _ => ContentWriter::Unknown,
    };
    // Content the platform writes itself, in every mode: a customizable select's
    // `<selectedcontent>` takes a clone of the selected option's content when inserted.
    let writer = if tag.eq_ignore_ascii_case("selectedcontent") {
        ContentWriter::Unknown
    } else {
        writer
    };
    effective.content.writer = writer;
    if writer == ContentWriter::Unknown {
        effective.content.writers.clear();
    }
    let void = solid_html::is_void_element(tag);
    for &index in &content_sources {
        solid_kernel::work::tick();
        if !matches!(writer, ContentWriter::Attribute { index: at, .. } if at == index) {
            known[index] = false;
            // Whether a void element's content source is read is not known (the server
            // skips it, a DOM walk to its text fails).
            if void {
                effective.attributes[index].fate = Fate::Unknown { evaluated: None };
            }
        }
    }
    for (index, attribute) in effective.attributes.iter_mut().enumerate() {
        solid_kernel::work::tick();
        let keep = known[index]
            && match attribute.fate {
                Fate::Final => {
                    let writer =
                        matches!(writer, ContentWriter::Attribute { index: at, .. } if at == index);
                    !attribute.writes.is_empty()
                        // A client property's setter may sanitize, throw, depend on a sibling
                        // or replace the element: only the content writer's is known.
                        && (writer || !(client && attribute.name.starts_with("prop:")))
                        && attribute.writes.iter().all(|write| {
                            !matches!(
                                write.path,
                                WritePath::Listener { .. } | WritePath::Ref | WritePath::Unknown { .. }
                            ) && (writer
                                || !matches!(
                                    write.path,
                                    WritePath::Dom {
                                        shape: WriteShape::Member { .. }
                                            | WriteShape::Stateful { .. }
                                            | WriteShape::SetProperty(_),
                                        ..
                                    }
                                ))
                                && !matches!(write.value, WriteValue::Dynamic { .. })
                                && (parser_stable(write)
                                    || (writer
                                        && client
                                        && attribute.name == "innerHTML"
                                        && inner_html_stable(write)))
                        })
                        && single_writes(&attribute.writes)
                        && !(tag == "select" && names[index] == "value")
                }
                Fate::MergedInto(_) => true,
                Fate::Omitted(omission) => matches!(
                    omission,
                    Omission::False
                        | Omission::Empty
                        | Omission::ClientProperty
                        | Omission::Key
                        | Omission::Xmlns
                ),
                Fate::ShadowedBy(_) | Fate::MaybeOverridden | Fate::Unknown { .. } => false,
            };
        if !keep {
            unknown(attribute);
        }
    }
    // What was merged needs its target known, and the merged style one write per target.
    if !single_writes(&effective.merged)
        || !effective.merged.iter().all(parser_stable)
        || effective.attributes.iter().any(|attribute| {
            matches!(attribute.fate, Fate::Unknown { .. })
                && (attribute.name.eq_ignore_ascii_case("style")
                    || attribute
                        .writes
                        .iter()
                        .any(|write| write.target.starts_with("style")))
        })
    {
        effective.merged.clear();
    }
    for index in 0..effective.attributes.len() {
        solid_kernel::work::tick();
        let known = match effective.attributes[index].fate {
            Fate::MergedInto(Some(into)) => effective.attributes[into].fate == Fate::Final,
            Fate::MergedInto(None) => !effective.merged.is_empty(),
            _ => true,
        };
        if !known {
            unknown(&mut effective.attributes[index]);
        }
    }
}

/// A `class` or `style` in the markup (the DOM template, the server's static markup) is
/// written as [`solid_html::normalize_attribute_value`] leaves it: its writes say so. (A value
/// whose meaning that changes is not final: [`parser_stable`].)
fn normalize_markup(effective: &mut Effective) {
    let writes = effective
        .attributes
        .iter_mut()
        .flat_map(|attribute| attribute.writes.iter_mut())
        .filter(|write| write.path == WritePath::Template)
        .chain(effective.merged.iter_mut());
    for write in writes {
        solid_kernel::work::tick();
        if (write.target == "class" || write.target == "style")
            && let WriteValue::Text(text) | WriteValue::Folded(Confident::Str(text)) =
                &mut write.value
        {
            *text = solid_html::normalize_attribute_value(&write.target, text);
        }
    }
}

/// The sink of the content attributes in [`name_sink`].
pub(super) const CONTENT: &str = "#content";

/// The sink an attribute written as `name` on `tag` lands in, with every spelling and the
/// reflected properties folded together (more than the runtime folds: two names that may
/// share a sink are treated as one).
pub(super) fn name_sink(name: &str, tag: &str) -> String {
    let bare = ["prop:", "attr:", "bool:"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name);
    let bare = bare.rsplit(':').next().unwrap_or(bare);
    let folded: String = bare
        .chars()
        .filter(|c| *c != '-' && *c != '_')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match folded.as_str() {
        "classname" | "classlist" => "class".to_owned(),
        "htmlfor" => "for".to_owned(),
        "defaultchecked" => "checked".to_owned(),
        "defaultselected" => "selected".to_owned(),
        "defaultmuted" => "muted".to_owned(),
        "innerhtml" | "textcontent" | "innertext" | "children" => CONTENT.to_owned(),
        "value" | "defaultvalue" if tag.eq_ignore_ascii_case("textarea") => CONTENT.to_owned(),
        "defaultvalue" => "value".to_owned(),
        _ => folded,
    }
}

/// Whether `name`, without its prefix and namespace and with dashes, underscores and case
/// folded away (as [`name_sink`] folds it), is `folded` (lowercase): without allocating.
fn folds_to(name: &str, folded: &str) -> bool {
    let mut buffer = [0; 16];
    fold_into(name, &mut buffer) == Some(folded.as_bytes())
}

/// `name` folded as [`folds_to`] reads it, into `buffer`; `None` when longer.
fn fold_into<'b>(name: &str, buffer: &'b mut [u8; 16]) -> Option<&'b [u8]> {
    let bytes = name.as_bytes();
    // Every name the callers look for folds to 8 bytes or more.
    if bytes.len() < 8 {
        return Some(&buffer[..0]);
    }
    let start = bytes
        .iter()
        .rposition(|byte| *byte == b':')
        .map_or(0, |at| at + 1);
    let mut length = 0;
    for &byte in &bytes[start..] {
        solid_kernel::work::tick();
        if byte == b'-' || byte == b'_' {
            continue;
        }
        *buffer.get_mut(length)? = byte.to_ascii_lowercase();
        length += 1;
    }
    Some(&buffer[..length])
}

/// Whether an attribute written as `name` may replace its element in some spelling
/// (`outerHTML`, `outerText`).
pub(super) fn replaces_element(name: &str) -> bool {
    let mut buffer = [0; 16];
    matches!(
        fold_into(name, &mut buffer),
        Some(b"outerhtml" | b"outertext")
    )
}

/// Whether an attribute written as `name` is `innerHTML` in some spelling.
pub(super) fn inner_html(name: &str) -> bool {
    folds_to(name, "innerhtml")
}

/// Whether the HTML parser reads `tag`'s children as HTML in foreign content: an SVG
/// `foreignObject`, `desc` or `title`, a MathML `annotation-xml` or text integration point.
pub(super) fn integration_point(tag: &str) -> bool {
    matches!(
        tag,
        "foreignObject" | "desc" | "title" | "annotation-xml" | "mi" | "mo" | "mn" | "ms" | "mtext"
    )
}

/// Whether `name` writes text content (`textContent`, `innerText`) in some spelling.
pub(super) fn text_name(name: &str) -> bool {
    let mut buffer = [0; 16];
    matches!(
        fold_into(name, &mut buffer),
        Some(b"textcontent" | b"innertext")
    )
}

/// Whether `name` writes the `children` content in some spelling.
pub(super) fn children_name(name: &str) -> bool {
    folds_to(name, "children")
}

/// Whether an attribute written as `name` writes content in some spelling.
pub(super) fn content_name(name: &str) -> bool {
    let mut buffer = [0; 16];
    matches!(
        fold_into(name, &mut buffer),
        Some(b"innerhtml" | b"textcontent" | b"innertext" | b"children")
    )
}

/// No two writes land on one target (case folded), and at most one is a non-custom style
/// property (a shorthand joins several).
///
/// A `style` written as a string counts each of its declarations (split at every `;`, more
/// than CSS splits): a repeated property in it leaves one declaration in the CSSOM.
fn single_writes(writes: &[Write]) -> bool {
    let mut seen = rustc_hash::FxHashSet::default();
    let mut styles = 0;
    for write in writes {
        solid_kernel::work::tick();
        if write.target.eq_ignore_ascii_case("style")
            && let WriteValue::Text(text) | WriteValue::Folded(Confident::Str(text)) = &write.value
        {
            for declaration in text.split(';') {
                solid_kernel::work::tick();
                let Some((name, _)) = declaration.split_once(':') else {
                    continue;
                };
                let name = name.trim().to_ascii_lowercase();
                if !name.starts_with("--") {
                    styles += 1;
                }
                if !seen.insert(format!("style:{name}")) {
                    return false;
                }
            }
            continue;
        }
        if let Some(key) = write.target.strip_prefix("style:")
            && !key.starts_with("--")
        {
            styles += 1;
        }
        if !seen.insert(write.target.to_ascii_lowercase()) {
            return false;
        }
    }
    styles < 2
}

/// The parser reads the write's target and value back as written: no control character (a NUL
/// becomes U+FFFD, a CR a LF, a tab in a class key splits the token the DOM template joins); and
/// the emitters write a `class` or `style` as authored: their whitespace normalization
/// ([`solid_html::normalize_attribute_value`]) collapses every whitespace run and drops the
/// space after a style's `;` and `:`, so a value with whitespace other than single ASCII spaces
/// (a no-break space splits a class token there), or a style with a CSS string or escape
/// (whose spaces are content), is not known as written.
fn parser_stable(write: &Write) -> bool {
    let stable = |text: &str| !text.chars().any(char::is_control);
    let text = match &write.value {
        WriteValue::Text(text) | WriteValue::Folded(Confident::Str(text)) => Some(text.as_str()),
        _ => None,
    };
    let target = write.target.to_ascii_lowercase();
    let class = target == "class" || target.starts_with("class:");
    let style = target == "style" || target.starts_with("style:");
    let spaced =
        |text: &str| text.contains("  ") || text.chars().any(|c| c.is_whitespace() && c != ' ');
    stable(&write.target)
        && !((class || style) && spaced(&write.target))
        && text.is_none_or(|text| {
            stable(text)
                && !((class || style) && spaced(text))
                && !(style && text.contains(['\'', '"', '\\']))
        })
}

/// Whether the client's `innerHTML` property write `write` (the element's content writer)
/// leaves what its text says, a line feed included (review B4): the property hands the text
/// as it is to the fragment parser, which keeps a line feed where it is (no attribute value,
/// no template, no start tag before it to drop a `<pre>`'s first one). Any other control
/// character (a carriage return the parser normalizes, a NUL) stays [`parser_stable`]'s.
fn inner_html_stable(write: &Write) -> bool {
    matches!(write.path, WritePath::Dom { .. })
        && !write.target.chars().any(char::is_control)
        && match &write.value {
            WriteValue::Text(text) | WriteValue::Folded(Confident::Str(text)) => {
                text.chars().all(|c| c == '\n' || !c.is_control())
            }
            _ => false,
        }
}

/// Whether a child property's write is a content operation with content: not a template
/// attribute (`textContent={true}` on the DOM), nor a value known to write nothing or its own
/// conversion (`true`, `false`, nullish, bare).
fn writes_content(attribute: &EffectiveAttr) -> bool {
    !attribute.writes.is_empty()
        && attribute.writes.iter().all(|write| {
            write.path != WritePath::Template
                && matches!(
                    write.value,
                    WriteValue::Text(_)
                        | WriteValue::Folded(Confident::Str(_) | Confident::Num(_))
                        | WriteValue::Dynamic { .. }
                )
        })
}

/// Whether every value a content attribute writes is known and, parsed as markup in any
/// namespace, runs no user code at mount (review 3 of lane B, B4): a number, or text whose
/// every `<` opens or closes a tag of [`INERT_MARKUP_TAGS`] with no attribute (`<b>`, `</p>`,
/// `<br/>`). Any other markup may create a custom element (its `connectedCallback` runs at
/// mount and may remove any element of the tree), an element whose insertion fires a handler
/// attribute (`<iframe onload>`), or one the parser treats specially.
pub(super) fn markup_free(attribute: &EffectiveAttr) -> bool {
    !attribute.writes.is_empty()
        && attribute.writes.iter().all(|write| match &write.value {
            WriteValue::Text(text) | WriteValue::Folded(Confident::Str(text)) => inert_markup(text),
            WriteValue::Folded(Confident::Num(_)) => true,
            _ => false,
        })
}

/// Tags whose bare start or end tag creates an ordinary HTML element (no custom element, no
/// handler, no resource, no special parsing) in any namespace: in SVG or MathML content each
/// breaks out to HTML, or is the same name's plain element.
const INERT_MARKUP_TAGS: [&str; 42] = [
    "span",
    "b",
    "i",
    "em",
    "strong",
    "code",
    "small",
    "sub",
    "sup",
    "u",
    "s",
    "mark",
    "abbr",
    "cite",
    "q",
    "kbd",
    "samp",
    "var",
    "time",
    "data",
    "br",
    "wbr",
    "bdi",
    "bdo",
    "dfn",
    "ins",
    "del",
    "div",
    "p",
    "pre",
    "ul",
    "ol",
    "li",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "blockquote",
    "section",
];

/// Whether every `<` of `text` is a bare start or end tag of [`INERT_MARKUP_TAGS`] (ASCII
/// case-insensitive, an optional self-closing slash): see [`markup_free`].
fn inert_markup(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut at = 0;
    while let Some(offset) = text[at..].find('<') {
        solid_kernel::work::tick();
        let mut index = at + offset + 1;
        if bytes.get(index) == Some(&b'/') {
            index += 1;
        }
        let name_start = index;
        while bytes.get(index).is_some_and(u8::is_ascii_alphanumeric) {
            index += 1;
        }
        let name = &text[name_start..index];
        if !INERT_MARKUP_TAGS
            .iter()
            .any(|tag| tag.eq_ignore_ascii_case(name))
        {
            return false;
        }
        if bytes.get(index) == Some(&b'/') {
            index += 1;
        }
        if bytes.get(index) != Some(&b'>') {
            return false;
        }
        at = index + 1;
    }
    true
}

/// Whether a content attribute's every write is a known non-empty string or a non-zero finite
/// number: a hydratable server writes `value || " "` (a space for `0`, `-0`, `NaN`, `""`).
fn nonempty_content(attribute: &EffectiveAttr) -> bool {
    attribute.writes.iter().all(|write| match &write.value {
        WriteValue::Text(text) | WriteValue::Folded(Confident::Str(text)) => !text.is_empty(),
        WriteValue::Folded(Confident::Num(number)) => number.is_finite() && *number != 0.0,
        _ => false,
    })
}

/// Whether the parser reads `tag`'s content as raw or escapable raw text (in any namespace,
/// which is not tracked).
pub(super) fn raw_text(tag: &str) -> bool {
    one_of(
        tag,
        &[
            "script",
            "style",
            "textarea",
            "title",
            "xmp",
            "iframe",
            "noembed",
            "noframes",
            "plaintext",
            "noscript",
        ],
    )
}

/// Whether the tag name `tag`, as written, is one of `list` (lowercase) to the HTML parser,
/// whose tokenizer lowercases every tag name (`<tEXTAREA>` is a `textarea`; in foreign content
/// too, before SVG's own names are adjusted).
pub(super) fn one_of(tag: &str, list: &[&str]) -> bool {
    list.iter().any(|item| tag.eq_ignore_ascii_case(item))
}

/// Whether the HTML parser keeps a `child` element written in a `parent` as an element child
/// of it: not in raw or escapable raw text (`<style>`, `<title>`, `<textarea>`…, in any
/// namespace, which is not tracked), and in a select only its options and groups. Where
/// `select_open` says a `select` may be open around the parent, an `option` keeps nothing and
/// an `optgroup` only options (the older parsers' "in select" mode; the customizable select's
/// keeps more); where none may be, they are ordinary elements, but an `option` or `optgroup`
/// start tag closes an `option` it is written directly in, and a ruby part's (`rb`, `rp`, `rt`,
/// `rtc`) may pop either from under a `ruby` (`solid_html::namespace::child_namespace`).
pub(super) fn parser_keeps(parent: &str, child: &str, select_open: bool) -> bool {
    let ruby_part = one_of(child, &["rb", "rp", "rt", "rtc"]);
    let select_family = one_of(child, &["option", "optgroup"]);
    if parent.eq_ignore_ascii_case("option") {
        !select_open && !select_family && !ruby_part
    } else if raw_text(parent) {
        false
    } else if parent.eq_ignore_ascii_case("select") {
        select_family || child.eq_ignore_ascii_case("hr")
    } else if parent.eq_ignore_ascii_case("optgroup") {
        if select_open {
            child.eq_ignore_ascii_case("option")
        } else {
            !ruby_part
        }
    } else {
        true
    }
}

/// Makes `attribute`'s fate unknown, keeping what is known of its evaluation.
fn unknown(attribute: &mut EffectiveAttr) {
    if !matches!(attribute.fate, Fate::Unknown { .. }) {
        attribute.fate = Fate::Unknown {
            evaluated: attribute.evaluated(),
        };
    }
}

/// The sink a write's target lands in, and its spelling with case, dashes and the known
/// reflected-property aliases folded away: the HTML parser keeps the first of two attributes
/// whose names differ only in case and a DOM runtime's `setAttribute` lowercases, so `title`
/// and `TITLE` are one attribute; `prop:href` reflects `href`, `prop:className` `class`,
/// `prop:style` every `style` write.
fn sink(target: &str) -> Option<(String, String, bool)> {
    let (name, prop) = match target.strip_prefix("prop:") {
        Some(name) => (
            match name {
                "className" => "class",
                "htmlFor" => "for",
                name => name,
            },
            true,
        ),
        None => (target, false),
    };
    if name == "..." {
        return None;
    }
    let full: String = name
        .chars()
        .filter(|c| *c != '-')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let sink = match full.split_once(':') {
        Some((part @ ("style" | "class"), _)) => part.to_owned(),
        _ => full.clone(),
    };
    Some((sink, full, prop))
}

/// Attributes of one element whose writes land in the same sink under different spellings (or
/// through a reflected property) leave the winner to the parser or the runtime's order: their
/// fates become unknown (with what was merged into them, and the merged style).
fn resolve_collisions(attributes: &mut [EffectiveAttr], merged: &mut Vec<Write>) {
    // The merged style's writes count as one attribute's, at this index.
    const MERGED: usize = usize::MAX;
    let mut sinks: rustc_hash::FxHashMap<String, Vec<(usize, String, bool)>> =
        rustc_hash::FxHashMap::default();
    for write in merged.iter() {
        solid_kernel::work::tick();
        if let Some((sink, full, prop)) = sink(&write.target) {
            sinks.entry(sink).or_default().push((MERGED, full, prop));
        }
    }
    for (index, attribute) in attributes.iter().enumerate() {
        solid_kernel::work::tick();
        if !matches!(
            attribute.fate,
            Fate::Final | Fate::MaybeOverridden | Fate::Unknown { .. }
        ) {
            continue;
        }
        for write in &attribute.writes {
            solid_kernel::work::tick();
            if matches!(
                write.path,
                WritePath::Listener { .. } | WritePath::Ref | WritePath::Content(_)
            ) {
                continue;
            }
            if let Some((sink, full, prop)) = sink(&write.target) {
                sinks.entry(sink).or_default().push((index, full, prop));
            }
        }
    }
    let mut colliding = Vec::new();
    for writes in sinks.values() {
        solid_kernel::work::tick();
        let first = writes[0].0;
        if writes.iter().all(|(index, ..)| *index == first) {
            continue;
        }
        if writes.iter().any(|(_, _, prop)| *prop) {
            colliding.extend(writes.iter().map(|(index, ..)| *index));
            continue;
        }
        let mut spellings: rustc_hash::FxHashMap<&str, Vec<usize>> =
            rustc_hash::FxHashMap::default();
        for (index, full, _) in writes {
            solid_kernel::work::tick();
            spellings.entry(full).or_default().push(*index);
        }
        for indexes in spellings.values() {
            solid_kernel::work::tick();
            if indexes.iter().any(|index| *index != indexes[0]) {
                colliding.extend(indexes);
            }
        }
    }
    if colliding.is_empty() {
        return;
    }
    for index in colliding {
        solid_kernel::work::tick();
        if index == MERGED {
            merged.clear();
            for attribute in attributes.iter_mut() {
                solid_kernel::work::tick();
                if attribute.fate == Fate::MergedInto(None) {
                    unknown(attribute);
                }
            }
            continue;
        }
        unknown(&mut attributes[index]);
    }
    // A static class merged into a class whose winner is unknown.
    for index in 0..attributes.len() {
        solid_kernel::work::tick();
        if let Fate::MergedInto(Some(into)) = attributes[index].fate
            && matches!(attributes[into].fate, Fate::Unknown { .. })
        {
            unknown(&mut attributes[index]);
        }
    }
}

/// The DOM writes child properties and inserts children in an order of its own (writes once,
/// then effects; an `insert` after the template), so with more than one source of content (a
/// child property, a textarea's value, children) which one remains is not known.
///
/// The promoted `children` attribute is the same source as the children it provides: it is
/// inserted like them, so beside a child property it is unknown too.
fn dom_content_sources(element: &Element, effective: &mut Effective, p_open: bool) {
    let written =
        |attribute: &EffectiveAttr| matches!(attribute.fate, Fate::Final | Fate::Unknown { .. });
    let sources: Vec<usize> = effective
        .attributes
        .iter()
        .enumerate()
        .filter(|(_, attribute)| {
            written(attribute)
                && attribute.writes.iter().any(|write| match write.path {
                    WritePath::Content(key) => key != ContentKey::Children,
                    _ => matches!(
                        write.target.strip_prefix("prop:").unwrap_or(&write.target),
                        "innerHTML" | "textContent" | "innerText"
                    ),
                })
        })
        .map(|(index, _)| index)
        .collect();
    let promoted: Vec<usize> = effective
        .attributes
        .iter()
        .enumerate()
        .filter(|(_, attribute)| {
            written(attribute)
                && attribute
                    .writes
                    .iter()
                    .any(|write| write.path == WritePath::Content(ContentKey::Children))
        })
        .map(|(index, _)| index)
        .collect();
    let children = !effective.content.children.is_empty() || !promoted.is_empty();
    if sources.len() + usize::from(children) < 2 {
        return;
    }
    // The fresh client writes `innerHTML` over static children its template holds.
    if let [only] = sources[..]
        && promoted.is_empty()
        && over_static_children(element, effective, only, p_open)
    {
        return;
    }
    // A `<textarea>`'s static default value under `innerHTML` (`over_default_value`).
    if promoted.is_empty()
        && let Some(inner) = over_default_value(element, effective, &sources, p_open)
    {
        effective.content.writer = ContentWriter::Attribute {
            index: inner,
            key: ContentKey::InnerHtml,
        };
        return;
    }
    for &index in sources.iter().chain(&promoted) {
        solid_kernel::work::tick();
        unknown(&mut effective.attributes[index]);
    }
    effective.content.writer = ContentWriter::Unknown;
}

/// Of a `<textarea>`'s two content `sources`, its static default value and an `innerHTML` the
/// fresh client writes over it ([`over_static_children`]), the `innerHTML`: the default value is
/// the template's text, written before the element's code runs, whose `innerHTML` then replaces
/// it (review 3 of lane B, F1; `solid_compile/tests/inner_html_over_children.rs` pins the
/// template). `None` otherwise.
fn over_default_value(
    element: &Element,
    effective: &Effective,
    sources: &[usize],
    p_open: bool,
) -> Option<usize> {
    let &[first, second] = sources else {
        return None;
    };
    if !element.tag.eq_ignore_ascii_case("textarea") {
        return None;
    }
    let default = |index: usize| {
        let writes = &effective.attributes[index].writes;
        !writes.is_empty()
            && writes
                .iter()
                .all(|write| write.path == WritePath::Content(ContentKey::TextareaValue))
    };
    let inner = if default(first) {
        second
    } else if default(second) {
        first
    } else {
        return None;
    };
    over_static_children(element, effective, inner, p_open).then_some(inner)
}

/// Whether the fresh client writes the attribute at `index`, a lone unprefixed `innerHTML`, over
/// the element's JSX children, all static (`print::static_children`): its template holds them,
/// cloned before the element's code runs, and that code then writes the property
/// (`_el$.innerHTML = "…"`, a runtime write: not the markup), which replaces them, as the DOM
/// compiler emits (`solid_compile/tests/inner_html_over_children.rs` pins the output). An ordinary element
/// (`print::ordinary_content`), or a `textarea` holding only text, that is not an `option`, `optgroup` or a ruby part, whose
/// children no parser rule moves out (`static_children`); not on a hydrating client (it adopts
/// the server's markup), a server or a universal renderer, nor beside a spread. (`textContent`
/// beside JSX children is not written by the compiler at all.)
fn over_static_children(
    element: &Element,
    effective: &Effective,
    index: usize,
    p_open: bool,
) -> bool {
    let tag = element.tag.as_str();
    let attribute = &effective.attributes[index];
    effective.mode == Mode::Dom
        && effective.renderer == Renderer::Dom
        && !effective.spread
        && attribute.name == "innerHTML"
        && !attribute.writes.is_empty()
        && attribute
            .writes
            .iter()
            .all(|write| matches!(write.path, WritePath::Dom { .. }))
        // A `textarea`'s text may be its default value's (`print::textarea_text`, below).
        && (!effective.content.children.is_empty() || tag.eq_ignore_ascii_case("textarea"))
        && (super::print::ordinary_content(tag)
            // A `textarea`'s template text is RCDATA: text children only (an element child
            // would print as its text), as the compiler emits (`solid_compile`'s pin).
            || (tag.eq_ignore_ascii_case("textarea")
                && !element
                    .children
                    .iter()
                    .any(|child| matches!(child, crate::PlanNode::Element(_)))))
        && !one_of(
            tag,
            &["option", "optgroup", "ruby", "rb", "rp", "rt", "rtc"],
        )
        && if tag.eq_ignore_ascii_case("textarea") {
            // Its RCDATA text, as the compiler writes it (review 3 of lane B, F1: entities
            // and escaped folded text included); no `p` or other parser rule moves text.
            super::print::textarea_text(element, effective).is_some()
        } else {
            super::print::static_children(tag, &element.children, p_open).is_some()
        }
}

/// Nothing is known of what the element writes or evaluates: inside a `<template>`, whose
/// inert content a client walk is not proven to reach (the mount may throw first).
pub(super) fn forget_inert(effective: &mut Effective) {
    for attribute in &mut effective.attributes {
        solid_kernel::work::tick();
        attribute.fate = Fate::Unknown { evaluated: None };
    }
    effective.merged.clear();
    effective.content.writer = ContentWriter::Unknown;
    effective.content.writers.clear();
}

/// The mode does not emit the element: none of its code is output, so nothing of it is
/// evaluated and nothing is written.
pub(super) fn forget_unemitted(effective: &mut Effective) {
    for attribute in &mut effective.attributes {
        solid_kernel::work::tick();
        attribute.fate = Fate::Unknown {
            evaluated: Some(false),
        };
        attribute.emitted = false;
    }
    effective.merged.clear();
    effective.content.writer = ContentWriter::Unknown;
    effective.content.writers.clear();
}

/// The root's tree may change at mount (see [`super::RenderFacts`]): the element's content is
/// not known, nor which content attribute's write is left.
pub(super) fn forget_tree(effective: &mut Effective) {
    effective.content.writer = ContentWriter::Unknown;
    effective.content.writers.clear();
    for attribute in &mut effective.attributes {
        solid_kernel::work::tick();
        if content_name(&attribute.name) {
            unknown(attribute);
        }
    }
}

/// The server's markup is parsed where it is written (see [`super::RenderFacts`]): of the
/// element's content, only a text content operation of a string or a number known at
/// compile time is known.
pub(super) fn forget_server_tree(effective: &mut Effective) {
    let known = match effective.content.writer {
        ContentWriter::Attribute {
            index,
            key: ContentKey::InnerHtml | ContentKey::TextContent | ContentKey::InnerText,
        } => effective.attributes[index].writes.iter().all(|write| {
            matches!(
                write.value,
                WriteValue::Text(_) | WriteValue::Folded(Confident::Str(_) | Confident::Num(_))
            )
        }),
        _ => false,
    };
    if !known {
        forget_tree(effective);
    }
}

/// Code runs on the root's tree at mount, or the parser does not build it as written: nothing
/// is known of what the element's attributes leave or of its content; nor, when `evaluated` is
/// `false`, of what it evaluates (the element may not be built).
pub(super) fn forget_mounted(effective: &mut Effective, evaluated: bool) {
    for attribute in &mut effective.attributes {
        solid_kernel::work::tick();
        if evaluated {
            unknown(attribute);
        } else {
            attribute.fate = Fate::Unknown { evaluated: None };
        }
    }
    effective.merged.clear();
    effective.content.writer = ContentWriter::Unknown;
    effective.content.writers.clear();
}

/// Nothing is known of the element: its universal facts over plans built for another renderer.
pub(super) fn forget_all(effective: &mut Effective) {
    for attribute in &mut effective.attributes {
        solid_kernel::work::tick();
        attribute.fate = Fate::Unknown { evaluated: None };
        attribute.emitted = true;
    }
    effective.merged.clear();
    effective.content.writer = ContentWriter::Unknown;
}

/// What depends on the output options becomes unknown: a runtime write's helper and timing
/// (`dev`, `delegateEvents`, `effectWrapper`), and the DOM's `style` writes (`inlineStyles`
/// decides whether static styles merge and objects split).
///
/// `effect_wrapper`: the facts were computed under the caller's known `effectWrapper` option,
/// so whether a write is bound in an effect stays known ([`WritePath::Unknown`]'s `effect`).
pub(super) fn forget_options(effective: &mut Effective, effect_wrapper: bool) {
    let dom = effective.renderer == Renderer::Dom;
    for attribute in &mut effective.attributes {
        solid_kernel::work::tick();
        for write in &mut attribute.writes {
            solid_kernel::work::tick();
            let effect = match write.path {
                WritePath::Dom { effect, .. } | WritePath::Prop { effect } => {
                    effect_wrapper.then_some(effect)
                }
                WritePath::Listener { .. } => None,
                _ => continue,
            };
            write.path = WritePath::Unknown { effect };
        }
        if dom
            && (attribute.name == "style"
                || attribute.fate == Fate::MergedInto(None)
                || attribute
                    .writes
                    .iter()
                    .any(|write| write.target == "style" || write.target.starts_with("style:")))
            && !matches!(attribute.fate, Fate::Omitted(_))
        {
            attribute.fate = Fate::Unknown { evaluated: None };
        }
    }
    if dom {
        effective.merged.clear();
    }
}

/// Nothing is known of what the element's attributes leave or of its content (a document
/// shell's tags in a template, markup the hydrating client adopts).
fn forget(effective: &mut Effective) {
    for attribute in &mut effective.attributes {
        solid_kernel::work::tick();
        if matches!(
            attribute.fate,
            Fate::Final | Fate::MaybeOverridden | Fate::MergedInto(_)
        ) {
            attribute.fate = Fate::Unknown { evaluated: None };
        }
    }
    effective.merged.clear();
    effective.content.writer = ContentWriter::Unknown;
}

/// A hydrating client adopts the server's markup: the template is not cloned, and the
/// runtime's helpers (`setAttribute`, `setProperty`, `className`, `style`, `spread`'s
/// attributes) skip their first write, so what they leave on an adopted element is the
/// server's. Only listeners, refs and plain property assignments are as on a fresh element.
fn hydration(effective: &mut Effective) {
    for attribute in &mut effective.attributes {
        solid_kernel::work::tick();
        if !matches!(
            attribute.fate,
            Fate::Final | Fate::MaybeOverridden | Fate::MergedInto(_)
        ) {
            continue;
        }
        let as_fresh = !attribute.writes.is_empty()
            && attribute.writes.iter().all(|write| match &write.path {
                WritePath::Listener { .. } | WritePath::Ref => true,
                WritePath::Dom { shape, .. } => matches!(
                    shape,
                    WriteShape::Member { .. }
                        | WriteShape::Data
                        | WriteShape::ClassToggle { .. }
                        | WriteShape::Stateful { .. }
                ),
                _ => false,
            });
        if !as_fresh {
            unknown(attribute);
        }
    }
    effective.merged.clear();
    if let ContentWriter::Attribute { index, .. } = effective.content.writer
        && matches!(effective.attributes[index].fate, Fate::Unknown { .. })
    {
        effective.content.writer = ContentWriter::Unknown;
    }
}

/// What the server writes and the client omits is on the element a hydrating client adopts:
/// a namespace root's `xmlns`, `$key` (as `_key`), and a `<noscript>`'s children (as text when
/// scripting is on). The client's omission says nothing of the adopted element.
fn adopted_server_writes(element: &Element, effective: &mut Effective) {
    for attribute in &mut effective.attributes {
        solid_kernel::work::tick();
        if matches!(
            attribute.fate,
            Fate::Omitted(Omission::Key | Omission::Xmlns)
        ) {
            unknown(attribute);
        }
    }
    if element.tag == "noscript" && effective.content.writer == ContentWriter::None {
        effective.content.writer = ContentWriter::Unknown;
    }
}

/// The value a planned DOM attribute writes.
fn dom_value(value: &PlanValue<'_>) -> WriteValue {
    match value {
        PlanValue::None => WriteValue::Bare,
        PlanValue::Literal(text) => WriteValue::Text(text.clone()),
        PlanValue::Folded(folded, ..) => WriteValue::Folded((*folded).clone()),
        PlanValue::Slot(slot) => slot_value(slot),
        PlanValue::Object {
            slot, container, ..
        } => WriteValue::Dynamic {
            source: Some(*container),
            reactive: matches!(slot, AttrSlot::Write { dynamic: true, .. }),
            marked: matches!(slot, AttrSlot::Write { marked: true, .. }),
        },
        PlanValue::Part { property, .. } => match &property.evaluated {
            Some(ConfidentValue::Str(text)) => WriteValue::Folded(Confident::Str(text.clone())),
            Some(ConfidentValue::Num(number)) => WriteValue::Folded(Confident::Num(*number)),
            Some(ConfidentValue::Bool(value)) => WriteValue::Folded(Confident::Bool(*value)),
            Some(ConfidentValue::Nullish | ConfidentValue::Object) | None => WriteValue::Dynamic {
                source: Some(property.value),
                reactive: property.dynamic,
                marked: property.marked,
            },
        },
        PlanValue::NoInline(inner) => dom_value(inner),
    }
}

/// The value an attribute slot writes as written.
fn slot_value(slot: &AttrSlot) -> WriteValue {
    let source = |value: &PlanExpr| match value {
        PlanExpr::Source(value) => Some(*value),
        PlanExpr::Folded(_) | PlanExpr::Synth(_) | PlanExpr::Show(_) => None,
    };
    match slot {
        AttrSlot::Inline { value, .. } => inline_value(value),
        AttrSlot::Write { nullish: true, .. } => WriteValue::Nullish,
        AttrSlot::Write {
            value,
            dynamic,
            marked,
            ..
        } => WriteValue::Dynamic {
            source: source(value),
            reactive: *dynamic,
            marked: *marked,
        },
        AttrSlot::Event {
            handler, dynamic, ..
        } => WriteValue::Dynamic {
            source: source(&handler.value),
            reactive: *dynamic,
            marked: false,
        },
        AttrSlot::Ref(shape) => WriteValue::Dynamic {
            source: source(&shape.value),
            reactive: false,
            marked: false,
        },
        AttrSlot::Children(children) => match &children.folded {
            Some(value) => inline_value(value),
            None => WriteValue::Dynamic {
                source: children
                    .child
                    .as_ref()
                    .and_then(|child| source(&child.value)),
                reactive: children
                    .child
                    .as_ref()
                    .is_some_and(|child| child.kind == crate::InsertKind::Dynamic),
                marked: false,
            },
        },
    }
}

fn inline_value(value: &InlineValue) -> WriteValue {
    match value {
        InlineValue::Bare => WriteValue::Bare,
        InlineValue::Text(text) => WriteValue::Text(text.clone()),
        InlineValue::Folded(folded) => WriteValue::Folded(folded.clone()),
    }
}

/// The name and span of each attribute slot as written.
fn slot_name(slot: &AttrSlot) -> (String, Span) {
    match slot {
        AttrSlot::Inline { name, span, .. }
        | AttrSlot::Write { name, span, .. }
        | AttrSlot::Event { name, span, .. } => (name.clone(), *span),
        AttrSlot::Ref(shape) => ("ref".to_owned(), shape.span),
        AttrSlot::Children(children) => ("children".to_owned(), children.span),
    }
}

fn blank(element: &Element) -> Vec<EffectiveAttr> {
    element
        .attrs
        .iter()
        .map(|slot| {
            let (name, span) = slot_name(slot);
            EffectiveAttr {
                name,
                span,
                fate: Fate::Final,
                writes: Vec::new(),
                emitted: true,
            }
        })
        .collect()
}

/// The children of `element` that render when its JSX children do.
fn all_children(element: &Element) -> Vec<usize> {
    (0..element.children.len()).collect()
}

fn dom_fact(
    element: &Element,
    mode: Mode,
    options: &ModeOptions,
    placement: Placement,
) -> (Effective, bool) {
    if let Some(spread) = &element.spread {
        return (spread_fact(element, spread, mode, Renderer::Dom), true);
    }
    let attr_options = DomAttrOptions {
        hydratable: mode.hydratable(),
        dev: options.dev,
        inline_styles: options.inline_styles,
    };
    let tag = element.tag.as_str();
    let mut attributes = blank(element);
    // The planning refuses only on input no valid module reaches; the fact is then unknown.
    // Only a template's root leaves `xmlns` to the template's wrapper.
    let skip_xmlns = placement.template_root
        && (solid_html::xml_wrapper(tag, element.xmlns.as_deref()).is_some()
            || tag == "svg"
            || tag == "math");
    let Ok(planned) = dom::plan_attributes(element, skip_xmlns, attr_options) else {
        for attribute in &mut attributes {
            solid_kernel::work::tick();
            attribute.fate = Fate::Unknown { evaluated: None };
        }
        let effective = Effective {
            mode,
            renderer: Renderer::Dom,
            adopted: false,
            spread: false,
            attributes,
            merged: Vec::new(),
            content: Content {
                writer: ContentWriter::Unknown,
                children: Vec::new(),
                writers: Vec::new(),
                raw: false,
            },
        };
        return (effective, false);
    };
    let mut planned_slots = vec![false; element.attrs.len()];
    let mut merged = Vec::new();
    let mut writers = Vec::new();
    for plan in &planned.attributes {
        solid_kernel::work::tick();
        let mut value = dom_value(&plan.value);
        // A marker before an object marks each of its properties (`dom::bound_in_effect`).
        if plan.marked
            && let WriteValue::Dynamic { marked, .. } = &mut value
        {
            *marked = true;
        }
        let write = |path: WritePath, target: String| Write {
            target,
            path,
            value: value.clone(),
        };
        let written = match dom::disposition(plan, tag, attr_options) {
            Disposition::Skip => Err(if plan.key == "$ServerOnly" {
                Omission::ServerOnly
            } else {
                Omission::False
            }),
            Disposition::Inline(_) => Ok(write(WritePath::Template, plan.key.clone())),
            // Explicit JSX children win over `textContent`.
            Disposition::Runtime if element.flags.has_jsx_children && plan.key == "textContent" => {
                Err(Omission::BesideJsxChildren)
            }
            Disposition::Runtime => Ok(match plan.value {
                PlanValue::Slot(AttrSlot::Event { .. }) => {
                    let event = plan.key[2..].to_ascii_lowercase();
                    let delegated =
                        dom::delegates(&event, options.delegate_events, &options.delegated_events);
                    write(WritePath::Listener { delegated }, event)
                }
                PlanValue::Slot(AttrSlot::Ref(_)) => write(WritePath::Ref, plan.key.clone()),
                _ => {
                    let effect = dom::bound_in_effect(plan, options.effect_wrapper);
                    let (literal, assigns_identifier) = match &plan.value {
                        PlanValue::Literal(_)
                        | PlanValue::Folded(Confident::Str(_) | Confident::Num(_), ..) => {
                            (true, false)
                        }
                        PlanValue::Part { property, .. } => (
                            false,
                            property.assigns_identifier && property.fold.is_none(),
                        ),
                        _ => (false, false),
                    };
                    let shape = if effect {
                        dom::write_shape(
                            &plan.key,
                            tag,
                            true,
                            false,
                            element.flags.maybe_checkable,
                            plan.synthesized,
                            false,
                            attr_options,
                        )
                    } else {
                        dom::write_shape(
                            &plan.key,
                            tag,
                            false,
                            literal,
                            element.flags.maybe_checkable,
                            plan.synthesized,
                            assigns_identifier,
                            attr_options,
                        )
                    };
                    write(WritePath::Dom { shape, effect }, plan.key.clone())
                }
            }),
        };
        let Some(slot) = plan.slot else {
            if let Ok(write) = written {
                merged.push(write);
            }
            continue;
        };
        planned_slots[slot] = true;
        match written {
            Ok(write) => {
                // Each child property the DOM writes is content (`prop:` ones too).
                if plan.synthesized == Synthesized::No
                    && ContentKey::of(&plan.key).is_some()
                    && !writers.contains(&slot)
                {
                    writers.push(slot);
                }
                attributes[slot].writes.push(write);
            }
            Err(omission) => {
                if attributes[slot].writes.is_empty() {
                    attributes[slot].fate = Fate::Omitted(omission);
                }
            }
        }
    }
    for &(slot, winner) in &planned.shadowed {
        solid_kernel::work::tick();
        planned_slots[slot] = true;
        attributes[slot].fate = match winner {
            Some(winner) => Fate::ShadowedBy(winner),
            None => Fate::MergedInto(None),
        };
    }
    for &(slot, into) in &planned.merged {
        solid_kernel::work::tick();
        planned_slots[slot] = true;
        attributes[slot].fate = Fate::MergedInto(into);
    }
    // A slot written and omitted in parts (a class object's falsy properties) is written.
    for attribute in &mut attributes {
        solid_kernel::work::tick();
        if !attribute.writes.is_empty() {
            attribute.fate = Fate::Final;
        }
    }
    let textarea = planned.content.as_ref().and_then(|content| content.slot);
    if let Some(slot) = textarea {
        planned_slots[slot] = true;
        attributes[slot].writes.push(Write {
            target: "value".to_owned(),
            path: WritePath::Content(ContentKey::TextareaValue),
            value: dom_value(&planned.content.as_ref().expect("a content").value),
        });
    }
    let promoted = promoted_children(element);
    for (slot, attribute) in element.attrs.iter().enumerate() {
        solid_kernel::work::tick();
        if planned_slots[slot] {
            continue;
        }
        let fate = match attribute {
            // A textarea's literal default value replaces its children, a promoted one too.
            AttrSlot::Children(_) if textarea.is_some() => {
                Fate::Omitted(Omission::ReplacedByTextareaValue)
            }
            AttrSlot::Children(_) => match promoted {
                Some(promoted) if promoted == slot => {
                    attributes[slot].writes.push(Write {
                        target: "children".to_owned(),
                        path: WritePath::Content(ContentKey::Children),
                        value: slot_value(attribute),
                    });
                    Fate::Final
                }
                Some(promoted) => Fate::ShadowedBy(promoted),
                None => Fate::Omitted(Omission::BesideJsxChildren),
            },
            _ => {
                let (name, _) = slot_name(attribute);
                match name.as_str() {
                    "$key" => Fate::Omitted(Omission::Key),
                    "xmlns" => Fate::Omitted(Omission::Xmlns),
                    // Planned into nothing: a class object whose every property is falsy.
                    _ => Fate::Omitted(Omission::Empty),
                }
            }
        };
        attributes[slot].fate = fate;
    }
    // A slot every part of which folded away (a class object of falsy values) writes nothing.
    for (slot, attribute) in attributes.iter_mut().enumerate() {
        solid_kernel::work::tick();
        if attribute.fate == Fate::Final && attribute.writes.is_empty() && planned_slots[slot] {
            attribute.fate = Fate::Omitted(Omission::Empty);
        }
    }
    let void = solid_html::is_void_element(tag);
    let children = if void || textarea.is_some() || tag == "noscript" {
        Vec::new()
    } else {
        all_children(element)
    };
    let writer = if let Some(slot) = textarea {
        ContentWriter::Attribute {
            index: slot,
            key: ContentKey::TextareaValue,
        }
    } else if let Some(&slot) = writers.last() {
        ContentWriter::Attribute {
            index: slot,
            key: ContentKey::of(&attributes[slot].name).unwrap_or(ContentKey::Children),
        }
    } else if let Some(slot) = promoted.filter(|_| !children.is_empty()) {
        ContentWriter::Attribute {
            index: slot,
            key: ContentKey::Children,
        }
    } else if !children.is_empty() {
        ContentWriter::Children
    } else {
        ContentWriter::None
    };
    if let Some(slot) = textarea {
        writers.push(slot);
    }
    writers.sort_unstable();
    let effective = Effective {
        mode,
        renderer: Renderer::Dom,
        adopted: false,
        spread: false,
        attributes,
        merged,
        content: Content {
            writer,
            children,
            writers,
            raw: false,
        },
    };
    (effective, true)
}

fn server_fact(element: &Element, mode: Mode) -> Effective {
    if let Some(spread) = &element.spread {
        return spread_fact(element, spread, mode, Renderer::Server);
    }
    let tag = element.tag.as_str();
    let mut attributes = blank(element);
    let bound = ssr::bound_slots(element);
    let planned = ssr::plan(element, bound);
    let mut content = ssr::Content::default();
    let mut content_slots = Vec::new();
    for attribute in &planned.attributes {
        solid_kernel::work::tick();
        let slot = attribute.slot;
        let value = match &attribute.value {
            ssr::Value::Bare => WriteValue::Bare,
            ssr::Value::Text(text) => WriteValue::Text((*text).to_owned()),
            ssr::Value::Folded(folded) => WriteValue::Folded((*folded).clone()),
            ssr::Value::Runtime(slot) => slot_value(slot),
        };
        let target = attribute.key.clone();
        let write = |path| Write {
            target: target.clone(),
            path,
            value: value.clone(),
        };
        let fate_or_write = match ssr::classify(attribute) {
            Classified::Omitted(omission) => Err(match omission {
                ssr::Omission::Prop => Omission::ClientProperty,
                ssr::Omission::Event => Omission::ServerEvent,
                ssr::Omission::ServerOnly => Omission::ServerOnly,
                ssr::Omission::BareChildProperty => Omission::BareChildProperty,
                ssr::Omission::False => Omission::False,
                ssr::Omission::EmptyStyle => Omission::Empty,
            }),
            Classified::Bare | Classified::Static { .. } => Ok(write(WritePath::Template)),
            Classified::Content(value) => {
                if content.record(tag, &attribute.key, value) {
                    content_slots.push(slot);
                    Ok(write(WritePath::Content(
                        ContentKey::of(&attribute.key).unwrap_or(ContentKey::Children),
                    )))
                } else {
                    Err(Omission::Void)
                }
            }
            Classified::Ref(_) => Ok(write(WritePath::Ref)),
            Classified::Runtime(AttrSlot::Write {
                object,
                template,
                dynamic_with_tags,
                marked,
                ..
            }) => {
                let form = ssr::write_form(&attribute.key, object.as_deref(), *template);
                if form == WriteForm::EmptyStyle {
                    Err(Omission::Empty)
                } else {
                    Ok(write(WritePath::Server {
                        form,
                        hoisted: *dynamic_with_tags && !marked,
                    }))
                }
            }
            Classified::Runtime(_) => unreachable!("only writes are written at runtime"),
        };
        match fate_or_write {
            Ok(write) => attributes[slot].writes.push(write),
            Err(omission) => attributes[slot].fate = Fate::Omitted(omission),
        }
    }
    for &(slot, winner) in &planned.shadowed {
        solid_kernel::work::tick();
        attributes[slot].fate = Fate::ShadowedBy(winner);
    }
    for &slot in bound {
        solid_kernel::work::tick();
        attributes[slot].fate = Fate::Final;
        attributes[slot].writes.push(Write {
            target: "value".to_owned(),
            path: WritePath::Selection,
            value: slot_value(&element.attrs[slot]),
        });
    }
    // Only the last bound `value` is read.
    if let Some((&last, earlier)) = bound.split_last() {
        for &slot in earlier {
            solid_kernel::work::tick();
            attributes[slot].fate = Fate::ShadowedBy(last);
            attributes[slot].writes.clear();
        }
    }
    let textarea = planned.content.as_ref().map(|content| content.slot);
    if let Some(slot) = textarea {
        attributes[slot].writes.push(Write {
            target: "value".to_owned(),
            path: WritePath::Content(ContentKey::TextareaValue),
            value: slot_value(&element.attrs[slot]),
        });
    }
    let void = solid_html::is_void_element(tag);
    let replaces = ssr::Content::replaces_children(element);
    // Only the last child property is written, and none beside JSX children.
    let last = content_slots.last().copied();
    for &slot in &content_slots {
        solid_kernel::work::tick();
        if !replaces || textarea.is_some() {
            attributes[slot].fate = Fate::Omitted(Omission::BesideJsxChildren);
            attributes[slot].writes.clear();
        } else if Some(slot) != last {
            attributes[slot].fate = Fate::ShadowedBy(last.expect("a last child property"));
            attributes[slot].writes.clear();
        }
    }
    // The children the plan promoted from a `children` attribute render when that attribute
    // is the content the server writes.
    let promoted_written = promoted_children(element)
        .is_some_and(|promoted| replaces && textarea.is_none() && last == Some(promoted));
    let children = if void
        || textarea.is_some()
        || (element.children_source != ChildrenSource::Jsx && !promoted_written)
    {
        Vec::new()
    } else {
        all_children(element)
    };
    let writer = match (textarea, last) {
        (Some(slot), _) => ContentWriter::Attribute {
            index: slot,
            key: ContentKey::TextareaValue,
        },
        (None, Some(slot)) if replaces => ContentWriter::Attribute {
            index: slot,
            key: ContentKey::of(&attributes[slot].name).unwrap_or(ContentKey::Children),
        },
        _ if !children.is_empty() => ContentWriter::Children,
        _ => ContentWriter::None,
    };
    let writers = match writer {
        ContentWriter::Attribute { index, .. } => vec![index],
        ContentWriter::None
        | ContentWriter::Children
        | ContentWriter::Spread
        | ContentWriter::Unknown => Vec::new(),
    };
    Effective {
        mode,
        renderer: Renderer::Server,
        adopted: false,
        spread: false,
        attributes,
        merged: Vec::new(),
        content: Content {
            writer,
            children,
            writers,
            raw: (matches!(tag, "script" | "style") && !element.flags.foreign_raw_text)
                || content.raw,
        },
    }
}

fn universal_fact(element: &Element, mode: Mode, options: &ModeOptions) -> Effective {
    if let Some(spread) = &element.spread {
        return spread_fact(element, spread, mode, Renderer::Universal);
    }
    let mut attributes = blank(element);
    let promoted = promoted_children(element);
    // Every attribute is a prop, in source order: the renderer decides what a repeated one
    // does, so none shadows another here.
    for (index, slot) in element.attrs.iter().enumerate() {
        solid_kernel::work::tick();
        let (name, _) = slot_name(slot);
        let path = match slot {
            AttrSlot::Ref(_) => WritePath::Ref,
            AttrSlot::Children(_) => {
                if Some(index) == promoted {
                    WritePath::Content(ContentKey::Children)
                } else {
                    attributes[index].fate = match promoted {
                        Some(promoted) => Fate::ShadowedBy(promoted),
                        None => Fate::Omitted(Omission::BesideJsxChildren),
                    };
                    continue;
                }
            }
            AttrSlot::Inline { .. } | AttrSlot::Write { .. } | AttrSlot::Event { .. } => {
                WritePath::Prop {
                    effect: universal::in_effect(slot, options.effect_wrapper),
                }
            }
        };
        attributes[index].writes.push(Write {
            target: name,
            path,
            value: slot_value(slot),
        });
    }
    // The renderer gives each prop its meaning: its operations are known, not what they leave
    // (two props of one name both reach it; one may replace the content).
    let mut props = false;
    for attribute in &mut attributes {
        solid_kernel::work::tick();
        if attribute
            .writes
            .iter()
            .any(|write| matches!(write.path, WritePath::Prop { .. }))
        {
            attribute.fate = Fate::Unknown {
                evaluated: Some(true),
            };
            props = true;
        }
    }
    // A prop may replace the content the promoted `children` attribute inserts.
    if props && let Some(index) = promoted {
        unknown(&mut attributes[index]);
    }
    let children = all_children(element);
    let writer = match promoted {
        _ if props => ContentWriter::Unknown,
        Some(index) => ContentWriter::Attribute {
            index,
            key: ContentKey::Children,
        },
        None if !children.is_empty() => ContentWriter::Children,
        None => ContentWriter::None,
    };
    Effective {
        mode,
        renderer: Renderer::Universal,
        adopted: false,
        spread: false,
        attributes,
        merged: Vec::new(),
        content: Content {
            writer,
            writers: promoted.into_iter().collect(),
            children,
            raw: false,
        },
    }
}

/// A spread element: every entry is a prop of the runtime's `spread`, in order; a later prop of
/// the same name in the same object shadows an earlier one (its getter never runs). Refs follow.
///
/// A source may hold any key, in any spelling: a prop's sink is never known to be its own
/// (unknown, evaluated when no source follows it). The server bakes the attributes after its
/// last source into markup ([`ssr::spread_tail`]): each of them is evaluated and written in
/// order, and the props of their names in the sources are skipped.
fn spread_fact(
    element: &Element,
    spread: &crate::Spread,
    mode: Mode,
    renderer: Renderer,
) -> Effective {
    let server = renderer == Renderer::Server;
    let tag = element.tag.as_str();
    let void = solid_html::is_void_element(tag);
    let mut attributes = Vec::with_capacity(spread.entries.len());
    let last_source = spread
        .entries
        .iter()
        .rposition(|entry| matches!(entry, SpreadEntry::Source { .. }));
    let defaults = ssr::SpreadFormDefaults::of(&spread.entries);
    let tail = if server {
        ssr::spread_tail(element, spread)
    } else {
        vec![false; spread.entries.len()]
    };
    // The last index of each prop's target outside the tail, to find what shadows what
    // (linear), and the targets the tail writes.
    let mut last_of: rustc_hash::FxHashMap<String, usize> = rustc_hash::FxHashMap::default();
    let mut tail_targets: rustc_hash::FxHashSet<String> = rustc_hash::FxHashSet::default();
    for (index, entry) in spread.entries.iter().enumerate() {
        solid_kernel::work::tick();
        let (name, span, write, emitted) = match entry {
            SpreadEntry::Source {
                value,
                span,
                dynamic,
                ..
            } => (
                "...".to_owned(),
                *span,
                Some(Write {
                    target: "...".to_owned(),
                    path: WritePath::Spread,
                    value: WriteValue::Dynamic {
                        source: Some(*value),
                        reactive: *dynamic,
                        marked: false,
                    },
                }),
                true,
            ),
            SpreadEntry::Prop {
                name, span, value, ..
            } => {
                // The server writes a stateful property's default under the attribute's name,
                // and leaves the live property beside it to the client (upstream c70acfd).
                let server_key = server.then(|| defaults.key(tag, name));
                let client_only = server_key == Some(None);
                let omitted = if server {
                    ssr::spread_omits(name, element.flags.has_jsx_children) || client_only
                } else {
                    renderer == Renderer::Dom
                        && name == "children"
                        && element.flags.has_jsx_children
                };
                let target = if renderer == Renderer::Dom {
                    dom::spread_key(tag, name).to_owned()
                } else if let Some(Some(key)) = server_key {
                    key.to_owned()
                } else {
                    name.clone()
                };
                let write = (!omitted).then(|| Write {
                    target,
                    path: WritePath::Spread,
                    value: spread_value(value),
                });
                // The DOM's props carry a `children` beside JSX children (its runtime skips
                // it); the server's leave out what its runtime never reads.
                (name.clone(), *span, write, !(omitted && server))
            }
            // Server markup identity: the DOM's spread drops it; the universal one passes it.
            SpreadEntry::Key { span, value, .. } => (
                "$key".to_owned(),
                *span,
                (renderer != Renderer::Dom).then(|| Write {
                    target: if server { "_key" } else { "$key" }.to_owned(),
                    path: WritePath::Spread,
                    value: spread_value(value),
                }),
                renderer != Renderer::Dom,
            ),
        };
        let fate = match &write {
            None => Fate::Omitted(if name == "children" {
                Omission::BesideJsxChildren
            } else if name == "$key" {
                Omission::Key
            } else if name.starts_with("prop:") || (server && defaults.key(tag, &name).is_none()) {
                Omission::ClientProperty
            } else {
                Omission::ServerEvent
            }),
            // The server's element of a void tag returns before reading its children.
            Some(_) if server && void && name == "children" => Fate::Omitted(Omission::Void),
            // Overridden by a later write: decided once every entry is read.
            Some(write) if write.target == "..." => Fate::Final,
            Some(_) => Fate::Unknown {
                evaluated: (tail[index] || last_source.is_none_or(|last| last < index))
                    .then_some(true),
            },
        };
        if let Some(write) = &write
            && write.target != "..."
            && !matches!(fate, Fate::Omitted(_))
        {
            if tail[index] {
                tail_targets.insert(write.target.clone());
            } else {
                last_of.insert(write.target.clone(), index);
            }
        }
        let writes = match fate {
            Fate::Omitted(_) => Vec::new(),
            _ => write.into_iter().collect(),
        };
        attributes.push(EffectiveAttr {
            name,
            span,
            fate,
            writes,
            emitted,
        });
    }
    // A source's keys are not known: any later entry that writes may override one of them.
    if let Some(last_write) = attributes
        .iter()
        .rposition(|attribute| !attribute.writes.is_empty())
    {
        for attribute in &mut attributes[..last_write] {
            solid_kernel::work::tick();
            if attribute.fate == Fate::Final && attribute.name == "..." {
                attribute.fate = Fate::MaybeOverridden;
            }
        }
    }
    // How many sources come before each entry: two props are in one object literal when the
    // same number does.
    let sources_before: Vec<usize> = spread
        .entries
        .iter()
        .scan(0, |count, entry| {
            let before = *count;
            *count += usize::from(matches!(entry, SpreadEntry::Source { .. }));
            Some(before)
        })
        .collect();
    for (index, attribute) in attributes.iter_mut().enumerate() {
        solid_kernel::work::tick();
        if tail[index] {
            continue;
        }
        let Some(write) = attribute.writes.first() else {
            continue;
        };
        if write.target == "..." {
            continue;
        }
        if tail_targets.contains(&write.target) {
            // The tail's key is skipped in the sources: its getter may never run.
            attribute.fate = Fate::Unknown { evaluated: None };
        } else if let Some(&last) = last_of.get(&write.target)
            && last != index
        {
            if sources_before[last] == sources_before[index] {
                // A later prop of the same object literal: this getter is never read.
                attribute.fate = Fate::ShadowedBy(last);
                attribute.writes.clear();
            } else {
                attribute.fate = Fate::Unknown { evaluated: None };
            }
        }
    }
    for slot in &element.attrs {
        solid_kernel::work::tick();
        if let AttrSlot::Ref(shape) = slot {
            // The server runs a ref only when evaluating it calls something (its setup).
            let applied = !server || shape.calls;
            attributes.push(EffectiveAttr {
                name: "ref".to_owned(),
                span: shape.span,
                fate: if applied {
                    Fate::Final
                } else {
                    Fate::Omitted(Omission::ServerRef)
                },
                writes: applied
                    .then(|| Write {
                        target: "ref".to_owned(),
                        path: WritePath::Ref,
                        value: slot_value(slot),
                    })
                    .into_iter()
                    .collect(),
                emitted: applied,
            });
        }
    }
    let children = if void {
        Vec::new()
    } else {
        all_children(element)
    };
    let raw = server && matches!(tag, "script" | "style") && !element.flags.foreign_raw_text;
    Effective {
        mode,
        renderer,
        adopted: false,
        spread: true,
        attributes,
        merged: Vec::new(),
        content: Content {
            writer: ContentWriter::Spread,
            children,
            writers: Vec::new(),
            raw,
        },
    }
}

fn spread_value(value: &SpreadValue) -> WriteValue {
    match value {
        SpreadValue::Bare => WriteValue::Bare,
        SpreadValue::Text(text) => WriteValue::Text(text.clone()),
        SpreadValue::Expression {
            value,
            dynamic,
            literal,
            ..
        } => match literal {
            Some(literal) => WriteValue::Folded(literal.clone()),
            None => WriteValue::Dynamic {
                source: Some(*value),
                reactive: *dynamic,
                marked: false,
            },
        },
    }
}

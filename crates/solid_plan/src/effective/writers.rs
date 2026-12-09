//! Element and component writers, with reasons (FACTS2 W): for one native element in one
//! output mode and one sink, every attribute the plan writes it with, the one whose value the
//! plan leaves last, and why that is not known to be what remains ([`Reasons`]); for a
//! component element, the same per prop ([`ComponentProps`]).
//!
//! # The question
//!
//! "Which of this element's own attributes write this sink, which one wins, and what else on
//! the element may write it?" It is narrower than [`super::Fate::Final`], which claims the
//! value is final in the DOM whatever the module does: code that is not on the element (another
//! element's `ref` reaching it through `parentNode`, an effect, a library) is outside this fact,
//! and so are the module-wide conditions the fates read (a `ref` anywhere in the module). A rule
//! that needs the strong claim reads the fate.
//!
//! # Sinks
//!
//! [`Sink::attribute`] folds every spelling into one sink, as the fates do (case, dashes and
//! underscores, `prop:`/`attr:`/`bool:`, a namespace prefix, the reflected properties
//! `className`, `htmlFor`, `defaultValue`, `defaultChecked`, `defaultSelected`, `defaultMuted`,
//! `classList`): a property may reflect its attribute, so `prop:title` and `title` are one sink.
//! The class and the style are sinks of their own ([`Sink::Class`], [`Sink::Style`]), and so is
//! each class token a class object toggles ([`Sink::ClassToken`]) and each style property a
//! style object sets ([`Sink::StyleProperty`]): their writers are those that write the token or
//! property alone ([`SinkWriters::planned`]) and those that write the whole class or style
//! ([`SinkWriters::whole`]: `className` replaces every token, `cssText` every property). The
//! content ([`Sink::Content`]: a child property or `children` attribute in any spelling, a
//! textarea's value, and the JSX children, [`SinkWriters::children`]), each event's listeners
//! ([`Sink::Listener`], the event's lowercase name) and the refs ([`Sink::Ref`]) are the others.
//!
//! # The confident core
//!
//! [`SinkWriters::winner`] is the plan's own resolution, read before the fates are reduced to
//! their confident core: of the attributes that write the sink, the one the emitters keep
//! (a repeated attribute of one spelling is dropped for the last, a static `class` merged into
//! the first; a spread's prop of one name overrides an earlier one of the same name: the
//! runtime's `spread` takes a key from the last source that holds it). It is `None` when the
//! plan leaves the order to the parser or the runtime: several spellings or a property beside
//! its attribute ([`Reasons::REPEATED`]: the HTML parser keeps the first of two spellings, a
//! runtime write the last), or several content sources.
//!
//! [`SinkWriters::reasons`] is empty only when nothing else on the element may write the sink:
//! no spread, no `ref` (on a client) in any form (an inline function, a name, a member, an
//! array, a conditional, a directive factory), not a custom element, no refused attribute
//! targeting the sink, no other spelling, not a universal renderer's prop, nothing the platform
//! or the server rewrites ([`Reasons`] lists each). Then [`SinkWriters::decided`] is the
//! winner: when the element is built, its value is what the element's own attributes leave in
//! the sink, after every update (`solid_equiv/tests/render_facts.rs` holds this to Solid 2.0.4
//! in the DOM, SSR and hydration). [`SinkWriters::sole`] is `Yes` with one planned writer.
//!
//! Whether the element is built at all (emission, a dead branch) is [`super::RenderFacts`]'
//! `emitted`; the value a writer writes is its [`super::EffectiveAttr::writes`]. An attribute
//! the compiler drops without planning it (a user's `_hk`) writes nothing: asked where it is not
//! [`Reasons::SERVER_KEY`], its sink has no writer and no reason, as the output has none.
//!
//! # Cost
//!
//! The fact of a mode keeps each element's planned fates (one copy of a `Fate` per attribute);
//! the first question of the writers in that mode builds every element's, one pass per element
//! over its attributes and their writes into a hash index by sink (O(attributes + writes)), so
//! a rule that reads only the fates does not pay for them. A query is a hash lookup plus O(1)
//! (the reasons that depend on positions compare the winner with the first and last spread
//! source). Nothing is rescanned per attribute: a sink's writers are listed once, and a
//! token's whole-class writers are the class sink's list, not a copy.

use rustc_hash::FxHashMap;
use solid_semantic::jsx::is_event_name;

use super::fact::{CONTENT, Effective, Fate, Mode, Omission, Renderer, name_sink};
use crate::{AttrSlot, Component, ComponentRef, Element, PropEntry, RemovedAttribute, SpreadEntry};

/// Why a sink's winner is not known to be what remains in it: bit flags, empty when nothing
/// else on the element may write the sink.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Reasons(u32);

impl Reasons {
    pub const NONE: Reasons = Reasons(0);
    /// A spread source before the winner: the runtime's `spread` applies the sink, re-applies
    /// it on every update of any source (`style` and `class` with no equality check), and an
    /// earlier source may hold another spelling of the sink, written whenever it changes. On a
    /// component, a source before the prop (the last source holding a key wins).
    pub const SPREAD_BEFORE: Reasons = Reasons(1 << 0);
    /// A spread source after the winner (or a source and no planned writer): it may hold the
    /// sink's key and override it.
    pub const SPREAD_AFTER: Reasons = Reasons(1 << 1);
    /// A `ref` on the element, on a client: user code runs with the element (an inline
    /// function, a name, a member assigned, an array, a conditional), after its attributes are
    /// written, and may write any sink (`el.classList.add`, `el.style.top`).
    pub const REF_MAY_WRITE: Reasons = Reasons(1 << 2);
    /// A `ref` whose evaluation calls something (a directive factory `ref={tooltip(o)}`, or
    /// an array holding one): its setup runs too. Set with [`Reasons::REF_MAY_WRITE`].
    pub const DIRECTIVE: Reasons = Reasons(1 << 3);
    /// Several writers the plan does not order: spellings of one sink (`title` and `TITLE`,
    /// `class` and `className`, an attribute and its `prop:`), several content sources, two
    /// listeners of one event, two refs, a universal renderer's repeated prop.
    pub const REPEATED: Reasons = Reasons(1 << 4);
    /// A Solid 1.x form the web transforms refuse targets the sink (`classList`, `attr:`,
    /// `bool:`, `on:`, `oncapture:`, `use:`): the compile fails (a universal renderer takes it
    /// as a prop: a writer there).
    pub const REFUSED: Reasons = Reasons(1 << 5);
    /// A custom element or customized built-in: its definition's callbacks run on it.
    pub const CUSTOM_ELEMENT: Reasons = Reasons(1 << 6);
    /// A universal renderer's prop: the renderer gives it its meaning.
    pub const UNIVERSAL: Reasons = Reasons(1 << 7);
    /// A hydrating client adopts the element as the server rendered it, without a template.
    pub const ADOPTED: Reasons = Reasons(1 << 8);
    /// The platform writes the sink itself: a `nonce` (hidden once connected), a named
    /// `details`' `open`, a `<select>`'s `value` (its options), an `<option>`'s `selected`
    /// outside the fresh client (the server marks it), a namespace root's `xmlns` (its
    /// template's wrapper), a `<selectedcontent>`'s content, a `<noscript>`'s content outside
    /// the fresh client, a document shell's tags (`html`, `head`, `body`: dropped by a template,
    /// merged into the page's).
    pub const PLATFORM: Reasons = Reasons(1 << 9);
    /// The server writes its own attribute in the sink first (a hydratable server's `_hk`,
    /// `$key` as `_key`), which the parser keeps over a later spelling.
    pub const SERVER_KEY: Reasons = Reasons(1 << 10);
    /// Raw server HTML or code that runs at parse anywhere in the module (an `innerHTML`, a
    /// `<script>`, a `<style>`'s text, a `<plaintext>`, a text content operation of a value not
    /// known at compile time, a spread on a native element, `Dynamic` or a component given an
    /// `innerHTML` or an `is`, a custom element): the server's markup may not parse as written.
    /// In the markup modes only (the server's, and a hydrating client, which adopts it).
    pub const MARKUP_RAW: Reasons = Reasons(1 << 11);
    /// JSX the mode emits in an attribute value of the element's family, which the server
    /// writes raw inside the quotes (where a `"` ends the value). In the markup modes only.
    pub const MARKUP_ATTRIBUTE: Reasons = Reasons(1 << 13);
    /// The parser does not build the family as written: an HTML element in SVG or MathML
    /// content outside an integration point (a breakout tag: `<svg><div>` closes the `svg`), or
    /// a void element there, written with no end tag (`<svg><input><a>` makes the `a` the
    /// `input`'s child). On a client (a template, or what a hydrating client adopts); in the
    /// server's markup, for a breakout tag (a void element there only reparents what follows,
    /// in the same namespace).
    pub const MARKUP_FOREIGN: Reasons = Reasons(1 << 15);
    /// Any of the three causes the markup may not parse as written ([`Reasons::MARKUP_RAW`],
    /// [`Reasons::MARKUP_ATTRIBUTE`], [`Reasons::MARKUP_FOREIGN`]): a mask for
    /// [`Reasons::intersects`] and [`Reasons::without`], never set alone.
    pub const MARKUP: Reasons =
        Reasons(Reasons::MARKUP_RAW.0 | Reasons::MARKUP_ATTRIBUTE.0 | Reasons::MARKUP_FOREIGN.0);
    /// The plans hold no layout of the element in this mode: the planning refused it, or the
    /// universal mode over plans built for another renderer.
    pub const UNPLANNED: Reasons = Reasons(1 << 12);
    /// A spelling of a writer the mode keeps may or may not land in the sink (a writer the mode
    /// leaves out, `prop:` on the server, has no spelling there): the sinks fold every
    /// spelling that may share one (another case, dashes or underscores, a `prop:` or
    /// namespace prefix, `className` beside `class`, `innerhtml` beside `innerHTML`), but only
    /// the sink's own spelling is known to write it (Solid 2.0.4 writes `className` as a
    /// `classname` attribute; an SVG element keeps an attribute's case). For
    /// [`Sink::Attribute`], the asked spelling: a lowercase name with no prefix that every
    /// planned writer is written as.
    pub const ALIAS: Reasons = Reasons(1 << 14);

    const NAMES: [(Reasons, &'static str); 16] = [
        (Reasons::SPREAD_BEFORE, "SPREAD_BEFORE"),
        (Reasons::SPREAD_AFTER, "SPREAD_AFTER"),
        (Reasons::REF_MAY_WRITE, "REF_MAY_WRITE"),
        (Reasons::DIRECTIVE, "DIRECTIVE"),
        (Reasons::REPEATED, "REPEATED"),
        (Reasons::REFUSED, "REFUSED"),
        (Reasons::CUSTOM_ELEMENT, "CUSTOM_ELEMENT"),
        (Reasons::UNIVERSAL, "UNIVERSAL"),
        (Reasons::ADOPTED, "ADOPTED"),
        (Reasons::PLATFORM, "PLATFORM"),
        (Reasons::SERVER_KEY, "SERVER_KEY"),
        (Reasons::MARKUP_RAW, "MARKUP_RAW"),
        (Reasons::MARKUP_ATTRIBUTE, "MARKUP_ATTRIBUTE"),
        (Reasons::MARKUP_FOREIGN, "MARKUP_FOREIGN"),
        (Reasons::UNPLANNED, "UNPLANNED"),
        (Reasons::ALIAS, "ALIAS"),
    ];

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether every flag of `other` is set.
    pub fn contains(self, other: Reasons) -> bool {
        self.0 & other.0 == other.0
    }

    /// Whether any flag of `other` is set.
    pub fn intersects(self, other: Reasons) -> bool {
        self.0 & other.0 != 0
    }

    /// The flags of `self` that are not in `other`.
    pub fn without(self, other: Reasons) -> Reasons {
        Reasons(self.0 & !other.0)
    }

    /// The names of the flags set, in declaration order.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        Reasons::NAMES
            .into_iter()
            .filter(move |(flag, _)| self.contains(*flag))
            .map(|(_, name)| name)
    }
}

impl std::ops::BitOr for Reasons {
    type Output = Reasons;
    fn bitor(self, other: Reasons) -> Reasons {
        Reasons(self.0 | other.0)
    }
}

impl std::ops::BitOrAssign for Reasons {
    fn bitor_assign(&mut self, other: Reasons) {
        self.0 |= other.0;
    }
}

impl std::fmt::Debug for Reasons {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_empty() {
            return f.write_str("Reasons(NONE)");
        }
        f.write_str("Reasons(")?;
        for (index, name) in self.names().enumerate() {
            solid_kernel::work::tick();
            if index > 0 {
                f.write_str(" | ")?;
            }
            f.write_str(name)?;
        }
        f.write_str(")")
    }
}

/// Where a write lands on a native element (see the module documentation).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Sink {
    /// An attribute, by the spelling asked (`title`, `aria-label`): its writers are every
    /// attribute or property whose spelling may land in it ([`Sink::attribute`]), and only the
    /// asked spelling is known to (else [`Reasons::ALIAS`]).
    Attribute(String),
    /// The class, whole.
    Class,
    /// One class token, as a class object or array toggles it (exact case).
    ClassToken(String),
    /// The inline style, whole.
    Style,
    /// One style property, as a style object sets it (as written).
    StyleProperty(String),
    /// The listeners of one event (its lowercase name: `click` for `onClick`).
    Listener(String),
    /// The content: child properties, a textarea's value, the JSX children.
    Content,
    /// The refs.
    Ref,
}

impl Sink {
    /// The sink of an attribute written as `name` on `tag` (not an event handler's nor a
    /// ref's): [`Sink::Class`], [`Sink::Style`] or [`Sink::Content`] for a spelling of theirs,
    /// else [`Sink::Attribute`] of `name` as written.
    pub fn attribute(name: &str, tag: &str) -> Sink {
        match key_of(name, tag) {
            Sink::Attribute(_) => Sink::Attribute(name.to_owned()),
            other => other,
        }
    }

    /// The listeners of the event an `onX` handler names (`onClick`: `click`).
    pub fn listener(handler: &str) -> Sink {
        Sink::Listener(handler.get(2..).unwrap_or("").to_ascii_lowercase())
    }
}

/// The index key of an attribute written as `name` on `tag`: its spellings folded together
/// (`$key` is the server's `_key`).
fn key_of(name: &str, tag: &str) -> Sink {
    if name == "$key" {
        return Sink::Attribute("key".to_owned());
    }
    let folded = name_sink(name, tag);
    match folded.as_str() {
        "class" => Sink::Class,
        "style" => Sink::Style,
        CONTENT => Sink::Content,
        _ => Sink::Attribute(folded),
    }
}

/// The spelling an attribute written as `name` is known to write the sink keyed `key` with:
/// for an attribute, a lowercase name with no prefix nor namespace (the case is kept on an SVG
/// element, a prefix may not reflect); for the class `class` or `prop:className`; for the style
/// `style`; for the content a child property or `children` as Solid spells it, or a
/// textarea's `value`; `None` for a spelling that may not land there.
fn exact<'n>(name: &'n str, key: &Sink, textarea: bool) -> Option<&'n str> {
    match key {
        Sink::Attribute(_) => (!name.contains(':')
            && !name.starts_with('$')
            && !name.bytes().any(|byte| byte.is_ascii_uppercase()))
        .then_some(name),
        Sink::Class => matches!(name, "class" | "prop:className").then_some("class"),
        Sink::Style => (name == "style").then_some("style"),
        Sink::Content => (matches!(
            name.strip_prefix("prop:").unwrap_or(name),
            "innerHTML" | "textContent" | "innerText" | "children"
        ) || (textarea && matches!(name, "value" | "defaultValue")))
        .then_some(CONTENT),
        Sink::ClassToken(_) | Sink::StyleProperty(_) | Sink::Listener(_) | Sink::Ref => Some(""),
    }
}

/// The spellings a sink's planned writers are written as.
#[derive(Default, PartialEq, Eq)]
enum Spelling {
    #[default]
    None,
    /// Every one is this exact spelling.
    One(String),
    /// Several, or one that may not land in the sink.
    Mixed,
}

impl Spelling {
    fn add(&mut self, exact: Option<&str>) {
        *self = match (std::mem::take(self), exact) {
            (Spelling::None, Some(name)) => Spelling::One(name.to_owned()),
            (Spelling::One(one), Some(name)) if one == name => Spelling::One(one),
            _ => Spelling::Mixed,
        };
    }
}

/// One sink's writers.
#[derive(Default)]
struct Entry {
    /// The first planned writer's spelling (an attribute sink's name in [`Writers::sinks`]).
    name: String,
    spelling: Spelling,
    /// Every attribute writing it, in source order.
    planned: Vec<usize>,
    /// Those the plan keeps writing it in this mode: not dropped for a later one, not merged
    /// into another, not left out by the mode.
    kept: Vec<usize>,
    /// The class's or style's whole writers (of [`Sink::Class`]/[`Sink::Style`]).
    whole: Vec<usize>,
    whole_kept: Vec<usize>,
    winner: Option<usize>,
    /// Several kept writers the plan does not order.
    repeated: bool,
    /// The sink's own reasons (the element's, spread and ref reasons are added at the query).
    reasons: Reasons,
    /// The JSX children are a content source ([`Sink::Content`]).
    children: bool,
}

/// One native element's writers in one mode ([`super::RenderFacts::writers`]).
#[derive(Default)]
pub struct Writers {
    sinks: FxHashMap<Sink, Entry>,
    /// Reasons every sink takes.
    reasons: Reasons,
    /// The spread sources' attribute indexes, in source order.
    sources: Vec<usize>,
    /// The refs' attribute indexes, in source order.
    refs: Vec<usize>,
    /// [`Reasons::REF_MAY_WRITE`] (and [`Reasons::DIRECTIVE`]) on a client with a ref.
    ref_reasons: Reasons,
    /// Whether the element is a spread element (its attributes are the spread's entries).
    spread: bool,
    /// What the platform and the server write themselves, by sink ([`Platform::reasons`]).
    platform: Platform,
    /// A `<textarea>`: its `value` is its content.
    textarea: bool,
    /// What the JSX children print ([`Writers::children_markup`]).
    children_markup: Option<super::print::ChildrenMarkup>,
    /// What a client's template writes for them when all are static
    /// ([`Writers::static_children`]).
    static_children: Option<String>,
    /// A `<textarea>`'s content as each compiler writes it ([`Writers::textarea_text`]).
    textarea_text: Option<super::print::TextareaText>,
}

/// What the platform or the server writes on the element itself, whether or not an attribute
/// writes the sink too.
#[derive(Clone, Copy, Default)]
struct Platform {
    /// Not the fresh client: the server's markup decides.
    markup: bool,
    hydratable: bool,
    tag: Tag,
    /// A `details` with a `name`: the exclusive accordion closes it.
    named_details: bool,
    /// A `$key`: the server writes it as `_key`.
    keyed: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tag {
    #[default]
    Other,
    Select,
    Option,
    SelectedContent,
    Noscript,
}

impl Platform {
    fn reasons(self, sink: &Sink) -> Reasons {
        let mut reasons = Reasons::NONE;
        match sink {
            Sink::Attribute(name) => {
                if name == "nonce"
                    || (self.named_details && name == "open")
                    || (self.tag == Tag::Select && name == "value")
                    || (self.tag == Tag::Option && name == "selected" && self.markup)
                {
                    reasons |= Reasons::PLATFORM;
                }
                if self.markup
                    && ((name == "hk" && self.hydratable) || (name == "key" && self.keyed))
                {
                    reasons |= Reasons::SERVER_KEY;
                }
            }
            Sink::Content
                if self.tag == Tag::SelectedContent
                    || (self.tag == Tag::Noscript && self.markup) =>
            {
                reasons |= Reasons::PLATFORM;
            }
            _ => {}
        }
        reasons
    }
}

/// What [`Writers::of`] answers for one sink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SinkWriters<'w> {
    /// Every attribute (an index in [`super::Effective::attributes`]) that writes the sink, in
    /// source order, the dropped ones included; for a class token or a style property, those
    /// that write it alone.
    pub planned: &'w [usize],
    /// Of `planned`, those the plan keeps writing the sink in this mode, in source order: not
    /// dropped for a later writer ([`super::Fate::ShadowedBy`]), not merged into another, not
    /// left out by the mode (an omission that writes nothing, [`super::Omission`]: a child
    /// property beside JSX children on the server, a client property there, ...), but those
    /// whose omission leaves the sink empty (a value that folds to `false`, an empty object, a
    /// bare child property on the server). `planned` without `kept` is what the mode drops. For
    /// a class token or a style property, those that write it alone; for a component's prop
    /// ([`ComponentProps::prop`]), every entry of the name (the props object keeps the last).
    pub kept: &'w [usize],
    /// For a class token or a style property: the attributes that write the whole class or
    /// style, which write it too. Empty for the other sinks.
    pub whole: &'w [usize],
    /// The writer the plan leaves last (see the module documentation); `None` when the plan
    /// does not decide it, or nothing on the element writes the sink.
    pub winner: Option<usize>,
    /// [`Sink::Content`]: the JSX children are a content source in this mode (the winner then,
    /// when no attribute writes the content).
    pub children: bool,
    /// What else on the element may write the sink; empty when nothing does.
    pub reasons: Reasons,
}

/// Whether one writer is the only one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sole {
    /// The one planned writer, and nothing else on the element may write the sink.
    Yes(usize),
    /// Nothing else may write the sink, and there is not exactly one planned writer (none,
    /// several, or the JSX children).
    No,
    /// Something else may write the sink.
    Unknown(Reasons),
}

impl SinkWriters<'_> {
    /// The winner, when nothing else on the element may write the sink.
    pub fn decided(&self) -> Option<usize> {
        self.winner.filter(|_| self.reasons.is_empty())
    }

    /// Whether one planned attribute writes the sink and nothing else on the element may.
    pub fn sole(&self) -> Sole {
        if !self.reasons.is_empty() {
            return Sole::Unknown(self.reasons);
        }
        let one = match (self.planned, self.whole) {
            ([one], []) | ([], [one]) => Some(*one),
            ([one], [other]) if one == other => Some(*one),
            _ => None,
        };
        match (one, self.winner) {
            (Some(one), Some(winner)) if one == winner && !self.children => Sole::Yes(one),
            _ => Sole::No,
        }
    }
}

impl Writers {
    /// What the element's planned JSX children print (`print::children_markup`: the markup
    /// they write in every mode when the parser reads it back as them, the empty string when
    /// none renders; a promoted `children` attribute is an expression among them: unknown
    /// unless it renders nothing, `children={null}`),
    /// for an element with a content property (a child property or a `children` attribute, in
    /// any spelling);
    /// [`Unserialized::Unasked`](super::print::Unserialized::Unasked) for any other. Built with the
    /// writers, once per element.
    pub fn children_markup(&self) -> super::print::ChildrenMarkup {
        self.children_markup
            .clone()
            .unwrap_or(super::print::ChildrenMarkup::Unknown(
                super::print::Unserialized::Unasked,
            ))
    }

    /// The markup a client's template writes for the element's JSX children, when every one is
    /// static (`print::static_children`), for an element with a content property (as
    /// [`Writers::children_markup`]); `None` otherwise.
    pub fn static_children(&self) -> Option<&str> {
        self.static_children.as_deref()
    }

    /// A `<textarea>`'s content as the client's template and the server's markup write it
    /// (`print::textarea_text`), for one with a content property (as
    /// [`Writers::static_children`]); `None` otherwise (review 3 of lane B, F1).
    pub fn textarea_text(&self) -> Option<&super::print::TextareaText> {
        self.textarea_text.as_ref()
    }

    /// The writers of `sink`; a sink nothing on the element writes has no planned writer, and
    /// the reasons that apply to any sink (a spread, a ref, ...).
    pub fn of(&self, sink: &Sink) -> SinkWriters<'_> {
        solid_kernel::work::tick();
        static EMPTY: std::sync::LazyLock<Entry> = std::sync::LazyLock::new(Entry::default);
        let tag = if self.textarea { "textarea" } else { "" };
        let key = match sink {
            Sink::Attribute(name) => key_of(name, tag),
            other => other.clone(),
        };
        let entry = self.sinks.get(&key).unwrap_or(&EMPTY);
        // Whether a planned writer's spelling may not land in the sink asked.
        let mut alias = match (sink, &key) {
            (Sink::Attribute(name), Sink::Attribute(_)) => {
                entry.spelling != Spelling::None && entry.spelling != Spelling::One(name.clone())
            }
            (Sink::Attribute(name), _) => {
                entry.spelling != Spelling::None
                    && (entry.spelling == Spelling::Mixed
                        || exact(name, &key, self.textarea).is_none())
            }
            _ => entry.spelling == Spelling::Mixed,
        };
        let sink = &key;
        let whole = match sink {
            Sink::ClassToken(_) => Some(self.sinks.get(&Sink::Class).unwrap_or(&EMPTY)),
            Sink::StyleProperty(_) => Some(self.sinks.get(&Sink::Style).unwrap_or(&EMPTY)),
            _ => None,
        };
        let (winner, repeated, own_reasons, whole_planned, last) = match whole {
            None => (
                entry.winner,
                entry.repeated,
                entry.reasons,
                &[][..],
                entry.kept.last().or(entry.planned.last()).copied(),
            ),
            Some(whole) => {
                let (winner, repeated) = if entry.kept.is_empty() {
                    if self.spread {
                        (whole.winner, whole.repeated)
                    } else {
                        match whole.whole_kept[..] {
                            [] => (None, false),
                            [one] => (Some(one), false),
                            _ => (None, true),
                        }
                    }
                } else if entry.kept.len() + whole.whole_kept.len() > 2 {
                    // At least two distinct writers.
                    (None, true)
                } else {
                    match (&entry.kept[..], &whole.whole_kept[..]) {
                        ([one], []) => (Some(*one), false),
                        ([one], [other]) if one == other => (Some(*one), false),
                        _ => (None, true),
                    }
                };
                let last = [
                    entry.kept.last(),
                    whole.whole_kept.last(),
                    entry.planned.last(),
                    whole.whole.last(),
                ]
                .into_iter()
                .flatten()
                .max()
                .copied();
                alias |= whole.spelling == Spelling::Mixed;
                (
                    winner,
                    repeated || entry.repeated,
                    entry.reasons | whole.reasons,
                    &whole.whole[..],
                    last,
                )
            }
        };
        let mut reasons = own_reasons | self.reasons | self.platform.reasons(sink);
        if repeated {
            reasons |= Reasons::REPEATED;
        }
        if alias {
            reasons |= Reasons::ALIAS;
        }
        if *sink != Sink::Ref {
            reasons |= self.ref_reasons;
        }
        if let (Some(&first), Some(&last_source)) = (self.sources.first(), self.sources.last()) {
            match winner.or(last) {
                Some(anchor) => {
                    if first < anchor {
                        reasons |= Reasons::SPREAD_BEFORE;
                    }
                    if last_source > anchor {
                        reasons |= Reasons::SPREAD_AFTER;
                    }
                }
                None => reasons |= Reasons::SPREAD_AFTER,
            }
        }
        SinkWriters {
            planned: &entry.planned,
            kept: &entry.kept,
            whole: whole_planned,
            winner,
            children: entry.children,
            reasons,
        }
    }

    /// Every sink an attribute of the element writes (or a refused one targets), in no order:
    /// an attribute sink by its first planned writer's spelling.
    pub fn sinks(&self) -> impl Iterator<Item = Sink> + '_ {
        self.sinks.iter().map(|(key, entry)| match key {
            Sink::Attribute(_) if !entry.name.is_empty() => Sink::Attribute(entry.name.clone()),
            other => other.clone(),
        })
    }

    /// The spread sources' attribute indexes, in source order.
    pub fn sources(&self) -> &[usize] {
        &self.sources
    }

    /// The refs' attribute indexes, in source order.
    pub fn refs(&self) -> &[usize] {
        &self.refs
    }

    /// The reasons every sink of the element takes (not the spread's or the refs', which
    /// depend on the sink).
    pub fn reasons(&self) -> Reasons {
        self.reasons
    }

    /// The writers of `element` in `mode`, read from its fact (`effective`: the names, writes
    /// and children, which the confident core leaves as planned) and the plan's own fates
    /// (`fates`, before the core reduced them: [`Fate::ShadowedBy`] and [`Fate::MergedInto`]
    /// included, and `merged_style`, whether it merged a `style`); `reasons` are the element's
    /// own from the planning and the walk (unplanned, adopted, markup); `p_open`, whether a `p`
    /// may be open around it ([`super::fact::Placement::p_open`]).
    pub(super) fn build(
        element: &Element,
        effective: &Effective,
        fates: &[Fate],
        merged_style: bool,
        mode: Mode,
        reasons: Reasons,
        p_open: bool,
    ) -> Writers {
        let tag = element.tag.as_str();
        let client = !mode.server();
        let universal = effective.renderer == Renderer::Universal;
        let textarea = tag.eq_ignore_ascii_case("textarea");
        let mut writers = Writers {
            spread: effective.spread,
            textarea,
            ..Writers::default()
        };
        writers.reasons |= reasons;
        if universal {
            writers.reasons |= Reasons::UNIVERSAL;
        }
        if element.flags.custom_element {
            writers.reasons |= Reasons::CUSTOM_ELEMENT;
        }
        if matches!(tag, "html" | "head" | "body") {
            writers.reasons |= Reasons::PLATFORM;
        }
        // The refs, which run user code with the element on a client.
        for slot in &element.attrs {
            solid_kernel::work::tick();
            if let AttrSlot::Ref(shape) = slot
                && client
            {
                writers.ref_reasons |= Reasons::REF_MAY_WRITE;
                if shape.calls {
                    writers.ref_reasons |= Reasons::DIRECTIVE;
                }
            }
        }
        let entries = element
            .spread
            .as_ref()
            .map_or(0, |spread| spread.entries.len());
        let mut named_details = false;
        for (index, attribute) in effective.attributes.iter().enumerate() {
            solid_kernel::work::tick();
            let name = attribute.name.as_str();
            let sink = if effective.spread {
                if index >= entries {
                    Sink::Ref
                } else {
                    match &element.spread.as_ref().expect("a spread").entries[index] {
                        SpreadEntry::Source { .. } => {
                            writers.sources.push(index);
                            continue;
                        }
                        SpreadEntry::Prop { name, .. } if is_event_name(name) => {
                            Sink::listener(name)
                        }
                        SpreadEntry::Prop { .. } | SpreadEntry::Key { .. } => key_of(name, tag),
                    }
                }
            } else {
                match &element.attrs[index] {
                    AttrSlot::Ref(_) => Sink::Ref,
                    AttrSlot::Event { name, .. } => Sink::listener(name),
                    AttrSlot::Inline { .. } | AttrSlot::Write { .. } | AttrSlot::Children(_) => {
                        key_of(name, tag)
                    }
                }
            };
            if sink == Sink::Ref {
                writers.refs.push(index);
            }
            let fate = fates[index];
            let kept = kept(fate);
            if fate == Fate::Omitted(Omission::Xmlns) {
                writers.sinks.entry(sink.clone()).or_default().reasons |= Reasons::PLATFORM;
            }
            if sink == Sink::Attribute("name".to_owned()) && tag.eq_ignore_ascii_case("details") {
                named_details = true;
            }
            // A class or style attribute writes the whole sink unless every write is a token's
            // or a property's (a split object), and each token or property it writes alone.
            let parts = match sink {
                Sink::Class => Some("class:"),
                Sink::Style => Some("style:"),
                _ => None,
            };
            if let Some(prefix) = parts {
                // The DOM inlines a style object's static properties into the merged `style`
                // (the planning's [`Effective::merged`], no attribute's writes): which object
                // they came from is not kept, so every kept style attribute may have written
                // the whole attribute (fable-pr50 D1).
                let whole = attribute.writes.is_empty()
                    || attribute
                        .writes
                        .iter()
                        .any(|write| !write.target.starts_with(prefix))
                    || (sink == Sink::Style && kept && merged_style);
                let entry = writers.sinks.entry(sink.clone()).or_default();
                if whole {
                    entry.whole.push(index);
                    if kept {
                        entry.whole_kept.push(index);
                    }
                }
                for write in &attribute.writes {
                    solid_kernel::work::tick();
                    let Some(part) = write.target.strip_prefix(prefix) else {
                        continue;
                    };
                    let part = part.to_owned();
                    let sink = if prefix == "class:" {
                        Sink::ClassToken(part)
                    } else {
                        Sink::StyleProperty(part)
                    };
                    let entry = writers.sinks.entry(sink).or_default();
                    if entry.planned.last() != Some(&index) {
                        entry.planned.push(index);
                        if kept {
                            entry.kept.push(index);
                        }
                    }
                }
            }
            let spelling = exact(name, &sink, textarea);
            let entry = writers.sinks.entry(sink).or_default();
            if entry.planned.is_empty() {
                entry.name = name.to_owned();
            }
            // The reasons are the writers' the mode keeps: what the mode leaves out writes
            // nothing, under any spelling (an omission that leaves the sink empty writes it).
            if kept || !matches!(fate, Fate::Omitted(_)) {
                entry.spelling.add(spelling);
            }
            entry.planned.push(index);
            if kept {
                entry.kept.push(index);
            }
        }
        // The content's JSX children, unless a promoted `children` attribute provides them.
        let promoted = effective
            .attributes
            .iter()
            .zip(fates)
            .any(|(attribute, fate)| {
                kept(*fate)
                    && attribute.writes.iter().any(|write| {
                        write.path == super::WritePath::Content(super::ContentKey::Children)
                    })
            });
        if !effective.content.children.is_empty() && !promoted {
            writers.sinks.entry(Sink::Content).or_default().children = true;
        }
        // What the children print, for an element a content property competes with them on
        // (the only one a rule compares them for: an element without one is not walked).
        if writers
            .sinks
            .get(&Sink::Content)
            .is_some_and(|entry| !entry.planned.is_empty())
        {
            writers.children_markup = Some(super::print::children_markup(&element.children));
            writers.static_children = super::print::static_children(tag, &element.children, p_open);
            if textarea {
                writers.textarea_text = super::print::textarea_text(element, effective);
            }
        }
        // Refused forms, which the web transforms report (a universal renderer plans them as
        // written: writers of their own).
        if !universal {
            for removed in &element.removed {
                solid_kernel::work::tick();
                writers
                    .sinks
                    .entry(refused_key(removed, tag))
                    .or_default()
                    .reasons |= Reasons::REFUSED;
            }
        }
        writers.platform = Platform {
            markup: mode != Mode::Dom,
            hydratable: mode.hydratable(),
            tag: match tag {
                "select" => Tag::Select,
                "option" => Tag::Option,
                "noscript" => Tag::Noscript,
                _ if tag.eq_ignore_ascii_case("selectedcontent") => Tag::SelectedContent,
                _ => Tag::Other,
            },
            named_details,
            keyed: effective
                .attributes
                .iter()
                .any(|attribute| attribute.name == "$key"),
        };
        for entry in writers.sinks.values_mut() {
            solid_kernel::work::tick();
            let sources = entry.kept.len() + usize::from(entry.children);
            (entry.winner, entry.repeated) = if effective.spread {
                // The runtime's `spread` takes a key from the last source holding it: of one
                // key the last prop wins; two keys of one sink are applied in an order of
                // their own.
                match entry.kept.last() {
                    None => (None, false),
                    Some(&last) => {
                        let target = |index: usize| {
                            effective.attributes[index]
                                .writes
                                .first()
                                .map(|write| write.target.as_str())
                        };
                        let repeated = entry
                            .kept
                            .iter()
                            .any(|&index| target(index) != target(last));
                        ((!repeated).then_some(last), repeated)
                    }
                }
            } else {
                match (&entry.kept[..], sources) {
                    ([one], 1) => (Some(*one), false),
                    (_, 0 | 1) => (None, false),
                    _ => (None, true),
                }
            };
        }
        writers
    }
}

/// Whether an attribute of fate `fate` writes its sink in this mode (an omission for a value
/// that writes nothing does: it leaves the sink empty).
fn kept(fate: Fate) -> bool {
    match fate {
        Fate::ShadowedBy(_) | Fate::MergedInto(Some(_)) => false,
        Fate::Omitted(omission) => matches!(
            omission,
            Omission::False | Omission::Empty | Omission::BareChildProperty
        ),
        Fate::Final | Fate::MergedInto(None) | Fate::MaybeOverridden | Fate::Unknown { .. } => true,
    }
}

/// The index key of the sink a refused form targets.
fn refused_key(removed: &RemovedAttribute, tag: &str) -> Sink {
    let key = removed.key.as_str();
    let Some((namespace, name)) = key.split_once(':') else {
        // `classList`.
        return Sink::Class;
    };
    match namespace {
        "on" | "oncapture" => Sink::Listener(name.to_ascii_lowercase()),
        "use" => Sink::Ref,
        _ => key_of(name, tag),
    }
}

/// One component element's props ([`super::RenderFacts::component_props`]): per name, the
/// entries that write it (indexes in [`Component::props`]) and the spreads.
///
/// The props object is an object literal per run of entries, merged with the spreads in
/// order: of one name, the last entry wins (a later definition replaces an earlier one), the
/// JSX children are written last (`children`), a spread source after the winner may hold the
/// name ([`Reasons::SPREAD_AFTER`]). A `__proto__` prop is a prop like any other: the emitters
/// write it as `["__proto__"]: value`, an own property, never the object's prototype (#55). What the component does with its props (its
/// body, in this module or another) is outside the fact.
#[derive(Default)]
pub struct ComponentProps {
    names: FxHashMap<String, Vec<usize>>,
    spreads: Vec<usize>,
    children: bool,
}

impl ComponentProps {
    pub(super) fn build(component: &Component) -> ComponentProps {
        let mut props = ComponentProps {
            children: !component.children.is_empty(),
            ..ComponentProps::default()
        };
        for (index, entry) in component.props.iter().enumerate() {
            solid_kernel::work::tick();
            let name = match entry {
                PropEntry::Bare { name, .. }
                | PropEntry::Text { name, .. }
                | PropEntry::Value { name, .. } => name.as_str(),
                PropEntry::Ref { kind, .. } => {
                    if *kind == ComponentRef::Dropped {
                        continue;
                    }
                    "ref"
                }
                PropEntry::Spread { .. } => {
                    props.spreads.push(index);
                    continue;
                }
            };
            props.names.entry(name.to_owned()).or_default().push(index);
        }
        props
    }

    /// The entries that write prop `name`, the winner and the reasons.
    pub fn prop(&self, name: &str) -> SinkWriters<'_> {
        solid_kernel::work::tick();
        let planned = self.names.get(name).map_or(&[][..], Vec::as_slice);
        let children = self.children && name == "children";
        let winner = planned.last().copied().filter(|_| !children);
        let mut reasons = Reasons::NONE;
        if let (Some(&first), Some(&last)) = (self.spreads.first(), self.spreads.last()) {
            match winner.or(planned.last().copied()) {
                // The JSX children are written after every spread.
                _ if children => {}
                Some(anchor) => {
                    if first < anchor {
                        reasons |= Reasons::SPREAD_BEFORE;
                    }
                    if last > anchor {
                        reasons |= Reasons::SPREAD_AFTER;
                    }
                }
                None => reasons |= Reasons::SPREAD_AFTER,
            }
        }
        SinkWriters {
            planned,
            kept: planned,
            whole: &[],
            winner,
            children,
            reasons,
        }
    }

    /// Whether one entry writes prop `name` and nothing else in the props may (FACTS2's
    /// `ComponentProps::sole`): no spread, not `children` beside JSX children.
    pub fn sole(&self, name: &str) -> Sole {
        self.prop(name).sole()
    }

    /// The spread entries' indexes, in source order.
    pub fn spreads(&self) -> &[usize] {
        &self.spreads
    }
}

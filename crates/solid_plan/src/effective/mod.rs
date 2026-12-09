//! Render facts: what each native element really writes, per output mode, and the backends'
//! own verdicts on it.
//!
//! The emitters' per-mode attribute normalization lives here ([`dom`], [`ssr`], [`universal`]):
//! each emitter lays an element out from it, and [`Effective::of`] reads the same functions, so
//! the fact and the output cannot differ on what is planned (`solid_diff` holds the facts to the
//! output; `solid_equiv` holds them to the runtime on the cases a review found). A static
//! `class` or `style` in the markup is the one value the emitters rewrite after planning
//! (`solid_html::normalize_attribute_value`): its writes carry the rewritten text, and a value
//! whose meaning the rewrite may change is not final.
//!
//! [`RenderFacts`] answers per module: for an element (by node) and a mode, its
//! [`Effective`] (computed for every element of the module the first time that mode is asked,
//! then kept; a mode nobody asks costs nothing); whether the mode emits it and renders it
//! ([`RenderFacts::emitted`], [`RenderFacts::in_root_tree`]); the [`Verdict`]s the backend
//! gives; each element's [`Writers`] per sink, built on the first question of the mode from the
//! plan's own fates, kept with the fact ([`RenderFacts::writers`]:
//! the planned writers, the winner and the [`Reasons`] it is not known to remain, a question
//! narrower than the fates', see the `writers` module); and each component's
//! [`ComponentProps`] ([`RenderFacts::component_props`]).
//!
//! # The confident core
//!
//! The facts answer affirmatively only what the rules need and the emitted code decides alone;
//! everything else is unknown ([`Fate::Unknown`], [`ContentWriter::Unknown`], `None`), even
//! where the planning knows more. Every answer is about the root's tree as the mode builds and
//! mounts it, before any code that runs later (an event handler, an effect, a timer).
//!
//! **A root's family** is the root and the roots nested in it (JSX in an attribute, an insert,
//! a component's children), whose trees may be mounted into its own. Nothing of the module's
//! elements (their fates, content, membership) is answered on a client when user code may run
//! at mount on any of its trees: a `ref` anywhere in the module (`el.parentNode` reaches any
//! element, and a same-module component or a top-level root may be mounted into any family's
//! tree; a hydrating client's refs see the adopted element's ancestors), a spread (which may
//! hold one) or a custom element (whose callbacks run at insertion). Nor is anything of a
//! family when the parser does not build it as written: an HTML element in SVG or MathML
//! content outside an integration point (`<svg><font color>` closes the `svg`), and then on a
//! client neither what its elements evaluate. A family's membership and content writers are
//! not answered on a fresh client when its tree may change: a client property written on any
//! element other than its own content writer's (`prop:text`, `prop:tHead`, `prop:length`, any
//! property assignment). (Of the server's markup no tree is answered at all: below.) Code in
//! other modules (a component's own body, a library) is outside the facts: what it does to the
//! elements it is given or renders is not considered.
//!
//! **The server's markup** (SSR, hydratable SSR, and a hydrating client, which adopts it) is
//! parsed where it is written, which the module does not decide: a root's markup goes into
//! whatever element a caller inserts it in (a block in it closes a `p` around it, an `li` an
//! `li`, a `form` is dropped in a `form`), after whatever other roots wrote (an unclosed
//! formatting element of raw HTML is reconstructed inside it, a server-written `<script>` runs
//! at parse). There no tree is answered at all: no membership, no JSX-children or empty
//! content writer. Only a text content operation (`textContent`, `innerText`) of a string or a
//! number known at compile time is (an `innerHTML` makes the module raw: below), and what
//! attributes leave, unless the markup itself may break or code runs on it at parse: raw
//! server HTML anywhere in the module (an `innerHTML`, any `<script>`, with text, a `src` or
//! neither, in any spelling and of any type, which runs at parse; a `<style>`'s text, a
//! `<plaintext>`, a `textContent` or `innerText` of a value not known at compile time, which
//! the server writes unescaped when it is a template; a spread on a native element, whose
//! keys may hold an `innerHTML`, an `is` or a `<style>`'s `children`; `Dynamic`, or a
//! component given an `innerHTML` or an `is` in any spelling, which it may write on an
//! element) or a custom element (a dashed tag, an
//! `is`: its definition's callbacks run when the browser parses it, and reach any element)
//! makes every element's fates unknown; JSX the mode emits in an attribute value (SSR writes
//! its markup raw inside the quotes, where a `"` ends the value) makes its family's unknown.
//! The server's own attributes, which it writes first and the parser keeps over a later
//! spelling, share their sink with every case spelling of their names: a hydratable server's
//! `_hk`, and `$key`'s `_key` (which a hydrating client adopts). A document shell's tags
//! (`html`, `head`, `body`) merge into the page's own (the parser adds only the attributes the
//! page's lack): their fates are unknown. Raw HTML and custom elements in other modules are
//! outside the facts (a renamed `Dynamic` import given only a spread is a library's
//! component there).
//!
//! **Content the platform writes**: a customizable select's `<selectedcontent>` (Chrome since
//! 135) takes a clone of the selected option's content when it is inserted, whatever its own
//! content was. In every mode, its content writer and the fates of its content attributes are
//! unknown, and none of its children is in its root's tree.
//!
//! The affirmative answers are:
//!
//! - **An attribute's final static value** ([`Fate::Final`]): on a native element of the DOM or
//!   the server (not a universal renderer's) with no spread at all and, on a client, no `ref`
//!   (user code that runs on the element); of the server's markup, with no raw server HTML in
//!   the module nor JSX in an attribute value of the family (above); when no other attribute of the element lands in the
//!   same sink under any spelling (case, dashes, `prop:`/`attr:`/`bool:`, a namespace prefix, a
//!   reflected property: `className`, `htmlFor`, `defaultValue`, `defaultChecked`,
//!   `defaultSelected`, `defaultMuted`, `classList`; a `prop:` the server leaves out does not
//!   count there); when every write's value is known at compile time (text, folded, bare,
//!   nullish) and lands on its own target (no repeated key, a `style` string's declarations
//!   included; at most one non-custom style property, which a shorthand may join); when the
//!   parser reads the target and value back as written (no control character: a NUL, a CR, a
//!   tab in a class key); when no write is a client property's (`prop:`, a property
//!   assignment or `setProperty`: a setter may sanitize, throw, depend on a sibling or replace
//!   the element), unless it is the content writer's; not a `<select>`'s `value` (its options
//!   change it) nor, outside the fresh client, an `<option>`'s `selected` (the server marks it
//!   from the select's value, and a hydrating client adopts that markup); not an attribute the
//!   browser rewrites when it inserts the element, in any mode (an insertion step of the HTML
//!   standard): a `nonce` on any element (hidden, set to `""`, once connected under a
//!   header-delivered CSP) and the `open` of a `details` with a `name` not known to be empty
//!   (the exclusive accordion closes it when another open `details` of the group is in the
//!   document). A hydrating client
//!   adopts the server's markup: its helper writes are unknown there. [`Fate::MergedInto`]
//!   follows the same rule (the merged style is cleared otherwise). A style's value is the
//!   attribute's text, not what the CSSOM keeps of it (an invalid value, a unitless number).
//!   A `class` or `style` with whitespace other than single ASCII spaces (a no-break space, a
//!   run the emitters collapse), or a `style` with a CSS string or escape, is not final; the
//!   writes of one in the markup hold the text the emitters write (a style drops the space
//!   after `;` and `:`).
//! - **An omission**, for a value that folds to `false`, an empty style or class object, a
//!   `prop:` on the server, `$key` and a namespace root's `xmlns` on a fresh client, under the
//!   same conditions as `Final`.
//! - **What is evaluated** ([`EffectiveAttr::evaluated`]) when the element is built: whether
//!   its root's code runs at all (a dead branch, `false && <b/>`, `<Show when={false}>`, a
//!   function never called) is never answered, as for tree membership. Not answered on a
//!   spread element, inside a `<template>`, for a child property of a void element or of a
//!   universal renderer, nor on a client in a family the parser does not build as written. On
//!   an element the mode does not emit, nothing is evaluated (`Some(false)`) and every fate is
//!   unknown.
//! - **The content writer** (in the server modes and on a hydrating client, only a text
//!   content operation of a string or a number known at compile time; above; never a
//!   `<selectedcontent>`'s): with exactly one content source (a child property or `children`
//!   attribute in any spelling, a textarea's value, the emitted JSX children) and no spread,
//!   client `ref` or client custom element (whose lifecycle callbacks may write), either an
//!   unprefixed `innerHTML` or `textContent` on an element that is not void, a `template`, a
//!   `noscript` or a `textarea`, written by a content operation (not a template attribute) of
//!   a string, a number or a runtime value (on the server not in a raw-text element, which it
//!   escapes into or writes raw; on a hydratable server only a truthy one, a non-empty
//!   string or a non-zero finite number, as it writes a space for falsy content); or emitted JSX children that are all text and
//!   elements the HTML parser keeps as element children (not in raw text such as `<style>` or
//!   `<title>`, nor in a select other than its options and groups); with no source, none.
//! - **Tree membership** ([`RenderFacts::in_root_tree`]), on a fresh client or a universal
//!   renderer only (never of the server's markup; above): `Some(true)` for a root's outermost
//!   element (not a lowered `<Show>` branch) and the element children of an element whose
//!   content is its plain JSX children and that the parser keeps; never inside or at a
//!   document shell (`html`, `head`, `body`), a `template` or a `noscript`, on a spread
//!   element, on a void element given content, on an element an attribute may replace
//!   (`outerHTML`, `outerText`), nor on what a hydrating client adopts, nor in a family whose
//!   tree may change (above); `Some(false)` for an
//!   element the mode does not emit. It is membership in the root's tree, not reachability:
//!   whether a root is mounted at all (a discarded value, a branch of a conditional, a value
//!   passed to code that drops it, a mount that throws) is never answered.
//!   [`RenderFacts::built_as_written`] is the same answer without the premise on user code at
//!   mount (a `ref`, a spread or a custom element anywhere in the module): the tree as the mode
//!   builds it, which that code may change afterwards, as any later code may.
//! - **Emission** ([`RenderFacts::emitted`]), except for what a hydrating client adopts, and
//!   the [`Verdict`]s, which are the compiler's own validation of the elements it emits.
//!
//! Listeners, refs, spread sources, shadowing ([`Fate::ShadowedBy`], [`Fate::MaybeOverridden`])
//! and a spread's content ([`ContentWriter::Spread`]) are never answered affirmatively: no rule
//! needs them, and the runtime decides them. Each [`EffectiveAttr::writes`] stays the planned
//! operations (what the emitter lays out), whatever the fate.
//!
//! # Contract
//!
//! Every affirmative answer (a [`Fate`] other than [`Fate::Unknown`], a content writer other
//! than [`ContentWriter::Unknown`], `Some(..)` from `emitted`/`in_root_tree`, a verdict, an
//! attribute's `emitted == false`) agrees with what the mode emits and runs; "unknown" is
//! always a valid answer. The answers hold under these conditions:
//!
//! - **The plans** are the ones the compile in question builds: the same source and the same
//!   analysis options (`AnalysisOptions`: `universal`/the universal tags, `lower_show`,
//!   `wrap_conditionals`, `memo_wrapper`, the static marker, the built-ins). A
//!   [`RenderFacts`] belongs to the one build of plans it was made for (keyed on
//!   [`Plans::id`], unique per build; asking it of other plans panics) and caches nothing
//!   else: it is invalidated by dropping it with its plans; a new build needs a new one. The
//!   plans must not change after the first question: [`Plans`]' fields are public, and a
//!   mutated build keeps its id, so the cached answers would go stale without a panic.
//!   [`Mode::Universal`] is answered only for elements planned
//!   universal (`Element::universal`): over plans built for the DOM or the server, whose
//!   planning dropped what the universal transform keeps, its answers are unknown.
//! - **The output options** ([`ModeOptions`]) are the compile's. [`RenderFacts::new`] takes
//!   them; [`RenderFacts::without_options`] is for a caller that does not know them (a lint
//!   run without the host's configuration): what depends on them is then unknown (a runtime
//!   write's helper and timing, [`WritePath::Unknown`]; the DOM's `style` writes and the
//!   merged style).
//! - **The mode** is one of the five [`Mode`]s; nothing else (the source map, `validate`) changes
//!   what an element writes.
//! - **The compile succeeds** in that mode. Where it fails (`invalid-markup`, `solid/internal`:
//!   `<input children={<b/>}/>` on the DOM, `<table><tr>`), nothing is emitted, whatever the
//!   facts answer (`emitted` included). Of the compile's refusals, the [`Verdict`]s hold
//!   `removed-attribute` and `option-value-jsx`; the layout ones are
//!   `solid_compile::invalid_templates`.
//!
//! Which emitted element renders is decided only along element children from a root: an
//! element in a component's props or children, or in an attribute value, renders when that
//! code puts it in the tree, which is not known (`in_root_tree` is `None`); one in a value the mode
//! drops is not emitted at all.
//!
//! The root's tree is the one the emitted code builds, as the HTML parser of the markup's own
//! layout reads it, not every browser's reading. Where that reading depends on more than the
//! layout the validator checks (attributes on a `font` in foreign content), the family's tree
//! is not answered, nor is any tree of the server's markup (above). Hydration adopts the server's markup for every
//! element, not only the special roots [`Placement::adopted`] names (whose subtree has no
//! client template at all): a hydrating client's helper writes are unknown everywhere.
//!
//! - The children of a `<template>` are rendered into its inert `content`, not the document's
//!   tree.
//! - Nesting a parser repairs is judged by the layout verdicts
//!   (`solid_compile::invalid_templates`); where the compile accepts it, a child the parser may
//!   not keep as an element is not claimed (`<select><div><option/></div></select>`: jsdom's
//!   parser drops the `div`, a customizable-select parser keeps it), nor anything of a family
//!   with an HTML element in foreign content.
//! - On the server, a `<noscript>`'s children are rendered as elements of the markup; a browser
//!   with scripting parses them as text. (A hydrating client adopts that text: its `<noscript>`
//!   content is unknown.)
//! - A document shell's tags (`html`, `head`, `body`) are never built by a client template
//!   (`in_root_tree` is `None`); the server writes them, and a hydrating client adopts a shell
//!   root's.

use std::cell::OnceCell;

use oxc_span::Span;
use oxc_syntax::node::NodeId;
use rustc_hash::FxHashMap;
use solid_html::namespace::{Namespace, child_namespace, root_namespace};

pub mod dom;
mod fact;
pub mod print;
pub mod ssr;
pub mod universal;
mod writers;

pub use fact::{
    Content, ContentKey, ContentWriter, Effective, EffectiveAttr, Fate, Mode, ModeOptions,
    Omission, Placement, Renderer, Write, WritePath, WriteValue,
};
pub use writers::{ComponentProps, Reasons, Sink, SinkWriters, Sole, Writers};

use crate::{Element, PlanNode, Plans, RemovedAttribute, RootKey};

/// A compile error or decision the selected backend makes on an element, by mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// `solid/removed-attribute`: a Solid 1.x attribute form the web transforms refuse (every
    /// one, not only the first the compile reports). The tag its message names is the
    /// element's, kept once per element ([`RenderFacts::removed_message`]), never per verdict:
    /// an element with n removed forms and a tag of t bytes costs n + t, not n × t (sol-pr32 4).
    RemovedAttribute(RemovedAttribute),
    /// `solid/option-value-jsx`: JSX in an `<option>`'s value the server reads twice: unless the
    /// option is in a `<select>` with no `value` in the same server template (a spread
    /// element's children, a component's or a fragment's are templates of their own).
    OptionValueJsx(Span),
}

impl Verdict {
    /// The diagnostic code the backend reports it under.
    pub fn code(&self) -> &'static str {
        match self {
            Verdict::RemovedAttribute(_) => "solid/removed-attribute",
            Verdict::OptionValueJsx(_) => crate::OPTION_VALUE_JSX,
        }
    }

    pub fn span(&self) -> Span {
        match self {
            Verdict::RemovedAttribute(removed) => removed.span,
            Verdict::OptionValueJsx(span) => *span,
        }
    }
}

/// The render facts of one module's plans (see the module documentation): it belongs to one
/// build of plans ([`Plans::id`]), every question takes those plans, and it owns what it
/// computed and nothing else.
pub struct RenderFacts {
    plans: crate::PlansId,
    /// `None`: the output options are not known.
    options: Option<ModeOptions>,
    /// Without `options`: the `effectWrapper` option, when the caller knows it alone.
    effect_wrapper: Option<bool>,
    /// Per mode: every element's fact, presence and verdicts.
    modes: [OnceCell<ModeFacts>; 5],
    /// Per mode: every element's writers, built on the first question of the mode.
    writers: [OnceCell<FxHashMap<NodeId, Writers>>; 5],
    /// Every component element's props, by node (the same in every mode).
    components: OnceCell<FxHashMap<NodeId, ComponentProps>>,
}

#[derive(Default)]
struct ModeFacts {
    elements: FxHashMap<NodeId, ElementFacts>,
    verdicts: FxHashMap<NodeId, ElementVerdicts>,
}

/// The longest tag [`RenderFacts::removed_message`] writes whole, in bytes (HTML's longest
/// element name is 10; a custom element's is its author's).
pub const MAX_MESSAGE_TAG: usize = 64;

/// A copy of an element's tag for the facts to keep. Its bytes are charged to the work counter:
/// a copy is one allocation and no loop of ours whatever its length, so the scaling gate's
/// exact meters see neither its size nor how often it is made (sol-pr32 4: one per verdict,
/// n × t bytes for n removed forms on a t-byte tag, with every count linear).
fn copied_tag(tag: &str) -> Box<str> {
    solid_kernel::work::add(tag.len());
    tag.into()
}

/// The verdicts on one emitted element, with what they share.
struct ElementVerdicts {
    /// The element's tag as planned (what the compile's message names): one copy per element.
    tag: Box<str>,
    list: Vec<Verdict>,
}

/// An element's fact, and whether the mode emits it and renders it.
struct ElementFacts {
    /// Its root's family, an index into the compute's scans.
    family: usize,
    effective: Effective,
    /// The plan's own fates, before the confident core reduced them: what its [`Writers`]
    /// read, built on the first question ([`RenderFacts::writers`]).
    planned_fates: Box<[Fate]>,
    /// The reasons its writers take from the planning and the walk.
    writer_reasons: Reasons,
    /// The planning merged a `style` (a static one, or a style object's static properties),
    /// which the confident core may clear from `effective`.
    merged_style: bool,
    emitted: Option<bool>,
    rendered: Option<bool>,
    /// `rendered` before the premise on user code at mount ([`RenderFacts::built_as_written`]).
    built: Option<bool>,
    /// `built` within the element's own template, wherever that template is placed
    /// ([`RenderFacts::built_where_placed`]).
    placed: Option<bool>,
    /// `placed` where an ancestor's `ref` writes nothing ([`RenderFacts::placed_unless_refs`]).
    placed_refs: Option<bool>,
    /// The namespace the parser creates it in ([`RenderFacts::namespace`]).
    namespace: Option<Namespace>,
}

/// The select an element sits in, in the same server template (the server emitter's own
/// context): an `<option>` with JSX in its value is refused unless it is in a select with no
/// `value`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Select {
    None,
    Unbound,
    Bound,
}

/// Where the walk is.
#[derive(Clone, Copy)]
struct Context {
    emitted: Option<bool>,
    rendered: Option<bool>,
    /// `rendered` within the template being walked, wherever it is placed: a nested root's,
    /// or a component's child or prop ([`RenderFacts::built_where_placed`]).
    placed: Option<bool>,
    /// What this position inserts may render as built ([`inserts_placed`]): its template is
    /// placed so, and no ancestor in it is a `<template>`, a `<noscript>`, a `<select>`, a
    /// document shell's tag, a custom element (which may not slot it), or one with a spread,
    /// a `ref` or an attribute that writes or replaces its content (user code or a write that
    /// may replace what is inserted).
    insertable: bool,
    /// `placed` and `insertable` where an ancestor's `ref` writes nothing.
    placed_refs: Option<bool>,
    insertable_refs: bool,
    template_root: bool,
    adopted: bool,
    /// Inside a `<template>`: its children are inert, and a client's walk to them is not
    /// proven to reach them.
    inert: bool,
    select: Select,
    /// In SVG or MathML content, not at an integration point: the HTML parser breaks out of it
    /// at an HTML element.
    foreign: bool,
    /// The namespace the parser gives the element walked into ([`RenderFacts::namespace`]),
    /// decided by its parent; at a template root, decided by the element itself.
    namespace: Option<Namespace>,
    /// Inside an HTML `form`: the parser makes no element of a nested `form` start tag.
    in_form: bool,
    /// A `select` may be open around the element: an ancestor in its template is a `select` (of
    /// any namespace), or the template is the server's markup, which a caller may write in a
    /// `select` (a component returning an `<option>`). The parsers then disagree on an
    /// `option`'s or `optgroup`'s children (`solid_html::namespace::child_namespace`); a DOM
    /// template is parsed alone, in a `<template>`.
    in_select: bool,
    /// In a DOM mode, below a `<noscript>` the mode emits, through native elements alone: the
    /// DOM transform renders none of a `<noscript>`'s children, and still refuses a removed
    /// form anywhere in its template root's native subtree before it lays anything out
    /// (`solid_emit_dom`'s `removed_attribute`). Such an element is not emitted and has the
    /// backend's verdict all the same.
    refused_unemitted: bool,
}

/// What a root's elements may do to its tree (see [`RenderFacts::in_root_tree`]), with the
/// elements it holds.
#[derive(Default)]
struct Scan<'p> {
    /// Its index among the families.
    family: usize,
    /// User code runs on the tree at mount (a client `ref`, a spread that may hold one, a custom
    /// element's callbacks): on a client, nothing of the module's elements is known.
    mounted: bool,
    /// The parser does not build the tree as written (an HTML element in foreign content):
    /// nothing of the tree's elements is known, nor what they evaluate.
    broken: bool,
    /// The tree may change (a client property write, raw server HTML, markup a server writes
    /// at runtime inside an HTML element): its membership and content are not known.
    tree: bool,
    /// [`Scan::tree`] for a reason other than a client `ref`'s own content attribute
    /// (`innerHTML`, `textContent` on the ref'd element, which `fact::confine` leaves no
    /// content writer): what [`ElementFacts::placed_refs`] reads, since such an attribute
    /// replaces only that element's children, which `children_unless_ref` never places.
    tree_refs: bool,
    /// Raw server HTML or code that runs at parse (an `innerHTML`, any `<script>`, a
    /// `<style>`'s text, a `<plaintext>`, a `textContent` or `innerText` the server writes of a
    /// value not known at compile time, a custom element): in the server modes and on a
    /// hydrating client, nothing the module's elements leave is known.
    raw: bool,
    /// JSX in an attribute value, which the server may write raw inside the quotes: in the
    /// server modes and on a hydrating client, nothing the family's elements leave is known.
    attribute_jsx: bool,
    /// In the markup modes, the walked root's nested roots (`pending`), read into their spans
    /// by start (`nested`) at the first attribute the walk meets: the walk moves those it finds
    /// in an attribute value into `in_attribute`.
    pending: Option<(&'p Plans, &'p [RootKey])>,
    nested: Vec<(Span, RootKey)>,
    in_attribute: Vec<RootKey>,
    /// The walked root's components and inserts where what they insert may not render as
    /// built (`inserts_placed`).
    unplaced: Vec<Span>,
    /// `unplaced` where an ancestor's `ref` writes nothing.
    unplaced_refs: Vec<Span>,
}

/// The spans a root's elements drop, sorted by start, with the largest end so far: whether a
/// span lies in one of them is a binary search (`O(d log d + r log d)` for `d` dropped spans
/// and `r` nested roots).
#[derive(Default)]
struct Dropped {
    spans: Vec<Span>,
    reach: Vec<u32>,
}

impl Dropped {
    fn new(mut spans: Vec<Span>) -> Self {
        spans.sort_unstable_by_key(|span| span.start);
        let mut end = 0;
        let reach = spans
            .iter()
            .map(|span| {
                end = end.max(span.end);
                end
            })
            .collect();
        Dropped { spans, reach }
    }

    fn contains(&self, span: Span) -> bool {
        let at = self
            .spans
            .partition_point(|dropped| dropped.start <= span.start);
        at > 0 && self.reach[at - 1] >= span.end
    }
}

impl RenderFacts {
    /// The facts of `plans` under the output options `options`. Nothing is computed until
    /// asked.
    pub fn new(plans: &Plans, options: ModeOptions) -> Self {
        Self {
            plans: plans.id(),
            options: Some(options),
            effect_wrapper: None,
            modes: Default::default(),
            writers: Default::default(),
            components: OnceCell::new(),
        }
    }

    /// The facts of `plans` when the output options are not known: what depends on them is
    /// unknown. `effect_wrapper`: whether `effectWrapper` is on (the compiler binds reactive
    /// values in an effect), when the caller knows that one option (a lint host's render
    /// configuration): a runtime write then still says whether it is bound in an effect
    /// ([`WritePath::Unknown`]'s `effect`); `None` leaves that unknown too.
    pub fn without_options(plans: &Plans, effect_wrapper: Option<bool>) -> Self {
        Self {
            plans: plans.id(),
            options: None,
            effect_wrapper,
            modes: Default::default(),
            writers: Default::default(),
            components: OnceCell::new(),
        }
    }

    /// What the element at `node` (its `JSXElement`) writes in `mode`; `None` for a node that
    /// is not a planned native element.
    pub fn effective(&self, plans: &Plans, node: NodeId, mode: Mode) -> Option<&Effective> {
        self.mode(plans, mode)
            .elements
            .get(&node)
            .map(|element| &element.effective)
    }

    /// The writers of each sink of the element at `node` (its `JSXElement`) in `mode`, with
    /// the reasons a winner is not known to be what remains ([`Writers`]); `None` for a node
    /// that is not a planned native element. Read from the same planning as
    /// [`RenderFacts::effective`] (its indexes are that fact's attributes, whose fates it keeps
    /// as planned), for every element of the module on the first question of the mode (a
    /// rule that reads only the fates does not pay for it).
    pub fn writers(&self, plans: &Plans, node: NodeId, mode: Mode) -> Option<&Writers> {
        let facts = self.mode(plans, mode);
        self.writers[mode as usize]
            .get_or_init(|| {
                let elements = planned_elements(plans);
                facts
                    .elements
                    .iter()
                    .filter_map(|(node, facts)| {
                        let element = elements.get(node)?;
                        let writers = Writers::build(
                            element,
                            &facts.effective,
                            &facts.planned_fates,
                            facts.merged_style,
                            mode,
                            facts.writer_reasons,
                        );
                        Some((*node, writers))
                    })
                    .collect()
            })
            .get(&node)
    }

    /// The props of the component element at `node` (its `JSXElement`), the same in every
    /// mode ([`ComponentProps`]); `None` for a node that is not a planned component. Computed
    /// for every component of the module on the first question.
    pub fn component_props(&self, plans: &Plans, node: NodeId) -> Option<&ComponentProps> {
        assert_eq!(
            plans.id(),
            self.plans,
            "render facts asked of plans they were not made for"
        );
        self.components
            .get_or_init(|| component_props(plans))
            .get(&node)
    }

    /// Whether the output of `mode` holds the planned native element at `node` (its code is
    /// emitted, whether or not it runs); `None` when not known or not a planned element.
    pub fn emitted(&self, plans: &Plans, node: NodeId, mode: Mode) -> Option<bool> {
        self.mode(plans, mode)
            .elements
            .get(&node)
            .and_then(|element| element.emitted)
    }

    /// Whether the planned native element at `node` is in its root's tree in `mode`:
    /// `Some(true)` when, whenever the root's outermost element is mounted, the element is in
    /// that element's tree as mounted, with nothing in the root's family that may change that
    /// tree (see the module documentation): only on a fresh client (`Mode::Dom`, and a
    /// universal renderer's), never of the server's markup, which is parsed where it is
    /// written;
    /// `Some(false)` when it is never built (not emitted); `None` when not known (in a
    /// component's props or children, in an attribute value, beside content that may replace
    /// it, where the parser may not keep it) or not a planned element. Whether the root itself
    /// is mounted (reachability) is never answered: a root may be discarded, a conditional's
    /// branch, or passed to code that drops it.
    pub fn in_root_tree(&self, plans: &Plans, node: NodeId, mode: Mode) -> Option<bool> {
        self.mode(plans, mode)
            .elements
            .get(&node)
            .and_then(|element| element.rendered)
    }

    /// Whether the planned native element at `node` is in its root's tree in `mode` as the mode
    /// builds it, before any user code runs on the tree: [`RenderFacts::in_root_tree`] without
    /// its premise that no `ref`, spread or custom element anywhere in the module runs code at
    /// mount (such code may move or remove the element afterwards, as any later code may).
    /// Everything else still decides it as there: the parser's own drops and moves (inside a
    /// `<select>`'s `<option>`, a `<template>`'s inert content, a `<noscript>`, a family with an
    /// HTML element in foreign content), an ancestor's content writer that is not its plain JSX
    /// children (`innerHTML`, `textContent`, a spread, which may hold one), the element's own
    /// spread or a replacing attribute, a client property that may replace children, a
    /// document shell; only on a fresh client, never of the server's markup. `Some(true)`
    /// wherever `in_root_tree` is; `None` when not known or not a planned element. Membership,
    /// not reachability, as `in_root_tree`. Read from the same walk: no other question.
    pub fn built_as_written(&self, plans: &Plans, node: NodeId, mode: Mode) -> Option<bool> {
        self.mode(plans, mode)
            .elements
            .get(&node)
            .and_then(|element| element.built)
    }

    /// [`RenderFacts::built_as_written`] within the element's own template, wherever the
    /// template is placed: a nested root's (a conditional's branch, a lowered `<Show>`'s body)
    /// or a component's JSX child or prop, which the component (imported or not) may render
    /// anywhere, or not at all, is read from its own root down, as a top-level root is. The
    /// client clones such a template as written and the component inserts the clone through
    /// the DOM, which never reparses it; whether it is ever placed is not answered (as for any
    /// root). Everything else decides it as there (the parser's drops within the template, an
    /// ancestor's content writer, the family's foreign content or client property writes, a
    /// document shell); only on a fresh client. Not where the template is inserted in this
    /// module below an element that may not render it as built (`inserts_placed`: a
    /// `<template>`, a `<noscript>`, a `<select>`, SVG or MathML content, a custom element, an
    /// ancestor's spread, `ref` or content writer): `None` there, through every nested
    /// template. `Some(true)` wherever `built_as_written` is.
    pub fn built_where_placed(&self, plans: &Plans, node: NodeId, mode: Mode) -> Option<bool> {
        self.mode(plans, mode)
            .elements
            .get(&node)
            .and_then(|element| element.placed)
    }

    /// [`RenderFacts::built_where_placed`] where no ancestor's `ref` writes the tree: a caller
    /// that proves every `ref` on the element's JSX ancestors runs no code that writes an
    /// element (one that only keeps the element) reads this. The spreads of the element and of
    /// its ancestors are the caller's to prove too: one whose source holds no `ref`, no content
    /// (`children`, `innerHTML`, `textContent`, which a void element cannot take: its mount
    /// throws) and no `outerHTML` leaves the element where it is and its children in it. Everything else decides it as there; `Some(true)` wherever
    /// `built_where_placed` is.
    pub fn placed_unless_refs(&self, plans: &Plans, node: NodeId, mode: Mode) -> Option<bool> {
        self.mode(plans, mode)
            .elements
            .get(&node)
            .and_then(|element| element.placed_refs)
    }

    /// The namespace the HTML parser creates the planned native element at `node` in, in
    /// `mode` (`solid_html::namespace`): on a fresh client (`Mode::Dom`, a universal renderer's)
    /// its template's, from the root's wrapper (`solid_html::xml_wrapper`, its static `xmlns`)
    /// down through each parent as the tree builder decides it (foreign content, breakout
    /// start tags, integration points); in the server's markup (SSR, hydratable SSR, and what a
    /// hydrating client adopts), which is parsed where a caller writes it, the same from a root
    /// whose own tag decides it whatever it is written in (a breakout tag: HTML), and nothing
    /// below a root that does not. `None` when not decided that way (`font` in foreign
    /// content, children of `annotation-xml`), where the parser makes no element of the start
    /// tag (inside an HTML `textarea`, `script`, `style`, `title`, `select`, `noscript`,
    /// `iframe`, ...; an `option` or `optgroup` where a `select` may be open around it, as in
    /// the server's markup, where a caller may write it in one, and an `option` or `optgroup`
    /// start tag directly in an `option`; a `form` in an HTML `form` of the same template; each
    /// tag name in any case, which the tokenizer lowercases), and for a node that is not a
    /// planned element. The premise is the root's markup parsed as written,
    /// as for every other answer of these facts: whether the tree is built so (an HTML element
    /// in foreign content breaks out of it) is [`Reasons::MARKUP_FOREIGN`] and the family's facts.
    pub fn namespace(&self, plans: &Plans, node: NodeId, mode: Mode) -> Option<Namespace> {
        self.mode(plans, mode)
            .elements
            .get(&node)
            .and_then(|element| element.namespace)
    }

    /// The backend's verdicts on the element at `node` in `mode`, in source order: only on an
    /// element the mode emits, or one the DOM refuses without emitting it (a native element
    /// below a `<noscript>` the mode emits, through native elements alone: its removed
    /// forms).
    pub fn verdicts(&self, plans: &Plans, node: NodeId, mode: Mode) -> &[Verdict] {
        self.mode(plans, mode)
            .verdicts
            .get(&node)
            .map_or(&[], |verdicts| verdicts.list.as_slice())
    }

    /// The compile's message for `verdict`, a removed attribute on the element at `node` in
    /// `mode` (one of [`RenderFacts::verdicts`]' for that node and mode), without the
    /// `(line:column)` the emitter appends (a diagnostic's span gives it); `None` for another
    /// verdict, or a node with none. Formatted on request: nothing is kept per verdict. A tag
    /// longer than [`MAX_MESSAGE_TAG`] bytes is cut there (`<a-very-long-…>`): a caller that
    /// reports every removed form of an element writes n messages, each naming the tag, and
    /// would otherwise write n × t bytes.
    pub fn removed_message(
        &self,
        plans: &Plans,
        node: NodeId,
        mode: Mode,
        verdict: &Verdict,
    ) -> Option<String> {
        let Verdict::RemovedAttribute(removed) = verdict else {
            return None;
        };
        let verdicts = self.mode(plans, mode).verdicts.get(&node)?;
        let tag = &*verdicts.tag;
        if tag.len() <= MAX_MESSAGE_TAG {
            return Some(removed.message(tag));
        }
        let mut end = MAX_MESSAGE_TAG;
        while !tag.is_char_boundary(end) {
            end -= 1;
        }
        Some(removed.message(&format!("{}…", &tag[..end])))
    }

    /// Every planned native element's fact in `mode`, in no order.
    pub fn all(&self, plans: &Plans, mode: Mode) -> impl Iterator<Item = (NodeId, &Effective)> {
        self.mode(plans, mode)
            .elements
            .iter()
            .map(|(node, element)| (*node, &element.effective))
    }

    fn mode(&self, plans: &Plans, mode: Mode) -> &ModeFacts {
        assert_eq!(
            plans.id(),
            self.plans,
            "render facts asked of plans they were not made for"
        );
        self.modes[mode as usize].get_or_init(|| self.compute(plans, mode))
    }

    fn compute(&self, plans: &Plans, mode: Mode) -> ModeFacts {
        let mut facts = ModeFacts::default();
        // Per root: the spans its elements drop (values never emitted, children never built).
        // A root nested in one of them is not emitted.
        let mut dropped: FxHashMap<RootKey, Dropped> = FxHashMap::default();
        let mut emitted_roots: FxHashMap<RootKey, Option<bool>> = FxHashMap::default();
        // Per root: the spans of the components and inserts its walk found where what they
        // insert may not render as built (`inserts_placed`). A root nested in one of them is
        // not placed.
        let mut unplaced: FxHashMap<RootKey, Dropped> = FxHashMap::default();
        let mut unplaced_refs: FxHashMap<RootKey, Dropped> = FxHashMap::default();
        // Per root: its outermost ancestor root, whose tree it may be mounted in; per such
        // family, what its elements may do to the tree.
        let mut families: FxHashMap<RootKey, usize> = FxHashMap::default();
        let mut scans: Vec<Scan<'_>> = Vec::new();
        // The server's markup decides the tree: the server modes, and a hydrating client, which
        // adopts it.
        let markup = matches!(mode, Mode::Ssr | Mode::SsrHydratable | Mode::DomHydratable);
        // The nested roots in an attribute value of their parent's elements (in the markup
        // modes).
        let mut in_attribute: rustc_hash::FxHashSet<RootKey> = Default::default();
        for &key in &plans.order {
            solid_kernel::work::tick();
            let root = plans.root(key);
            // A lowered `<Show>`'s branch mounts only when its condition says so.
            let branch = matches!(
                key,
                RootKey::ShowBody { .. } | RootKey::ShowCallbackBody { .. }
            );
            let (emitted, rendered) = match root.parent {
                None => (Some(true), (!branch).then_some(true)),
                Some(parent) => {
                    let emitted = match emitted_roots.get(&parent).copied().flatten() {
                        Some(false) => Some(false),
                        parent_emitted => {
                            if dropped.get(&parent).is_some_and(|d| d.contains(root.span)) {
                                Some(false)
                            } else {
                                parent_emitted
                            }
                        }
                    };
                    (emitted, emitted.filter(|emitted| !emitted))
                }
            };
            emitted_roots.insert(key, emitted);
            let family = match root
                .parent
                .and_then(|parent| families.get(&parent).copied())
            {
                Some(family) => family,
                None => {
                    scans.push(Scan {
                        family: scans.len(),
                        ..Scan::default()
                    });
                    scans.len() - 1
                }
            };
            families.insert(key, family);
            let mut spans = Vec::new();
            // A nested root inserted where its parent's walk found the position unplaced is
            // not placed either.
            let clean = root.parent.is_none_or(|parent| {
                !unplaced
                    .get(&parent)
                    .is_some_and(|unplaced: &Dropped| unplaced.contains(root.span))
            });
            let clean_refs = root.parent.is_none_or(|parent| {
                !unplaced_refs
                    .get(&parent)
                    .is_some_and(|unplaced: &Dropped| unplaced.contains(root.span))
            });
            let context = Context {
                emitted,
                rendered,
                placed: own_template(emitted, clean),
                insertable: clean,
                placed_refs: own_template(emitted, clean_refs),
                insertable_refs: clean_refs,
                template_root: true,
                adopted: false,
                inert: false,
                select: Select::None,
                foreign: false,
                namespace: None,
                in_form: false,
                in_select: markup,
                refused_unemitted: false,
            };
            let scan = &mut scans[family];
            // A root the mode emits in an attribute value of its parent's elements.
            if emitted != Some(false) && in_attribute.contains(&key) {
                scan.attribute_jsx = true;
            }
            if markup && !root.nested.is_empty() {
                scan.pending = Some((plans, &root.nested));
            }
            self.walk(&root.node, mode, context, &mut facts, &mut spans, scan);
            dropped.insert(key, Dropped::new(spans));
            unplaced.insert(key, Dropped::new(std::mem::take(&mut scan.unplaced)));
            unplaced_refs.insert(key, Dropped::new(std::mem::take(&mut scan.unplaced_refs)));
            scan.pending = None;
            scan.nested.clear();
            in_attribute.extend(scan.in_attribute.drain(..));
        }
        // User code at mount anywhere in the module reaches any of its trees on a client: a
        // same-module component or top-level root may be mounted into another family's tree
        // (and a hydrating client's refs see the adopted element's ancestors).
        let module_mounted = !mode.server() && scans.iter().any(|scan| scan.mounted);
        for scan in &mut scans {
            solid_kernel::work::tick();
            scan.mounted |= module_mounted;
        }
        // The server's markup is parsed where it is written (no tree is answered there: the
        // walk forgot it); what attributes leave is unknown when raw server HTML in the module
        // or JSX in an attribute value of the family (written raw inside the quotes) may break
        // the markup.
        let raw = markup && scans.iter().any(|scan| scan.raw);
        let attribute_jsx = markup && scans.iter().any(|scan| scan.attribute_jsx);
        if raw
            || attribute_jsx
            || scans
                .iter()
                .any(|scan| scan.mounted || scan.broken || scan.tree)
        {
            for element in facts.elements.values_mut() {
                solid_kernel::work::tick();
                let scan = &scans[element.family];
                if scan.broken || scan.tree {
                    element.built = element.built.filter(|built| !built);
                    element.placed = element.placed.filter(|placed| !placed);
                }
                if scan.broken || scan.tree_refs {
                    element.placed_refs = element.placed_refs.filter(|placed| !placed);
                }
                if scan.mounted || scan.broken || scan.tree {
                    element.rendered = element.rendered.filter(|rendered| !rendered);
                    if scan.mounted || scan.broken {
                        fact::forget_mounted(&mut element.effective, !scan.broken);
                    } else {
                        fact::forget_tree(&mut element.effective);
                    }
                }
                if raw || (markup && scan.attribute_jsx) {
                    fact::forget_mounted(&mut element.effective, true);
                }
                // The parse may not build the element as written: what its own attributes
                // leave is not known either (code at mount is outside the writers). Each cause
                // is a reason of its own.
                if scan.broken {
                    element.writer_reasons |= Reasons::MARKUP_FOREIGN;
                }
                if raw {
                    element.writer_reasons |= Reasons::MARKUP_RAW;
                }
                if markup && scan.attribute_jsx {
                    element.writer_reasons |= Reasons::MARKUP_ATTRIBUTE;
                }
            }
        }
        facts
    }

    fn walk(
        &self,
        node: &PlanNode,
        mode: Mode,
        context: Context,
        facts: &mut ModeFacts,
        dropped: &mut Vec<Span>,
        scan: &mut Scan<'_>,
    ) {
        match node {
            PlanNode::Element(element) => {
                let tag = element.tag.as_str();
                let markup = matches!(mode, Mode::Ssr | Mode::SsrHydratable | Mode::DomHydratable);
                let placement = Placement {
                    template_root: context.template_root,
                    outside_select: !context.in_select,
                    adopted: context.adopted
                        || (mode == Mode::DomHydratable
                            && context.template_root
                            && (element.flags.server_only
                                || matches!(tag, "html" | "head" | "body"))),
                };
                let (mut effective, planned_fates, mut writer_reasons, merged_style) =
                    Effective::with_planned_fates(
                        element,
                        mode,
                        self.options.as_ref().unwrap_or(&ModeOptions {
                            effect_wrapper: self.effect_wrapper.unwrap_or(true),
                            ..ModeOptions::default()
                        }),
                        placement,
                    );
                // Universal facts of an element planned for another renderer are unknown.
                let incompatible = mode == Mode::Universal && !element.universal;
                let foreign = context.foreign
                    || tag.eq_ignore_ascii_case("svg")
                    || tag.eq_ignore_ascii_case("math")
                    || (context.template_root && solid_html::xml_wrapper(tag, None).is_some());
                // A DOM template is parsed in its wrapper; the server's markup (and what a
                // hydrating client adopts) where a caller writes it, which the module does not
                // see: only a breakout tag is decided there.
                let namespace = if context.template_root {
                    if markup {
                        child_namespace(None, "", tag, context.in_select)
                    } else {
                        Some(root_namespace(tag, element.xmlns.as_deref()))
                    }
                } else {
                    context.namespace
                };
                let namespace = namespace.filter(|namespace| {
                    !(context.in_form
                        && *namespace == Namespace::Html
                        && tag.eq_ignore_ascii_case("form"))
                });
                if context.emitted != Some(false) && !incompatible {
                    self.scan_element(element, &effective, mode, context, scan);
                }
                if incompatible {
                    writer_reasons |= Reasons::UNPLANNED;
                    fact::forget_all(&mut effective);
                } else if self.options.is_none() {
                    fact::forget_options(&mut effective, self.effect_wrapper.is_some());
                }
                if context.emitted == Some(false) && !incompatible {
                    fact::forget_unemitted(&mut effective);
                } else if context.inert {
                    fact::forget_inert(&mut effective);
                }
                // Where an element renders is not claimed for a document shell's tags (the
                // template parser drops them, the server writes them, a container's parser
                // drops them again), a spread element (its source may hold content a void
                // element cannot take: the mount throws), a `<template>` or `<noscript>` (the
                // client walks into a template's inert content and fails), a void element
                // given content, or an element an attribute may replace (`outerHTML`,
                // `outerText`, in any spelling).
                let unclaimed_unless_spread =
                    fact::one_of(tag, &["html", "head", "body", "template", "noscript"])
                        || effective
                            .attributes
                            .iter()
                            .any(|attribute| fact::replaces_element(&attribute.name))
                        || (solid_html::is_void_element(tag)
                            && effective
                                .attributes
                                .iter()
                                .any(|attribute| fact::content_name(&attribute.name)));
                let unclaimed = unclaimed_unless_spread || element.spread.is_some();
                let (emitted, rendered, placed, placed_refs) = if incompatible {
                    (None, None, None, None)
                } else if unclaimed {
                    (
                        context.emitted,
                        context.rendered.filter(|rendered| !rendered),
                        context.placed.filter(|placed| !placed),
                        // `placed_refs` leaves the element's own spread to its asker
                        // (`RenderFacts::placed_unless_refs`).
                        if unclaimed_unless_spread {
                            context.placed_refs.filter(|placed| !placed)
                        } else {
                            context.placed_refs
                        },
                    )
                } else {
                    (
                        context.emitted,
                        context.rendered,
                        context.placed,
                        context.placed_refs,
                    )
                };
                // What a hydrating client adopts is the server's: whether the client output
                // holds its code (a static server-only root holds none) is not claimed.
                let (public, public_placed, public_placed_refs) =
                    if placement.adopted && mode == Mode::DomHydratable {
                        ((None, None), None, None)
                    } else {
                        ((emitted, rendered), placed, placed_refs)
                    };
                let (public_placed, public_placed_refs) = if markup {
                    (
                        public_placed.filter(|placed| !placed),
                        public_placed_refs.filter(|placed| !placed),
                    )
                } else {
                    (public_placed, public_placed_refs)
                };
                // The server's markup is parsed where it is written: a root's markup into
                // whatever element a caller inserts it in (a block closes a `p` around it, an
                // `li` an `li`), after whatever another root wrote (an unclosed formatting
                // element is reconstructed inside it, a `<script>` runs at parse). No tree is
                // answered there.
                let public = if markup {
                    (public.0, public.1.filter(|rendered| !rendered))
                } else {
                    public
                };
                let (public_emitted, public_rendered) = public;
                if !incompatible {
                    for attribute in &effective.attributes {
                        solid_kernel::work::tick();
                        if !attribute.emitted {
                            dropped.push(attribute.span);
                        }
                    }
                    if let Some((plans, nested)) = scan.pending
                        && !effective.attributes.is_empty()
                    {
                        if scan.nested.is_empty() {
                            scan.nested.extend(
                                nested
                                    .iter()
                                    .map(|nested| (plans.root(*nested).span, *nested)),
                            );
                            scan.nested.sort_unstable_by_key(|(span, _)| span.start);
                        }
                        for attribute in &effective.attributes {
                            solid_kernel::work::tick();
                            let span = attribute.span;
                            let from = scan
                                .nested
                                .partition_point(|(nested, _)| nested.start < span.start);
                            for &(nested, key) in &scan.nested[from..] {
                                solid_kernel::work::tick();
                                if nested.start >= span.end {
                                    break;
                                }
                                if nested.end <= span.end {
                                    scan.in_attribute.push(key);
                                }
                            }
                        }
                    }
                }
                if emitted == Some(true) || (context.refused_unemitted && !incompatible) {
                    let list = verdicts(element, mode, context.select);
                    if !list.is_empty() {
                        // The scaling gate's `verdict-tag-copy` mutant
                        // (`solid_kernel::work::mutant`): the tag copied again for every
                        // verdict, as each verdict once held its own (sol-pr32 4).
                        #[cfg(solid_scaling)]
                        if solid_kernel::work::mutant("verdict-tag-copy") {
                            for _ in &list {
                                std::hint::black_box(copied_tag(&element.tag));
                            }
                        }
                        facts.verdicts.insert(
                            element.node,
                            ElementVerdicts {
                                tag: copied_tag(&element.tag),
                                list,
                            },
                        );
                    }
                }
                let retained = matches!(
                    effective.content.writer,
                    ContentWriter::Children
                        | ContentWriter::Attribute {
                            key: ContentKey::Children,
                            ..
                        }
                ) || (mode == Mode::Dom
                    && inserts_keep_siblings(element, &effective));
                // Where the element's own `ref` writes nothing: on a fresh client, a `ref` alone
                // makes its content unknown (`confine`), its JSX children otherwise.
                let retained_refs =
                    retained || (mode == Mode::Dom && children_unless_ref(element, &effective));
                let select = if element.spread.is_some() {
                    // The server lowers a spread element's children as templates of their own.
                    Select::None
                } else if tag == "select" {
                    match element.selection.as_deref() {
                        Some(crate::Selection::Select { value, .. })
                            if !matches!(value, crate::SelectionValue::Empty) =>
                        {
                            Select::Bound
                        }
                        _ => Select::Unbound,
                    }
                } else {
                    context.select
                };
                // What this element's children insert renders as built (`Context::insertable`),
                // and the same where its `ref` writes nothing.
                // An element's own spread is left to the asker of `placed_unless_refs` too.
                let insertable_refs = !unclaimed_unless_spread
                    && !matches!(
                        tag,
                        "select" | "template" | "noscript" | "html" | "head" | "body"
                    )
                    && !element.flags.custom_element
                    && !element.attrs.iter().any(|slot| match slot {
                        crate::AttrSlot::Write { name, .. }
                        | crate::AttrSlot::Inline { name, .. } => name.eq_ignore_ascii_case("is"),
                        _ => false,
                    })
                    && !effective
                        .attributes
                        .iter()
                        .any(|attribute| fact::content_name(&attribute.name));
                let insertable = context.insertable
                    && insertable_refs
                    && element.spread.is_none()
                    && !element
                        .attrs
                        .iter()
                        .any(|slot| matches!(slot, crate::AttrSlot::Ref(_)));
                let insertable_refs = context.insertable_refs && insertable_refs;
                let mut emits = effective.content.children.iter().peekable();
                for (index, child) in element.children.iter().enumerate() {
                    solid_kernel::work::tick();
                    let child_emitted = if incompatible {
                        None
                    } else if emits.next_if_eq(&&index).is_some() {
                        emitted
                    } else {
                        dropped.push(span_of(child));
                        Some(false)
                    };
                    // Only plain element children of a rendered element whose JSX children are
                    // its content render for sure: not inside a template's inert content, a
                    // `<noscript>` (text to a browser with scripting) or what is adopted.
                    let boundary =
                        fact::one_of(tag, &["template", "noscript", "html", "head", "body"])
                            || placement.adopted;
                    // Nor what the HTML parser does not keep as an element child.
                    let kept = match child {
                        PlanNode::Element(child) => {
                            fact::parser_keeps(tag, &child.tag, context.in_select)
                        }
                        _ => true,
                    };
                    let child_rendered = match child_emitted {
                        Some(false) => Some(false),
                        _ if rendered == Some(true) && retained && !boundary && kept => Some(true),
                        _ => None,
                    };
                    let child_placed = match child_emitted {
                        Some(false) => Some(false),
                        _ if placed == Some(true) && retained && !boundary && kept => Some(true),
                        _ => None,
                    };
                    let child_placed_refs = match child_emitted {
                        Some(false) => Some(false),
                        _ if placed_refs == Some(true) && retained_refs && !boundary && kept => {
                            Some(true)
                        }
                        _ => None,
                    };
                    let child_foreign = foreign && !fact::integration_point(tag);
                    let child_namespace = match child {
                        PlanNode::Element(child) => {
                            child_namespace(namespace, tag, &child.tag, context.in_select)
                        }
                        _ => None,
                    };
                    // A server writes an insert's or a component's markup into the parent's
                    // markup, which the HTML parser may rearrange (a block closes a `p`, an
                    // `li` an `li`, an `a` an `a`, a `tr` a `td`; in foreign content, an HTML
                    // element breaks out), and a hydrating client adopts what it parsed.
                    if child_emitted != Some(false)
                        && mode != Mode::Dom
                        && mode != Mode::Universal
                        && !matches!(child, PlanNode::Element(_) | PlanNode::Text { .. })
                    {
                        scan.tree = true;
                        scan.tree_refs = true;
                    }
                    let context = Context {
                        emitted: child_emitted,
                        rendered: child_rendered,
                        placed: child_placed,
                        insertable: insertable && !child_foreign,
                        placed_refs: child_placed_refs,
                        insertable_refs: insertable_refs && !child_foreign,
                        template_root: false,
                        adopted: placement.adopted,
                        inert: context.inert || tag.eq_ignore_ascii_case("template"),
                        select,
                        foreign: child_foreign,
                        namespace: child_namespace,
                        in_form: context.in_form
                            || (tag.eq_ignore_ascii_case("form")
                                && namespace == Some(Namespace::Html)),
                        in_select: context.in_select || tag.eq_ignore_ascii_case("select"),
                        refused_unemitted: matches!(mode, Mode::Dom | Mode::DomHydratable)
                            && !incompatible
                            && matches!(child, PlanNode::Element(_))
                            && (context.refused_unemitted
                                || (tag == "noscript" && emitted == Some(true))),
                    };
                    self.walk(child, mode, context, facts, dropped, scan);
                }
                if markup {
                    fact::forget_server_tree(&mut effective);
                }
                facts.elements.insert(
                    element.node,
                    ElementFacts {
                        family: scan.family,
                        effective,
                        planned_fates,
                        writer_reasons,
                        merged_style,
                        emitted: public_emitted,
                        rendered: public_rendered,
                        built: public_rendered,
                        placed: public_placed,
                        placed_refs: public_placed_refs,
                        namespace,
                    },
                );
            }
            PlanNode::Component(component) => {
                if context.emitted != Some(false) {
                    scan_component(component, mode, scan);
                }
                let clean = inserts_placed(&context);
                if !clean {
                    scan.unplaced.push(component.span);
                }
                let clean_refs = inserts_placed_refs(&context);
                if !clean_refs {
                    scan.unplaced_refs.push(component.span);
                }
                // A component decides what it does with its children.
                let context = Context {
                    rendered: context.emitted.filter(|emitted| !emitted),
                    // Each JSX child or prop of a component is a template of its own, placed
                    // where the component is.
                    placed: own_template(context.emitted, clean),
                    placed_refs: own_template(context.emitted, clean_refs),
                    template_root: true,
                    adopted: false,
                    select: Select::None,
                    refused_unemitted: false,
                    ..context
                };
                for child in &component.children {
                    solid_kernel::work::tick();
                    if let crate::ComponentChild::Node(node) = child {
                        self.walk(node, mode, context, facts, dropped, scan);
                    }
                }
            }
            PlanNode::Fragment(fragment) => {
                let context = Context {
                    template_root: true,
                    adopted: false,
                    select: Select::None,
                    refused_unemitted: false,
                    ..context
                };
                for child in &fragment.children {
                    solid_kernel::work::tick();
                    if let crate::FragmentChild::Node(node) = child {
                        self.walk(node, mode, context, facts, dropped, scan);
                    }
                }
            }
            PlanNode::Insert(insert) => {
                if !inserts_placed(&context) {
                    scan.unplaced.push(insert.span);
                }
                if !inserts_placed_refs(&context) {
                    scan.unplaced_refs.push(insert.span);
                }
            }
            PlanNode::Text { .. } | PlanNode::Foreign(_) => {}
        }
    }

    /// Records what an element the mode may emit may do to its root's tree.
    fn scan_element(
        &self,
        element: &Element,
        effective: &Effective,
        mode: Mode,
        context: Context,
        scan: &mut Scan<'_>,
    ) {
        let tag = element.tag.as_str();
        let client = !mode.server();
        // A custom element (a dashed tag, an `is` in any spelling).
        let custom = element.flags.custom_element
            || element.attrs.iter().any(|slot| {
                matches!(slot, crate::AttrSlot::Write { name, .. } | crate::AttrSlot::Inline { name, .. }
                    if name.eq_ignore_ascii_case("is"))
            });
        // User code at mount: a ref, a spread (whose source may hold one), a custom element.
        if client
            && (element.spread.is_some()
                || custom
                || element
                    .attrs
                    .iter()
                    .any(|slot| matches!(slot, crate::AttrSlot::Ref(_))))
        {
            scan.mounted = true;
        }
        // A client property other than the element's own content writer's: a setter may
        // replace or remove children (`text`, `tHead`, `caption`, `length`…). Not a form
        // control's state, whose setter touches no node (`tree_inert_property`).
        if matches!(mode, Mode::Dom | Mode::DomHydratable) {
            let writer = match effective.content.writer {
                ContentWriter::Attribute { index, .. } => Some(index),
                _ => None,
            };
            // Only the element's own `ref` left it no content writer: its content attributes
            // replace its children alone.
            let ref_confined = matches!(effective.content.writer, ContentWriter::Unknown)
                && element.spread.is_none()
                && !effective.spread
                && !custom
                && element
                    .attrs
                    .iter()
                    .any(|slot| matches!(slot, crate::AttrSlot::Ref(_)));
            for (index, attribute) in effective.attributes.iter().enumerate() {
                let changing = Some(index) != writer
                    && !tree_inert_property(tag, &attribute.name)
                    && (attribute.name.starts_with("prop:")
                        || attribute.writes.iter().any(|write| {
                            matches!(
                                write.path,
                                WritePath::Unknown { .. }
                                    | WritePath::Dom {
                                        shape: dom::WriteShape::Member { .. }
                                            | dom::WriteShape::Stateful { .. }
                                            | dom::WriteShape::SetProperty(_),
                                        ..
                                    }
                            )
                        }));
                if changing {
                    scan.tree = true;
                    if !(ref_confined && fact::name_sink(&attribute.name, tag) == fact::CONTENT) {
                        scan.tree_refs = true;
                    }
                }
            }
        }
        // Raw server HTML (`innerHTML`, a `<script>`'s or `<style>`'s text) may close its
        // element and its ancestors: what the server's markup parses to (and a hydrating
        // client adopts) is not the tree as written.
        if mode != Mode::Dom
            && mode != Mode::Universal
            && ((matches!(tag, "script" | "style")
                && (!element.children.is_empty()
                    || effective
                        .attributes
                        .iter()
                        .any(|attribute| fact::content_name(&attribute.name))))
                || effective
                    .attributes
                    .iter()
                    .any(|attribute| fact::inner_html(&attribute.name)))
        {
            scan.tree = true;
            scan.tree_refs = true;
        }
        // Raw server HTML anywhere in the module: an `innerHTML`, a `<script>`'s or `<style>`'s
        // text (written raw; the server escapes other raw-text elements' text), a `<plaintext>`
        // (which takes the rest of the markup), a `textContent` or `innerText` of a value not
        // known at compile time (the server writes a template's markup unescaped), a spread
        // (whose keys may hold an `innerHTML`, an `is` or a `<style>`'s `children`).
        if mode != Mode::Dom
            && mode != Mode::Universal
            && (element.spread.is_some()
                || tag.eq_ignore_ascii_case("plaintext")
                // A parser-inserted `<script>` runs at parse, with or without text (a `src`, a
                // module script before the hydration entry).
                || tag.eq_ignore_ascii_case("script")
                // A custom element's definition's callbacks run when the browser parses it, as
                // on a client, and reach any element (the names the HTML standard reserves are
                // SVG's and MathML's own elements).
                || (custom
                    && !matches!(
                        tag,
                        "annotation-xml"
                            | "color-profile"
                            | "font-face"
                            | "font-face-src"
                            | "font-face-uri"
                            | "font-face-format"
                            | "font-face-name"
                            | "missing-glyph"
                    ))
                || (tag.eq_ignore_ascii_case("style")
                    && (!element.children.is_empty()
                        || effective
                            .attributes
                            .iter()
                            .any(|attribute| fact::content_name(&attribute.name))))
                || effective.attributes.iter().any(|attribute| {
                    fact::inner_html(&attribute.name)
                        || (fact::text_name(&attribute.name)
                            && !attribute.name.starts_with("prop:")
                            && attribute
                                .writes
                                .iter()
                                .any(|write| matches!(write.value, WriteValue::Dynamic { .. })))
                }))
        {
            scan.raw = true;
        }
        // A `children` attribute the server writes as markup (any value but text known at
        // compile time): the parser may rearrange it, as an insert's.
        if mode != Mode::Dom
            && mode != Mode::Universal
            && effective.attributes.iter().any(|attribute| {
                fact::children_name(&attribute.name)
                    && attribute.writes.iter().any(|write| {
                        !matches!(
                            write.value,
                            WriteValue::Text(_)
                                | WriteValue::Folded(_)
                                | WriteValue::Nullish
                                | WriteValue::Bare
                        )
                    })
            })
        {
            scan.tree = true;
            scan.tree_refs = true;
        }
        // In foreign content, the tree builder makes a foreign element of every start tag but
        // a breakout tag, which leaves the content for HTML (a `font` with `color`, `face` or
        // `size` too, in any case: the tokenizer lowers `fONT` and its attribute names; see
        // [`font_may_break_out`]), and builds it as written where
        // its end tag is: not a void element's, which the compilers write without one
        // (`<svg><input><a>` makes the `a` the `input`'s child). Any other tag is SVG's or
        // MathML's own element, known or not (`<svg><plaintext></plaintext>` is no raw text
        // there: the tokenizer's state changes only at an HTML element), and the compilers
        // write its text escaped.
        //
        // A breakout pops the foreign elements: what follows it in the markup is parsed as
        // HTML where the facts answer SVG's or MathML's (`<svg><b></b><textarea><a>`: an HTML
        // `textarea`, whose `<a>` is text). The server's markup is no different: the family is
        // not built as written there either. A void element only reparents what follows it in
        // the server's markup, in the same namespace (its tree is not known).
        if mode != Mode::Universal && context.foreign {
            if (tag.eq_ignore_ascii_case("font") && font_may_break_out(element))
                || solid_html::namespace::breaks_out(tag)
            {
                scan.broken = true;
            } else if solid_html::is_void_element(tag) {
                if client {
                    scan.broken = true;
                } else {
                    scan.tree = true;
                    scan.tree_refs = true;
                }
            }
        }
    }
}

/// Whether a `font` start tag in foreign content may leave it for HTML: the tree builder breaks
/// out at a `font` with a `color`, `face` or `size` attribute, in any case (the tokenizer lowers
/// attribute names), and builds any other `font` as SVG's or MathML's own element. The client's
/// template leaves out what is written at runtime and the server's markup writes it (`color={c}`
/// is `<font>` in one and `<font color="…">` in the other; a spread's keys are not known at
/// all), so only a `font` with no spread and no attribute of such a name in any form (an
/// inline, a runtime write, an event, a removed `namespace:name`, any namespace prefix) is known
/// to stay foreign in both; every other may break out in either.
fn font_may_break_out(element: &Element) -> bool {
    let breaks = |name: &str| {
        let local = name.rsplit(':').next().unwrap_or(name);
        ["color", "face", "size"]
            .iter()
            .any(|attribute| local.eq_ignore_ascii_case(attribute))
    };
    element.spread.is_some()
        || element.attrs.iter().any(|slot| match slot {
            crate::AttrSlot::Inline { name, .. }
            | crate::AttrSlot::Write { name, .. }
            | crate::AttrSlot::Event { name, .. } => breaks(name),
            crate::AttrSlot::Children(_) | crate::AttrSlot::Ref(_) => false,
        })
        || element.removed.iter().any(|removed| breaks(&removed.key))
}

/// Every planned native element, by node: one walk over the roots, with a stack of its own.
fn planned_elements(plans: &Plans) -> FxHashMap<NodeId, &Element> {
    let mut found = FxHashMap::default();
    let mut stack: Vec<&PlanNode> = plans
        .order
        .iter()
        .map(|key| &plans.root(*key).node)
        .collect();
    while let Some(node) = stack.pop() {
        solid_kernel::work::tick();
        match node {
            PlanNode::Element(element) => {
                found.insert(element.node, element);
                stack.extend(element.children.iter());
            }
            PlanNode::Component(component) => {
                stack.extend(component.children.iter().filter_map(|child| match child {
                    crate::ComponentChild::Node(node) => Some(node),
                    _ => None,
                }));
            }
            PlanNode::Fragment(fragment) => {
                stack.extend(fragment.children.iter().filter_map(|child| match child {
                    crate::FragmentChild::Node(node) => Some(node),
                    _ => None,
                }));
            }
            PlanNode::Text { .. } | PlanNode::Insert(_) | PlanNode::Foreign(_) => {}
        }
    }
    found
}

/// Every planned component's props: one walk over the roots, with a stack of its own (no
/// recursion), each node once.
fn component_props(plans: &Plans) -> FxHashMap<NodeId, ComponentProps> {
    let mut found = FxHashMap::default();
    let mut stack: Vec<&PlanNode> = plans
        .order
        .iter()
        .map(|key| &plans.root(*key).node)
        .collect();
    while let Some(node) = stack.pop() {
        solid_kernel::work::tick();
        match node {
            PlanNode::Element(element) => stack.extend(element.children.iter()),
            PlanNode::Component(component) => {
                found
                    .entry(component.node)
                    .or_insert_with(|| ComponentProps::build(component));
                stack.extend(component.children.iter().filter_map(|child| match child {
                    crate::ComponentChild::Node(node) => Some(node),
                    _ => None,
                }));
            }
            PlanNode::Fragment(fragment) => {
                stack.extend(fragment.children.iter().filter_map(|child| match child {
                    crate::FragmentChild::Node(node) => Some(node),
                    _ => None,
                }));
            }
            PlanNode::Text { .. } | PlanNode::Insert(_) | PlanNode::Foreign(_) => {}
        }
    }
    found
}

/// [`Context::placed`] at the start of a template of its own, inserted where `clean` says the
/// insertion point leaves what it inserts rendered as built: built as written there unless the
/// mode does not emit it; unknown where the insertion point may not render it.
fn own_template(emitted: Option<bool>, clean: bool) -> Option<bool> {
    if emitted == Some(false) {
        Some(false)
    } else {
        clean.then_some(true)
    }
}

/// Whether what `context`'s position inserts (a component's output, an insert's nodes, a
/// nested root) renders as its own template builds it: [`Context::insertable`], not in a
/// `<template>`'s inert content, not in SVG or MathML content (an HTML element inserted there
/// gets no box), and not in a `<select>` (whose classic rendering shows only its options, and
/// whose server markup the parser drops other tags from).
fn inserts_placed(context: &Context) -> bool {
    context.insertable && !context.inert && !context.foreign && context.select == Select::None
}

/// [`inserts_placed`] where an ancestor's `ref` writes nothing.
fn inserts_placed_refs(context: &Context) -> bool {
    context.insertable_refs && !context.inert && !context.foreign && context.select == Select::None
}

/// Whether a fresh client keeps `element`'s JSX element children beside what its inserts and
/// components insert, its content being its JSX children alone (no attribute writes content,
/// no spread may): the compilers insert a value beside other children at a marker (Solid's
/// `insert(parent, value, marker)`, the next child or `null` at the end), and the runtime
/// adds and removes only the nodes it inserted there (`cleanChildren` with a marker removes
/// the nodes it owns); only a lone insert, with no sibling to keep, clears the element's
/// content. Not a void element, nor a `<selectedcontent>`, whose content the platform
/// replaces, nor one with a `ref` or a custom element, whose code may. What an inserted value
/// is (a node of the family's tree, which code at mount may reach through a `ref` or a spread)
/// is the family's premise ([`Scan::mounted`]).
fn inserts_keep_siblings(element: &Element, effective: &Effective) -> bool {
    effective.content.writer == ContentWriter::Unknown
        && element.spread.is_none()
        && !effective.spread
        // A `ref` or a custom element's callbacks may write the content (`fact::confine`).
        && !element.flags.custom_element
        && !element
            .attrs
            .iter()
            .any(|slot| matches!(slot, crate::AttrSlot::Ref(_)))
        && !solid_html::is_void_element(&element.tag)
        && !element.tag.eq_ignore_ascii_case("selectedcontent")
        && !effective
            .attributes
            .iter()
            .any(|attribute| fact::name_sink(&attribute.name, &element.tag) == fact::CONTENT)
        && element.children.iter().any(|child| {
            matches!(
                child,
                PlanNode::Insert(_) | PlanNode::Component(_) | PlanNode::Fragment(_)
            )
        })
}

/// Whether a fresh client's content of `element`, whose `ref` or spread makes it unknown to the
/// facts (`fact::confine`), is its JSX children where the `ref` writes nothing and the spread
/// holds no content (both the asker's to prove: `RenderFacts::placed_unless_refs`): they are
/// the only other writers (no custom element, no attribute that writes content), the element
/// takes children (not void, not a `<selectedcontent>`), and its children are elements, text
/// and inserts ([`inserts_keep_siblings`]).
fn children_unless_ref(element: &Element, effective: &Effective) -> bool {
    effective.renderer == fact::Renderer::Dom
        && !element.flags.custom_element
        && !solid_html::is_void_element(&element.tag)
        && !element.tag.eq_ignore_ascii_case("selectedcontent")
        && (element.spread.is_some()
            || element
                .attrs
                .iter()
                .any(|slot| matches!(slot, crate::AttrSlot::Ref(_))))
        && element.attrs.iter().all(|slot| match slot {
            crate::AttrSlot::Write { name, .. } | crate::AttrSlot::Inline { name, .. } => {
                fact::name_sink(name, &element.tag) != fact::CONTENT
                    && !name.eq_ignore_ascii_case("is")
            }
            crate::AttrSlot::Children(_) => false,
            _ => true,
        })
        // A spread's static entries (`effective.attributes` with a spread).
        && !effective.attributes.iter().any(|attribute| {
            fact::name_sink(&attribute.name, &element.tag) == fact::CONTENT
                || attribute.name.eq_ignore_ascii_case("is")
        })
        && !element.children.is_empty()
        && element.children.iter().all(|child| {
            matches!(
                child,
                PlanNode::Element(_)
                    | PlanNode::Text { .. }
                    | PlanNode::Insert(_)
                    | PlanNode::Component(_)
                    | PlanNode::Fragment(_)
            )
        })
}

/// Records raw server HTML a component the mode may emit may write: `Dynamic` writes its props
/// on the element it creates, and a component may forward an `innerHTML` or an `is` to one (see
/// `RenderFacts::scan_element`).
#[inline(never)]
fn scan_component(component: &crate::Component, mode: Mode, scan: &mut Scan<'_>) {
    if matches!(mode, Mode::Ssr | Mode::SsrHydratable | Mode::DomHydratable)
        && writes_raw(component)
    {
        scan.raw = true;
    }
}

/// `component` is `Dynamic` (as written, a member's property too: a renamed import is a
/// library's component) or is given an `innerHTML` or an `is` in any spelling.
fn writes_raw(component: &crate::Component) -> bool {
    let dynamic = match &component.callee {
        crate::Callee::BuiltIn(name) | crate::Callee::Identifier(name) => name == "Dynamic",
        crate::Callee::Member { property, .. } => property == "Dynamic",
        _ => false,
    };
    dynamic
        || component.props.iter().any(|prop| match prop {
            crate::PropEntry::Bare { name, .. }
            | crate::PropEntry::Text { name, .. }
            | crate::PropEntry::Value { name, .. } => {
                fact::inner_html(name) || name.eq_ignore_ascii_case("is")
            }
            _ => false,
        })
}

/// The backend's verdicts on an emitted `element` in `mode`, in source order; `select` is the
/// select it sits in, in the server's template.
fn verdicts(element: &Element, mode: Mode, select: Select) -> Vec<Verdict> {
    let mut verdicts = Vec::new();
    // The universal transform plans a removed form as written.
    if !(element.universal || mode == Mode::Universal) {
        verdicts.extend(
            element
                .removed
                .iter()
                .cloned()
                .map(Verdict::RemovedAttribute),
        );
    }
    if mode.server()
        && !element.universal
        && element.tag == "option"
        && select != Select::Unbound
        && let Some(crate::Selection::Option {
            jsx: Some(span), ..
        }) = element.selection.as_deref()
    {
        verdicts.push(Verdict::OptionValueJsx(*span));
    }
    verdicts
}

fn span_of(node: &PlanNode) -> Span {
    match node {
        PlanNode::Element(element) => element.span,
        PlanNode::Component(component) => component.span,
        PlanNode::Text { span, .. } => *span,
        PlanNode::Insert(insert) => insert.span,
        PlanNode::Fragment(fragment) => fragment.span,
        // Another renderer's element is a root of its own, checked there.
        PlanNode::Foreign(_) => Span::default(),
    }
}

/// Whether the client property `name` (as written: `value`, `prop:value`) of a `tag` element is
/// a form control's state, whose setter (HTML's IDL attributes) changes no node of the tree:
/// an `<input>`'s `value`, `checked` and `indeterminate` (the value and the checkedness, not
/// the `value` or `checked` content attributes), a `<textarea>`'s `value` (its raw value, not
/// its child text, which `defaultValue` writes), a `<select>`'s `value` and `selectedIndex` and
/// an `<option>`'s `selected` (selectedness). Case-sensitive, as the property is.
pub(crate) fn tree_inert_property(tag: &str, name: &str) -> bool {
    let name = name.strip_prefix("prop:").unwrap_or(name);
    match tag {
        "input" => matches!(name, "value" | "checked" | "indeterminate"),
        "textarea" => name == "value",
        "select" => matches!(name, "value" | "selectedIndex"),
        "option" => name == "selected",
        _ => false,
    }
}

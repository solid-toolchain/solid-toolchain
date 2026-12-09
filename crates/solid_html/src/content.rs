//! Rendered content (research 2.7, C8): do two contents parse to the same DOM tree when they
//! are placed inside one element ([`same_tree`])?
//!
//! # The question
//!
//! An element's content is written as markup in several ways: an `innerHTML` (the fragment
//! parser, in the element's context), the server's markup (the document parser, where the
//! markup is written), the JSX children (a template, or built node by node). A rule that
//! compares two of them asks whether the trees they leave are the same. Text equality does not
//! answer it: one tree has many spellings (`<b >x</b>`, `<B>x</B>`, `&amp;` for `&`, a
//! duplicate attribute the parser drops), and one spelling leaves different trees in different
//! elements (`<b>x</b>` is an element in a `<div>`, text in a `<textarea>`; text in a `<table>`
//! is moved; a `<p>` closes at a block).
//!
//! # The answer
//!
//! [`same_tree`] parses both contents with html5ever's fragment parser (the HTML Standard's
//! "parsing HTML fragments", as parse5 and the browsers implement it) in the context element
//! ([`Context`]: its namespace and its tag), then compares the two trees node by node: the
//! node types, element namespaces and local names, the attributes in order (namespace, name,
//! value: the parser lowercases HTML names, adjusts SVG's and MathML's case, keeps the first of
//! a duplicate), text and comment data after the parser decoded references and normalized
//! newlines, and a `<template>`'s content. [`Tree::Same`] and [`Tree::Differs`] are proven
//! answers about the DOM tree (`isEqualNode`, with attributes in order and comments counted):
//! not about what is displayed (white space CSS collapses, a comment) nor about what code does
//! with the tree later.
//!
//! [`Tree::Unknown`] wherever the parse is not pinned down, with the first reason ([`Unsure`]):
//!
//! - the context element's own parsing is not decided by its namespace and tag alone, or the
//!   browsers do not parse it alike: a `<template>` (its content is inert), a `<noscript>`
//!   (raw text or not, by the scripting flag), a document shell (`html`, `head`, `frameset`),
//!   a `form` (the browsers set the form element pointer from it, html5ever never does), a
//!   select's family (`select`, `option`, `optgroup`, `datalist`, `selectedcontent`: the
//!   customizable select's parser keeps elements the older parsers drop), a custom element
//!   (its definition may give `innerHTML` a setter of its own), SVG's and MathML's `script`,
//!   `style` and `title` (raw text in HTML only, a rule browsers have differed on), MathML's
//!   `annotation-xml` (its `encoding` decides); [`Unsure::Context`];
//! - either tree holds an element the parsers do not agree on: a select's family, a `search`
//!   (a block that closes a `<p>` in the browsers, unknown to html5ever 0.40), a `form` (the
//!   browsers ignore a `<form>` below a form ancestor of the context element, which the
//!   context does not say), a custom element or an `is` (its definition runs when the tree is
//!   connected), a `<template shadowrootmode>`, an `<html` or `<body` start tag (ignored or
//!   merged into the fragment's root, at a cost quadratic in the tags), a `<noscript>` (raw
//!   text with scripting on, as html5ever parses and a page's document does; markup with it
//!   off, as in jsdom, a `DOMParser`'s document, and the inert template document Solid's fresh
//!   clones live in); an HTML element below an SVG or MathML element or in foreign context
//!   (whether a breakout tag leaves the context element in a fragment is a rule the standard
//!   changed, and parse5 lets an end tag in HTML content close an SVG `<title>` where Chromium
//!   and html5ever do not); [`Unsure::Element`];
//! - either text holds a byte order mark, which some decoders drop; a `<?`, a bogus comment to
//!   html5ever and parse5 and a processing instruction to Chromium; a `<![CDATA[`, a CDATA
//!   section below any SVG or MathML element to the standard, html5ever and Chromium, but a
//!   bogus comment to parse5 in an integration point (`foreignObject`, `desc`, `title`, `mi`,
//!   `mo`, `mn`, `ms`, `mtext`), which it reads as HTML content; or a NUL, which Chromium drops
//!   where the context is RCDATA (`textarea`, `title`) and the others replace
//!   ([`Unsure::Text`]);
//! - either text is longer than [`MAX_CONTENT`], or its parse takes more than a budget linear
//!   in its length ([`Unsure::Long`]: the tree builder's scope checks walk its stack of open
//!   elements, so deep nesting costs the depth per tag);
//! - either parse inserts a node deeper than [`MAX_DEPTH`], or either tree holds one
//!   ([`Unsure::Deep`]: Blink and WebKit cap the tree builder's stack of open elements at 512
//!   and insert a deeper node one level up, html5ever and parse5 do not; the adoption agency
//!   moves a block up with its subtree, so the tree left can be far shallower than the stack
//!   was, and the depth is measured at each insertion; a template's content fostered past an
//!   open `tbody` and `tr` makes the stack up to twice that depth, which [`MAX_DEPTH`] allows
//!   for);
//! - either text holds both a `<p` and a `<table` start tag ([`Unsure::Quirks`]: the fragment
//!   parser takes the document mode of the context element's document, and in quirks mode a
//!   `<table>` does not close an open `<p>`; that is the only rule the mode changes, and limited
//!   quirks changes none);
//! - the two trees hold the same attributes in another order ([`Unsure::Order`]: the same node
//!   to `isEqualNode`, another to `getAttributeNames` and the serializers).
//!
//! A proven answer holds in every document the context element may belong to (a page's, in any
//! mode, with scripting on; the inert template document; a `DOMParser`'s). Two equal texts are
//! [`Tree::Same`] in any context the answer is given for, without a parse: the parse is
//! deterministic for one context element in one document, and it is the one element both
//! contents are placed in.
//!
//! # A consumer
//!
//! A wrong [`Tree::Same`] removes a true report (a miss); a wrong [`Tree::Differs`] adds one (a
//! false positive). Neither is answered on a guess, and a consumer must read
//! [`Tree::Unknown`] as neither: it reports on [`Tree::Differs`] alone, never on "not
//! [`Tree::Same`]".
//!
//! # Cost
//!
//! Each call parses both texts, at most [`MAX_CONTENT`] bytes each, and walks both trees once
//! with a worklist (no recursion on the input's nesting; the tree builder keeps its own stack).
//! The parse is fed in chunks and counts each element the tree builder visits on its stacks or
//! creates (the sink's `elem_name`, `same_node` and `create_element`), the nodes the sink walks
//! to move one (among its siblings), and the ancestors it walks to measure an insertion's depth
//! (memoized until a node moves), ticked on the work meter: past [`STEPS_PER_BYTE`] per byte
//! (plus a constant) it stops, [`Unsure::Long`], so a call is linear in the texts whatever their
//! nesting (16 KiB of nested `<div>`s alone would cost 50 ms). The tokenizer's own work is linear
//! but for one check, each attribute of a tag against the tag's earlier ones: quadratic in one
//! tag's attributes, bounded by [`MAX_CONTENT`] (4,000 on one tag take 5 ms). The one walk the
//! sink does not see, the "Noah's Ark" check of each formatting start tag against the list of
//! active formatting elements, is bounded before the parse from the text as written (its
//! formatting start tags times the bytes their attributes may span) and held to the same budget.
//! Nothing is kept: a consumer asks once per candidate, after its cheap checks.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use html5ever::interface::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::{Attribute, ExpandedName, ParseOpts, QualName, ns, parse_fragment};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

use crate::namespace::Namespace;

/// The element the contents are placed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context<'t> {
    pub namespace: Namespace,
    /// The tag as written (an HTML tag is compared in lower case, SVG's and MathML's as
    /// written: `foreignObject`).
    pub tag: &'t str,
}

impl<'t> Context<'t> {
    /// An HTML element `tag`.
    pub fn html(tag: &'t str) -> Context<'t> {
        Context {
            namespace: Namespace::Html,
            tag,
        }
    }
}

/// Whether two contents leave the same tree ([`same_tree`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tree {
    Same,
    Differs,
    Unknown(Unsure),
}

/// Why [`Tree::Unknown`] (see the module documentation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsure {
    /// The context element's parsing is not pinned down.
    Context,
    /// An element the parsers do not build alike.
    Element,
    /// A byte order mark, a NUL, a `<?` or a `<![CDATA[` (see the module documentation).
    Text,
    /// Longer than [`MAX_CONTENT`], or past the parse's budget.
    Long,
    /// Inserted or nested deeper than [`MAX_DEPTH`] (Blink and WebKit cap the tree builder's
    /// stack).
    Deep,
    /// Both a `<p` and a `<table` start tag: the context element's document mode decides.
    Quirks,
    /// The same attributes in another order.
    Order,
    /// The parser moved content out of a table (foster parenting before a table it holds):
    /// parse5 (jsdom) puts it after a table at a fragment's top level, the standard before.
    Foster,
}

/// The longest content [`same_tree`] parses, in bytes.
pub const MAX_CONTENT: usize = 16 * 1024;

/// The tree builder's stack visits a parse may take per byte of its text (and 4096 more):
/// shallow content takes a few, each tag of deep content the depth.
pub const STEPS_PER_BYTE: usize = 16;

/// The deepest node (counted from the content's top level, a template's content included) a
/// parse may insert, and a tree hold, for an answer: Blink's and WebKit's parsers attach a node
/// inserted past 512 open elements to its parent's parent (`kMaximumHTMLParserDOMTreeDepth`),
/// where html5ever and parse5 nest it. The open elements are the inserted node's ancestors but
/// in foster parenting: before a table ([`Unsure::Foster`]), or into a template's content past
/// an open `tbody` and `tr` (`<template><tbody><tr><div>`: four open elements per two levels,
/// the most the stack can outrun the depth). So the stack is at most twice the depth, and one
/// more for the fragment's root: 250 leaves 12 entries of slack below the cap (Blink first caps
/// that shape at 128 repeats, a depth of 256) for what an engine may count besides.
pub const MAX_DEPTH: usize = 250;

/// The text is fed to the parser in chunks of this many bytes (at most), the budget checked
/// between them.
const CHUNK: usize = 64;

/// HTML elements whose parsing the browsers and html5ever do not share: the customizable
/// select's family and `search`.
const DIVERGENT: [&str; 6] = [
    "select",
    "option",
    "optgroup",
    "datalist",
    "selectedcontent",
    "search",
];

/// Whether `a` and `b`, each parsed as the content of an element `context`, leave the same DOM
/// tree (see the module documentation).
pub fn same_tree(context: Context<'_>, a: &str, b: &str) -> Tree {
    if let Some(unsure) = unpinned(context) {
        return Tree::Unknown(unsure);
    }
    if a.len() > MAX_CONTENT || b.len() > MAX_CONTENT {
        return Tree::Unknown(Unsure::Long);
    }
    if [a, b].iter().any(|text| {
        text.contains(['\u{feff}', '\0']) || text.contains("<?") || text.contains("<![CDATA[")
    }) {
        return Tree::Unknown(Unsure::Text);
    }
    if a == b {
        return Tree::Same;
    }
    let (first, second) = (scan(a), scan(b));
    if first.divergent || second.divergent {
        return Tree::Unknown(Unsure::Element);
    }
    if (first.p && first.table) || (second.p && second.table) {
        return Tree::Unknown(Unsure::Quirks);
    }
    let (a_work, b_work) = (first.work, second.work);
    // The documents own the trees: dropping one empties every node's children, even a node
    // still held (`markup5ever_rcdom`'s iterative drop), so both live until the comparison ends.
    let (Some(first), Some(second)) = (parse(context, a, a_work), parse(context, b, b_work)) else {
        return Tree::Unknown(Unsure::Long);
    };
    if first.fostered.get() || second.fostered.get() {
        return Tree::Unknown(Unsure::Foster);
    }
    if first.deep.get() || second.deep.get() {
        return Tree::Unknown(Unsure::Deep);
    }
    let (first, second) = (fragment(&first.dom), fragment(&second.dom));
    let foreign = context.namespace != Namespace::Html;
    if let Some(unsure) = divergent(&first, foreign).or_else(|| divergent(&second, foreign)) {
        return Tree::Unknown(unsure);
    }
    compare(&first, &second)
}

/// Why the context element's parsing is not pinned down, if it is not.
fn unpinned(context: Context<'_>) -> Option<Unsure> {
    let tag = context.tag;
    let one_of = |names: &[&str]| names.iter().any(|name| tag.eq_ignore_ascii_case(name));
    let unsure = tag.is_empty()
        || match context.namespace {
            Namespace::Html => {
                tag.contains('-')
                    || one_of(&DIVERGENT)
                    || one_of(&["template", "noscript", "html", "head", "frameset", "form"])
            }
            Namespace::Svg | Namespace::MathMl => {
                one_of(&["script", "style", "title", "annotation-xml"])
            }
        };
    unsure.then_some(Unsure::Context)
}

/// `text` parsed as the content of `context`; `None` past the budget ([`STEPS_PER_BYTE`]), the
/// "Noah's Ark" checks' bound ([`scan`]'s `work`) included.
fn parse(context: Context<'_>, text: &str, work: usize) -> Option<Watched> {
    solid_kernel::work::add(text.len());
    let (namespace, local) = match context.namespace {
        Namespace::Html => (ns!(html), context.tag.to_ascii_lowercase()),
        Namespace::Svg => (ns!(svg), context.tag.to_owned()),
        Namespace::MathMl => (ns!(mathml), context.tag.to_owned()),
    };
    let budget = STEPS_PER_BYTE * text.len() + 4096;
    if work > budget {
        return None;
    }
    let (steps, fostered, deep) = (
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(false)),
        Rc::new(Cell::new(false)),
    );
    let mut parser = parse_fragment(
        Watched {
            steps: Rc::clone(&steps),
            fostered: Rc::clone(&fostered),
            deep: Rc::clone(&deep),
            ..Watched::default()
        },
        ParseOpts::default(),
        QualName::new(None, namespace, local.as_str().into()),
        Vec::new(),
        false,
    );
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = rest.len().min(CHUNK);
        while !rest.is_char_boundary(end) {
            end += 1;
        }
        parser.process(StrTendril::from_slice(&rest[..end]));
        rest = &rest[end..];
        if steps.get() > budget || fostered.get() || deep.get() {
            break;
        }
    }
    let watched = parser.finish();
    (steps.get() <= budget).then_some(watched)
}

/// What a text holds as written, before any parse ([`scan`]).
struct Written {
    /// A start tag of the [`DIVERGENT`] elements (the customizable select's parser changes how
    /// the tags around one are read, wherever the older parsers put it), or an `<html` or a
    /// `<body` (the tree builder merges an `<html>`'s attributes into the fragment's root, which
    /// the content does not hold, and the [`RcDom`] sets the root's attributes apart each time:
    /// quadratic, for an answer the content's tree does not show).
    divergent: bool,
    /// A `<p` and a `<table` start tag: in a quirks document, a table does not close a `<p>`
    /// (the one tree-builder rule the document mode changes; limited quirks changes none).
    p: bool,
    table: bool,
    /// An upper bound on the work of the "Noah's Ark" checks its parse makes, which the sink
    /// does not see.
    work: usize,
}

/// What `text` holds as written ([`Written`]). A start tag is `<` and a name in any case, then
/// white space, `/`, `>` or the end: every one the tokenizer makes (raw text may hold more, read
/// as text). The "Noah's Ark" check compares each formatting start tag with each entry of the
/// list of active formatting elements. Entries of one name and no attribute are at most three
/// (the check removes the oldest), so with no attribute the list is short; a comparison of two
/// tags of one name clones and sorts their attributes. The bound is the formatting start tags
/// times the bytes their attributes may span (from the name to the next `>`), plus 42 entries
/// per tag. One pass, and one backward pass for the next `>`.
fn scan(text: &str) -> Written {
    const FORMATTING: [&str; 14] = [
        "a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt",
        "u",
    ];
    solid_kernel::work::add(2 * text.len());
    let bytes = text.as_bytes();
    // The next `>` at or after each byte.
    let mut next = vec![bytes.len(); bytes.len() + 1];
    for at in (0..bytes.len()).rev() {
        next[at] = if bytes[at] == b'>' { at } else { next[at + 1] };
    }
    let mut written = Written {
        divergent: false,
        p: false,
        table: false,
        work: 0,
    };
    let (mut tags, mut attributes) = (0usize, 0usize);
    for (at, _) in text.match_indices('<') {
        let name = &bytes[at + 1..];
        let end = name
            .iter()
            .position(|byte| !byte.is_ascii_alphanumeric())
            .unwrap_or(name.len());
        let delimited = name.get(end).is_none_or(|byte| {
            matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'/' | b'>')
        });
        if !delimited || end == 0 {
            continue;
        }
        let is = |names: &[&str]| {
            names
                .iter()
                .any(|known| name[..end].eq_ignore_ascii_case(known.as_bytes()))
        };
        written.divergent |= is(&DIVERGENT) || is(&["html", "body"]);
        written.p |= is(&["p"]);
        written.table |= is(&["table"]);
        if is(&FORMATTING) {
            tags += 1;
            let after = at + 1 + end;
            attributes += next[after] - after;
        }
    }
    written.work = tags.saturating_mul(42 + attributes);
    written
}

/// The parsed nodes: the children of the fragment parser's synthetic `<html>` root.
fn fragment(dom: &RcDom) -> Vec<Handle> {
    let children = dom.document.children.borrow();
    match children.first() {
        Some(root) => root.children.borrow().clone(),
        None => Vec::new(),
    }
}

/// An element in `nodes` (or below) the parsers do not build alike, or one deeper than
/// [`MAX_DEPTH`], if any.
fn divergent(nodes: &[Handle], foreign: bool) -> Option<Unsure> {
    // Each node with its depth and whether it is below an SVG or MathML element (or the context
    // is one).
    let mut stack: Vec<(Handle, usize, bool)> = nodes
        .iter()
        .map(|node| (node.clone(), 1, foreign))
        .collect();
    while let Some((node, depth, foreign)) = stack.pop() {
        solid_kernel::work::tick();
        if depth > MAX_DEPTH {
            return Some(Unsure::Deep);
        }
        let mut below = foreign;
        if let NodeData::Element {
            name,
            attrs,
            template_contents,
            ..
        } = &node.data
        {
            let local: &str = &name.local;
            let html = name.ns == ns!(html);
            // A `<noscript>`'s content is raw text with scripting on (html5ever, a page's
            // document) and markup with it off (jsdom; the template document Solid's clones
            // live in; a `DOMParser`'s).
            if local.contains('-')
                || (html
                    && (foreign
                        || DIVERGENT.contains(&local)
                        || local == "form"
                        || local == "noscript"))
                || attrs.borrow().iter().any(|attribute| {
                    // A declarative shadow root: the document parser attaches it, `innerHTML`
                    // does not.
                    &*attribute.name.local == "is"
                        || (html
                            && local == "template"
                            && &*attribute.name.local == "shadowrootmode")
                })
            {
                return Some(Unsure::Element);
            }
            // A template's content: its elements are on the tree builder's stack below the
            // template, as its children would be.
            if let Some(contents) = template_contents.borrow().as_ref() {
                stack.extend(
                    contents
                        .children
                        .borrow()
                        .iter()
                        .map(|child| (child.clone(), depth + 1, foreign)),
                );
            }
            below = foreign || !html;
        }
        stack.extend(
            node.children
                .borrow()
                .iter()
                .map(|child| (child.clone(), depth + 1, below)),
        );
    }
    None
}

/// Compares two parsed trees node by node, with a worklist of pairs.
fn compare(first: &[Handle], second: &[Handle]) -> Tree {
    if first.len() != second.len() {
        return Tree::Differs;
    }
    let mut order = false;
    let mut stack: Vec<(Handle, Handle)> =
        first.iter().cloned().zip(second.iter().cloned()).collect();
    while let Some((a, b)) = stack.pop() {
        solid_kernel::work::tick();
        match node(&a, &b) {
            Node::Same => {}
            Node::Order => order = true,
            Node::Differs => return Tree::Differs,
        }
        let (a_children, b_children) = (a.children.borrow(), b.children.borrow());
        if a_children.len() != b_children.len() {
            return Tree::Differs;
        }
        stack.extend(a_children.iter().cloned().zip(b_children.iter().cloned()));
        if let (
            NodeData::Element {
                template_contents: a_contents,
                ..
            },
            NodeData::Element {
                template_contents: b_contents,
                ..
            },
        ) = (&a.data, &b.data)
        {
            match (&*a_contents.borrow(), &*b_contents.borrow()) {
                (Some(a), Some(b)) => stack.push((Rc::clone(a), Rc::clone(b))),
                (None, None) => {}
                _ => return Tree::Differs,
            }
        }
    }
    if order {
        Tree::Unknown(Unsure::Order)
    } else {
        Tree::Same
    }
}

/// One pair of nodes, apart from their children.
enum Node {
    Same,
    /// The same attributes, in another order.
    Order,
    Differs,
}

fn node(a: &Handle, b: &Handle) -> Node {
    let same = |equal: bool| if equal { Node::Same } else { Node::Differs };
    match (&a.data, &b.data) {
        (NodeData::Text { contents: a }, NodeData::Text { contents: b }) => {
            same(**a.borrow() == **b.borrow())
        }
        (NodeData::Comment { contents: a }, NodeData::Comment { contents: b }) => same(**a == **b),
        (
            NodeData::Element {
                name: a_name,
                attrs: a_attrs,
                ..
            },
            NodeData::Element {
                name: b_name,
                attrs: b_attrs,
                ..
            },
        ) => {
            if a_name.ns != b_name.ns || a_name.local != b_name.local {
                return Node::Differs;
            }
            let (a_attrs, b_attrs) = (a_attrs.borrow(), b_attrs.borrow());
            if a_attrs.len() != b_attrs.len() {
                return Node::Differs;
            }
            let key = |attribute: &html5ever::Attribute| {
                (
                    attribute.name.ns.clone(),
                    attribute.name.local.clone(),
                    attribute.value.clone(),
                )
            };
            if a_attrs.iter().map(key).eq(b_attrs.iter().map(key)) {
                return Node::Same;
            }
            // The same set in another order (the parser keeps one attribute per name).
            solid_kernel::work::add(a_attrs.len());
            let sorted = |attrs: &[html5ever::Attribute]| {
                let mut keys: Vec<_> = attrs.iter().map(key).collect();
                keys.sort_unstable();
                keys
            };
            if sorted(&a_attrs) == sorted(&b_attrs) {
                Node::Order
            } else {
                Node::Differs
            }
        }
        // A template's content (a document fragment, which rcdom makes a document node).
        (NodeData::Document, NodeData::Document) => Node::Same,
        // A fragment holds no doctype; a processing instruction is a comment to the HTML parser.
        _ => Node::Differs,
    }
}

/// An [`RcDom`] that records whether the parser foster-parented a node before a table
/// ([`Unsure::Foster`]) and counts the elements the tree builder visits on its stacks (its scope
/// checks name each, its formatting list compares them) and the nodes the [`RcDom`] walks to
/// move one; every other call is the [`RcDom`]'s.
#[derive(Default)]
struct Watched {
    dom: RcDom,
    fostered: Rc<Cell<bool>>,
    /// A node was inserted deeper than [`MAX_DEPTH`] ([`Unsure::Deep`]).
    deep: Rc<Cell<bool>>,
    /// Each template's content (a document node of its own, with no parent) and its template.
    templates: RefCell<HashMap<*const markup5ever_rcdom::Node, Handle>>,
    /// The nodes' depths ([`Watched::depth`]), each with the node (kept alive: no address is
    /// reused) and the generation it was measured in.
    depths: RefCell<HashMap<*const markup5ever_rcdom::Node, (Handle, usize, usize)>>,
    /// Moved on each move of a node, which may change the depths below it.
    generation: Cell<usize>,
    steps: Rc<Cell<usize>>,
}

impl Watched {
    fn step(&self) {
        self.steps(1);
    }

    fn steps(&self, steps: usize) {
        solid_kernel::work::add(steps);
        self.steps.set(self.steps.get().saturating_add(steps));
    }
}

impl Watched {
    /// The depth of `node` in the content (0 for the fragment's root, 1 for the content's top
    /// level), through a template's content as through its children: the elements the tree
    /// builder has open when it inserts below `node`, which Blink and WebKit cap. Memoized until
    /// a node moves; each node walked is a step, and a walk stops past [`MAX_DEPTH`] (one more
    /// is all an insertion needs to know).
    fn depth(&self, node: &Handle) -> usize {
        let generation = self.generation.get();
        // Up to a node measured in this generation, or the document.
        let mut path = Vec::new();
        let mut hops = 0;
        let mut current = Rc::clone(node);
        let mut above = loop {
            self.step();
            if hops > MAX_DEPTH + 1 {
                // `node` is below `hops` ancestors and the fragment's root: deeper than the
                // bound, whatever is above (nothing kept).
                return MAX_DEPTH + 1;
            }
            if let Some(&(_, depth, measured)) = self.depths.borrow().get(&Rc::as_ptr(&current))
                && measured == generation
            {
                break depth;
            }
            let next = parent(&current).map(|parent| (parent, 1)).or_else(|| {
                let templates = self.templates.borrow();
                let template = templates.get(&Rc::as_ptr(&current))?;
                Some((Rc::clone(template), 0))
            });
            let Some((next, hop)) = next else {
                // The document: the fragment's root is one below it, at 0.
                break 0;
            };
            hops += hop;
            path.push((current, hop));
            current = next;
        };
        let mut depths = self.depths.borrow_mut();
        for (node, hop) in path.into_iter().rev() {
            above += hop;
            depths.insert(Rc::as_ptr(&node), (node, above, generation));
        }
        above.saturating_sub(1)
    }

    /// A node moves: every depth measured so far may be another now.
    fn moved(&self) {
        self.generation.set(self.generation.get() + 1);
    }
}

/// `node`'s parent, if it has one.
fn parent(node: &Handle) -> Option<Handle> {
    let parent = node.parent.take();
    let upgraded = parent.as_ref().and_then(std::rc::Weak::upgrade);
    node.parent.set(parent);
    upgraded
}

/// The children of `node`'s parent: the [`RcDom`] finds a node among them to move it.
fn siblings(node: &Handle) -> usize {
    parent(node).map_or(0, |parent| parent.children.borrow().len())
}

impl TreeSink for Watched {
    type Handle = Handle;
    type Output = Self;
    type ElemName<'a> = ExpandedName<'a>;

    fn finish(self) -> Self {
        self
    }

    fn parse_error(&self, msg: Cow<'static, str>) {
        self.dom.parse_error(msg);
    }

    fn get_document(&self) -> Handle {
        self.dom.get_document()
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> ExpandedName<'a> {
        self.step();
        self.dom.elem_name(target)
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        self.step();
        self.dom.create_element(name, attrs, flags)
    }

    fn create_comment(&self, text: StrTendril) -> Handle {
        self.dom.create_comment(text)
    }

    fn create_pi(&self, target: StrTendril, data: StrTendril) -> Handle {
        self.dom.create_pi(target, data)
    }

    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        if self.depth(parent) + 1 > MAX_DEPTH {
            self.deep.set(true);
        }
        self.dom.append(parent, child);
    }

    fn append_based_on_parent_node(
        &self,
        element: &Handle,
        prev_element: &Handle,
        child: NodeOrText<Handle>,
    ) {
        self.fostered.set(true);
        self.dom
            .append_based_on_parent_node(element, prev_element, child);
    }

    fn append_doctype_to_document(
        &self,
        name: StrTendril,
        public_id: StrTendril,
        system_id: StrTendril,
    ) {
        self.dom
            .append_doctype_to_document(name, public_id, system_id);
    }

    fn get_template_contents(&self, target: &Handle) -> Handle {
        let contents = self.dom.get_template_contents(target);
        self.templates
            .borrow_mut()
            .entry(Rc::as_ptr(&contents))
            .or_insert_with(|| Rc::clone(target));
        contents
    }

    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        self.step();
        self.dom.same_node(x, y)
    }

    fn set_quirks_mode(&self, mode: QuirksMode) {
        self.dom.set_quirks_mode(mode);
    }

    fn append_before_sibling(&self, sibling: &Handle, new_node: NodeOrText<Handle>) {
        self.moved();
        self.steps(siblings(sibling));
        self.dom.append_before_sibling(sibling, new_node);
    }

    fn add_attrs_if_missing(&self, target: &Handle, attrs: Vec<Attribute>) {
        // Never reached: an `<html>` tag, the one that merges, is not parsed ([`scan`]).
        self.dom.add_attrs_if_missing(target, attrs);
    }

    fn remove_from_parent(&self, target: &Handle) {
        self.moved();
        self.steps(siblings(target));
        self.dom.remove_from_parent(target);
    }

    fn reparent_children(&self, node: &Handle, new_parent: &Handle) {
        self.moved();
        self.steps(node.children.borrow().len() + new_parent.children.borrow().len());
        self.dom.reparent_children(node, new_parent);
    }

    fn is_mathml_annotation_xml_integration_point(&self, handle: &Handle) -> bool {
        self.dom.is_mathml_annotation_xml_integration_point(handle)
    }

    fn maybe_clone_an_option_into_selectedcontent(&self, option: &Handle) {
        self.dom.maybe_clone_an_option_into_selectedcontent(option);
    }
}

/// The text a `<textarea>`'s RCDATA `source` leaves, as the HTML parser reads it in the
/// element (the template's or the document's parser after the start tag, and `innerHTML`'s
/// fragment parse in the element alike: review 3 of lane B, F1): carriage returns normalized
/// (`\r\n` and a lone `\r` are `\n`), a NUL replaced (U+FFFD), and a character reference
/// decoded where its meaning is certain: `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`, `&nbsp;`,
/// or a decimal or hexadecimal one closed by `;` naming a scalar value outside U+0080 to
/// U+009F (which the parser remaps); an `&` not followed by a letter, a digit or `#` is itself.
/// `None` where the parser may read otherwise: any other reference (a legacy name matched
/// without `;`, a name this table lacks), a numeric one it replaces, or an end tag of the
/// element (`</textarea`, any case), which ends the RCDATA. Linear.
pub fn rcdata_text(source: &str) -> Option<String> {
    let lower = source.to_ascii_lowercase();
    if lower.contains("</textarea") {
        return None;
    }
    let mut out = String::with_capacity(source.len());
    let mut chars = source.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek().is_some_and(|&(_, next)| next == '\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\0' => out.push('\u{fffd}'),
            '&' => {
                let rest = &source[at + 1..];
                let Some(next) = rest.chars().next() else {
                    out.push('&');
                    continue;
                };
                if next == '#' {
                    let digits = &rest[1..];
                    let (hex, digits) = match digits.strip_prefix(['x', 'X']) {
                        Some(digits) => (true, digits),
                        None => (false, digits),
                    };
                    let end = digits.find(';')?;
                    let number = &digits[..end];
                    if number.is_empty()
                        || !number.chars().all(|digit| {
                            if hex {
                                digit.is_ascii_hexdigit()
                            } else {
                                digit.is_ascii_digit()
                            }
                        })
                        || number.len() > 8
                    {
                        return None;
                    }
                    let value = u32::from_str_radix(number, if hex { 16 } else { 10 }).ok()?;
                    if value == 0 || (0x80..=0x9f).contains(&value) {
                        return None;
                    }
                    out.push(char::from_u32(value)?);
                    let consumed = 1 + usize::from(hex) + end + 1;
                    for _ in 0..consumed {
                        chars.next();
                    }
                } else if next.is_ascii_alphanumeric() {
                    let (name, decoded) = [
                        ("amp;", '&'),
                        ("lt;", '<'),
                        ("gt;", '>'),
                        ("quot;", '"'),
                        ("apos;", '\''),
                        ("nbsp;", '\u{a0}'),
                    ]
                    .into_iter()
                    .find(|(name, _)| rest.starts_with(name))?;
                    out.push(decoded);
                    for _ in 0..name.len() {
                        chars.next();
                    }
                } else {
                    out.push('&');
                }
            }
            other => out.push(other),
        }
    }
    Some(out)
}

#[cfg(test)]
mod rcdata_tests {
    use super::rcdata_text;

    #[test]
    fn decodes_what_is_certain_and_refuses_the_rest() {
        for (source, text) in [
            ("y", Some("y")),
            ("&amp;", Some("&")),
            ("a&<b", Some("a&<b")),
            ("<b>x</b>", Some("<b>x</b>")),
            ("&lt;b&gt;", Some("<b>")),
            ("&#38;&#x26;", Some("&&")),
            ("a\r\nb\rc", Some("a\nb\nc")),
            ("& x &", Some("& x &")),
            ("&amp", None),
            ("&copy;", None),
            ("&#128;", None),
            ("&#0;", None),
            ("&#;", None),
            ("x</TextArea>y", None),
        ] {
            assert_eq!(rcdata_text(source).as_deref(), text, "{source}");
        }
    }
}

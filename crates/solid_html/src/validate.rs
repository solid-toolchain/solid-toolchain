//! Port of the Babel plugin's `shared/validate.ts`: detects template HTML
//! that a browser's `innerHTML` parser would restructure (implied end tags,
//! foster parenting, nested `<a>`/`<form>`, …) by re-parsing the markup with
//! a spec HTML parser (html5ever, the Rust counterpart of parse5) and
//! comparing the serialized result against the input.

use html5ever::tendril::TendrilSink;
use html5ever::{
    ParseOpts, QualName, local_name, ns, parse_document, parse_fragment, serialize,
    serialize::{SerializeOpts, TraversalScope},
};
use markup5ever_rcdom::{Handle, NodeData, RcDom, SerializableHandle};
use solid_kernel::{Diagnostic, Span};

pub struct InvalidMarkup {
    /// The normalized input (tags + `#text` placeholders).
    pub html: String,
    /// What the browser's parser produced from evaluating `html`.
    pub browser: String,
}

/// The compile error for template markup (`markup`, the attribute-free form `validate` checks)
/// a browser would parse differently, located at the template's root (`span` in `source`).
pub fn markup_error(source: &str, span: Span, markup: &str) -> Option<Diagnostic> {
    let invalid = is_invalid_markup(markup)?;
    let (line, column) = solid_kernel::location::line_column(source, span.start);
    Some(Diagnostic::error(
        "solid/invalid-markup",
        span,
        format!(
            "The HTML provided is malformed and will yield unexpected output when evaluated by a browser. ({line}:{})\n\
             User HTML:\n {}\n\
             Browser HTML:\n {}\n\
             Original HTML:\n {markup}",
            column + 1,
            invalid.html,
            invalid.browser
        ),
    ))
}

/// Whether `tag`'s parse may depend on its attributes, the ones [`decided_attributes`] reads:
/// `annotation-xml` (an HTML integration point by its `encoding`), `font` (it leaves SVG and
/// MathML content by its `color`, `face` or `size`) and `input` (in a table, `type="hidden"`
/// keeps it in place instead of foster-parenting it). The validator's markup drops every
/// attribute, so its verdict on a template holding one of these is not the parser's.
pub fn attribute_decided(tag: &str) -> bool {
    ["annotation-xml", "font", "input"]
        .iter()
        .any(|decided| tag.eq_ignore_ascii_case(decided))
}

/// The attributes of an open tag `<{tag}{attributes}>` (as a template or the server writes
/// them: quoted or not, with or without spacing, entities escaped) that decide how the HTML
/// parser builds it, canonical, for the `validate` markup to carry: ` encoding="text/html"` or
/// ` encoding="application/xhtml+xml"` on `annotation-xml` (compared ASCII case-insensitively,
/// as the tree builder does), ` color=""` on a `font` with any of `color`, `face`, `size`,
/// ` type="hidden"` on an `input`; empty when none decides (the attribute-free parse is the
/// parser's). Read by the HTML tokenizer itself (names lower-cased, the first of a duplicate
/// kept), on a tag [`attribute_decided`] names.
pub fn decided_attributes(tag: &str, attributes: &str) -> String {
    if !attribute_decided(tag) || attributes.is_empty() {
        return String::new();
    }
    solid_kernel::work::add(tag.len() + attributes.len());
    let markup = format!("<{tag}{attributes}>");
    let dom = parse_fragment(
        RcDom::default(),
        ParseOpts::default(),
        QualName::new(None, ns!(html), local_name!("body")),
        Vec::new(),
        false,
    )
    .one(markup.as_str());
    let root = dom.document.children.borrow().first().cloned();
    let element = root.and_then(|root| root.children.borrow().first().cloned());
    let Some(element) = element else {
        return String::new();
    };
    let NodeData::Element { attrs, .. } = &element.data else {
        return String::new();
    };
    let attrs = attrs.borrow();
    let value = |name: &str| {
        attrs
            .iter()
            .find(|attribute| attribute.name.ns == ns!() && &*attribute.name.local == name)
            .map(|attribute| &*attribute.value)
    };
    if tag.eq_ignore_ascii_case("annotation-xml") {
        return match value("encoding") {
            Some(encoding) if encoding.eq_ignore_ascii_case("text/html") => {
                " encoding=\"text/html\"".to_owned()
            }
            Some(encoding) if encoding.eq_ignore_ascii_case("application/xhtml+xml") => {
                " encoding=\"application/xhtml+xml\"".to_owned()
            }
            _ => String::new(),
        };
    }
    if tag.eq_ignore_ascii_case("font") {
        let breaks_out = ["color", "face", "size"]
            .into_iter()
            .any(|name| value(name).is_some());
        return if breaks_out {
            " color=\"\"".to_owned()
        } else {
            String::new()
        };
    }
    match value("type") {
        Some(kind) if kind.eq_ignore_ascii_case("hidden") => " type=\"hidden\"".to_owned(),
        _ => String::new(),
    }
}

/// Returns information about the mismatch when the markup is invalid,
/// mirroring Babel's `isInvalidMarkup`.
pub fn is_invalid_markup(html: &str) -> Option<InvalidMarkup> {
    // The scaling gate's work counter: the markup scanned (a few passes over it).
    solid_kernel::work::add(html.len());
    // Normalize hydration/insert comment placeholders so their positions are
    // validated too.
    let mut html = html.to_owned();
    for (placeholder, comment) in [
        ("<!>", "<!---->"),
        ("<!$>", "<!--$-->"),
        ("<!/>", "<!--/-->"),
    ] {
        if html.contains(placeholder) {
            html = html.replace(placeholder, comment);
        }
    }

    // Text nodes are problematic ("doesn't" vs "doesn&#39;t"), so they all
    // become `#text` — the browser moving a text node still moves the
    // placeholder. A whitespace-only run between tags becomes one space,
    // which the parser keeps in place wherever it keeps the original.
    html = replace_leading_text(html);
    html = replace_trailing_text(html);
    html = replace_inner_text(&html);

    // Fix escaping so it doesn't mess up the validation:
    // `&lt;script>a();&lt;/script>` -> `&lt;script&gt;a();&lt;/script&gt;`
    if html.contains("&lt;") {
        html = fix_lt_escapes(&html);
    }

    // Edge cases: table partials are assumed to be used in the right place.
    if html.starts_with("<td>") || html.starts_with("<th>") {
        html = format!("<table><tbody><tr>{html}</tr></tbody></table>");
    }
    if html.starts_with("<tr>") {
        html = format!("<table><tbody>{html}</tbody></table>");
    }
    if html.starts_with("<col>") {
        html = format!("<table><colgroup>{html}</colgroup></table>");
    }
    if ["<thead>", "<tbody>", "<tfoot>", "<colgroup>", "<caption>"]
        .iter()
        .any(|prefix| html.starts_with(prefix))
    {
        html = format!("<table>{html}</table>");
    }

    // Empty table components round-trip losing the wrapper; skip them.
    match html.as_str() {
        "<table></table>"
        | "<table><thead></thead></table>"
        | "<table><tbody></tbody></table>"
        | "<table><thead></thead><tbody></tbody></table>" => return None,
        _ => {}
    }

    // Most templates are plain nesting the parser keeps as written: settle those without
    // parsing (the answer the parse would give, `None`).
    if round_trips(&html) {
        return None;
    }
    reparse(html)
}

/// The parser's answer for the normalized markup `html`: how a browser rebuilds it, when that
/// differs.
fn reparse(html: String) -> Option<InvalidMarkup> {
    // A document shell (`<html>`/`<head>`/`<body>` root) can never round-trip
    // a body-context fragment parse — the parser strips those wrappers no
    // matter how well-formed the markup is — so it is parsed as a DOCUMENT
    // instead and the shell element serialized back out (#3259). The same
    // "used in the right place" assumption the synthetic `<table>` makes for
    // table partials: a shell template is hydrated against a real document,
    // not client-created. Restructuring inside the shell still mismatches —
    // an implied `<head>`, flow content hoisted out of `<head>`, a `<p>`
    // split in `<body>` — so the #3099 guarantee holds for markup a browser
    // would actually rebuild.
    let shell_tag = ["html", "head", "body"]
        .into_iter()
        .find(|tag| html.starts_with(&format!("<{tag}>")));

    let browser = match shell_tag {
        Some(tag) => document_shell(&html, tag),
        None => inner_html(&html),
    };

    if html.to_lowercase() != browser.to_lowercase() {
        return Some(InvalidMarkup { html, browser });
    }
    None
}

// Elements that close an open `<p>` (WHATWG "in body": "address, article, …", `hr`).
const CLOSES_P: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "details",
    "dialog",
    "div",
    "dl",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "header",
    "hgroup",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "search",
    "section",
    "summary",
    "ul",
];
const HEADINGS: &[&str] = &["h1", "h2", "h3", "h4", "h5", "h6"];
// Inserted and popped at once; written without an end tag.
const VOID: &[&str] = &[
    "area", "br", "embed", "img", "input", "param", "source", "track", "wbr",
];
// "Any other start tag", and the formatting elements, which properly nested end tags
// close like any other.
const PLAIN: &[&str] = &[
    "abbr", "audio", "b", "bdi", "bdo", "canvas", "cite", "code", "data", "del", "dfn", "em", "i",
    "ins", "kbd", "label", "mark", "meter", "output", "picture", "progress", "q", "s", "samp",
    "slot", "small", "span", "strong", "sub", "sup", "time", "u", "var", "video",
];
// Start tags that leave SVG content for HTML (the "breakout" list, and `font`), and
// SVG's HTML integration points.
const LEAVES_SVG: &[&str] = &[
    "b",
    "big",
    "blockquote",
    "body",
    "br",
    "center",
    "code",
    "dd",
    "div",
    "dl",
    "dt",
    "em",
    "embed",
    "font",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "hr",
    "i",
    "img",
    "li",
    "listing",
    "menu",
    "meta",
    "nobr",
    "ol",
    "p",
    "pre",
    "ruby",
    "s",
    "small",
    "span",
    "strong",
    "strike",
    "sub",
    "sup",
    "table",
    "tt",
    "u",
    "ul",
    "var",
    "foreignobject",
    "desc",
    "title",
    "math",
];

fn is(name: &str, list: &[&str]) -> bool {
    list.iter().any(|item| name.eq_ignore_ascii_case(item))
}

/// How many open elements of each kind the start tags below ask about, counted as elements
/// open and close (a scan of the open elements per start tag made markup nested n deep
/// Θ(n²)).
#[derive(Default)]
struct Kinds {
    p: usize,
    headings: usize,
    li: usize,
    dd_dt: usize,
    form: usize,
    a: usize,
    button: usize,
}

impl Kinds {
    fn of(&mut self, name: &str) -> Option<&mut usize> {
        if name.eq_ignore_ascii_case("p") {
            Some(&mut self.p)
        } else if is(name, HEADINGS) {
            Some(&mut self.headings)
        } else if name.eq_ignore_ascii_case("li") {
            Some(&mut self.li)
        } else if is(name, &["dd", "dt"]) {
            Some(&mut self.dd_dt)
        } else if name.eq_ignore_ascii_case("form") {
            Some(&mut self.form)
        } else if name.eq_ignore_ascii_case("a") {
            Some(&mut self.a)
        } else if name.eq_ignore_ascii_case("button") {
            Some(&mut self.button)
        } else {
            None
        }
    }

    /// [`Kinds::of`] for a tag as written in lower case ([`Nesting`]'s, which settles no
    /// other).
    fn exact(&mut self, tag: &str) -> Option<&mut usize> {
        match tag.as_bytes() {
            b"p" => Some(&mut self.p),
            b"h1" | b"h2" | b"h3" | b"h4" | b"h5" | b"h6" => Some(&mut self.headings),
            b"li" => Some(&mut self.li),
            b"dd" | b"dt" => Some(&mut self.dd_dt),
            b"form" => Some(&mut self.form),
            b"a" => Some(&mut self.a),
            b"button" => Some(&mut self.button),
            _ => None,
        }
    }

    fn push<'h>(&mut self, open: &mut Vec<&'h str>, name: &'h str) {
        if let Some(count) = self.of(name) {
            *count += 1;
        }
        open.push(name);
    }
}

/// The raw text elements [`Nesting`] reads: the parser keeps their content as one text node
/// (`<noscript>` with scripting on, as the validator parses and serializes), which serializes
/// back as written unless it holds the element's own end tag.
const RAW_TEXT: [&str; 3] = ["noscript", "script", "style"];

/// Whether `tag`, nested in an `<svg>`'s template, stays SVG content: not a tag that leaves it
/// (`LEAVES_SVG`, any case), not an HTML void name as the emitters spell it, not a `<script>` or
/// `<style>` (`tests::svg_keeps_is_the_lists`).
fn svg_keeps(tag: &str) -> bool {
    // The common SVG elements first, settled at once: a match on strings tries its arms in
    // order.
    match tag.as_bytes() {
        b"path" | b"g" | b"circle" | b"rect" | b"line" | b"polyline" | b"polygon" | b"ellipse"
        | b"defs" | b"use" | b"stop" | b"text" | b"tspan" | b"symbol" | b"mask" | b"filter" => true,
        // `LEAVES_SVG` as written in lower case, `script`, `style`, the void names.
        b"b" | b"big" | b"blockquote" | b"body" | b"br" | b"center" | b"code" | b"dd" | b"div"
        | b"dl" | b"dt" | b"em" | b"embed" | b"font" | b"h1" | b"h2" | b"h3" | b"h4" | b"h5"
        | b"h6" | b"head" | b"hr" | b"i" | b"img" | b"li" | b"listing" | b"menu" | b"meta"
        | b"nobr" | b"ol" | b"p" | b"pre" | b"ruby" | b"s" | b"small" | b"span" | b"strong"
        | b"strike" | b"sub" | b"sup" | b"table" | b"tt" | b"u" | b"ul" | b"var"
        | b"foreignobject" | b"desc" | b"title" | b"math" | b"script" | b"style" | b"area"
        | b"base" | b"col" | b"input" | b"link" | b"param" | b"source" | b"track" | b"wbr" => false,
        // Any other spelling (`foreignObject`, `clipPath`): the lists, case-insensitively.
        _ => !(is(tag, LEAVES_SVG) || is(tag, &["script", "style"])),
    }
}

/// What an open element's children are parsed as, in [`Nesting`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    /// HTML "in body".
    Html,
    /// Foreign content under `<svg>`.
    Svg,
    /// The text of a raw text element ([`RAW_TEXT`]'s index).
    Raw(u8),
}

/// Tells, over a JSX tree's native elements (each [`Nesting::enter`]ed, then its subtree, then
/// [`Nesting::leave`]), whether a template built from them may be one the parser rebuilds:
/// `false` from [`Nesting::may_restructure`] means every template of the tree round-trips, so
/// [`is_invalid_markup`] refuses none.
///
/// What it settles, for an element in the same template as its parent and for one that roots a
/// template of its own (read in HTML context, never in a wrapper):
///
/// - **HTML:** the tags of [`round_trips`]' lists, each where it neither closes nor nests under
///   an open ancestor of its kind (`<div>` under `<p>`, `<a>` under `<a>`, `<li>` under `<li>`,
///   ...), a void element only without children; `pre` and `listing` as the other blocks that
///   close a `<p>` (the markup's text is `#text` or a space, never the line feed the parser
///   drops after their start tag);
/// - **SVG:** `<svg>`, whose nested elements are foreign content up to its end tag, unless one
///   is a tag that leaves it (`LEAVES_SVG`), an HTML void name as the emitters spell it (they
///   write no end tag, and the parser's foreign element keeps one), a `<script>` or `<style>` (laid out as roots of their
///   own) or has an `xmlns`;
/// - **raw text:** `<noscript>`, `<script>`, `<style>`, whose nested elements are text, unless
///   one has the same name (its end tag ends the text).
///
/// Every other tag (tables, `select`, `textarea`, document shells, MathML, a custom element
/// spelled otherwise), any `xmlns` outside SVG, and an element nested otherwise (under a
/// fragment, a component) in SVG: may restructure. A template's open elements are among the
/// JSX ancestors of each of its elements, and each answer only grows with them.
#[derive(Default)]
pub struct Nesting {
    kinds: Kinds,
    found: bool,
    /// Each open element whose children are not HTML "in body" (an `<svg>`, a raw text
    /// element, an element nested in either): its depth in the walk and what its children are
    /// parsed as, innermost last. An element at one more than the last one's depth is its JSX
    /// child.
    open: Vec<(usize, Context)>,
}

impl Nesting {
    /// A native element `tag` opens at `depth` in the walk: one more than the open element
    /// entered last when it is that element's JSX child (in its template; the walk enters no
    /// node between the two), any other depth when it roots a template of its own. `children`
    /// when it has any, `xmlns` whether it has that attribute (asked only of a tag that would
    /// pass).
    pub fn enter(&mut self, tag: &str, depth: usize, children: bool, xmlns: impl FnOnce() -> bool) {
        // The answer stays once found: nothing after it is read.
        if self.found {
            return;
        }
        let context = match self.open.last() {
            Some(&(parent, context)) if parent + 1 == depth => context,
            _ => Context::Html,
        };
        let (kept, inner) = match context {
            Context::Raw(raw) => (
                !tag.eq_ignore_ascii_case(RAW_TEXT[usize::from(raw)]),
                context,
            ),
            Context::Svg => (svg_keeps(tag) && !xmlns(), context),
            Context::Html => self.html(tag, children, xmlns),
        };
        self.found |= !kept;
        if let Some(count) = self.kinds.exact(tag) {
            *count += 1;
        }
        if inner != Context::Html {
            self.open.push((depth, inner));
        }
    }

    /// Whether `tag` is kept where it opens in HTML context, and what its children are parsed
    /// as.
    fn html(&self, tag: &str, children: bool, xmlns: impl FnOnce() -> bool) -> (bool, Context) {
        let kinds = &self.kinds;
        let p_open = kinds.p > 0;
        // One match on the tag as written (a tag with an upper-case letter is none of these,
        // so it is not settled); every HTML tag listed is HTML's alone, never SVG's or
        // MathML's (`xml_wrapper`: tested).
        // The most frequent tags first: a match on strings tries its arms in order.
        let kept = match tag.as_bytes() {
            b"div" => !p_open,
            b"span" => true,
            b"p" => !p_open,
            b"a" => kinds.a == 0,
            b"button" => kinds.button == 0,
            b"li" => !p_open && kinds.li == 0,
            b"input" | b"img" | b"br" => !children,
            // The namespace root: `xmlns` changes nothing in its markup.
            b"svg" => return (true, Context::Svg),
            b"noscript" => return (!xmlns(), Context::Raw(0)),
            b"script" => return (!xmlns(), Context::Raw(1)),
            b"style" => return (!xmlns(), Context::Raw(2)),
            b"area" | b"embed" | b"param" | b"source" | b"track" | b"wbr" => !children,
            b"hr" => !children && !p_open,
            b"address" | b"article" | b"aside" | b"blockquote" | b"details" | b"dialog" | b"dl"
            | b"fieldset" | b"figcaption" | b"figure" | b"footer" | b"header" | b"hgroup"
            | b"listing" | b"main" | b"menu" | b"nav" | b"ol" | b"pre" | b"search" | b"section"
            | b"summary" | b"ul" => !p_open,
            b"h1" | b"h2" | b"h3" | b"h4" | b"h5" | b"h6" => !p_open && kinds.headings == 0,
            b"dd" | b"dt" => !p_open && kinds.dd_dt == 0,
            b"form" => !p_open && kinds.form == 0,
            b"abbr" | b"audio" | b"b" | b"bdi" | b"bdo" | b"canvas" | b"cite" | b"code"
            | b"data" | b"del" | b"dfn" | b"em" | b"i" | b"ins" | b"kbd" | b"label" | b"mark"
            | b"meter" | b"output" | b"picture" | b"progress" | b"q" | b"s" | b"samp" | b"slot"
            | b"small" | b"strong" | b"sub" | b"sup" | b"time" | b"u" | b"var" | b"video" => true,
            // A custom element: any other start tag.
            _ => {
                tag.contains('-')
                    && tag.starts_with(|c: char| c.is_ascii_lowercase())
                    && tag
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            }
        } && !xmlns();
        (kept, Context::Html)
    }

    /// The native element `tag` [`Nesting::enter`]ed last at `depth` and still open closes.
    pub fn leave(&mut self, tag: &str, depth: usize) {
        if self.found {
            return;
        }
        if let Some(count) = self.kinds.exact(tag) {
            *count = count.saturating_sub(1);
        }
        if self.open.last().is_some_and(|&(open, _)| open == depth) {
            self.open.pop();
        }
    }

    /// Whether a template of the elements seen may be one the parser rebuilds.
    pub fn may_restructure(&self) -> bool {
        self.found
    }
}

/// Whether parsing `html` as a `<body>`'s `innerHTML` certainly gives back `html` itself, so
/// [`is_invalid_markup`] needs no parse. `html` is the normalized markup: tags without
/// attributes, `#text` and ` ` for text, and the three placeholder comments.
///
/// Conservative: `true` only for markup the tree builder (WHATWG "in body" and foreign
/// content) inserts token by token, each end tag closing the current node. Every tag with
/// other handling, every token that would close or reopen an element by itself, and anything
/// unexpected answers `false`, and the parse decides. `tests::fast_path_agrees_with_the_parser`
/// checks the claim against html5ever.
fn round_trips(html: &str) -> bool {
    let bytes = html.as_bytes();
    // The open elements (names as written), how many of them are SVG, and how many of each
    // kind.
    let mut open: Vec<&str> = Vec::new();
    let mut svg_depth = 0usize;
    let mut kinds = Kinds::default();
    let mut at = 0;
    while at < bytes.len() {
        let rest = &html[at..];
        if rest.starts_with("#text") {
            at += 5;
            continue;
        }
        if bytes[at] == b' ' {
            at += 1;
            continue;
        }
        if bytes[at] != b'<' {
            return false;
        }
        if let Some(comment) = ["<!---->", "<!--$-->", "<!--/-->"]
            .into_iter()
            .find(|comment| rest.starts_with(comment))
        {
            at += comment.len();
            continue;
        }
        let closing = bytes.get(at + 1) == Some(&b'/');
        let start = at + 1 + usize::from(closing);
        let Some(length) = html[start..].find('>') else {
            return false;
        };
        let name = &html[start..start + length];
        at = start + length + 1;
        if !name.starts_with(|c: char| c.is_ascii_alphabetic())
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
        if closing {
            // Only the current node, closed by its own end tag.
            match open.last() {
                Some(current) if current.eq_ignore_ascii_case(name) => {}
                _ => return false,
            }
            if let Some(count) = kinds.of(name) {
                *count -= 1;
            }
            open.pop();
            // The SVG elements are the top of the stack: the one closed was among them.
            svg_depth = svg_depth.saturating_sub(1);
            continue;
        }
        if svg_depth > 0 {
            // SVG content: every element is SVG and closed by its end tag.
            if is(name, LEAVES_SVG) {
                return false;
            }
            kinds.push(&mut open, name);
            svg_depth += 1;
            continue;
        }
        if name.eq_ignore_ascii_case("svg") {
            kinds.push(&mut open, name);
            svg_depth = 1;
            continue;
        }
        let p_open = kinds.p > 0;
        let ok = if is(name, VOID) {
            true
        } else if is(name, CLOSES_P) || name.eq_ignore_ascii_case("hr") {
            !p_open
        } else if is(name, HEADINGS) {
            !p_open && kinds.headings == 0
        } else if name.eq_ignore_ascii_case("li") {
            !p_open && kinds.li == 0
        } else if is(name, &["dd", "dt"]) {
            !p_open && kinds.dd_dt == 0
        } else if name.eq_ignore_ascii_case("form") {
            !p_open && kinds.form == 0
        } else if is(name, &["a", "button"]) {
            kinds.of(name).is_none_or(|count| *count == 0)
        } else {
            is(name, PLAIN) || name.contains('-')
        };
        if !ok {
            return false;
        }
        if is(name, VOID) || name.eq_ignore_ascii_case("hr") {
            continue;
        }
        kinds.push(&mut open, name);
    }
    open.is_empty()
}

/// Parses `html` as a full document and serializes the shell element (`tag`)
/// back out, wrappers included — the document-context counterpart of
/// `inner_html` for `<html>`/`<head>`/`<body>` roots (#3259).
fn document_shell(html: &str, tag: &str) -> String {
    let dom = parse_document(RcDom::default(), ParseOpts::default()).one(html);

    fn find_element(node: &Handle, tag: &str) -> Option<Handle> {
        node.children.borrow().iter().find_map(|child| {
            if let NodeData::Element { name, .. } = &child.data
                && &*name.local == tag
            {
                return Some(child.clone());
            }
            None
        })
    }

    let Some(html_element) = find_element(&dom.document, "html") else {
        return String::new();
    };
    let shell = if tag == "html" {
        html_element
    } else {
        let Some(element) = find_element(&html_element, tag) else {
            return String::new();
        };
        element
    };

    serialize_tree(shell, TraversalScope::IncludeNode)
}

/// Parses `html` as if assigned to a `<body>` element's `innerHTML` and
/// serializes the result back to a string.
fn inner_html(html: &str) -> String {
    let dom = parse_fragment(
        RcDom::default(),
        ParseOpts::default(),
        QualName::new(None, ns!(html), local_name!("body")),
        Vec::new(),
        false,
    )
    .one(html);

    // The fragment's parsed children live under a synthetic <html> root.
    let document = dom.document;
    let children = document.children.borrow();
    let Some(root) = children.first() else {
        return String::new();
    };

    serialize_tree(root.clone(), TraversalScope::ChildrenOnly(None))
}

fn serialize_tree(root: Handle, traversal_scope: TraversalScope) -> String {
    let mut nodes = vec![root.clone()];
    while let Some(node) = nodes.pop() {
        if let NodeData::Element {
            template_contents, ..
        } = &node.data
            && let Some(contents) = template_contents.borrow().as_ref()
        {
            node.children
                .borrow_mut()
                .clone_from(&contents.children.borrow());
        }
        nodes.extend(node.children.borrow().iter().cloned());
    }

    let mut output = Vec::new();
    let handle = SerializableHandle::from(root);
    if serialize(
        &mut output,
        &handle,
        SerializeOpts {
            traversal_scope,
            ..SerializeOpts::default()
        },
    )
    .is_err()
    {
        return String::new();
    }
    String::from_utf8_lossy(&output).into_owned()
}

/// `^[^<]+` -> `#text`
fn replace_leading_text(html: String) -> String {
    match html.find('<') {
        Some(0) => html,
        Some(position) => format!("#text{}", &html[position..]),
        None if html.is_empty() => html,
        None => "#text".to_string(),
    }
}

/// `[^>]+$` -> `#text`
fn replace_trailing_text(mut html: String) -> String {
    match html.rfind('>') {
        Some(position) if position + 1 < html.len() => {
            html.truncate(position + 1);
            html.push_str("#text");
            html
        }
        Some(_) => html,
        None if html.is_empty() => html,
        None => "#text".to_string(),
    }
}

/// `>[^<]+<` -> `>#text<`, or `> <` for a whitespace-only run (global)
fn replace_inner_text(html: &str) -> String {
    let bytes = html.as_bytes();
    let mut output = String::with_capacity(html.len());
    let mut cursor = 0;
    while let Some(offset) = html[cursor..].find('>') {
        let start = cursor + offset + 1;
        output.push_str(&html[cursor..start]);
        match html[start..].find('<') {
            Some(0) => cursor = start,
            Some(gap) => {
                let whitespace = bytes[start..start + gap]
                    .iter()
                    .all(|byte| b"\t\n\x0C\r ".contains(byte));
                output.push_str(if whitespace { " " } else { "#text" });
                cursor = start + gap;
            }
            None => {
                // No closing `<`: the trailing-text pass already handled it.
                cursor = start;
            }
        }
        debug_assert!(cursor <= bytes.len());
    }
    output.push_str(&html[cursor..]);
    output
}

/// `&lt;([^>]+)>` -> `&lt;$1&gt;` (global)
fn fix_lt_escapes(html: &str) -> String {
    let mut output = String::with_capacity(html.len());
    let mut cursor = 0;
    while let Some(offset) = html[cursor..].find("&lt;") {
        let entity_end = cursor + offset + 4;
        output.push_str(&html[cursor..entity_end]);
        match html[entity_end..].find('>') {
            // `[^>]+` needs at least one char between the entity and `>`.
            Some(gap) if gap > 0 => {
                output.push_str(&html[entity_end..entity_end + gap]);
                output.push_str("&gt;");
                cursor = entity_end + gap + 1;
            }
            _ => cursor = entity_end,
        }
    }
    output.push_str(&html[cursor..]);
    output
}

#[cfg(test)]
mod tests {
    use super::{decided_attributes, is_invalid_markup, markup_error};

    /// The attributes that decide a parse, read as the tokenizer reads a template's or the
    /// server's open tag: quoted or not, without spacing, names case-folded, the first of a
    /// duplicate kept.
    #[test]
    fn decided_attributes_as_the_tokenizer_reads_them() {
        let html = " encoding=\"text/html\"";
        for (tag, attributes, decided) in [
            ("annotation-xml", " encoding=\"text/html\"", html),
            ("annotation-xml", " Encoding=TEXT/HTML", html),
            ("annotation-xml", " class=a encoding=text/html", html),
            ("annotation-xml", " class=\"a\"encoding=\"text/html\"", html),
            (
                "annotation-xml",
                " encoding='Application/XHTML+XML'",
                " encoding=\"application/xhtml+xml\"",
            ),
            (
                "annotation-xml",
                " encoding=text/plain encoding=text/html",
                "",
            ),
            ("annotation-xml", " encoding=\" text/html\"", ""),
            ("annotation-xml", " data-encoding=text/html", ""),
            ("annotation-xml", "", ""),
            ("font", " color=red", " color=\"\""),
            ("font", " FACE", " color=\"\""),
            ("font", " size=\"\"", " color=\"\""),
            ("font", " class=x", ""),
            ("input", " type=hidden", " type=\"hidden\""),
            ("input", " TYPE=\"Hidden\"/", " type=\"hidden\""),
            ("input", " type=text", ""),
            ("div", " encoding=text/html", ""),
        ] {
            assert_eq!(
                decided_attributes(tag, attributes),
                decided,
                "<{tag}{attributes}>"
            );
        }
    }
    use solid_kernel::Span;

    // Document shells validate in the document context (#3259): a
    // well-formed shell passes, and only markup a browser would actually
    // rebuild still fails — mirroring the Babel plugin's
    // `validate-document-shell.spec.js`.

    #[test]
    fn well_formed_html_shell_passes() {
        assert!(
            is_invalid_markup(
                "<html><head><title>App</title></head><body><div>App</div></body></html>"
            )
            .is_none()
        );
    }

    #[test]
    fn head_and_body_roots_pass() {
        assert!(is_invalid_markup("<head><title>App</title></head>").is_none());
        assert!(is_invalid_markup("<body><div>App</div></body>").is_none());
    }

    #[test]
    fn shell_missing_head_fails() {
        assert!(is_invalid_markup("<html><body><div>App</div></body></html>").is_some());
    }

    #[test]
    fn flow_content_in_head_fails() {
        assert!(
            is_invalid_markup("<html><head><div>oops</div></head><body>App</body></html>")
                .is_some()
        );
    }

    #[test]
    fn p_split_inside_shell_body_fails() {
        assert!(
            is_invalid_markup(
                "<html><head><title>App</title></head><body><p>a<div>b</div></p></body></html>"
            )
            .is_some()
        );
    }

    #[test]
    fn ordinary_markup_still_validates_in_body_context() {
        assert!(is_invalid_markup("<div><span>#text</span></div>").is_none());
        assert!(is_invalid_markup("<p>a<div>b</div></p>").is_some());
    }

    #[test]
    fn the_error_locates_the_root_with_utf16_columns_from_one() {
        let source = "ab\né🚀<p><div></div></p>";
        let error = markup_error(source, Span::new(9, 27), "<p><div></div></p>").unwrap();
        assert!(error.message.contains("(2:4)"), "{}", error.message);
        assert!(markup_error(source, Span::new(9, 27), "<p></p>").is_none());
    }

    /// `round_trips` claims markup round-trips only where html5ever agrees: random tag trees
    /// over the elements it accepts and the ones it must leave to the parser, well and badly
    /// formed.
    #[test]
    fn fast_path_agrees_with_the_parser() {
        const TAGS: &[&str] = &[
            "div",
            "span",
            "p",
            "ul",
            "ol",
            "li",
            "dl",
            "dd",
            "dt",
            "a",
            "b",
            "i",
            "em",
            "strong",
            "button",
            "form",
            "h1",
            "h2",
            "section",
            "label",
            "input",
            "br",
            "hr",
            "img",
            "svg",
            "path",
            "g",
            "circle",
            "foreignObject",
            "desc",
            "title",
            "table",
            "tr",
            "td",
            "tbody",
            "select",
            "option",
            "template",
            "textarea",
            "pre",
            "nobr",
            "font",
            "code",
            "math",
            "my-el",
            "x-y",
            "iframe",
            "object",
            "small",
            "u",
            "s",
            "sub",
            "video",
            "source",
            "nav",
            "header",
            "details",
            "summary",
            "head",
            "body",
            "html",
            "image",
            "col",
            "caption",
            "script",
            "style",
            "rt",
            "ruby",
            "menu",
            "main",
            "figure",
            "picture",
            "dialog",
            "search",
            "li",
        ];
        // Mostly what the fast path accepts, with the tags whose nesting it must refuse: deep
        // trees it decides.
        const NEAR: &[&str] = &[
            "div", "span", "p", "ul", "li", "dd", "dt", "a", "b", "i", "button", "form", "h1",
            "h2", "label", "input", "br", "hr", "svg", "path", "g", "my-el", "section", "code",
            "small", "nav", "summary", "em",
        ];
        const VOID: &[&str] = &[
            "area", "br", "embed", "img", "input", "param", "source", "track", "wbr", "hr", "col",
            "image",
        ];
        struct Rng(u64);
        impl Rng {
            fn next(&mut self, n: usize) -> usize {
                self.0 ^= self.0 << 13;
                self.0 ^= self.0 >> 7;
                self.0 ^= self.0 << 17;
                (self.0 % n as u64) as usize
            }
        }
        fn tree(rng: &mut Rng, tags: &[&str], depth: usize, in_svg: bool, out: &mut String) {
            match rng.next(10) {
                0 => out.push_str("#text"),
                1 => out.push(' '),
                2 => out.push_str(["<!---->", "<!--$-->", "<!--/-->"][rng.next(3)]),
                _ => {
                    let tag = tags[rng.next(tags.len())];
                    let tag = if rng.next(20) == 0 {
                        tag.to_uppercase()
                    } else {
                        tag.to_owned()
                    };
                    let svg = in_svg || tag.eq_ignore_ascii_case("svg");
                    out.push_str(&format!("<{tag}>"));
                    let void = !svg && VOID.iter().any(|v| tag.eq_ignore_ascii_case(v));
                    if void && rng.next(10) != 0 {
                        return;
                    }
                    if depth > 0 {
                        for _ in 0..rng.next(4) {
                            tree(rng, tags, depth - 1, svg, out);
                        }
                    }
                    // Sometimes an end tag goes missing.
                    if rng.next(25) != 0 {
                        out.push_str(&format!("</{tag}>"));
                    }
                }
            }
        }
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let (mut claimed, mut cases) = (0, 0);
        while cases < 40_000 {
            let mut html = String::new();
            let (tags, depth) = if cases % 2 == 0 { (TAGS, 4) } else { (NEAR, 6) };
            for _ in 0..1 + rng.next(2) {
                tree(&mut rng, tags, depth, false, &mut html);
            }
            cases += 1;
            if super::round_trips(&html) {
                claimed += 1;
                if let Some(invalid) = super::reparse(html.clone()) {
                    panic!(
                        "round_trips({html:?}), but the parser gives {:?}",
                        invalid.browser
                    );
                }
            }
        }
        // The fast path must decide a real share, or this checks nothing.
        assert!(claimed > cases / 20, "{claimed} of {cases}");
    }
    /// `svg_keeps`'s match is `LEAVES_SVG`, `script`, `style` and the void names.
    #[test]
    fn svg_keeps_is_the_lists() {
        let refused = |tag: &str| {
            super::is(tag, super::LEAVES_SVG)
                || super::is(tag, &["script", "style"])
                || crate::is_void_element(tag)
        };
        let mut tags: Vec<String> = super::LEAVES_SVG
            .iter()
            .chain(super::VOID)
            .chain(&[
                "base",
                "col",
                "link",
                "meta",
                "script",
                "style",
                "foreignObject",
            ])
            .chain(&[
                "path", "g", "circle", "rect", "line", "polyline", "polygon", "ellipse",
            ])
            .chain(&[
                "defs", "use", "stop", "text", "tspan", "symbol", "mask", "filter",
            ])
            .chain(&["clipPath", "linearGradient", "a", "image", "feBlend", "x-y"])
            .map(|tag| (*tag).to_owned())
            .collect();
        tags.extend(tags.clone().iter().map(|tag| tag.to_ascii_uppercase()));
        for tag in &tags {
            assert_eq!(super::svg_keeps(tag), !refused(tag), "{tag}");
        }
    }

    /// `Nesting::enter`'s match holds exactly the tags of `round_trips`' lists, none of them an
    /// SVG or MathML element (a template rooted at one is parsed in a wrapper).
    #[test]
    fn nesting_reads_the_fast_paths_tags() {
        for tag in super::CLOSES_P
            .iter()
            .chain(super::HEADINGS)
            .chain(super::VOID)
            .chain(super::PLAIN)
            .chain(&["hr", "li", "dd", "dt", "form", "a", "button"])
        {
            assert_eq!(crate::xml_wrapper(tag, None), None, "{tag}");
            let mut nesting = super::Nesting::default();
            nesting.enter(tag, 0, false, || false);
            assert!(!nesting.may_restructure(), "{tag}");
        }
        for tag in [
            "path", "table", "select", "textarea", "title", "html", "Div", "x:y",
        ] {
            let mut nesting = super::Nesting::default();
            nesting.enter(tag, 0, false, || false);
            assert!(nesting.may_restructure(), "{tag}");
        }
    }

    /// `Nesting` over a tree's elements as JSX writes them (every element closed, its children
    /// between), the tree printed as a template's validated markup is: where it says nothing
    /// may restructure, the parser keeps the markup.
    #[test]
    fn nesting_is_a_superset_of_what_the_parser_rebuilds() {
        const TAGS: &[&str] = &[
            "div",
            "span",
            "p",
            "ul",
            "ol",
            "li",
            "dl",
            "dd",
            "dt",
            "a",
            "b",
            "i",
            "em",
            "button",
            "form",
            "h1",
            "h2",
            "h3",
            "section",
            "label",
            "input",
            "br",
            "hr",
            "img",
            "svg",
            "path",
            "g",
            "table",
            "tr",
            "td",
            "select",
            "option",
            "textarea",
            "title",
            "my-el",
            "nav",
            "header",
            "summary",
            "details",
            "small",
            "code",
            "pre",
            "main",
            "article",
            "address",
            "blockquote",
            "video",
            "source",
            "wbr",
            "q",
            "time",
            "listing",
            "noscript",
            "script",
            "style",
            "g",
            "rect",
            "circle",
            "text",
            "defs",
            "clipPath",
            "foreignObject",
            "desc",
            "font",
            "math",
            "base",
            "link",
            "meta",
            "col",
        ];
        const VOID: &[&str] = &[
            "area", "br", "embed", "img", "input", "param", "source", "track", "wbr", "hr", "base",
            "link", "meta", "col",
        ];
        struct Rng(u64);
        impl Rng {
            fn next(&mut self, n: usize) -> usize {
                self.0 ^= self.0 << 13;
                self.0 ^= self.0 >> 7;
                self.0 ^= self.0 << 17;
                (self.0 % n as u64) as usize
            }
        }
        /// A child at depth `at`: text, a placeholder, an element of the template, or one
        /// rooting a template of its own (an insert's), whose markup goes to `templates`.
        fn tree(
            rng: &mut Rng,
            depth: usize,
            at: usize,
            nesting: &mut super::Nesting,
            out: &mut String,
            templates: &mut Vec<String>,
        ) {
            match rng.next(9) {
                0 => out.push_str("#text"),
                1 => out.push_str(["<!>", "<!$>", "<!/>"][rng.next(3)]),
                2 if depth > 0 => {
                    let mut root = String::new();
                    // Two levels down: an insert's expression lies between.
                    tree(rng, depth - 1, at + 1, nesting, &mut root, templates);
                    templates.push(root);
                    out.push_str("<!>");
                }
                _ => {
                    let tag = TAGS[rng.next(TAGS.len())];
                    let void = VOID.contains(&tag);
                    let children = if depth == 0 || (void && rng.next(8) != 0) {
                        0
                    } else {
                        rng.next(4)
                    };
                    nesting.enter(tag, at, children > 0, || false);
                    out.push_str(&format!("<{tag}>"));
                    for _ in 0..children {
                        tree(rng, depth - 1, at + 1, nesting, out, templates);
                    }
                    if !void || children > 0 {
                        out.push_str(&format!("</{tag}>"));
                    }
                    nesting.leave(tag, at);
                }
            }
        }
        let (mut claimed, mut cases) = (0, 0);
        for seed in [
            0x2545_F491_4F6C_DD1D,
            0x9E37_79B9_7F4A_7C15,
            0xD1B5_4A32_D192_ED03,
        ] {
            let mut rng = Rng(seed);
            for _ in 0..40_000 {
                let mut nesting = super::Nesting::default();
                let mut templates = Vec::new();
                let mut html = String::new();
                tree(&mut rng, 5, 0, &mut nesting, &mut html, &mut templates);
                templates.push(html);
                cases += 1;
                if !nesting.may_restructure() {
                    claimed += 1;
                    for html in &templates {
                        if let Some(invalid) = super::is_invalid_markup(html) {
                            panic!(
                                "Nesting keeps {html:?} (of {templates:?}), but the parser gives {:?}",
                                invalid.browser
                            );
                        }
                    }
                }
            }
        }
        assert!(claimed > cases / 10, "{claimed} of {cases}");
    }
}

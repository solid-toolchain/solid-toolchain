//! The namespace the HTML parser gives an element (HTML Standard, "tree construction": foreign
//! content, its breakout start tags and integration points), from its tag and its parent's.
//!
//! - [`root_namespace`]: a DOM template's root, parsed inside the template's wrapper
//!   ([`crate::xml_wrapper`]).
//! - [`child_namespace`]: a start tag written directly inside a parent element whose namespace
//!   is known, or not ([`None`]: a root whose markup a caller writes into an element this
//!   module does not see, as the server's markup is), and whether a `select` may be open
//!   around the parent.
//!
//! An answer is `None` where the tag and the parent do not decide it: the tag's attributes do
//! (`font` in foreign content, children of MathML's `annotation-xml`), or the parser makes no
//! element of the start tag there (inside an HTML `textarea`, `script`, `style`, `title`,
//! `select`, `noscript`, ...; an `option` or an `optgroup` where a `select` may be open; an
//! `option` or `optgroup` start tag directly in an `option`, which closes it; a `form` inside a
//! `form`, which the caller tracks).

/// The namespace an element is parsed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Namespace {
    Html,
    Svg,
    MathMl,
}

/// The namespace of a DOM template's root element `tag` (its static `xmlns` value, if any): what
/// the template is parsed in ([`crate::xml_wrapper`]), `svg` and `math` themselves included.
pub fn root_namespace(tag: &str, xmlns: Option<&str>) -> Namespace {
    match crate::xml_wrapper(tag, xmlns) {
        Some("svg") => Namespace::Svg,
        Some(_) => Namespace::MathMl,
        None if tag.eq_ignore_ascii_case("svg") => Namespace::Svg,
        None if tag.eq_ignore_ascii_case("math") => Namespace::MathMl,
        None => Namespace::Html,
    }
}

/// Start tags that leave foreign content for HTML (`font` only with `color`, `face` or `size`:
/// undecided here).
const BREAKOUT: &[&str] = &[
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
    "strike",
    "strong",
    "sub",
    "sup",
    "table",
    "tt",
    "u",
    "ul",
    "var",
];

/// HTML elements whose content the parser reads as text (raw text and escapable raw text,
/// `noscript` with scripting enabled, `plaintext`), or whose children it drops unless they are
/// options (`select`): a start tag written inside one makes no element, or not reliably.
const NO_ELEMENT_CHILDREN: &[&str] = &[
    "iframe",
    "noembed",
    "noframes",
    "noscript",
    "plaintext",
    "script",
    "select",
    "style",
    "textarea",
    "title",
    "xmp",
];

/// The `select`'s own children (`option`, `optgroup`), which keep their children only where no
/// `select` is open around them (see [`select_drops`]).
const SELECT_FAMILY: &[&str] = &["option", "optgroup"];

/// Start tags that "generate implied end tags" with a `ruby` in scope (`rb`, `rtc`; `rp`, `rt`
/// all but an `rtc`), which pops an `option` or `optgroup` that is the current node, and are
/// then inserted where the pops leave off (`<ruby><option><rt>`: the `rt` is the option's
/// sibling), where any other element stays the parent (`<ruby><span><rt>`).
const RUBY_PARTS: &[&str] = &["rb", "rp", "rt", "rtc"];

fn one_of(name: &str, list: &[&str]) -> bool {
    list.iter().any(|item| name.eq_ignore_ascii_case(item))
}

/// Whether the start tag `tag` leaves foreign content for HTML wherever it is written (the
/// tree builder's breakout list; not `font`, which its attributes decide).
pub fn breaks_out(tag: &str) -> bool {
    one_of(tag, BREAKOUT)
}

/// Whether the HTML parser may make no element of a start tag `tag` written directly inside an
/// HTML `parent_tag` of the select's family (`option`, `optgroup`), as far as that family
/// decides it; `select_open`: a `select` may be open around the parent.
///
/// - Where a `select` may be open, the parsers do not agree: the customizable select's parser
///   (the HTML Standard since 2025, Chromium) keeps an option's elements, the older "in
///   select" insertion mode (parse5, html5ever, engines without it) ignores every start tag
///   but `option`, `optgroup`, `hr`, `script`, `template` (and closes the `select` at
///   `input`, `textarea`, `select`).
/// - Where none is: "in body", an `option` or `optgroup` is an ordinary element (no special
///   category, no scope), so its children are kept as any element's, except that an `option`
///   or `optgroup` start tag pops an `option` that is the current node: written directly in
///   an `option`, such a tag closes it (its element is made, as the option's sibling). Every
///   other rule that pops an `option` (generate implied end tags: an `li`, `dd`, `dt`, a
///   `button`, `rb`, `rt`, `rp`, `rtc`, a block closing a `p`) pops any other element the
///   same way, and makes the tag's element all the same; the standard's other changes for
///   the customizable select (`hr`, `input`, `select`, `option`, `optgroup`) apply only with a
///   `select` in scope. But the ruby parts' ([`RUBY_PARTS`]) pop only the elements implied end
///   tags pop, an `option` and an `optgroup` among them, and then insert the tag's element
///   where they stop: not as the `option`'s or `optgroup`'s child where a `ruby` is in scope.
fn select_drops(parent_tag: &str, tag: &str, select_open: bool) -> bool {
    one_of(parent_tag, SELECT_FAMILY)
        && (select_open
            || one_of(tag, RUBY_PARTS)
            || (parent_tag.eq_ignore_ascii_case("option") && one_of(tag, SELECT_FAMILY)))
}

/// The namespace the HTML parser gives a start tag `tag` written directly inside an element
/// `parent_tag` of namespace `parent`, where `select_open` says a `select` may be open around
/// the parent (an ancestor in the same markup, or a caller's around a root); `None` when it is
/// not decided that way (see the module documentation). With `parent` unknown (`None`), only a
/// breakout tag is decided (HTML in any namespace), unless `parent_tag` may be an HTML element
/// that makes no element of its children.
pub fn child_namespace(
    parent: Option<Namespace>,
    parent_tag: &str,
    tag: &str,
    select_open: bool,
) -> Option<Namespace> {
    let html_rules = || {
        if tag.eq_ignore_ascii_case("svg") {
            Namespace::Svg
        } else if tag.eq_ignore_ascii_case("math") {
            Namespace::MathMl
        } else {
            Namespace::Html
        }
    };
    match parent {
        None => (!one_of(parent_tag, NO_ELEMENT_CHILDREN)
            && !select_drops(parent_tag, tag, select_open)
            && breaks_out(tag))
        .then_some(Namespace::Html),
        Some(Namespace::Html) => (!one_of(parent_tag, NO_ELEMENT_CHILDREN)
            && !select_drops(parent_tag, tag, select_open))
        .then(html_rules),
        Some(Namespace::Svg) => {
            if one_of(parent_tag, &["foreignObject", "desc", "title"]) {
                Some(html_rules())
            } else if tag.eq_ignore_ascii_case("font") {
                None
            } else if breaks_out(tag) {
                Some(Namespace::Html)
            } else {
                Some(Namespace::Svg)
            }
        }
        Some(Namespace::MathMl) => {
            if one_of(parent_tag, &["mi", "mo", "mn", "ms", "mtext"])
                && !one_of(tag, &["mglyph", "malignmark"])
            {
                Some(html_rules())
            } else if parent_tag.eq_ignore_ascii_case("annotation-xml")
                || tag.eq_ignore_ascii_case("font")
            {
                None
            } else if breaks_out(tag) {
                Some(Namespace::Html)
            } else {
                Some(Namespace::MathMl)
            }
        }
    }
}

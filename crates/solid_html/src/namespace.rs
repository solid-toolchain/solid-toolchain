//! The namespace the HTML parser gives an element (HTML Standard, "tree construction": foreign
//! content, its breakout start tags and integration points), from its tag and its parent's.
//!
//! - [`root_namespace`]: a DOM template's root, parsed inside the template's wrapper
//!   ([`crate::xml_wrapper`]).
//! - [`child_namespace`]: a start tag written directly inside a parent element whose namespace
//!   is known, or not ([`None`]: a root whose markup a caller writes into an element this
//!   module does not see, as the server's markup is).
//!
//! An answer is `None` where the tag and the parent do not decide it: the tag's attributes do
//! (`font` in foreign content, children of MathML's `annotation-xml`), or the parser makes no
//! element of the start tag there (inside an HTML `textarea`, `script`, `style`, `title`,
//! `select`, `option`, `noscript`, ...; a `form` inside a `form`, which the caller tracks).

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
        None if tag == "svg" => Namespace::Svg,
        None if tag == "math" => Namespace::MathMl,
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
/// options (`select`, `option`, `optgroup`): a start tag written inside one makes no element,
/// or not reliably.
const NO_ELEMENT_CHILDREN: &[&str] = &[
    "iframe",
    "noembed",
    "noframes",
    "noscript",
    "optgroup",
    "option",
    "plaintext",
    "script",
    "select",
    "style",
    "textarea",
    "title",
    "xmp",
];

fn one_of(name: &str, list: &[&str]) -> bool {
    list.iter().any(|item| name.eq_ignore_ascii_case(item))
}

/// Whether the start tag `tag` leaves foreign content for HTML wherever it is written (the
/// tree builder's breakout list; not `font`, which its attributes decide).
pub fn breaks_out(tag: &str) -> bool {
    one_of(tag, BREAKOUT)
}

/// The namespace the HTML parser gives a start tag `tag` written directly inside an element
/// `parent_tag` of namespace `parent`; `None` when it is not decided that way (see the module
/// documentation). With `parent` unknown (`None`), only a breakout tag is decided (HTML in any
/// namespace), unless `parent_tag` may be an HTML element that makes no element of its
/// children.
pub fn child_namespace(
    parent: Option<Namespace>,
    parent_tag: &str,
    tag: &str,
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
        None => {
            (!one_of(parent_tag, NO_ELEMENT_CHILDREN) && breaks_out(tag)).then_some(Namespace::Html)
        }
        Some(Namespace::Html) => (!one_of(parent_tag, NO_ELEMENT_CHILDREN)).then(html_rules),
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

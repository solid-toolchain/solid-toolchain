//! HTML knowledge shared by the output modes that write markup as strings (the DOM's cloned
//! templates, the server's rendered strings) and by the plan: which elements are void or
//! namespaced, which DOM properties hold state, how text and attribute values are escaped, and
//! whether a browser would parse a template as written.
//!
//! Nothing here reads the syntax tree: each function takes the names and values it decides on.

pub mod content;
pub mod namespace;
pub mod page;
mod properties;
pub mod url;
pub mod validate;

pub use properties::{
    Literal, NamedAttribute, State, dedupe, dom_with_state, special_case_properties,
    stateful_beside_default,
};

/// An HTML element with no content or closing tag.
pub fn is_void_element(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Properties that hold an element's content: never template attributes.
pub fn is_child_property(name: &str) -> bool {
    matches!(name, "innerHTML" | "textContent" | "innerText" | "children")
}

/// SVG element names, as the runtime's `SVGElements` set (`a`, `script`, `style` and `title`
/// left out as ambiguous with HTML).
const SVG_ELEMENTS: &[&str] = &[
    "altGlyph",
    "altGlyphDef",
    "altGlyphItem",
    "animate",
    "animateColor",
    "animateMotion",
    "animateTransform",
    "circle",
    "clipPath",
    "color-profile",
    "cursor",
    "defs",
    "desc",
    "ellipse",
    "feBlend",
    "feColorMatrix",
    "feComponentTransfer",
    "feComposite",
    "feConvolveMatrix",
    "feDiffuseLighting",
    "feDisplacementMap",
    "feDistantLight",
    "feDropShadow",
    "feFlood",
    "feFuncA",
    "feFuncB",
    "feFuncG",
    "feFuncR",
    "feGaussianBlur",
    "feImage",
    "feMerge",
    "feMergeNode",
    "feMorphology",
    "feOffset",
    "fePointLight",
    "feSpecularLighting",
    "feSpotLight",
    "feTile",
    "feTurbulence",
    "filter",
    "font",
    "font-face",
    "font-face-format",
    "font-face-name",
    "font-face-src",
    "font-face-uri",
    "foreignObject",
    "g",
    "glyph",
    "glyphRef",
    "hkern",
    "image",
    "line",
    "linearGradient",
    "marker",
    "mask",
    "metadata",
    "missing-glyph",
    "mpath",
    "path",
    "pattern",
    "polygon",
    "polyline",
    "radialGradient",
    "rect",
    "set",
    "stop",
    "svg",
    "switch",
    "symbol",
    "text",
    "textPath",
    "tref",
    "tspan",
    "use",
    "view",
    "vkern",
];

const MATHML_ELEMENTS: &[&str] = &[
    "annotation",
    "annotation-xml",
    "maction",
    "math",
    "menclose",
    "merror",
    "mfenced",
    "mfrac",
    "mi",
    "mmultiscripts",
    "mn",
    "mo",
    "mover",
    "mpadded",
    "mphantom",
    "mprescripts",
    "mroot",
    "mrow",
    "ms",
    "mspace",
    "msqrt",
    "mstyle",
    "msub",
    "msubsup",
    "msup",
    "mtable",
    "mtd",
    "mtext",
    "mtr",
    "munder",
    "munderover",
    "semantics",
];

/// HTML element names a browser's parser and `document.createElement` know (the HTML
/// standard's element index, with the obsolete names browsers still map to an interface other
/// than `HTMLUnknownElement`). A lower-case name without a dash outside this list, SVG's and
/// MathML's is an `HTMLUnknownElement` in a DOM build: in JSX, most likely a universal
/// renderer's element (`mesh`, `box`, `view`).
const HTML_ELEMENTS: &[&str] = &[
    "a",
    "abbr",
    "acronym",
    "address",
    "applet",
    "area",
    "article",
    "aside",
    "audio",
    "b",
    "base",
    "basefont",
    "bdi",
    "bdo",
    "bgsound",
    "big",
    "blink",
    "blockquote",
    "body",
    "br",
    "button",
    "canvas",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "colgroup",
    "data",
    "datalist",
    "dd",
    "del",
    "details",
    "dfn",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "em",
    "embed",
    "fieldset",
    "figcaption",
    "figure",
    "font",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hgroup",
    "hr",
    "html",
    "i",
    "iframe",
    "image",
    "img",
    "input",
    "ins",
    "isindex",
    "kbd",
    "keygen",
    "label",
    "legend",
    "li",
    "link",
    "listing",
    "main",
    "map",
    "mark",
    "marquee",
    "menu",
    "menuitem",
    "meta",
    "meter",
    "multicol",
    "nav",
    "nextid",
    "nobr",
    "noembed",
    "noframes",
    "noscript",
    "object",
    "ol",
    "optgroup",
    "option",
    "output",
    "p",
    "param",
    "picture",
    "plaintext",
    "pre",
    "progress",
    "q",
    "rb",
    "rp",
    "rt",
    "rtc",
    "ruby",
    "s",
    "samp",
    "script",
    "search",
    "section",
    "select",
    "selectedcontent",
    "slot",
    "small",
    "source",
    "spacer",
    "span",
    "strike",
    "strong",
    "style",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "template",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "time",
    "title",
    "tr",
    "track",
    "tt",
    "u",
    "ul",
    "var",
    "video",
    "wbr",
    "xmp",
];

/// Whether `name` is an HTML element name ([`HTML_ELEMENTS`]), as written (lower case).
pub fn is_html_element(name: &str) -> bool {
    HTML_ELEMENTS.contains(&name)
}

/// Whether `name` names an HTML, SVG or MathML element (SVG's as written: `clipPath`).
pub fn is_known_element(name: &str) -> bool {
    is_html_element(name) || is_svg_element(name) || is_mathml_element(name)
}

pub fn is_svg_element(name: &str) -> bool {
    SVG_ELEMENTS.contains(&name)
}

pub fn is_mathml_element(name: &str) -> bool {
    MATHML_ELEMENTS.contains(&name)
}

/// The element a template rooted at `tag` is parsed inside (`svg` or `math`): an SVG or MathML
/// element other than the namespace roots themselves, by its name or its `xmlns` attribute.
pub fn xml_wrapper(tag: &str, xmlns: Option<&str>) -> Option<&'static str> {
    if tag == "svg" || tag == "math" {
        return None;
    }
    if is_svg_element(tag) || xmlns == Some("http://www.w3.org/2000/svg") {
        return Some("svg");
    }
    if is_mathml_element(tag) || xmlns == Some("http://www.w3.org/1998/Math/MathML") {
        return Some("math");
    }
    None
}

/// A folded value is plain text: `&` and `<` are escaped.
pub fn escape_text_value(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;")
}

/// Attribute values escape `&`, `"` and `<`.
pub fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

/// `class` and `style` values collapse whitespace, and styles drop the space after `;` and `:`.
pub fn normalize_attribute_value(name: &str, value: &str) -> String {
    if name != "style" && name != "class" {
        return value.to_owned();
    }
    // Already normal (the common case): ASCII with no white space but single spaces, and for a
    // style no space after `;` or `:`. The loop below would copy it unchanged.
    let bytes = value.as_bytes();
    if value.is_ascii()
        && !bytes.iter().enumerate().any(|(index, &byte)| {
            matches!(byte, b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
                || (byte == b' '
                    && index > 0
                    && (bytes[index - 1] == b' '
                        || (name == "style" && matches!(bytes[index - 1], b';' | b':'))))
        })
    {
        return value.to_owned();
    }
    let mut normalized = String::with_capacity(value.len());
    let mut previous_was_whitespace = false;
    for character in value.chars().filter(|c| *c != '\r') {
        if character.is_whitespace() {
            if !previous_was_whitespace {
                normalized.push(' ');
                previous_was_whitespace = true;
            }
        } else {
            normalized.push(character);
            previous_was_whitespace = false;
        }
    }
    if name == "style" {
        normalized.replace("; ", ";").replace(": ", ":")
    } else {
        normalized
    }
}

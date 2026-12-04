//! URLs in markup: which attributes of which elements hold one URL, and whether a string is a
//! `javascript:` URL as a browser parses it.
//!
//! - [`is_javascript_url`] and [`scheme_prefix`]: the WHATWG URL parser's scheme, exactly
//!   (leading C0 controls and spaces stripped, ASCII tabs and newlines removed anywhere, the
//!   scheme compared ASCII case-insensitively), of a whole string or of a known start;
//!   [`markup_value`]: what the HTML parser makes of a value written in markup first (U+0000 is
//!   U+FFFD there).
//! - [`url_attribute`] and [`url_property`]: the content attributes and the IDL properties that
//!   hold one URL (HTML's attributes reflected as a URL, SVG's `href`/`xlink:href`), by element
//!   and namespace ([`crate::namespace`]); [`typed_url_attribute`]: the spellings Solid's JSX
//!   types declare as a string; [`runs_url`]: where following the URL runs it.

use crate::namespace::Namespace;

/// Whether `value` parses as a URL whose scheme is `javascript` (WHATWG URL Standard, basic URL
/// parser): leading C0 controls and spaces are stripped, ASCII tab and newline removed
/// anywhere, then the scheme is an ASCII letter followed by letters, digits, `+`, `-` or `.`
/// up to the first `:`, compared ASCII case-insensitively. Anything else (no `:`, another
/// character before it) is a relative URL, never a `javascript:` one.
pub fn is_javascript_url(value: &str) -> bool {
    scheme_prefix(value) == Prefix::JavaScript
}

/// The value an attribute written in markup gets from the HTML parser: U+0000 becomes U+FFFD
/// (the tokenizer's replacement in attribute values; carriage returns become line feeds, which
/// no scheme decision sees). Markup reaches the element through a parse: the DOM output's
/// template, the server's HTML.
pub fn markup_value(value: &str) -> std::borrow::Cow<'_, str> {
    if value.contains('\0') {
        std::borrow::Cow::Owned(value.replace('\0', "\u{FFFD}"))
    } else {
        std::borrow::Cow::Borrowed(value)
    }
}

/// What a string's start decides about every string that starts with it, as a URL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prefix {
    /// Any string starting with it is a `javascript:` URL.
    JavaScript,
    /// No string starting with it is one.
    Other,
    /// Undecided: the scheme is not over yet (`"java"`, `" "`, the empty string).
    Open,
}

/// What the start `prefix` of a string decides about its scheme ([`Prefix`]): with the rest of
/// the string unknown, a prefix whose scheme is complete (`"javascript:"` then anything) is
/// decided, one still inside the leading spaces or the scheme's letters is not. Linear in the
/// prefix, and it stops at the first `:` or the first character no scheme holds.
pub fn scheme_prefix(prefix: &str) -> Prefix {
    const SCHEME: &[u8] = b"javascript";
    let mut matched = 0;
    // `false` while still in the leading C0 controls and spaces.
    let mut started = false;
    let mut scheme_ok = true;
    for byte in prefix.bytes() {
        if !started {
            if byte <= 0x20 {
                continue;
            }
            started = true;
        }
        if matches!(byte, b'\t' | b'\n' | b'\r') {
            continue;
        }
        if byte == b':' {
            return if scheme_ok && matched == SCHEME.len() {
                Prefix::JavaScript
            } else {
                // `:` first (no scheme), or another scheme.
                Prefix::Other
            };
        }
        let scheme_char = if matched == 0 {
            byte.is_ascii_alphabetic()
        } else {
            byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.')
        };
        if !scheme_char {
            // Not a scheme: a relative URL.
            return Prefix::Other;
        }
        if scheme_ok && SCHEME.get(matched) == Some(&byte.to_ascii_lowercase()) {
            matched += 1;
        } else {
            // Still a scheme, another one: whatever follows, not `javascript`.
            scheme_ok = false;
            matched += 1;
        }
    }
    if started && !scheme_ok {
        Prefix::Other
    } else {
        Prefix::Open
    }
}

/// Whether the HTML start tag `tag` makes the element `element` (lowercase): names are ASCII
/// case-insensitive, and the parser reads an `image` start tag as `img`.
fn is_html_element(tag: &str, element: &str) -> bool {
    tag.eq_ignore_ascii_case(element) || (element == "img" && tag.eq_ignore_ascii_case("image"))
}

/// HTML's content attributes that hold one URL (reflected as a URL by the element's IDL
/// attribute), by element, with the IDL name: lowercase attribute, property as spelled.
const HTML_URLS: &[(&str, &[(&str, &str)])] = &[
    ("a", &[("href", "href")]),
    ("area", &[("href", "href")]),
    ("audio", &[("src", "src")]),
    ("base", &[("href", "href")]),
    ("blockquote", &[("cite", "cite")]),
    ("button", &[("formaction", "formAction")]),
    ("del", &[("cite", "cite")]),
    ("embed", &[("src", "src")]),
    ("form", &[("action", "action")]),
    ("iframe", &[("src", "src"), ("longdesc", "longDesc")]),
    ("img", &[("src", "src"), ("longdesc", "longDesc")]),
    ("input", &[("src", "src"), ("formaction", "formAction")]),
    ("ins", &[("cite", "cite")]),
    ("link", &[("href", "href")]),
    ("object", &[("data", "data")]),
    ("q", &[("cite", "cite")]),
    ("script", &[("src", "src")]),
    ("source", &[("src", "src")]),
    ("track", &[("src", "src")]),
    ("video", &[("src", "src"), ("poster", "poster")]),
];

/// SVG elements whose `href` (SVG 2) or `xlink:href` (SVG 1.1) is a URL reference.
const SVG_HREF_ELEMENTS: &[&str] = &[
    "a",
    "altGlyph",
    "animate",
    "animateColor",
    "animateMotion",
    "animateTransform",
    "color-profile",
    "cursor",
    "discard",
    "feImage",
    "filter",
    "font-face-uri",
    "glyphRef",
    "image",
    "linearGradient",
    "mpath",
    "pattern",
    "radialGradient",
    "script",
    "set",
    "textPath",
    "tref",
    "use",
];

/// Whether the content attribute `name` (as it reaches the element: through a parse, which
/// lowercases names, or `setAttribute`, which lowercases them on an HTML element only) of an
/// element `tag` in `namespace` holds one URL. `xlink:href` is the XLink attribute (the
/// parser's foreign attribute, or `setAttributeNS`): a URL on SVG elements only.
pub fn url_attribute(namespace: Namespace, tag: &str, name: &str) -> bool {
    match namespace {
        Namespace::Html => HTML_URLS.iter().any(|(element, names)| {
            is_html_element(tag, element)
                && names
                    .iter()
                    .any(|(attribute, _)| name.eq_ignore_ascii_case(attribute))
        }),
        Namespace::Svg => {
            (name == "href" || name == "xlink:href") && SVG_HREF_ELEMENTS.contains(&tag)
        }
        Namespace::MathMl => false,
    }
}

/// Whether the IDL property `name` (as spelled: `formAction`) of an element `tag` in `namespace`
/// is an HTML attribute reflected as a URL, and which: setting the property sets that content
/// attribute to the string it is given. SVG's `href` is a read-only animated string.
pub fn url_property(namespace: Namespace, tag: &str, name: &str) -> Option<&'static str> {
    match namespace {
        Namespace::Html => HTML_URLS.iter().find_map(|(element, names)| {
            if !is_html_element(tag, element) {
                return None;
            }
            names
                .iter()
                .find(|(_, property)| *property == name)
                .map(|(attribute, _)| *attribute)
        }),
        Namespace::Svg | Namespace::MathMl => None,
    }
}

/// SVG elements whose `href` Solid's JSX types declare as a string (`@solidjs/web` 2.0.4
/// `jsx.d.ts`): on the others of [`SVG_HREF_ELEMENTS`], and for `xlink:href` on every element,
/// TypeScript rejects the attribute (TS2322; checked with `tsc` 6.0.3, one element and spelling
/// per case).
const TYPED_SVG_HREF: &[&str] = &[
    "a",
    "feImage",
    "image",
    "linearGradient",
    "pattern",
    "radialGradient",
    "textPath",
    "use",
];

/// Whether Solid's JSX types accept the URL attribute `name`, as written (`href`,
/// `prop:formAction`), on the intrinsic element `tag`, as written, with a string value
/// (`@solidjs/web` 2.0.4 `jsx.d.ts`, checked with `tsc` 6.0.3 for each element and spelling):
/// the HTML attributes of [`HTML_URLS`] in lowercase on their lowercase tag, their `prop:` IDL
/// names as spelled there, and `href` on [`TYPED_SVG_HREF`]. TypeScript rejects every other
/// spelling itself (`HREF`, `formAction`, `xlink:href`, `<svg><script href>`).
pub fn typed_url_attribute(tag: &str, name: &str) -> bool {
    let Some((_, names)) = HTML_URLS.iter().find(|(element, _)| *element == tag) else {
        return name == "href" && TYPED_SVG_HREF.contains(&tag);
    };
    match name.strip_prefix("prop:") {
        Some(property) => names.iter().any(|(_, idl)| *idl == property),
        None => names.iter().any(|(attribute, _)| *attribute == name),
    }
}

/// Whether following the URL attribute `name` (a content attribute, lowercase) of `tag` in
/// `namespace` runs a `javascript:` URL as script: a hyperlink (`<a href>`, `<area href>`,
/// SVG's `<a href>`), a form's submission (`action`, `formaction`), a frame's navigation
/// (`<iframe src>`). The others (`cite`, `longdesc`, media and `<link>` sources, `<object data>`,
/// `<base href>`) hold the URL; a browser does not run it as script from there.
pub fn runs_url(namespace: Namespace, tag: &str, name: &str) -> bool {
    match namespace {
        Namespace::Html => {
            let named = |element: &str, attribute: &str| {
                is_html_element(tag, element) && name.eq_ignore_ascii_case(attribute)
            };
            named("a", "href")
                || named("area", "href")
                || named("form", "action")
                || named("button", "formaction")
                || named("input", "formaction")
                || named("iframe", "src")
        }
        Namespace::Svg => tag == "a" && (name == "href" || name == "xlink:href"),
        Namespace::MathMl => false,
    }
}

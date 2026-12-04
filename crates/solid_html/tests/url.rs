//! `solid_html::url` and `solid_html::namespace`: the WHATWG scheme of a string, the parser's
//! namespaces, URL attributes.

use solid_html::namespace::{Namespace, child_namespace, root_namespace};
use solid_html::url::{
    Prefix, is_javascript_url, markup_value, runs_url, scheme_prefix, typed_url_attribute,
    url_attribute, url_property,
};

#[test]
fn javascript_urls() {
    for value in [
        "javascript:",
        "javascript:alert(1)",
        "JAVASCRIPT:x",
        "jAvAsCrIpT:x",
        " javascript:x",
        "\u{0}\u{1}\u{8}\u{1f} \tjavascript:x",
        "\n\r\tjavascript:x",
        "java\tscript:x",
        "j\na\rv\ta\ns\rc\tr\ni\rp\tt\n:x",
        "javascript\t:x",
        "javascript:\u{0}",
    ] {
        assert!(is_javascript_url(value), "{value:?}");
    }
    for value in [
        "",
        "javascript",
        "javascript-foo:x",
        "javascriptx:x",
        "javascrip:x",
        "xjavascript:x",
        "java script:x",
        "java\u{b}script:x",
        "java\u{c}script:x",
        "\u{a0}javascript:x",
        "\u{feff}javascript:x",
        "\u{2028}javascript:x",
        "ja\u{17f}cript:x",
        "javaſcript:x",
        "jаvascript:x",
        "/javascript:x",
        "./javascript:x",
        "#javascript:x",
        "?javascript:x",
        ":javascript:x",
        "https://x/javascript:x",
        "vbscript:x",
        "data:text/html,x",
        "1javascript:x",
        "\u{fffd}javascript:x",
    ] {
        assert!(!is_javascript_url(value), "{value:?}");
    }
}

#[test]
fn markup_values() {
    // The URL parser strips a leading U+0000; markup never holds one (U+FFFD there).
    assert!(is_javascript_url("\u{0}javascript:x"));
    assert!(!is_javascript_url(&markup_value("\u{0}javascript:x")));
    assert!(is_javascript_url(&markup_value("java\tscript:\u{0}")));
    assert_eq!(markup_value("java\tscript:x"), "java\tscript:x");
}

#[test]
fn prefixes() {
    assert_eq!(scheme_prefix("javascript:"), Prefix::JavaScript);
    assert_eq!(scheme_prefix(" JavaScript:("), Prefix::JavaScript);
    assert_eq!(scheme_prefix("java\tscript:"), Prefix::JavaScript);
    for open in [
        "",
        " ",
        "\t",
        "\u{0}",
        "java",
        "javascript",
        " javascript\n",
    ] {
        assert_eq!(scheme_prefix(open), Prefix::Open, "{open:?}");
    }
    for other in [
        "/",
        "https:",
        "javax",
        "javascripts",
        "x:",
        ":",
        "java script",
        "\u{a0}",
    ] {
        assert_eq!(scheme_prefix(other), Prefix::Other, "{other:?}");
    }
}

#[test]
fn namespaces() {
    let html = Some(Namespace::Html);
    let svg = Some(Namespace::Svg);
    let math = Some(Namespace::MathMl);
    assert_eq!(root_namespace("a", None), Namespace::Html);
    assert_eq!(root_namespace("svg", None), Namespace::Svg);
    assert_eq!(root_namespace("use", None), Namespace::Svg);
    assert_eq!(root_namespace("math", None), Namespace::MathMl);
    assert_eq!(
        root_namespace("a", Some("http://www.w3.org/2000/svg")),
        Namespace::Svg
    );
    assert_eq!(child_namespace(html, "div", "svg"), svg);
    assert_eq!(child_namespace(html, "div", "a"), html);
    assert_eq!(child_namespace(svg, "svg", "a"), svg);
    assert_eq!(child_namespace(svg, "svg", "iframe"), svg);
    // Breakout tags and integration points.
    assert_eq!(child_namespace(svg, "g", "img"), html);
    assert_eq!(child_namespace(svg, "g", "div"), html);
    assert_eq!(child_namespace(svg, "foreignObject", "a"), html);
    assert_eq!(child_namespace(svg, "foreignObject", "svg"), svg);
    assert_eq!(child_namespace(svg, "g", "font"), None);
    assert_eq!(child_namespace(math, "mi", "a"), html);
    assert_eq!(child_namespace(math, "mrow", "a"), math);
    assert_eq!(child_namespace(math, "annotation-xml", "a"), None);
    // No element made there.
    for parent in [
        "textarea", "script", "style", "title", "select", "option", "noscript", "iframe",
    ] {
        assert_eq!(child_namespace(html, parent, "a"), None, "{parent}");
    }
    // An unknown parent (a root of the server's markup): only a breakout tag is decided.
    assert_eq!(child_namespace(None, "", "div"), html);
    assert_eq!(child_namespace(None, "", "a"), None);
    assert_eq!(child_namespace(None, "", "iframe"), None);
    assert_eq!(child_namespace(None, "textarea", "div"), None);
}

#[test]
fn url_attributes() {
    let html = Namespace::Html;
    let svg = Namespace::Svg;
    assert!(url_attribute(html, "a", "href"));
    assert!(url_attribute(html, "A", "HREF"));
    assert!(url_attribute(html, "form", "action"));
    assert!(url_attribute(html, "button", "formaction"));
    assert!(url_attribute(html, "button", "formAction"));
    assert!(url_attribute(html, "image", "src"));
    assert!(url_attribute(html, "object", "data"));
    assert!(url_attribute(html, "video", "poster"));
    assert!(url_attribute(html, "blockquote", "cite"));
    assert!(!url_attribute(html, "a", "xlink:href"));
    assert!(!url_attribute(html, "div", "href"));
    assert!(!url_attribute(html, "a", "title"));
    assert!(!url_attribute(html, "x-link", "href"));
    assert!(!url_attribute(html, "frame", "src"));
    assert!(url_attribute(svg, "a", "href"));
    assert!(url_attribute(svg, "a", "xlink:href"));
    assert!(url_attribute(svg, "use", "href"));
    assert!(url_attribute(svg, "feImage", "href"));
    assert!(!url_attribute(svg, "a", "HREF"));
    assert!(!url_attribute(svg, "script", "src"));
    assert!(!url_attribute(svg, "rect", "href"));
    assert!(!url_attribute(svg, "iframe", "src"));
    assert!(!url_attribute(Namespace::MathMl, "mi", "href"));
    assert_eq!(url_property(html, "a", "href"), Some("href"));
    assert_eq!(
        url_property(html, "button", "formAction"),
        Some("formaction")
    );
    assert_eq!(url_property(html, "iframe", "longDesc"), Some("longdesc"));
    assert_eq!(url_property(html, "button", "formaction"), None);
    assert_eq!(url_property(svg, "a", "href"), None);
}

#[test]
fn typed_spellings() {
    for (tag, name) in [
        ("a", "href"),
        ("a", "prop:href"),
        ("button", "formaction"),
        ("button", "prop:formAction"),
        ("iframe", "src"),
        ("iframe", "longdesc"),
        ("use", "href"),
        ("image", "href"),
        ("feImage", "href"),
    ] {
        assert!(typed_url_attribute(tag, name), "{tag} {name}");
    }
    for (tag, name) in [
        ("a", "HREF"),
        ("a", "xlink:href"),
        ("button", "formAction"),
        ("button", "prop:formaction"),
        ("script", "href"),
        ("animate", "href"),
        ("image", "src"),
        ("div", "href"),
        ("A", "href"),
    ] {
        assert!(!typed_url_attribute(tag, name), "{tag} {name}");
    }
}

#[test]
fn running_urls() {
    let html = Namespace::Html;
    assert!(runs_url(html, "a", "href"));
    assert!(runs_url(html, "iframe", "src"));
    assert!(runs_url(html, "button", "formaction"));
    assert!(runs_url(Namespace::Svg, "a", "href"));
    assert!(!runs_url(html, "q", "cite"));
    assert!(!runs_url(html, "img", "src"));
    assert!(!runs_url(Namespace::Svg, "use", "href"));
}

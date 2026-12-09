//! What a project host reads of the whole program from its root ([`ProgramScan`]): every
//! source module, stylesheet, HTML page and style tool configuration under it, for the two
//! facts no single module answers:
//!
//! - **The style picture** ([`ProgramScan::styles_known`]): whether anything in the program
//!   may decide that a press on an element never starts a drag. A drag needs the press to
//!   reach the element and the element to have a box: `pointer-events`, `user-drag`,
//!   `display`, `visibility`, an overlay (`position`, `transform`, negative margins, a fixed
//!   size whose content overflows under later content), a clip, `inert`, `hidden`, a modal
//!   dialog, a `dragstart` or `mousedown` listener that cancels it, an ancestor that drags
//!   instead (`<a href>`, `draggable="true"`) all may. No layout engine is run here: the
//!   picture is known only where the program has none of them at all: every stylesheet plain
//!   CSS whose every declaration is a paint-only property ([`HARMLESS`]: colours, fonts'
//!   faces, backgrounds, borders' colours, shadows, `cursor`, ...), no style tool that
//!   generates CSS (PostCSS, Tailwind, UnoCSS, a preprocessor), no module that names a style
//!   or interaction construct ([`STYLE_TOKENS`]) or imports a package that may inject one
//!   (only Solid's own, Vite's and the test runner's: [`QUIET_PACKAGES`]). Anything else:
//!   unknown, and a rule that needs the picture is silent.
//! - **Whether the builds render the same tree** ([`ProgramScan::builds_agree`]): no module
//!   names a construct that branches on the build (`isServer`, `import.meta.env.SSR`,
//!   `typeof window`, ...: [`BUILD_TOKENS`]). Then a hydrating client adopts, at each place,
//!   the element the server printed from the same JSX (hydration's premise; a program that
//!   breaks it otherwise warns at run time).
//!
//! The scan is text: a token is looked for in each module's ASCII-lowercased text, so a name
//! in a comment or a string counts too (only ever toward unknown). Each module's flags are kept
//! by path, so a host checking a module replaces the copy on disk with the text it checks
//! ([`ProgramScan::flags_without`] and [`scan_source`]).

/// The CSS properties whose value never changes whether a press reaches an element or
/// whether the element has a box: paint, the font's face, inline text decoration. Anything
/// else (geometry, `display`, `visibility`, `overflow`, `position`, margins, sizes,
/// `font-size`, `line-height`, `pointer-events`, `user-select`, `filter`, ...) is unknown.
/// Custom properties (`--x`) are only read through another declaration, which is checked.
pub const HARMLESS: [&str; 64] = [
    "accent-color",
    "animation",
    "animation-delay",
    "animation-direction",
    "animation-duration",
    "animation-fill-mode",
    "animation-iteration-count",
    "animation-name",
    "animation-play-state",
    "animation-timing-function",
    "background",
    "background-attachment",
    "background-blend-mode",
    "background-clip",
    "background-color",
    "background-image",
    "background-origin",
    "background-position",
    "background-position-x",
    "background-position-y",
    "background-repeat",
    "background-size",
    "border-block-color",
    "border-block-end-color",
    "border-block-start-color",
    "border-bottom-color",
    "border-color",
    "border-inline-color",
    "border-inline-end-color",
    "border-inline-start-color",
    "border-left-color",
    "border-right-color",
    "border-top-color",
    "box-shadow",
    "caret-color",
    "color",
    "color-scheme",
    "column-rule-color",
    "cursor",
    "fill",
    "font-family",
    "font-feature-settings",
    "font-kerning",
    "font-style",
    "font-synthesis",
    "font-variant",
    "font-variant-ligatures",
    "font-variant-numeric",
    "font-weight",
    "font-smoothing",
    "osx-font-smoothing",
    "outline-color",
    "scrollbar-color",
    "stroke",
    "tap-highlight-color",
    "text-decoration",
    "text-decoration-color",
    "text-decoration-line",
    "text-decoration-style",
    "text-decoration-thickness",
    "text-rendering",
    "text-shadow",
    "text-underline-offset",
    "transition",
];

/// The at-rules a plain stylesheet may hold: they only wrap rules (or declare a face, a
/// keyframe, a layer order), whose declarations are checked. `@import` is read apart.
const AT_RULES: [&str; 14] = [
    "media",
    "supports",
    "layer",
    "container",
    "font-face",
    "charset",
    "keyframes",
    "-webkit-keyframes",
    "page",
    "namespace",
    "property",
    "counter-style",
    "font-feature-values",
    "starting-style",
];

/// Tokens of a module's lowercased text that may give an element a style, take its box away,
/// cover it, keep a press from it, cancel a drag or make an ancestor drag instead: unknown.
pub const STYLE_TOKENS: [&str; 51] = [
    "style",
    "inert",
    "hidden",
    "pointer-events",
    "pointerevents",
    "user-drag",
    "userdrag",
    "insertrule",
    ".animate(",
    "showmodal",
    "popover",
    "fullscreen",
    "attachshadow",
    "shadowroot",
    "customelements",
    "setattribute",
    "toggleattribute",
    "attributes",
    "addeventlistener",
    "dragstart",
    "ondrag",
    "mousedown",
    "pointerdown",
    "touchstart",
    "pointercapture",
    "pointerlock",
    "innerhtml",
    "outerhtml",
    "insertadjacent",
    "document.write",
    "createelement",
    "createcontextualfragment",
    "domparser",
    "portal",
    "dynamic",
    "<link",
    "<button",
    "<dialog",
    "<details",
    "<video",
    "<audio",
    "<canvas",
    "<iframe",
    "<object",
    "<datalist",
    "<template",
    "<noscript",
    "<select",
    "<textarea",
    "<map",
    "usemap",
];

/// Tokens of a module's lowercased text that may make the server render another tree than
/// the client at the same place.
pub const BUILD_TOKENS: [&str; 26] = [
    "isserver",
    "env.ssr",
    "typeof window",
    "typeof document",
    "typeof self",
    "typeof navigator",
    "typeof globalthis",
    "typeof process",
    "typeof deno",
    "typeof bun",
    "process.browser",
    "process.server",
    "process.client",
    "import.meta.server",
    "import.meta.client",
    "import.meta.browser",
    "\"window\" in",
    "'window' in",
    "\"document\" in",
    "'document' in",
    "globalthis.window",
    "globalthis.document",
    "clientonly",
    "isbrowser",
    "isclient",
    "getrequestevent",
];

/// The packages a module may import and still leave the style picture known: Solid's
/// runtime and router (whose `<A>` is read as the `<a>` it renders: [`anchors`]), Vite, the
/// Solid plugin, the test runner. Any other package's code may inject a stylesheet, a
/// listener or an overlay.
pub const QUIET_PACKAGES: [&str; 13] = [
    "solid-js",
    "@solidjs/web",
    "@solidjs/signals",
    "@solidjs/router",
    "@solidjs/meta",
    "@solidjs/testing-library",
    "@solidjs/vite-plugin",
    "vite",
    "vite-plugin-solid",
    "vitest",
    "@vitest/browser",
    "typescript",
    "jsdom",
];

/// Node's built-in modules a configuration may import (`node:` ones always).
const NODE_BUILTINS: [&str; 10] = [
    "fs",
    "path",
    "url",
    "os",
    "module",
    "util",
    "crypto",
    "process",
    "child_process",
    "assert",
];

/// A module's flags ([`scan_source`]).
pub mod flags {
    /// A [`super::STYLE_TOKENS`] token, an anchor, or an import of a package not quiet.
    pub const STYLE: u8 = 1;
    /// A [`super::BUILD_TOKENS`] token.
    pub const BUILD: u8 = 2;
    /// The text names `draggable` (an ancestor may drag instead).
    pub const DRAGGABLE: u8 = 4;
    /// A relative import lands on no file the host's scan reads (outside the root, in an
    /// unscanned directory, or nowhere): the scan's style picture is unknown for it. Set by
    /// the host's scan, never by [`super::scan_source`]; kept so a file event can tell when
    /// that import comes to land inside (review lane-a (c)).
    pub const OUTSIDE: u8 = 8;
}

/// What a project host read of the program under its root.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ProgramScan {
    /// The project's root, as the host read it.
    pub root: String,
    /// Each source module read, by path, with its [`flags`].
    pub modules: Vec<(Box<str>, u8)>,
    /// Why the style picture is unknown apart from the modules (a stylesheet's declaration, a
    /// style tool's configuration, a preprocessor's file, an HTML page's), `None` when nothing
    /// is.
    pub styles_unknown: Option<String>,
    /// The image files under the root ([`IMAGES`]), by path, sorted: what an `<img>`'s `src`
    /// may load from the project ([`ProgramScan::image`]).
    pub images: Vec<Box<str>>,
}

/// The extensions of the image files [`ProgramScan::images`] holds.
pub const IMAGES: [&str; 9] = [
    "png", "jpg", "jpeg", "gif", "webp", "avif", "svg", "ico", "bmp",
];

impl ProgramScan {
    /// The scan of a program with no module, stylesheet or page: the picture is known (a
    /// rule's tests, or a host whose program is the module it checks).
    pub fn bare(root: &str) -> ProgramScan {
        ProgramScan {
            root: root.to_owned(),
            ..ProgramScan::default()
        }
    }

    /// Every module's flags but `path`'s (the module a host checks, whose text it scans
    /// itself), or-ed.
    pub fn flags_without(&self, path: Option<&str>) -> u8 {
        self.modules
            .iter()
            .filter(|(module, _)| Some(&**module) != path)
            .fold(0, |all, (_, flags)| all | flags)
    }

    /// Whether, apart from the checked module (`path`, whose text the caller scans), nothing
    /// in the program may decide an element's drag ([`flags::STYLE`], [`flags::DRAGGABLE`]).
    pub fn styles_known(&self, path: Option<&str>) -> bool {
        self.styles_unknown.is_none()
            && self.flags_without(path) & (flags::STYLE | flags::DRAGGABLE) == 0
    }

    /// Whether `path` (absolute, `/`-separated, `.` and `..` resolved here) is an image file
    /// of the project.
    pub fn image(&self, path: &str) -> bool {
        let mut parts: Vec<&str> = Vec::new();
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        return false;
                    }
                }
                part => parts.push(part),
            }
        }
        let normal = format!("/{}", parts.join("/"));
        self.images
            .binary_search_by(|image| (**image).cmp(normal.as_str()))
            .is_ok()
    }

    /// Whether, apart from the checked module, no module branches on the build.
    pub fn builds_agree(&self, path: Option<&str>) -> bool {
        self.flags_without(path) & flags::BUILD == 0
    }
}

/// A source module's [`flags`].
pub fn scan_source(text: &str) -> u8 {
    let lower = text.to_ascii_lowercase();
    let mut found = 0;
    if STYLE_TOKENS.iter().any(|token| lower.contains(token))
        || anchors(&lower)
        || !imports_quiet(text)
    {
        found |= flags::STYLE;
    }
    if BUILD_TOKENS.iter().any(|token| lower.contains(token)) {
        found |= flags::BUILD;
    }
    if lower.contains("draggable") {
        found |= flags::DRAGGABLE;
    }
    found
}

/// Whether lowercased text writes an `<a` tag (`<a>`, `<a href…>`, `<A …>` of the router,
/// `<a/>`): an anchor with an `href` is dragged itself, whatever its content says.
pub fn anchors(lower: &str) -> bool {
    lower.match_indices("<a").any(|(at, _)| {
        lower[at + 2..]
            .bytes()
            .next()
            .is_none_or(|next| next.is_ascii_whitespace() || next == b'>' || next == b'/')
    })
}

/// The module specifiers `text` imports, re-exports or requires (`from "x"`, `import "x"`,
/// `import("x")`, `require("x")`), and whether it imports or requires anything but a string
/// literal (`import(name)`).
pub fn specifiers(text: &str) -> (Vec<&str>, bool) {
    let bytes = text.as_bytes();
    let quoted = |mut at: usize| -> Option<&str> {
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        let quote = *bytes.get(at)?;
        if !matches!(quote, b'"' | b'\'' | b'`') {
            return None;
        }
        let rest = &text[at + 1..];
        let end = rest.find(quote as char)?;
        Some(&rest[..end])
    };
    let word = |at: usize, len: usize| {
        (at == 0 || !is_ident(bytes[at - 1]))
            && bytes.get(at + len).is_none_or(|next| !is_ident(*next))
    };
    let mut found = Vec::new();
    let mut dynamic = false;
    for keyword in ["from", "import", "require"] {
        for (at, _) in text.match_indices(keyword) {
            if !word(at, keyword.len()) {
                continue;
            }
            let mut next = at + keyword.len();
            while next < bytes.len() && bytes[next].is_ascii_whitespace() {
                next += 1;
            }
            let call = bytes.get(next) == Some(&b'(');
            let start = if call { next + 1 } else { next };
            match quoted(start) {
                Some(specifier) => found.push(specifier),
                None if call && keyword != "from" => dynamic = true,
                None => {}
            }
        }
    }
    (found, dynamic)
}

/// Whether a specifier names a module of the project (a relative or absolute path, a project
/// alias: `~/`, `@/`), one of Node's, or a [`QUIET_PACKAGES`] one (or a subpath of one).
pub fn quiet(specifier: &str) -> bool {
    specifier.starts_with('.')
        || specifier.starts_with('/')
        || specifier.starts_with("~/")
        || specifier.starts_with("@/")
        || specifier.starts_with("node:")
        || NODE_BUILTINS.contains(&specifier)
        || QUIET_PACKAGES.iter().any(|package| {
            specifier == *package
                || specifier
                    .strip_prefix(package)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
}

/// Whether every specifier `text` names is [`quiet`], none dynamic.
fn imports_quiet(text: &str) -> bool {
    let (found, dynamic) = specifiers(text);
    !dynamic && found.into_iter().all(quiet)
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

/// Why a plain stylesheet's text leaves the style picture unknown, `None` when every
/// declaration is [`HARMLESS`] and every at-rule wraps rules ([`AT_RULES`]). `import` answers
/// whether an `@import`'s target is a file the scan reads (a relative path under the root).
pub fn stylesheet_unknown(text: &str, import: &dyn Fn(&str) -> bool) -> Option<String> {
    let text = strip_comments(text);
    let mut buffer = String::new();
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' | '\'' => {
                buffer.push(ch);
                while let Some(next) = chars.next() {
                    buffer.push(next);
                    if next == '\\' {
                        if let Some(escaped) = chars.next() {
                            buffer.push(escaped);
                        }
                    } else if next == ch {
                        break;
                    }
                }
            }
            '{' => {
                let header = buffer.trim();
                if let Some(at_rule) = header.strip_prefix('@') {
                    let name = at_rule
                        .split(|c: char| c.is_whitespace() || c == '(')
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if !AT_RULES.contains(&name.as_str()) {
                        return Some(format!("the at-rule `@{name}`"));
                    }
                }
                buffer.clear();
            }
            ';' | '}' => {
                let statement = buffer.trim();
                if let Some(at_rule) = statement.strip_prefix('@') {
                    let mut words = at_rule.splitn(2, |c: char| c.is_whitespace());
                    let name = words.next().unwrap_or("").to_ascii_lowercase();
                    let rest = words.next().unwrap_or("").trim();
                    match name.as_str() {
                        "import" => {
                            let target = import_target(rest);
                            if !target.is_some_and(import) {
                                return Some(format!("`@import {rest}`"));
                            }
                        }
                        "charset" | "layer" | "namespace" => {}
                        _ => return Some(format!("the at-rule `@{name}`")),
                    }
                } else if !statement.is_empty()
                    && let Some(why) = declaration_unknown(statement)
                {
                    return Some(why);
                }
                buffer.clear();
            }
            _ => buffer.push(ch),
        }
    }
    None
}

/// Why one declaration (`property: value`) is not [`HARMLESS`]; a statement with no colon is
/// no declaration a plain stylesheet holds.
pub fn declaration_unknown(declaration: &str) -> Option<String> {
    let Some((property, _)) = declaration.split_once(':') else {
        return Some(format!("`{declaration}`"));
    };
    let property = property.trim().to_ascii_lowercase();
    if property.starts_with("--") {
        return None;
    }
    let base = ["-webkit-", "-moz-", "-ms-", "-o-"]
        .iter()
        .find_map(|prefix| property.strip_prefix(prefix))
        .unwrap_or(&property);
    if HARMLESS.contains(&base) {
        None
    } else {
        Some(format!("the declaration of `{property}`"))
    }
}

/// An `@import`'s target: a quoted string or `url(...)`, with no media query after it.
fn import_target(rest: &str) -> Option<&str> {
    let rest = rest.trim();
    let (inner, after) = if let Some(url) = rest.strip_prefix("url(") {
        let end = url.find(')')?;
        (url[..end].trim().trim_matches(['"', '\'']), &url[end + 1..])
    } else {
        let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let end = rest[1..].find(quote)?;
        (&rest[1..1 + end], &rest[2 + end..])
    };
    after.trim().is_empty().then_some(inner)
}

/// Why an HTML page leaves the style picture unknown: its text names a [`STYLE_TOKENS`]
/// token (but `style` and `<link`, read apart) or an anchor, a script it loads from
/// elsewhere, a stylesheet it links that the scan does not read (`stylesheet` answers for a
/// local `href`), or a `<style>` element's or `style` attribute's declaration that is not
/// [`HARMLESS`]. Its inline scripts are scanned as text with the rest.
pub fn page_unknown(text: &str, stylesheet: &dyn Fn(&str) -> bool) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    if let Some(token) = STYLE_TOKENS
        .iter()
        .filter(|token| !matches!(**token, "style" | "<link"))
        .find(|token| lower.contains(*token))
    {
        return Some(format!("`{token}` in a page"));
    }
    if anchors(&lower) {
        return Some("an `<a>` in a page".to_owned());
    }
    if lower.contains("draggable") {
        return Some("`draggable` in a page".to_owned());
    }
    if BUILD_TOKENS.iter().any(|token| lower.contains(token)) || !imports_quiet(text) {
        return Some("a page's script".to_owned());
    }
    for (at, _) in lower.match_indices("<script") {
        let tag = &lower[at..lower[at..].find('>').map_or(lower.len(), |end| at + end)];
        if tag.contains("src=") && (tag.contains("//") || tag.contains("http")) {
            return Some("a script a page loads from elsewhere".to_owned());
        }
    }
    for (at, _) in lower.match_indices("<link") {
        let tag = &text[at..lower[at..].find('>').map_or(lower.len(), |end| at + end)];
        let tag_lower = tag.to_ascii_lowercase();
        if !tag_lower.contains("stylesheet") {
            continue;
        }
        let href = attribute(tag, "href");
        if !href.is_some_and(stylesheet) {
            return Some("a stylesheet a page links that is not read".to_owned());
        }
    }
    let mut from = 0;
    while let Some(start) = lower[from..].find("<style") {
        let open = from + start;
        let Some(body) = lower[open..].find('>').map(|end| open + end + 1) else {
            return Some("a page's unclosed `<style>`".to_owned());
        };
        let end = lower[body..]
            .find("</style")
            .map_or(lower.len(), |end| body + end);
        if let Some(why) = stylesheet_unknown(&text[body..end], &|_| false) {
            return Some(why);
        }
        from = end;
    }
    for (at, _) in lower.match_indices("style=") {
        if at > 0 && is_ident(lower.as_bytes()[at - 1]) {
            continue;
        }
        let value = quoted_value(&text[at + 6..]).unwrap_or("");
        for declaration in value.split(';').map(str::trim).filter(|d| !d.is_empty()) {
            if let Some(why) = declaration_unknown(declaration) {
                return Some(why);
            }
        }
    }
    None
}

fn attribute<'t>(tag: &'t str, name: &str) -> Option<&'t str> {
    let lower = tag.to_ascii_lowercase();
    let at = lower.match_indices(name).find_map(|(at, _)| {
        let before = at.checked_sub(1).map(|at| lower.as_bytes()[at]);
        let after = lower[at + name.len()..].trim_start();
        (before.is_some_and(|byte| byte.is_ascii_whitespace()) && after.starts_with('='))
            .then(|| tag.len() - after.len() + 1)
    })?;
    quoted_value(&tag[at..])
}

fn quoted_value(text: &str) -> Option<&str> {
    let text = text.trim_start();
    let quote = text.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let end = text[1..].find(quote)?;
    Some(&text[1..1 + end])
}

fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        out.push(' ');
        rest = rest[start + 2..]
            .find("*/")
            .map_or("", |end| &rest[start + 2 + end + 2..]);
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources() {
        assert_eq!(
            scan_source("import { render } from \"@solidjs/web\";\nconst a = 1;"),
            0
        );
        assert_eq!(scan_source("import x from 'solid-js/store';"), 0);
        assert_eq!(scan_source("import x from 'kobalte';"), flags::STYLE);
        assert_eq!(scan_source("const m = await import(name);"), flags::STYLE);
        assert_eq!(scan_source("import './app.css';"), 0);
        assert_eq!(
            scan_source("<div style={{ color: 'red' }} />"),
            flags::STYLE
        );
        assert_eq!(scan_source("<a href=\"/\">x</a>"), flags::STYLE);
        assert_eq!(scan_source("<A href=\"/\">x</A>"), flags::STYLE);
        assert_eq!(scan_source("<aside>x</aside>"), 0);
        assert_eq!(scan_source("if (isServer) {}"), flags::BUILD);
        assert_eq!(scan_source("<img draggable={false} />"), flags::DRAGGABLE);
        assert_eq!(scan_source("const imported = 1; const fromage = 2;"), 0);
    }

    #[test]
    fn stylesheets() {
        let none = |_: &str| false;
        assert_eq!(
            stylesheet_unknown(".a { color: red; background: blue }", &none),
            None
        );
        assert_eq!(
            stylesheet_unknown("@media (min-width: 1px) { .a { color: red } }", &none),
            None
        );
        assert!(stylesheet_unknown(".a { pointer-events: auto }", &none).is_some());
        assert!(stylesheet_unknown(".a { display: none }", &none).is_some());
        assert!(stylesheet_unknown("@tailwind base;", &none).is_some());
        assert!(stylesheet_unknown("@import \"x.css\";", &none).is_some());
        assert_eq!(stylesheet_unknown("@import \"./x.css\";", &|_| true), None);
        assert!(stylesheet_unknown(".a { & .b { margin: -1px } }", &none).is_some());
        assert_eq!(stylesheet_unknown(":root { --x: 1px }", &none), None);
    }

    #[test]
    fn pages() {
        let none = |_: &str| false;
        assert_eq!(
            page_unknown(
                "<html><body><div id=\"root\"></div><script type=\"module\" src=\"/src/index.jsx\"></script></body></html>",
                &none
            ),
            None
        );
        assert!(page_unknown("<body hidden>", &none).is_some());
        assert!(page_unknown("<style>#root { pointer-events: none }</style>", &none).is_some());
        assert!(page_unknown("<div style=\"display: none\"></div>", &none).is_some());
        assert_eq!(
            page_unknown("<div style=\"color: red\"></div>", &none),
            None
        );
        assert!(
            page_unknown("<link rel=\"stylesheet\" href=\"https://x/y.css\">", &none).is_some()
        );
        assert_eq!(
            page_unknown("<link rel=\"stylesheet\" href=\"/app.css\">", &|_| true),
            None
        );
    }
}

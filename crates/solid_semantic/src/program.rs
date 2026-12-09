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
//!   instead may (`<a href>`, `draggable="true"`: then the drag differs, which the rule reports).
//!   No layout engine is run here: the picture is known only where the program has none of
//!   them at all: every stylesheet plain CSS whose every declaration is a paint-only property
//!   ([`HARMLESS`]: colours, fonts' faces, backgrounds, borders' colours, shadows, `cursor`,
//!   ...) or a box-preserving one ([`box_preserving`]), or sits in a rule that matches no
//!   element ([`StyleRule`]: its selectors need a class or id no module or page carries,
//!   [`Names`]; review lane-a F3), no style tool that generates CSS (PostCSS, Tailwind, UnoCSS, a preprocessor), no module that names a style
//!   or interaction construct ([`STYLE_TOKENS`]) or imports a package that may inject one
//!   (only Solid's own, Vite's and the test runner's: [`QUIET_PACKAGES`]). Anything else:
//!   unknown, and a rule that needs the picture is silent.
//! - **Whether the builds render the same tree** ([`ProgramScan::builds_agree`]): no module
//!   names a construct that branches on the build (`isServer`, `import.meta.env.SSR`,
//!   `typeof window`, ...: [`BUILD_TOKENS`]). Then a hydrating client adopts, at each place,
//!   the element the server printed from the same JSX (hydration's premise; a program that
//!   breaks it otherwise warns at run time).
//!
//! The scan reads text and syntax: a token is looked for in each module's ASCII-lowercased
//! text, so a name in a comment or a string counts too (only ever toward unknown); each module
//! is parsed for what text cannot settle (a build branch in any spelling, the modules it
//! imports: [`scan_module`]); a stylesheet is read as CSS's tokenizer reads it and a page as
//! HTML's ([`stylesheet_unknown`], [`tags`]). What the scan does not read (a module that does
//! not parse, a relative import outside the root or in an unscanned directory, a link) is
//! unknown (review lane-a B1, B2). Each module's flags are kept
//! by path, so a host checking a module replaces the copy on disk with the text it checks
//! ([`ProgramScan::flags_without`] and [`scan_source`]).

use oxc_ast::ast::Expression;
use oxc_span::SourceType;
use rustc_hash::FxHashMap;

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
pub const STYLE_TOKENS: [&str; 52] = [
    "style",
    // An image's other candidates (review lane-a B3): whichever the browser picks may not load.
    "srcset",
    "<picture",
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
/// the client at the same place (a Vite configuration that defines per build: `isSsrBuild`,
/// `ssrBuild`, per-environment `environments`).
pub const BUILD_TOKENS: [&str; 29] = [
    "isssrbuild",
    "ssrbuild",
    "environments",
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
/// runtime and router (whose `<A>` renders an `<a>` with classes of its own: [`Names`]), Vite, the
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
    /// The text names `draggable` other than as a JSX attribute's name (a property write, a
    /// `setAttribute`, a string): it may write an element's state where the scan cannot tell
    /// which (review lane-a F3: a JSX attribute on another element is an ancestor's at most,
    /// which never makes the two states agree).
    pub const DRAGGABLE: u8 = 4;
    /// A relative import lands on no file the host's scan reads (outside the root, in an
    /// unscanned directory, or nowhere): the scan's style picture is unknown for it. Set by
    /// the host's scan, never by [`super::scan_source`]; kept so a file event can tell when
    /// that import comes to land inside (review lane-a (c)).
    pub const OUTSIDE: u8 = 8;
    /// A `try` statement or an error boundary ([`super::CATCH_TOKENS`]): a throw in one build
    /// may render something else.
    pub const CATCHES: u8 = 16;
    /// A read of a global the builds may not hold alike ([`super::SHARED_GLOBALS`]).
    pub const GLOBAL: u8 = 32;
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
    /// The image files under the root ([`IMAGES`]) whose bytes decode to an image with area
    /// (`crate::image::size`), by path, sorted: what an `<img>`'s `src` may load from the
    /// project ([`ProgramScan::image`]).
    pub images: Vec<Box<str>>,
    /// Why an absolute URL (`/logo.png`) may not name the project's file, `None` when it does:
    /// a Vite configuration that sets `base`, `root` or `publicDir` (review lane-a B3: with
    /// `base: "/app/"`, `/logo.png` is a 404).
    pub urls_unknown: Option<String>,
    /// The style rules with a declaration that may decide a drag ([`StyleRule`]), from every
    /// stylesheet and page: each applies unless no element of the program carries the class or
    /// id its selectors need ([`ProgramScan::styles_known`], review lane-a F3).
    pub rules: Vec<StyleRule>,
    /// The class and id names each module and page may give an element ([`Names`]), by path,
    /// sorted.
    pub names: Vec<(Box<str>, Names)>,
}

/// A style rule whose declarations may decide whether a press on an element starts a drag
/// (neither [`HARMLESS`] nor box-preserving: [`declaration_unknown`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StyleRule {
    /// Its first such declaration, and where.
    pub why: String,
    /// Per complex selector of its list, the names its compounds require of the elements they
    /// match (`.x`, `#y`, lowercased; [`selector_names`]): the selector matches nothing where
    /// one of them is carried by no element. An empty list may match anything.
    pub selectors: Vec<Vec<Box<str>>>,
}

/// The class and id names a module or a page may give an element (lowercased, `.x` and
/// `#y`), each `None` where it may give any: a value the scan cannot spell
/// (`class={props.class}`, `id={useId()}`), a spread of anything but an object literal, a
/// `className`/`classList` member, a string naming one of those keys ([`scan_module`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Names {
    /// The classes, `None`: any.
    pub classes: Option<Vec<Box<str>>>,
    /// The ids, `None`: any.
    pub ids: Option<Vec<Box<str>>>,
}

impl Default for Names {
    fn default() -> Self {
        Names {
            classes: Some(Vec::new()),
            ids: Some(Vec::new()),
        }
    }
}

impl Names {
    /// Names that may be anything.
    pub const OPEN: Names = Names {
        classes: None,
        ids: None,
    };

    /// `self` and `other`'s names.
    pub fn merge(&mut self, other: &Names) {
        let join = |mine: &mut Option<Vec<Box<str>>>, theirs: &Option<Vec<Box<str>>>| match (
            mine.as_mut(),
            theirs,
        ) {
            (Some(mine), Some(theirs)) => mine.extend(theirs.iter().cloned()),
            _ => *mine = None,
        };
        join(&mut self.classes, &other.classes);
        join(&mut self.ids, &other.ids);
    }

    /// Whether an element may carry `name` (`.x` or `#y`, lowercased).
    pub fn may_carry(&self, name: &str) -> bool {
        let names = if name.starts_with('#') {
            &self.ids
        } else {
            &self.classes
        };
        names
            .as_ref()
            .is_none_or(|names| names.iter().any(|carried| **carried == name[1..]))
    }

    fn sort(&mut self) {
        for names in [&mut self.classes, &mut self.ids].into_iter().flatten() {
            names.sort_unstable();
            names.dedup();
        }
    }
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

    /// Whether, apart from the checked module (`path`, whose text the caller scans: `own`, its
    /// [`Names`]), nothing in the program may decide an element's drag ([`flags::STYLE`],
    /// [`flags::DRAGGABLE`]), and every [`StyleRule`] matches no element: one of the names
    /// each of its selectors requires is carried by no element of any module or page (review
    /// lane-a F3).
    pub fn styles_known(&self, path: Option<&str>, own: &Names) -> bool {
        if self.styles_unknown.is_some()
            || self.flags_without(path) & (flags::STYLE | flags::DRAGGABLE) != 0
        {
            return false;
        }
        if self.rules.is_empty() {
            return true;
        }
        let mut carried = own.clone();
        for (module, names) in &self.names {
            if Some(&**module) != path {
                carried.merge(names);
            }
        }
        self.rules.iter().all(|rule| {
            rule.selectors
                .iter()
                .all(|selector| selector.iter().any(|name| !carried.may_carry(name)))
        })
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

    /// Whether no module branches on the build, the checked module (`path`) read as `own`
    /// (its text's [`scan_module`] flags; its entry here for what only the host's walk knows,
    /// [`flags::OUTSIDE`]): no module names a branch ([`flags::BUILD`]), none loads a module
    /// the scan does not read ([`flags::OUTSIDE`]: it may branch), and no global one build
    /// may lack is read where a throw may be caught ([`flags::GLOBAL`] and
    /// [`flags::CATCHES`], in any modules).
    pub fn builds_agree(&self, path: Option<&str>, own: u8) -> bool {
        let entry = self
            .modules
            .iter()
            .find(|(module, _)| Some(&**module) == path)
            .map_or(0, |(_, flags)| *flags & flags::OUTSIDE);
        let all = self.flags_without(path) | own | entry;
        all & (flags::BUILD | flags::OUTSIDE) == 0
            && all & (flags::GLOBAL | flags::CATCHES) != flags::GLOBAL | flags::CATCHES
    }
}

/// A source module's [`flags`], its dialect unknown (TSX, then TypeScript: [`scan_module`]).
pub fn scan_source(text: &str) -> u8 {
    scan_any(text).flags
}

/// [`scan_module`] for a text whose dialect is unknown: TSX, then TypeScript where TSX does
/// not parse it (`<T>x` is a cast there).
pub fn scan_any(text: &str) -> ModuleScan {
    let tsx = scan_module(text, SourceType::tsx());
    if tsx.parsed {
        return tsx;
    }
    let ts = scan_module(text, SourceType::ts());
    if ts.parsed { ts } else { tsx }
}

/// What the program scan reads of one source module ([`scan_module`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleScan {
    /// Its [`flags`].
    pub flags: u8,
    /// The module specifiers it loads, from its syntax tree (`import`, `export … from`,
    /// `import("x")`, `require("x")`, `import x = require("x")`; type-only ones aside), or
    /// from its text where it does not parse.
    pub specifiers: Vec<String>,
    /// Whether it parsed.
    pub parsed: bool,
    /// The class and id names it may give an element ([`Names`]).
    pub names: Names,
}

/// A source module's [`flags`] and the modules it loads, from its text (the tokens) and its
/// syntax tree (review lane-a B1, B2):
///
/// - [`flags::STYLE`]: a [`STYLE_TOKENS`] token, an anchor, an import of a package not
///   [`quiet`], or an import whose specifier is not a string the module spells.
/// - [`flags::BUILD`]: a [`BUILD_TOKENS`] token; `typeof` of a global (a name the module does
///   not bind, `typeof window`, `typeof(window)`, `typeof\nlocalStorage`, `typeof
///   globalThis.x` in any spelling); `in` on a global (`"window" in globalThis`); any
///   `import.meta` but a read of `import.meta.env`'s `DEV`, `PROD`, `MODE`, `BASE_URL` or a
///   `VITE_` key (the same in both builds: `import.meta.env.SSR`, `import.meta.env["SSR"]`,
///   `import.meta.env?.SSR`, `const { SSR } = import.meta.env` are not) or a call of
///   `import.meta.glob`; an import of a package not [`quiet`] (its export conditions, or its
///   own code, may hand each build another value) or not spelled; a module that does not
///   parse.
/// - [`flags::BUILD`] too: the global object read (`globalThis` but for a member of
///   [`SHARED_GLOBALS`], `global`): what it holds differs by build
///   (`Reflect.has(globalThis, "window")`).
/// - [`flags::GLOBAL`]: a read of a global neither build is known to hold alike (anything but
///   [`SHARED_GLOBALS`]: `window`, `document`, `process`, `localStorage`, ...): one build may
///   throw there.
/// - [`flags::CATCHES`]: a `try` statement, or a token of an error boundary
///   ([`CATCH_TOKENS`]): a throw in one build may then be caught and render something else.
/// - [`flags::DRAGGABLE`]: the text names `draggable`.
///
/// Types are not read (an annotation names `HTMLElement` and runs nothing).
pub fn scan_module(text: &str, source_type: SourceType) -> ModuleScan {
    // A stack sized for the text: any nesting is walked (#54).
    solid_kernel::stack::for_source(text, || scan_module_on_stack(text, source_type))
}

fn scan_module_on_stack(text: &str, source_type: SourceType) -> ModuleScan {
    let lower = text.to_ascii_lowercase();
    let mut found = 0;
    if STYLE_TOKENS.iter().any(|token| lower.contains(token)) {
        found |= flags::STYLE;
    }
    if BUILD_TOKENS.iter().any(|token| lower.contains(token)) {
        found |= flags::BUILD;
    }
    if CATCH_TOKENS.iter().any(|token| lower.contains(token)) {
        found |= flags::CATCHES;
    }
    let mentions = lower.matches("draggable").count();
    let allocator = oxc_allocator::Allocator::default();
    let Ok(module) = solid_syntax::parse_source(&allocator, text, source_type) else {
        // Unread: anything may hold.
        let (specifiers, _) = specifiers(text);
        let draggable = if mentions > 0 { flags::DRAGGABLE } else { 0 };
        return ModuleScan {
            flags: found | draggable | flags::STYLE | flags::BUILD | flags::GLOBAL | flags::CATCHES,
            specifiers: specifiers.into_iter().map(str::to_owned).collect(),
            parsed: false,
            names: Names::OPEN,
        };
    };
    let scoping = oxc_semantic::SemanticBuilder::new()
        .with_build_nodes(false)
        .build(&module.program)
        .semantic
        .into_scoping();
    let mut components = Components {
        symbols: Vec::new(),
    };
    oxc_ast_visit::Visit::visit_program(&mut components, &module.program);
    let mut walk = ModuleWalk {
        scoping: &scoping,
        flags: 0,
        specifiers: Vec::new(),
        names: Names::default(),
        draggable_attributes: 0,
        components: components.symbols,
        resolved: Vec::new(),
        consts: consts(&module.program, &scoping),
        exempt: Vec::new(),
        callbacks: Vec::new(),
        operands: rustc_hash::FxHashSet::default(),
        spelled_keys: rustc_hash::FxHashSet::default(),
    };
    oxc_ast_visit::Visit::visit_program(&mut walk, &module.program);
    found |= walk.flags;
    if walk.specifiers.iter().any(|specifier| !quiet(specifier)) {
        found |= flags::STYLE | flags::BUILD;
    }
    if mentions > walk.draggable_attributes {
        found |= flags::DRAGGABLE;
    }
    // The router's `<A>` writes its own classes (`active`, `inactive`, and the ones its
    // `activeClass` and `inactiveClass` name).
    if walk.specifiers.iter().any(|specifier| {
        specifier == "@solidjs/router" || specifier.starts_with("@solidjs/router/")
    }) {
        walk.names.classes = None;
    }
    walk.names.sort();
    ModuleScan {
        flags: found,
        specifiers: walk.specifiers,
        parsed: true,
        names: walk.names,
    }
}

/// Tokens of a module's lowercased text that may catch a throw and render something else: an
/// error boundary, a promise's `catch`.
pub const CATCH_TOKENS: [&str; 5] = [
    "errorboundary",
    "errored",
    "catcherror",
    ".catch(",
    "onerror",
];

/// The globals both builds hold alike (ECMAScript's, and the few hosts' globals Node and
/// browsers share): a read of any other may throw in one build ([`flags::GLOBAL`]).
pub const SHARED_GLOBALS: [&str; 76] = [
    "AbortController",
    "AbortSignal",
    "AggregateError",
    "Array",
    "ArrayBuffer",
    "Atomics",
    "BigInt",
    "BigInt64Array",
    "BigUint64Array",
    "Blob",
    "Boolean",
    "DataView",
    "Date",
    "Error",
    "EvalError",
    "FinalizationRegistry",
    "Float32Array",
    "Float64Array",
    "FormData",
    "Function",
    "Headers",
    "Infinity",
    "Int16Array",
    "Int32Array",
    "Int8Array",
    "Intl",
    "JSON",
    "Map",
    "Math",
    "NaN",
    "Number",
    "Object",
    "Promise",
    "Proxy",
    "RangeError",
    "ReferenceError",
    "Reflect",
    "RegExp",
    "Request",
    "Response",
    "Set",
    "SharedArrayBuffer",
    "String",
    "Symbol",
    "SyntaxError",
    "TextDecoder",
    "TextEncoder",
    "TypeError",
    "URIError",
    "URL",
    "URLSearchParams",
    "Uint16Array",
    "Uint32Array",
    "Uint8Array",
    "Uint8ClampedArray",
    "WeakMap",
    "WeakRef",
    "WeakSet",
    "atob",
    "btoa",
    "clearInterval",
    "clearTimeout",
    "console",
    "decodeURI",
    "decodeURIComponent",
    "encodeURI",
    "encodeURIComponent",
    "fetch",
    "isFinite",
    "isNaN",
    "parseFloat",
    "parseInt",
    "queueMicrotask",
    "setInterval",
    "setTimeout",
    "structuredClone",
];

/// The `import.meta.env` keys Vite gives both builds alike.
fn same_env_key(key: &str) -> bool {
    matches!(key, "DEV" | "PROD" | "MODE" | "BASE_URL") || key.starts_with("VITE_")
}

/// [`scan_module`]'s walk of the syntax tree.
struct ModuleWalk<'s> {
    scoping: &'s oxc_semantic::Scoping,
    flags: u8,
    specifiers: Vec<String>,
    /// The class and id names the module may give an element.
    names: Names,
    /// The JSX attributes named `draggable` (any case): [`flags::DRAGGABLE`] counts the other
    /// mentions.
    draggable_attributes: usize,
    /// The module's function components ([`Components`]).
    components: Vec<oxc_semantic::SymbolId>,
    /// The element names of the `<Dynamic>`s whose component is known ([`ModuleWalk::dynamic`]).
    resolved: Vec<oxc_span::Span>,
    /// The module's folded `const` strings ([`Folder`]).
    consts: FxHashMap<oxc_semantic::SymbolId, String>,
    /// The spans of the reads of `Function`, `setTimeout`, `setInterval` that run no string
    /// as code: `x instanceof Function`, a timer called with a function (review 3 B4).
    exempt: Vec<oxc_span::Span>,
    /// Parameters known to hold a function: a `new Promise` executor's `resolve`, `reject`.
    callbacks: Vec<oxc_semantic::SymbolId>,
    /// The `+` expressions that are an operand of another, folded with it.
    operands: rustc_hash::FxHashSet<oxc_span::Span>,
    /// The properties of a class value's object (`class={{ a: c }}`) or of a JSX spread's
    /// literal, whose keys the scan reads in place.
    spelled_keys: rustc_hash::FxHashSet<oxc_span::Span>,
}

/// The globals that run a string as code (review 3 B4): `eval` read in any way, `Function`
/// (called, constructed or passed), a timer handed a string.
const CODE_GLOBALS: [&str; 4] = ["eval", "Function", "setTimeout", "setInterval"];

/// The names Solid's dynamic component goes by: what it renders is chosen at run time.
const DYNAMIC: [&str; 3] = ["Dynamic", "createDynamic", "dynamic"];

/// The classes and ids an attribute or a key gives an element.
const CLASS_KEYS: [&str; 3] = ["class", "classname", "classlist"];

/// The symbols a module declares as functions: a function declaration, or a `const` bound to
/// an arrow or a function expression (what a `<Dynamic component={Local}>` renders is then this
/// module's JSX, which the scan reads).
struct Components {
    symbols: Vec<oxc_semantic::SymbolId>,
}

impl<'a> oxc_ast_visit::Visit<'a> for Components {
    fn visit_function(
        &mut self,
        function: &oxc_ast::ast::Function<'a>,
        flags: oxc_syntax::scope::ScopeFlags,
    ) {
        if function.is_declaration()
            && let Some(id) = &function.id
            && let Some(symbol) = id.symbol_id.get()
        {
            self.symbols.push(symbol);
        }
        oxc_ast_visit::walk::walk_function(self, function, flags);
    }

    fn visit_variable_declaration(&mut self, declaration: &oxc_ast::ast::VariableDeclaration<'a>) {
        if declaration.kind == oxc_ast::ast::VariableDeclarationKind::Const {
            for declarator in &declaration.declarations {
                if let oxc_ast::ast::BindingPattern::BindingIdentifier(id) = &declarator.id
                    && let Some(init) = &declarator.init
                    && matches!(
                        init.without_parentheses(),
                        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                    )
                    && let Some(symbol) = id.symbol_id.get()
                {
                    self.symbols.push(symbol);
                }
            }
        }
        oxc_ast_visit::walk::walk_variable_declaration(self, declaration);
    }
}

/// The words of a class or id value written as text: split at ASCII whitespace (the
/// browser's `classList`), and at any Unicode whitespace or U+FEFF (both compilers turn a
/// JSX class string's NBSP and the rest into a space, review 3 B2): every word either reading
/// gives.
fn words(text: &str, into: &mut Vec<Box<str>>) {
    let unicode = |c: char| c.is_whitespace() || c == '\u{feff}';
    into.extend(
        text.split_ascii_whitespace()
            .map(|word| word.to_ascii_lowercase().into_boxed_str()),
    );
    if text.contains(|c: char| unicode(c) && !c.is_ascii_whitespace()) {
        into.extend(
            text.split(unicode)
                .filter(|word| !word.is_empty())
                .map(|word| word.to_ascii_lowercase().into_boxed_str()),
        );
    }
}

/// A JSX attribute string's words: as written and as the compilers decode its HTML entities
/// (`class="&#98;locker"` gives `blocker`, review 3 B2).
fn attribute_words(text: &str, into: &mut Vec<Box<str>>) {
    words(text, into);
    if text.contains('&') {
        words(&htmlize::unescape(text), into);
    }
}

/// The names of an element's own key a write may set: `class`, `className`, `classList`
/// give classes (`.`), `id` ids (`#`), lowercased.
fn key_kind(key: &str) -> Option<char> {
    let key = key.to_ascii_lowercase();
    if CLASS_KEYS.contains(&key.as_str()) {
        Some('.')
    } else if key == "id" {
        Some('#')
    } else {
        None
    }
}

/// The strings the scan folds (review 3 B2: `el[k]` with `const k = "i" + "d"`): a string,
/// a number, a template whose holes fold, `+` of folded sides, a `const` bound to one. The
/// `const`s are read in two passes of the module in source order (a function's `const` may
/// read a later one); one that folds only after more passes is not folded, which only ever
/// opens more (an unfolded key of a write opens the names).
struct Folder<'s> {
    scoping: &'s oxc_semantic::Scoping,
    folded: FxHashMap<oxc_semantic::SymbolId, String>,
}

impl<'a> oxc_ast_visit::Visit<'a> for Folder<'_> {
    fn visit_variable_declaration(&mut self, declaration: &oxc_ast::ast::VariableDeclaration<'a>) {
        if declaration.kind == oxc_ast::ast::VariableDeclarationKind::Const {
            for declarator in &declaration.declarations {
                if let oxc_ast::ast::BindingPattern::BindingIdentifier(id) = &declarator.id
                    && let Some(init) = &declarator.init
                    && let Some(symbol) = id.symbol_id.get()
                    && !self.folded.contains_key(&symbol)
                    && let Some(value) = fold(init, self.scoping, &self.folded)
                {
                    self.folded.insert(symbol, value);
                }
            }
        }
        oxc_ast_visit::walk::walk_variable_declaration(self, declaration);
    }
}

/// The module's folded `const`s ([`Folder`]).
fn consts(
    program: &oxc_ast::ast::Program<'_>,
    scoping: &oxc_semantic::Scoping,
) -> FxHashMap<oxc_semantic::SymbolId, String> {
    let mut folder = Folder {
        scoping,
        folded: FxHashMap::default(),
    };
    for _ in 0..2 {
        oxc_ast_visit::Visit::visit_program(&mut folder, program);
    }
    folder.folded
}

/// The longest string [`fold`] gives: the keys it is read for are shorter, and the cap keeps
/// a doubling chain of `const`s linear.
const FOLD_CAP: usize = 64;

/// The string `expression` always gives, where the scan folds it ([`Folder`]).
fn fold(
    expression: &Expression<'_>,
    scoping: &oxc_semantic::Scoping,
    consts: &FxHashMap<oxc_semantic::SymbolId, String>,
) -> Option<String> {
    let mut text = String::new();
    fold_into(expression, scoping, consts, &mut text).then_some(text)
}

fn fold_into(
    expression: &Expression<'_>,
    scoping: &oxc_semantic::Scoping,
    consts: &FxHashMap<oxc_semantic::SymbolId, String>,
    text: &mut String,
) -> bool {
    let push = |part: &str, text: &mut String| {
        text.push_str(part);
        text.len() <= FOLD_CAP
    };
    match expression.without_parentheses().get_inner_expression() {
        Expression::StringLiteral(literal) => push(&literal.value.display().to_string(), text),
        Expression::NumericLiteral(number) => push(&number.value.to_string(), text),
        Expression::TemplateLiteral(template) => {
            for (index, quasi) in template.quasis.iter().enumerate() {
                let Some(cooked) = quasi.value.cooked.as_ref() else {
                    return false;
                };
                if !push(&cooked.display().to_string(), text) {
                    return false;
                }
                if let Some(hole) = template.expressions.get(index)
                    && !fold_into(hole, scoping, consts, text)
                {
                    return false;
                }
            }
            true
        }
        Expression::BinaryExpression(binary)
            if binary.operator == oxc_syntax::operator::BinaryOperator::Addition =>
        {
            fold_into(&binary.left, scoping, consts, text)
                && fold_into(&binary.right, scoping, consts, text)
        }
        Expression::Identifier(identifier) => identifier
            .reference_id
            .get()
            .and_then(|reference| scoping.get_reference(reference).symbol_id())
            .and_then(|symbol| consts.get(&symbol))
            .is_some_and(|value| push(value, text)),
        _ => false,
    }
}

impl ModuleWalk<'_> {
    /// The names a class or id value may give, into `into`: `false` where it may give a name
    /// the scan cannot spell. A string, a template whose holes sit between whitespace, a
    /// conditional's branches, `&&`'s right side (its left falsy: `0`, `false`, ...), `||`'s
    /// and `??`'s sides, an array's items and an object's keys (Solid 2's `class`), a literal.
    fn spelled(&mut self, value: &Expression<'_>, into: &mut Vec<Box<str>>) -> bool {
        use oxc_ast::ast::{
            ArrayExpressionElement, LogicalOperator, ObjectPropertyKind, PropertyKey,
        };
        match value.without_parentheses().get_inner_expression() {
            Expression::StringLiteral(literal) => {
                words(&literal.value.display().to_string(), into);
                true
            }
            Expression::TemplateLiteral(template) => {
                let last = template.quasis.len().saturating_sub(1);
                for (index, quasi) in template.quasis.iter().enumerate() {
                    let Some(cooked) = quasi.value.cooked.as_ref() else {
                        return false;
                    };
                    let text = cooked.display().to_string();
                    // A hole joined to a quasi's word makes a word the scan cannot spell.
                    let joins_before = index > 0
                        && !text.is_empty()
                        && !text.starts_with(|c: char| c.is_ascii_whitespace());
                    let joins_after = index < last
                        && !text.is_empty()
                        && !text.ends_with(|c: char| c.is_ascii_whitespace());
                    let empty_between = text.is_empty() && index > 0 && index < last;
                    if joins_before || joins_after || empty_between {
                        return false;
                    }
                    words(&text, into);
                }
                template
                    .expressions
                    .iter()
                    .all(|expression| self.spelled(expression, into))
            }
            Expression::ConditionalExpression(conditional) => {
                self.spelled(&conditional.consequent, into)
                    && self.spelled(&conditional.alternate, into)
            }
            Expression::LogicalExpression(logical) => {
                if logical.operator == LogicalOperator::And {
                    words("0 false nan null undefined", into);
                    self.spelled(&logical.right, into)
                } else {
                    self.spelled(&logical.left, into) && self.spelled(&logical.right, into)
                }
            }
            Expression::ArrayExpression(array) => {
                array.elements.iter().all(|element| match element {
                    ArrayExpressionElement::SpreadElement(_) => false,
                    ArrayExpressionElement::Elision(_) => true,
                    element => element
                        .as_expression()
                        .is_some_and(|element| self.spelled(element, into)),
                })
            }
            Expression::ObjectExpression(object) => {
                let key = |key: &PropertyKey<'_>, into: &mut Vec<Box<str>>| match key {
                    PropertyKey::StaticIdentifier(key) => {
                        words(&key.name, into);
                        true
                    }
                    PropertyKey::StaticStringLiteral(key) | PropertyKey::StringLiteral(key) => {
                        words(&key.value.display().to_string(), into);
                        true
                    }
                    PropertyKey::StaticNumericLiteral(key) | PropertyKey::NumericLiteral(key) => {
                        words(&key.value.to_string(), into);
                        true
                    }
                    _ => false,
                };
                object.properties.iter().all(|property| match property {
                    ObjectPropertyKind::ObjectProperty(property) => {
                        // Its key is a class name, read here: no write of a key.
                        self.spelled_keys.insert(property.span);
                        key(&property.key, into)
                    }
                    ObjectPropertyKind::MethodProperty(property) => {
                        self.spelled_keys.insert(property.span);
                        key(&property.key, into)
                    }
                    ObjectPropertyKind::SpreadProperty(_) => false,
                })
            }
            Expression::NumericLiteral(number) => {
                words(&number.value.to_string(), into);
                true
            }
            Expression::BooleanLiteral(_) | Expression::NullLiteral(_) => true,
            Expression::Identifier(identifier) => {
                identifier.name == "undefined" && self.unbound(identifier)
            }
            _ => false,
        }
    }

    /// String code (review 3 B4): it may branch on the build and write any style.
    fn runs_code(&mut self) {
        self.flags |= flags::STYLE | flags::BUILD;
    }

    /// A key the module reads or writes as a whole string (`el[k]`, `{ [k]: v }`, `"i" + "d"`):
    /// a class or id key opens those names, a code global's name runs code.
    fn folded_key(&mut self, key: &str) {
        if let Some(kind) = key_kind(key) {
            self.open(kind);
        }
        if CODE_GLOBALS.contains(&key) || key == "constructor" {
            self.runs_code();
        }
    }

    /// A computed key (`el[k] = v`, `{ [k]: v }`, `{ [k]: x } = el`): folded, the names it
    /// gives; a number, none; anything else, any (review 3 B2).
    fn computed_key(&mut self, key: &Expression<'_>) {
        if matches!(
            key.without_parentheses().get_inner_expression(),
            Expression::NumericLiteral(_)
        ) {
            return;
        }
        match fold(key, self.scoping, &self.consts) {
            Some(key) => self.folded_key(&key),
            None => self.names = Names::OPEN,
        }
    }

    /// An object literal's or a destructuring's key: a class or id key (`className`, `id`;
    /// a destructured `classList`, which writes through), or a computed one ([`Self::computed_key`]).
    fn property_key(&mut self, key: &oxc_ast::ast::PropertyKey<'_>) {
        use oxc_ast::ast::PropertyKey;
        match key {
            PropertyKey::StaticIdentifier(key) => self.folded_key(&key.name),
            PropertyKey::StaticStringLiteral(key) => {
                self.folded_key(&key.value.display().to_string());
            }
            PropertyKey::StaticNumericLiteral(_)
            | PropertyKey::StaticBigIntLiteral(_)
            | PropertyKey::PrivateIdentifier(_) => {}
            key => {
                if let Some(expression) = key.as_expression() {
                    self.computed_key(expression);
                }
            }
        }
    }

    /// Whether `expression` reads a `constructor` (`(() => {}).constructor`: `Function`).
    fn constructor(&self, expression: &Expression<'_>) -> bool {
        expression
            .without_parentheses()
            .get_inner_expression()
            .as_member_expression()
            .and_then(|member| match member {
                oxc_ast::ast::MemberExpression::ComputedMemberExpression(member) => {
                    fold(&member.expression, self.scoping, &self.consts)
                }
                member => member
                    .static_property_name()
                    .map(|name| name.as_str().unwrap_or("").to_owned()),
            })
            .is_some_and(|name| name == "constructor")
    }

    /// Whether `expression` is a function where it is read: an arrow, a function expression,
    /// a function the module declares (never reassigned), a known callback, a `.bind(...)`
    /// call (a string has no `bind`).
    fn is_function(&self, expression: &Expression<'_>) -> bool {
        match expression.without_parentheses().get_inner_expression() {
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => true,
            Expression::CallExpression(call) => call
                .callee
                .as_member_expression()
                .and_then(|member| member.static_property_name())
                .is_some_and(|name| name == "bind"),
            Expression::Identifier(identifier) => identifier
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                .is_some_and(|symbol| {
                    (self.components.contains(&symbol) || self.callbacks.contains(&symbol))
                        && !self
                            .scoping
                            .get_resolved_references(symbol)
                            .any(|reference| reference.is_write())
                }),
            _ => false,
        }
    }

    /// A class (`.`) or id (`#`) the module writes that may be any name.
    fn open(&mut self, kind: char) {
        if kind == '#' {
            self.names.ids = None;
        } else {
            self.names.classes = None;
        }
    }

    /// A class (`.`) or id (`#`) value the module writes: its names, or any.
    fn names_of(&mut self, kind: char, value: Option<&Expression<'_>>) {
        let mut found = Vec::new();
        let spelled = value.is_none_or(|value| self.spelled(value, &mut found));
        let names = if kind == '#' {
            &mut self.names.ids
        } else {
            &mut self.names.classes
        };
        match (spelled, names.as_mut()) {
            (true, Some(names)) => names.extend(found),
            _ => *names = None,
        }
    }

    /// Whether a `<Dynamic>` renders what the scan reads: its one attribute `component`, no
    /// spread, a string naming a tag no token flags (`<Dynamic component="span">`) or a
    /// function component the module declares and never reassigns.
    fn dynamic(&self, element: &oxc_ast::ast::JSXOpeningElement<'_>) -> bool {
        use oxc_ast::ast::{JSXAttributeItem, JSXAttributeName, JSXAttributeValue};
        let mut component = None;
        for item in &element.attributes {
            match item {
                JSXAttributeItem::Attribute(attribute) => match &attribute.name {
                    JSXAttributeName::Identifier(name) if name.name == "component" => {
                        if component.replace(&attribute.value).is_some() {
                            return false;
                        }
                    }
                    JSXAttributeName::Identifier(_) => {}
                    JSXAttributeName::NamespacedName(_) => return false,
                },
                JSXAttributeItem::SpreadAttribute(_) => return false,
            }
        }
        let tag = |tag: &str| {
            let opening = format!("<{tag}");
            !tag.is_empty()
                && tag
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
                && !STYLE_TOKENS.iter().any(|token| opening.contains(token))
        };
        match component {
            Some(Some(JSXAttributeValue::StringLiteral(literal))) => {
                tag(&literal.value.display().to_string())
            }
            Some(Some(JSXAttributeValue::ExpressionContainer(container))) => {
                match container
                    .expression
                    .as_expression()
                    .map(|expression| expression.without_parentheses().get_inner_expression())
                {
                    Some(Expression::StringLiteral(literal)) => {
                        tag(&literal.value.display().to_string())
                    }
                    Some(Expression::Identifier(identifier)) => identifier
                        .reference_id
                        .get()
                        .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                        .is_some_and(|symbol| {
                            self.components.contains(&symbol)
                                && !self
                                    .scoping
                                    .get_resolved_references(symbol)
                                    .any(|reference| reference.is_write())
                        }),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Whether `expression` (under parentheses, TypeScript wrappers and member chains) is
    /// rooted in a name the module does not bind.
    fn global_root(&self, expression: &oxc_ast::ast::Expression<'_>) -> bool {
        use oxc_ast::ast::Expression;
        let mut current = expression;
        loop {
            current = current.without_parentheses().get_inner_expression();
            match current {
                Expression::StaticMemberExpression(member) => current = &member.object,
                Expression::ComputedMemberExpression(member) => current = &member.object,
                Expression::ChainExpression(chain) => match chain.expression.as_member_expression()
                {
                    Some(member) => current = member.object(),
                    None => return false,
                },
                Expression::Identifier(identifier) => return self.unbound(identifier),
                _ => return false,
            }
        }
    }

    fn unbound(&self, identifier: &oxc_ast::ast::IdentifierReference<'_>) -> bool {
        identifier
            .reference_id
            .get()
            .is_none_or(|reference| self.scoping.get_reference(reference).symbol_id().is_none())
    }

    /// A specifier the module loads: a string it spells, or (anything else) unknown.
    fn load(&mut self, source: &oxc_ast::ast::Expression<'_>) {
        use oxc_ast::ast::Expression;
        match source.without_parentheses() {
            Expression::StringLiteral(literal) => {
                self.specifiers.push(literal.value.display().to_string())
            }
            Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
                match template
                    .quasis
                    .first()
                    .and_then(|quasi| quasi.value.cooked.as_ref())
                {
                    Some(cooked) => self.specifiers.push(cooked.display().to_string()),
                    None => self.flags |= flags::STYLE | flags::BUILD,
                }
            }
            _ => self.flags |= flags::STYLE | flags::BUILD,
        }
    }
}

impl<'a> oxc_ast_visit::Visit<'a> for ModuleWalk<'_> {
    // Types run nothing.
    fn visit_ts_type(&mut self, _: &oxc_ast::ast::TSType<'a>) {}
    fn visit_ts_interface_declaration(&mut self, _: &oxc_ast::ast::TSInterfaceDeclaration<'a>) {}
    fn visit_ts_type_alias_declaration(&mut self, _: &oxc_ast::ast::TSTypeAliasDeclaration<'a>) {}

    fn visit_import_declaration(&mut self, import: &oxc_ast::ast::ImportDeclaration<'a>) {
        if !import.import_kind.is_type() {
            self.specifiers
                .push(import.source.value.display().to_string());
            // `import { Dynamic as Pick }`: the scan reads `<Dynamic>` by its name only.
            for specifier in import.specifiers.iter().flatten() {
                if let oxc_ast::ast::ImportDeclarationSpecifier::ImportSpecifier(specifier) =
                    specifier
                {
                    let imported = specifier.imported.name();
                    if DYNAMIC.contains(&imported.as_str()) && specifier.local.name != imported {
                        self.flags |= flags::STYLE;
                    }
                }
            }
        }
    }

    fn visit_export_from_declaration(&mut self, export: &oxc_ast::ast::ExportFromDeclaration<'a>) {
        if !export.export_kind.is_type() {
            self.specifiers
                .push(export.source.value.display().to_string());
            for specifier in &export.specifiers {
                let local = specifier.local.name();
                if DYNAMIC.contains(&local.as_str()) && specifier.exported.name() != local {
                    self.flags |= flags::STYLE;
                }
            }
        }
    }

    fn visit_jsx_opening_element(&mut self, element: &oxc_ast::ast::JSXOpeningElement<'a>) {
        use oxc_ast::ast::{JSXAttributeItem, JSXElementName, ObjectPropertyKind, PropertyKey};
        match &element.name {
            JSXElementName::IdentifierReference(name)
                if DYNAMIC.contains(&name.name.as_str()) && self.dynamic(element) =>
            {
                self.resolved.push(name.span);
            }
            JSXElementName::MemberExpression(member)
                if DYNAMIC.contains(&member.property.name.as_str()) =>
            {
                self.flags |= flags::STYLE;
            }
            _ => {}
        }
        // A spread gives the keys it holds: an object literal's, spelled; anything else's, any.
        for item in &element.attributes {
            let JSXAttributeItem::SpreadAttribute(spread) = item else {
                continue;
            };
            let Expression::ObjectExpression(object) =
                spread.argument.without_parentheses().get_inner_expression()
            else {
                self.names = Names::OPEN;
                continue;
            };
            for property in &object.properties {
                let ObjectPropertyKind::ObjectProperty(property) = property else {
                    self.names = Names::OPEN;
                    continue;
                };
                // Its key is read here (an attribute the spread gives).
                self.spelled_keys.insert(property.span);
                let key = match &property.key {
                    PropertyKey::StaticIdentifier(key) => key.name.to_ascii_lowercase(),
                    PropertyKey::StaticStringLiteral(key) | PropertyKey::StringLiteral(key) => {
                        key.value.display().to_string().to_ascii_lowercase()
                    }
                    PropertyKey::StaticNumericLiteral(_) | PropertyKey::NumericLiteral(_) => {
                        continue;
                    }
                    _ => {
                        self.names = Names::OPEN;
                        continue;
                    }
                };
                if CLASS_KEYS.contains(&key.as_str()) {
                    self.names_of('.', Some(&property.value));
                } else if key == "id" {
                    self.names_of('#', Some(&property.value));
                }
            }
        }
        oxc_ast_visit::walk::walk_jsx_opening_element(self, element);
    }

    fn visit_jsx_attribute(&mut self, attribute: &oxc_ast::ast::JSXAttribute<'a>) {
        use oxc_ast::ast::{JSXAttributeName, JSXAttributeValue};
        let (name, namespaced) = match &attribute.name {
            JSXAttributeName::Identifier(name) => (name.name.to_ascii_lowercase(), false),
            JSXAttributeName::NamespacedName(name) => (name.name.name.to_ascii_lowercase(), true),
        };
        if name == "draggable" && !namespaced {
            self.draggable_attributes += 1;
        }
        // `<img onload="code">`: the compilers print a string handler into the markup, where
        // the browser runs it (review 3 B4).
        let handler = match &attribute.name {
            JSXAttributeName::Identifier(name) => name.name.to_ascii_lowercase().starts_with("on"),
            JSXAttributeName::NamespacedName(name) => {
                name.namespace.name.eq_ignore_ascii_case("on")
                    || name.name.name.to_ascii_lowercase().starts_with("on")
            }
        };
        if handler && matches!(attribute.value, Some(JSXAttributeValue::StringLiteral(_))) {
            self.runs_code();
        }
        let kind = if CLASS_KEYS.contains(&name.as_str()) {
            Some('.')
        } else if name == "id" {
            Some('#')
        } else {
            None
        };
        if let Some(kind) = kind {
            match (&attribute.value, namespaced) {
                (_, true) => self.open(kind),
                (None, false) => {}
                (Some(JSXAttributeValue::StringLiteral(literal)), false) => {
                    let names = if kind == '#' {
                        &mut self.names.ids
                    } else {
                        &mut self.names.classes
                    };
                    if let Some(names) = names {
                        attribute_words(&literal.value.display().to_string(), names);
                    }
                }
                (Some(JSXAttributeValue::ExpressionContainer(container)), false) => {
                    if let Some(expression) = container.expression.as_expression() {
                        self.names_of(kind, Some(expression));
                    }
                }
                (Some(_), false) => self.open(kind),
            }
        }
        oxc_ast_visit::walk::walk_jsx_attribute(self, attribute);
    }

    fn visit_string_literal(&mut self, literal: &oxc_ast::ast::StringLiteral<'a>) {
        // `el.setAttribute("class", …)`, `el["className"]`, `Reflect.set(el, "id", …)`.
        let value = literal.value.display().to_string().to_ascii_lowercase();
        if CLASS_KEYS.contains(&value.as_str()) {
            self.names.classes = None;
        } else if value == "id" {
            self.names.ids = None;
        }
    }

    fn visit_object_property(&mut self, property: &oxc_ast::ast::ObjectProperty<'a>) {
        // `Object.assign(el, { className })`, `{ id: "x" }`: a key that writes an element's
        // classes or id; a computed key the scan does not fold may be either (review 3 B2).
        // A class value's or a JSX spread's own keys are read where they stand.
        if !self.spelled_keys.contains(&property.span) {
            self.property_key(&property.key);
        }
        oxc_ast_visit::walk::walk_object_property(self, property);
    }

    fn visit_object_method_property(&mut self, property: &oxc_ast::ast::ObjectMethodProperty<'a>) {
        // `Object.assign(el, { get id() { … } })`.
        if !self.spelled_keys.contains(&property.span) {
            self.property_key(&property.key);
        }
        oxc_ast_visit::walk::walk_object_method_property(self, property);
    }

    fn visit_binding_property(&mut self, property: &oxc_ast::ast::BindingProperty<'a>) {
        // `const { classList } = el; classList.add("x")` (review 3 B2).
        self.property_key(&property.key);
        oxc_ast_visit::walk::walk_binding_property(self, property);
    }

    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &oxc_ast::ast::AssignmentTargetPropertyIdentifier<'a>,
    ) {
        if property.binding.name == "classList" {
            self.open('.');
        }
        oxc_ast_visit::walk::walk_assignment_target_property_identifier(self, property);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        property: &oxc_ast::ast::AssignmentTargetPropertyProperty<'a>,
    ) {
        self.property_key(&property.name);
        oxc_ast_visit::walk::walk_assignment_target_property_property(self, property);
    }

    fn visit_simple_assignment_target(
        &mut self,
        target: &oxc_ast::ast::SimpleAssignmentTarget<'a>,
    ) {
        // A write to a member, in any form (`=`, `+=`, `++`, a destructuring or `for (… of)`
        // target): `el.id`, `el.className`; `el[k]` with a key the scan does not fold, any
        // (review 3 B2).
        if let Some(member) = target.as_member_expression() {
            match member {
                oxc_ast::ast::MemberExpression::ComputedMemberExpression(member) => {
                    self.computed_key(&member.expression);
                }
                member => {
                    if let Some(name) = member.static_property_name() {
                        self.folded_key(name.as_str().unwrap_or(""));
                    }
                }
            }
        }
        oxc_ast_visit::walk::walk_simple_assignment_target(self, target);
    }

    fn visit_computed_member_expression(
        &mut self,
        member: &oxc_ast::ast::ComputedMemberExpression<'a>,
    ) {
        // `el[k].add("x")` with `const k = "class" + "List"`.
        if let Some(key) = fold(&member.expression, self.scoping, &self.consts) {
            self.folded_key(&key);
        }
        oxc_ast_visit::walk::walk_computed_member_expression(self, member);
    }

    fn visit_binary_expression(&mut self, binary: &oxc_ast::ast::BinaryExpression<'a>) {
        use oxc_syntax::operator::BinaryOperator;
        if binary.operator == BinaryOperator::Instanceof
            && let Expression::Identifier(right) = binary.right.without_parentheses()
            && right.name == "Function"
        {
            self.exempt.push(right.span);
        }
        if binary.operator == BinaryOperator::Addition {
            // A string built of parts, folded once at the top of its chain: `"i" + "d"`,
            // `"ev" + "al"`.
            if !self.operands.remove(&binary.span) {
                let mut text = String::new();
                if fold_into(&binary.left, self.scoping, &self.consts, &mut text)
                    && fold_into(&binary.right, self.scoping, &self.consts, &mut text)
                {
                    self.folded_key(&text);
                }
            }
            for side in [&binary.left, &binary.right] {
                if let Expression::BinaryExpression(inner) = side.without_parentheses()
                    && inner.operator == BinaryOperator::Addition
                {
                    self.operands.insert(inner.span);
                }
            }
        }
        oxc_ast_visit::walk::walk_binary_expression(self, binary);
    }

    fn visit_template_literal(&mut self, template: &oxc_ast::ast::TemplateLiteral<'a>) {
        let mut text = String::new();
        let whole = template.quasis.iter().enumerate().all(|(index, quasi)| {
            quasi.value.cooked.as_ref().is_some_and(|cooked| {
                text.push_str(&cooked.display().to_string());
                text.len() <= FOLD_CAP
            }) && template
                .expressions
                .get(index)
                .is_none_or(|hole| fold_into(hole, self.scoping, &self.consts, &mut text))
        });
        if whole {
            self.folded_key(&text);
        }
        oxc_ast_visit::walk::walk_template_literal(self, template);
    }

    fn visit_with_statement(&mut self, statement: &oxc_ast::ast::WithStatement<'a>) {
        // Its names resolve at run time (review 3 B4).
        self.runs_code();
        oxc_ast_visit::walk::walk_with_statement(self, statement);
    }

    fn visit_new_expression(&mut self, new: &oxc_ast::ast::NewExpression<'a>) {
        // `new Promise((resolve, reject) => …)`: both are functions.
        if let Expression::Identifier(callee) = new.callee.without_parentheses()
            && callee.name == "Promise"
            && self.unbound(callee)
            && let Some(executor) = new
                .arguments
                .first()
                .and_then(|argument| argument.as_expression())
        {
            let params = match executor.without_parentheses() {
                Expression::ArrowFunctionExpression(arrow) => Some(&arrow.params),
                Expression::FunctionExpression(function) => Some(&function.params),
                _ => None,
            };
            for param in params.into_iter().flat_map(|params| params.items.iter()) {
                if let oxc_ast::ast::BindingPattern::BindingIdentifier(id) = &param.pattern
                    && let Some(symbol) = id.symbol_id.get()
                {
                    self.callbacks.push(symbol);
                }
            }
        }
        if self.constructor(&new.callee) {
            self.runs_code();
        }
        oxc_ast_visit::walk::walk_new_expression(self, new);
    }

    fn visit_argument(&mut self, argument: &oxc_ast::ast::Argument<'a>) {
        // `Reflect.construct(f.constructor, ["code"])`.
        if let Some(expression) = argument.as_expression()
            && self.constructor(expression)
        {
            self.runs_code();
        }
        oxc_ast_visit::walk::walk_argument(self, argument);
    }

    fn visit_variable_declarator(&mut self, declarator: &oxc_ast::ast::VariableDeclarator<'a>) {
        if declarator
            .init
            .as_ref()
            .is_some_and(|init| self.constructor(init))
        {
            self.runs_code();
        }
        oxc_ast_visit::walk::walk_variable_declarator(self, declarator);
    }

    fn visit_static_member_expression(
        &mut self,
        member: &oxc_ast::ast::StaticMemberExpression<'a>,
    ) {
        // `el.className = …`, `el.classList.add(…)`; `web.Dynamic`.
        match member.property.name.as_str() {
            "className" | "classList" => self.names.classes = None,
            name if DYNAMIC.contains(&name) => self.flags |= flags::STYLE,
            _ => {}
        }
        oxc_ast_visit::walk::walk_static_member_expression(self, member);
    }

    fn visit_export_all_declaration(&mut self, export: &oxc_ast::ast::ExportAllDeclaration<'a>) {
        if !export.export_kind.is_type() {
            self.specifiers
                .push(export.source.value.display().to_string());
        }
    }

    fn visit_ts_import_equals_declaration(
        &mut self,
        import: &oxc_ast::ast::TSImportEqualsDeclaration<'a>,
    ) {
        if let oxc_ast::ast::TSModuleReference::ExternalModuleReference(reference) =
            &import.module_reference
            && !import.import_kind.is_type()
        {
            self.specifiers
                .push(reference.expression.value.display().to_string());
        }
    }

    fn visit_import_expression(&mut self, import: &oxc_ast::ast::ImportExpression<'a>) {
        self.load(&import.source);
        if let Some(options) = &import.options {
            self.visit_expression(options);
        }
    }

    fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
        use oxc_ast::ast::Expression;
        if let Expression::Identifier(callee) = call.callee.without_parentheses()
            && callee.name == "require"
            && self.unbound(callee)
        {
            match call
                .arguments
                .first()
                .and_then(|argument| argument.as_expression())
            {
                Some(source) => self.load(source),
                None => self.flags |= flags::STYLE | flags::BUILD,
            }
        }
        // A timer handed a function runs no string (review 3 B4): `setTimeout(() => …)`,
        // `window.setInterval(tick, 1000)`, `setTimeout(resolve)` in a promise's executor.
        let timer = match call.callee.without_parentheses() {
            Expression::Identifier(callee)
                if matches!(callee.name.as_str(), "setTimeout" | "setInterval")
                    && self.unbound(callee) =>
            {
                Some(callee.span)
            }
            Expression::StaticMemberExpression(member)
                if matches!(member.property.name.as_str(), "setTimeout" | "setInterval")
                    && self.global_root(&member.object) =>
            {
                Some(member.span)
            }
            _ => None,
        };
        if let Some(span) = timer
            && call.arguments.first().is_none_or(|first| {
                first
                    .as_expression()
                    .is_some_and(|first| self.is_function(first))
            })
        {
            self.exempt.push(span);
        }
        if self.constructor(&call.callee) {
            self.runs_code();
        }
        oxc_ast_visit::walk::walk_call_expression(self, call);
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        // `window.eval`, `globalThis.Function`, `self.setTimeout` not handed a function (review
        // 3 B4).
        if let Expression::StaticMemberExpression(member) = expression
            && CODE_GLOBALS.contains(&member.property.name.as_str())
            && self.global_root(&member.object)
            && !self.exempt.contains(&member.span)
        {
            self.runs_code();
        }
        // `import.meta.env.DEV` (a key both builds hold alike) and `import.meta.glob`: read.
        if let Some(member) = expression.as_member_expression()
            && let Some(key) = member.static_property_name()
        {
            let object = member.object().without_parentheses();
            if matches!(object, Expression::ImportMeta(_))
                && matches!(key.as_str(), Some("glob" | "globEager"))
            {
                return;
            }
            // `globalThis.JSON`: a global both builds hold alike.
            if let Expression::Identifier(global) = object
                && global.name == "globalThis"
                && self.unbound(global)
                && key
                    .as_str()
                    .is_some_and(|key| SHARED_GLOBALS.contains(&key))
            {
                return;
            }
            if let Some(inner) = object.as_member_expression()
                && matches!(
                    inner.object().without_parentheses(),
                    Expression::ImportMeta(_)
                )
                && inner
                    .static_property_name()
                    .is_some_and(|name| name.as_str() == Some("env"))
                && key.as_str().is_some_and(same_env_key)
            {
                return;
            }
        }
        match expression {
            Expression::ImportMeta(_) => self.flags |= flags::BUILD,
            Expression::UnaryExpression(unary)
                if unary.operator == oxc_syntax::operator::UnaryOperator::Typeof =>
            {
                if self.global_root(&unary.argument) {
                    self.flags |= flags::BUILD;
                }
                // `typeof name` never throws: the name is no read that may.
                if matches!(
                    unary.argument.without_parentheses().get_inner_expression(),
                    Expression::Identifier(_)
                ) {
                    return;
                }
            }
            Expression::BinaryExpression(binary)
                if binary.operator == oxc_syntax::operator::BinaryOperator::In
                    && self.global_root(&binary.right) =>
            {
                self.flags |= flags::BUILD;
            }
            _ => {}
        }
        oxc_ast_visit::walk::walk_expression(self, expression);
    }

    fn visit_identifier_reference(&mut self, identifier: &oxc_ast::ast::IdentifierReference<'a>) {
        // Solid's `Dynamic` used other than as a `<Dynamic>` the scan resolved.
        if DYNAMIC.contains(&identifier.name.as_str())
            && !self.resolved.contains(&identifier.span)
            && identifier
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
                .is_none_or(|symbol| self.scoping.symbol_flags(symbol).is_import())
        {
            self.flags |= flags::STYLE;
        }
        if CODE_GLOBALS.contains(&identifier.name.as_str())
            && self.unbound(identifier)
            && !self.exempt.contains(&identifier.span)
        {
            self.runs_code();
        }
        if self.unbound(identifier) && !SHARED_GLOBALS.contains(&identifier.name.as_str()) {
            self.flags |= flags::GLOBAL;
            // The global object read as a value: what it holds differs by build.
            if matches!(identifier.name.as_str(), "globalThis" | "global") {
                self.flags |= flags::BUILD;
            }
        }
    }

    fn visit_try_statement(&mut self, statement: &oxc_ast::ast::TryStatement<'a>) {
        self.flags |= flags::CATCHES;
        oxc_ast_visit::walk::walk_try_statement(self, statement);
    }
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

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

/// Why a plain stylesheet's text leaves the style picture unknown whatever the program's
/// elements carry, `None` when no declaration may decide a drag ([`stylesheet_rules`], every
/// rule counted as matching).
pub fn stylesheet_unknown(text: &str, import: &dyn Fn(&str) -> bool) -> Option<String> {
    match stylesheet_rules(text, import) {
        Err(why) => Some(why),
        Ok(rules) => rules.into_iter().next().map(|rule| rule.why),
    }
}

/// The rules of a plain stylesheet's text whose declarations may decide a drag
/// ([`declaration_unknown`]), each with the names its selectors require ([`StyleRule`]); `Err`
/// with why where the text is unknown whatever it selects: an at-rule that is not only a
/// wrapper ([`AT_RULES`]), an `@import` of a file the scan does not read (`import` answers
/// whether a target is a relative path under the root), a statement that is no declaration.
///
/// Read as CSS's tokenizer does (review lane-a B2): a comment only outside a string (a string
/// ends at its quote or a newline), an escape keeps the character it escapes, nothing in
/// parentheses or brackets ends a statement (`url(data:…;base64,…)`), and the end of the text
/// ends the statement and the blocks still open (`#a { pointer-events: none` applies). A
/// declaration is guarded by its innermost style rule's selectors (a nested rule's alone: the
/// names its parents require are not counted); one in an at-rule's block (`@font-face`, a
/// keyframe's `from`) or at the top may match anything.
pub fn stylesheet_rules(
    text: &str,
    import: &dyn Fn(&str) -> bool,
) -> Result<Vec<StyleRule>, String> {
    let mut rules: Vec<StyleRule> = Vec::new();
    let mut buffer = String::new();
    let mut depth = 0usize;
    // Per open block, its selectors' names (`None`: an at-rule's block).
    let mut blocks: Vec<Option<Vec<Vec<Box<str>>>>> = Vec::new();
    let mut chars = text.chars().peekable();
    let mut statement =
        |buffer: &str, blocks: &[Option<Vec<Vec<Box<str>>>>]| -> Result<(), String> {
            let Some(why) = statement_unknown(buffer.trim(), import)? else {
                return Ok(());
            };
            let selectors = blocks
                .iter()
                .rev()
                .find_map(|block| block.clone())
                .unwrap_or_else(|| vec![Vec::new()]);
            if rules.last().is_none_or(|last| last.selectors != selectors) {
                rules.push(StyleRule { why, selectors });
            }
            Ok(())
        };
    while let Some(ch) = chars.next() {
        match ch {
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = '\0';
                for next in chars.by_ref() {
                    if last == '*' && next == '/' {
                        break;
                    }
                    last = next;
                }
                buffer.push(' ');
            }
            '\\' => {
                buffer.push(ch);
                if let Some(escaped) = chars.next() {
                    buffer.push(escaped);
                }
            }
            '"' | '\'' => {
                buffer.push(ch);
                while let Some(next) = chars.next() {
                    if next == '\n' {
                        break;
                    }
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
            '(' | '[' => {
                depth += 1;
                buffer.push(ch);
            }
            ')' | ']' => {
                depth = depth.saturating_sub(1);
                buffer.push(ch);
            }
            '{' if depth == 0 => {
                let header = buffer.trim();
                if let Some(at_rule) = header.strip_prefix('@') {
                    let name = at_rule
                        .split(|c: char| c.is_whitespace() || c == '(')
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if !AT_RULES.contains(&name.as_str()) {
                        return Err(format!("the at-rule `@{name}`"));
                    }
                    blocks.push(None);
                } else {
                    blocks.push(Some(selector_names(header)));
                }
                buffer.clear();
            }
            ';' | '}' if depth == 0 => {
                statement(&buffer, &blocks)?;
                buffer.clear();
                if ch == '}' {
                    blocks.pop();
                }
            }
            _ => buffer.push(ch),
        }
    }
    statement(&buffer, &blocks)?;
    Ok(rules)
}

/// Per complex selector of a selector list, the class (`.x`) and id (`#y`) names its compounds
/// require, lowercased: those outside parentheses (`:not(.x)`, `:is(.x)` are not counted) and
/// brackets, and spelled with no escape. A selector that requires none may match anything.
pub fn selector_names(header: &str) -> Vec<Vec<Box<str>>> {
    let mut selectors = vec![Vec::new()];
    let mut depth = 0usize;
    let mut chars = header.chars().peekable();
    let mut quote = None;
    while let Some(ch) = chars.next() {
        if let Some(open) = quote {
            if ch == '\\' {
                chars.next();
            } else if ch == open {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '\\' => {
                chars.next();
            }
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => selectors.push(Vec::new()),
            '.' | '#' if depth == 0 => {
                let starts = chars.peek().is_some_and(|next| {
                    next.is_ascii_alphabetic() || *next == '_' || *next == '-' || !next.is_ascii()
                });
                if !starts {
                    continue;
                }
                let mut name = String::from(ch);
                let mut escaped = false;
                while let Some(&next) = chars.peek() {
                    if next.is_ascii_alphanumeric()
                        || next == '_'
                        || next == '-'
                        || !next.is_ascii()
                    {
                        name.push(next.to_ascii_lowercase());
                        chars.next();
                    } else if next == '\\' {
                        escaped = true;
                        chars.next();
                        chars.next();
                    } else {
                        break;
                    }
                }
                if !escaped && let Some(selector) = selectors.last_mut() {
                    selector.push(name.into_boxed_str());
                }
            }
            _ => {}
        }
    }
    selectors
}

/// [`stylesheet_rules`]'s statement: an at-rule's or a declaration. `Err`: unknown whatever it
/// selects; `Ok(Some)`: a declaration that may decide a drag.
fn statement_unknown(
    statement: &str,
    import: &dyn Fn(&str) -> bool,
) -> Result<Option<String>, String> {
    if let Some(at_rule) = statement.strip_prefix('@') {
        let mut words = at_rule.splitn(2, |c: char| c.is_whitespace());
        let name = words.next().unwrap_or("").to_ascii_lowercase();
        let rest = words.next().unwrap_or("").trim();
        match name.as_str() {
            "import" => {
                let target = import_target(rest);
                if !target.is_some_and(import) {
                    return Err(format!("`@import {rest}`"));
                }
                Ok(None)
            }
            "charset" | "layer" | "namespace" => Ok(None),
            _ => Err(format!("the at-rule `@{name}`")),
        }
    } else if statement.is_empty() {
        Ok(None)
    } else if !statement.contains(':') {
        Err(format!("`{statement}`"))
    } else {
        Ok(declaration_unknown(statement))
    }
}

/// Why one declaration (`property: value`) may decide whether a press on an element starts a
/// drag: neither [`HARMLESS`] nor box-preserving ([`box_preserving`]); a statement with no
/// colon is no declaration a plain stylesheet holds.
pub fn declaration_unknown(declaration: &str) -> Option<String> {
    let Some((property, value)) = declaration.split_once(':') else {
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
    if HARMLESS.contains(&base) || box_preserving(base, value) {
        None
    } else {
        Some(format!("the declaration of `{property}`"))
    }
}

/// Whether a declaration keeps every element in normal flow where it was, with a box no
/// smaller than its content's, and lets no box overlap another (review lane-a F3, review 3
/// B1; each proven in Chrome with the 9-point drag runner):
/// - a margin of non-negative lengths (`auto`);
/// - a padding whose vertical sides are `0` (an inline box's vertical padding overlaps the
///   line above and takes its presses); the horizontal sides any non-negative length;
/// - a border whose vertical sides draw nothing (`none`, `hidden`, a `0` width, a shorthand
///   with no style): an inline box's vertical border overlaps like its padding; the horizontal
///   sides and the colours any value;
/// - an outline (it takes no press), `box-sizing`, `text-align`;
/// - a `font-size` no smaller than one pixel: an absolute keyword, `larger`, a length of at
///   least 2px (`rem` at least 0.5: the root's own size has the same floor), an `em` or a
///   percentage of at least 1 (a smaller one compounds down nested elements to no box);
/// - a `line-height` of `normal` (the font's own ascent and descent: a number gives a line box
///   a large or tall font's content area overflows onto the line above);
/// - a list marker that is no image, `text-size-adjust`.
///
/// A value through `var()`, `calc()`, `env()`, `attr()` is not read (but for the outline,
/// `box-sizing`, `text-align`, which no value turns into an overlap, and a border's horizontal
/// sides).
pub fn box_preserving(property: &str, value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    let value = value
        .strip_suffix("!important")
        .unwrap_or(&value)
        .trim()
        .to_owned();
    let wide = |token: &str| {
        matches!(
            token,
            "inherit" | "initial" | "unset" | "revert" | "revert-layer"
        )
    };
    let number = |token: &str| -> Option<(f64, String)> {
        let token = token.strip_prefix('+').unwrap_or(token);
        let end = token
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(token.len());
        let unit = &token[end..];
        if end == 0 || !unit.chars().all(|c| c.is_ascii_alphabetic() || c == '%') {
            return None;
        }
        token[..end]
            .parse::<f64>()
            .ok()
            .map(|n| (n, unit.to_owned()))
    };
    let zero = |token: &str| number(token).is_some_and(|(n, _)| n == 0.0);
    let tokens: Vec<&str> = value.split_ascii_whitespace().collect();
    let lengths = |auto: bool| {
        !tokens.is_empty()
            && tokens
                .iter()
                .all(|token| wide(token) || (auto && *token == "auto") || number(token).is_some())
    };
    // The physical sides (`top`, `bottom`) and the logical ones (`block`) a property sets of
    // a box written horizontally (`writing-mode` is unknown): `Some(true)` vertical sides
    // among them, `Some(false)` horizontal ones only, `None` not a side of `prefix`.
    let side = |prefix: &str| -> Option<bool> {
        let rest = property.strip_prefix(prefix)?;
        match rest {
            "" | "-top" | "-bottom" | "-block" | "-block-start" | "-block-end" => Some(true),
            "-right" | "-left" | "-inline" | "-inline-start" | "-inline-end" => Some(false),
            _ => None,
        }
    };
    // The vertical values of a shorthand's 1 to 4 positional values (`padding`, `border-width`,
    // `border-style`) or of a logical pair (`padding-block`): the first and the third (or the
    // first again).
    let vertical = |tokens: &[&'_ str], shorthand: bool| -> Vec<String> {
        let pick: &[usize] = match (shorthand, tokens.len()) {
            (true, 1 | 2) => &[0],
            (true, _) => &[0, 2],
            (false, _) => &[0, 1],
        };
        pick.iter()
            .filter_map(|at| tokens.get(*at).map(|token| (*token).to_owned()))
            .collect()
    };
    const STYLES: [&str; 8] = [
        "solid", "dashed", "dotted", "double", "groove", "ridge", "inset", "outset",
    ];
    if property == "outline"
        || property
            .strip_prefix("outline")
            .is_some_and(|rest| matches!(rest, "-width" | "-style" | "-offset"))
        || matches!(property, "box-sizing" | "text-align" | "text-align-last")
    {
        return true;
    }
    // A border's sides: a horizontal one any value; a vertical one only where it draws
    // nothing.
    if let Some(rest) = property.strip_prefix("border") {
        let (sides, part) = if let Some(sides) = rest.strip_suffix("-width") {
            (sides, "width")
        } else if let Some(sides) = rest.strip_suffix("-style") {
            (sides, "style")
        } else {
            (rest, "")
        };
        let vertical_side = match sides {
            "" | "-top" | "-bottom" | "-block" | "-block-start" | "-block-end" => true,
            "-right" | "-left" | "-inline" | "-inline-start" | "-inline-end" => false,
            _ => return false,
        };
        if !vertical_side || tokens.iter().all(|token| wide(token)) && !tokens.is_empty() {
            return true;
        }
        if value.contains('(') {
            return false;
        }
        let positional = matches!(sides, "" | "-block");
        let shorthand = sides.is_empty();
        return match part {
            "width" => {
                let picked = if positional {
                    vertical(&tokens, shorthand)
                } else {
                    tokens.iter().map(|token| (*token).to_owned()).collect()
                };
                !picked.is_empty() && picked.iter().all(|token| zero(token))
            }
            "style" => {
                let picked = if positional {
                    vertical(&tokens, shorthand)
                } else {
                    tokens.iter().map(|token| (*token).to_owned()).collect()
                };
                !picked.is_empty()
                    && picked
                        .iter()
                        .all(|token| matches!(token.as_str(), "none" | "hidden"))
            }
            // `border: 1px solid red`: one width, one style, one colour for its sides.
            _ => {
                tokens
                    .iter()
                    .any(|token| matches!(*token, "none" | "hidden") || zero(token))
                    || !tokens.iter().any(|token| STYLES.contains(token))
            }
        };
    }
    if value.contains('(') {
        return false;
    }
    if side("margin").is_some() {
        return lengths(true);
    }
    if let Some(vertical_side) = side("padding") {
        if !lengths(false) {
            return false;
        }
        if !vertical_side {
            return true;
        }
        let picked = match property {
            "padding" => vertical(&tokens, true),
            "padding-block" => vertical(&tokens, false),
            _ => tokens.iter().map(|token| (*token).to_owned()).collect(),
        };
        return picked.iter().all(|token| wide(token) || zero(token));
    }
    match property {
        "font-size" => {
            wide(&value)
                || matches!(
                    value.as_str(),
                    "xx-small"
                        | "x-small"
                        | "small"
                        | "medium"
                        | "large"
                        | "x-large"
                        | "xx-large"
                        | "xxx-large"
                        | "larger"
                )
                || number(&value).is_some_and(|(size, unit)| {
                    let pixels = match unit.as_str() {
                        "px" => size,
                        "pt" => size * 4.0 / 3.0,
                        "pc" => size * 16.0,
                        "in" => size * 96.0,
                        "cm" => size * 96.0 / 2.54,
                        "mm" => size * 96.0 / 25.4,
                        "q" => size * 96.0 / 101.6,
                        "rem" => size * 4.0,
                        "em" => size * 2.0,
                        "%" => size / 50.0,
                        _ => 0.0,
                    };
                    pixels >= 2.0
                })
        }
        "line-height" => wide(&value) || value == "normal",
        "list-style" | "list-style-type" | "list-style-position" => true,
        "list-style-image" => value == "none" || wide(&value),
        "text-size-adjust" => true,
        _ => false,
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
/// token (but `style` and `<link`, read apart), a [`BUILD_TOKENS`] one, an anchor or
/// `draggable`; a `<base>`; a script it loads that the scan does not read (`script` answers
/// for a local `src`); an inline script whose [`scan_module`] flags any of those, or an import
/// map; a stylesheet it links that the scan does not read (`stylesheet` answers for a local
/// `href`); a `<style>` element's or `style` attribute's declaration that is not
/// [`HARMLESS`]. Tags and attributes are read as HTML's tokenizer does ([`tags`], review lane-a
/// B2): an unquoted value, spaces around `=`, any case; a value holding a character reference
/// (`&colon;`) is not read.
pub fn page_unknown(
    text: &str,
    stylesheet: &dyn Fn(&str) -> bool,
    script: &dyn Fn(&str) -> bool,
) -> Option<String> {
    match page_styles(text, stylesheet, script) {
        Err(why) => Some(why),
        Ok((rules, _)) => rules.into_iter().next().map(|rule| rule.why),
    }
}

/// [`page_unknown`]'s reading of a page: `Err` with why where it is unknown whatever its rules
/// select; else the rules of its `<style>` elements and `style` attributes that may decide a
/// drag ([`stylesheet_rules`]: an attribute's may match anything) and the class and id names
/// its elements and inline scripts may carry ([`Names`]).
pub fn page_styles(
    text: &str,
    stylesheet: &dyn Fn(&str) -> bool,
    script: &dyn Fn(&str) -> bool,
) -> Result<(Vec<StyleRule>, Names), String> {
    let mut rules = Vec::new();
    let mut names = Names::default();
    let lower = text.to_ascii_lowercase();
    if let Some(token) = STYLE_TOKENS
        .iter()
        .filter(|token| !matches!(**token, "style" | "<link"))
        .find(|token| lower.contains(*token))
    {
        return Err(format!("`{token}` in a page"));
    }
    if lower.contains("draggable") {
        return Err("`draggable` in a page".to_owned());
    }
    if BUILD_TOKENS.iter().any(|token| lower.contains(token)) {
        return Err("a page's script".to_owned());
    }
    for tag in tags(text) {
        if let Some(style) = tag.attribute("style") {
            let Some(style) = readable(style) else {
                return Err("a `style` attribute the scan does not read".to_owned());
            };
            rules.extend(stylesheet_rules(&format!("x{{{style}}}"), &|_| false)?);
        }
        for (attribute, kind) in [("class", '.'), ("id", '#')] {
            if let Some(value) = tag.attribute(attribute) {
                let list = if kind == '#' {
                    &mut names.ids
                } else {
                    &mut names.classes
                };
                match (readable(value), list.as_mut()) {
                    (Some(value), Some(list)) => words(value, list),
                    (None, _) => *list = None,
                    _ => {}
                }
            }
        }
        match tag.name.as_str() {
            "base" => return Err("a page's `<base>`".to_owned()),
            "script" => {
                if let Some(src) = tag.attribute("src") {
                    if !readable(src).is_some_and(script) {
                        return Err("a script a page loads that is not read".to_owned());
                    }
                    continue;
                }
                let kind = tag
                    .attribute("type")
                    .flatten()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let runs = matches!(
                    kind.as_str(),
                    "" | "module"
                        | "text/javascript"
                        | "application/javascript"
                        | "text/ecmascript"
                        | "application/ecmascript"
                        | "text/jscript"
                        | "text/livescript"
                        | "application/x-javascript"
                        | "text/x-javascript"
                );
                if kind == "importmap" {
                    return Err("a page's import map".to_owned());
                }
                if runs {
                    let scanned = scan_module(tag.content.unwrap_or(""), SourceType::mjs());
                    if scanned.flags & (flags::STYLE | flags::BUILD | flags::DRAGGABLE) != 0 {
                        return Err("a page's script".to_owned());
                    }
                    names.merge(&scanned.names);
                }
            }
            "link" => {
                let rel = tag
                    .attribute("rel")
                    .flatten()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if rel.split_ascii_whitespace().any(|rel| rel == "stylesheet")
                    && !readable(tag.attribute("href").flatten()).is_some_and(stylesheet)
                {
                    return Err("a stylesheet a page links that is not read".to_owned());
                }
            }
            "style" => rules.extend(stylesheet_rules(tag.content.unwrap_or(""), &|_| false)?),
            _ => {}
        }
    }
    names.sort();
    Ok((rules, names))
}

/// An attribute's value the scan reads: written, holding no character reference.
fn readable(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.contains('&'))
}

/// A start tag of an HTML page ([`tags`]).
#[derive(Debug)]
pub struct Tag<'t> {
    /// Its name, lowercased.
    pub name: String,
    /// Its attributes, names lowercased, values as written (`None`: no `=`).
    pub attributes: Vec<(String, Option<&'t str>)>,
    /// A raw text element's content (`script`, `style`, ...).
    pub content: Option<&'t str>,
}

impl<'t> Tag<'t> {
    /// The first attribute named `name` (HTML drops a repeated one): `Some(None)` bare.
    pub fn attribute(&self, name: &str) -> Option<Option<&'t str>> {
        self.attributes
            .iter()
            .find(|(attribute, _)| attribute == name)
            .map(|(_, value)| *value)
    }
}

/// The start tags of an HTML page, as HTML's tokenizer reads them: comments, doctypes and
/// end tags skipped; attribute names up to whitespace, `/`, `>` or `=`; spaces around `=`; a
/// value quoted with `"` or `'`, or unquoted up to whitespace or `>`; the content of a raw
/// text element (`script`, `style`, `textarea`, `title`, `xmp`, `noembed`, `noframes`) up
/// to its end tag, never read as tags.
pub fn tags(text: &str) -> Vec<Tag<'_>> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    let skip_to = |from: usize, needle: &str| {
        text[from..]
            .find(needle)
            .map_or(text.len(), |end| from + end + needle.len())
    };
    while let Some(open) = text[at..].find('<').map(|open| at + open) {
        at = open + 1;
        if text[open..].starts_with("<!--") {
            at = skip_to(open + 4, "-->");
            continue;
        }
        match bytes.get(open + 1) {
            Some(b'!' | b'?' | b'/') => {
                at = skip_to(open + 1, ">");
                continue;
            }
            Some(byte) if byte.is_ascii_alphabetic() => {}
            _ => continue,
        }
        let mut cursor = open + 1;
        while cursor < bytes.len()
            && !bytes[cursor].is_ascii_whitespace()
            && !matches!(bytes[cursor], b'/' | b'>')
        {
            cursor += 1;
        }
        let name = text[open + 1..cursor].to_ascii_lowercase();
        let mut attributes = Vec::new();
        loop {
            while cursor < bytes.len()
                && (bytes[cursor].is_ascii_whitespace() || bytes[cursor] == b'/')
            {
                cursor += 1;
            }
            if cursor >= bytes.len() || bytes[cursor] == b'>' {
                cursor += 1;
                break;
            }
            let start = cursor;
            cursor += 1;
            while cursor < bytes.len()
                && !bytes[cursor].is_ascii_whitespace()
                && !matches!(bytes[cursor], b'/' | b'>' | b'=')
            {
                cursor += 1;
            }
            let attribute = text[start..cursor].to_ascii_lowercase();
            let mut after = cursor;
            while after < bytes.len() && bytes[after].is_ascii_whitespace() {
                after += 1;
            }
            if bytes.get(after) != Some(&b'=') {
                attributes.push((attribute, None));
                continue;
            }
            cursor = after + 1;
            while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
            let value = match bytes.get(cursor) {
                Some(&quote @ (b'"' | b'\'')) => {
                    let end = text[cursor + 1..]
                        .find(quote as char)
                        .map_or(text.len(), |end| cursor + 1 + end);
                    let value = &text[cursor + 1..end];
                    cursor = (end + 1).min(text.len());
                    value
                }
                _ => {
                    let start = cursor;
                    while cursor < bytes.len()
                        && !bytes[cursor].is_ascii_whitespace()
                        && bytes[cursor] != b'>'
                    {
                        cursor += 1;
                    }
                    &text[start..cursor]
                }
            };
            attributes.push((attribute, Some(value)));
        }
        at = cursor.min(text.len());
        let content = if matches!(
            name.as_str(),
            "script" | "style" | "textarea" | "title" | "xmp" | "noembed" | "noframes"
        ) {
            let close = format!("</{name}");
            let end = text[at..]
                .to_ascii_lowercase()
                .find(&close)
                .map_or(text.len(), |end| at + end);
            let content = &text[at..end];
            at = skip_to(end, ">");
            Some(content)
        } else {
            None
        };
        found.push(Tag {
            name,
            attributes,
            content,
        });
    }
    found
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
        assert_eq!(
            scan_source("import x from 'kobalte';"),
            flags::STYLE | flags::BUILD
        );
        assert_eq!(
            scan_source("const m = await import(name);"),
            flags::STYLE | flags::BUILD
        );
        assert_eq!(scan_source("import './app.css';"), 0);
        assert_eq!(
            scan_source("<div style={{ color: 'red' }} />"),
            flags::STYLE
        );
        // An anchor is an ancestor at most: it decides no drag the same way in both states
        // (review lane-a F3).
        assert_eq!(scan_source("<a href=\"/\">x</a>"), 0);
        assert_eq!(scan_source("<A href=\"/\">x</A>"), flags::GLOBAL);
        assert_eq!(scan_source("<aside>x</aside>"), 0);
        assert_eq!(
            scan_source("if (isServer) {}"),
            flags::BUILD | flags::GLOBAL
        );
        assert_eq!(scan_source("<img draggable={false} />"), 0);
        assert_eq!(scan_source("<div DRAGGABLE=\"true\"><img /></div>"), 0);
        assert_eq!(
            scan_source("export const f = (el) => { el.draggable = true; };"),
            flags::DRAGGABLE
        );
        assert_eq!(
            scan_source("<img attr:draggable=\"true\" />"),
            flags::DRAGGABLE
        );
        assert_eq!(
            scan_source("const d = \"draggable\"; <img draggable />"),
            flags::DRAGGABLE
        );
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
        let all = |_: &str| true;
        assert_eq!(
            page_unknown(
                "<html><body><div id=\"root\"></div><script type=\"module\" src=\"/src/index.jsx\"></script></body></html>",
                &none,
                &all
            ),
            None
        );
        assert!(page_unknown("<body hidden>", &none, &all).is_some());
        assert!(
            page_unknown("<style>#root { pointer-events: none }</style>", &none, &all).is_some()
        );
        assert!(page_unknown("<div style=\"display: none\"></div>", &none, &all).is_some());
        assert_eq!(
            page_unknown("<div style=\"color: red\"></div>", &none, &all),
            None
        );
        assert!(
            page_unknown(
                "<link rel=\"stylesheet\" href=\"https://x/y.css\">",
                &none,
                &all
            )
            .is_some()
        );
        assert_eq!(
            page_unknown("<link rel=\"stylesheet\" href=\"/app.css\">", &all, &all),
            None
        );
    }

    /// Review lane-a B2: HTML's tokenizer, not a text search.
    /// Review lane-a F3: the class and id names a module may give an element.
    #[test]
    fn names_from_the_tree() {
        let names = |text: &str| scan_any(text).names;
        let spelled = |classes: &[&str], ids: &[&str]| Names {
            classes: Some(classes.iter().map(|name| (*name).into()).collect()),
            ids: Some(ids.iter().map(|name| (*name).into()).collect()),
        };
        assert_eq!(
            names(
                "<div class=\"A b\" id=\"Root\"><i className={c ? \"x\" : `y ${d ? \"z\" : \"\"}`} /></div>"
            ),
            spelled(&["", "a", "b", "x", "y", "z"][1..], &["root"])
        );
        assert_eq!(
            names("<div class={{ on: c, \"two words\": d }} {...{ id: \"k\" }} />"),
            spelled(&["on", "two", "words"], &["k"])
        );
        for text in [
            "<div class={props.c} />",
            "<div class={`x-${c}`} />",
            "<div class={`${a}${b}`} />",
            "<div {...props} />",
            "<div class={{ [k]: true }} />",
            "<div attr:class=\"a\" />",
            "el.className = \"a\";",
            "el.classList.add(k);",
            "Object.assign(el, { className: k });",
            "el.setAttribute(\"class\", k);",
            "import { A } from \"@solidjs/router\";",
        ] {
            assert_eq!(names(text).classes, None, "{text}");
        }
        for text in ["<div id={useId()} />", "el.id = k;", "<div {...rest} />"] {
            assert_eq!(names(text).ids, None, "{text}");
        }
        let sorted = |mut names: Names| {
            names.sort();
            names
        };
        // Review 3 B2: JSX strings decoded as the compilers decode them, class whitespace
        // split as they split it (NBSP, U+FEFF) and as the browser does.
        assert_eq!(
            names("<div class=\"&#98;locker x&nbsp;y\" id=\"&#98;ox\" />"),
            sorted(spelled(
                &["&#98;locker", "blocker", "x&nbsp;y", "x\u{a0}y", "x", "y"],
                &["&#98;ox", "box"]
            ))
        );
        assert_eq!(
            names("<div class=\"blocker\u{a0}x a\u{feff}b\" />"),
            sorted(spelled(
                &["blocker\u{a0}x", "blocker", "x", "a\u{feff}b", "a", "b"],
                &[]
            ))
        );
        // Writes the scan cannot spell: an `id` key, a computed key or write it does not fold
        // (or folds to a class or id key), a destructured `className`, `classList` or `id`.
        for text in [
            "<div ref={el => Object.assign(el, { id: \"blocker\" })} />",
            "Object.assign(el, { get id() { return \"blocker\"; } });",
            "Object.assign(el, { \"id\": \"blocker\" });",
            "const k = \"i\" + \"d\"; export const f = (el) => { el[k] = \"blocker\"; };",
            "const a = \"i\"; const k = `${a}d`; export const f = (el) => { el[k] = \"blocker\"; };",
            "export const f = (el, k) => { el[k] = \"blocker\"; };",
            "export const f = (el, k) => { [el[k]] = [\"blocker\"]; };",
            "export const f = (el, k) => Object.assign(el, { [k]: \"blocker\" });",
            "export const f = (el) => { ({ id: el.id } = { id: \"blocker\" }); };",
            "export const f = (el) => { for (el.id of [\"blocker\"]); };",
            "export const f = ({ id }) => id;",
        ] {
            assert_eq!(names(text).ids, None, "{text}");
        }
        for text in [
            "export const f = (el) => { const { classList } = el; classList.add(\"blocker\"); };",
            "export const f = (el) => { let c; ({ classList: c } = el); c.add(\"blocker\"); };",
            "export const f = (el) => { let classList; ({ classList } = el); classList.add(\"x\"); };",
            "const k = \"class\" + \"List\"; export const f = (el) => el[k].add(\"blocker\");",
            "export const f = (el) => el[\"class\" + \"Name\"] = \"blocker\";",
            "export const f = (el, k) => { el[k] = \"blocker\"; };",
        ] {
            assert_eq!(names(text).classes, None, "{text}");
        }
        // Keys that write no class or id stay spelled.
        for text in [
            "export const f = (list) => { list[0] = 1; };",
            "export const o = { name: \"x\", [1]: 2 };",
            "const k = \"title\"; export const f = (el) => { el[k] = \"x\"; };",
            "<div class={{ id: true }} {...{ title: \"x\" }} />",
        ] {
            let scanned = names(text);
            assert!(scanned.classes.is_some() && scanned.ids.is_some(), "{text}");
        }
        assert_eq!(names("<div class=").classes, None);
    }

    /// Review lane-a F3: `<Dynamic>` whose component the scan reads.
    #[test]
    fn dynamic_components_from_the_tree() {
        let head = "import { Dynamic } from \"@solidjs/web\";\nconst Local = () => <i />;\nfunction Other() { return <b />; }\n";
        for (jsx, flags) in [
            ("<Dynamic component={Local} />", 0),
            ("<Dynamic component={Other} />", 0),
            ("<Dynamic component=\"span\" />", 0),
            ("<Dynamic component={\"p\"} />", 0),
            ("<Dynamic component=\"dialog\" />", flags::STYLE),
            ("<Dynamic component=\"my-el\" />", flags::STYLE),
            ("<Dynamic component={props.c} />", flags::STYLE),
            ("<Dynamic component={Local} {...props} />", flags::STYLE),
            (
                "<Dynamic component={Local} component={Other} />",
                flags::STYLE,
            ),
            ("<Dynamic />", flags::STYLE),
        ] {
            let text = format!("{head}export const App = (props) => {jsx};");
            assert_eq!(scan_source(&text) & flags::STYLE, flags, "{jsx}");
        }
        for text in [
            "import { Dynamic as D } from \"@solidjs/web\";",
            "import * as web from \"@solidjs/web\"; <web.Dynamic component=\"b\" />;",
            "import * as web from \"@solidjs/web\"; const D = web.Dynamic;",
            "import { createDynamic } from \"@solidjs/web\"; createDynamic(() => \"b\", {});",
            "export { Dynamic as D } from \"@solidjs/web\";",
        ] {
            assert_eq!(scan_source(text) & flags::STYLE, flags::STYLE, "{text}");
        }
        // A module's own `dynamic` is no Solid's.
        assert_eq!(scan_source("const dynamic = 1; export default dynamic;"), 0);
    }

    /// Review lane-a F3: rules guarded by the names their selectors need, box-preserving
    /// declarations.
    #[test]
    fn style_rules_and_their_selectors() {
        let none = |_: &str| false;
        let names = |header: &str| -> Vec<Vec<String>> {
            selector_names(header)
                .into_iter()
                .map(|selector| selector.into_iter().map(String::from).collect())
                .collect()
        };
        assert_eq!(
            names(".A .b:hover, #Id > img, img:not(.c), [class~=\"d\"], .e\\:f, :is(.g)"),
            vec![
                vec![".a".to_owned(), ".b".to_owned()],
                vec!["#id".to_owned()],
                vec![],
                vec![],
                vec![],
                vec![],
            ]
        );
        assert_eq!(names("50.5%"), vec![Vec::<String>::new()]);
        for declaration in [
            "margin: 0 auto",
            "margin-inline-start: 1.5rem !important",
            "padding: 0",
            // Review 3 B1: the horizontal sides of a padding or a border, a vertical one that
            // draws nothing; a font no smaller than a pixel; `line-height: normal`.
            "padding: 0 200px",
            "padding: 0 1em 0 2em",
            "padding-left: 1.5rem",
            "padding-inline: 4px 8px",
            "padding-block: 0",
            "border-left: 200px solid",
            "border-inline: 3px dashed var(--line)",
            "border: 200px",
            "border: 0 solid",
            "border: none",
            "border-top: 2px hidden red",
            "border-width: 0 200px",
            "border-width: 0 4px 0",
            "border-style: none solid",
            "border-bottom-width: 0",
            "border: inherit",
            "box-sizing: border-box",
            "font-size: 16px",
            "font-size: 2px",
            "font-size: 1.5pt",
            "font-size: 0.5rem",
            "font-size: 1em",
            "font-size: 100%",
            "font-size: larger",
            "font-size: xx-small",
            "line-height: normal",
            "line-height: inherit",
            "text-align: center",
            "list-style: none",
            "outline: 2000px solid red",
            "outline: none",
            "-webkit-text-size-adjust: 100%",
        ] {
            assert_eq!(declaration_unknown(declaration), None, "{declaration}");
        }
        for declaration in [
            "margin: -4px",
            "margin: var(--gap)",
            // Review 3 B1 (Chrome, 9 points: an inline box's vertical padding or border takes
            // the presses of the line above; a large font's content area overflows a line
            // box of `line-height: 1`; a font under a pixel leaves no box).
            "padding: 200px",
            "padding: 0 0 1px",
            "padding-top: 4px",
            "padding-block: 0 4px",
            "padding-block-end: 1px",
            "border: 1px solid var(--line)",
            "border: 200px solid",
            "border-bottom: 1px solid #ccc",
            "border-block: thin dotted",
            "border-top-width: 1px",
            "border-bottom-width: thick",
            "border-width: 200px",
            "border-width: 0 0 1px",
            "border-style: solid",
            "border-style: none none solid",
            "border-block-start-style: dashed",
            "border: solid",
            "font-size: 0.0001px",
            "font-size: 1px",
            "font-size: 0.4rem",
            "font-size: 0.9em",
            "font-size: 62.5%",
            "font-size: smaller",
            "font-size: 2vw",
            "line-height: 1",
            "line-height: 1.5",
            "line-height: 120%",
            "margin-top: calc(1px - 2em)",
            "font-size: 0",
            "line-height: 0.9",
            "line-height: 12px",
            "list-style: url(x.png)",
            "list-style-image: url(x.png)",
            "border-radius: 50%",
            "border-image: url(x.png) 30",
            "width: 10px",
            "font: 12px/1 serif",
        ] {
            assert!(declaration_unknown(declaration).is_some(), "{declaration}");
        }
        let rules = stylesheet_rules(
            ".a { color: red } .b, .c img { display: none } @media (x) { #d { position: fixed } } .e { .f { inset: 0 } } img { margin: 0 }",
            &none,
        )
        .unwrap();
        let selectors: Vec<_> = rules
            .iter()
            .map(|rule| {
                rule.selectors
                    .iter()
                    .map(|selector| {
                        selector
                            .iter()
                            .map(|name| name.to_string())
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(
            selectors,
            vec![
                vec![vec![".b".to_owned()], vec![".c".to_owned()]],
                vec![vec!["#d".to_owned()]],
                vec![vec![".f".to_owned()]],
            ]
        );
        assert!(
            stylesheet_rules("@font-face { src: url(x.woff) }", &none).is_ok_and(|rules| {
                rules.len() == 1 && rules[0].selectors == vec![Vec::<Box<str>>::new()]
            })
        );
        // The scan: a rule applies unless a name each selector needs is carried by no element.
        let mut scan = ProgramScan::bare("/app");
        scan.rules = rules;
        let own = |classes: &[&str], ids: &[&str]| Names {
            classes: Some(classes.iter().map(|name| (*name).into()).collect()),
            ids: Some(ids.iter().map(|name| (*name).into()).collect()),
        };
        assert!(scan.styles_known(Some("/app/a.jsx"), &own(&["a", "e"], &[])));
        assert!(!scan.styles_known(Some("/app/a.jsx"), &own(&["c"], &[])));
        assert!(!scan.styles_known(Some("/app/a.jsx"), &own(&[], &["d"])));
        assert!(!scan.styles_known(Some("/app/a.jsx"), &own(&["f"], &[])));
        assert!(!scan.styles_known(Some("/app/a.jsx"), &Names::OPEN));
        assert!(!scan.styles_known(
            Some("/app/a.jsx"),
            &Names {
                classes: Some(Vec::new()),
                ids: None
            }
        ));
        // Another module's names count; the checked module's copy on disk does not.
        scan.names = vec![
            ("/app/a.jsx".into(), own(&["b"], &[])),
            ("/app/b.jsx".into(), own(&["a"], &[])),
        ];
        assert!(scan.styles_known(Some("/app/a.jsx"), &own(&[], &[])));
        scan.names[1].1 = own(&["b"], &[]);
        assert!(!scan.styles_known(Some("/app/a.jsx"), &own(&[], &[])));
        // A page's elements and scripts.
        let (rules, names) = page_styles(
            "<style>.x { display: none }</style><div class=\"y\" id=\"root\"></div><script type=\"module\">document.body.className = \"z\";</script>",
            &none,
            &none,
        )
        .unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(names.classes, None);
        assert_eq!(names.ids, Some(vec!["root".into()]));
    }

    #[test]
    fn pages_as_html_reads_them() {
        let none = |_: &str| false;
        let all = |_: &str| true;
        for page in [
            // s-unquoted, css-html-display.
            "<div id=root style=display:none></div>",
            "<div id=root style = display:none></div>",
            "<div id=root STYLE = 'display: none'></div>",
            "<div style=\"display&colon;none\"></div>",
            "<link rel=stylesheet href=/dist/x.css>",
            "<link REL = \"Stylesheet preload\" href = '/x.css'>",
            "<script type=module src=/elsewhere.js></script>",
            "<script>document.body.style.display = 'none'</script>",
            "<script type=module>import /* x */ 'theme'</script>",
            "<script type=importmap>{}</script>",
            "<base href=/app/>",
        ] {
            let scripts = |target: &str| target != "/elsewhere.js";
            let stylesheets = |target: &str| target == "/app.css";
            assert!(
                page_unknown(page, &stylesheets, &scripts).is_some(),
                "{page}"
            );
        }
        for page in [
            "<!-- <div style=display:none> --><p>x</p>",
            "<script type=\"application/ld+json\">{\"a\": 1}</script>",
            "<div data-x=\"style=display:none\"></div>",
            "<title><div style=display:none></title>",
        ] {
            assert_eq!(page_unknown(page, &none, &all), None, "{page}");
        }
    }

    /// Review lane-a B2: CSS's tokenizer.
    #[test]
    fn stylesheets_as_css_reads_them() {
        let none = |_: &str| false;
        for sheet in [
            // css-eof: the end of the text closes the block.
            "#handle { pointer-events: none",
            "#handle { color: red; pointer-events: none",
            // s-comment: a comment opens only outside a string.
            ".a{font-family:\"/*\"} #handle{pointer-events:none} .b{font-family:\"*/\"}",
            "#a { pointer\\-events: none }",
            ".a { background: url(data:image/png;base64,AAA); display: none }",
        ] {
            assert!(stylesheet_unknown(sheet, &none).is_some(), "{sheet}");
        }
        for sheet in [
            ".a { background: url(data:image/png;base64,AAA) }",
            ".a { font-family: \"x;y}\" }",
            "/* #a { display: none } */ .a { color: red }",
            ".a { color: red",
        ] {
            assert_eq!(stylesheet_unknown(sheet, &none), None, "{sheet}");
        }
    }

    /// Review lane-a B1: a build branch in any spelling, from the syntax tree.
    #[test]
    fn build_branches_from_the_tree() {
        let branch = |source: &str| scan_any(source).flags & flags::BUILD != 0;
        for source in [
            "export const server = typeof(window) === 'undefined';",
            "export const server = typeof  window === 'undefined';",
            "export const server = typeof\nwindow === 'undefined';",
            "export const server = typeof localStorage === 'undefined';",
            "export const server = typeof globalThis.document === 'undefined';",
            "export const server = import.meta.env['SSR'];",
            "export const server = import.meta.env?.SSR;",
            "const { SSR } = import.meta.env; export const server = SSR;",
            "const env = import.meta.env; export const server = env.SSR;",
            "export const server = import.meta.url.startsWith('file:');",
            "export const server = 'document' in globalThis;",
            "export const server = Reflect.has(globalThis, 'window');",
            "import { x } from '#env'; export const server = x;",
            "import { x } from 'some-package'; export const server = x;",
            "export * from 'some-package';",
            "const m = await import(name);",
            "const m = require(name);",
            "export default defineConfig(({ isSsrBuild }) => ({ define: { __SERVER__: isSsrBuild } }));",
            "export default { environments: { ssr: { define: { __SERVER__: 'true' } } } };",
            "this is not a module (",
        ] {
            assert!(branch(source), "{source}");
        }
        for source in [
            "export const dev = import.meta.env.DEV;",
            "export const key = import.meta.env.VITE_KEY;",
            "export const modules = import.meta.glob('./pages/*.jsx');",
            "export const kind = (value) => typeof value;",
            "let local; export const kind = typeof local;",
            "import { createSignal } from 'solid-js'; export const s = createSignal(0);",
            "import type { X } from 'some-package'; export const x = 1 as unknown as X;",
            "export type { X } from 'some-package';",
            "export const f = (el: HTMLElement) => el;",
        ] {
            assert!(!branch(source), "{source}");
        }
        // A global one build may lack, and a place a throw may be caught.
        let global = |source: &str| scan_any(source).flags & flags::GLOBAL != 0;
        let catches = |source: &str| scan_any(source).flags & flags::CATCHES != 0;
        assert!(global("export const w = () => window.innerWidth;"));
        assert!(global("export const p = process.env.X;"));
        assert!(!global(
            "export const j = JSON.stringify({}); export const t = typeof window;"
        ));
        assert!(!global("export const f = (el: Element) => el;"));
        assert!(catches("try { f() } catch {}"));
        assert!(catches("import { ErrorBoundary } from 'solid-js';"));
        assert!(!catches("export const a = 1;"));
        let mut scan = ProgramScan::bare("/app");
        scan.modules = vec![("/app/a.js".into(), flags::GLOBAL), ("/app/b.js".into(), 0)];
        assert!(scan.builds_agree(Some("/app/b.js"), 0));
        assert!(!scan.builds_agree(Some("/app/b.js"), flags::CATCHES));
        scan.modules[1].1 = flags::OUTSIDE;
        assert!(!scan.builds_agree(Some("/app/b.js"), 0));
        assert!(!scan.builds_agree(Some("/app/a.js"), 0));
    }

    /// Review 3 B4: string code may branch on the build and write any style.
    #[test]
    fn string_code_from_the_tree() {
        let code = |source: &str| scan_any(source).flags & (flags::BUILD | flags::STYLE);
        let both = flags::BUILD | flags::STYLE;
        for source in [
            // p/r3/b-function, p/r3/b-fnthis.
            "export const server = Function(\"return typeof w\" + \"indow\")() === \"undefined\";",
            "export const server = !Function(\"return this\")().document;",
            "export const server = new Function(\"return 1\")();",
            "const F = Function; export const x = F(\"return 1\")();",
            "export const x = globalThis.Function(\"return 1\")();",
            "export const x = window.Function(\"return 1\")();",
            "export const x = Reflect.construct(Function, [\"return 1\"])();",
            "export const x = (() => {}).constructor(\"return 1\")();",
            "export const x = new (async () => {}).constructor(\"return 1\");",
            "const k = \"constructor\"; export const x = (() => {})[k](\"return 1\")();",
            "const C = (() => {}).constructor; export const x = C(\"return 1\")();",
            "export const x = eval(\"1\");",
            "export const x = (0, eval)(\"1\");",
            "const e = eval; export const x = e(\"1\");",
            "export const x = window.eval(\"1\");",
            "export const x = window[\"ev\" + \"al\"](\"1\");",
            "setTimeout(\"window.x = 1\");",
            "setInterval(code, 10);",
            "window.setTimeout(\"x()\", 0);",
            "setTimeout(props.run);",
            "setTimeout(...args);",
            "const later = setTimeout; later(\"x()\");",
            "let f = () => {}; f = \"x()\"; setTimeout(f);",
            "with (scope) { x = 1 }",
            "export const App = () => <img src=\"a.png\" onload=\"window.x = 1\" />;",
            "export const App = () => <div onClick=\"f()\" />;",
            "export const App = () => <div on:click=\"f()\" />;",
        ] {
            assert_eq!(code(source), both, "{source}");
        }
        for source in [
            "export const f = (x) => x instanceof Function;",
            "setTimeout(() => {}, 10);",
            "setTimeout(function () {});",
            "function tick() {} setInterval(tick, 1000);",
            "const tick = () => {}; window.setTimeout(tick);",
            "export const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));",
            "setTimeout(this.tick.bind(this), 1);",
            "export const n = obj.constructor.name;",
            "export const App = () => <div onClick={() => f()} />;",
        ] {
            assert_eq!(code(source), 0, "{source}");
        }
    }

    /// Review lane-a B2 (css-comment-import): the import list is the tree's.
    #[test]
    fn imports_from_the_tree() {
        assert_eq!(
            scan_any("import /* init */ 'theme';").specifiers,
            vec!["theme".to_owned()]
        );
        assert_ne!(scan_source("import /* init */ 'theme';") & flags::STYLE, 0);
        assert_eq!(scan_source("// import 'theme';\nconst a = 1;"), 0);
    }
}

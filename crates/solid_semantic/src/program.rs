//! What a project host reads of the whole program from its root ([`ProgramScan`]): every
//! source module and HTML page under it, for the facts no single module answers:
//!
//! - **Whether the builds render the same tree** ([`ProgramScan::builds_agree`]): no module
//!   names a construct that branches on the build (`isServer`, `import.meta.env.SSR`,
//!   `typeof window`, ...: [`BUILD_TOKENS`]). Then a hydrating client adopts, at each place,
//!   the element the server printed from the same JSX (hydration's premise; a program that
//!   breaks it otherwise warns at run time).
//! - **What the page around a mount point says** ([`ProgramScan::marks`]): whether a page, or
//!   a module through the DOM, writes `spellcheck` ([`flags::SPELLCHECK`]) or hides a subtree
//!   (`aria-hidden`, `hidden`, `inert`: [`flags::HIDES`]) on an element that may be an
//!   ancestor of what Solid mounts, and the ids the pages' elements carry (a mount point
//!   `document.getElementById("root")` names one of them: [`ProgramScan::page_ids`]; review 4
//!   B2).
//!
//! The scan reads text and syntax: a token is looked for in each module's ASCII-lowercased
//! text, so a name in a comment or a string counts too (only ever toward unknown); each module
//! is parsed for what text cannot settle (a build branch in any spelling, the modules it
//! imports, a DOM write of a mark: [`scan_module`]); a page is read as HTML's tokenizer reads
//! it ([`tags`]). What the scan does not read (a module that does not parse, a relative import
//! outside the root or in an unscanned directory, a link, a page's script it cannot read) is
//! unknown. The program is ordinary JavaScript: no string-built code is run to defeat the scan
//! (the owner's premise, 2026-12-10). Each module's flags are kept by path, so a host checking
//! a module replaces the copy on disk with the text it checks ([`ProgramScan::flags_without`]
//! and [`scan_source`]).

use oxc_ast::ast::Expression;
use oxc_span::SourceType;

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

/// The packages a module may import and leave each build the same code: Solid's runtime and
/// router, Vite, the Solid plugin, the test runner. Any other package's export conditions, or
/// its own code, may hand each build another value.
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
    /// The module writes `spellcheck` through the DOM: a member write (`el.spellcheck = …`)
    /// or a `setAttribute`/`toggleAttribute` whose name is `spellcheck` or not a string the
    /// module spells. A page's element with a `spellcheck` attribute, or a page's script that
    /// writes it. An ancestor's `spellcheck` decides a text field's state.
    pub const SPELLCHECK: u8 = 1;
    /// A [`super::BUILD_TOKENS`] token.
    pub const BUILD: u8 = 2;
    /// The module hides a subtree through the DOM: a member write of `hidden`, `inert` or
    /// `ariaHidden`, or a `setAttribute`/`toggleAttribute` of `hidden`, `inert`,
    /// `aria-hidden` or a name the module does not spell. A page's element with one of those
    /// attributes. An ancestor hidden from the accessibility tree exposes no state below it
    /// (review 4 B2).
    pub const HIDES: u8 = 4;
    /// A relative import lands on no file the host's scan reads (outside the root, in an
    /// unscanned directory, or nowhere): it may branch on the build. Set by the host's scan,
    /// never by [`super::scan_source`]; kept so a file event can tell when that import comes
    /// to land inside (review lane-a (c)).
    pub const OUTSIDE: u8 = 8;
    /// A `try` statement or an error boundary ([`super::CATCH_TOKENS`]): a throw in one build
    /// may render something else.
    pub const CATCHES: u8 = 16;
    /// A read of a global the builds may not hold alike ([`super::SHARED_GLOBALS`]).
    pub const GLOBAL: u8 = 32;
    /// The module's code may write an attribute of any element, under a name no token spells
    /// or reaching an element it was not handed (the walk's list, [`super::DOM_MEMBERS`] and
    /// the rest of `ModuleWalk`'s documentation); a module the scan does not read, too. Code
    /// that writes an attribute by a name it spells adds that name to
    /// [`super::ModuleScan::names`] instead.
    pub const DOM: u8 = 64;
    /// A relative import lands outside the scan on project code (not a package's): the
    /// host's fact for [`DOM`], kept apart from the module's own text so a host checking the
    /// module's live text keeps it (review 5 B3). Set by the host's scan only, with
    /// [`OUTSIDE`].
    pub const OUTSIDE_DOM: u8 = 128;
    /// Every flag a module the scan cannot read may carry.
    pub const UNREAD: u8 = SPELLCHECK | BUILD | HIDES | GLOBAL | CATCHES | DOM;
}

/// What a project host read of the program under its root.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ProgramScan {
    /// The project's root, as the host read it.
    pub root: String,
    /// Each source module read, by path, with its [`flags`].
    pub modules: Vec<(Box<str>, u8)>,
    /// What the HTML pages under the root write around a mount point ([`flags::SPELLCHECK`],
    /// [`flags::HIDES`]): an element's attribute, a script the scan reads that writes one, a
    /// script it cannot read (both); and whether a page's script may reach an element
    /// ([`flags::DOM`]).
    pub page_marks: u8,
    /// The ids the pages' elements carry, sorted (a mount point named by id is a page's
    /// element, whose ancestors are the page's).
    pub page_ids: Vec<Box<str>>,
    /// The names each module's code writes as a member or an attribute
    /// ([`ModuleScan::names`], [`normal_name`]d), by module path, sorted; a module with none
    /// is not listed.
    pub module_names: Vec<(Box<str>, Vec<Box<str>>)>,
    /// The same of the pages' inline scripts.
    pub page_names: Vec<Box<str>>,
    /// Each source module read, by path, with the [`imports_hash`] of the specifiers it loads:
    /// a host checking a module's live text trusts what the scan alone knows of it (its
    /// imports' landing) only where the text loads the same specifiers (review 7 B4).
    pub imports: Vec<(Box<str>, u64)>,
}

/// The hash of a module's specifiers ([`ModuleScan::specifiers`]) that
/// [`ProgramScan::imports`] keeps.
pub fn imports_hash(specifiers: &[String]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    specifiers.hash(&mut hasher);
    hasher.finish()
}

impl ProgramScan {
    /// The scan of a program with no module or page (a rule's tests, or a host whose program
    /// is the module it checks).
    pub fn bare(root: &str) -> ProgramScan {
        ProgramScan {
            root: root.to_owned(),
            ..ProgramScan::default()
        }
    }

    /// The scan of a program whose root could not be read whole: every flag of every page
    /// (review 7 B4).
    pub fn unknown(root: &str) -> ProgramScan {
        ProgramScan {
            page_marks: flags::UNREAD,
            ..ProgramScan::bare(root)
        }
    }

    /// Whether what the scan alone knows of the module at `path` (its imports' landing) holds
    /// for a text loading the specifiers `imports` hashes ([`imports_hash`]; review 7 B4): the
    /// scan read it loading those, or read no module at all (a program that is the checked
    /// module alone: a rule's tests). `false` for a module the scan read loading others (a
    /// host's live text), could not read, or never reached (outside the root, under an
    /// unscanned directory) in a program it read.
    pub fn knows_imports(&self, path: Option<&str>, imports: u64) -> bool {
        let listed = path.and_then(|path| {
            self.modules
                .binary_search_by(|(module, _)| (**module).cmp(path))
                .ok()
                .map(|_| path)
        });
        match listed {
            Some(path) => self
                .imports
                .binary_search_by(|(module, _)| (**module).cmp(path))
                .is_ok_and(|at| self.imports[at].1 == imports),
            None => self.modules.is_empty(),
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

    /// Which marks ([`flags::SPELLCHECK`], [`flags::HIDES`]) the program may write on an
    /// element around a mount point: the pages', every module's but the checked one (`path`),
    /// and `own`, the checked module's.
    pub fn marks(&self, path: Option<&str>, own: u8) -> u8 {
        (self.page_marks | self.flags_without(path) | own | self.landing(path))
            & (flags::SPELLCHECK | flags::HIDES)
    }

    /// Whether code the checked module (`path`, read as `own`) does not hold may reach one
    /// of its elements ([`flags::DOM`]): a module's, or a page's script, or what the checked
    /// module's own relative import loads outside the scan ([`ProgramScan::landing`]).
    pub fn reaches_dom(&self, path: Option<&str>, own: u8) -> bool {
        (self.page_marks | self.flags_without(path) | own | self.landing(path)) & flags::DOM != 0
    }

    /// What the host's walk alone knows of the checked module (`path`): a relative import
    /// landing outside the scan ([`flags::OUTSIDE`]) loads code that may write a mark, and on
    /// project code ([`flags::OUTSIDE_DOM`]) code that may reach the DOM. Its own text's
    /// flags are the host's to read again; this is not in them (review 5 B3).
    pub fn landing(&self, path: Option<&str>) -> u8 {
        let entry = self
            .modules
            .iter()
            .find(|(module, _)| Some(&**module) == path)
            .map_or(0, |(_, flags)| *flags);
        let mut landing = 0;
        if entry & flags::OUTSIDE != 0 {
            landing |= flags::SPELLCHECK | flags::HIDES;
        }
        if entry & flags::OUTSIDE_DOM != 0 {
            landing |= flags::DOM;
        }
        landing
    }

    /// The names the program writes but the checked module (`path`), whose own the host
    /// reads from its text: the pages' scripts' and every other module's, sorted, without
    /// repeats.
    pub fn names_without(&self, path: Option<&str>) -> Vec<Box<str>> {
        let mut names: Vec<Box<str>> = self
            .page_names
            .iter()
            .chain(
                self.module_names
                    .iter()
                    .filter(|(module, _)| Some(&**module) != path)
                    .flat_map(|(_, names)| names.iter()),
            )
            .cloned()
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Whether some page's element carries the id `id`.
    pub fn page_id(&self, id: &str) -> bool {
        self.page_ids
            .binary_search_by(|known| (**known).cmp(id))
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
        // A page part the scan could not read ([`flags::UNREAD`]) may hold a module that does.
        let all = self.flags_without(path) | own | entry | (self.page_marks & flags::BUILD);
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
    /// The names its code writes as a member or an attribute ([`normal_name`]d, sorted,
    /// without repeats; `ModuleWalk`): code that writes no other name and is not
    /// [`flags::DOM`] writes no other attribute.
    pub names: Vec<String>,
}

/// A source module's [`flags`] and the modules it loads, from its text (the tokens) and its
/// syntax tree (review lane-a B1, B2):
///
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
/// - [`flags::SPELLCHECK`], [`flags::HIDES`]: a DOM write of the mark ([`MARK_PROPERTIES`],
///   `setAttribute`).
///
/// Types are not read (an annotation names `HTMLElement` and runs nothing).
pub fn scan_module(text: &str, source_type: SourceType) -> ModuleScan {
    // A stack sized for the text: any nesting is walked (#54).
    solid_kernel::stack::for_source(text, || scan_module_on_stack(text, source_type))
}

fn scan_module_on_stack(text: &str, source_type: SourceType) -> ModuleScan {
    let lower = text.to_ascii_lowercase();
    let mut found = 0;
    if BUILD_TOKENS.iter().any(|token| lower.contains(token)) {
        found |= flags::BUILD;
    }
    if CATCH_TOKENS.iter().any(|token| lower.contains(token)) {
        found |= flags::CATCHES;
    }
    let allocator = oxc_allocator::Allocator::default();
    let Ok(module) = solid_syntax::parse_source(&allocator, text, source_type) else {
        // Unread (a module another dialect writes, `.tsrx`, too): anything may hold.
        let (specifiers, _) = specifiers(text);
        return ModuleScan {
            flags: found | flags::UNREAD,
            specifiers: specifiers.into_iter().map(str::to_owned).collect(),
            parsed: false,
            names: Vec::new(),
        };
    };
    let scoping = oxc_semantic::SemanticBuilder::new()
        .with_build_nodes(false)
        .build(&module.program)
        .semantic
        .into_scoping();
    let mut walk = ModuleWalk::new(&scoping, &module.program);
    oxc_ast_visit::Visit::visit_program(&mut walk, &module.program);
    walk.check_handlers(&module.program);
    walk.finish();
    found |= walk.flags;
    if walk.specifiers.iter().any(|specifier| !quiet(specifier)) {
        found |= flags::BUILD;
    }
    ModuleScan {
        flags: found,
        specifiers: walk.specifiers,
        parsed: true,
        names: sorted_names(walk.names),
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

/// The members through which code reaches an element it was not handed (a query, a
/// traversal, an event's target, a form's controls, ARIA's element reflection), replaces or
/// moves a subtree, writes an attribute by a node of its own, or writes a property under a
/// name no token spells ([`flags::DOM`]): any read of one, by any receiver, in any spelling a
/// token names (`x.form`, `x["querySelector"]`, `const { children } = x`). A member named
/// `…Element` or `…Elements` is one too ([`dom_member`]). The list is deliberately wide: a
/// name here only withholds the reports that need [`flags::DOM`] unset (review 6's directive).
pub const DOM_MEMBERS: [&str; 117] = [
    // Traversal.
    "children",
    "childNodes",
    "firstChild",
    "lastChild",
    "nextSibling",
    "previousSibling",
    "parentNode",
    "offsetParent",
    "getRootNode",
    "ownerDocument",
    "shadowRoot",
    "host",
    "assignedNodes",
    "assignedSlot",
    "contentDocument",
    "contentWindow",
    "frames",
    "opener",
    "defaultView",
    // Queries.
    "querySelector",
    "querySelectorAll",
    "getElementById",
    "getElementsByClassName",
    "getElementsByTagName",
    "getElementsByTagNameNS",
    "getElementsByName",
    "closest",
    "elementsFromPoint",
    "caretPositionFromPoint",
    "caretRangeFromPoint",
    "createTreeWalker",
    "createNodeIterator",
    "evaluate",
    "getSelection",
    "getRangeAt",
    "anchorNode",
    "focusNode",
    "startContainer",
    "endContainer",
    "commonAncestorContainer",
    "all",
    "body",
    "head",
    "forms",
    "images",
    "links",
    "anchors",
    "embeds",
    "plugins",
    "scripts",
    "styleSheets",
    "adoptedStyleSheets",
    "insertRule",
    // A form's, a table's, a select's, a label's elements.
    "form",
    "elements",
    "labels",
    "control",
    "list",
    "options",
    "selectedOptions",
    "rows",
    "cells",
    "tBodies",
    "areas",
    // An event's nodes.
    "target",
    "currentTarget",
    "relatedTarget",
    "srcElement",
    "composedPath",
    "explicitOriginalTarget",
    "originalTarget",
    // Subtrees replaced, moved or removed.
    "innerHTML",
    "outerHTML",
    "textContent",
    "innerText",
    "outerText",
    "nodeValue",
    "replaceChildren",
    "replaceWith",
    "replaceChild",
    "removeChild",
    "remove",
    "appendChild",
    "append",
    "prepend",
    "insertBefore",
    "before",
    "after",
    "insertAdjacentHTML",
    "insertAdjacentText",
    "moveBefore",
    "setHTMLUnsafe",
    "setHTML",
    "adoptNode",
    "importNode",
    "cloneNode",
    "attachShadow",
    "write",
    "writeln",
    "execCommand",
    "designMode",
    // An attribute written by a node of its own.
    "attributes",
    "getAttributeNode",
    "getAttributeNodeNS",
    "setAttributeNode",
    "setAttributeNodeNS",
    "removeAttributeNode",
    "setNamedItem",
    "setNamedItemNS",
    "removeNamedItem",
    "removeNamedItemNS",
    // A property written under a name no token spells.
    "assign",
    "defineProperty",
    "defineProperties",
    "setPrototypeOf",
    "__defineSetter__",
    "__proto__",
];

/// Whether a member named `name` is one [`DOM_MEMBERS`] lists, or names an element
/// (`…Element`, `…Elements`: `firstElementChild`, `activeElement`, `ariaLabelledByElements`,
/// `commandForElement`, `createElement`).
fn dom_member(name: &str) -> bool {
    DOM_MEMBERS.contains(&name)
        || name.ends_with("Element")
        || name.ends_with("Elements")
        || name.ends_with("ElementChild")
        || name.ends_with("ElementSibling")
}

/// The DOM's attribute writers by name, with the argument that names the attribute: a call
/// whose name is a string the module spells writes that attribute alone ([`written`]); any
/// other use is [`flags::DOM`].
const ATTRIBUTE_WRITERS: [(&str, usize); 6] = [
    ("setAttribute", 0),
    ("toggleAttribute", 0),
    ("removeAttribute", 0),
    ("setAttributeNS", 1),
    ("removeAttributeNS", 1),
    ("animate", usize::MAX),
];

/// The members whose call or read writes an attribute of the element under another name:
/// a dialog's or a popover's state (`open`; a modal dialog makes everything else inert), a
/// style (`style`, `classList`, `dataset`: the attributes `style`, `class`, `data-*`).
const WRITES_AS: [(&str, &str); 11] = [
    ("show", "open"),
    ("showModal", "open"),
    ("close", "open"),
    ("requestClose", "open"),
    ("showPopover", "open"),
    ("hidePopover", "open"),
    ("togglePopover", "open"),
    ("style", "style"),
    ("classList", "class"),
    ("className", "class"),
    ("dataset", "dataset"),
];

/// The globals whose members are the window's or the document's: read only as the object of a
/// member [`GLOBAL_SAFE`] (or, for `document`, [`DOCUMENT_ALONE`]) names, else
/// [`flags::DOM`] (`window.label` is the element of that id; `window["doc" + "ument"]`).
const GLOBAL_OBJECTS: [&str; 9] = [
    "window",
    "self",
    "globalThis",
    "global",
    "top",
    "parent",
    "frames",
    "opener",
    "document",
];

/// The browser's globals a module may read that hand out no element (beyond
/// [`SHARED_GLOBALS`]; `Function`, `Reflect` and `eval` aside): any other name the module
/// does not bind may be an element's id (`label.title = …`), and is [`flags::DOM`].
const GLOBAL_SAFE: [&str; 44] = [
    "navigator",
    "location",
    "history",
    "localStorage",
    "sessionStorage",
    "requestAnimationFrame",
    "cancelAnimationFrame",
    "requestIdleCallback",
    "cancelIdleCallback",
    "matchMedia",
    "getComputedStyle",
    "alert",
    "confirm",
    "prompt",
    "innerWidth",
    "innerHeight",
    "outerWidth",
    "outerHeight",
    "devicePixelRatio",
    "scrollX",
    "scrollY",
    "screen",
    "performance",
    "crypto",
    "indexedDB",
    "caches",
    "addEventListener",
    "removeEventListener",
    "dispatchEvent",
    "Event",
    "CustomEvent",
    "MutationObserver",
    "IntersectionObserver",
    "ResizeObserver",
    "WebSocket",
    "Worker",
    "BroadcastChannel",
    "MessageChannel",
    "EventSource",
    "XMLHttpRequest",
    "AbortController",
    "scrollTo",
    "scrollBy",
    "process",
];

/// The members of `document` that reach no element of the page: `document.title`,
/// `document.addEventListener(…)`, `document.createElement(…)` (a new element; attaching it
/// is [`DOM_MEMBERS`]'s).
pub const DOCUMENT_ALONE: [&str; 18] = [
    "title",
    "cookie",
    "addEventListener",
    "removeEventListener",
    "dispatchEvent",
    "visibilityState",
    "hidden",
    "readyState",
    "referrer",
    "URL",
    "documentURI",
    "location",
    "createTextNode",
    "createDocumentFragment",
    "createComment",
    "fonts",
    "hasFocus",
    "startViewTransition",
];

/// The written names ([`ModuleScan::names`], normalized: [`normal_name`]) that write a mark
/// on an element around a mount point: `spellcheck` and what decides whether a field checks
/// its spelling ([`flags::SPELLCHECK`]); what hides a subtree ([`flags::HIDES`]).
const MARK_NAMES: [(&str, u8); 15] = [
    ("spellcheck", flags::SPELLCHECK),
    ("disabled", flags::SPELLCHECK),
    ("readonly", flags::SPELLCHECK),
    ("contenteditable", flags::SPELLCHECK),
    ("type", flags::SPELLCHECK),
    ("hidden", flags::HIDES),
    ("inert", flags::HIDES),
    ("ariahidden", flags::HIDES),
    ("style", flags::HIDES),
    ("class", flags::HIDES),
    ("open", flags::HIDES),
    ("popover", flags::HIDES),
    ("display", flags::HIDES),
    ("visibility", flags::HIDES),
    ("dataset", flags::HIDES),
];

/// The mark an attribute name writes (ASCII case-insensitive, as HTML reads it).
pub fn attribute_mark(name: &str) -> u8 {
    if name.eq_ignore_ascii_case("spellcheck") {
        flags::SPELLCHECK
    } else if name.eq_ignore_ascii_case("hidden")
        || name.eq_ignore_ascii_case("inert")
        || name.eq_ignore_ascii_case("aria-hidden")
    {
        flags::HIDES
    } else {
        0
    }
}

/// A written name as [`ModuleScan::names`] keeps it, so a property and the attribute it
/// reflects meet: ASCII-lowercased, `-` dropped (`ariaPressed` and `aria-pressed`,
/// `tabIndex` and `tabindex`); `htmlFor` is `for`.
pub fn normal_name(name: &str) -> String {
    let normal: String = name
        .chars()
        .filter(|c| *c != '-')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match normal.as_str() {
        "htmlfor" => "for".to_owned(),
        "classname" => "class".to_owned(),
        _ => normal,
    }
}

/// Whether code that wrote `names` (sorted, [`normal_name`]d) may have written the attribute
/// `attribute` of some element: its name written, or `dataset` for a `data-*` one.
pub fn names_write(names: &[Box<str>], attribute: &str) -> bool {
    let has = |name: &str| names.binary_search_by(|known| (**known).cmp(name)).is_ok();
    has(&normal_name(attribute))
        || (attribute.len() > 5 && attribute[..5].eq_ignore_ascii_case("data-") && has("dataset"))
}

/// [`ModuleWalk::mounts`]: the value imports of `render` and `hydrate` from Solid's web module.
fn mount_imports(program: &oxc_ast::ast::Program<'_>) -> Vec<oxc_semantic::SymbolId> {
    use oxc_ast::ast::{ImportDeclarationSpecifier, Statement};
    let mut mounts = Vec::new();
    for statement in &program.body {
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        if import.import_kind.is_type()
            || !matches!(
                import.source.value.as_str(),
                Some("@solidjs/web" | "solid-js/web")
            )
        {
            continue;
        }
        for specifier in import.specifiers.iter().flatten() {
            if let ImportDeclarationSpecifier::ImportSpecifier(named) = specifier
                && !named.import_kind.is_type()
                && matches!(named.imported.name().as_str(), "render" | "hydrate")
                && let Some(symbol) = named.local.symbol_id.get()
            {
                mounts.push(symbol);
            }
        }
    }
    mounts
}

/// Whether `expression` (under parentheses and TypeScript wrappers) reads `children` off an
/// object (`props.children`): its object, for a read Solid only inserts in place.
fn children_read<'e, 'a>(expression: &'e Expression<'a>) -> Option<&'e Expression<'a>> {
    match expression.without_parentheses().get_inner_expression() {
        Expression::StaticMemberExpression(member) if member.property.name == "children" => {
            Some(&member.object)
        }
        _ => None,
    }
}

/// A member key a token spells: a static name, a string or a number literal.
fn spelled_key(expression: &Expression<'_>) -> Option<String> {
    match expression.without_parentheses().get_inner_expression() {
        Expression::StringLiteral(literal) => Some(literal.value.display().to_string()),
        Expression::NumericLiteral(number) => Some(number.value.to_string()),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => template
            .quasis
            .first()
            .and_then(|quasi| quasi.value.cooked.as_ref())
            .map(|cooked| cooked.display().to_string()),
        _ => None,
    }
}

/// [`scan_module`]'s walk of the syntax tree.
///
/// What the program may write on an element after Solid does, read fail-closed (review 6's
/// directive: the proof is deliberately narrow, and anything it does not read is unknown):
///
/// - [`flags::DOM`], *any* attribute of *any* element: a [`dom_member`] read (a query, a
///   traversal, an event's target, a subtree written); a member read with a key no token
///   spells (`x[key]`); a global the module does not bind but [`SHARED_GLOBALS`] and
///   [`GLOBAL_SAFE`] (an element's id is a global), `Function`, `Reflect`, `eval`, `this`
///   outside a class; the window's or the document's object read but for a member that
///   reaches no element; an attribute writer ([`ATTRIBUTE_WRITERS`]) not called with a name a
///   token spells; `with`; an import of a package not [`quiet`] or of an unspelled module
///   (its code is not read); an object key `ref` or a key no token spells; a JSX `ref` but a
///   binding, or an arrow that only stores its element (`(el) => (x = el)`,
///   `(el) => setX(el)`).
/// - [`ModuleScan::names`], the names it writes: a member assigned, updated or deleted (but
///   the window's and the document's own), an attribute writer's spelled name, and
///   [`WRITES_AS`]'s.
///
/// The one query not counted: the container argument of Solid's `render`/`hydrate` queried in
/// place (`render(() => <App />, document.getElementById("root"))`), handed to Solid, which
/// inserts into it and writes none of its attributes.
struct ModuleWalk<'s> {
    scoping: &'s oxc_semantic::Scoping,
    flags: u8,
    specifiers: Vec<String>,
    /// The module's imports of Solid's `render` and `hydrate`.
    mounts: Vec<oxc_semantic::SymbolId>,
    /// [`ModuleScan::names`], as written.
    names: Vec<String>,
    /// The class bodies around the current node (`this` is the instance there).
    classes: usize,
    /// The bindings a `ref` hands its element to by name ([`ModuleWalk::stores_only`]),
    /// answered after the walk: unresolved, [`flags::DOM`].
    ref_names: Vec<Option<oxc_semantic::SymbolId>>,
    /// `let`/`var` bindings declared with no value (or `null`, `undefined`): what Solid
    /// assigns the element to.
    plain: Vec<oxc_semantic::SymbolId>,
    /// The getters and setters of `createSignal`/`createOptimistic` tuples of a value: the
    /// setter stores the element, the getter ignores it.
    setters: Vec<oxc_semantic::SymbolId>,
    /// Bindings a declarator gives a value (`var x; var x = f;` is no write reference).
    valued: Vec<oxc_semantic::SymbolId>,
    /// The bindings a `ref`'s arrow assigns to: each a `let`/`var` ([`ModuleWalk::lets`]).
    ref_targets: Vec<Option<oxc_semantic::SymbolId>>,
    /// Every `let`/`var` binding declared with a plain name.
    lets: Vec<oxc_semantic::SymbolId>,
    /// The bindings a handler attribute's value names (`onerror={handler}`): [`flags::DOM`]
    /// after the walk unless each is proven to hold a function ([`function_bindings`]).
    handlers: Vec<Option<oxc_semantic::SymbolId>>,
    /// The string literals (by span start) that are a URL attribute's whole value and an inert
    /// `javascript:` URL ([`inert_script_url`]): not code ([`spells_script_url`]).
    inert_urls: rustc_hash::FxHashSet<u32>,
    /// The attributes visited are a native element's ([`ModuleWalk::visit_jsx_opening_element`]).
    native: bool,
}

impl<'s> ModuleWalk<'s> {
    fn new(scoping: &'s oxc_semantic::Scoping, program: &oxc_ast::ast::Program<'_>) -> Self {
        ModuleWalk {
            scoping,
            flags: 0,
            specifiers: Vec::new(),
            mounts: mount_imports(program),
            names: Vec::new(),
            classes: 0,
            ref_names: Vec::new(),
            plain: Vec::new(),
            setters: Vec::new(),
            valued: Vec::new(),
            ref_targets: Vec::new(),
            lets: Vec::new(),
            handlers: Vec::new(),
            inert_urls: rustc_hash::FxHashSet::default(),
            native: false,
        }
    }

    /// An inline handler attribute's value (`onerror="…"`, written as an attribute by Solid):
    /// code the scan does not read (review 8 lead), [`flags::DOM`], but a function written in
    /// place ([`inert_handler`]) or a binding the walk's end proves holds one
    /// ([`ModuleWalk::handlers`]), whose text as a handler's body runs nothing.
    fn handler_value(&mut self, value: Option<&Expression<'_>>) {
        match value.map(|value| value.without_parentheses().get_inner_expression()) {
            Some(value) if inert_handler(value) => {}
            Some(Expression::Identifier(identifier)) => {
                let symbol = identifier
                    .reference_id
                    .get()
                    .and_then(|reference| self.scoping.get_reference(reference).symbol_id());
                self.handlers.push(symbol);
            }
            _ => self.dom(),
        }
    }

    /// A URL's whole value that is a string and an inert `javascript:` URL
    /// ([`inert_script_url`]): recorded so its string is no code.
    fn inert_url(&mut self, value: &Expression<'_>) {
        if let Expression::StringLiteral(literal) =
            value.without_parentheses().get_inner_expression()
            && inert_script_url(&literal.value.display().to_string())
        {
            self.inert_urls.insert(literal.span.start);
        }
    }

    /// Before [`ModuleWalk::finish`]: the handler bindings ([`ModuleWalk::handlers`]) each
    /// proven to hold a function, else [`flags::DOM`]. One pass of the module, only where one
    /// is named.
    fn check_handlers(&mut self, program: &oxc_ast::ast::Program<'_>) {
        if self.handlers.is_empty() || self.flags & flags::DOM != 0 {
            return;
        }
        let functions = function_bindings(program, self.scoping);
        if !self
            .handlers
            .iter()
            .all(|symbol| symbol.is_some_and(|symbol| functions.contains(&symbol)))
        {
            self.dom();
        }
    }

    /// After the walk: the marks the written names write, every one where anything may be
    /// written; an import whose code the scan does not read.
    fn finish(&mut self) {
        if self.specifiers.iter().any(|specifier| !quiet(specifier)) {
            self.flags |= flags::DOM;
        }
        // A `ref` binding: a signal's setter, or a plain `let`/`var` nothing else writes (a
        // function there would run with the element).
        let scoping = self.scoping;
        let answered = |symbol: &Option<oxc_semantic::SymbolId>| {
            symbol.is_some_and(|symbol| {
                (self.setters.contains(&symbol)
                    || (self.plain.contains(&symbol) && !self.valued.contains(&symbol)))
                    && scoping
                        .get_resolved_references(symbol)
                        .all(|reference| !reference.is_write())
            })
        };
        let target = |symbol: &Option<oxc_semantic::SymbolId>| {
            symbol.is_some_and(|symbol| self.lets.contains(&symbol))
        };
        if !self.ref_names.iter().all(answered) || !self.ref_targets.iter().all(target) {
            self.flags |= flags::DOM;
        }
        for name in &self.names {
            let name = normal_name(name);
            for (mark, flag) in MARK_NAMES {
                if name == mark {
                    self.flags |= flag;
                }
            }
        }
        if self.flags & flags::DOM != 0 {
            self.flags |= flags::SPELLCHECK | flags::HIDES;
        }
    }

    fn dom(&mut self) {
        self.flags |= flags::DOM;
    }

    /// A member named `name` read (by any receiver).
    fn member_name(&mut self, name: &str) {
        if dom_member(name) || ATTRIBUTE_WRITERS.iter().any(|(writer, _)| *writer == name) {
            self.dom();
        }
        if let Some((_, written)) = WRITES_AS.iter().find(|(member, _)| *member == name) {
            self.names.push((*written).to_owned());
        }
    }

    /// The window's or the document's object (`window`, `document`, ...) the module does
    /// not bind, by name.
    fn global_object<'e>(&self, expression: &'e Expression<'_>) -> Option<&'e str> {
        match expression.without_parentheses().get_inner_expression() {
            Expression::Identifier(identifier)
                if GLOBAL_OBJECTS.contains(&identifier.name.as_str())
                    && self.unbound(identifier) =>
            {
                Some(identifier.name.as_str())
            }
            _ => None,
        }
    }

    /// A member `key` of the global object `object` read: one that reaches no element, or
    /// [`flags::DOM`].
    fn global_member(&mut self, object: &str, key: &str) {
        self.flags |= flags::GLOBAL;
        let safe = if object == "document" {
            DOCUMENT_ALONE.contains(&key)
        } else {
            SHARED_GLOBALS.contains(&key) && !matches!(key, "Function" | "Reflect")
                || GLOBAL_SAFE.contains(&key)
        };
        if !safe {
            self.dom();
        }
    }

    /// The container argument of a call of Solid's `render` or `hydrate` queried in place
    /// (`document.getElementById("root")`, `document.querySelector("#app")!`,
    /// `document.body`, `document`): the element handed to Solid, which inserts the tree into
    /// it and writes none of its attributes. Its own arguments are still read.
    fn mount_container<'e, 'a>(
        &self,
        call: &'e oxc_ast::ast::CallExpression<'a>,
    ) -> Option<&'e Expression<'a>> {
        let Expression::Identifier(callee) = call.callee.without_parentheses() else {
            return None;
        };
        let symbol = self
            .scoping
            .get_reference(callee.reference_id.get()?)
            .symbol_id()?;
        if !self.mounts.contains(&symbol) {
            return None;
        }
        let container = call.arguments.get(1)?.as_expression()?;
        let document = |object: &Expression<'_>| self.global_object(object) == Some("document");
        match container.without_parentheses().get_inner_expression() {
            Expression::StaticMemberExpression(member)
                if member.property.name == "body" && document(&member.object) =>
            {
                Some(container)
            }
            inner if document(inner) => Some(container),
            Expression::CallExpression(query)
                if query.arguments.len() == 1
                    && query.arguments[0].as_expression().is_some_and(|argument| {
                        matches!(argument, Expression::StringLiteral(_))
                    }) =>
            {
                let Expression::StaticMemberExpression(method) = query.callee.without_parentheses()
                else {
                    return None;
                };
                (matches!(
                    method.property.name.as_str(),
                    "getElementById" | "querySelector"
                ) && document(&method.object))
                .then_some(container)
            }
            _ => None,
        }
    }

    /// Whether `expression` (under parentheses, TypeScript wrappers and member chains) is
    /// rooted in a name the module does not bind.
    fn global_root(&self, expression: &Expression<'_>) -> bool {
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
    fn load(&mut self, source: &Expression<'_>) {
        match spelled_key(source) {
            Some(specifier) => self.specifiers.push(specifier),
            None => self.flags |= flags::BUILD | flags::DOM,
        }
    }

    /// A binding a `ref` may name ([`ModuleWalk::stores_only`]): a `let`/`var` with no value
    /// (or `null`, `undefined`), or the getter or setter of a `createSignal`/`createOptimistic`
    /// tuple whose first argument is no function (no derived signal, whose code runs).
    fn declared(
        &mut self,
        kind: oxc_ast::ast::VariableDeclarationKind,
        declarator: &oxc_ast::ast::VariableDeclarator<'_>,
    ) {
        use oxc_ast::ast::{ArrayPatternElement, BindingPattern, VariableDeclarationKind};
        if let BindingPattern::BindingIdentifier(binding) = &declarator.id
            && declarator
                .init
                .as_ref()
                .is_some_and(|init| !init.is_null() && !init.is_undefined())
            && let Some(symbol) = binding.symbol_id.get()
        {
            self.valued.push(symbol);
        }
        if let BindingPattern::BindingIdentifier(binding) = &declarator.id
            && matches!(
                kind,
                VariableDeclarationKind::Let | VariableDeclarationKind::Var
            )
            && let Some(symbol) = binding.symbol_id.get()
        {
            self.lets.push(symbol);
        }
        match (&declarator.id, &declarator.init) {
            (BindingPattern::BindingIdentifier(binding), init)
                if matches!(
                    kind,
                    VariableDeclarationKind::Let | VariableDeclarationKind::Var
                ) && init
                    .as_ref()
                    .is_none_or(|init| init.is_null() || init.is_undefined()) =>
            {
                if let Some(symbol) = binding.symbol_id.get() {
                    self.plain.push(symbol);
                }
            }
            (BindingPattern::ArrayPattern(pattern), Some(Expression::CallExpression(call)))
                if matches!(call.callee.without_parentheses(),
                    Expression::Identifier(callee)
                        if matches!(callee.name.as_str(), "createSignal" | "createOptimistic"))
                    && call.arguments.first().is_none_or(|first| {
                        !first.as_expression().is_some_and(|first| {
                            matches!(
                                first.without_parentheses(),
                                Expression::ArrowFunctionExpression(_)
                                    | Expression::FunctionExpression(_)
                            )
                        })
                    }) =>
            {
                // The setter stores the element; the getter of a value ignores it.
                for element in pattern.elements.iter().take(2) {
                    if let ArrayPatternElement::BindingIdentifier(binding) = element
                        && let Some(symbol) = binding.symbol_id.get()
                    {
                        self.setters.push(symbol);
                    }
                }
            }
            _ => {}
        }
    }

    /// A `ref` value that only stores its element: a binding [`ModuleWalk::finish`] answers
    /// (a plain `let`/`var` nothing else writes, a signal's setter), an array of such, or an
    /// arrow with one plain parameter whose body only assigns it to a binding or a static key
    /// of one (`holder.el = el`: a setter there is code of the program, which this walk reads
    /// as any other), passes it alone to an answered binding's call, or keeps a literal in a
    /// binding, once or in a block of such statements.
    fn stores_only(&mut self, value: &Expression<'_>) -> bool {
        use oxc_ast::ast::{ArrowFunctionBody, BindingPattern, Statement};
        let named = |walk: &mut Self, read: &oxc_ast::ast::IdentifierReference<'_>| {
            let symbol = read
                .reference_id
                .get()
                .and_then(|reference| walk.scoping.get_reference(reference).symbol_id());
            walk.ref_names.push(symbol);
            true
        };
        match value.without_parentheses().get_inner_expression() {
            Expression::Identifier(read) => named(self, read),
            Expression::ArrayExpression(array) => array.elements.iter().all(|element| {
                element
                    .as_expression()
                    .is_some_and(|element| self.stores_only(element))
            }),
            Expression::ArrowFunctionExpression(arrow) => {
                let [parameter] = &arrow.params.items[..] else {
                    return false;
                };
                if arrow.r#async || arrow.params.rest.is_some() || parameter.initializer.is_some() {
                    return false;
                }
                let BindingPattern::BindingIdentifier(element) = &parameter.pattern else {
                    return false;
                };
                let is_element = |expression: &Expression<'_>| {
                    matches!(expression.without_parentheses(),
                        Expression::Identifier(read) if read.name == element.name)
                };
                let stores = |walk: &mut Self, expression: &Expression<'_>| match expression
                    .without_parentheses()
                {
                    Expression::AssignmentExpression(assignment)
                        if assignment.operator
                            == oxc_syntax::operator::AssignmentOperator::Assign =>
                    {
                        let target = match &assignment.left {
                            oxc_ast::ast::AssignmentTarget::AssignmentTargetIdentifier(target) => {
                                let symbol = target.reference_id.get().and_then(|reference| {
                                    walk.scoping.get_reference(reference).symbol_id()
                                });
                                walk.ref_targets.push(symbol);
                                true
                            }
                            oxc_ast::ast::AssignmentTarget::StaticMemberExpression(member) => {
                                matches!(
                                    member.object.without_parentheses(),
                                    Expression::Identifier(_)
                                )
                            }
                            _ => false,
                        };
                        target
                            && (is_element(&assignment.right)
                                || (matches!(
                                    assignment.left,
                                    oxc_ast::ast::AssignmentTarget::AssignmentTargetIdentifier(_)
                                ) && assignment.right.is_literal()))
                    }
                    Expression::CallExpression(call) => match call.callee.without_parentheses() {
                        Expression::Identifier(callee) => {
                            call.arguments.len() == 1
                                && call.arguments[0].as_expression().is_some_and(is_element)
                                && named(walk, callee)
                        }
                        _ => false,
                    },
                    _ => false,
                };
                match &arrow.body {
                    ArrowFunctionBody::FunctionBody(body) => {
                        !body.statements.is_empty()
                            && body.statements.iter().all(|statement| {
                                matches!(statement, Statement::ExpressionStatement(statement)
                                    if stores(self, &statement.expression))
                            })
                    }
                    body => body.as_expression().is_some_and(|body| stores(self, body)),
                }
            }
            _ => false,
        }
    }
}

impl<'a> oxc_ast_visit::Visit<'a> for ModuleWalk<'_> {
    /// A literal spread's URL key whose value is an inert `javascript:` URL
    /// (`{...{ href: "javascript:;" }}`): Solid writes it as the URL, no code (review 11 N1).
    /// Not any object's: its value may be read and joined to code (review 12 A2).
    fn visit_jsx_spread_attribute(&mut self, spread: &oxc_ast::ast::JSXSpreadAttribute<'a>) {
        if self.native
            && let Expression::ObjectExpression(object) =
                spread.argument.without_parentheses().get_inner_expression()
        {
            for property in &object.properties {
                if let oxc_ast::ast::ObjectPropertyKind::ObjectProperty(property) = property
                    && property
                        .key
                        .static_name()
                        .is_some_and(|name| name.as_str().is_some_and(url_attribute))
                {
                    self.inert_url(&property.value);
                }
            }
        }
        oxc_ast_visit::walk::walk_jsx_spread_attribute(self, spread);
    }

    /// A string spelling a `javascript:` URL anywhere (`"javascript:" + code`, a `const`, a
    /// property write, an SVG `<set to>`): code the scan does not read (review 11 F2), but an
    /// inert one as a URL's whole value ([`ModuleWalk::inert_urls`]).
    fn visit_string_literal(&mut self, literal: &oxc_ast::ast::StringLiteral<'a>) {
        if !self.inert_urls.contains(&literal.span.start)
            && match literal.value.as_str() {
                Some(text) => spells_script_url(text),
                None => spells_script_url(&literal.value.display().to_string()),
            }
        {
            self.dom();
        }
    }

    fn visit_template_element(&mut self, element: &oxc_ast::ast::TemplateElement<'a>) {
        // Its value with escapes applied (`java\x73cript:`: review 12), its source where an
        // escape is invalid.
        let spelled = match &element.value.cooked {
            Some(cooked) => spells_script_url(&cooked.display().to_string()),
            None => spells_script_url(&element.value.raw),
        };
        if spelled {
            self.dom();
        }
    }

    // Types run nothing.
    fn visit_ts_type(&mut self, _: &oxc_ast::ast::TSType<'a>) {}
    fn visit_ts_interface_declaration(&mut self, _: &oxc_ast::ast::TSInterfaceDeclaration<'a>) {}
    fn visit_ts_type_alias_declaration(&mut self, _: &oxc_ast::ast::TSTypeAliasDeclaration<'a>) {}

    fn visit_import_declaration(&mut self, import: &oxc_ast::ast::ImportDeclaration<'a>) {
        if !import.import_kind.is_type() {
            self.specifiers
                .push(import.source.value.display().to_string());
        }
    }

    fn visit_export_from_declaration(&mut self, export: &oxc_ast::ast::ExportFromDeclaration<'a>) {
        if !export.export_kind.is_type() {
            self.specifiers
                .push(export.source.value.display().to_string());
        }
    }

    fn visit_export_all_declaration(&mut self, export: &oxc_ast::ast::ExportAllDeclaration<'a>) {
        if !export.export_kind.is_type() {
            self.specifiers
                .push(export.source.value.display().to_string());
        }
    }

    /// `import x = require("x")` loads a module; `import A = B.C` aliases a binding the
    /// semantic scoping leaves unresolved (review 6 B4): unknown.
    fn visit_ts_import_equals_declaration(
        &mut self,
        import: &oxc_ast::ast::TSImportEqualsDeclaration<'a>,
    ) {
        if import.import_kind.is_type() {
            return;
        }
        match &import.module_reference {
            oxc_ast::ast::TSModuleReference::ExternalModuleReference(reference) => self
                .specifiers
                .push(reference.expression.value.display().to_string()),
            _ => self.dom(),
        }
    }

    fn visit_import_expression(&mut self, import: &oxc_ast::ast::ImportExpression<'a>) {
        self.load(&import.source);
        if let Some(options) = &import.options {
            self.visit_expression(options);
        }
    }

    fn visit_with_statement(&mut self, statement: &oxc_ast::ast::WithStatement<'a>) {
        self.dom();
        oxc_ast_visit::walk::walk_with_statement(self, statement);
    }

    fn visit_class(&mut self, class: &oxc_ast::ast::Class<'a>) {
        self.classes += 1;
        oxc_ast_visit::walk::walk_class(self, class);
        self.classes -= 1;
    }

    fn visit_simple_assignment_target(
        &mut self,
        target: &oxc_ast::ast::SimpleAssignmentTarget<'a>,
    ) {
        // A member written (`el.title = …`, `el["inert"] = true`, `x.title ||= …`, a
        // destructuring target, `x.n++`): its name, but the window's and the document's own
        // (`document.title`: the document's, no element's).
        if let Some(member) = target.as_member_expression()
            && self.global_object(member.object()).is_none()
        {
            match member {
                oxc_ast::ast::MemberExpression::StaticMemberExpression(member) => {
                    self.names.push(member.property.name.to_string());
                }
                oxc_ast::ast::MemberExpression::ComputedMemberExpression(member) => {
                    if let Some(key) = spelled_key(&member.expression) {
                        self.names.push(key);
                    }
                }
                oxc_ast::ast::MemberExpression::PrivateFieldExpression(_) => {}
            }
        }
        oxc_ast_visit::walk::walk_simple_assignment_target(self, target);
    }

    fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
        // `url.startsWith("javascript:")`: a string searched for, never code (review 12).
        if let Some(member) = call.callee.without_parentheses().as_member_expression()
            && member.static_property_name().is_some_and(|name| {
                matches!(
                    name.as_str().unwrap_or(""),
                    "startsWith"
                        | "endsWith"
                        | "includes"
                        | "indexOf"
                        | "lastIndexOf"
                        | "replace"
                        | "replaceAll"
                )
            })
            && let Some(Expression::StringLiteral(literal)) = call
                .arguments
                .first()
                .and_then(|argument| argument.as_expression())
                .map(|argument| argument.without_parentheses().get_inner_expression())
            // Only an inert URL (`"javascript:"`): a method of that name may be anyone's, and
            // hand its argument to a link (review 13 S1).
            && inert_script_url(&literal.value.display().to_string())
        {
            self.inert_urls.insert(literal.span.start);
        }
        // `render(() => <App />, document.getElementById("root"))`: the container is Solid's.
        if let Some(container) = self.mount_container(call) {
            self.visit_expression(&call.callee);
            for argument in &call.arguments {
                match argument.as_expression() {
                    Some(argument) if std::ptr::eq(argument, container) => {}
                    _ => self.visit_argument(argument),
                }
            }
            return;
        }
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
                None => self.flags |= flags::BUILD | flags::DOM,
            }
        }
        // `el.setAttribute("aria-hidden", "true")`: the name it writes, where a token spells
        // it; any other use of an attribute writer is unknown (its read, below).
        if let Some(member) = call.callee.without_parentheses().as_member_expression()
            && let Some(method) = member.static_property_name()
            && let Some((_, at)) = ATTRIBUTE_WRITERS
                .iter()
                .find(|(writer, _)| Some(*writer) == method.as_str())
        {
            let name = call
                .arguments
                .get(*at)
                .and_then(|argument| argument.as_expression())
                .and_then(spelled_key);
            match name {
                Some(name) if *at != usize::MAX => {
                    self.names.push(name);
                    self.visit_expression(member.object());
                    for argument in &call.arguments {
                        self.visit_argument(argument);
                    }
                    return;
                }
                // `animate()`: the style it animates (`display`, `visibility` too).
                _ if *at == usize::MAX => {
                    self.names.push("style".to_owned());
                    self.visit_expression(member.object());
                    for argument in &call.arguments {
                        self.visit_argument(argument);
                    }
                    return;
                }
                _ => self.dom(),
            }
        }
        oxc_ast_visit::walk::walk_call_expression(self, call);
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        match expression {
            // A function's `this` may be the element whose listener runs it.
            Expression::ThisExpression(_) if self.classes == 0 => self.dom(),
            Expression::UnaryExpression(unary)
                if unary.operator == oxc_syntax::operator::UnaryOperator::Delete =>
            {
                if let Some(member) = unary
                    .argument
                    .without_parentheses()
                    .get_inner_expression()
                    .as_member_expression()
                {
                    match member.static_property_name() {
                        Some(name) => self.names.push(name.display().to_string()),
                        None => self.dom(),
                    }
                }
            }
            _ => {}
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
                // `typeof name` never throws, and reads no element.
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
        if !self.unbound(identifier) {
            return;
        }
        let name = identifier.name.as_str();
        if !SHARED_GLOBALS.contains(&name) {
            self.flags |= flags::GLOBAL;
            // The global object read as a value: what it holds differs by build.
            if matches!(name, "globalThis" | "global") {
                self.flags |= flags::BUILD;
            }
        }
        // A global that may be an element (an id's), the window or the document read whole,
        // or code built from a string.
        if !(SHARED_GLOBALS.contains(&name) || GLOBAL_SAFE.contains(&name))
            || matches!(name, "Function" | "Reflect" | "eval" | "Object" | "Proxy")
        {
            self.dom();
        }
    }

    fn visit_static_member_expression(
        &mut self,
        member: &oxc_ast::ast::StaticMemberExpression<'a>,
    ) {
        let key = member.property.name.as_str();
        self.member_name(key);
        if let Some(object) = self.global_object(&member.object) {
            self.global_member(object, key);
            return;
        }
        // `Object.keys(x)`, `Object.freeze(x)`: no element written (`Object.assign` and
        // `Object.defineProperty` are [`DOM_MEMBERS`]'s).
        if let Expression::Identifier(object) = member.object.without_parentheses()
            && object.name == "Object"
            && self.unbound(object)
        {
            return;
        }
        oxc_ast_visit::walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(
        &mut self,
        member: &oxc_ast::ast::ComputedMemberExpression<'a>,
    ) {
        match spelled_key(&member.expression) {
            Some(key) => {
                self.member_name(&key);
                if let Some(object) = self.global_object(&member.object) {
                    self.global_member(object, &key);
                    return;
                }
            }
            // `x[key]`: any member.
            None => self.dom(),
        }
        oxc_ast_visit::walk::walk_computed_member_expression(self, member);
    }

    /// `{props.children}` as a JSX child: Solid inserts it in place.
    fn visit_jsx_child(&mut self, child: &oxc_ast::ast::JSXChild<'a>) {
        if let oxc_ast::ast::JSXChild::ExpressionContainer(container) = child
            && let Some(expression) = container.expression.as_expression()
            && let Some(object) = children_read(expression)
        {
            self.visit_expression(object);
            return;
        }
        oxc_ast_visit::walk::walk_jsx_child(self, child);
    }

    /// `const { parentElement, setAttribute } = el`: a member read by destructuring.
    fn visit_binding_property(&mut self, property: &oxc_ast::ast::BindingProperty<'a>) {
        match property
            .key
            .static_name()
            .as_ref()
            .and_then(|name| name.as_str())
        {
            Some(name) => self.member_name(name),
            None => self.dom(),
        }
        oxc_ast_visit::walk::walk_binding_property(self, property);
    }

    /// `({ parentNode } = el)`.
    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &oxc_ast::ast::AssignmentTargetPropertyIdentifier<'a>,
    ) {
        self.member_name(property.binding.name.as_str());
        oxc_ast_visit::walk::walk_assignment_target_property_identifier(self, property);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        property: &oxc_ast::ast::AssignmentTargetPropertyProperty<'a>,
    ) {
        match property
            .name
            .static_name()
            .as_ref()
            .and_then(|name| name.as_str())
        {
            Some(name) => self.member_name(name),
            None => self.dom(),
        }
        oxc_ast_visit::walk::walk_assignment_target_property_property(self, property);
    }

    /// An object key `ref` (a spread may hand it to Solid as an element's `ref`), or a key no
    /// token spells.
    fn visit_object_property(&mut self, property: &oxc_ast::ast::ObjectProperty<'a>) {
        match property.key.static_name() {
            Some(name) if name == "ref" => self.dom(),
            // A spread may hand it to Solid as markup (review 7 B5), under a namespace too
            // (`"prop:innerHTML"`: review 8 lead).
            Some(name)
                if MARKUP_ATTRIBUTES.iter().any(|markup| {
                    name.as_str()
                        .is_some_and(|name| markup.eq_ignore_ascii_case(local_name(name)))
                }) =>
            {
                if spelled_key(&property.value).is_none_or(|text| markup_runs_code(&text)) {
                    self.dom();
                }
            }
            // A spread may hand it to Solid as an inline handler attribute (`onerror: "…"`):
            // code the scan does not read (review 8 lead).
            Some(name) if name.as_str().is_some_and(inline_handler_name) => {
                self.handler_value(Some(&property.value));
            }
            Some(_) => {}
            None => self.dom(),
        }
        oxc_ast_visit::walk::walk_object_property(self, property);
    }

    /// A frame (its document's scripts reach the page's elements) or a `<script>` written as
    /// JSX: code the scan does not read (review 7 B5).
    fn visit_jsx_opening_element(&mut self, element: &oxc_ast::ast::JSXOpeningElement<'a>) {
        if let oxc_ast::ast::JSXElementName::Identifier(tag) = &element.name {
            let tag = tag.name.to_ascii_lowercase();
            if FRAMES.contains(&tag.as_str()) || tag == "script" {
                self.dom();
            }
        }
        // Its attributes are a native element's, written as they stand: a component may join
        // one to code (review 13 A2').
        let native = std::mem::replace(
            &mut self.native,
            matches!(
                element.name,
                oxc_ast::ast::JSXElementName::Identifier(_)
                    | oxc_ast::ast::JSXElementName::NamespacedName(_)
            ),
        );
        oxc_ast_visit::walk::walk_jsx_opening_element(self, element);
        self.native = native;
    }

    fn visit_jsx_attribute(&mut self, attribute: &oxc_ast::ast::JSXAttribute<'a>) {
        // Markup written (`innerHTML`, `srcdoc`, in any spelling or namespace): its handlers and
        // frames run code the scan does not read (review 7 B5).
        let local = match &attribute.name {
            oxc_ast::ast::JSXAttributeName::Identifier(name) => name.name.as_str(),
            oxc_ast::ast::JSXAttributeName::NamespacedName(name) => name.name.name.as_str(),
        };
        if MARKUP_ATTRIBUTES
            .iter()
            .any(|markup| markup.eq_ignore_ascii_case(local))
        {
            let text = match &attribute.value {
                Some(oxc_ast::ast::JSXAttributeValue::StringLiteral(literal)) => {
                    Some(literal.value.display().to_string())
                }
                Some(oxc_ast::ast::JSXAttributeValue::ExpressionContainer(container)) => {
                    container.expression.as_expression().and_then(spelled_key)
                }
                _ => None,
            };
            if text.is_none_or(|text| markup_runs_code(&text)) {
                self.dom();
            }
        }
        let name = match &attribute.name {
            oxc_ast::ast::JSXAttributeName::Identifier(name) => Some(name.name.as_str()),
            oxc_ast::ast::JSXAttributeName::NamespacedName(_) => None,
        };
        let value = match &attribute.value {
            Some(oxc_ast::ast::JSXAttributeValue::ExpressionContainer(container)) => {
                container.expression.as_expression()
            }
            _ => None,
        };
        if name == Some("ref") && !value.is_some_and(|value| self.stores_only(value)) {
            self.dom();
        }
        // An inline handler attribute (`onerror="…"`, written as an attribute by Solid): code
        // the scan does not read (review 8 lead), but a function written in place, whose text
        // as a handler's body runs nothing.
        if name.is_some_and(inline_handler_name) {
            self.handler_value(value);
        }
        // A `javascript:` URL (`href="javascript:…"`): code the scan does not read, as an
        // inline handler's (review 10 B4). A JSX string is markup (its character references
        // may spell the scheme: [`script_url`]); an inert URL as the whole value is no code
        // (review 11 N1); any other string spelling the scheme is code
        // ([`ModuleWalk::visit_string_literal`]).
        // A JSX string's character references are decoded where Solid writes it (review 12):
        // read decoded, in any attribute (an SVG `<set to>`).
        // On a native element the string is the attribute's whole value (review 13 F2r'): code
        // where it starts with the scheme ([`starts_script_url`]); a component's prop is any
        // string ([`ModuleWalk::visit_string_literal`]).
        match &attribute.value {
            Some(oxc_ast::ast::JSXAttributeValue::StringLiteral(literal)) if self.native => {
                let text = literal.value.display().to_string();
                if attribute_runs_code(local, &text) {
                    self.dom();
                }
                self.inert_urls.insert(literal.span.start);
            }
            Some(oxc_ast::ast::JSXAttributeValue::StringLiteral(_)) => {}
            _ => {
                if self.native
                    && url_attribute(local)
                    && let Some(value) = value
                {
                    self.inert_url(value);
                }
            }
        }
        // `children={props.children}`: handed on as the receiver's own `children`.
        if name == Some("children")
            && let Some(object) = value.and_then(children_read)
        {
            self.visit_expression(object);
            return;
        }
        oxc_ast_visit::walk::walk_jsx_attribute(self, attribute);
    }

    fn visit_variable_declaration(&mut self, declaration: &oxc_ast::ast::VariableDeclaration<'a>) {
        for declarator in &declaration.declarations {
            self.declared(declaration.kind, declarator);
        }
        oxc_ast_visit::walk::walk_variable_declaration(self, declaration);
    }

    fn visit_try_statement(&mut self, statement: &oxc_ast::ast::TryStatement<'a>) {
        self.flags |= flags::CATCHES;
        oxc_ast_visit::walk::walk_try_statement(self, statement);
    }
}

/// [`scan_module`]'s syntax-tree flags of a program a host has parsed already, without the
/// text's tokens or the imports' (the [`flags::DOM`], mark and global reads its walk finds).
pub fn walk_flags(program: &oxc_ast::ast::Program<'_>, scoping: &oxc_semantic::Scoping) -> u8 {
    walk_scan(program, scoping).0
}

/// The written names, [`normal_name`]d, sorted, without repeats.
fn sorted_names(names: Vec<String>) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|name| normal_name(name)).collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// [`walk_flags`] and the names the module writes ([`ModuleScan::names`]).
pub fn walk_scan(
    program: &oxc_ast::ast::Program<'_>,
    scoping: &oxc_semantic::Scoping,
) -> (u8, Vec<Box<str>>) {
    // A stack sized for the text, as [`scan_module`]'s (#54).
    solid_kernel::stack::for_source(program.source_text, || walk_on_stack(program, scoping))
}

fn walk_on_stack(
    program: &oxc_ast::ast::Program<'_>,
    scoping: &oxc_semantic::Scoping,
) -> (u8, Vec<Box<str>>) {
    let mut walk = ModuleWalk::new(scoping, program);
    oxc_ast_visit::Visit::visit_program(&mut walk, program);
    walk.check_handlers(program);
    walk.finish();
    let names = sorted_names(walk.names)
        .into_iter()
        .map(Into::into)
        .collect();
    (walk.flags, names)
}

/// What a page writes around a mount point ([`flags::SPELLCHECK`], [`flags::HIDES`]): an
/// element's `spellcheck`, `aria-hidden`, `hidden`, `inert`, `style` or `popover` attribute
/// (any value: a static one never changes), a `<details>`, `<dialog>` or `<template>`, an
/// inline script whose [`scan_module`] flags one; and whether code it holds may write any
/// element's attribute ([`flags::DOM`]): an inline script's flags, an event handler attribute
/// (`onload="…"`, code the scan does not read), a script it loads that the scan does not read
/// (`script` answers for a local `src`: a module the host scans, whose flags count there), a
/// script of a type the scan does not know. Second, the ids its elements carry; third, the
/// names its inline scripts write ([`ModuleScan::names`]). Tags and attributes are read as
/// HTML's tokenizer does ([`tags`]).
pub fn page_marks(text: &str, script: &dyn Fn(&str) -> bool) -> (u8, Vec<Box<str>>, Vec<Box<str>>) {
    let unknown = flags::SPELLCHECK | flags::HIDES | flags::DOM;
    let mut marks = 0;
    let mut ids = Vec::new();
    let mut names = Vec::new();
    for tag in tags(text) {
        for (attribute, value) in &tag.attributes {
            marks |= attribute_mark(attribute);
            if matches!(attribute.as_str(), "style" | "popover") {
                marks |= flags::HIDES;
            }
            // An event handler's code (`<body onload="…">`), a `javascript:` URL's: not read.
            if attribute.starts_with("on") {
                marks |= unknown;
            }
            // Any attribute whose decoded value spells the scheme (an SVG `<set to>`: review
            // 12), a URL's whose character references may.
            if value.is_some_and(|value| attribute_runs_code(attribute, value)) {
                marks |= unknown;
            }
        }
        if matches!(tag.name.as_str(), "details" | "dialog" | "template") {
            marks |= flags::HIDES;
        }
        // A document it loads (a same-origin frame's scripts reach the parent's elements), or a
        // base URL that moves where its scripts load from: code the scan does not read (review
        // 7 B5).
        if FRAMES.contains(&tag.name.as_str()) || tag.name == "base" {
            marks |= unknown;
        }
        // A disabled `<fieldset>` disables the fields below it: their spelling is shown
        // neither way (review 5 B5).
        if tag.name.eq_ignore_ascii_case("fieldset") && tag.attribute("disabled").is_some() {
            marks |= flags::SPELLCHECK;
        }
        match tag.attribute("id") {
            Some(Some(id)) if !id.contains('&') => ids.push(id.into()),
            Some(Some(_)) => marks |= flags::SPELLCHECK | flags::HIDES,
            _ => {}
        }
        if tag.name == "script" {
            if let Some(src) = tag.attribute("src") {
                if !readable(src).is_some_and(script) {
                    marks |= unknown;
                }
                continue;
            }
            let kind = tag
                .attribute("type")
                .flatten()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if matches!(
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
            ) {
                let scanned = scan_module(tag.content.unwrap_or(""), SourceType::mjs());
                marks |= scanned.flags & unknown;
                // A module it imports: not landed against the scan (review 7 B5).
                if !scanned.specifiers.is_empty() {
                    marks |= unknown;
                }
                names.extend(scanned.names.into_iter().map(Into::into));
            } else if kind == "importmap" || !kind.contains("json") {
                // A type the scan does not know may still run; an import map sends a bare
                // specifier the scan reads as a package's to any module (review 8 lead: a
                // quiet package's name mapped to a page writer).
                marks |= unknown;
            }
        }
    }
    (marks, ids, names)
}

/// The elements that load a document of their own, whose scripts may reach the page's
/// elements (same origin): code no scan reads.
pub const FRAMES: [&str; 6] = [
    "iframe",
    "frame",
    "object",
    "embed",
    "portal",
    "fencedframe",
];

/// The bindings of `program` proven to hold a function: a function declaration never
/// redeclared or written, a `const` declared with a function or an arrow.
fn function_bindings(
    program: &oxc_ast::ast::Program<'_>,
    scoping: &oxc_semantic::Scoping,
) -> rustc_hash::FxHashSet<oxc_semantic::SymbolId> {
    struct Found<'s> {
        scoping: &'s oxc_semantic::Scoping,
        symbols: rustc_hash::FxHashSet<oxc_semantic::SymbolId>,
    }
    impl<'a> oxc_ast_visit::Visit<'a> for Found<'_> {
        fn visit_function(
            &mut self,
            function: &oxc_ast::ast::Function<'a>,
            flags: oxc_syntax::scope::ScopeFlags,
        ) {
            if function.is_declaration()
                && let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
                && self.scoping.symbol_redeclarations(symbol).is_empty()
                && self
                    .scoping
                    .get_resolved_references(symbol)
                    .all(|reference| !reference.is_write())
            {
                self.symbols.insert(symbol);
            }
            oxc_ast_visit::walk::walk_function(self, function, flags);
        }
        fn visit_variable_declaration(
            &mut self,
            declaration: &oxc_ast::ast::VariableDeclaration<'a>,
        ) {
            if declaration.kind == oxc_ast::ast::VariableDeclarationKind::Const {
                for declarator in &declaration.declarations {
                    if let oxc_ast::ast::BindingPattern::BindingIdentifier(id) = &declarator.id
                        && let Some(symbol) = id.symbol_id.get()
                        && declarator.init.as_ref().is_some_and(inert_handler)
                    {
                        self.symbols.insert(symbol);
                    }
                }
            }
            oxc_ast_visit::walk::walk_variable_declaration(self, declaration);
        }
    }
    let mut found = Found {
        scoping,
        symbols: rustc_hash::FxHashSet::default(),
    };
    oxc_ast_visit::Visit::visit_program(&mut found, program);
    found.symbols
}

/// A name without its namespace (`prop:innerHTML`: `innerHTML`).
fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Whether `name` is an inline handler attribute's (`on` and a lower-case ASCII letter, as
/// Solid writes it: an attribute, not a listener).
fn inline_handler_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() > 2 && bytes[0] == b'o' && bytes[1] == b'n' && bytes[2].is_ascii_lowercase()
}

/// Whether a handler attribute's value, as text, runs nothing: a function or arrow written in
/// place (`() => x` as a handler's body is an expression statement that makes a function; a
/// `function` one does not parse), a number, a boolean, `null`, an array of those.
fn inert_handler(value: &Expression<'_>) -> bool {
    match value.without_parentheses().get_inner_expression() {
        Expression::ArrowFunctionExpression(_)
        | Expression::FunctionExpression(_)
        | Expression::NumericLiteral(_)
        | Expression::BooleanLiteral(_)
        | Expression::NullLiteral(_) => true,
        // `[handler, 1]`: its items joined by `,`, each a function or a literal that runs
        // nothing.
        Expression::ArrayExpression(array) => array.elements.iter().all(|element| {
            element.as_expression().is_some_and(|item| {
                !matches!(item, Expression::ArrayExpression(_)) && inert_handler(item)
            })
        }),
        _ => false,
    }
}

/// The JSX attributes that write markup or a document an element shows (`innerHTML`'s
/// `<img onerror>`, a frame's `srcdoc`): code no scan reads, lowercased.
const MARKUP_ATTRIBUTES: [&str; 3] = ["innerhtml", "outerhtml", "srcdoc"];

/// Whether markup written as an element's content (`innerHTML`, `srcdoc`) may run code: a
/// handler attribute (`onerror`), a script, a frame or a base URL ([`FRAMES`]), as HTML's
/// tokenizer reads it ([`tags`]); a character reference is not decoded, so any `&` may.
pub fn markup_runs_code(text: &str) -> bool {
    text.contains('&')
        || tags(text).iter().any(|tag| {
            tag.name == "script"
                || tag.name == "base"
                || FRAMES.contains(&tag.name.as_str())
                || tag.attributes.iter().any(|(attribute, value)| {
                    attribute.starts_with("on")
                        || value.is_some_and(|value| attribute_runs_code(attribute, value))
                })
        })
}

/// Whether markup's attribute `name="value"` may run a `javascript:` URL: its value, its
/// character references decoded, starts with one not inert ([`starts_script_url`]), or a URL's
/// references may spell the scheme ([`script_url`]).
fn attribute_runs_code(name: &str, value: &str) -> bool {
    let decoded = decode_references(value);
    !inert_script_url(&decoded)
        && (starts_script_url(&decoded) || (url_attribute(name) && script_url(value)))
}

/// Whether an attribute's whole `value` (its references decoded) is a `javascript:` URL as the
/// URL parser reads it: leading spaces and C0 controls dropped, tabs and newlines removed, the
/// scheme in any case (an SVG `<set to>`, a link's `href`). Text that only holds the word
/// (`<meta content="… JavaScript: …">`) is none (review 13).
pub fn starts_script_url(value: &str) -> bool {
    let text: String = value
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .take(11)
        .collect();
    text.eq_ignore_ascii_case("javascript:")
}

/// The bodies a `javascript:` URL runs nothing with (review 11 N1): matched exactly.
const INERT_BODIES: [&str; 6] = ["", ";", "void(0)", "void 0", "void(0);", "void 0;"];

/// Whether `value`, as a URL attribute's whole value, is an inert `javascript:` URL
/// (`javascript:void(0)`, `javascript:;`): as the URL parser reads it, leading and trailing
/// spaces and C0 controls dropped, tabs and newlines removed, the scheme in any case; the body
/// exactly one of [`INERT_BODIES`] (a character reference or a `%` never is).
pub fn inert_script_url(value: &str) -> bool {
    let text: String = value
        .trim_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    text.get(..11)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("javascript:"))
        && INERT_BODIES.contains(&&text[11..])
}

/// Whether a JS string `text` spells a `javascript:` URL anywhere (tabs and newlines removed,
/// any case): written as a URL, code a link or a form runs (review 11 F2). Not where markup it
/// holds closes an inert one: the scheme right after an attribute's opening quote and the body
/// one of [`INERT_BODIES`] then the same quote, or after `=` and the body then `>` or a space
/// (`'<a href="javascript:;">'`). The scheme starting the string is code
/// (`"javascript:" + code`, `"javascript:'';code"`: review 12 A1); a URL's whole value is
/// judged by its place ([`ModuleWalk::inert_urls`]).
pub fn spells_script_url(text: &str) -> bool {
    if !text.contains(':') {
        return false;
    }
    let text: String = text
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect::<String>()
        .to_ascii_lowercase();
    text.match_indices("javascript:").any(|(at, scheme)| {
        let rest = &text[at + scheme.len()..];
        let closes = |end: &dyn Fn(char) -> bool| {
            INERT_BODIES.iter().any(|body| {
                rest.strip_prefix(body)
                    .and_then(|after| after.chars().next())
                    .is_some_and(end)
            })
        };
        match text[..at]
            .trim_end_matches(|c: char| c <= ' ')
            .chars()
            .last()
        {
            Some(quote @ ('"' | '\'')) => !closes(&|end| end == quote),
            Some('=') => !closes(&|end| end == '>' || end.is_ascii_whitespace()),
            _ => true,
        }
    })
}

/// `text` with the character references that may spell a `javascript:` URL decoded (review 12:
/// a JSX string or a page's attribute is markup): numeric ones (`&#106;`, `&#x6A;`, the `;`
/// optional) and `&colon;`, `&Tab;`, `&NewLine;`. No other named reference is an ASCII
/// letter, a colon, a tab or a newline.
pub fn decode_references(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('&') {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let body = &rest[1..];
        let numeric = body.strip_prefix('#').and_then(|digits| {
            let (radix, digits) = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => (16, hex),
                None => (10, digits),
            };
            let len = digits
                .find(|c: char| !c.is_digit(radix))
                .unwrap_or(digits.len());
            let value = u32::from_str_radix(&digits[..len], radix).ok()?;
            let consumed = rest.len() - digits.len() + len;
            let consumed = consumed + usize::from(rest[consumed..].starts_with(';'));
            Some((char::from_u32(value).unwrap_or('\u{fffd}'), consumed))
        });
        let named = || {
            [("colon;", ':'), ("tab;", '\t'), ("newline;", '\n')]
                .iter()
                .find(|(name, _)| {
                    body.get(..name.len())
                        .is_some_and(|spelled| spelled.eq_ignore_ascii_case(name))
                })
                .map(|(name, c)| (*c, 1 + name.len()))
        };
        match numeric.or_else(named) {
            Some((c, consumed)) => {
                out.push(c);
                rest = &rest[consumed..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    std::borrow::Cow::Owned(out)
}

/// Whether the attribute `name` (any spelling, any namespace) takes a URL a `javascript:` one
/// runs from: a link's, a form's, a frame's or an object's.
pub fn url_attribute(name: &str) -> bool {
    ["href", "src", "action", "formaction", "data"]
        .iter()
        .any(|url| url.eq_ignore_ascii_case(local_name(name)))
}

/// Whether `value` may be a `javascript:` URL (review 10 B4: a link's or a form's code, run
/// when followed, as an inline handler's): as the URL parser reads it, its leading spaces and
/// C0 controls dropped, tabs and newlines removed, the scheme in any case; or a character
/// reference (`&`) before the scheme could end, which may spell it.
pub fn script_url(value: &str) -> bool {
    let mut scheme = String::new();
    for c in value
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
    {
        match c {
            '&' => return true,
            ':' => return scheme.eq_ignore_ascii_case("javascript"),
            c if c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.') => scheme.push(c),
            _ => return false,
        }
        if scheme.len() > "javascript".len() {
            return false;
        }
    }
    false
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
        // A package outside the quiet list, or an import no token spells, may load anything:
        // every element may be written.
        let dom = flags::DOM | flags::SPELLCHECK | flags::HIDES;
        assert_eq!(scan_source("import x from 'kobalte';"), flags::BUILD | dom);
        assert_eq!(
            scan_source("const m = await import(name);"),
            flags::BUILD | dom
        );
        assert_eq!(scan_source("import './app.css';"), 0);
        // The style picture left this scan (owner, 2026-12-10): a style is no flag.
        assert_eq!(scan_source("<div style={{ color: 'red' }} />"), 0);
        assert_eq!(scan_source("<img draggable={false} />"), 0);
        assert_eq!(
            scan_source("if (isServer) {}"),
            // An unbound name is a global nothing declares: it may be an element.
            flags::BUILD | flags::GLOBAL | dom
        );
        assert_eq!(scan_source("const imported = 1; const fromage = 2;"), 0);
    }

    /// Review 6's directive: the proof that no code outside an element writes it is
    /// fail-closed. Anything that may reach an element it was not handed, or write under a name
    /// no token spells, is [`flags::DOM`]; the one query kept is the container handed to
    /// Solid's `render`. Each row of review 6's B4, B5, B6 is one here.
    #[test]
    fn dom_is_fail_closed() {
        let dom = |source: &str| scan_any(source).flags & flags::DOM != 0;
        for (source, expected) in [
            // The app's mount line, `{props.children}` in place, a ref that stores its element.
            (
                "import { render } from \"@solidjs/web\";\nconst App = () => <p />;\nrender(() => <App />, document.getElementById(\"root\")!);",
                false,
            ),
            (
                "import { render as mount } from \"@solidjs/web\";\nconst App = () => <p />;\nmount(() => <App />, document.querySelector(\"#app\") as HTMLElement);",
                false,
            ),
            (
                "import { hydrate } from \"@solidjs/web\";\nconst App = () => <p />;\nhydrate(() => <App />, document.body);",
                false,
            ),
            (
                "export const Layout = (props) => <main><nav />{props.children}</main>;",
                false,
            ),
            ("let el; export const A = () => <div ref={el} />;", false),
            (
                "let el; export const A = () => <div ref={(e) => (el = e)} />;",
                false,
            ),
            (
                "import { createSignal } from \"solid-js\"; const [n, setN] = createSignal(); export const A = () => <div ref={(e) => { setN(e); }} />;",
                false,
            ),
            // The `ref` allow-list: a block of stores, a static key of a name, a literal kept,
            // a signal's getter (it ignores the element) or setter.
            (
                "let a, b; let named = false; const holder = { el: null }; export const A = () => <div ref={(e) => { a = e; b = e; holder.el = e; named = true; }} />;",
                false,
            ),
            (
                "import { createSignal } from \"solid-js\"; const [n, setN] = createSignal(0); export const A = () => <div ref={n} />;",
                false,
            ),
            // Not answered: a binding that may hold a function (a value, a later write, a
            // redeclaration, a `const`), a derived signal's getter, an async arrow, a call of
            // a name the walk does not answer, a member.
            (
                "const f = (e) => {}; export const A = () => <div ref={f} />;",
                true,
            ),
            (
                "let f; f = (e) => {}; export const A = () => <div ref={f} />;",
                true,
            ),
            (
                "var f; var f = (e) => {}; export const A = () => <div ref={f} />;",
                true,
            ),
            (
                "import { createSignal } from \"solid-js\"; const [n] = createSignal(() => 1); export const A = () => <div ref={n} />;",
                true,
            ),
            (
                "let el; export const A = () => <div ref={async (e) => { el = e; }} />;",
                true,
            ),
            (
                "const decorate = (e) => {}; export const A = () => <div ref={(e) => decorate(e)} />;",
                true,
            ),
            ("export const A = (props) => <div ref={props.r} />;", true),
            (
                "const el = 1; export const A = () => <div ref={(e) => (el = e)} />;",
                true,
            ),
            (
                "export const f = (n) => { document.title = String(n); };",
                false,
            ),
            (
                "export const f = () => { console.log(Math.max(1, 2)); setTimeout(() => {}, 1); };",
                false,
            ),
            ("export const f = (a) => a[0] + a[\"x\"];", false),
            ("import './app.css'; import { A } from './a';", false),
            // Queries and traversals, in any spelling (B1, B4, B5).
            (
                "document.querySelector(\"#banner\").title = \"Status\";",
                true,
            ),
            ("document.getElementById(\"label\").title;", true),
            ("export const f = (el) => el.form.title;", true),
            ("export const f = (el) => el.nextElementSibling;", true),
            (
                "export const f = (el) => el.ariaLabelledByElements[0];",
                true,
            ),
            (
                "export const f = (el) => { const { parentNode } = el; return parentNode; };",
                true,
            ),
            (
                "export const f = (el) => { let p; ({ parentNode: p } = el); return p; };",
                true,
            ),
            ("export const f = (el) => el[\"parentElement\"];", true),
            ("export const f = (e) => e.currentTarget;", true),
            (
                "export const T = (props) => { const kids = props.children; return <div>{kids}</div>; };",
                true,
            ),
            (
                "export const T = (props) => <div title={props.children} />;",
                true,
            ),
            (
                "import { render } from \"@solidjs/web\";\nconst App = () => <p />;\nrender(() => <App />, document.getElementById(id));",
                true,
            ),
            (
                "import { render } from \"./mine\";\nconst App = () => <p />;\nrender(() => <App />, document.getElementById(\"root\"));",
                true,
            ),
            (
                "export const f = (n) => { document.body.title = String(n); };",
                true,
            ),
            // Computed members, globals, `this` (B4, B6).
            (
                "export const f = (el, relation) => el[relation].title;",
                true,
            ),
            (
                "window[\"doc\" + \"ument\"][\"getElement\" + \"ById\"](\"label\").title = \"Save\";",
                true,
            ),
            ("label.title = \"Save\";", true),
            ("window.label.title = \"Save\";", true),
            ("export const d = document;", true),
            ("export function h() { this.title = \"x\"; }", true),
            ("Reflect.set(x, \"title\", 1);", true),
            ("Object.assign(x, { title: 1 });", true),
            ("with (x) { title = 1; }", true),
            // Code the scan does not read: a package's, an unspelled module.
            ("import { decorate } from \"decorate\";\ndecorate(1);", true),
            ("const m = await import(name);", true),
            ("import Alias = holder.current;", true),
            // A `ref` that does more than store its element, anywhere; an object key `ref`.
            (
                "export const A = () => <div ref={(el) => el.focus()} />;",
                true,
            ),
            ("export const A = (props) => <div ref={props.ref} />;", true),
            (
                "export const A = () => <span {...{ ref: decorate }} />;",
                true,
            ),
            ("export const o = { [key]: 1 };", true),
            // Attribute writers but by a spelled name.
            (
                "export const f = (el, name) => el.setAttribute(name, \"x\");",
                true,
            ),
            (
                "export const f = (el) => { const set = el.setAttribute; return set; };",
                true,
            ),
            ("export const f = (el) => el.attributes.title;", true),
            ("export const f = (el) => el.innerHTML;", true),
        ] {
            assert_eq!(dom(source), expected, "{source}");
        }
        // A module that does not parse (a `.tsrx` one, review 6 B6): everything unknown.
        let tsrx = scan_any("export function Decorator() @{ <span /> }");
        assert!(!tsrx.parsed);
        assert_eq!(tsrx.flags & flags::UNREAD, flags::UNREAD);
    }

    /// The names code writes: a member assigned, updated or deleted (any receiver but the
    /// window and the document), an attribute writer's spelled name, a style's.
    #[test]
    fn names_a_module_writes() {
        let names = |source: &str| scan_any(source).names;
        for (source, expected) in [
            (
                "export const f = (el) => { el.title = \"x\"; };",
                vec!["title"],
            ),
            (
                "export const f = (el) => { el[\"ariaPressed\"] ||= \"x\"; };",
                vec!["ariapressed"],
            ),
            (
                "export const f = (el) => el.setAttribute(\"Aria-Pressed\", \"x\");",
                vec!["ariapressed"],
            ),
            (
                "export const f = (el) => el.removeAttribute(\"title\");",
                vec!["title"],
            ),
            (
                "export const f = (el) => { el.n++; delete el.only; };",
                vec!["n", "only"],
            ),
            (
                "export const f = (el) => { ({ a: el.title } = {}); };",
                vec!["title"],
            ),
            (
                "export const f = (el) => { el.className = \"x\"; };",
                vec!["class"],
            ),
            ("export const f = (el) => el.style.display;", vec!["style"]),
            (
                "export const f = (el) => el.classList.add(\"x\");",
                vec!["class"],
            ),
            ("export const f = (d) => d.showModal();", vec!["open"]),
            ("export const f = (n) => { document.title = n; };", vec![]),
            ("export const f = (el) => el.title;", vec![]),
        ] {
            let expected: Vec<String> = expected.into_iter().map(str::to_owned).collect();
            assert_eq!(names(source), expected, "{source}");
        }
        assert!(names_write(&["ariapressed".into()], "aria-pressed"));
        assert!(names_write(&["dataset".into()], "data-note"));
        assert!(!names_write(&["title".into()], "aria-pressed"));
    }

    /// Review 5 B3: what the host's walk alone knows of the checked module (an import landing
    /// outside the scan) stays with it when its own text is read again.
    #[test]
    fn the_checked_module_keeps_its_landing() {
        let mut scan = ProgramScan::bare("/r");
        scan.modules = vec![
            (
                "/r/a.jsx".into(),
                flags::OUTSIDE | flags::BUILD | flags::OUTSIDE_DOM | flags::DOM,
            ),
            ("/r/b.jsx".into(), 0),
        ];
        assert!(scan.reaches_dom(Some("/r/a.jsx"), 0));
        assert_eq!(
            scan.marks(Some("/r/a.jsx"), 0),
            flags::SPELLCHECK | flags::HIDES
        );
        assert!(!scan.builds_agree(Some("/r/a.jsx"), 0));
        // Its own text's flags are its own: another module's view reads the entry whole.
        scan.modules[0].1 = flags::OUTSIDE | flags::BUILD;
        assert!(!scan.reaches_dom(Some("/r/a.jsx"), 0));
        assert_eq!(
            scan.marks(Some("/r/a.jsx"), 0),
            flags::SPELLCHECK | flags::HIDES
        );
        assert!(!scan.reaches_dom(Some("/r/b.jsx"), 0));
        scan.module_names = vec![("/r/b.jsx".into(), vec!["title".into()])];
        assert_eq!(
            scan.names_without(Some("/r/a.jsx")),
            vec![Box::<str>::from("title")]
        );
        assert!(scan.names_without(Some("/r/b.jsx")).is_empty());
    }

    /// Review 5 B5: a page's disabled `<fieldset>` around a mount point disables its fields.
    #[test]
    fn a_page_s_disabled_fieldset() {
        let (marks, _, _) = page_marks(
            "<fieldset disabled><div id=\"root\"></div></fieldset>",
            &|_| true,
        );
        assert_eq!(marks, flags::SPELLCHECK);
        let (marks, _, _) = page_marks("<fieldset><div id=\"root\"></div></fieldset>", &|_| true);
        assert_eq!(marks, 0);
    }

    /// Review 4 B2: a DOM write of a mark around a mount point.
    #[test]
    fn marks_from_the_tree() {
        let marks = |source: &str| scan_any(source).flags & (flags::SPELLCHECK | flags::HIDES);
        for (source, expected) in [
            (
                "export const f = (el) => { el.spellcheck = false; };",
                flags::SPELLCHECK,
            ),
            (
                "export const f = (el) => { el.hidden = true; };",
                flags::HIDES,
            ),
            (
                "export const f = (el) => { el.inert = true; };",
                flags::HIDES,
            ),
            (
                "export const f = (el) => { el.ariaHidden = \"true\"; };",
                flags::HIDES,
            ),
            (
                "export const f = (el) => { el[\"inert\"] = true; };",
                flags::HIDES,
            ),
            (
                "export const f = (el) => el.setAttribute(\"aria-hidden\", \"true\");",
                flags::HIDES,
            ),
            (
                "export const f = (el) => el.setAttribute(\"SPELLCHECK\", \"false\");",
                flags::SPELLCHECK,
            ),
            (
                "export const f = (el) => el.toggleAttribute(\"hidden\");",
                flags::HIDES,
            ),
            (
                "export const f = (el, name) => el.setAttribute(name, \"x\");",
                flags::SPELLCHECK | flags::HIDES,
            ),
            (
                "export const f = (el) => el.setAttribute(\"title\", \"x\");",
                0,
            ),
            ("export const f = (el) => el.hidden;", 0),
            ("export const App = () => <div hidden />;", 0),
        ] {
            assert_eq!(marks(source), expected, "{source}");
        }
    }

    #[test]
    fn script_urls() {
        for url in [
            "javascript:x()",
            "JavaScript:x()",
            " \u{1}javascript:x()",
            "java\tscript:x()",
            "java\nscript:x()",
            "&#106;avascript:x()",
            "javascript&colon;x()",
        ] {
            assert!(script_url(url), "{url:?}");
        }
        for url in [
            "",
            "/a?b=1&c=2",
            "https://x.test/?a&b",
            "#top",
            "mailto:a@b.test",
            "javascripts:x()",
            "x javascript:x()",
            "./javascript:x()",
        ] {
            assert!(!script_url(url), "{url:?}");
        }
        let all = |_: &str| true;
        assert_eq!(
            page_marks("<a href=\" JAVASCRIPT:document.title='x'\">x</a>", &all).0,
            flags::SPELLCHECK | flags::HIDES | flags::DOM
        );
        assert_eq!(page_marks("<a href=\"/docs?a=1&b=2\">x</a>", &all).0, 0);
        // Any attribute spelling the scheme (an SVG `<set to>`), its references decoded (review
        // 12).
        assert_eq!(
            page_marks("<a title=\"javascript:x\">x</a>", &all).0,
            flags::SPELLCHECK | flags::HIDES | flags::DOM
        );
        assert_eq!(
            page_marks("<set to=\"&#106;avascript&colon;x()\" />", &all).0,
            flags::SPELLCHECK | flags::HIDES | flags::DOM
        );
        assert_eq!(page_marks("<p title=\"Q&amp;A\">x</p>", &all).0, 0);
        assert_eq!(
            page_marks("<meta content=\"Needs JavaScript: on\">", &all).0,
            0
        );
        assert_eq!(
            decode_references("&#106;ava&#x73;cript&colon;x"),
            "javascript:x"
        );
        assert_eq!(decode_references("a&amp;b&#106"), "a&amp;bj");
        // Review 12 A1: the scheme starting the string is code, whatever follows.
        for text in [
            "javascript:'';x()",
            "javascript:void 0>x()",
            "javascript:",
            "javascript:void(0)",
        ] {
            assert!(spells_script_url(text), "{text:?}");
        }
        for text in [
            "<a href=\"javascript:void(0)\">",
            "<a href='javascript:;'>",
            "<a href=javascript:void(0)>",
        ] {
            assert!(!spells_script_url(text), "{text:?}");
        }
        assert!(spells_script_url("<a href=\"javascript:void(0)'\">"));
        assert!(markup_runs_code("<a href='javascript:x()'>x</a>"));
        assert_eq!(
            page_marks("<a href=\"javascript:void(0)\">x</a>", &all).0,
            0
        );
        assert!(inert_script_url(" javascript:void(0) "));
        assert!(inert_script_url("javascript:"));
        assert!(!inert_script_url("javascript:void(0);x()"));
        assert!(!inert_script_url("&#106;avascript:;"));
        for (source, dom) in [
            (
                "export const A = () => <a href=\"javascript:x()\">x</a>;",
                true,
            ),
            (
                "export const A = () => <a href={\"javascript:x()\"}>x</a>;",
                true,
            ),
            (
                "export const A = () => <button formaction={`javascript:x()`} />;",
                true,
            ),
            (
                "export const A = () => <a {...{ href: \"javascript:x()\" }}>x</a>;",
                true,
            ),
            (
                "export const A = () => <svg><a xlink:href=\"javascript:x()\" /></svg>;",
                true,
            ),
            ("export const A = () => <a href=\"/docs\">x</a>;", false),
            // Review 11 F2: any string spelling the scheme.
            (
                "export const A = () => <a href={\"javascript:\" + \"x()\"}>x</a>;",
                true,
            ),
            (
                "export const A = (p) => <a href={`javascript:${p.code}`}>x</a>;",
                true,
            ),
            (
                "const go = \"javascript:x()\";\nexport const A = () => <a href={go}>x</a>;",
                true,
            ),
            (
                "export const f = (a) => { a.href = \"javascript:x()\"; };",
                true,
            ),
            (
                "export const A = () => <svg><a><set attributeName=\"href\" to=\"javascript:x()\" /></a></svg>;",
                true,
            ),
            (
                "export const A = () => <a href={\"javascript:void(0)\" + \";x()\"}>x</a>;",
                true,
            ),
            (
                "export const A = () => <a title=\"javascript:x()\">x</a>;",
                true,
            ),
            (
                "export const A = () => <a href=\"javascript:void(0)%3Bx()\">x</a>;",
                true,
            ),
            // Review 11 N1: an inert URL as the whole value runs nothing.
            (
                "export const A = () => <a href=\"javascript:void(0)\">x</a>;",
                false,
            ),
            (
                "export const A = () => <a href={\"JavaScript:;\"}>x</a>;",
                false,
            ),
            (
                "export const A = () => <a {...{ href: \"javascript:void 0\" }}>x</a>;",
                false,
            ),
            (
                "export const m = '<a href=\"javascript:void(0)\">x</a>';",
                false,
            ),
            // Review 12 A1/A2: an inert body then a quote or `>` in a JS value; an inert value
            // on any object's URL key, joined later.
            (
                "export const A = () => <a href={\"javascript:'';x()\"}>x</a>;",
                true,
            ),
            (
                "export const A = () => <a {...{ href: \"javascript:void 0>x()\" }}>x</a>;",
                true,
            ),
            (
                "const L = { href: \"javascript:\" };\nexport const A = () => <a href={L.href + \"x()\"}>x</a>;",
                true,
            ),
            // Review 12: escapes in a template, references in a JSX string.
            (
                "export const A = (p) => <a href={`java\\x73cript:${p.c}`}>x</a>;",
                true,
            ),
            (
                "export const A = () => <svg><a><set attributeName=\"href\" to=\"&#106;avascript:x()\" /></a></svg>;",
                true,
            ),
            // A string searched for, never a URL (a sanitizer).
            (
                "export const safe = (u) => !u.trim().toLowerCase().startsWith(\"javascript:\");",
                false,
            ),
            (
                "export const safe = (u) => u.replace(\"javascript:\", \"\");",
                false,
            ),
            // Review 13: a search method's argument is exempt only as an inert URL; an inert
            // URL to a component may be joined to code; a native element's string is its whole
            // value.
            (
                "export const f = (l) => l.replace(\"javascript:x()\");",
                true,
            ),
            (
                "export const A = () => <Link href=\"javascript:\">x</Link>;",
                true,
            ),
            (
                "export const A = () => <Link {...{ href: \"javascript:void(0)\" }}>x</Link>;",
                true,
            ),
            (
                "export const A = () => <svg><set attributeName=\"href\" to=\"&#106;avascript: x()\" /></svg>;",
                true,
            ),
            (
                "export const A = () => <a href=\"javascript:void(0) >x()\">x</a>;",
                true,
            ),
            (
                "export const A = () => <meta content=\"Needs JavaScript: on\" />;",
                false,
            ),
            // Review 11 N2: a JS value's `&` is an ampersand.
            ("export const o = { data: \"R&D\", src: \"a&b\" };", false),
        ] {
            let flags = scan_module(source, SourceType::jsx()).flags;
            assert_eq!(flags & flags::DOM != 0, dom, "{source}");
        }
    }

    #[test]
    fn pages() {
        let all = |_: &str| true;
        let none = |_: &str| false;
        let page = "<html><body><div id=\"root\"></div><script type=\"module\" src=\"/src/index.jsx\"></script></body></html>";
        assert_eq!(page_marks(page, &all), (0, vec!["root".into()], Vec::new()));
        assert_eq!(
            page_marks(page, &none).0,
            flags::SPELLCHECK | flags::HIDES | flags::DOM
        );
        // p/r4/sp-body, sp-html, ar-body.
        assert_eq!(
            page_marks("<body spellcheck=\"false\"><div id=root></div>", &all).0,
            flags::SPELLCHECK
        );
        assert_eq!(
            page_marks("<html SpellCheck=false><div id=root></div>", &all).0,
            flags::SPELLCHECK
        );
        assert_eq!(
            page_marks(
                "<div aria-hidden=\"true\"><div id=\"root\"></div></div>",
                &all
            )
            .0,
            flags::HIDES
        );
        assert_eq!(page_marks("<body hidden>", &all).0, flags::HIDES);
        assert_eq!(page_marks("<main inert><div id=a>", &all).0, flags::HIDES);
        assert_eq!(
            page_marks("<script>document.body.spellcheck = false</script>", &all).0,
            flags::SPELLCHECK | flags::HIDES | flags::DOM
        );
        assert_eq!(
            page_marks("<!-- <body hidden> --><p>x</p>", &all),
            (0, Vec::new(), Vec::new())
        );
        assert_eq!(page_marks("<title><body hidden></title>", &all).0, 0);
        assert_eq!(
            page_marks("<div id=\"&#114;oot\">", &all).0,
            flags::SPELLCHECK | flags::HIDES
        );
        let mut scan = ProgramScan::bare("/app");
        scan.page_ids = vec!["app".into(), "root".into()];
        assert!(scan.page_id("root"));
        assert!(!scan.page_id("roo"));
        scan.modules = vec![("/app/a.js".into(), flags::HIDES), ("/app/b.js".into(), 0)];
        assert_eq!(scan.marks(Some("/app/b.js"), 0), flags::HIDES);
        assert_eq!(scan.marks(Some("/app/a.js"), 0), 0);
        assert_eq!(
            scan.marks(Some("/app/a.js"), flags::SPELLCHECK),
            flags::SPELLCHECK
        );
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
            // Ordinary JavaScript (owner, 2026-12-10): a timer, `eval` or `Function` is no
            // build branch the scan looks for.
            "setTimeout(() => {}, 10);",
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

    /// Review lane-a B2 (css-comment-import): the import list is the tree's.
    #[test]
    fn imports_from_the_tree() {
        assert_eq!(
            scan_any("import /* init */ 'theme';").specifiers,
            vec!["theme".to_owned()]
        );
        assert_ne!(scan_source("import /* init */ 'theme';") & flags::BUILD, 0);
        assert_eq!(scan_source("// import 'theme';\nconst a = 1;"), 0);
    }
}

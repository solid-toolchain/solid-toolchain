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
    /// The module may reach an element it did not render, or replace a subtree: a member
    /// that walks or queries the DOM or writes a subtree ([`super::DOM_REACH`]), or `document`
    /// read but for a member that reaches no element ([`super::DOCUMENT_ALONE`]), or a JSX
    /// `ref` handing its element to an import or a global; in a module that does not parse,
    /// any of those names or `ref` in its text. Its code
    /// (a `ref`, an effect, `onSettled`) may then write any element's attribute after Solid
    /// does (review 4 B1).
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
    /// The ids each module's code reaches an element by and writes it through, and nothing
    /// else ([`ModuleScan::ids`]: `document.getElementById("banner").title = …`), by module
    /// path, sorted; a module with none is not listed (review 5 FN1).
    pub module_ids: Vec<(Box<str>, Vec<Box<str>>)>,
    /// The same of the pages' inline scripts.
    pub page_reached: Vec<Box<str>>,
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

    /// Whether code the checked module (`path`, its own ids `own`) does not hold reaches an
    /// element by the id `id` ([`ProgramScan::module_ids`], [`ProgramScan::page_reached`]),
    /// or the module itself does.
    pub fn reaches_id(&self, path: Option<&str>, own: &[Box<str>], id: &str) -> bool {
        own.iter().any(|known| &**known == id)
            || self.page_reached.iter().any(|known| &**known == id)
            || self
                .module_ids
                .iter()
                .filter(|(module, _)| Some(&**module) != path)
                .any(|(_, ids)| ids.iter().any(|known| &**known == id))
    }

    /// Whether any code but the checked module's reaches an element by an id.
    pub fn reaches_ids(&self, path: Option<&str>) -> bool {
        !self.page_reached.is_empty()
            || self
                .module_ids
                .iter()
                .any(|(module, _)| Some(&**module) != path)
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
    /// The ids its code reaches an element by and writes that element only, sorted
    /// ([`ProgramScan::module_ids`]): `document.getElementById("x")` whose result is the
    /// object of a member that reaches no other element (`.title = …`, `.setAttribute(…)`).
    /// Any other use of such a query is [`flags::DOM`] (review 5 FN1).
    pub ids: Vec<String>,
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
        // Unread: anything may hold.
        let (specifiers, _) = specifiers(text);
        // What reaches the DOM, by its tokens (a module another dialect writes: `.tsrx`).
        let dom = if DOM_REACH
            .iter()
            .chain(["document", "ref"].iter())
            .any(|token| text.contains(token))
        {
            flags::DOM
        } else {
            0
        };
        return ModuleScan {
            flags: found | (flags::UNREAD & !flags::DOM) | dom,
            specifiers: specifiers.into_iter().map(str::to_owned).collect(),
            parsed: false,
            ids: Vec::new(),
        };
    };
    let scoping = oxc_semantic::SemanticBuilder::new()
        .with_build_nodes(false)
        .build(&module.program)
        .semantic
        .into_scoping();
    let mut walk = ModuleWalk::new(&scoping, &module.program);
    oxc_ast_visit::Visit::visit_program(&mut walk, &module.program);
    walk.finish();
    found |= walk.flags;
    if walk.specifiers.iter().any(|specifier| !quiet(specifier)) {
        found |= flags::BUILD;
    }
    let mut ids = walk.ids;
    ids.sort_unstable();
    ids.dedup();
    ModuleScan {
        flags: found,
        specifiers: walk.specifiers,
        parsed: true,
        ids,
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

/// The members through which code reaches an element it was not handed, or replaces a
/// subtree ([`flags::DOM`]).
pub const DOM_REACH: [&str; 38] = [
    "children",
    "childNodes",
    "firstChild",
    "lastChild",
    "firstElementChild",
    "lastElementChild",
    "nextSibling",
    "previousSibling",
    "nextElementSibling",
    "previousElementSibling",
    "parentElement",
    "parentNode",
    "offsetParent",
    "querySelector",
    "querySelectorAll",
    "getElementById",
    "getElementsByClassName",
    "getElementsByTagName",
    "getElementsByTagNameNS",
    "getElementsByName",
    "closest",
    "elementFromPoint",
    "elementsFromPoint",
    "getRootNode",
    "ownerDocument",
    "shadowRoot",
    "activeElement",
    "document",
    "contentDocument",
    "innerHTML",
    "outerHTML",
    "textContent",
    "innerText",
    "outerText",
    "replaceChildren",
    "replaceWith",
    "insertAdjacentHTML",
    "setHTMLUnsafe",
];

/// The members of `document` that reach no element of the page (or only through a member
/// [`DOM_REACH`] names): `document.title`, `document.addEventListener(…)`,
/// `document.documentElement.classList`, ...
pub const DOCUMENT_ALONE: [&str; 24] = [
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
    "documentElement",
    "body",
    "head",
    "createElement",
    "createElementNS",
    "createTextNode",
    "createDocumentFragment",
    "createComment",
    "fonts",
    "hasFocus",
    "startViewTransition",
    "defaultView",
];

/// The DOM properties that write a mark: `spellcheck` ([`flags::SPELLCHECK`]); `hidden`,
/// `inert`, `ariaHidden` ([`flags::HIDES`]).
pub const MARK_PROPERTIES: [(&str, u8); 4] = [
    ("spellcheck", flags::SPELLCHECK),
    ("hidden", flags::HIDES),
    ("inert", flags::HIDES),
    ("ariaHidden", flags::HIDES),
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

/// `ariaPressed`, `ariaHidden`, ...: an element's reflected ARIA property.
fn aria_property(key: &str) -> bool {
    key.strip_prefix("aria")
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()))
}

/// The members of an element that read or write that element alone (its attributes, its own
/// state): a query's element ([`ModuleWalk::id_query`]) written through one of them reaches
/// no other (review 5 FN1). ARIA's reflected properties (`ariaPressed`, ...) too.
const ELEMENT_LOCAL: [&str; 30] = [
    "setAttribute",
    "removeAttribute",
    "toggleAttribute",
    "setAttributeNS",
    "removeAttributeNS",
    "getAttribute",
    "hasAttribute",
    "title",
    "className",
    "classList",
    "style",
    "dataset",
    "lang",
    "dir",
    "tabIndex",
    "value",
    "checked",
    "disabled",
    "placeholder",
    "src",
    "href",
    "alt",
    "hidden",
    "inert",
    "spellcheck",
    "draggable",
    "translate",
    "contentEditable",
    "autocorrect",
    "autocapitalize",
];

/// The value imports of Solid's `createSignal` and `createOptimistic` (`solid-js`).
fn signal_imports(program: &oxc_ast::ast::Program<'_>) -> Vec<oxc_semantic::SymbolId> {
    use oxc_ast::ast::{ImportDeclarationSpecifier, Statement};
    let mut found = Vec::new();
    for statement in &program.body {
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        if import.import_kind.is_type() || import.source.value.as_str() != Some("solid-js") {
            continue;
        }
        for specifier in import.specifiers.iter().flatten() {
            if let ImportDeclarationSpecifier::ImportSpecifier(named) = specifier
                && !named.import_kind.is_type()
                && matches!(
                    named.imported.name().as_str(),
                    "createSignal" | "createOptimistic"
                )
                && let Some(symbol) = named.local.symbol_id.get()
            {
                found.push(symbol);
            }
        }
    }
    found
}

/// The walk before [`ModuleWalk`]'s: the module's local functions, Solid's signals destructured
/// in a `const`, and its exported bindings ([`Flows`]).
struct Declared<'d, 's> {
    scoping: &'s oxc_semantic::Scoping,
    flows: &'d mut Flows,
    signal_imports: Vec<oxc_semantic::SymbolId>,
}

/// A function's parameters (`None` for a pattern or a rest element) and whether it may return
/// a value.
fn signature(
    params: &oxc_ast::ast::FormalParameters<'_>,
    body: Option<&oxc_ast::ast::FunctionBody<'_>>,
    expression: bool,
) -> (Vec<Option<oxc_semantic::SymbolId>>, bool) {
    struct Returns(bool);
    impl<'a> oxc_ast_visit::Visit<'a> for Returns {
        fn visit_return_statement(&mut self, statement: &oxc_ast::ast::ReturnStatement<'a>) {
            self.0 |= statement.argument.is_some();
        }
        // A nested function's `return` is its own.
        fn visit_function(
            &mut self,
            _: &oxc_ast::ast::Function<'a>,
            _: oxc_syntax::scope::ScopeFlags,
        ) {
        }
        fn visit_arrow_function_expression(
            &mut self,
            _: &oxc_ast::ast::ArrowFunctionExpression<'a>,
        ) {
        }
    }
    let mut parameters: Vec<Option<oxc_semantic::SymbolId>> = params
        .items
        .iter()
        .map(|item| match &item.pattern {
            oxc_ast::ast::BindingPattern::BindingIdentifier(id) if item.initializer.is_none() => {
                id.symbol_id.get()
            }
            _ => None,
        })
        .collect();
    if params.rest.is_some() {
        parameters.push(None);
    }
    let returns = expression
        || body.is_some_and(|body| {
            let mut returns = Returns(false);
            oxc_ast_visit::Visit::visit_function_body(&mut returns, body);
            returns.0
        });
    (parameters, returns)
}

impl<'a> oxc_ast_visit::Visit<'a> for Declared<'_, '_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_function(
        &mut self,
        function: &oxc_ast::ast::Function<'a>,
        flags: oxc_syntax::scope::ScopeFlags,
    ) {
        if function.is_declaration()
            && let Some(symbol) = function.id.as_ref().and_then(|id| id.symbol_id.get())
            && !self.scoping.symbol_is_mutated(symbol)
            && !function.r#async
            && !function.generator
        {
            self.flows.functions.insert(
                symbol,
                signature(&function.params, function.body.as_deref(), false),
            );
        }
        oxc_ast_visit::walk::walk_function(self, function, flags);
    }

    fn visit_variable_declaration(&mut self, declaration: &oxc_ast::ast::VariableDeclaration<'a>) {
        if declaration.kind == oxc_ast::ast::VariableDeclarationKind::Const {
            for declarator in &declaration.declarations {
                self.constant(declarator);
            }
        } else if matches!(
            declaration.kind,
            oxc_ast::ast::VariableDeclarationKind::Let | oxc_ast::ast::VariableDeclarationKind::Var
        ) {
            for declarator in &declaration.declarations {
                if let oxc_ast::ast::BindingPattern::BindingIdentifier(id) = &declarator.id
                    && let Some(symbol) = id.symbol_id.get()
                {
                    let unset = declarator.init.as_ref().is_none_or(|init| {
                        matches!(
                            init.without_parentheses().get_inner_expression(),
                            Expression::NullLiteral(_)
                        ) || matches!(init.without_parentheses().get_inner_expression(),
                        Expression::Identifier(undefined) if undefined.name == "undefined"
                            && undefined.reference_id.get().is_none_or(|reference| {
                                self.scoping.get_reference(reference).symbol_id().is_none()
                            }))
                    });
                    if unset {
                        self.flows.unset.insert(symbol);
                    } else {
                        self.flows.set.insert(symbol);
                    }
                }
            }
        }
        oxc_ast_visit::walk::walk_variable_declaration(self, declaration);
    }

    fn visit_export_declaration(&mut self, export: &oxc_ast::ast::ExportDeclaration<'a>) {
        struct Bound<'b>(&'b mut rustc_hash::FxHashSet<oxc_semantic::SymbolId>);
        impl<'a> oxc_ast_visit::Visit<'a> for Bound<'_> {
            fn visit_binding_identifier(&mut self, id: &oxc_ast::ast::BindingIdentifier<'a>) {
                self.0.extend(id.symbol_id.get());
            }
            // Only the declared names: not a function's parameters or body.
            fn visit_function(
                &mut self,
                function: &oxc_ast::ast::Function<'a>,
                _: oxc_syntax::scope::ScopeFlags,
            ) {
                if let Some(id) = &function.id {
                    self.0.extend(id.symbol_id.get());
                }
            }
            fn visit_class(&mut self, class: &oxc_ast::ast::Class<'a>) {
                if let Some(id) = &class.id {
                    self.0.extend(id.symbol_id.get());
                }
            }
            fn visit_expression(&mut self, _: &Expression<'a>) {}
        }
        oxc_ast_visit::Visit::visit_declaration(
            &mut Bound(&mut self.flows.exported),
            &export.declaration,
        );
        oxc_ast_visit::walk::walk_export_declaration(self, export);
    }

    fn visit_export_specifier(&mut self, specifier: &oxc_ast::ast::ExportSpecifier<'a>) {
        if let oxc_ast::ast::ModuleExportName::IdentifierReference(identifier) = &specifier.local
            && let Some(symbol) = identifier
                .reference_id
                .get()
                .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        {
            self.flows.exported.insert(symbol);
        }
        oxc_ast_visit::walk::walk_export_specifier(self, specifier);
    }
}

impl Declared<'_, '_> {
    /// A `const` declarator: a local function, or a signal of Solid's destructured.
    fn constant(&mut self, declarator: &oxc_ast::ast::VariableDeclarator<'_>) {
        use oxc_ast::ast::{ArrayPatternElement, ArrowFunctionBody, BindingPattern};
        if let Some(init) = &declarator.init {
            match (
                &declarator.id,
                init.without_parentheses().get_inner_expression(),
            ) {
                (
                    BindingPattern::BindingIdentifier(id),
                    Expression::ArrowFunctionExpression(arrow),
                ) if !arrow.r#async => {
                    if let Some(symbol) = id.symbol_id.get() {
                        let signature = match &arrow.body {
                            ArrowFunctionBody::FunctionBody(body) => {
                                signature(&arrow.params, Some(body), false)
                            }
                            _ => signature(&arrow.params, None, true),
                        };
                        self.flows.functions.insert(symbol, signature);
                    }
                }
                (
                    BindingPattern::BindingIdentifier(id),
                    Expression::FunctionExpression(function),
                ) if !function.r#async && !function.generator => {
                    if let Some(symbol) = id.symbol_id.get() {
                        self.flows.functions.insert(
                            symbol,
                            signature(&function.params, function.body.as_deref(), false),
                        );
                    }
                }
                (
                    BindingPattern::BindingIdentifier(id),
                    Expression::ObjectExpression(_) | Expression::ArrayExpression(_),
                ) => {
                    self.flows.containers.extend(id.symbol_id.get());
                }
                (BindingPattern::ArrayPattern(pattern), Expression::CallExpression(call))
                    if pattern.rest.is_none() =>
                {
                    let solid = matches!(call.callee.without_parentheses(),
                        Expression::Identifier(callee) if callee.reference_id.get().and_then(|reference| {
                            self.scoping.get_reference(reference).symbol_id()
                        }).is_some_and(|symbol| self.signal_imports.contains(&symbol)));
                    let binding = |index: usize| match pattern.elements.get(index) {
                        Some(ArrayPatternElement::BindingIdentifier(id)) => id.symbol_id.get(),
                        _ => None,
                    };
                    if solid && let (Some(getter), Some(setter)) = (binding(0), binding(1)) {
                        self.flows.signals.insert(setter, getter);
                        let value = call.arguments.first().is_none_or(|argument| {
                            matches!(
                                argument.as_expression().map(|e| e.without_parentheses()),
                                Some(
                                    Expression::NullLiteral(_)
                                        | Expression::BooleanLiteral(_)
                                        | Expression::NumericLiteral(_)
                                        | Expression::StringLiteral(_)
                                        | Expression::ObjectExpression(_)
                                        | Expression::ArrayExpression(_)
                                )
                            )
                        });
                        if value {
                            self.flows.value_getters.insert(getter);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// [`scan_module`]'s walk of the syntax tree.
struct ModuleWalk<'s> {
    scoping: &'s oxc_semantic::Scoping,
    flags: u8,
    specifiers: Vec<String>,
    /// The module's imports of Solid's `render` and `hydrate` (`@solidjs/web`, `solid-js/web`):
    /// a container queried in place for one is handed to Solid ([`ModuleWalk::mount_container`]).
    mounts: Vec<oxc_semantic::SymbolId>,
    /// [`ModuleScan::ids`].
    ids: Vec<String>,
    /// What the module's code does with each binding, for the `ref`s ([`Flows`]).
    flows: Flows,
    /// The `ref` values the walk met, each to be proven kept among the module's code
    /// ([`ModuleWalk::finish`]).
    roots: Vec<Root>,
}

/// Where a `ref` puts its element (review 5 B1): code the walk reads, whose every use of the
/// element must keep it here ([`Flows::escapes`]).
#[derive(Clone, Copy, Debug)]
enum Root {
    /// A binding that holds the element: a `let`/`var` the `ref` assigns, a function's first
    /// parameter the `ref` calls it with.
    Holder(oxc_semantic::SymbolId),
    /// A proven signal's setter the `ref` calls: the getter holds the element, and the setter
    /// is only ever called with a value (an updater function would receive the element).
    Setter {
        setter: oxc_semantic::SymbolId,
        getter: oxc_semantic::SymbolId,
    },
    /// Nothing holds it: a function with no parameter.
    Nothing,
    /// Code the walk does not read may receive it.
    Escapes,
}

/// What the module's code does with its bindings, read in one walk ([`ModuleWalk`]): the read
/// references in a place that keeps a value here (a test, `!`, `typeof`, a comparison, the
/// left of `&&`, a discarded value; [`Flows::kept`]) or that reads a member of it
/// ([`Flows::member_kept`]), the bindings a value flows to (`x = el`, `const x = el`, a local
/// function's parameter, a key of a local object `holder.el = el`: [`Flows::edges`]), and the
/// module's local functions (`function f`, `const f = (…) => …`, never reassigned).
#[derive(Default)]
struct Flows {
    /// Also a member read of a container (`holder.el`) in such a place, and a member write.
    kept: rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>,
    /// The object of a member read (`el.focus()`, `el.style`): an element's member reaches
    /// no other element (but [`DOM_REACH`]'s, flagged where read); a container's yields
    /// what it holds, so it keeps a container only where [`Flows::kept`] says so.
    member_kept: rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>,
    /// The module's `const` bindings of an object or array literal: a key may hold a value.
    containers: rustc_hash::FxHashSet<oxc_semantic::SymbolId>,
    /// The references of a function called with a first argument that is not a function.
    plain_calls: rustc_hash::FxHashSet<oxc_syntax::reference::ReferenceId>,
    /// Each binding's targets, with whether the target is a [`Flows::containers`] one.
    edges: rustc_hash::FxHashMap<oxc_semantic::SymbolId, Vec<(oxc_semantic::SymbolId, bool)>>,
    /// Each local function's parameters (`None` for a pattern or a rest element), and whether
    /// it may return a value (an expression body, a `return` with an argument).
    functions:
        rustc_hash::FxHashMap<oxc_semantic::SymbolId, (Vec<Option<oxc_semantic::SymbolId>>, bool)>,
    /// The `[getter, setter]` of each `createSignal`/`createOptimistic` call of Solid's,
    /// destructured in a `const`, by setter.
    signals: rustc_hash::FxHashMap<oxc_semantic::SymbolId, oxc_semantic::SymbolId>,
    /// The getters of those whose first argument is a value the module spells (no function):
    /// called as a `ref`, one reads the signal and ignores the element.
    value_getters: rustc_hash::FxHashSet<oxc_semantic::SymbolId>,
    /// The first parameters of the `ref` functions the walk met: each holds an element, never
    /// a function (a setter called with one is called with a value).
    element_parameters: rustc_hash::FxHashSet<oxc_semantic::SymbolId>,
    /// The bindings a module-level `export` declares.
    exported: rustc_hash::FxHashSet<oxc_semantic::SymbolId>,
    /// The `let`/`var` bindings a declarator declares with no value (or `undefined`, `null`),
    /// and those one declares with another (`var x; var x = f;`): one only [`Flows::unset`]
    /// and never written holds only what a `ref` assigns it, never a function it would call.
    unset: rustc_hash::FxHashSet<oxc_semantic::SymbolId>,
    set: rustc_hash::FxHashSet<oxc_semantic::SymbolId>,
}

impl Flows {
    /// Whether the value one of `starts` holds may reach code the walk does not read: a
    /// binding it is in is exported, or a read reference of it is not [`Flows::kept`] (nor,
    /// where the binding holds it itself, [`Flows::member_kept`]), or a binding it flows to
    /// escapes. The second of a pair: the value is held under a key of the binding
    /// (`holder.el = el`). One worklist over every start (each binding read once, whatever
    /// the number of `ref`s that reach it), no recursion.
    fn escapes(
        &self,
        scoping: &oxc_semantic::Scoping,
        starts: Vec<(oxc_semantic::SymbolId, bool)>,
    ) -> bool {
        let mut visited = rustc_hash::FxHashSet::default();
        let mut work = starts;
        while let Some((symbol, container)) = work.pop() {
            if !visited.insert((symbol, container)) {
                continue;
            }
            if self.exported.contains(&symbol)
                || scoping
                    .get_resolved_reference_ids(symbol)
                    .iter()
                    .any(|reference| {
                        solid_kernel::work::tick();
                        scoping.get_reference(*reference).is_read()
                            && !self.kept.contains(reference)
                            && (container || !self.member_kept.contains(reference))
                    })
            {
                return true;
            }
            if let Some(targets) = self.edges.get(&symbol) {
                work.extend(targets.iter().copied());
            }
        }
        false
    }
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
/// object (`props.children`, `local["children"]`): its object, for a read Solid only inserts
/// ([`flags::DOM`]'s inert `children`).
fn children_read<'e, 'a>(expression: &'e Expression<'a>) -> Option<&'e Expression<'a>> {
    match expression.without_parentheses().get_inner_expression() {
        Expression::StaticMemberExpression(member) if member.property.name == "children" => {
            Some(&member.object)
        }
        Expression::ComputedMemberExpression(member) if matches!(&member.expression, Expression::StringLiteral(key) if key.value == "children") => {
            Some(&member.object)
        }
        _ => None,
    }
}

impl<'s> ModuleWalk<'s> {
    fn new(scoping: &'s oxc_semantic::Scoping, program: &oxc_ast::ast::Program<'_>) -> Self {
        let mut flows = Flows::default();
        // What only a `ref` asks: a module whose text names none has no root to trace.
        if program.source_text.contains("ref") {
            let mut declared = Declared {
                scoping,
                flows: &mut flows,
                signal_imports: signal_imports(program),
            };
            oxc_ast_visit::Visit::visit_program(&mut declared, program);
        }
        ModuleWalk {
            scoping,
            flags: 0,
            specifiers: Vec::new(),
            mounts: mount_imports(program),
            ids: Vec::new(),
            flows,
            roots: Vec::new(),
        }
    }

    /// After the walk: [`flags::DOM`] where a `ref`'s element may reach code the walk does not
    /// read ([`Root`]).
    fn finish(&mut self) {
        let mut starts = Vec::new();
        let mut setters = rustc_hash::FxHashSet::default();
        let mut escapes = false;
        for root in &self.roots {
            solid_kernel::work::tick();
            match *root {
                Root::Nothing => {}
                Root::Escapes => escapes = true,
                Root::Holder(symbol) => starts.push((symbol, false)),
                Root::Setter { setter, getter } => {
                    starts.push((getter, false));
                    setters.insert(setter);
                }
            }
        }
        // A setter only ever called with a value (each read once, many `ref={setEl}` alike).
        escapes = escapes
            || setters.into_iter().any(|setter| {
                self.flows.exported.contains(&setter)
                    || self
                        .scoping
                        .get_resolved_reference_ids(setter)
                        .iter()
                        .any(|reference| {
                            solid_kernel::work::tick();
                            !self.flows.plain_calls.contains(reference)
                                && !self.flows.kept.contains(reference)
                        })
            })
            || self.flows.escapes(self.scoping, starts);
        if escapes {
            self.flags |= flags::DOM;
        }
    }

    /// The local binding `expression` (under parentheses and TypeScript wrappers) reads, or
    /// the getter it calls with no argument (`el()`), by reference: `None` for an import or a
    /// global.
    fn read_of(&self, expression: &Expression<'_>) -> Option<oxc_syntax::reference::ReferenceId> {
        let identifier = match expression.without_parentheses().get_inner_expression() {
            Expression::Identifier(identifier) => identifier,
            Expression::CallExpression(call) if call.arguments.is_empty() => {
                match call.callee.without_parentheses().get_inner_expression() {
                    Expression::Identifier(identifier) => identifier,
                    _ => return None,
                }
            }
            _ => return None,
        };
        let reference = identifier.reference_id.get()?;
        self.scoping.get_reference(reference).symbol_id()?;
        Some(reference)
    }

    fn symbol_of(
        &self,
        reference: oxc_syntax::reference::ReferenceId,
    ) -> Option<oxc_semantic::SymbolId> {
        self.scoping.get_reference(reference).symbol_id()
    }

    /// The container `expression` reads a member of (`holder.el`, `holder["el"]`), by
    /// reference ([`Flows::containers`]).
    fn container_read(
        &self,
        expression: &Expression<'_>,
    ) -> Option<oxc_syntax::reference::ReferenceId> {
        let object = match expression.without_parentheses().get_inner_expression() {
            Expression::StaticMemberExpression(member) => &member.object,
            Expression::ComputedMemberExpression(member) => &member.object,
            _ => return None,
        };
        let Expression::Identifier(identifier) =
            object.without_parentheses().get_inner_expression()
        else {
            return None;
        };
        let reference = identifier.reference_id.get()?;
        self.flows
            .containers
            .contains(&self.symbol_of(reference)?)
            .then_some(reference)
    }

    /// The bare binding an object `expression` names (`el` of `el.focus()`), by reference.
    fn bare(&self, expression: &Expression<'_>) -> Option<oxc_syntax::reference::ReferenceId> {
        match expression.without_parentheses().get_inner_expression() {
            Expression::Identifier(identifier) => identifier.reference_id.get(),
            _ => None,
        }
    }

    /// `expression` keeps any value it reads here ([`Flows::kept`]).
    fn keep(&mut self, expression: &Expression<'_>) {
        if let Some(reference) = self.read_of(expression) {
            self.flows.kept.insert(reference);
        }
        if let Some(reference) = self.container_read(expression) {
            self.flows.kept.insert(reference);
        }
    }

    /// The object of a member: a bare binding read for a member ([`Flows::member_kept`]),
    /// else kept as any value read there (`holder.el.focus()`, `el().focus()`).
    fn member_object(&mut self, object: &Expression<'_>) {
        match self.bare(object) {
            Some(reference) => {
                self.flows.member_kept.insert(reference);
            }
            None => self.keep(object),
        }
    }

    /// `expression`'s value flows to the binding `target` ([`Flows::edges`]); `container`:
    /// under a key of it.
    fn flow_into(
        &mut self,
        expression: &Expression<'_>,
        target: Option<oxc_semantic::SymbolId>,
        container: bool,
    ) {
        let Some(target) = target else {
            return;
        };
        for reference in [self.read_of(expression), self.container_read(expression)]
            .into_iter()
            .flatten()
        {
            if let Some(source) = self.symbol_of(reference) {
                self.flows.kept.insert(reference);
                self.flows
                    .edges
                    .entry(source)
                    .or_default()
                    .push((target, container));
            }
        }
    }

    fn flow(&mut self, expression: &Expression<'_>, target: Option<oxc_semantic::SymbolId>) {
        self.flow_into(expression, target, false);
    }

    /// Where a `ref` value puts its element ([`Root`]).
    fn ref_roots(&mut self, value: &Expression<'_>) {
        let first = |params: &oxc_ast::ast::FormalParameters<'_>| match params.items.first() {
            None if params.rest.is_none() => Root::Nothing,
            Some(item) => match &item.pattern {
                oxc_ast::ast::BindingPattern::BindingIdentifier(id) => {
                    id.symbol_id.get().map_or(Root::Escapes, Root::Holder)
                }
                _ => Root::Escapes,
            },
            None => Root::Escapes,
        };
        let root = match value.without_parentheses().get_inner_expression() {
            Expression::ArrayExpression(array) => {
                for element in &array.elements {
                    match element.as_expression() {
                        Some(element) => self.ref_roots(element),
                        None => self.roots.push(Root::Escapes),
                    }
                }
                return;
            }
            Expression::ArrowFunctionExpression(arrow) => first(&arrow.params),
            Expression::FunctionExpression(function) => first(&function.params),
            Expression::Identifier(identifier) => {
                let reference = identifier.reference_id.get();
                match reference.and_then(|reference| self.symbol_of(reference)) {
                    _ if self.foreign(identifier) => Root::Escapes,
                    None => Root::Escapes,
                    Some(symbol) => {
                        // The `ref` reads it to hand it the element: that read keeps it.
                        if let Some(reference) = reference {
                            self.flows.kept.insert(reference);
                        }
                        if let Some((params, _)) = self.flows.functions.get(&symbol) {
                            match params.first() {
                                None => Root::Nothing,
                                Some(Some(parameter)) => Root::Holder(*parameter),
                                Some(None) => Root::Escapes,
                            }
                        } else if self.flows.value_getters.contains(&symbol)
                            && !self.scoping.symbol_is_mutated(symbol)
                        {
                            Root::Nothing
                        } else if let Some(getter) = self.flows.signals.get(&symbol) {
                            Root::Setter {
                                setter: symbol,
                                getter: *getter,
                            }
                        } else if self.flows.unset.contains(&symbol)
                            && !self.flows.set.contains(&symbol)
                            && !self.scoping.symbol_is_mutated(symbol)
                        {
                            Root::Holder(symbol)
                        } else {
                            Root::Escapes
                        }
                    }
                }
            }
            _ => Root::Escapes,
        };
        if let Root::Holder(parameter) = root
            && !self.scoping.symbol_is_mutated(parameter)
        {
            self.flows.element_parameters.insert(parameter);
        }
        self.roots.push(root);
    }

    /// A query that reaches one element by an id the module spells and hands it on to no
    /// code (`document.getElementById("banner")` as the object of [`ELEMENT_LOCAL`] member):
    /// its id ([`ModuleScan::ids`], review 5 FN1).
    fn id_query(&self, object: &Expression<'_>) -> Option<String> {
        let Expression::CallExpression(query) = object.without_parentheses() else {
            return None;
        };
        let Expression::StaticMemberExpression(method) = query.callee.without_parentheses() else {
            return None;
        };
        if method.property.name != "getElementById" || query.arguments.len() != 1 {
            return None;
        }
        let Expression::Identifier(document) = method.object.without_parentheses() else {
            return None;
        };
        if document.name != "document" || !self.unbound(document) {
            return None;
        }
        match query.arguments[0].as_expression()? {
            Expression::StringLiteral(id) => id.value.as_str().map(str::to_owned),
            _ => None,
        }
    }

    /// The container argument of a call of Solid's `render` or `hydrate` queried in place
    /// (`document.getElementById("root")`, `document.querySelector("#app")!`,
    /// `document.body`): the element handed to Solid, which inserts the tree into it and
    /// reaches no other element (review 4 B1: not [`flags::DOM`]). Its own arguments are still
    /// read.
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
        let document = |object: &Expression<'_>| {
            matches!(object.without_parentheses(), Expression::Identifier(document)
                if document.name == "document" && self.unbound(document))
        };
        match container.without_parentheses().get_inner_expression() {
            Expression::StaticMemberExpression(member)
                if member.property.name == "body" && document(&member.object) =>
            {
                Some(container)
            }
            // `hydrate(() => <App />, document)`: the whole document is Solid's.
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

    /// Whether `identifier` names an import or a global: code the scan does not read here.
    fn foreign(&self, identifier: &oxc_ast::ast::IdentifierReference<'_>) -> bool {
        match identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        {
            Some(symbol) => self
                .scoping
                .symbol_flags(symbol)
                .contains(oxc_syntax::symbol::SymbolFlags::Import),
            None => true,
        }
    }

    /// A specifier the module loads: a string it spells, or (anything else) unknown.
    fn load(&mut self, source: &Expression<'_>) {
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
                    None => self.flags |= flags::BUILD,
                }
            }
            _ => self.flags |= flags::BUILD,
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

    fn visit_simple_assignment_target(
        &mut self,
        target: &oxc_ast::ast::SimpleAssignmentTarget<'a>,
    ) {
        // A member written (`holder.el = …`, `el.title = …`): nothing read leaves.
        if let Some(member) = target.as_member_expression()
            && let Some(reference) = self.bare(member.object())
        {
            self.flows.kept.insert(reference);
        }
        // `el.spellcheck = false`, `el.hidden = true`, `el["inert"] = true`, in any form (`=`,
        // `||=`, a destructuring target).
        if let Some(name) = target
            .as_member_expression()
            .and_then(|member| member.static_property_name())
            && let Some((_, mark)) = MARK_PROPERTIES
                .iter()
                .find(|(property, _)| *property == name.as_str().unwrap_or(""))
        {
            self.flags |= mark;
        }
        // `document.title = …`: a write of `document` itself, as its read (review 4 B1: a
        // member [`DOCUMENT_ALONE`] names reaches no element; the 2026-12-10 scoreboard's
        // `reactivity` valid #125).
        if let oxc_ast::ast::SimpleAssignmentTarget::StaticMemberExpression(member) = target
            && let Expression::Identifier(object) = member.object.without_parentheses()
            && object.name == "document"
            && self.unbound(object)
        {
            self.flags |= flags::GLOBAL;
            if !DOCUMENT_ALONE.contains(&member.property.name.as_str()) {
                self.flags |= flags::DOM;
            }
            return;
        }
        oxc_ast_visit::walk::walk_simple_assignment_target(self, target);
    }

    fn visit_call_expression(&mut self, call: &oxc_ast::ast::CallExpression<'a>) {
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
                None => self.flags |= flags::BUILD,
            }
        }
        // `el.setAttribute("aria-hidden", "true")`, `el.toggleAttribute("inert")`: the name
        // it writes, or any where the module does not spell it.
        if let Some(method) = call
            .callee
            .as_member_expression()
            .and_then(|member| member.static_property_name())
            && matches!(
                method.as_str(),
                Some("setAttribute" | "toggleAttribute" | "setAttributeNS")
            )
        {
            let name = call
                .arguments
                .get(usize::from(method.as_str() == Some("setAttributeNS")))
                .and_then(|argument| argument.as_expression())
                .map(|argument| argument.without_parentheses().get_inner_expression());
            self.flags |= match name {
                Some(Expression::StringLiteral(literal)) => {
                    attribute_mark(&literal.value.display().to_string())
                }
                _ => flags::SPELLCHECK | flags::HIDES,
            };
        }
        oxc_ast_visit::walk::walk_call_expression(self, call);
    }

    fn visit_expression(&mut self, expression: &Expression<'a>) {
        // The places that keep a value they read here ([`Flows::kept`]; the object of a member
        // is kept where the member is walked).
        match expression {
            Expression::UnaryExpression(unary)
                if matches!(
                    unary.operator,
                    oxc_syntax::operator::UnaryOperator::LogicalNot
                        | oxc_syntax::operator::UnaryOperator::Typeof
                        | oxc_syntax::operator::UnaryOperator::Void
                ) =>
            {
                self.keep(&unary.argument);
            }
            Expression::BinaryExpression(binary) => {
                use oxc_syntax::operator::BinaryOperator;
                if binary.operator.is_equality() {
                    self.keep(&binary.left);
                    self.keep(&binary.right);
                } else if binary.operator == BinaryOperator::Instanceof {
                    self.keep(&binary.left);
                }
            }
            Expression::LogicalExpression(logical)
                if logical.operator == oxc_syntax::operator::LogicalOperator::And =>
            {
                // `el && …` yields `el` only where it is falsy: no element.
                self.keep(&logical.left);
            }
            Expression::ConditionalExpression(conditional) => self.keep(&conditional.test),
            Expression::SequenceExpression(sequence) => {
                for discarded in sequence.expressions.iter().rev().skip(1) {
                    self.keep(discarded);
                }
            }
            Expression::AssignmentExpression(assignment)
                if assignment.operator == oxc_syntax::operator::AssignmentOperator::Assign =>
            {
                match &assignment.left {
                    oxc_ast::ast::AssignmentTarget::AssignmentTargetIdentifier(target) => {
                        let target = target
                            .reference_id
                            .get()
                            .and_then(|reference| self.symbol_of(reference));
                        self.flow(&assignment.right, target);
                    }
                    // `holder.el = el`: a key of a local object literal's `const`.
                    oxc_ast::ast::AssignmentTarget::StaticMemberExpression(member) => {
                        let target = self
                            .bare(&member.object)
                            .and_then(|reference| self.symbol_of(reference))
                            .filter(|symbol| self.flows.containers.contains(symbol));
                        self.flow_into(&assignment.right, target, true);
                    }
                    _ => {}
                }
            }
            Expression::CallExpression(call) => {
                if let Expression::Identifier(callee) = call.callee.without_parentheses()
                    && let Some(reference) = callee.reference_id.get()
                {
                    // Called with a value, not a function (a setter's updater would receive
                    // what it holds).
                    let plain = call.arguments.first().is_none_or(|argument| {
                        match argument.as_expression().map(|e| e.without_parentheses()) {
                            Some(
                                Expression::NullLiteral(_)
                                | Expression::BooleanLiteral(_)
                                | Expression::NumericLiteral(_)
                                | Expression::StringLiteral(_),
                            ) => true,
                            // A `ref`'s element (`(x) => setEl(x)`).
                            Some(Expression::Identifier(identifier)) => identifier
                                .reference_id
                                .get()
                                .and_then(|reference| self.symbol_of(reference))
                                .is_some_and(|symbol| {
                                    self.flows.element_parameters.contains(&symbol)
                                }),
                            _ => false,
                        }
                    });
                    if plain {
                        self.flows.plain_calls.insert(reference);
                    }
                    // A proven signal's setter: its argument flows to the getter (an updater
                    // function, which would receive the value held, is no binding read).
                    if let Some(getter) = self
                        .symbol_of(reference)
                        .and_then(|symbol| self.flows.signals.get(&symbol).copied())
                        && let Some(argument) = call
                            .arguments
                            .first()
                            .and_then(|argument| argument.as_expression())
                    {
                        self.flow(argument, Some(getter));
                    }
                    // A local function returning nothing: each argument flows to its parameter.
                    if let Some(symbol) = self.symbol_of(reference)
                        && let Some((parameters, returns)) =
                            self.flows.functions.get(&symbol).cloned()
                        && !returns
                    {
                        for (index, argument) in call.arguments.iter().enumerate() {
                            if let (Some(argument), Some(Some(parameter))) =
                                (argument.as_expression(), parameters.get(index))
                            {
                                self.flow(argument, Some(*parameter));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        // A member that reaches another element (`el.parentElement`, `x.querySelector(…)`),
        // and `document` read for one (review 4 B1).
        if let Expression::StaticMemberExpression(member) = expression {
            let key = member.property.name.as_str();
            if DOM_REACH.contains(&key) {
                self.flags |= flags::DOM;
            }
            if let Expression::Identifier(object) = member.object.without_parentheses()
                && object.name == "document"
                && self.unbound(object)
            {
                self.flags |= flags::GLOBAL;
                if !DOCUMENT_ALONE.contains(&key) {
                    self.flags |= flags::DOM;
                }
                return;
            }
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
        if self.unbound(identifier) && !SHARED_GLOBALS.contains(&identifier.name.as_str()) {
            self.flags |= flags::GLOBAL;
            // `document` handed on whole: anything may be reached through it.
            if identifier.name == "document" {
                self.flags |= flags::DOM;
            }
            // The global object read as a value: what it holds differs by build.
            if matches!(identifier.name.as_str(), "globalThis" | "global") {
                self.flags |= flags::BUILD;
            }
        }
    }

    /// `{props.children}` as a JSX child: Solid inserts it (a component receives it as its
    /// own `children`, read in its module), writing none of its attributes (review 4 B1: not
    /// [`flags::DOM`]; a read that resolves or keeps the nodes is). Not in another attribute,
    /// whose receiver reads it under another name (review 5 B2: `target={props.children}`).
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

    /// `const { children } = props`, `const { parentElement } = el`: the nodes kept, as a
    /// `children` read that is not handed on in place, or a member that reaches another
    /// element read by destructuring (review 4 B1, review 5 B1). A computed key may be any.
    fn visit_binding_property(&mut self, property: &oxc_ast::ast::BindingProperty<'a>) {
        if property
            .key
            .static_name()
            .is_none_or(|name| DOM_REACH.iter().any(|reach| name == *reach))
        {
            self.flags |= flags::DOM;
        }
        oxc_ast_visit::walk::walk_binding_property(self, property);
    }

    fn visit_jsx_attribute(&mut self, attribute: &oxc_ast::ast::JSXAttribute<'a>) {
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
        // A `ref` whose element may reach code the scan does not read (an import's function,
        // a prop's, a binding that hands it on) may reach any element from it (review 4 B1,
        // review 5 B1): read after the walk ([`ModuleWalk::finish`]).
        if name == Some("ref") {
            match value {
                Some(value) => self.ref_roots(value),
                None => self.roots.push(Root::Escapes),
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

    fn visit_expression_statement(&mut self, statement: &oxc_ast::ast::ExpressionStatement<'a>) {
        self.keep(&statement.expression);
        oxc_ast_visit::walk::walk_expression_statement(self, statement);
    }

    fn visit_if_statement(&mut self, statement: &oxc_ast::ast::IfStatement<'a>) {
        self.keep(&statement.test);
        oxc_ast_visit::walk::walk_if_statement(self, statement);
    }

    fn visit_while_statement(&mut self, statement: &oxc_ast::ast::WhileStatement<'a>) {
        self.keep(&statement.test);
        oxc_ast_visit::walk::walk_while_statement(self, statement);
    }

    fn visit_do_while_statement(&mut self, statement: &oxc_ast::ast::DoWhileStatement<'a>) {
        self.keep(&statement.test);
        oxc_ast_visit::walk::walk_do_while_statement(self, statement);
    }

    fn visit_variable_declarator(&mut self, declarator: &oxc_ast::ast::VariableDeclarator<'a>) {
        if let (oxc_ast::ast::BindingPattern::BindingIdentifier(id), Some(init)) =
            (&declarator.id, &declarator.init)
        {
            self.flow(init, id.symbol_id.get());
        }
        oxc_ast_visit::walk::walk_variable_declarator(self, declarator);
    }

    /// `el.title`, `el.focus()`: the object is kept; `document.getElementById("x").title = …`
    /// reaches the element of that id alone ([`ModuleWalk::id_query`]).
    fn visit_static_member_expression(
        &mut self,
        member: &oxc_ast::ast::StaticMemberExpression<'a>,
    ) {
        self.member_object(&member.object);
        let key = member.property.name.as_str();
        if (ELEMENT_LOCAL.contains(&key) || aria_property(key))
            && let Some(id) = self.id_query(&member.object)
        {
            self.ids.push(id);
            self.flags |= flags::GLOBAL;
            return;
        }
        oxc_ast_visit::walk::walk_static_member_expression(self, member);
    }

    fn visit_computed_member_expression(
        &mut self,
        member: &oxc_ast::ast::ComputedMemberExpression<'a>,
    ) {
        self.member_object(&member.object);
        // `el["parentElement"]`: a key the module spells.
        if let Some(key) = member.static_property_name()
            && key.as_str().is_some_and(|key| DOM_REACH.contains(&key))
        {
            self.flags |= flags::DOM;
        }
        oxc_ast_visit::walk::walk_computed_member_expression(self, member);
    }

    fn visit_private_field_expression(
        &mut self,
        member: &oxc_ast::ast::PrivateFieldExpression<'a>,
    ) {
        self.member_object(&member.object);
        oxc_ast_visit::walk::walk_private_field_expression(self, member);
    }

    /// `({ parentNode } = el)`: a member read by destructuring (review 5 B1).
    fn visit_assignment_target_property_identifier(
        &mut self,
        property: &oxc_ast::ast::AssignmentTargetPropertyIdentifier<'a>,
    ) {
        if DOM_REACH.contains(&property.binding.name.as_str()) {
            self.flags |= flags::DOM;
        }
        oxc_ast_visit::walk::walk_assignment_target_property_identifier(self, property);
    }

    fn visit_assignment_target_property_property(
        &mut self,
        property: &oxc_ast::ast::AssignmentTargetPropertyProperty<'a>,
    ) {
        if property
            .name
            .static_name()
            .is_none_or(|name| DOM_REACH.iter().any(|reach| name == *reach))
        {
            self.flags |= flags::DOM;
        }
        oxc_ast_visit::walk::walk_assignment_target_property_property(self, property);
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

/// [`walk_flags`] and the ids the module reaches an element by ([`ModuleScan::ids`]), sorted.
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
    walk.finish();
    let mut ids: Vec<Box<str>> = walk.ids.into_iter().map(Into::into).collect();
    ids.sort_unstable();
    ids.dedup();
    (walk.flags, ids)
}

/// What a page writes around a mount point ([`flags::SPELLCHECK`], [`flags::HIDES`]): an
/// element's `spellcheck`, `aria-hidden`, `hidden` or `inert` attribute (any value: a static
/// one never changes), an inline script whose [`scan_module`] flags one, a script it loads
/// that the scan does not read (`script` answers for a local `src`: a module the host scans,
/// whose flags count there); and the ids its elements carry. Tags and attributes are read as
/// HTML's tokenizer does ([`tags`]). Third, the ids its inline scripts reach an element by
/// ([`ModuleScan::ids`]).
pub fn page_marks(text: &str, script: &dyn Fn(&str) -> bool) -> (u8, Vec<Box<str>>, Vec<Box<str>>) {
    let mut marks = 0;
    let mut ids = Vec::new();
    let mut reached = Vec::new();
    for tag in tags(text) {
        for (attribute, _) in &tag.attributes {
            marks |= attribute_mark(attribute);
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
                    marks |= flags::SPELLCHECK | flags::HIDES | flags::DOM;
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
                marks |= scanned.flags & (flags::SPELLCHECK | flags::HIDES | flags::DOM);
                reached.extend(scanned.ids.into_iter().map(Into::into));
            }
        }
    }
    (marks, ids, reached)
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
        assert_eq!(scan_source("import x from 'kobalte';"), flags::BUILD);
        assert_eq!(scan_source("const m = await import(name);"), flags::BUILD);
        assert_eq!(scan_source("import './app.css';"), 0);
        // The style picture left this scan (owner, 2026-12-10): a style is no flag.
        assert_eq!(scan_source("<div style={{ color: 'red' }} />"), 0);
        assert_eq!(scan_source("<img draggable={false} />"), 0);
        assert_eq!(
            scan_source("if (isServer) {}"),
            flags::BUILD | flags::GLOBAL
        );
        assert_eq!(scan_source("const imported = 1; const fromage = 2;"), 0);
    }

    /// Review 4 B1: code that may reach an element it was not handed. The parent's 2026-12-10
    /// scoreboard: an app's mount line and a layout's `{props.children}` reach none (Solid
    /// inserts into the container, and inserts the children), so they leave the program's
    /// writer proofs standing; a `children` read that keeps the nodes, a query anywhere else,
    /// and a `render` that is not Solid's do not.
    #[test]
    fn dom_reach_from_the_tree() {
        let dom = |source: &str| scan_any(source).flags & flags::DOM != 0;
        for (source, expected) in [
            (
                "import { render } from \"@solidjs/web\";\nrender(() => <App />, document.getElementById(\"root\")!);",
                false,
            ),
            (
                "import { render as mount } from \"@solidjs/web\";\nmount(() => <App />, document.querySelector(\"#app\") as HTMLElement);",
                false,
            ),
            (
                "import { hydrate } from \"@solidjs/web\";\nhydrate(() => <App />, document.body);",
                false,
            ),
            (
                "export const Layout = (props) => <main><nav />{props.children}</main>;",
                false,
            ),
            (
                "export const Layout = (props) => <Show when={props.on}>{props[\"children\"]}</Show>;",
                false,
            ),
            // The container queried with a computed selector, or another member read off it.
            (
                "import { render } from \"@solidjs/web\";\nrender(() => <App />, document.getElementById(id));",
                true,
            ),
            (
                "import { render } from \"@solidjs/web\";\nrender(() => <App />, document.getElementById(\"root\").firstElementChild);",
                true,
            ),
            // Not Solid's `render`.
            (
                "import { render } from \"./mine\";\nrender(() => <App />, document.getElementById(\"root\"));",
                true,
            ),
            (
                "const root = document.getElementById(\"root\");\nexport { root };",
                true,
            ),
            // The nodes kept: resolved, destructured, read elsewhere.
            (
                "import { children } from \"solid-js\";\nexport const T = (props) => { const c = children(() => props.children); return <>{c()}</>; };",
                true,
            ),
            (
                "export const T = ({ children }) => <div>{children}</div>;",
                true,
            ),
            (
                "export const T = (props) => { const kids = props.children; return <div>{kids}</div>; };",
                true,
            ),
            (
                "export const T = (props) => <div>{props.children.title}</div>;",
                true,
            ),
            // `document` written for itself, or for an element.
            (
                "export const f = (n) => { document.title = String(n); };",
                false,
            ),
            // The page's own `body`: no element Solid renders (they are below the container).
            (
                "export const f = (n) => { document.body.title = String(n); };",
                false,
            ),
            (
                "export const f = (n) => { document.body.firstElementChild.title = String(n); };",
                true,
            ),
            (
                "export const f = (n) => { document.activeElement = n; };",
                true,
            ),
        ] {
            assert_eq!(dom(source), expected, "{source}");
        }
    }

    /// Review 5 B1: a member that reaches another element read by destructuring or a spelled
    /// computed key; a `ref` whose element may reach code the scan does not read (a prop's
    /// function, an import's, a binding that hands it on), traced through the module's own
    /// bindings, local functions, signals and `const` object keys.
    #[test]
    fn dom_reach_through_refs() {
        let dom = |source: &str| scan_any(source).flags & flags::DOM != 0;
        let walk = "import { walk } from \"./walk.js\";\n";
        for (source, expected) in [
            ("export const f = (el) => { const { nextElementSibling } = el; return nextElementSibling; };".to_owned(), true),
            ("export const f = (el) => { let p; ({ parentNode: p } = el); return p; };".to_owned(), true),
            ("export const f = (el) => el[\"parentElement\"];".to_owned(), true),
            ("export const f = (el) => { const { style } = el; return style; };".to_owned(), false),
            // Review 5 B1's probe: a local name for a `ref` that calls a prop's function.
            ("export const D = (props) => { const forward = (el) => props.elementRef(el); return <span ref={forward} />; };".to_owned(), true),
            (format!("{walk}export const D = () => {{ const forward = (el) => queueMicrotask(() => walk(el)); return <span ref={{forward}} />; }};"), true),
            (format!("{walk}function forward(el) {{ walk(el); }}\nexport const D = () => <span ref={{forward}} />;"), true),
            (format!("{walk}export const D = () => <span ref={{(el) => walk(el)}} />;"), true),
            // Kept: assigned to a module binding read only for members or tests.
            ("let input;\nconst focus = () => input.focus();\nexport const D = () => <input ref={(el) => (input = el)} onClick={focus} />;".to_owned(), false),
            ("let input;\nsetTimeout(() => input && input.focus());\nexport const D = () => <input ref={input} />;".to_owned(), false),
            ("let input;\nsetTimeout(() => { if (input) input.title = \"a\"; });\nexport const D = () => <input ref={input} />;".to_owned(), false),
            ("function keep(el) { el.focus(); }\nexport const D = () => <input ref={keep} />;".to_owned(), false),
            ("function setup(node) { node.classList.add(\"x\"); }\nexport const D = () => <input ref={(el) => setup(el)} />;".to_owned(), false),
            ("export const D = () => <input ref={() => console.count()} />;".to_owned(), false),
            // Handed on: returned through a helper, exported, stored in an import's object or
            // an array, passed to a component, written to a `let` that is.
            (format!("{walk}const id = (n) => n;\nexport const D = () => <input ref={{(el) => walk(id(el))}} />;"), true),
            ("export let input;\nexport const D = () => <input ref={(el) => (input = el)} />;".to_owned(), true),
            ("import { store } from \"./store.js\";\nexport const D = () => <input ref={(el) => (store.el = el)} />;".to_owned(), true),
            ("const list = [];\nexport const D = () => <input ref={(el) => list.push(el)} />;".to_owned(), true),
            ("import { Foo } from \"./foo.jsx\";\nlet input;\nexport const D = () => <><input ref={(el) => (input = el)} /><Foo target={input} /></>;".to_owned(), true),
            (format!("{walk}let input;\nexport const D = () => <input ref={{(el) => {{ input = el; walk([input]); }}}} />;"), true),
            ("let input = (el) => el;\nexport const D = () => <input ref={input} />;".to_owned(), true),
            ("export const D = (props) => <input ref={props.r} />;".to_owned(), true),
            ("export const D = (r) => <input ref={r} />;".to_owned(), true),
            ("export function D(r) { return <input ref={r} />; }".to_owned(), true),
            ("export const D = () => <input ref={({ parentNode }) => parentNode} />;".to_owned(), true),
            // A `const` object's key: read for members, or handed on.
            ("const r = { current: null };\nsetTimeout(() => r.current.focus());\nexport const D = () => <input ref={(el) => (r.current = el)} />;".to_owned(), false),
            (format!("{walk}const r = {{ current: null }};\nsetTimeout(() => walk(r.current));\nexport const D = () => <input ref={{(el) => (r.current = el)}} />;"), true),
            (format!("{walk}const r = {{ current: null }};\nsetTimeout(() => {{ const {{ current }} = r; walk(current); }});\nexport const D = () => <input ref={{(el) => (r.current = el)}} />;"), true),
            // A signal of Solid's: the getter read for members or tests, the setter called
            // with a value; an updater receives the element; the getter handed on.
            ("import { createSignal } from \"solid-js\";\nexport function D() { const [el, setEl] = createSignal(); setTimeout(() => el()?.focus()); return <input ref={setEl} />; }".to_owned(), false),
            ("import { createSignal } from \"solid-js\";\nexport function D() { const [el, setEl] = createSignal(); setTimeout(() => setEl(null)); return <input ref={setEl} onClick={() => el() && el().blur()} />; }".to_owned(), false),
            ("import { createSignal } from \"solid-js\";\nexport function D() { const [el, setEl] = createSignal(); return <input ref={(e) => setEl(e)} />; }".to_owned(), false),
            (format!("{walk}import {{ createSignal }} from \"solid-js\";\nexport function D() {{ const [el, setEl] = createSignal(); walk(el); return <input ref={{setEl}} />; }}"), true),
            (format!("{walk}import {{ createSignal }} from \"solid-js\";\nexport function D() {{ const [el, setEl] = createSignal(); setTimeout(() => setEl((prev) => (walk(prev), prev))); return <input ref={{setEl}} />; }}"), true),
            (format!("{walk}import {{ createSignal }} from \"solid-js\";\nexport function D() {{ const [el, setEl] = createSignal(); setTimeout(() => walk(el())); return <input ref={{setEl}} />; }}"), true),
            // Not Solid's signal: the setter is any function.
            ("import { createSignal } from \"./mine\";\nexport function D() { const [el, setEl] = createSignal(); return <input ref={setEl} />; }".to_owned(), true),
        ] {
            assert_eq!(dom(&source), expected, "{source}");
        }
    }

    /// Review 5 B2: `{props.children}` is inserted where it stands only as a JSX child (or a
    /// component's own `children`); another attribute hands the nodes to code that reads them
    /// under another name.
    #[test]
    fn children_only_in_place() {
        let dom = |source: &str| scan_any(source).flags & flags::DOM != 0;
        for (source, expected) in [
            (
                "export const L = (props) => <Labeler target={props.children} />;",
                true,
            ),
            (
                "export const L = (props) => <div title={props.children} />;",
                true,
            ),
            (
                "export const L = (props) => <Labeler children={props.children} />;",
                false,
            ),
            (
                "export const L = (props) => <Card>{props.children}</Card>;",
                false,
            ),
        ] {
            assert_eq!(dom(source), expected, "{source}");
        }
    }

    /// Review 5 FN1: `document.getElementById("x")` written through a member that reaches no
    /// other element reaches the element of that id alone; any other use of the query reaches
    /// anything.
    #[test]
    fn ids_a_module_reaches() {
        for (source, dom, ids) in [
            (
                "document.getElementById(\"banner\").title = \"Status\";",
                false,
                &["banner"][..],
            ),
            (
                "document.getElementById(\"banner\").setAttribute(\"title\", \"x\");",
                false,
                &["banner"],
            ),
            (
                "document.getElementById(\"banner\")?.removeAttribute(\"title\");",
                false,
                &["banner"],
            ),
            (
                "document.getElementById(\"banner\").ariaPressed = \"true\";",
                false,
                &["banner"],
            ),
            (
                "document.getElementById(\"banner\").nextElementSibling.title = \"x\";",
                true,
                &[],
            ),
            (
                "document.getElementById(\"banner\").innerHTML = \"x\";",
                true,
                &[],
            ),
            (
                "document.getElementById(\"banner\").closest(\"main\").title = \"x\";",
                true,
                &[],
            ),
            (
                "document.getElementById(\"banner\").form.title = \"x\";",
                true,
                &[],
            ),
            (
                "const b = document.getElementById(\"banner\");\nb.title = \"x\";",
                true,
                &[],
            ),
            ("document.getElementById(name).title = \"x\";", true, &[]),
            (
                "document.querySelector(\"#banner\").title = \"x\";",
                true,
                &[],
            ),
        ] {
            let scanned = scan_any(source);
            assert_eq!(scanned.flags & flags::DOM != 0, dom, "{source}");
            assert_eq!(scanned.ids, ids, "{source}");
        }
        // The marks such a write may leave are still the module's.
        let scanned =
            scan_any("document.getElementById(\"root\").setAttribute(\"aria-hidden\", \"true\");");
        assert_eq!(scanned.flags & flags::HIDES, flags::HIDES);
        let (_, _, reached) = page_marks(
            "<div id=\"root\"></div><script>document.getElementById(\"banner\").title = \"x\";</script>",
            &|_| true,
        );
        assert_eq!(reached, vec![Box::<str>::from("banner")]);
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
        scan.module_ids = vec![("/r/b.jsx".into(), vec!["banner".into()])];
        assert!(scan.reaches_id(Some("/r/a.jsx"), &[], "banner"));
        assert!(!scan.reaches_id(Some("/r/b.jsx"), &[], "banner"));
        assert!(!scan.reaches_id(Some("/r/a.jsx"), &[], "label"));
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
            flags::SPELLCHECK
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

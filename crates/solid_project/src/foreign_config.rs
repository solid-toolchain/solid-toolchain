//! What a build tool's configuration may do to the closed world of [`crate::foreign_props`]
//! (PR2 X1): add an import the module graph never sees (an auto-import plugin, a Babel plugin,
//! an `inject` option), or resolve a specifier by a pattern the project's resolver does not
//! read (a `RegExp` alias, Jest's `moduleNameMapper`). Either way an importer of the component
//! may be invisible, so the world is open whatever the module.
//!
//! Read in full, each config refuses the world unless every one of these holds (default-deny,
//! review 3; read by value, review 4):
//!
//! - it mentions no Babel (case aside: a name, `babel-loader`, `babel-jest`, `@babel/*`, a
//!   comment): Babel is detected, never modelled (owner ruling, 2026-12-10);
//! - nothing in it brings data from outside its text: every call resolves through its binding
//!   (a local `function solid()` is no plugin) to a function the config declares, a modelled
//!   plugin, a file's export (read as a config in turn), `path`'s and `url`'s functions, a
//!   bundler's `defineConfig`/`mergeConfig`/`createServer`/`build`/`preview`, or a global's
//!   member that reads nothing (`JSON.stringify`, `Object.keys`, `Math.*`; never
//!   `JSON.parse` in any form, `Object.assign`, `Object.fromEntries`, `Reflect`, `globalThis`,
//!   `loadEnv`, a method of a value); no value of a Node built-in but `path`, `url` and
//!   `process` (`fs` reads files) is named; `process.env` and `import.meta.env` are read only
//!   where a boolean comes of them (a test, `!`, a comparison); no compound assignment, no
//!   tagged template;
//! - every string it builds (a `+`, a template with parts, a call of `path`'s or `url`'s
//!   functions, `new URL(…)`) is evaluated, from literals, `__dirname`, `import.meta.url` and
//!   `const`s of such values, and its value (decoded: `fileURLToPath` decodes `%52`, a literal
//!   its escapes) is read beside the text for the module's name ([`ConfigRead::strings`]); one
//!   that cannot be evaluated opens the world;
//! - every `plugins` array (at any depth) holds only calls of a plugin modelled as adding no
//!   import of a project module ([`MODELLED_PLUGINS`]), imported by name from its package and
//!   given plain data only (no `projects`, `root`, `configFile`: the files they name are not
//!   read);
//! - no `presets` array holds anything, and no key is `babel`, `inject` or `moduleNameMapper`;
//! - every `alias` (and webpack's `fallback`), written as a key or assigned
//!   (`config.resolve.alias = …`), maps static keys (or `find` strings) to paths the config
//!   evaluates;
//! - no key names a config the walk does not read: `projects` and `workspace` but arrays of
//!   inline projects, `extends` but `true`, `root`, `configFile` but `false`, `viteFinal`,
//!   `webpackFinal`; no object spreads what is not an object literal (or a bundler's or
//!   Playwright's data);
//! - every import is placed: a file (read as a config in turn), a Node built-in, a bundler, a
//!   modelled plugin, Playwright's or Vitest's package; no `import()` or `require` of no
//!   literal, no `createRequire`.
//!
//! The environment is a premise: what a variable holds is not the repository's, and a config
//! may read it only as a boolean.
//!
//! Configs of tools whose `plugins` cannot touch a module's imports (linters, formatters, CSS
//! tools: [`INERT_PREFIXES`]) are not read: their text is watched as any config's. A config a
//! `package.json` script hands a tool explicitly (`vite --config release.config.mjs`) is read in
//! full whatever its name.

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    ArrayExpressionElement, BindingPattern, Expression, IdentifierReference,
    ImportDeclarationSpecifier, ObjectExpression, ObjectPropertyKind, Program, Statement,
};
use oxc_ast_visit::Visit;
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_syntax::symbol::SymbolId;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::builds::{key_name, plain_data};

/// The plugins modelled as adding no import of a project module, whatever plain data they are
/// given: Solid's own (they compile JSX: the imports they add are Solid's runtime's; a Babel
/// plugin their `babel` option names is a `plugins` array of strings, refused), the tsconfig
/// `paths` resolver (the project's resolver reads `paths`), Tailwind's (styles), React's
/// (React's runtime and refresh), the basic SSL certificate, Cloudflare's (runs the Worker) and
/// the PWA plugin (its virtual modules export its own functions).
const MODELLED_PLUGINS: [&str; 11] = [
    "@solidjs/vite-plugin",
    "vite-plugin-solid",
    "@yumemi-thomas/solid-toolchain-vite-plugin",
    "vite-tsconfig-paths",
    "@tailwindcss/vite",
    "@vitejs/plugin-react",
    "@vitejs/plugin-react-swc",
    "@vitejs/plugin-basic-ssl",
    "@cloudflare/vite-plugin",
    "@cloudflare/vitest-plugin",
    "vite-plugin-pwa",
];

/// The tools (a config's name before `.config.`) whose `plugins`, `presets` and options never
/// add an import to a module the app or its tests load: linters, formatters, CSS and asset
/// tools. Their configs are not read here.
const INERT_PREFIXES: [&str; 19] = [
    "eslint",
    "prettier",
    "tailwind",
    "postcss",
    "stylelint",
    "commitlint",
    "oxlint",
    "oxfmt",
    "biome",
    "lint-staged",
    "cspell",
    "typedoc",
    "knip",
    "svgo",
    "release",
    "uno",
    "unocss",
    "panda",
    "drizzle",
];

/// The programs a command may hand a config of their own that moves no JavaScript module
/// ([`command_targets`]): app shells (Tauri's, Capacitor's: their files are inert by name too),
/// deploy hosts, and the system, Rust, container, version-control, archive and signing tools a
/// CI job runs (`cargo -p`, `tar -c`, `security find-certificate -c`). Not a shell: `bash -c
/// '…'` runs a command, read as one; a container's command is read too ([`CONTAINERS`]).
const OTHER_PROGRAMS: [&str; 39] = [
    "tauri",
    "@tauri-apps/cli",
    "cap",
    "capacitor",
    "@capacitor/cli",
    "vercel",
    "netlify",
    "cargo",
    "rustup",
    "rustc",
    "docker",
    "podman",
    "git",
    "gh",
    "python",
    "python3",
    "pip",
    "tar",
    "gzip",
    "zip",
    "unzip",
    "ditto",
    "curl",
    "wget",
    "ssh",
    "rsync",
    "make",
    "cmake",
    "go",
    "security",
    "codesign",
    "xcrun",
    "shasum",
    "sha256sum",
    "dpkg",
    "apt-get",
    "brew",
    "psql",
    "kubectl",
];

/// The packages whose import makes a code file a bundler's driver: its `plugins`, aliases and
/// options are read as a config's.
const BUNDLERS: &[&str] = &[
    "vite",
    "vitest/config",
    "vitest/node",
    "@solidjs/start/config",
    "@tanstack/solid-start/config",
    "vinxi",
    "astro/config",
    "webpack",
    "@rspack/core",
    "@rsbuild/core",
    "rollup",
    "rolldown",
    "esbuild",
    "tsup",
    "tsdown",
    "@farmfe/core",
    "electron-vite",
    "@playwright/experimental-ct-solid",
    "@storybook/builder-vite",
    "webpack-dev-server",
    "@rspack/cli",
    "@rspack/dev-server",
    "esbuild-wasm",
    "parcel",
    "@parcel/core",
    "@web/dev-server",
];

/// Whether the config file named `name` (code named `*.config.*`) is a tool's whose config is
/// never read ([`INERT_PREFIXES`]).
pub(crate) fn inert(name: &str) -> bool {
    let prefix = name.split(".config.").next().unwrap_or(name);
    let prefix = prefix.strip_prefix('.').unwrap_or(prefix);
    INERT_PREFIXES.contains(&prefix)
}

/// What a config read in full gives the walk ([`config_read`]).
#[derive(Default)]
pub(crate) struct ConfigRead {
    /// The alias keys it declares ([`alias_keys`]).
    pub(crate) keys: Vec<String>,
    /// Every string it builds, evaluated (a concatenation, a template with parts, a call of
    /// `path`'s or `url`'s functions, `new URL(…)`), and every literal written with an escape,
    /// as the bundler sees them: the walk's index reads them beside the text, so a path the
    /// config never spells whole (`'R' + 'ow.jsx'`, `'Row'`) still names the module
    /// (review 4).
    pub(crate) strings: Vec<String>,
    /// The Jest presets it names by a package's name (`preset: "team-jest"`): one the
    /// repository holds (a workspace package) is read nowhere, so the walk opens the world on it
    /// ([`crate::foreign_props`]); an installed package's is out of the premise.
    pub(crate) presets: Vec<String>,
    /// The TypeScript configs it hands a runner by path (Playwright's `tsconfig: './x.json'`),
    /// as written (from the config's directory): each is read as a TypeScript config.
    pub(crate) tsconfigs: Vec<String>,
}

/// The code config at `path` (`text`) read: `None` when it opens the world (it does not
/// parse, or it does what the module documentation lists), else what it declares and builds
/// ([`ConfigRead`]). A config of an inert tool's name ([`inert`]) is not read, unless a
/// script names it explicitly (`selected`: `vite --config release.config.mjs`).
pub(crate) fn config_read(path: &str, text: &str, selected: bool) -> Option<ConfigRead> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if mentions_babel(text) {
        return None;
    }
    if inert(name) && !selected {
        return Some(ConfigRead::default());
    }
    let allocator = Allocator::default();
    let module =
        solid_syntax::parse_source(&allocator, text, solid_syntax::lenient_source_type(path))
            .ok()?;
    if !solid_semantic::depth::within(&module.program, solid_check::depth::MAX_PLANNED_DEPTH) {
        return None;
    }
    let semantic = SemanticBuilder::new()
        .with_build_nodes(false)
        .build(&module.program)
        .semantic;
    let read = read_program(&module.program, semantic.scoping(), path)?;
    Some(ConfigRead {
        keys: alias_keys(&module.program),
        ..read
    })
}

/// The keys of every `alias` a config declares (an object's static keys, an array's `find`
/// strings): a specifier one covers ([`alias_covers`]) reaches a file by the rest of its path,
/// which names it.
fn alias_keys(program: &Program<'_>) -> Vec<String> {
    struct Aliases(Vec<String>);
    impl<'a> Visit<'a> for Aliases {
        fn visit_object_property(&mut self, it: &oxc_ast::ast::ObjectProperty<'a>) {
            solid_kernel::work::tick();
            if matches!(key_name(&it.key), Ok(Some("alias"))) {
                match it.value.without_parentheses() {
                    Expression::ObjectExpression(aliases) => {
                        for alias in &aliases.properties {
                            if let ObjectPropertyKind::ObjectProperty(alias) = alias
                                && let Ok(Some(key)) = key_name(&alias.key)
                            {
                                self.0.push(key.to_owned());
                            }
                        }
                    }
                    Expression::ArrayExpression(aliases) => {
                        for alias in &aliases.elements {
                            if let ArrayExpressionElement::ObjectExpression(alias) = alias {
                                for item in &alias.properties {
                                    if let ObjectPropertyKind::ObjectProperty(item) = item
                                        && matches!(key_name(&item.key), Ok(Some("find")))
                                        && let Expression::StringLiteral(find) =
                                            item.value.without_parentheses()
                                        && let Some(find) = find.value.as_str()
                                    {
                                        self.0.push(find.to_owned());
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            oxc_ast_visit::walk::walk_object_property(self, it);
        }
    }
    let mut aliases = Aliases(Vec::new());
    aliases.visit_program(program);
    aliases.0
}

/// Whether the alias key or path pattern `key` (`@`, `~/`, `@/*`, `#lib/*`) covers
/// `specifier`: Vite's and webpack's prefix match (the whole specifier, or the key and a `/`),
/// or TypeScript's and Node's pattern (one `*`).
pub(crate) fn alias_covers(key: &str, specifier: &str) -> bool {
    if key.is_empty() {
        return false;
    }
    match key.split_once('*') {
        Some((prefix, suffix)) => {
            specifier.len() >= prefix.len() + suffix.len()
                && specifier.starts_with(prefix)
                && specifier.ends_with(suffix)
        }
        None => {
            specifier == key
                || specifier
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.starts_with('/') || key.ends_with('/'))
        }
    }
}

/// Whether `program` imports a bundler ([`BUNDLERS`]) as a value: a driver read as a config.
pub(crate) fn drives_bundler(program: &Program<'_>) -> bool {
    program.body.iter().any(|statement| {
        matches!(statement, Statement::ImportDeclaration(import)
        if !import.import_kind.is_type()
            && import.source.value.as_str().is_some_and(|source| BUNDLERS.contains(&source))
            && import.specifiers.as_ref().is_none_or(|specifiers| {
                specifiers.is_empty()
                    || specifiers.iter().any(|specifier| match specifier {
                        ImportDeclarationSpecifier::ImportSpecifier(named) => {
                            !named.import_kind.is_type()
                        }
                        _ => true,
                    })
            }))
    })
}

/// Whether a Jest `preset` names a file (`./test/preset.json`, `/abs/preset.js`,
/// `<rootDir>/preset.json`: Jest reads one starting with `.` or absolute as a path) rather than
/// a package's name.
pub(crate) fn preset_is_path(preset: &str) -> bool {
    preset.starts_with('.')
        || preset.starts_with('/')
        || preset.starts_with('\\')
        || preset.contains("<rootDir>")
        || preset.as_bytes().get(1) == Some(&b':')
}

/// Whether `text` mentions Babel anywhere (case aside): a name, a `babel-loader`, `babel-jest`,
/// `@babel/*` or `@rollup/plugin-babel` string, a comment. Babel is detected, never modelled
/// (owner ruling, 2026-12-10): a config, a manifest or a script that names it opens the world.
pub(crate) fn mentions_babel(text: &str) -> bool {
    text.as_bytes()
        .windows(5)
        .any(|window| window.eq_ignore_ascii_case(b"babel"))
}

/// Node's built-in modules a config may import (`node:` prefixed or not): what they give is
/// read by the checks below (a path, a string), never a module the app loads.
const BUILTINS: [&str; 24] = [
    "path",
    "path/posix",
    "url",
    "fs",
    "fs/promises",
    "os",
    "process",
    "child_process",
    "module",
    "util",
    "crypto",
    "assert",
    "events",
    "stream",
    "zlib",
    "http",
    "https",
    "net",
    "readline",
    "worker_threads",
    "perf_hooks",
    "buffer",
    "timers",
    "tty",
];

/// The packages a config may import besides [`BUNDLERS`] and [`MODELLED_PLUGINS`]: what they
/// give never enters a module's resolution (Playwright's `defineConfig` and `devices` are
/// plain data for its own runner).
const CONFIG_PACKAGES: [&str; 3] = ["@playwright/test", "playwright", "vitest"];

/// Whether a config may import `specifier`: a relative or absolute file (read as a config in
/// turn, `foreign_props::config_import`), a Node built-in, a bundler, a modelled plugin, or
/// one of [`CONFIG_PACKAGES`]. Any other package may hand the config an alias or a plugin the
/// walk never reads.
fn config_may_import(specifier: &str) -> bool {
    specifier.starts_with('.')
        || specifier.starts_with('/')
        || specifier.starts_with("node:")
        || BUILTINS.contains(&specifier)
        || BUNDLERS.contains(&specifier)
        || MODELLED_PLUGINS.contains(&specifier)
        || CONFIG_PACKAGES.contains(&specifier)
}

/// [`config_read`]'s checks of a parsed program (`scoping` its semantic's): whether it opens
/// the world. A driver the graph holds is checked here (its strings are read by the walk,
/// which reads it as a config: `foreign_props`).
pub(crate) fn program_opens(program: &Program<'_>, scoping: &Scoping) -> bool {
    read_program(program, scoping, "/config.mjs").is_none()
}

/// The functions of `path` and `url` a config may call: each evaluated ([`Keys::eval`]).
const PATH_FUNCTIONS: [&str; 7] = [
    "resolve",
    "join",
    "dirname",
    "basename",
    "normalize",
    "fileURLToPath",
    "pathToFileURL",
];

/// The functions of a bundler's or a runner's package a config (or a driver) may call: they
/// hand back the data they are given (merged), or run the bundler on it, reading no file but
/// the configs the walk reads (`configFile` is read as a key: `UNREAD_KEYS`). `loadEnv` reads
/// `.env` files: not one.
const BUNDLER_FUNCTIONS: [&str; 8] = [
    "defineConfig",
    "defineProject",
    "defineWorkspace",
    "mergeConfig",
    "createServer",
    "build",
    "preview",
    "createBuilder",
];

/// The globals a config may name as values: none reads data from outside the config's text.
/// `process`, `JSON`, `Object`, `module` and `exports` only through [`GLOBAL_MEMBERS`].
const GLOBALS: [&str; 26] = [
    "undefined",
    "NaN",
    "Infinity",
    "__dirname",
    "__filename",
    "String",
    "Number",
    "Boolean",
    "Symbol",
    "URL",
    "Set",
    "Map",
    "WeakMap",
    "WeakSet",
    "RegExp",
    "Error",
    "TypeError",
    "RangeError",
    "Date",
    "Math",
    "console",
    "Array",
    "parseInt",
    "parseFloat",
    "isNaN",
    "isFinite",
];

/// The globals a config may call: their results are its own data, converted.
const CALLABLE_GLOBALS: [&str; 7] = [
    "String",
    "Number",
    "Boolean",
    "Symbol",
    "parseInt",
    "parseFloat",
    "isNaN",
];

/// The globals a config may construct.
const NEW_GLOBALS: [&str; 10] = [
    "URL",
    "Set",
    "Map",
    "WeakMap",
    "WeakSet",
    "RegExp",
    "Error",
    "TypeError",
    "RangeError",
    "Date",
];

/// The members of a global a config may read (`*`: any), and call when a function. A
/// global's other members (`JSON.parse`, `Object.assign`, `Object.fromEntries`,
/// `process.getBuiltinModule`) bring data from outside the text or build an object whose keys
/// the walk cannot read. `process.env` only where its value is a boolean's ([`Keys::test`]).
const GLOBAL_MEMBERS: [(&str, &str); 19] = [
    ("Math", "*"),
    ("console", "*"),
    ("Number", "*"),
    ("Symbol", "*"),
    ("JSON", "stringify"),
    ("Object", "keys"),
    ("Object", "values"),
    ("Object", "entries"),
    ("Object", "freeze"),
    ("Array", "isArray"),
    ("Array", "from"),
    ("Array", "of"),
    ("Date", "now"),
    ("Promise", "resolve"),
    ("Promise", "all"),
    ("process", "cwd"),
    ("process", "platform"),
    ("module", "exports"),
    ("exports", "*"),
];

/// Whether `source` is Node's `process` module (its default or namespace is the global).
fn process_module(source: &str) -> bool {
    matches!(source.strip_prefix("node:").unwrap_or(source), "process")
}

/// A reference's binding, as the config's checks read it.
#[derive(Clone, Copy)]
enum Bound<'p> {
    /// An import's local binding: the source and the name imported (`default`, `*`).
    Import(&'p str, &'p str),
    /// A binding declared in the config.
    Local(SymbolId),
    /// No binding: a global.
    Global,
}

/// A value the config's text builds ([`Keys::eval`]).
#[derive(Clone)]
enum Value {
    Text(String),
    Number(f64),
    Boolean(bool),
}

impl Value {
    fn text(self) -> String {
        match self {
            Value::Text(text) => text,
            Value::Number(number) => number.to_string(),
            Value::Boolean(boolean) => boolean.to_string(),
        }
    }
}

/// `path` with its `.` and `..` segments worked out (POSIX: a leading `/` kept).
fn normalize(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            part => parts.push(part),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else if joined.is_empty() {
        ".".to_owned()
    } else {
        joined
    }
}

/// `text` with its `%XX` escapes decoded (as `fileURLToPath` decodes a URL's path).
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%'
            && let Some(hex) = text.get(at + 1..at + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            at += 3;
            continue;
        }
        out.push(bytes[at]);
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `reference` resolved against the URL `base`, as `new URL(reference, base)` does for the
/// paths a config writes; `None` when the base has no scheme.
fn url_join(reference: &str, base: &str) -> Option<String> {
    if let Some((scheme, _)) = reference.split_once(':')
        && !scheme.is_empty()
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return Some(reference.to_owned());
    }
    let (scheme, rest) = base.split_once("://")?;
    let (host, path) = match rest.find('/') {
        Some(slash) => (&rest[..slash], &rest[slash..]),
        None => (rest, "/"),
    };
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let joined = if reference.starts_with('/') {
        reference.to_owned()
    } else {
        let directory = &path[..=path.rfind('/').unwrap_or(0)];
        format!("{directory}{reference}")
    };
    let trailing = joined.ends_with('/') || joined.ends_with("/.") || joined.ends_with("/..");
    let mut normalized = normalize(&joined);
    if trailing && !normalized.ends_with('/') {
        normalized.push('/');
    }
    Some(format!("{scheme}://{host}{normalized}"))
}

/// The config's checks: `None` when it opens the world, else the strings it builds
/// ([`ConfigRead::strings`]), the presets and the TypeScript configs it names (its alias keys
/// left empty). `path` is the config's (`__dirname`, `import.meta.url`).
fn read_program(program: &Program<'_>, scoping: &Scoping, path: &str) -> Option<ConfigRead> {
    // Each value import's local binding: its source and the name imported.
    let mut imports: FxHashMap<SymbolId, (&str, &str)> = FxHashMap::default();
    for statement in &program.body {
        let Statement::ImportDeclaration(import) = statement else {
            continue;
        };
        if import.import_kind.is_type() {
            continue;
        }
        let source = import.source.value.as_str()?;
        if !config_may_import(source) {
            return None;
        }
        for specifier in import.specifiers.iter().flatten() {
            let (local, name) = match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(named) => {
                    if named.import_kind.is_type() {
                        continue;
                    }
                    (&named.local, named.imported.name().as_str())
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(default) => {
                    (&default.local, "default")
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(namespace) => {
                    (&namespace.local, "*")
                }
            };
            imports.insert(local.symbol_id.get()?, (source, name));
        }
    }
    let mut declared = Declared::default();
    declared.visit_program(program);
    // `const { createServer } = require('vite')`, `const path = require('node:path')`: bound as
    // an import's (the `require` itself is read as an import is: `Keys::visit_call_expression`).
    for (symbol, source, name) in &declared.required {
        imports.insert(*symbol, (source.as_str(), name.as_str()));
    }
    let directory = path
        .rsplit_once('/')
        .map_or("/", |(directory, _)| directory);
    let mut keys = Keys {
        scoping,
        imports: &imports,
        consts: FxHashMap::default(),
        functions: &declared.functions,
        file: path,
        directory: if directory.is_empty() { "/" } else { directory },
        open: false,
        strings: Vec::new(),
        presets: Vec::new(),
        tsconfigs: Vec::new(),
        building: 0,
    };
    keys.visit_program(program);
    (!keys.open).then_some(ConfigRead {
        keys: Vec::new(),
        strings: keys.strings,
        presets: keys.presets,
        tsconfigs: keys.tsconfigs,
    })
}

/// The functions and classes a config declares (a `function`, a `class`, a `const` holding a
/// function or an arrow): what a call may name (hoisted: collected before the walk).
#[derive(Default)]
struct Declared {
    functions: FxHashSet<SymbolId>,
    /// The bindings a `const` declares from a `require` of a literal: each one's source and the
    /// name it reads (`default` for the whole module).
    required: Vec<(SymbolId, String, String)>,
}

impl<'a> Visit<'a> for Declared {
    fn visit_variable_declaration(&mut self, it: &oxc_ast::ast::VariableDeclaration<'a>) {
        if it.kind == oxc_ast::ast::VariableDeclarationKind::Const {
            for declarator in &it.declarations {
                if let Some(Expression::CallExpression(call)) = declarator
                    .init
                    .as_ref()
                    .map(Expression::get_inner_expression)
                    && matches!(call.callee.get_inner_expression(),
                        Expression::Identifier(callee) if callee.name == "require")
                    && let [argument] = call.arguments.as_slice()
                    && let Some(Expression::StringLiteral(source)) = argument.as_expression()
                    && let Some(source) = source.value.as_str()
                {
                    match &declarator.id {
                        BindingPattern::BindingIdentifier(id) => {
                            self.required.extend(
                                id.symbol_id.get().map(|symbol| {
                                    (symbol, source.to_owned(), "default".to_owned())
                                }),
                            );
                        }
                        BindingPattern::ObjectPattern(pattern) => {
                            for property in &pattern.properties {
                                if let Ok(Some(name)) = key_name(&property.key)
                                    && let BindingPattern::BindingIdentifier(id) = &property.value
                                    && let Some(symbol) = id.symbol_id.get()
                                {
                                    self.required.push((
                                        symbol,
                                        source.to_owned(),
                                        name.to_owned(),
                                    ));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            for declarator in &it.declarations {
                if let BindingPattern::BindingIdentifier(id) = &declarator.id
                    && let Some(init) = &declarator.init
                    && let Some(symbol) = id.symbol_id.get()
                    && matches!(
                        init.get_inner_expression(),
                        Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                    )
                {
                    self.functions.insert(symbol);
                }
            }
        }
        oxc_ast_visit::walk::walk_variable_declaration(self, it);
    }

    fn visit_function(
        &mut self,
        it: &oxc_ast::ast::Function<'a>,
        flags: oxc_syntax::scope::ScopeFlags,
    ) {
        if it.is_declaration()
            && let Some(id) = &it.id
            && let Some(symbol) = id.symbol_id.get()
        {
            self.functions.insert(symbol);
        }
        oxc_ast_visit::walk::walk_function(self, it, flags);
    }

    fn visit_class(&mut self, it: &oxc_ast::ast::Class<'a>) {
        if let Some(id) = &it.id
            && let Some(symbol) = id.symbol_id.get()
        {
            self.functions.insert(symbol);
        }
        oxc_ast_visit::walk::walk_class(self, it);
    }
}

/// What the walk knows of a `const` binding, from its initialiser (read where declared: a use
/// before is in its temporal dead zone).
#[derive(Clone, Default)]
struct Const {
    /// Its value, where the config's text builds it ([`Keys::eval`]).
    value: Option<Value>,
    /// An object literal, or data a bundler's or a runner's package exports
    /// ([`Keys::literal_object`]): a spread of it hands the config only keys the walk reads.
    object: bool,
}

struct Keys<'p> {
    scoping: &'p Scoping,
    imports: &'p FxHashMap<SymbolId, (&'p str, &'p str)>,
    consts: FxHashMap<SymbolId, Const>,
    functions: &'p FxHashSet<SymbolId>,
    /// The config's path, and its directory.
    file: &'p str,
    directory: &'p str,
    open: bool,
    strings: Vec<String>,
    /// [`ConfigRead::presets`], [`ConfigRead::tsconfigs`].
    presets: Vec<String>,
    tsconfigs: Vec<String>,
    /// Inside a string being built (evaluated whole where it starts).
    building: u32,
}

/// The keys whose value names another config or project a tool reads (a `root` a resolver
/// plugin or a runner reads its configs under, Babel's or a loader's `configFile`) or edits the
/// bundler's config in code (Storybook's `viteFinal`, `webpackFinal`): what they name is not
/// read, so the world is open. Vitest's and Playwright's `projects` (and `workspace`) are read
/// when inline ([`inline_projects`]).
const UNREAD_KEYS: [&str; 4] = ["root", "configFile", "viteFinal", "webpackFinal"];

/// Whether a `projects` or `workspace` value is read in full: an array of object literals (each
/// an inline project, its keys read as the config's own). A string names a config or a glob of
/// them the walk does not place.
fn inline_projects(value: &Expression<'_>) -> bool {
    matches!(value.without_parentheses(), Expression::ArrayExpression(projects)
    if projects.elements.iter().all(|project| {
        matches!(project, ArrayExpressionElement::ObjectExpression(_))
    }))
}

/// Whether an `extends` value is read in full: `true` (an inline project's: the config it sits
/// in) or absent. A string names a config the walk does not place.
fn extends_read(value: &Expression<'_>) -> bool {
    matches!(value.without_parentheses(), Expression::BooleanLiteral(_))
}

/// The keys whose value maps a specifier to a file (Vite's, webpack's and esbuild's `alias`,
/// webpack's `fallback`): each value must be a literal path ([`Keys::literal_path`]).
const ALIAS_KEYS: [&str; 2] = ["alias", "fallback"];

/// Whether `source` is Node's `path` or `url` module (a path built from literals by them is
/// one).
fn path_module(source: &str) -> bool {
    matches!(
        source.strip_prefix("node:").unwrap_or(source),
        "path" | "path/posix" | "url"
    )
}

impl Keys<'_> {
    /// `identifier`'s binding.
    fn bound(&self, identifier: &IdentifierReference<'_>) -> Bound<'_> {
        match identifier
            .reference_id
            .get()
            .and_then(|reference| self.scoping.get_reference(reference).symbol_id())
        {
            Some(symbol) => match self.imports.get(&symbol) {
                Some(&(source, name)) => Bound::Import(source, name),
                None => Bound::Local(symbol),
            },
            None => Bound::Global,
        }
    }

    /// The global `identifier` names (`process` imported from `node:process`, `URL` from
    /// `node:url` too), if any.
    fn global<'i>(&self, identifier: &'i IdentifierReference<'_>) -> Option<&'i str> {
        match self.bound(identifier) {
            Bound::Global => Some(identifier.name.as_str()),
            Bound::Import(source, "default" | "*") if process_module(source) => Some("process"),
            Bound::Import(source, "URL")
                if matches!(source.strip_prefix("node:").unwrap_or(source), "url") =>
            {
                Some("URL")
            }
            _ => None,
        }
    }

    /// The function of `path` or `url` `callee` names (`resolve`, `path.resolve`,
    /// `path.posix.join`, `posix.join`), resolved through its binding; `process.cwd` too.
    fn path_function<'e>(&self, callee: &'e Expression<'_>) -> Option<&'e str> {
        match callee.get_inner_expression() {
            Expression::Identifier(identifier) => match self.bound(identifier) {
                Bound::Import(source, name)
                    if path_module(source) && PATH_FUNCTIONS.contains(&name) =>
                {
                    PATH_FUNCTIONS.iter().find(|known| **known == name).copied()
                }
                _ => None,
            },
            Expression::StaticMemberExpression(member) => {
                let method = member.property.name.as_str();
                let mut object = member.object.get_inner_expression();
                let mut posix = false;
                if let Expression::StaticMemberExpression(inner) = object
                    && inner.property.name == "posix"
                {
                    object = inner.object.get_inner_expression();
                    posix = true;
                }
                let Expression::Identifier(object) = object else {
                    return None;
                };
                if !posix && self.global(object) == Some("process") {
                    return (method == "cwd").then_some("cwd");
                }
                match self.bound(object) {
                    Bound::Import(source, name)
                        if path_module(source)
                            && (matches!(name, "default" | "*") || (name == "posix" && !posix))
                            && PATH_FUNCTIONS.contains(&method) =>
                    {
                        Some(method)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Whether a call of `callee` reads nothing from outside the config's text: a function the
    /// config declares, a modelled plugin, a file's export (read as a config in turn),
    /// `path`'s and `url`'s functions, a bundler's [`BUNDLER_FUNCTIONS`], a global's member
    /// in [`GLOBAL_MEMBERS`], or a [`CALLABLE_GLOBALS`] one, each resolved through its binding
    /// (a local `function solid()` is no plugin, review 4). Any other call (a method of a
    /// value, `fs`, `JSON.parse` aliased or applied) may bring in anything.
    fn callable(&self, callee: &Expression<'_>) -> bool {
        if self.path_function(callee).is_some() {
            return true;
        }
        let importable = |source: &str, name: &str| {
            MODELLED_PLUGINS.contains(&source)
                || source.starts_with('.')
                || source.starts_with('/')
                || ((BUNDLERS.contains(&source) || CONFIG_PACKAGES.contains(&source))
                    && BUNDLER_FUNCTIONS.contains(&name))
        };
        match callee.get_inner_expression() {
            Expression::Identifier(identifier) => match self.bound(identifier) {
                Bound::Import(source, name) => importable(source, name),
                Bound::Local(symbol) => self.functions.contains(&symbol),
                Bound::Global => CALLABLE_GLOBALS.contains(&identifier.name.as_str()),
            },
            Expression::StaticMemberExpression(member) => {
                let Expression::Identifier(object) = member.object.get_inner_expression() else {
                    return false;
                };
                let method = member.property.name.as_str();
                if let Some(global) = self.global(object) {
                    return global_member(global, method);
                }
                match self.bound(object) {
                    Bound::Import(source, "default" | "*") => importable(source, method),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Whether `expression` reads the environment (`process.env`, `import.meta.env`, or a
    /// member of one): a string from outside the config's text.
    fn environment(&self, expression: &Expression<'_>) -> bool {
        let expression = expression.get_inner_expression();
        let object = match expression {
            Expression::StaticMemberExpression(member) if member.property.name == "env" => {
                return match member.object.get_inner_expression() {
                    Expression::Identifier(object) => self.global(object) == Some("process"),
                    Expression::ImportMeta(_) => true,
                    _ => false,
                };
            }
            expression => match expression.as_member_expression() {
                Some(member) => member.object(),
                None => return false,
            },
        };
        matches!(object.get_inner_expression(),
        Expression::StaticMemberExpression(member) if member.property.name == "env"
            && match member.object.get_inner_expression() {
                Expression::Identifier(object) => self.global(object) == Some("process"),
                Expression::ImportMeta(_) => true,
                _ => false,
            })
    }

    /// A test's expression (a condition's, an `if`'s, a loop's, an operand of `!`): an
    /// environment read there gives only a boolean, which names no module (`process.env.CI ?
    /// a : b`, `!!process.env.CI`).
    fn test(&mut self, expression: &Expression<'_>) {
        match expression.get_inner_expression() {
            expression if self.environment(expression) => {}
            Expression::LogicalExpression(logical) => {
                self.test(&logical.left);
                self.test(&logical.right);
            }
            Expression::UnaryExpression(unary)
                if unary.operator == oxc_syntax::operator::UnaryOperator::LogicalNot =>
            {
                self.test(&unary.argument);
            }
            Expression::BinaryExpression(binary) if binary.operator.is_equality() => {
                self.test(&binary.left);
                self.test(&binary.right);
            }
            _ => self.visit_expression(expression),
        }
    }

    /// The value `expression` builds from the config's text: literals, `__dirname`,
    /// `__filename`, `import.meta.url`, `dirname` and `filename`, `process.cwd()` (the config's
    /// directory: what it names is what the walk reads), `const` bindings of such values,
    /// `+`, templates, `path`'s and `url`'s functions ([`PATH_FUNCTIONS`]), `new URL(…)` and
    /// its `href` or `pathname`; `None` for anything else.
    fn eval(&self, expression: &Expression<'_>, depth: u32) -> Option<Value> {
        solid_kernel::work::tick();
        if depth > 16 {
            return None;
        }
        let text = |expression: &Expression<'_>| Some(self.eval(expression, depth + 1)?.text());
        match expression.get_inner_expression() {
            Expression::StringLiteral(literal) => {
                Some(Value::Text(literal.value.as_str()?.to_owned()))
            }
            Expression::NumericLiteral(literal) => Some(Value::Number(literal.value)),
            Expression::BooleanLiteral(literal) => Some(Value::Boolean(literal.value)),
            Expression::TemplateLiteral(template) => {
                let mut out = String::new();
                for (at, quasi) in template.quasis.iter().enumerate() {
                    out.push_str(quasi.value.cooked.as_ref()?.as_str()?);
                    if let Some(part) = template.expressions.get(at) {
                        out.push_str(&text(part)?);
                    }
                }
                Some(Value::Text(out))
            }
            Expression::Identifier(identifier) => match self.bound(identifier) {
                Bound::Global => match identifier.name.as_str() {
                    "__dirname" => Some(Value::Text(self.directory.to_owned())),
                    "__filename" => Some(Value::Text(self.file.to_owned())),
                    _ => None,
                },
                Bound::Local(symbol) => self.consts.get(&symbol)?.value.clone(),
                Bound::Import(..) => None,
            },
            Expression::StaticMemberExpression(member) => {
                let name = member.property.name.as_str();
                if let Expression::ImportMeta(_) = member.object.get_inner_expression() {
                    return match name {
                        "url" => Some(Value::Text(format!("file://{}", self.file))),
                        "dirname" => Some(Value::Text(self.directory.to_owned())),
                        "filename" => Some(Value::Text(self.file.to_owned())),
                        _ => None,
                    };
                }
                let url = text(&member.object)?;
                let rest = url.split_once("://")?.1;
                match name {
                    "href" => Some(Value::Text(url.clone())),
                    "pathname" => Some(Value::Text(rest[rest.find('/')?..].to_owned())),
                    _ => None,
                }
            }
            Expression::BinaryExpression(binary)
                if binary.operator == oxc_syntax::operator::BinaryOperator::Addition =>
            {
                let left = self.eval(&binary.left, depth + 1)?;
                let right = self.eval(&binary.right, depth + 1)?;
                Some(match (left, right) {
                    (Value::Number(left), Value::Number(right)) => Value::Number(left + right),
                    (left, right) => Value::Text(left.text() + &right.text()),
                })
            }
            Expression::NewExpression(new) => {
                let Expression::Identifier(url) = new.callee.get_inner_expression() else {
                    return None;
                };
                if self.global(url) != Some("URL") {
                    return None;
                }
                let mut arguments = new
                    .arguments
                    .iter()
                    .map(|argument| text(argument.as_expression()?));
                let reference = arguments.next()??;
                let base = match arguments.next() {
                    Some(base) => Some(base?),
                    None => None,
                };
                if arguments.next().is_some() {
                    return None;
                }
                match base {
                    Some(base) => url_join(&reference, &base).map(Value::Text),
                    None => reference
                        .split_once("://")
                        .map(|_| Value::Text(reference.clone())),
                }
            }
            Expression::CallExpression(call) => {
                let function = self.path_function(&call.callee)?;
                let mut arguments = Vec::new();
                for argument in &call.arguments {
                    arguments.push(text(argument.as_expression()?)?);
                }
                let one = || match arguments.as_slice() {
                    [one] => Some(one.clone()),
                    _ => None,
                };
                let value = match function {
                    "cwd" => arguments.is_empty().then(|| self.directory.to_owned())?,
                    "resolve" => {
                        let mut out = self.directory.to_owned();
                        for argument in &arguments {
                            if argument.starts_with('/') {
                                out.clone_from(argument);
                            } else if !argument.is_empty() {
                                out = format!("{out}/{argument}");
                            }
                        }
                        normalize(&out)
                    }
                    "join" => normalize(&arguments.join("/")),
                    "normalize" => normalize(&one()?),
                    "dirname" => {
                        let path = one()?;
                        match path.trim_end_matches('/').rsplit_once('/') {
                            Some(("", _)) => "/".to_owned(),
                            Some((directory, _)) => directory.to_owned(),
                            None => ".".to_owned(),
                        }
                    }
                    "basename" => {
                        let path = arguments.first()?.trim_end_matches('/');
                        let name = path.rsplit('/').next().unwrap_or(path);
                        match arguments.get(1) {
                            Some(extension) => name
                                .strip_suffix(extension.as_str())
                                .unwrap_or(name)
                                .to_owned(),
                            None => name.to_owned(),
                        }
                    }
                    "fileURLToPath" => percent_decode(one()?.strip_prefix("file://")?),
                    "pathToFileURL" => {
                        let path = one()?;
                        let path = if path.starts_with('/') {
                            path
                        } else {
                            format!("{}/{path}", self.directory)
                        };
                        format!("file://{}", normalize(&path))
                    }
                    _ => return None,
                };
                Some(Value::Text(value))
            }
            _ => None,
        }
    }

    /// Whether `expression` builds a string the walk evaluates where it starts ([`Keys::eval`]).
    fn builds(&self, expression: &Expression<'_>) -> bool {
        match expression.get_inner_expression() {
            Expression::BinaryExpression(binary) => {
                binary.operator == oxc_syntax::operator::BinaryOperator::Addition
            }
            Expression::TemplateLiteral(template) => !template.expressions.is_empty(),
            Expression::CallExpression(call) => self.path_function(&call.callee).is_some(),
            Expression::NewExpression(new) => matches!(new.callee.get_inner_expression(),
                Expression::Identifier(url) if self.global(url) == Some("URL")),
            Expression::StaticMemberExpression(member) => {
                matches!(member.property.name.as_str(), "href" | "pathname")
                    && self.builds(&member.object)
            }
            _ => false,
        }
    }

    /// Whether one element of a `plugins` array is a modelled plugin's call: its callee
    /// resolved through its binding to a modelled plugin's import.
    fn modelled(&self, element: &ArrayExpressionElement<'_>) -> bool {
        let ArrayExpressionElement::CallExpression(call) = element else {
            return false;
        };
        let Expression::Identifier(callee) = call.callee.without_parentheses() else {
            return false;
        };
        matches!(self.bound(callee), Bound::Import(source, _) if MODELLED_PLUGINS.contains(&source))
            && call.arguments.iter().all(|argument| {
                argument.as_expression().is_some_and(|argument| {
                    plain_data(argument) && !names_unmodelled_keys(argument)
                })
            })
    }

    /// Whether an `alias` (or `fallback`) value maps by literal keys to paths the config's text
    /// builds ([`Keys::eval`]): an object with static keys, or an array of objects whose `find`
    /// is a string and whose `replacement` is such a path.
    fn alias_literal(&self, value: &Expression<'_>) -> bool {
        let path = |value: &Expression<'_>| matches!(self.eval(value, 0), Some(Value::Text(_)));
        match value.without_parentheses() {
            Expression::ObjectExpression(aliases) => aliases.properties.iter().all(|alias| {
                matches!(alias, ObjectPropertyKind::ObjectProperty(alias)
                    if matches!(key_name(&alias.key), Ok(Some(_))) && path(&alias.value))
            }),
            Expression::ArrayExpression(aliases) => {
                aliases.elements.iter().all(|alias| match alias {
                    ArrayExpressionElement::ObjectExpression(alias) => {
                        find_is_string(alias)
                            && alias.properties.iter().all(|item| {
                                matches!(item, ObjectPropertyKind::ObjectProperty(item)
                                    if !matches!(key_name(&item.key), Ok(Some("replacement")))
                                        || path(&item.value))
                            })
                    }
                    _ => false,
                })
            }
            _ => false,
        }
    }

    /// The static property names along an assignment's member target, outermost last; `None`
    /// when a member is computed from no literal.
    fn chain<'e>(target: &'e Expression<'_>, names: &mut Vec<&'e str>) -> Option<()> {
        match target.without_parentheses() {
            Expression::StaticMemberExpression(member) => {
                Self::chain(&member.object, names)?;
                names.push(member.property.name.as_str());
                Some(())
            }
            Expression::ComputedMemberExpression(member) => {
                Self::chain(&member.object, names)?;
                match member.expression.without_parentheses() {
                    Expression::StringLiteral(key) => {
                        names.push(key.value.as_str()?);
                        Some(())
                    }
                    Expression::NumericLiteral(_) => Some(()),
                    _ => None,
                }
            }
            _ => Some(()),
        }
    }

    /// Whether a spread's argument is an object literal, or a `const` bound to one (its keys
    /// read as the config's own), or data a bundler's or a runner's package exports
    /// (Playwright's `devices[…]`, Vitest's `configDefaults`: its own defaults, naming no
    /// project file).
    fn literal_object(&self, expression: &Expression<'_>) -> bool {
        let mut object = expression.without_parentheses();
        while let Some(member) = object.as_member_expression() {
            object = member.object().without_parentheses();
            if let Expression::Identifier(identifier) = object
                && matches!(self.bound(identifier), Bound::Import(source, _)
                    if BUNDLERS.contains(&source) || CONFIG_PACKAGES.contains(&source))
            {
                return true;
            }
        }
        match expression.get_inner_expression() {
            Expression::ObjectExpression(_) => true,
            Expression::Identifier(identifier) => match self.bound(identifier) {
                Bound::Local(symbol) => self.consts.get(&symbol).is_some_and(|known| known.object),
                _ => false,
            },
            _ => false,
        }
    }
}

/// Whether a config may read (or call) the global `global`'s `member` ([`GLOBAL_MEMBERS`]).
fn global_member(global: &str, member: &str) -> bool {
    GLOBAL_MEMBERS
        .iter()
        .any(|&(name, allowed)| name == global && (allowed == "*" || allowed == member))
}

/// Whether plain data holds a key this module refuses (`inject`, `moduleNameMapper`, a key
/// whose value names a config not read, [`UNREAD_KEYS`]), or a `plugins` or `presets` array
/// that is not empty (strings: Babel's).
fn names_unmodelled_keys(expression: &Expression<'_>) -> bool {
    match expression.without_parentheses() {
        Expression::ArrayExpression(array) => array
            .elements
            .iter()
            .any(|element| element.as_expression().is_some_and(names_unmodelled_keys)),
        Expression::ObjectExpression(object) => object.properties.iter().any(|item| {
            let ObjectPropertyKind::ObjectProperty(item) = item else {
                return true;
            };
            match key_name(&item.key) {
                Ok(Some("inject" | "moduleNameMapper" | "babel")) | Err(()) => true,
                Ok(Some("preset")) => !matches!(item.value.without_parentheses(),
                    Expression::StringLiteral(preset)
                        if preset.value.as_str().is_some_and(|preset| !preset_is_path(preset))),
                Ok(Some(key)) if UNREAD_KEYS.contains(&key) => true,
                Ok(Some("projects" | "workspace")) => !inline_projects(&item.value),
                Ok(Some("extends")) => !extends_read(&item.value),
                Ok(Some("plugins" | "presets")) => !matches!(
                    item.value.without_parentheses(),
                    Expression::ArrayExpression(array) if array.elements.is_empty()
                ),
                Ok(Some("alias" | "fallback")) => !alias_clear(&item.value),
                _ => names_unmodelled_keys(&item.value),
            }
        }),
        _ => false,
    }
}

/// Whether an `alias` value given a modelled plugin as plain data maps by literals only: an
/// object with static keys and string values, or an array of objects whose `find` and
/// `replacement` are strings.
fn alias_clear(value: &Expression<'_>) -> bool {
    match value.without_parentheses() {
        Expression::ObjectExpression(aliases) => aliases.properties.iter().all(|alias| {
            matches!(alias, ObjectPropertyKind::ObjectProperty(alias)
                if matches!(key_name(&alias.key), Ok(Some(_))))
        }),
        Expression::ArrayExpression(aliases) => aliases.elements.iter().all(|alias| match alias {
            ArrayExpressionElement::ObjectExpression(alias) => find_is_string(alias),
            _ => false,
        }),
        _ => false,
    }
}

/// An alias entry of `find` (a string) and `replacement` only (a `customResolver` resolves as
/// it likes).
fn find_is_string(alias: &ObjectExpression<'_>) -> bool {
    let mut find = None;
    for item in &alias.properties {
        let ObjectPropertyKind::ObjectProperty(item) = item else {
            return false;
        };
        match key_name(&item.key) {
            Ok(Some("find")) => find = Some(&item.value),
            Ok(Some("replacement")) => {}
            _ => return false,
        }
    }
    find.is_some_and(|find| {
        matches!(find.without_parentheses(), Expression::StringLiteral(_))
            || matches!(find.without_parentheses(), Expression::TemplateLiteral(template)
                if template.expressions.is_empty())
    })
}

impl<'a> Visit<'a> for Keys<'_> {
    // Types run nothing.
    fn visit_ts_type(&mut self, _: &oxc_ast::ast::TSType<'a>) {}

    fn visit_variable_declaration(&mut self, it: &oxc_ast::ast::VariableDeclaration<'a>) {
        if it.kind == oxc_ast::ast::VariableDeclarationKind::Const {
            for declarator in &it.declarations {
                if let BindingPattern::BindingIdentifier(id) = &declarator.id
                    && let Some(init) = &declarator.init
                    && let Some(symbol) = id.symbol_id.get()
                {
                    let known = Const {
                        value: self.eval(init, 0),
                        object: self.literal_object(init),
                    };
                    self.consts.insert(symbol, known);
                }
            }
        }
        oxc_ast_visit::walk::walk_variable_declaration(self, it);
    }

    fn visit_object_property(&mut self, it: &oxc_ast::ast::ObjectProperty<'a>) {
        solid_kernel::work::tick();
        let key = match key_name(&it.key) {
            Ok(key) => key,
            // A computed key may be any of the keys below.
            Err(()) => {
                self.open = true;
                return;
            }
        };
        match key {
            Some("plugins") => match it.value.without_parentheses() {
                Expression::ArrayExpression(plugins) => {
                    if !plugins
                        .elements
                        .iter()
                        .all(|element| self.modelled(element))
                    {
                        self.open = true;
                    }
                }
                _ => self.open = true,
            },
            // Babel's presets, or a Babel config handed to a plugin (`babel: { … }`): Babel is
            // detected, never modelled.
            Some("presets") => {
                if !matches!(it.value.without_parentheses(),
                    Expression::ArrayExpression(presets) if presets.elements.is_empty())
                {
                    self.open = true;
                }
            }
            Some("babel" | "inject" | "moduleNameMapper") => self.open = true,
            // Jest's `preset` names a file of options (a `moduleNameMapper`) the walk does not
            // read (review 6 B2): only a package's name (`ts-jest`, Nitro's `node-server`) is.
            Some("preset") => match self.eval(&it.value, 0) {
                Some(Value::Text(preset)) if !preset_is_path(&preset) => {
                    self.presets.push(preset);
                }
                _ => self.open = true,
            },
            // Playwright's `tsconfig` (review 7 N2): a TypeScript config read for the tests'
            // `paths`, by path; anything else is not read.
            Some("tsconfig") => match self.eval(&it.value, 0) {
                Some(Value::Text(tsconfig)) => self.tsconfigs.push(tsconfig),
                _ => self.open = true,
            },
            // `configFile: false`: no config file read.
            Some("configFile")
                if matches!(it.value.without_parentheses(),
                    Expression::BooleanLiteral(read) if !read.value) => {}
            Some(key) if UNREAD_KEYS.contains(&key) => self.open = true,
            Some("projects" | "workspace") if !inline_projects(&it.value) => self.open = true,
            Some("extends") if !extends_read(&it.value) => self.open = true,
            Some(key) if ALIAS_KEYS.contains(&key) && !self.alias_literal(&it.value) => {
                self.open = true;
            }
            _ => {}
        }
        oxc_ast_visit::walk::walk_object_property(self, it);
    }

    fn visit_object_method_property(&mut self, it: &oxc_ast::ast::ObjectMethodProperty<'a>) {
        // `async viteFinal(config) { … }`, `get alias() { … }`: a key whose value is code.
        match key_name(&it.key) {
            Ok(Some(key))
                if UNREAD_KEYS.contains(&key)
                    || ALIAS_KEYS.contains(&key)
                    || matches!(
                        key,
                        "plugins"
                            | "presets"
                            | "babel"
                            | "inject"
                            | "moduleNameMapper"
                            | "preset"
                            | "tsconfig"
                            | "projects"
                            | "workspace"
                            | "extends"
                    ) =>
            {
                self.open = true;
            }
            Err(()) => self.open = true,
            _ => {}
        }
        oxc_ast_visit::walk::walk_object_method_property(self, it);
    }

    fn visit_object_expression(&mut self, it: &ObjectExpression<'a>) {
        // A spread may hand the config any key (`{ ...table }`): only a spread of an object
        // literal, or of a `const` bound to one, is read.
        for item in &it.properties {
            if let ObjectPropertyKind::SpreadProperty(spread) = item
                && !self.literal_object(&spread.argument)
            {
                self.open = true;
            }
        }
        oxc_ast_visit::walk::walk_object_expression(self, it);
    }

    fn visit_assignment_expression(&mut self, it: &oxc_ast::ast::AssignmentExpression<'a>) {
        // `s += 'ow'` builds a string the walk does not evaluate.
        if it.operator != oxc_syntax::operator::AssignmentOperator::Assign {
            self.open = true;
        }
        // `config.resolve.alias = …`, `config.resolve.alias.ui = …` (Storybook's `viteFinal`,
        // tsup's `esbuildOptions`): the value must be a literal map, or path.
        if let Some(target) = it.left.as_simple_assignment_target()
            && let Some(target) = target.as_member_expression()
        {
            let mut names = Vec::new();
            let object = target.object();
            let last = target.static_property_name().and_then(|name| name.as_str());
            let chained = Self::chain(object, &mut names).and_then(|()| {
                names.push(last?);
                Some(())
            });
            match chained {
                None => self.open = true,
                Some(()) => {
                    if let Some(at) = names.iter().position(|name| ALIAS_KEYS.contains(name)) {
                        let literal = if at + 1 == names.len() {
                            self.alias_literal(&it.right)
                        } else {
                            matches!(self.eval(&it.right, 0), Some(Value::Text(_)))
                        };
                        if !literal {
                            self.open = true;
                        }
                    }
                    if names.iter().any(|name| {
                        UNREAD_KEYS.contains(name)
                            || matches!(
                                *name,
                                "plugins"
                                    | "presets"
                                    | "babel"
                                    | "inject"
                                    | "preset"
                                    | "tsconfig"
                                    | "projects"
                                    | "workspace"
                                    | "extends"
                            )
                    }) {
                        self.open = true;
                    }
                }
            }
        }
        self.visit_expression(&it.right);
    }

    fn visit_static_member_expression(&mut self, it: &oxc_ast::ast::StaticMemberExpression<'a>) {
        // An alias table read as a value (`Object.assign(config.resolve.alias, …)`, a spread of
        // it): what it is given is not read.
        if ALIAS_KEYS.contains(&it.property.name.as_str()) || it.property.name == "plugins" {
            self.open = true;
        }
        match it.object.get_inner_expression() {
            Expression::Identifier(object) => {
                if let Some(global) = self.global(object) {
                    // `process.env` read where a string may come of it (a test's reads are
                    // not visited: [`Keys::test`]); a member [`GLOBAL_MEMBERS`] does not list.
                    if !global_member(global, it.property.name.as_str()) {
                        self.open = true;
                    }
                    return;
                }
            }
            // `import.meta.url`, `dirname`, `filename` only (no `env` outside a test, no
            // `glob`, no `resolve`).
            Expression::ImportMeta(_) => {
                if !matches!(it.property.name.as_str(), "url" | "dirname" | "filename") {
                    self.open = true;
                }
                return;
            }
            _ => {}
        }
        oxc_ast_visit::walk::walk_static_member_expression(self, it);
    }

    fn visit_computed_member_expression(
        &mut self,
        it: &oxc_ast::ast::ComputedMemberExpression<'a>,
    ) {
        if let Expression::StringLiteral(key) = it.expression.without_parentheses()
            && let Some(key) = key.value.as_str()
            && (ALIAS_KEYS.contains(&key) || key == "plugins")
        {
            self.open = true;
        }
        // `process['env']`, `JSON['parse']`: a global's member by a computed key.
        if let Expression::Identifier(object) = it.object.get_inner_expression()
            && self.global(object).is_some()
        {
            self.open = true;
        }
        oxc_ast_visit::walk::walk_computed_member_expression(self, it);
    }

    fn visit_import_expression(&mut self, it: &oxc_ast::ast::ImportExpression<'a>) {
        // A computed `import()`: what it loads is not placed.
        match it.source.without_parentheses() {
            Expression::StringLiteral(source)
                if source.value.as_str().is_some_and(config_may_import) => {}
            Expression::TemplateLiteral(source)
                if source.expressions.is_empty()
                    && source
                        .quasis
                        .first()
                        .is_some_and(|quasi| config_may_import(quasi.value.raw.as_str())) => {}
            _ => self.open = true,
        }
        oxc_ast_visit::walk::walk_import_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &oxc_ast::ast::CallExpression<'a>) {
        if let Expression::Identifier(callee) = it.callee.without_parentheses()
            && callee.name == "require"
            && matches!(self.bound(callee), Bound::Global)
        {
            // `require` of a literal the walk places; any other is not placed.
            let placed = it.arguments.len() == 1
                && matches!(it.arguments.first().and_then(|argument| argument.as_expression()),
                    Some(Expression::StringLiteral(source))
                        if source.value.as_str().is_some_and(config_may_import));
            if !placed {
                self.open = true;
            }
            for argument in &it.arguments {
                self.visit_argument(argument);
            }
            return;
        }
        if !self.callable(&it.callee) {
            self.open = true;
        }
        oxc_ast_visit::walk::walk_call_expression(self, it);
    }

    fn visit_new_expression(&mut self, it: &oxc_ast::ast::NewExpression<'a>) {
        let constructible = match it.callee.get_inner_expression() {
            Expression::Identifier(callee) if self.global(callee) == Some("URL") => true,
            Expression::Identifier(callee) => match self.bound(callee) {
                Bound::Global => NEW_GLOBALS.contains(&callee.name.as_str()),
                Bound::Local(symbol) => self.functions.contains(&symbol),
                Bound::Import(source, _) => source.starts_with('.') || source.starts_with('/'),
            },
            _ => false,
        };
        if !constructible {
            self.open = true;
        }
        oxc_ast_visit::walk::walk_new_expression(self, it);
    }

    fn visit_tagged_template_expression(
        &mut self,
        it: &oxc_ast::ast::TaggedTemplateExpression<'a>,
    ) {
        // `String.raw` and any tag: a call building a string the walk does not evaluate.
        self.open = true;
        oxc_ast_visit::walk::walk_tagged_template_expression(self, it);
    }

    fn visit_import_meta(&mut self, _: &oxc_ast::ast::ImportMeta) {
        // `import.meta` whole (its members are read by `visit_static_member_expression`).
        self.open = true;
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        match self.bound(it) {
            // `require` passed on (its calls are read above), and every global but the ones
            // that read nothing from outside the config's text ([`GLOBALS`]): `JSON`,
            // `Reflect`, `globalThis`, `fetch`, `process` whole.
            Bound::Global => {
                if !GLOBALS.contains(&it.name.as_str()) {
                    self.open = true;
                }
            }
            // Node's built-ins but `path` and `url`: `fs` reads files, `module` makes a
            // `require`, `child_process` runs commands.
            Bound::Import(source, _) => {
                let bare = source.strip_prefix("node:").unwrap_or(source);
                if BUILTINS.contains(&bare) && !path_module(source) {
                    self.open = true;
                }
            }
            Bound::Local(_) => {}
        }
    }

    fn visit_string_literal(&mut self, it: &oxc_ast::ast::StringLiteral<'a>) {
        // An escape spells what the text does not (`'R\u006fw'`).
        if it.raw.is_some_and(|raw| raw.contains('\\'))
            && let Some(value) = it.value.as_str()
        {
            self.strings.push(value.to_owned());
        }
    }

    fn visit_template_literal(&mut self, it: &oxc_ast::ast::TemplateLiteral<'a>) {
        for quasi in &it.quasis {
            if quasi.value.raw.contains('\\')
                && let Some(cooked) = quasi
                    .value
                    .cooked
                    .as_ref()
                    .and_then(|cooked| cooked.as_str())
            {
                self.strings.push(cooked.to_owned());
            }
        }
        oxc_ast_visit::walk::walk_template_literal(self, it);
    }

    fn visit_if_statement(&mut self, it: &oxc_ast::ast::IfStatement<'a>) {
        self.test(&it.test);
        self.visit_statement(&it.consequent);
        if let Some(alternate) = &it.alternate {
            self.visit_statement(alternate);
        }
    }

    fn visit_expression(&mut self, it: &Expression<'a>) {
        solid_kernel::work::tick();
        // A string built from parts: evaluated whole where it starts.
        let starts = self.building == 0 && self.builds(it);
        if starts {
            match self.eval(it, 0) {
                Some(value) => self.strings.push(value.text()),
                None => self.open = true,
            }
            self.building += 1;
        }
        match it {
            Expression::ConditionalExpression(conditional) => {
                self.test(&conditional.test);
                self.visit_expression(&conditional.consequent);
                self.visit_expression(&conditional.alternate);
            }
            Expression::UnaryExpression(unary)
                if matches!(
                    unary.operator,
                    oxc_syntax::operator::UnaryOperator::LogicalNot
                        | oxc_syntax::operator::UnaryOperator::Typeof
                ) =>
            {
                self.test(&unary.argument);
            }
            Expression::BinaryExpression(binary)
                if binary.operator.is_equality() || binary.operator.is_compare() =>
            {
                self.test(&binary.left);
                self.test(&binary.right);
            }
            _ => oxc_ast_visit::walk::walk_expression(self, it),
        }
        if starts {
            self.building -= 1;
        }
    }
}

/// Whether a manifest the walk reads (`name`, `text`) opens the world: a `package.json` that
/// mentions Babel outside its dependency lists (a `babel` field, a `babel-jest` transform, a
/// `babel` command: Babel is detected, never modelled), names Jest's `moduleNameMapper`, or whose
/// `jest` options the walk does not read ([`jest_opens`]). A text with a `\u` escape is read
/// decoded (`"pre\u0073et"` is Jest's `preset`, review 7 N1); one that then does not parse opens
/// it. Babel's own config files open it by their names (`foreign_props::Listing::opens`).
pub(crate) fn manifest_opens(name: &str, text: &str) -> bool {
    if name != "package.json" {
        return false;
    }
    let decoded;
    let text = if text.contains("\\u") {
        let Some(value) = parse_jsonc(text) else {
            return true;
        };
        decoded = value.to_string();
        decoded.as_str()
    } else {
        text
    };
    if text.contains("moduleNameMapper") {
        return true;
    }
    if text.contains("jest") {
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(text) else {
            return true;
        };
        if manifest.get("jest").is_some_and(jest_opens) {
            return true;
        }
    }
    if !mentions_babel(text) {
        return false;
    }
    let Ok(serde_json::Value::Object(mut manifest)) = serde_json::from_str(text) else {
        return true;
    };
    // A package that depends on Babel runs it only where a config or a command names it.
    for key in [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "peerDependenciesMeta",
        "optionalDependencies",
        "bundledDependencies",
        "bundleDependencies",
        "resolutions",
        "overrides",
        "pnpm",
    ] {
        manifest.remove(key);
    }
    mentions_babel(&serde_json::Value::Object(manifest).to_string())
}

/// Whether a `package.json`'s `jest` options (`jest`) name options the walk does not read: a
/// `preset` that is no package's name (a file, review 6 B2) or not a string, or `projects` that
/// are not inline objects (a config's path or a directory, review 7 N1), at any depth of inline
/// projects.
fn jest_opens(jest: &serde_json::Value) -> bool {
    if let Some(preset) = jest.get("preset")
        && !preset
            .as_str()
            .is_some_and(|preset| !preset_is_path(preset))
    {
        return true;
    }
    match jest.get("projects") {
        None => false,
        Some(serde_json::Value::Array(projects)) => projects
            .iter()
            .any(|project| !project.is_object() || jest_opens(project)),
        Some(_) => true,
    }
}

/// The Jest presets a `package.json` names by a package's name (its `jest`'s `preset`, and its
/// inline projects'), decoded: each must be a package the repository does not hold
/// ([`ConfigRead::presets`]).
pub(crate) fn manifest_presets(text: &str) -> Vec<String> {
    fn presets(jest: &serde_json::Value, out: &mut Vec<String>) {
        if let Some(preset) = jest.get("preset").and_then(serde_json::Value::as_str) {
            out.push(preset.to_owned());
        }
        for project in jest
            .get("projects")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
        {
            presets(project, out);
        }
    }
    let mut out = Vec::new();
    if let Some(jest) = parse_jsonc(text)
        .as_ref()
        .and_then(|manifest| manifest.get("jest"))
    {
        presets(jest, &mut out);
    }
    out
}

/// What commands (a `package.json`'s scripts, a CI job's, a shell script's, a Makefile
/// recipe's) hand their tools by path or by name ([`command_targets`]), as written from the
/// directory they run in (a literal `cd X`, `pnpm -C X`, `yarn --cwd X`, `npm --prefix X` or
/// `make -C X` before the path is part of what is written).
#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct Commands {
    /// The files handed a tool as its config (`--config X`, `--config=X`, `-c X`,
    /// `--config-dir`, Jest's `--preset ./x.json` and `--projects x.json`) or a runtime as code
    /// to run first (`--require`, `-r`, `--import`, `--loader`, `--experimental-loader`, a path):
    /// each must be a config the walk reads, and one found nowhere opens the world (review 8).
    pub(crate) configs: Vec<String>,
    /// The files or directories handed a tool as its TypeScript config (`--tsconfig`, a
    /// TypeScript compiler's or ts-node's `--project`, `-p`, ts-node's `-P`; another tool's
    /// `--project` naming a `.json` file or a path): each is read as one.
    pub(crate) tsconfigs: Vec<String>,
    /// Jest presets named by a package's name (`--preset team-jest`) ([`ConfigRead::presets`]).
    pub(crate) presets: Vec<String>,
    /// The shell scripts its commands run (`sh scripts/test.sh`, `bash x.sh`, `./x.sh`,
    /// `source x.sh`, `sh < x.sh`): each is read as commands too (review 8 Q1), and one found
    /// nowhere opens the world.
    pub(crate) scripts: Vec<String>,
    /// The files its commands may run as scripts, read when found and passed over when not: a
    /// program named by a relative path holding a `/` and no extension (`script/test`, review 9
    /// O4), and a script a command read from a quoted word or a heredoc names (that word may be
    /// prose: [`read_commands`]'s `speculative`).
    pub(crate) maybe_scripts: Vec<String>,
    /// The `make` runs of its commands: each target's recipe (and its prerequisites') is read
    /// as commands too (review 8 Q1).
    pub(crate) makes: Vec<Make>,
    /// The directories its commands change to (`cd X`, literal), as written.
    pub(crate) directories: Vec<String>,
    /// The files its commands write whose text the walk reads where it is written (a heredoc's
    /// body, `echo`'s and `printf`'s quoted words: `cat > run.sh <<EOF`, `echo "…" > run.sh`), as
    /// written: a script one of them runs is that text, read already.
    pub(crate) written: Vec<String>,
    /// The files its commands write from text the walk does not read (`cp`, `cat a > b`, `tee`
    /// fed by a pipe, `curl … > x.sh`), as written: a script one of them runs opens the world
    /// (review 9 R3).
    pub(crate) written_opaque: Vec<String>,
    /// A config handed inline (`--config '{"rootDir": …}'`), or a resolution option of Jest's
    /// given on its command line (`--moduleNameMapper`, `--modulePaths`, `--moduleDirectories`,
    /// `--resolver`, `--transform`): not read, so the world is open.
    pub(crate) inline: bool,
    /// A file named where the walk cannot work out its path (a shell or CI variable in it or in
    /// the directory it is written from, a `cd` to one), a tool's argument that a variable may
    /// split into flags (`npx jest $ARGS`, `"$@"`, `$(JEST_FLAGS)`, review 9 O3), a shell that
    /// reads its commands from its input (`cat x.sh | sh`, review 9 O4), or a text the walk
    /// cannot split as a shell does (an unclosed quote or `$(`): the world is open (review 8 B5).
    pub(crate) unknown: bool,
    /// The commands are a `package.json`'s scripts: any program may be a package's binary
    /// (`node_modules/.bin` is on their `PATH`), so a JavaScript tool's ([`Word::split`]).
    pub(crate) package_scripts: bool,
}

/// One `make` run ([`Commands::makes`]): its directory (`-C`) and makefile (`-f`), as written,
/// and the targets it is asked for (none: the default goal). `speculative`: named by a quoted
/// word or a heredoc ([`read_commands`]), so a directory with no makefile is passed over.
#[derive(Default, Debug, PartialEq, Eq, Clone)]
pub(crate) struct Make {
    pub(crate) directory: String,
    pub(crate) file: Option<String>,
    pub(crate) targets: Vec<String>,
    pub(crate) speculative: bool,
}

/// The files a `package.json`'s scripts hand their tools ([`command_targets`] of each script).
pub(crate) fn manifest_named_configs(text: &str) -> Commands {
    let mut commands = Commands::default();
    let Ok(manifest) = serde_json::from_str::<serde_json::Value>(text) else {
        return commands;
    };
    let Some(scripts) = manifest
        .get("scripts")
        .and_then(serde_json::Value::as_object)
    else {
        return commands;
    };
    commands.package_scripts = true;
    for script in scripts.values().filter_map(serde_json::Value::as_str) {
        command_targets(script, &mut commands);
    }
    commands
}

/// One word of a shell command once the shell has removed its quotes and escapes; `dynamic`
/// when an expansion (`$X`, `${X}`, `$(…)`, a backquote; GitHub's `${{ … }}`) is part of it,
/// so the shell, not the text, decides what it is; `split` when the shell may make it several
/// words or a flag (an expansion outside quotes at its start: `$ARGS`, `$(JEST_FLAGS)`; the
/// caller's arguments anywhere: `"$@"`, `"$*"`, `"$1"`).
#[derive(Debug, Clone, Default)]
struct Word {
    text: String,
    dynamic: bool,
    split: bool,
}

/// One command of a shell text ([`shell_commands`]): its words, the depth of the subshells
/// (`( … )`) it runs in, and whether it is a line of a heredoc's body (`speculative`: text a
/// command reads, which may be a script or prose).
struct Command {
    words: Vec<Word>,
    depth: usize,
    speculative: bool,
}

/// A heredoc a line opens (`<<EOF`, `<<-'EOF'`): the line that ends it, and whether its lines'
/// leading tabs are removed (`<<-`).
#[derive(Clone, Debug)]
struct Heredoc {
    delimiter: String,
    tabs: bool,
}

/// A shell text split into commands ([`shell_commands`]); `broken` when a quote, a `$(`, a
/// `${` or a backquote is left open at its end (the text is not split as the shell splits
/// it); `heredocs`: the heredocs opened whose body the text does not hold (a CI line's: the
/// lines below are the body).
#[derive(Default)]
struct Shell {
    commands: Vec<Command>,
    broken: bool,
    heredocs: Vec<Heredoc>,
}

/// `text` read as a POSIX shell reads it: commands (split at `;`, `&`, `|`, a newline, `(`
/// and `)` outside quotes) of words (split at white space outside quotes), quotes and
/// backslashes removed, `#` comments out, each with the depth of the subshells (`( … )`) it
/// runs in. A heredoc's body is not split with the rest (an apostrophe there is no quote,
/// review 9 O4): each of its lines is a command of its own, read as `speculative`; the
/// operator stays as a word (`<<`, its delimiter removed), so the command shows it takes one.
fn shell_commands(text: &str) -> Shell {
    let mut shell = Shell::default();
    let mut depth = 0usize;
    let mut words: Vec<Word> = Vec::new();
    let mut word = Word::default();
    let mut started = false;
    let mut chars = text.chars().peekable();
    fn end_word(words: &mut Vec<Word>, word: &mut Word, started: &mut bool) {
        if *started {
            words.push(std::mem::take(word));
        }
        *started = false;
    }
    fn end_command(
        commands: &mut Vec<Command>,
        words: &mut Vec<Word>,
        word: &mut Word,
        started: &mut bool,
        depth: usize,
    ) {
        end_word(words, word, started);
        if !words.is_empty() {
            commands.push(Command {
                words: std::mem::take(words),
                depth,
                speculative: false,
            });
        }
    }
    // The positional and special parameters that hold the caller's arguments.
    let caller = |next: Option<&char>| matches!(next, Some('@' | '*' | '0'..='9'));
    while let Some(c) = chars.next() {
        solid_kernel::work::tick();
        match c {
            '\'' => {
                started = true;
                let mut closed = false;
                for next in chars.by_ref() {
                    if next == '\'' {
                        closed = true;
                        break;
                    }
                    word.text.push(next);
                }
                shell.broken |= !closed;
            }
            '"' => {
                started = true;
                let mut closed = false;
                while let Some(next) = chars.next() {
                    match next {
                        '"' => {
                            closed = true;
                            break;
                        }
                        '\\' => match chars.peek() {
                            Some('"' | '\\' | '$' | '`') => word.text.extend(chars.next()),
                            Some('\n') => {
                                chars.next();
                            }
                            _ => word.text.push('\\'),
                        },
                        '$' | '`' => {
                            word.dynamic = true;
                            let peeked = chars.peek().copied();
                            word.split |= next == '$'
                                && (caller(peeked.as_ref())
                                    || (peeked == Some('{') && {
                                        let mut ahead = chars.clone();
                                        ahead.next();
                                        caller(ahead.peek())
                                    }));
                            word.text.push(next);
                        }
                        _ => word.text.push(next),
                    }
                }
                shell.broken |= !closed;
            }
            '\\' => match chars.next() {
                Some('\n') | None => {}
                Some(next) => {
                    started = true;
                    word.text.push(next);
                }
            },
            '$' => {
                // An expansion starting the word (no literal text before it) may split it.
                word.split |= word.text.is_empty() || caller(chars.peek());
                started = true;
                word.dynamic = true;
                word.text.push(c);
                // `$(…)`, `${…}` (and `${{ … }}`): one expansion, whatever it holds.
                if let Some(&open @ ('(' | '{')) = chars.peek() {
                    let close = if open == '(' { ')' } else { '}' };
                    let mut depth = 0usize;
                    let mut closed = false;
                    for next in chars.by_ref() {
                        word.text.push(next);
                        if next == open {
                            depth += 1;
                        } else if next == close {
                            depth -= 1;
                            if depth == 0 {
                                closed = true;
                                break;
                            }
                        }
                    }
                    shell.broken |= !closed;
                }
            }
            '`' => {
                word.split |= word.text.is_empty();
                started = true;
                word.dynamic = true;
                word.text.push(c);
                let mut closed = false;
                for next in chars.by_ref() {
                    word.text.push(next);
                    if next == '`' {
                        closed = true;
                        break;
                    }
                }
                shell.broken |= !closed;
            }
            '#' if !started => {
                let mut newline = false;
                for next in chars.by_ref() {
                    if next == '\n' {
                        newline = true;
                        break;
                    }
                }
                end_command(
                    &mut shell.commands,
                    &mut words,
                    &mut word,
                    &mut started,
                    depth,
                );
                if newline {
                    read_heredocs(&mut chars, &mut shell, depth);
                }
            }
            // A heredoc (`<<EOF`, `<<-EOF`, `<< 'EOF'`), not a here-string (`<<<`).
            '<' if chars.peek() == Some(&'<') => {
                chars.next();
                if chars.peek() == Some(&'<') {
                    chars.next();
                    end_word(&mut words, &mut word, &mut started);
                    words.push(Word {
                        text: "<<<".to_owned(),
                        ..Word::default()
                    });
                    continue;
                }
                end_word(&mut words, &mut word, &mut started);
                let tabs = chars.peek() == Some(&'-');
                if tabs {
                    chars.next();
                }
                while chars.peek().is_some_and(|c| *c == ' ' || *c == '\t') {
                    chars.next();
                }
                let mut delimiter = String::new();
                while let Some(&next) = chars.peek() {
                    if next.is_whitespace()
                        || matches!(next, ';' | '&' | '|' | '(' | ')' | '<' | '>')
                    {
                        break;
                    }
                    chars.next();
                    if next == '\'' || next == '"' {
                        for quoted in chars.by_ref() {
                            if quoted == next {
                                break;
                            }
                            delimiter.push(quoted);
                        }
                    } else if next != '\\' {
                        delimiter.push(next);
                    }
                }
                words.push(Word {
                    text: "<<".to_owned(),
                    ..Word::default()
                });
                shell.heredocs.push(Heredoc { delimiter, tabs });
            }
            '\n' | ';' | '&' | '|' | '(' | ')' => {
                end_command(
                    &mut shell.commands,
                    &mut words,
                    &mut word,
                    &mut started,
                    depth,
                );
                if c == '(' {
                    depth += 1;
                } else if c == ')' {
                    depth = depth.saturating_sub(1);
                } else if c == '\n' {
                    read_heredocs(&mut chars, &mut shell, depth);
                }
            }
            c if c.is_whitespace() => end_word(&mut words, &mut word, &mut started),
            _ => {
                started = true;
                word.text.push(c);
            }
        }
    }
    end_command(
        &mut shell.commands,
        &mut words,
        &mut word,
        &mut started,
        depth,
    );
    shell
}

/// The bodies of the heredocs `shell` has open, read from `chars` (just after a line's end):
/// each line up to its delimiter is a command of its own ([`heredoc_line`]); a body the text
/// ends inside runs to its end.
fn read_heredocs(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    shell: &mut Shell,
    depth: usize,
) {
    while !shell.heredocs.is_empty() {
        let heredoc = shell.heredocs.remove(0);
        let mut line = String::new();
        loop {
            solid_kernel::work::tick();
            let next = chars.next();
            if next.is_some_and(|c| c != '\n') {
                line.extend(next);
                continue;
            }
            let body = if heredoc.tabs {
                line.trim_start_matches('\t')
            } else {
                line.as_str()
            };
            if body == heredoc.delimiter {
                break;
            }
            heredoc_line(body, &mut shell.commands, depth);
            line.clear();
            if next.is_none() {
                return;
            }
        }
    }
}

/// A heredoc's body line read as commands of their own, `speculative` ([`shell_commands`]): a
/// quote it leaves open closes at its end.
fn heredoc_line(line: &str, commands: &mut Vec<Command>, depth: usize) {
    for mut command in shell_commands(line).commands {
        command.depth += depth;
        command.speculative = true;
        commands.push(command);
    }
}

/// The commands of `text` ([`shell_commands`]) read in turn from `cwd`: a `cd` in a subshell
/// (`(cd x && …)`) moves no command after it. `speculative`: the text is a quoted word a
/// program the walk does not model is handed, or a heredoc's body (`nodemon --exec "jest -c
/// x"`, `echo "…" > run.sh`, Jenkins' `bat '…'`, review 9 R2), which may be a command or prose:
/// what it names is read, but only a JavaScript tool's command ([`NESTED_STARTS`]) is known to
/// run, so only one makes what it cannot work out unknown. The heredocs the text opens and does
/// not close are returned (a CI line's).
fn read_commands(
    text: &str,
    cwd: &mut Cwd,
    out: &mut Commands,
    depth: usize,
    speculative: bool,
) -> Vec<Heredoc> {
    let shell = shell_commands(text);
    if shell.broken && !speculative {
        out.unknown = true;
    }
    let mut stack: Vec<Cwd> = vec![cwd.clone()];
    for command in shell.commands {
        stack.truncate(command.depth + 1);
        while stack.len() < command.depth + 1 {
            let top = stack.last().cloned().unwrap_or(Cwd::Known(String::new()));
            stack.push(top);
        }
        if let Some(here) = stack.last_mut() {
            command_words(
                &command.words,
                here,
                out,
                depth,
                speculative || command.speculative,
            );
        }
    }
    *cwd = stack.swap_remove(0);
    shell.heredocs
}

/// The directory commands run in, as written from where they start: known (`""` there), or
/// not (a `cd` to a variable's value).
#[derive(Clone, Debug)]
enum Cwd {
    Known(String),
    Unknown,
}

impl Cwd {
    /// `written` (a path a command names) as written from where the commands start; `None`
    /// when that is not known.
    fn join(&self, written: &str) -> Option<String> {
        match self {
            Cwd::Unknown => None,
            Cwd::Known(directory) if directory.is_empty() || written.starts_with('/') => {
                Some(written.to_owned())
            }
            Cwd::Known(directory) => Some(format!("{directory}/{written}")),
        }
    }

    /// The directory a word (`cd`'s, `-C`'s) names, from here.
    fn moved(&self, word: Option<&Word>) -> Cwd {
        match word {
            Some(word)
                if !word.dynamic
                    && !word.text.is_empty()
                    && word.text != "-"
                    && !word.text.starts_with('~') =>
            {
                self.join(&word.text).map_or(Cwd::Unknown, Cwd::Known)
            }
            _ => Cwd::Unknown,
        }
    }
}

/// What the commands of `script` (a shell's text: split at `&`, `|`, `;`, newlines) hand
/// their tools ([`Commands`]), as written. A command whose program is a tool whose configs are
/// never read ([`INERT_PREFIXES`]) is passed over; one whose program builds no JavaScript
/// ([`OTHER_PROGRAMS`]: `docker run`, `ssh`) is read from the first JavaScript tool or shell it
/// runs (`docker run … node:22 npx jest --config x`, review 8 B6). A shell's `-c` command, a
/// runner's quoted commands (`concurrently "jest -c x"`) are read as commands, and so is any
/// quoted word holding white space, whatever the program (review 9 R2); a shell script and a
/// `make` run are named to be read in turn, with the flags after a script read as the
/// command's (review 9 R1).
pub(crate) fn command_targets(script: &str, out: &mut Commands) {
    read_commands(script, &mut Cwd::Known(String::new()), out, 0, false);
}

/// The programs that start a JavaScript tool's command inside another program's
/// ([`OTHER_PROGRAMS`]: a container's, a remote shell's): its runners, runtimes, shells and
/// the JavaScript tools that take a config. In a [`read_commands`] `speculative` text, only
/// these are known to run.
const NESTED_STARTS: &[&str] = &[
    "npx",
    "pnpm",
    "yarn",
    "npm",
    "bunx",
    "bun",
    "node",
    "deno",
    "tsx",
    "ts-node",
    "vite-node",
    "nodemon",
    "env",
    "cross-env",
    "sh",
    "bash",
    "zsh",
    "dash",
    "make",
    "jest",
    "vitest",
    "vite",
    "playwright",
    "webpack",
    "webpack-cli",
    "rspack",
    "rsbuild",
    "rollup",
    "rolldown",
    "esbuild",
    "tsup",
    "tsdown",
    "tsc",
    "vue-tsc",
    "storybook",
    "cypress",
    "parcel",
];

/// The programs of [`OTHER_PROGRAMS`] that run a command of the repository's in a container:
/// the words after the image are a command ([`NESTED_STARTS`]).
const CONTAINERS: [&str; 4] = ["docker", "podman", "kubectl", "nerdctl"];

/// The shell's builtins, keywords and the system's text and file tools: none runs a
/// JavaScript tool, so an argument a variable may split (`echo $X`, `for f in $FILES`) hands
/// no tool a flag ([`Word::split`]).
const SPLIT_SAFE: &[&str] = &[
    "echo", "printf", "export", "unset", "set", "test", "[", "[[", "rm", "cp", "mv", "mkdir",
    "rmdir", "ls", "cat", "touch", "chmod", "chown", "ln", "sleep", "exit", "return", "shift",
    "true", "false", ":", "read", "local", "declare", "readonly", "typeset", "trap", "wait",
    "kill", "grep", "egrep", "fgrep", "sed", "awk", "head", "tail", "sort", "uniq", "tr", "cut",
    "wc", "date", "basename", "dirname", "realpath", "readlink", "pwd", "tee", "mktemp", "jq",
    "yq", "base64", "openssl", "gpg", "id", "whoami", "uname", "hostname", "stat", "file", "du",
    "df", "diff", "cmp", "printenv", "envsubst", "seq", "which", "type", "ulimit", "umask", "popd",
    "for", "case", "select", "in", "esac", "fi", "done",
];

/// A word's program name: a package's version (`@tauri-apps/cli@2`) aside; a scoped package by
/// its full name, a path by its last segment.
fn program_name(word: &str) -> &str {
    let unversioned = match word.char_indices().skip(1).find(|&(_, c)| c == '@') {
        Some((at, _)) => &word[..at],
        None => word,
    };
    if unversioned.starts_with('@') {
        unversioned
    } else {
        unversioned.rsplit('/').next().unwrap_or(unversioned)
    }
}

/// Whether `word` (a command's program) names a shell script the command runs by its path
/// (`./x.sh`, `scripts/test.sh`, `./scripts/ci`): not a package's binary.
fn script_path(word: &str) -> bool {
    if word.contains("node_modules") || word.contains("://") {
        return false;
    }
    let name = word.rsplit('/').next().unwrap_or(word);
    name.ends_with(".sh")
        || name.ends_with(".bash")
        || name.ends_with(".zsh")
        || ((word.starts_with("./") || word.starts_with("../")) && !name.contains('.'))
}

/// Whether `word` (a command's program) may name a script by a relative path with no `./`
/// and no extension (`script/test`, `bin/ci`: "scripts to rule them all", review 9 O4): read
/// when the file is there ([`Commands::maybe_scripts`]).
fn maybe_script_path(word: &str) -> bool {
    let name = word.rsplit('/').next().unwrap_or(word);
    word.contains('/')
        && !word.starts_with(['/', '@', '-', '<', '>', '~'])
        && !word.contains("node_modules")
        && !word.contains(':')
        && !word.contains('=')
        && !name.is_empty()
        && !name.contains('.')
}

/// One command's words ([`command_targets`]), run from `cwd` (moved by a `cd`); `depth` bounds
/// the commands read inside others; `speculative` ([`read_commands`]).
fn command_words(
    words: &[Word],
    cwd: &mut Cwd,
    out: &mut Commands,
    depth: usize,
    speculative: bool,
) {
    if words.is_empty() || depth > 8 {
        return;
    }
    // Runners (`npx`, `pnpm exec`, `cross-env`), their flags (and the values of the ones that
    // take one: `pnpm -C tools`, `npx -p pkg`), variable assignments and the shell's keywords
    // (`then`, `do`) come before the program; a runner's directory flag moves where this
    // command runs.
    let mut here = cwd.clone();
    let mut at = 0;
    // A JavaScript runner (`npx`, `pnpm exec`, `yarn`) runs the program: a package's binary.
    let mut runner = false;
    while let Some(word) = words.get(at) {
        let text = word.text.as_str();
        runner |= matches!(text, "npx" | "pnpm" | "yarn" | "npm" | "bunx" | "dlx");
        let assignment = text.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
        if assignment
            || matches!(
                text,
                "npx"
                    | "pnpm"
                    | "yarn"
                    | "npm"
                    | "bunx"
                    | "exec"
                    | "dlx"
                    | "run"
                    | "run-script"
                    | "cross-env"
                    | "env"
                    | "time"
                    | "nice"
                    | "nohup"
                    | "sudo"
                    | "xvfb-run"
                    | "command"
                    | "builtin"
                    | "if"
                    | "then"
                    | "else"
                    | "elif"
                    | "do"
                    | "while"
                    | "until"
                    | "!"
                    | "{"
                    | "--"
            )
        {
            at += 1;
        } else if let Some(flag) = text.strip_prefix('-') {
            let (name, value) = match flag.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (flag, None),
            };
            let takes = matches!(
                name,
                "C" | "-dir"
                    | "-cwd"
                    | "-prefix"
                    | "-filter"
                    | "F"
                    | "-package"
                    | "p"
                    | "-workspace"
                    | "w"
            );
            if matches!(name, "C" | "-dir" | "-cwd" | "-prefix") {
                here = match value {
                    Some(value) => here.moved(Some(&Word {
                        text: value.to_owned(),
                        dynamic: word.dynamic,
                        split: false,
                    })),
                    None => here.moved(words.get(at + 1)),
                };
            }
            at += if takes && value.is_none() { 2 } else { 1 };
        } else {
            break;
        }
    }
    let Some(first) = words.get(at) else {
        return;
    };
    let program = program_name(&first.text);
    let rest = &words[at + 1..];
    // Only a JavaScript tool's command is known to run in a speculative text.
    let strict = !speculative || NESTED_STARTS.contains(&program);
    // The files a redirection or `tee` writes: from a heredoc's body or `echo`'s and `printf`'s
    // words (read as commands below), the text the walk reads; from anything else, not.
    let transparent =
        words.iter().any(|word| word.text == "<<") || matches!(program, "echo" | "printf");
    let mut tee = false;
    let mut redirected = false;
    for (index, word) in words.iter().enumerate() {
        let target = if word.text.ends_with('>')
            && word.text.trim_start_matches(['1', '2', '&']).len() <= 2
        {
            words.get(index + 1)
        } else if tee && !word.text.starts_with('-') {
            Some(word)
        } else {
            None
        };
        tee |= word.text == "tee";
        let glued = word
            .text
            .strip_prefix(">>")
            .or_else(|| word.text.strip_prefix('>'))
            .filter(|glued| !glued.is_empty() && !word.dynamic);
        let written = target
            .filter(|target| !target.dynamic)
            .and_then(|target| cwd.join(&target.text))
            .into_iter()
            .chain(glued.and_then(|glued| cwd.join(glued)));
        for written in written {
            redirected = true;
            if transparent {
                out.written.push(written);
            } else {
                out.written_opaque.push(written);
            }
        }
    }
    // What `echo` and `printf` write to a file is its words (`echo npx jest -c x > run.sh`):
    // read as a command, speculative (review 9 R3).
    if redirected && matches!(program, "echo" | "printf") {
        let mut text = String::new();
        let mut skip = false;
        for word in rest {
            if std::mem::take(&mut skip) {
                continue;
            }
            if word.text.starts_with(['>', '1', '2', '&']) && word.text.contains('>') {
                skip = word.text.ends_with('>');
                continue;
            }
            text.push_str(&word.text);
            text.push(' ');
        }
        read_commands(&text, &mut here.clone(), out, depth + 1, true);
    }
    // A redirection with no program (`X=1 >> "$GITHUB_ENV"`).
    if program.starts_with(['>', '<']) {
        return;
    }
    match program {
        "cd" => {
            *cwd = here.moved(rest.first());
            if let Cwd::Known(directory) = &*cwd
                && !directory.is_empty()
            {
                out.directories.push(directory.clone());
            }
            return;
        }
        "pushd" => {
            *cwd = here.moved(rest.first());
            return;
        }
        // A shell: its `-c` command, read as a command (in a subshell); or the script it runs
        // (by its path, or on its input: `sh < x.sh`), or (a Jenkinsfile's `sh 'npx jest …'`)
        // a command written as its one argument. The words after a script are its arguments,
        // read as the command's flags (`sh scripts/jest.sh --config x` passes them on, review 9
        // R1). A shell with neither reads its commands from its input (`cat x.sh | sh`): unknown
        // (review 9 O4).
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "source" | "." => {
            let mut command = false;
            let mut options = true;
            let mut skip = false;
            let mut index = 0;
            while let Some(word) = rest.get(index) {
                index += 1;
                let text = word.text.as_str();
                if std::mem::take(&mut skip) {
                    continue;
                }
                if options && (text.starts_with('-') || text.starts_with('+')) {
                    if text == "--" || text == "-" {
                        options = false;
                        continue;
                    }
                    if text.starts_with("--") {
                        continue;
                    }
                    // `-o pipefail`: the option's name is the next word.
                    skip = text.ends_with('o');
                    command |= text.starts_with('-') && text.contains('c');
                    // `-s`: the commands come on its input.
                    if text.starts_with('-') && text.contains('s') && !command {
                        break;
                    }
                    continue;
                }
                options = false;
                // Its input: a file (`< x.sh`, `<x.sh`), a heredoc (its body read as commands
                // already), a here-string (the next word, a command).
                if text == "<" || (text.starts_with('<') && !text.starts_with("<<")) {
                    let file = if text == "<" {
                        index += 1;
                        rest.get(index - 1).cloned()
                    } else {
                        Some(Word {
                            text: text[1..].to_owned(),
                            ..word.clone()
                        })
                    };
                    take_script(file.as_ref(), &here, out, speculative, strict);
                    return;
                }
                if text == "<<" {
                    return;
                }
                if text == "<<<" {
                    if let Some(input) = rest.get(index) {
                        read_commands(&input.text, &mut here.clone(), out, depth + 1, speculative);
                    }
                    return;
                }
                // An output redirection (and its file): not the script.
                if text.starts_with(['>', '1', '2', '&']) && text.contains('>') {
                    skip = text.ends_with('>');
                    continue;
                }
                if command || text.contains(char::is_whitespace) {
                    read_commands(text, &mut here.clone(), out, depth + 1, speculative);
                    return;
                }
                take_script(Some(word), &here, out, speculative, strict);
                scan_flags("", &rest[index..], &here, out, strict);
                return;
            }
            // No script and no command: its input is the script.
            if !speculative {
                out.unknown = true;
            }
            return;
        }
        "make" | "gmake" | "$(MAKE)" | "${MAKE}" => {
            let mut make = Make {
                speculative,
                ..Make::default()
            };
            let mut directory = here.clone();
            let mut index = 0;
            while let Some(word) = rest.get(index) {
                index += 1;
                let text = word.text.as_str();
                let (flag, value) = match text.split_once('=') {
                    Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
                    _ => (text, None),
                };
                match flag {
                    "-C" | "--directory" => {
                        let value = match value {
                            Some(value) => Some(Word {
                                text: value.to_owned(),
                                dynamic: word.dynamic,
                                split: false,
                            }),
                            None => {
                                index += 1;
                                rest.get(index - 1).cloned()
                            }
                        };
                        directory = directory.moved(value.as_ref());
                    }
                    "-f" | "--file" | "--makefile" => {
                        let value = match value {
                            Some(value) => Some(Word {
                                text: value.to_owned(),
                                dynamic: word.dynamic,
                                split: false,
                            }),
                            None => {
                                index += 1;
                                rest.get(index - 1).cloned()
                            }
                        };
                        match value {
                            Some(value) if !value.dynamic => make.file = Some(value.text),
                            _ => out.unknown |= strict,
                        }
                    }
                    // A count after `-j`, `-l` (optional); a file after `-o`, `-W`, `-I`.
                    "-j" | "-l" => {
                        if rest
                            .get(index)
                            .is_some_and(|next| next.text.parse::<f64>().is_ok())
                        {
                            index += 1;
                        }
                    }
                    "-o" | "-W" | "-I" => index += 1,
                    _ if text.starts_with('-') || text.contains('=') => {}
                    _ if word.dynamic => out.unknown |= strict,
                    _ => make.targets.push(text.to_owned()),
                }
            }
            match directory {
                Cwd::Known(directory) => {
                    make.directory = directory;
                    out.makes.push(make);
                }
                Cwd::Unknown => out.unknown |= strict,
            }
            return;
        }
        // Runners of other commands, each given quoted: every argument holding a space is one.
        "concurrently" | "start-server-and-test" | "start-test" | "server-test" => {
            for word in rest.iter().filter(|word| word.text.contains(' ')) {
                read_commands(&word.text, &mut here.clone(), out, depth + 1, speculative);
            }
            return;
        }
        // Runners of the package's scripts by name: each script is read as the manifest's.
        "npm-run-all" | "npm-run-all2" | "run-p" | "run-s" => return,
        _ => {}
    }
    // Any other program handed a quoted word holding white space may run it as a command
    // (`nodemon --exec "jest -c x"`, `cross-env-shell "…"`, `firebase emulators:exec "…"`,
    // `echo "…" > run.sh`, Jenkins' `bat '…'`): read as one, speculative (review 9 R2, R3, O1).
    for word in rest
        .iter()
        .filter(|word| word.text.contains(char::is_whitespace))
    {
        read_commands(&word.text, &mut here.clone(), out, depth + 1, true);
    }
    if first.dynamic {
        // A program a variable names: what it is, and so its flags, are not known.
        if strict
            && rest.iter().any(|word| {
                word.text.starts_with("--config")
                    || word.text == "-c"
                    || word.text.starts_with("--preset")
                    || word.text.starts_with("--project")
                    || word.text.starts_with("--tsconfig")
            })
        {
            out.unknown = true;
        }
        return;
    }
    // A command given as one word (`npx -c 'jest -c x'`): read as one.
    if first.text.contains(char::is_whitespace) {
        read_commands(&first.text, &mut here.clone(), out, depth + 1, speculative);
        return;
    }
    if script_path(&first.text) {
        take_script(Some(first), &here, out, speculative, strict);
        scan_flags("", rest, &here, out, strict);
        return;
    }
    if maybe_script_path(&first.text) {
        if let Some(path) = here.join(&first.text) {
            out.maybe_scripts.push(path);
        }
        scan_flags("", rest, &here, out, strict);
        return;
    }
    // An inert tool's own config ([`INERT_PREFIXES`]: `eslint -c …`). Only the program counts:
    // a file named after one (`vite --config release.config.mjs`) is read in full (review 4).
    if INERT_PREFIXES.contains(&program) {
        return;
    }
    // A program that builds no JavaScript module ([`OTHER_PROGRAMS`]): its own flags are not
    // a config's, but a JavaScript tool a container runs is read (`docker run … node:22 npx
    // jest -c x`, review 8 B6).
    if OTHER_PROGRAMS.contains(&program) {
        if CONTAINERS.contains(&program)
            && let Some(start) = rest
                .iter()
                .position(|word| !word.dynamic && NESTED_STARTS.contains(&program_name(&word.text)))
        {
            let mut inner = here.clone();
            command_words(&rest[start..], &mut inner, out, depth + 1, speculative);
        }
        return;
    }
    // An argument a variable may split into flags (`npx jest $ARGS`, `"$@"` in a script its
    // caller hands `--config x`): what the tool is handed is not known (review 9 O3, R1).
    // Only a JavaScript tool's (one the walk knows, one a runner runs, any program of a
    // `package.json`'s scripts); a runtime's words up to its script (the rest are the script's
    // arguments, which its code reads); a redirection's file is no argument.
    let javascript = NESTED_STARTS.contains(&program) || runner || out.package_scripts;
    let runtime = matches!(
        program,
        "node" | "tsx" | "ts-node" | "bun" | "deno" | "vite-node" | "nodemon"
    );
    let own = if runtime {
        rest.iter()
            .position(|word| !word.text.starts_with('-') && !word.split)
            .unwrap_or(rest.len())
    } else {
        rest.len()
    };
    let argument = |index: usize| index == 0 || !rest[index - 1].text.ends_with(['>', '<']);
    if strict
        && javascript
        && !SPLIT_SAFE.contains(&program)
        && rest[..own]
            .iter()
            .enumerate()
            .any(|(index, word)| word.split && argument(index))
    {
        out.unknown = true;
    }
    scan_flags(program, words, &here, out, strict);
}

/// A shell script a command runs (`word`, by its path): one found nowhere opens the world;
/// named by a speculative text ([`read_commands`]), one is read when found. A variable in its
/// path makes it unknown (`strict`).
fn take_script(
    word: Option<&Word>,
    here: &Cwd,
    out: &mut Commands,
    speculative: bool,
    strict: bool,
) {
    match word {
        Some(word) if !word.dynamic => match here.join(&word.text) {
            Some(path) if speculative => out.maybe_scripts.push(path),
            Some(path) => out.scripts.push(path),
            None => out.unknown |= strict,
        },
        _ => out.unknown |= strict,
    }
}

/// The flags of a command (`words`, run from `here`) of `program` (`""`: a script, whose
/// flags may be any tool's) that hand a tool a config, a preload or a TypeScript config
/// ([`Commands`]). Not `strict` (a speculative text's program the walk does not know to run): a
/// value it cannot work out is passed over.
fn scan_flags(program: &str, words: &[Word], here: &Cwd, out: &mut Commands, strict: bool) {
    // A runtime's preload flags; a TypeScript compiler's project flag.
    let runtime = matches!(
        program,
        "node" | "tsx" | "ts-node" | "bun" | "vite-node" | "nodemon"
    );
    let compiler = matches!(
        program,
        "tsc"
            | "vue-tsc"
            | "tsc-alias"
            | "tsc-watch"
            | "ttsc"
            | "tspc"
            | "tsgo"
            | "ts-node"
            | "tsx"
    );
    #[derive(Clone, Copy, PartialEq)]
    enum Flag {
        Config,
        Preload,
        Preset,
        Projects,
        Tsconfig,
        Project,
        Resolution,
    }
    let flag = |word: &str| match word {
        // Node's `-c` checks a script's syntax.
        "--config" | "-c" | "--config-dir" if program != "node" => Some(Flag::Config),
        "--require" | "-r" | "--import" | "--loader" | "--experimental-loader" if runtime => {
            Some(Flag::Preload)
        }
        "--preset" => Some(Flag::Preset),
        "--projects" => Some(Flag::Projects),
        "--tsconfig" => Some(Flag::Tsconfig),
        "--project" => Some(Flag::Project),
        "-p" if compiler => Some(Flag::Tsconfig),
        "-P" if program == "ts-node" => Some(Flag::Tsconfig),
        "--moduleNameMapper"
        | "--modulePaths"
        | "--moduleDirectories"
        | "--resolver"
        | "--transform" => Some(Flag::Resolution),
        _ => None,
    };
    let mut take = |flag: Flag, value: Option<&Word>| {
        if flag == Flag::Resolution {
            out.inline |= strict;
            return;
        }
        let Some(value) = value else {
            return;
        };
        let text = value.text.as_str();
        if text.is_empty() || text.starts_with('-') {
            return;
        }
        let path_like = text.starts_with('.') || text.starts_with('/') || text.contains('/');
        match flag {
            // A package (`-r dotenv/config`, `--import tsx`): an installed package's code.
            Flag::Preload
                if !value.dynamic
                    && !text.starts_with('.')
                    && !text.starts_with('/')
                    && !CODE_SUFFIXES.iter().any(|suffix| text.ends_with(suffix)) =>
            {
                return;
            }
            // Another tool's project by its name (`playwright test --project chromium`).
            Flag::Project
                if !value.dynamic
                    && !compiler
                    && !path_like
                    && !text.ends_with(".json")
                    && text != "." =>
            {
                return;
            }
            Flag::Config if text.starts_with('{') => {
                out.inline |= strict;
                return;
            }
            Flag::Preset if !value.dynamic && !preset_is_path(text) => {
                out.presets.push(text.to_owned());
                return;
            }
            _ => {}
        }
        let written = if value.dynamic { None } else { here.join(text) };
        let Some(written) = written else {
            out.unknown |= strict;
            return;
        };
        match flag {
            Flag::Tsconfig | Flag::Project => out.tsconfigs.push(written),
            _ => out.configs.push(written),
        }
    };
    let mut index = 0;
    while let Some(word) = words.get(index) {
        index += 1;
        if let Some(found) = flag(&word.text) {
            if found == Flag::Resolution {
                take(found, None);
                continue;
            }
            take(found, words.get(index));
            index += 1;
        } else if let Some((name, value)) = word.text.split_once('=')
            && let Some(found) = flag(name)
        {
            take(
                found,
                Some(&Word {
                    text: value.to_owned(),
                    dynamic: word.dynamic,
                    split: false,
                }),
            );
        }
    }
}

/// The suffixes of code files a runtime may preload.
const CODE_SUFFIXES: [&str; 8] = [".js", ".mjs", ".cjs", ".ts", ".mts", ".cts", ".jsx", ".tsx"];

/// What a shell script (`text`) the repository's commands run hands its tools ([`Commands`]),
/// as written from where it runs (its caller's directory); `None` (open) when it mentions
/// Babel (detected, never modelled).
pub(crate) fn script_read(text: &str) -> Option<Commands> {
    if mentions_babel(text) {
        return None;
    }
    let mut commands = Commands::default();
    command_targets(text, &mut commands);
    Some(commands)
}

/// A Makefile's rules, read for the recipes a `make` run executes ([`Makefile::recipes`]).
#[derive(Default, Debug)]
pub(crate) struct Makefile {
    /// Each rule: its targets, prerequisites and recipe lines, in order.
    rules: Vec<(Vec<String>, Vec<String>, Vec<String>)>,
    /// Each `include`, `-include` or `sinclude` line: the number of rules before it, and the
    /// files it names, as written (review 9 O2).
    includes: Vec<(usize, Vec<String>)>,
}

impl Makefile {
    /// A Makefile's `text` read (lines continued by `\`): a line `targets: prerequisites` (no
    /// variable assignment) starts a rule, a line starting with a tab (or the part after a `;`
    /// on the rule's line) is a line of its recipe. `None` (open) when it mentions Babel.
    pub(crate) fn read(text: &str) -> Option<Makefile> {
        if mentions_babel(text) {
            return None;
        }
        let mut makefile = Makefile::default();
        let mut joined = String::new();
        let mut lines: Vec<String> = Vec::new();
        for line in text.lines() {
            solid_kernel::work::tick();
            match line.strip_suffix('\\') {
                Some(continued) => {
                    joined.push_str(continued);
                    joined.push(' ');
                }
                None => {
                    joined.push_str(line);
                    lines.push(std::mem::take(&mut joined));
                }
            }
        }
        if !joined.is_empty() {
            lines.push(joined);
        }
        for line in lines {
            solid_kernel::work::tick();
            if let Some(recipe) = line.strip_prefix('\t') {
                if let Some(rule) = makefile.rules.last_mut() {
                    rule.2.push(recipe.to_owned());
                }
                continue;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let mut words = trimmed.split_whitespace();
            if matches!(words.next(), Some("include" | "-include" | "sinclude")) {
                let files: Vec<String> = words
                    .take_while(|word| !word.starts_with('#'))
                    .map(str::to_owned)
                    .collect();
                makefile.includes.push((makefile.rules.len(), files));
                continue;
            }
            let Some((targets, rest)) = trimmed.split_once(':') else {
                continue;
            };
            if targets.contains('=') || rest.starts_with('=') || rest.starts_with(":=") {
                continue;
            }
            let rest = rest.strip_prefix(':').unwrap_or(rest);
            let (prerequisites, recipe) = match rest.split_once(';') {
                Some((prerequisites, recipe)) => (prerequisites, Some(recipe)),
                None => (rest, None),
            };
            makefile.rules.push((
                targets.split_whitespace().map(str::to_owned).collect(),
                prerequisites
                    .split_whitespace()
                    .filter(|word| *word != "|")
                    .map(str::to_owned)
                    .collect(),
                recipe.into_iter().map(str::to_owned).collect(),
            ));
        }
        Some(makefile)
    }

    /// The files its `include` lines name, as written ([`Makefile::includes`]).
    pub(crate) fn included(&self) -> impl Iterator<Item = &str> {
        self.includes
            .iter()
            .flat_map(|(_, files)| files.iter().map(String::as_str))
    }

    /// This Makefile with each `include` line's files' rules (`included`, in the order of
    /// [`Makefile::included`], each with its own includes spliced already) where the line is,
    /// as `make` reads them.
    pub(crate) fn spliced(&self, included: &[std::sync::Arc<Makefile>]) -> Makefile {
        let mut rules = Vec::new();
        let mut files = included.iter();
        let mut next = 0;
        for (at, named) in &self.includes {
            rules.extend(self.rules[next..*at].iter().cloned());
            next = *at;
            for _ in named {
                if let Some(file) = files.next() {
                    rules.extend(file.rules.iter().cloned());
                }
            }
        }
        rules.extend(self.rules[next..].iter().cloned());
        Makefile {
            rules,
            includes: Vec::new(),
        }
    }

    /// The recipe lines a run asking for `targets` executes (none asked: the first rule's
    /// target not starting with `.` and holding no `%`), each target's prerequisites' first,
    /// once; `None` (open) when an asked target has no rule (a pattern rule's, an included
    /// file's, a variable's).
    pub(crate) fn recipes(&self, targets: &[String]) -> Option<Vec<String>> {
        let goal;
        let targets = if targets.is_empty() {
            goal = self
                .rules
                .iter()
                .flat_map(|(targets, _, _)| targets)
                .find(|target| !target.starts_with('.') && !target.contains('%'))?
                .clone();
            std::slice::from_ref(&goal)
        } else {
            targets
        };
        let mut out = Vec::new();
        let mut seen: FxHashSet<&str> = FxHashSet::default();
        let mut stack: Vec<(&str, bool)> = targets
            .iter()
            .rev()
            .map(|target| (target.as_str(), true))
            .collect();
        while let Some((target, asked)) = stack.pop() {
            solid_kernel::work::tick();
            if !seen.insert(target) {
                continue;
            }
            let rules: Vec<_> = self
                .rules
                .iter()
                .filter(|(targets, _, _)| targets.iter().any(|name| name == target))
                .collect();
            if rules.is_empty() {
                // A prerequisite with no rule is a file; an asked target with none is made by a
                // rule the walk does not read.
                if asked {
                    return None;
                }
                continue;
            }
            for (_, prerequisites, recipe) in rules {
                out.extend(recipe.iter().map(|line| {
                    line.trim_start()
                        .trim_start_matches(['@', '-', '+'])
                        .to_owned()
                }));
                stack.extend(
                    prerequisites
                        .iter()
                        .rev()
                        .map(|prerequisite| (prerequisite.as_str(), false)),
                );
            }
        }
        Some(out)
    }
}

/// What a CI service's config (`.gitlab-ci.yml`, `.travis.yml`, a GitHub, Gitea or Forgejo
/// workflow or action, a Jenkinsfile, …: `foreign_props::ci_file`) hands the tools its jobs run
/// ([`ci_read`]).
#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct CiRead {
    /// What its commands hand their tools, as written (from the repository's root, or a
    /// directory of [`CiRead::directories`]).
    pub(crate) commands: Commands,
    /// The directories its jobs change to (`cd X`, `working-directory: X`), as written from the
    /// root: a command's path may be written from one.
    pub(crate) directories: Vec<String>,
    /// The YAML files it may include (GitLab's `include: local:`, Travis's `import:`: any
    /// scalar naming a `.yml` or `.yaml` file, but a URL), as written from the root: each is
    /// read as a CI config too.
    pub(crate) includes: Vec<String>,
}

/// A YAML scalar as written on one line (`rest`): a double-quoted one with its escapes decoded,
/// a single-quoted one with `''` as `'`; a plain one as written.
fn yaml_scalar(rest: &str) -> std::borrow::Cow<'_, str> {
    if rest.len() >= 2 && rest.starts_with('"') && rest.ends_with('"') {
        let inner = &rest[1..rest.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {}
            }
        }
        return std::borrow::Cow::Owned(out);
    }
    if rest.len() >= 2 && rest.starts_with('\'') && rest.ends_with('\'') {
        return std::borrow::Cow::Owned(rest[1..rest.len() - 1].replace("''", "'"));
    }
    std::borrow::Cow::Borrowed(rest)
}

/// A CI config (`text`) read line by line, as YAML scalars (a job's `script:` item, a `run: |`
/// block's line, a quoted string) or a Jenkinsfile's lines (`sh 'npx jest …'`): every command
/// line is read as a `package.json` script is ([`command_targets`]), a line ending in `\` or in
/// a flag that takes a value continued by the next. `None` (open) when it mentions Babel
/// (detected, never modelled) or includes files by a glob (`include: 'ci/*.yml'`), which the
/// walk does not expand. A job directory the walk cannot work out (`working-directory: ${{
/// matrix.dir }}`, `cd "$APP_DIR"`) makes every file its commands name unknown (review 8 B5).
pub(crate) fn ci_read(text: &str) -> Option<CiRead> {
    if mentions_babel(text) {
        return None;
    }
    let mut read = CiRead::default();
    let mut unknown_directory = false;
    let mut last_named = false;
    // The indentation of a key that never holds a command whose value is a block below it
    // (`description: >`): the lines indented further are its text.
    let mut prose: Option<usize> = None;
    // The key of the last line holding a key and no value (a block's), and its indentation: a
    // list item under `include:` is an include.
    let mut block: (usize, String) = (0, String::new());
    let mut pending = String::new();
    // The heredocs a command line opened: the lines below, up to each one's delimiter, are its
    // body, read speculatively (an apostrophe there is no quote, review 9 O4).
    let mut heredocs: Vec<Heredoc> = Vec::new();
    for line in text.lines() {
        solid_kernel::work::tick();
        let indent = line.len() - line.trim_start().len();
        if let Some(at) = prose {
            if line.trim().is_empty() || indent > at {
                continue;
            }
            prose = None;
        }
        if let Some(open) = heredocs.first() {
            let body = line.trim();
            if body == open.delimiter {
                heredocs.remove(0);
            } else {
                read_commands(
                    body,
                    &mut Cwd::Known(String::new()),
                    &mut read.commands,
                    0,
                    true,
                );
            }
            continue;
        }
        let mut rest = line.trim();
        let item = rest.starts_with("- ") || rest == "-";
        if item {
            rest = rest[1..].trim_start();
        }
        // `key: value` (a key with no space, a `:` then a space or the end): the value.
        let mut key = "";
        if let Some((name, value)) = rest.split_once(':')
            && !name.is_empty()
            && !name.contains(char::is_whitespace)
            && !name.starts_with(['"', '\'', '{', '['])
            && (value.is_empty() || value.starts_with(char::is_whitespace))
        {
            key = name;
            rest = value.trim();
            if rest.is_empty() {
                block = (indent, name.to_owned());
            }
        }
        if !item && key.is_empty() && indent <= block.0 {
            block = (indent, String::new());
        }
        // A block scalar's indicator (`|`, `>-`, `|2`) starts a value on the lines below.
        let block_scalar = rest.starts_with(['|', '>'])
            && rest[1..]
                .chars()
                .all(|c| matches!(c, '-' | '+') || c.is_ascii_digit());
        let scalar = yaml_scalar(if block_scalar { "" } else { rest });
        let value = scalar.trim();
        let included = matches!(key, "local" | "include" | "import")
            || (item && key.is_empty() && indent > block.0 && block.1 == "include");
        if (value.ends_with(".yml") || value.ends_with(".yaml")) && !value.contains("://") {
            if included && value.contains('*') {
                return None;
            }
            if !value.contains('*') && !value.contains('$') {
                read.includes.push(value.trim_start_matches('/').to_owned());
            }
        }
        if matches!(key, "working-directory" | "working_directory") && !value.is_empty() {
            if value.contains('$') {
                // A step's key may come after its `run:`: the step's command (the last one
                // read) counts as after it.
                unknown_directory = true;
                read.commands.unknown |= last_named;
            } else {
                read.directories.push(value.to_owned());
            }
        }
        // A key that never holds a command (an action's reference, a name, a path, a
        // condition): its value is no command line.
        if NOT_COMMANDS.contains(&key) && pending.is_empty() {
            if block_scalar {
                prose = Some(indent);
            }
            continue;
        }
        // The command line, joined with the ones it continues.
        if !pending.is_empty() {
            pending.push(' ');
        }
        pending.push_str(value.trim_end_matches('\\'));
        let last = value.split_whitespace().next_back().unwrap_or("");
        if value.ends_with('\\')
            || matches!(
                last,
                "--config"
                    | "-c"
                    | "--config-dir"
                    | "--preset"
                    | "--projects"
                    | "--project"
                    | "--tsconfig"
                    | "-p"
                    | "-P"
                    | "--require"
                    | "-r"
                    | "--import"
                    | "--loader"
                    | "--experimental-loader"
            )
        {
            continue;
        }
        let command = std::mem::take(&mut pending);
        let opened;
        (last_named, opened) = ci_command(&command, &mut read, &mut unknown_directory);
        heredocs.extend(opened);
    }
    let command = std::mem::take(&mut pending);
    ci_command(&command, &mut read, &mut unknown_directory);
    Some(read)
}

/// The keys of a CI config whose values are never a command line: an action's or an image's
/// reference (`uses: ./.github/actions/x` names an action, not a script), names, paths,
/// conditions, triggers, versions.
const NOT_COMMANDS: [&str; 31] = [
    "uses",
    "summary",
    "image",
    "name",
    "id",
    "path",
    "paths",
    "paths-ignore",
    "if",
    "runs-on",
    "description",
    "title",
    "key",
    "restore-keys",
    "url",
    "environment",
    "branches",
    "branches-ignore",
    "tags",
    "types",
    "cron",
    "shell",
    "timeout-minutes",
    "node-version",
    "node-version-file",
    "cache",
    "cache-dependency-path",
    "group",
    "label",
    "labels",
    "version",
];

/// How many files `commands` name ([`Commands::configs`], `tsconfigs`, `scripts`, `makes`).
fn named_count(commands: &Commands) -> usize {
    commands.configs.len()
        + commands.tsconfigs.len()
        + commands.scripts.len()
        + commands.maybe_scripts.len()
        + commands.makes.len()
}

/// One CI command line read into `read` ([`ci_read`]): the directories its `cd`s change to are
/// directories a later line's paths may be written from; a `cd` to an unknown directory makes
/// them unknown. Whether it names a file, and the heredocs it opens (their bodies are the lines
/// below).
fn ci_command(
    command: &str,
    read: &mut CiRead,
    unknown_directory: &mut bool,
) -> (bool, Vec<Heredoc>) {
    let before = read.commands.directories.len();
    let named = named_count(&read.commands);
    let mut cwd = Cwd::Known(String::new());
    let heredocs = read_commands(command, &mut cwd, &mut read.commands, 0, false);
    let names = named_count(&read.commands) > named;
    // A file named after a job moved to a directory the walk cannot work out may be anywhere.
    if *unknown_directory && names {
        read.commands.unknown = true;
    }
    if matches!(cwd, Cwd::Unknown) {
        *unknown_directory = true;
    }
    read.directories
        .extend(read.commands.directories.drain(before..));
    (names, heredocs)
}

/// The alias keys and path patterns a manifest declares: `compilerOptions.paths` (a
/// `tsconfig*.json` or `jsconfig*.json`, comments and trailing commas allowed), `imports` (a
/// `package.json`'s subpath imports, `deno.json`, an import map). A text that does not parse
/// declares none.
pub(crate) fn manifest_aliases(name: &str, text: &str) -> Vec<String> {
    let Some(value) = parse_jsonc(text) else {
        return Vec::new();
    };
    let map = if name.starts_with("tsconfig") || name.starts_with("jsconfig") {
        value
            .get("compilerOptions")
            .and_then(|options| options.get("paths"))
    } else {
        value.get("imports")
    };
    map.and_then(serde_json::Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

/// What a `tsconfig*.json` or `jsconfig*.json` (`text`) extends, as written (a string or an
/// array of them): each is read too, its `paths` keys aliases ([`manifest_aliases`]).
pub(crate) fn tsconfig_extends(text: &str) -> Vec<String> {
    let Some(value) = parse_jsonc(text) else {
        return Vec::new();
    };
    match value.get("extends") {
        Some(serde_json::Value::String(extended)) => vec![extended.clone()],
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether a code file importing `specifier` drives a bundler ([`BUNDLERS`]): its aliases are
/// read and its text watched as a config's, and so are the files it imports.
pub(crate) fn is_bundler(specifier: &str) -> bool {
    BUNDLERS.contains(&specifier)
}

/// JSON with comments and trailing commas (TypeScript's configs, `deno.jsonc`), parsed.
pub(crate) fn parse_jsonc(text: &str) -> Option<serde_json::Value> {
    if let Ok(value) = serde_json::from_str(text) {
        return Some(value);
    }
    // Comments out, strings kept.
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut string = false;
    while let Some(c) = chars.next() {
        solid_kernel::work::tick();
        if string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                string = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for next in chars.by_ref() {
                    if next == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut previous = ' ';
                for next in chars.by_ref() {
                    if previous == '*' && next == '/' {
                        break;
                    }
                    previous = next;
                }
            }
            _ => out.push(c),
        }
    }
    // Trailing commas out: a `,` before `}` or `]` (whitespace between), outside strings.
    let chars: Vec<char> = out.chars().collect();
    let mut cleaned = String::with_capacity(out.len());
    let mut string = false;
    let mut escaped = false;
    for (at, &c) in chars.iter().enumerate() {
        solid_kernel::work::tick();
        if string {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => string = false,
                _ => {}
            }
            cleaned.push(c);
            continue;
        }
        if c == '"' {
            string = true;
        }
        if c == ','
            && chars[at + 1..]
                .iter()
                .find(|next| !next.is_whitespace())
                .is_some_and(|next| matches!(next, '}' | ']'))
        {
            continue;
        }
        cleaned.push(c);
    }
    serde_json::from_str(&cleaned).ok()
}

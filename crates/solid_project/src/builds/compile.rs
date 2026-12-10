//! What a Vite config proves of how Solid's plugin compiles the app's modules (the host render
//! configuration `solid_semantic::host::RenderConfig`, H1): the options the Vite plugin hands its
//! own compiles, which a project host (`solid-check`, the language server) otherwise does not
//! know. Read as written, never run, and only where the config says so in literals. Every
//! refusal below leaves each option unknown, never a default.
//!
//! # What is read
//!
//! The config Vite reads at the project's root ([`super::VITE_CONFIG_NAMES`]: exactly one of
//! them there), and only where it is the one config that compiles the project's modules
//! ([`root_compile`]):
//!
//! - the project lies in one repository: a `.git` directory at the root or above it, with no
//!   other above that one (a `.git` file, a submodule's or a worktree's, or a repository nested
//!   in another, or none at all: the walk below would stop short of what may compile its
//!   modules);
//! - no other config of Vite or Vitest anywhere in that repository, nor in any directory above
//!   the root ([`sole_vite_app`]): a second app may compile the same modules with other
//!   options; and no code file in it but the root's configs names Vite (an import of `vite`,
//!   `@solidjs/vite-plugin`, `vite-plugin-*`, `@storybook/solid-vite`, …: a programmatic
//!   build, `build({ configFile: false, plugins: [solid({ ssr: true })] })`, or a tool's
//!   config, compiles with options of its own; [`names_vite`]) or another compiler of Solid's
//!   JSX ([`names_solid_compiler`]: `unplugin-solid`, Babel's preset or a Babel runner, Vinxi,
//!   Astro's or Farm's plugin); no Babel configuration (`.babelrc`, `babel.config.js`, a
//!   manifest's `babel`), no script of any package there running `vite` with another config,
//!   root or mode, and no link to a directory, a config, a manifest or code (which the walk does
//!   not follow): the workspace's refusals ([`RepositoryFiles`], #338);
//! - the root, nor any directory above it, is no workspace's (`pnpm-workspace.yaml`,
//!   `lerna.json`, `nx.json`, `turbo.json`, `rush.json`, a `package.json` with `workspaces`):
//!   another package's app may compile this one's sources;
//! - no other file of a config's name at the root (`vite.ssr.config.ts`,
//!   `vite.config.prod.ts`), and no script of the root's `package.json` runs `vite` with
//!   `--config` (`-c`), another root (a positional argument) or a `--mode` (`-m`; the plugin
//!   compiles `mode: "test"` without hydration): the build may read another;
//! - the `@solidjs/vite-plugin` Node resolves from the root (its `package.json` in a
//!   `node_modules` at the root or above it, and no Yarn Plug'n'Play loader, `.pnp.cjs` or
//!   `.pnp.js`, there: Node would resolve from Yarn's cache) is that package, at a release of
//!   [`READ_VERSION`] (`3.0.<n>`, no prerelease):
//!   the one whose `getSolidOptions` and server-function pass this reading follows
//!   (`crates/solid_equiv/tests/host_attestation.rs` runs it).
//!
//! The config's default export is an object literal, alone or as the one argument of
//! `defineConfig` from `vite` ([`super::config_object`]), with no `__proto__` key (inherited
//! options are read by the plugin, not here) and no `mode` (Vitest's test posture is
//! `mode === "test"`). Its `plugins` is an array literal of calls, each of a factory imported
//! from a package of [`super::KNOWN_PLUGINS`] (any other plugin may compile the JSX itself, or
//! hand Solid's plugin other code), one of them the default export of `@solidjs/vite-plugin`
//! (and no other of [`super::SOLID_PLUGINS`]), called with no argument or one object literal of
//! `name: value` properties with a static name (no spread, no method, no accessor, no
//! `__proto__`), every name one of [`PLUGIN_OPTIONS`]; its `solid` object, when there, likewise
//! with names of [`COMPILER_OPTIONS`], and its `serverFunctions`, `true`, `false` or likewise
//! with names of [`SERVER_FUNCTION_OPTIONS`]. Any other key may change which modules Solid
//! compiles, which compiler, or what the rules read of its output (`include`, `extensions`,
//! `compiler`, `requireImportSource`, `moduleName`, `components`, …): anything else attests
//! nothing.
//!
//! # Workspaces
//!
//! Where the root lies in a workspace (so no root config is read above), each app package's
//! own config attests its own modules ([`workspace_compiles`]), only where every config that may
//! compile them says the same:
//!
//! - the root lies in one repository ([`repository`]), no directory above that one holds a
//!   config of Vite's or Vitest's or is a workspace's root (its packages lie outside the
//!   walk), no Babel configuration (`.babelrc`, `babel.config.js`, a manifest's `babel`) and
//!   no link to a directory, a config, a manifest or code (which the walk does not follow)
//!   sits in it;
//! - every config of Vite's in the repository (as the command line walks it: `.gitignore`
//!   respected, hidden directories read, `node_modules` and `.git` skipped), by any name a
//!   command may give it, is read: one per directory, by one of Vite's default names, with the
//!   plugin read installed where Node resolves it from that directory (its `node_modules`,
//!   then each one above it: a workspace's hoisted install, a pnpm link to the store), and
//!   [`compile`] proving it. A config whose one key is `test` (Vitest's alone, no plugin: it
//!   compiles nothing with Solid's plugin) is left out. Vitest's own files (`vitest.config.*`,
//!   `vitest.workspace.*`) compile test modules only, of which nothing is proven here;
//! - no script of any package runs `vite` with another config, root or mode, and no code file
//!   but those configs names Vite ([`names_vite`]: a programmatic build, a tool's config) or
//!   another compiler of Solid's JSX ([`names_solid_compiler`]: a library's `tsdown` with
//!   `unplugin-solid`, Babel's preset, SolidStart 1's Vinxi);
//! - what is proven is what every config read agrees on, field by field ([`meet`]): any
//!   config may compile any package's modules (a relative import out of its package, a
//!   workspace dependency whose `exports` names sources, an alias), so a field two configs
//!   state otherwise (one app `ssr: true`, one not; two markers) is unknown everywhere.
//!   `property_reads_kept` is `false` where a config may drop a property read
//!   ([`may_drop_property_reads`]), so it is never `true` beside one. The server-function pass
//!   is proven only where every config runs it. A test runner's compile is never proven;
//! - a module is attested only where the package that owns it ([`owning_package`]: the nearest
//!   directory above it holding a `package.json`) is an app: it holds the config read, and is
//!   not the workspace's root. A library package (no config of its own) stays unknown, even
//!   where every app agrees: its shipped build is its own (a library's bundler), not an app's.
//!
//! The plugin's version is read from what is installed, never from a lockfile: the lockfile
//! proves an install only where it is the one that ran, which nothing here reads.
//!
//! # What it proves
//!
//! Each option as Solid's plugin passes it to its compiler (`getSolidOptions`: the plugin's
//! own posture, then the `solid` object's fields over it), every value a literal:
//!
//! - **`hydratable`**: the plugin's `ssr` (a boolean literal, `false` when absent) in both
//!   builds, `start` or not; the `solid` object's `hydratable` (a boolean literal) over it.
//! - **`generate`**: the DOM's in the client build and the server's in the server build
//!   ([`OutputMode::Web`]); the `solid` object's `generate` over it (`"dom"`, `"ssr"`,
//!   `"universal"`; unknown for anything else).
//! - **`serverRender`**: `true` when `ssr` is `true` or `start` is `true` or an object literal.
//!   Start mode server-renders even with `ssr: false` (its client mode): the plugin's generated
//!   server entry renders the `Document` shell on the server, and prerenders it at build.
//!   Unknown otherwise (a client app may still load modules on the server).
//! - **`effectWrapper`**: the `solid` object's (a boolean literal); `true` when absent (the
//!   compiler's default `"effect"`, which the plugin leaves in place); unknown for any other
//!   value (`null`, a string, a value not written as a literal), and no default fills that in.
//! - **`staticMarker`**: the `solid` object's, a non-empty string literal (the compiler compares
//!   it, as written, with the trimmed text of the first comment of a run); the compiler's
//!   default (`@static`) when absent: the plugin passes none of its own (`getSolidOptions`
//!   spreads the `solid` object last). Unknown for any other value (a string built at run time,
//!   a variable, `""`), and no default fills that in.
//! - **`builtIns`**: the `solid` object's, an array literal of string literals (no spread, no
//!   hole), the list the compiler uses in place of its own; the compiler's default
//!   (`solid_compile::DEFAULT_BUILT_INS`) when absent. Unknown for any other value.
//!   `crates/solid_equiv/tests/host_attestation.rs` runs both with the plugin.
//! - **`property_reads_kept`** (W5, research D2's premise): `true` where the config names no
//!   option of the production build's optimizer: no key but those of [`ENV_KEYS`] (no
//!   `esbuild`, `oxc`, `environments`, `builder`, …), a `build` of only [`OPTIMIZER_BUILD_KEYS`]
//!   with `minify` absent, a boolean literal, `"oxc"` or `"esbuild"` (both keep a read of
//!   `null`; Vite's default is Oxc's), and bundler options holding only an `input`. Unknown
//!   otherwise (a project host lays `false` over it where the config may opt in:
//!   [`may_drop_property_reads`]).
//! - **The server-function directive**: `serverFunctions: true`, or an object literal naming
//!   no `directive` other than `"use server"`, runs its pass on the modules of its default
//!   filter (`src/**/*.{jsx,tsx,tsrx,ts,js,mjs,cjs}` under the Vite root, which is the config's
//!   directory when the config names no `root`), with `use server`
//!   ([`Compile::server_functions`]). Nothing is said of any other module.
//! - **`vite_env`**: Vite replaces `import.meta.env.SSR` with the environment's own flag, `true`
//!   in the SSR environment (which loads Solid's server entries) and `false` in the client's,
//!   when the config names nothing that may replace a flag or move Solid's resolution in one of
//!   them ([`ENV_KEYS`], [`env_aligned`]), and no alias sends an installed package's name to a
//!   file (a path, or a value not written as a package's name: [`root_compile`] looks for the
//!   package under `node_modules`), so a package imports no module of the project (research
//!   F1's `evaluated`). Never for a test runner's compile.
//!
//! A test runner's compile (Vitest) passes `hydratable: false` whatever `ssr` says:
//! [`Compile::runner`] keeps only what the `solid` object says of it, and nothing at all where
//! Vitest may read another config (a `vitest.*` file at the root, a script running `vitest`
//! with `--config`, `--root`, `--workspace` or `--mode`, or the config's `test` naming
//! `projects` or `workspace`).
//!
//! Vitest compiles the modules a test imports in test mode too: `src/view.jsx` under
//! `ssr: true` is compiled hydratable for the app and not for its tests. Only test-named
//! modules ([`solid_semantic::host::test_module`]) are checked under the runner's posture; every
//! other one under the app's, which each report holds of (the shipped build). The test
//! runner's compile of such a module is one more compile a report of every compile
//! (`OutputMode::Web`'s, `removed-api`'s) does not read. Nor does a report read a test's
//! `vi.mock("./t.js", factory)`: the module importing `t.js` then reads the factory's object
//! (an export it leaves out throws, Vitest's mock proxy), outside the shipped build too.

use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use oxc_ast::ast::{ArrayExpressionElement, Expression, ObjectExpression, ObjectPropertyKind};
use serde_json::Value;
use solid_semantic::host::{Known, OutputMode, RenderConfig};

use super::{
    KNOWN_PLUGINS, Property, SOLID_PLUGINS, VITE_CONFIG_NAMES, config_object, key_name, property,
    string,
};

/// The Solid plugin whose options are read: `@solidjs/vite-plugin`, at [`READ_VERSION`]. Not
/// `vite-plugin-solid`, whose compile posture is not checked here, nor this repository's fork
/// (`@yumemi-thomas/solid-toolchain-vite-plugin`, unpublished at `0.0.0`, whose version pins
/// nothing it compiles).
const READ_PLUGIN: &str = "@solidjs/vite-plugin";

/// The releases of [`READ_PLUGIN`] whose `getSolidOptions` and server-function pass this reading
/// follows (`3.0.<n>`; 3.0.1's, which `crates/solid_equiv/tests/host_attestation.rs` runs).
pub const READ_VERSION: &str = "3.0.";

/// The extensions of the code files [`names_vite`] reads.
const CODE_EXTENSIONS: [&str; 8] = ["js", "mjs", "cjs", "ts", "mts", "cts", "jsx", "tsx"];

/// The plugin's options read, or known to leave its compiles as read: any other refuses.
const PLUGIN_OPTIONS: [&str; 4] = ["ssr", "start", "solid", "serverFunctions"];

/// The compiler's options (the `solid` object) read: any other may change what the rules read
/// of the output (`moduleName`, `dev`, `validate`) or whether Solid compiles a module at all
/// (`requireImportSource`), and refuses.
const COMPILER_OPTIONS: [&str; 5] = [
    "generate",
    "hydratable",
    "effectWrapper",
    "staticMarker",
    "builtIns",
];

/// The server-function pass's options read: any other refuses (`filter` says which modules,
/// `components` adds the server-components compile, `runtime` swaps what it emits).
const SERVER_FUNCTION_OPTIONS: [&str; 1] = ["directive"];

/// The extensions of the server-function pass's default filter.
const SERVER_FUNCTION_EXTENSIONS: [&str; 7] = ["jsx", "tsx", "tsrx", "ts", "js", "mjs", "cjs"];

/// The files that make a directory a workspace's root (or a package manager's, which hands one
/// package's sources to another).
const WORKSPACE_MARKERS: [&str; 5] = [
    "pnpm-workspace.yaml",
    "lerna.json",
    "nx.json",
    "turbo.json",
    "rush.json",
];

/// `vite`'s commands: the first argument, when one of them, names no root.
const VITE_COMMANDS: [&str; 5] = ["dev", "serve", "build", "preview", "optimize"];

/// The config's keys that leave Vite's `import.meta.env.SSR` the flag of the builds that load
/// Solid's server and browser entries (`RenderConfig::vite_env`): any other may replace a flag
/// (`define`, `envPrefix`) or move Solid's resolution in one environment (`ssr`,
/// `environments`, `optimizeDeps`, `worker`, `experimental`, …). `resolve` and `build` are
/// read further ([`env_aligned`]).
const ENV_KEYS: [&str; 15] = [
    "plugins",
    "server",
    "preview",
    "base",
    "publicDir",
    "clearScreen",
    "logLevel",
    "envDir",
    "cacheDir",
    "appType",
    "css",
    "json",
    "test",
    "resolve",
    "build",
];

/// The `build` keys [`env_aligned`] reads past: what is written where, never how a module
/// resolves or is transformed (`rollupOptions` only with its `input`).
const BUILD_ENV_KEYS: [&str; 12] = [
    "ssr",
    "outDir",
    "emptyOutDir",
    "assetsDir",
    "sourcemap",
    "minify",
    "target",
    "manifest",
    "ssrManifest",
    "cssCodeSplit",
    "rollupOptions",
    "rolldownOptions",
];

/// The `build` keys [`property_reads_kept`] reads past: what is written where, never how the
/// output is optimized (`minify` and the bundler options read further; no `terserOptions`).
const OPTIMIZER_BUILD_KEYS: [&str; 12] = BUILD_ENV_KEYS;

/// Whether the production build keeps a read of `null`'s property (see the module
/// documentation): its keys of [`ENV_KEYS`] alone, and its `build`, when there, an object
/// literal of [`OPTIMIZER_BUILD_KEYS`], `minify` absent, a boolean literal, `"oxc"` or
/// `"esbuild"`, and its bundler options only an `input`.
fn property_reads_kept(config: &ObjectExpression<'_>) -> bool {
    if !plain_properties(config, Some(&ENV_KEYS)) {
        return false;
    }
    let build = match property(config, "build") {
        Property::Absent => return true,
        Property::Value(Expression::ObjectExpression(build)) => build,
        Property::Value(_) | Property::Unknown => return false,
    };
    let minify = match property(build, "minify") {
        Property::Absent | Property::Value(Expression::BooleanLiteral(_)) => true,
        Property::Value(minifier) => matches!(string(minifier), Some("oxc" | "esbuild")),
        Property::Unknown => false,
    };
    minify
        && plain_properties(build, Some(&OPTIMIZER_BUILD_KEYS))
        && ["rollupOptions", "rolldownOptions"]
            .iter()
            .all(|name| match property(build, name) {
                Property::Absent => true,
                Property::Value(Expression::ObjectExpression(options)) => {
                    plain_properties(options, Some(&["input"]))
                }
                Property::Value(_) | Property::Unknown => false,
            })
}

/// The words of an option that may make the production build delete a property read whose
/// value is unused: Rollup's and Rolldown's `treeshake.propertyReadSideEffects` (and Rollup's
/// `smallest` preset, which sets it `false`), Terser's and Oxc's `pure_getters`.
const DROPS_PROPERTY_READS: [&str; 4] = [
    "propertyReadSideEffects",
    "pure_getters",
    "pureGetters",
    "smallest",
];

/// Whether a Vite config's text (`text`) may opt its production build into deleting a property
/// read whose value is unused ([`DROPS_PROPERTY_READS`]): any mention, wherever and however
/// written (a variable, a spread, a comment), so that research D2's premise never stands
/// where the config may contradict it (`RenderConfig::property_reads_kept`).
pub fn may_drop_property_reads(text: &str) -> bool {
    DROPS_PROPERTY_READS
        .iter()
        .any(|word| memchr::memmem::find(text.as_bytes(), word.as_bytes()).is_some())
}

/// [`may_drop_property_reads`] for the Vite configs of `directory` (any file of a config's name,
/// [`is_host_config_name`]: Vite's default names and the ones a command may name).
pub fn directory_may_drop_property_reads(directory: &Path) -> bool {
    std::fs::read_dir(directory).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            solid_kernel::work::tick();
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| is_host_config_name(name) && !name.starts_with("vitest."))
                && std::fs::read_to_string(entry.path())
                    .is_ok_and(|text| may_drop_property_reads(&text))
        })
    })
}

/// Whether `config` leaves `import.meta.env.SSR` the server build's flag (see [`ENV_KEYS`]):
/// its `resolve` holds only `dedupe` and aliases that match no Solid specifier, none keyed by a
/// relative or absolute path (which would move a module's relative imports, [`alias_entries`]),
/// and its `build` only keys of [`BUILD_ENV_KEYS`], its bundler options only an `input`.
fn env_aligned(config: &ObjectExpression<'_>) -> bool {
    let only =
        |name: &str, check: &dyn Fn(&ObjectExpression<'_>) -> bool| match property(config, name) {
            Property::Absent => true,
            Property::Value(Expression::ObjectExpression(object)) => check(object),
            Property::Value(_) | Property::Unknown => false,
        };
    plain_properties(config, Some(&ENV_KEYS))
        && only("resolve", &|resolve| {
            super::resolve_clear(resolve)
                && alias_entries(resolve)
                    .iter()
                    .all(|(find, _)| !find.starts_with('.') && !find.starts_with('/'))
        })
        && only("build", &|build| {
            plain_properties(build, Some(&BUILD_ENV_KEYS))
                && ["rollupOptions", "rolldownOptions"].iter().all(|name| {
                    match property(build, name) {
                        Property::Absent => true,
                        Property::Value(Expression::ObjectExpression(options)) => {
                            plain_properties(options, Some(&["input"]))
                        }
                        Property::Value(_) | Property::Unknown => false,
                    }
                })
        })
}

/// The aliases of a `resolve` object [`super::resolve_clear`] reads (`alias` as an object of
/// string keys, or an array of objects with a string `find`): each `find`, with its
/// replacement where it is written.
fn alias_entries<'b, 'a>(
    resolve: &'b ObjectExpression<'a>,
) -> Vec<(&'a str, Option<&'b Expression<'a>>)> {
    let Property::Value(aliases) = property(resolve, "alias") else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    match aliases.without_parentheses() {
        Expression::ObjectExpression(aliases) => {
            for alias in &aliases.properties {
                solid_kernel::work::tick();
                if let ObjectPropertyKind::ObjectProperty(alias) = alias
                    && let Ok(Some(find)) = key_name(&alias.key)
                {
                    entries.push((find, Some(&alias.value)));
                }
            }
        }
        Expression::ArrayExpression(aliases) => {
            for alias in &aliases.elements {
                solid_kernel::work::tick();
                if let ArrayExpressionElement::ObjectExpression(alias) = alias
                    && let Property::Value(find) = property(alias, "find")
                    && let Some(find) = string(find)
                {
                    let replacement = match property(alias, "replacement") {
                        Property::Value(replacement) => Some(replacement),
                        _ => None,
                    };
                    entries.push((find, replacement));
                }
            }
        }
        _ => {}
    }
    entries
}

/// The packages `text` (a Vite config at `path`) aliases to something that may be a file of
/// the project (a path, or a value not written as a string naming a package): the name each
/// such alias's `find` starts with (`@scope/name` or `name`). Empty where the config is not
/// read ([`compile`] says nothing then).
fn aliased_packages(path: &str, text: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let Ok(source_type) = solid_syntax::source_type(path) else {
        return Vec::new();
    };
    let Ok(module) = solid_syntax::parse_source(&allocator, text, source_type) else {
        return Vec::new();
    };
    let Some((config, _)) = config_object(&module.program) else {
        return Vec::new();
    };
    let Property::Value(Expression::ObjectExpression(resolve)) = property(config, "resolve") else {
        return Vec::new();
    };
    let package = |replacement: Option<&Expression<'_>>| {
        replacement.and_then(string).is_some_and(|to| {
            !to.is_empty()
                && !to.starts_with('.')
                && !to.starts_with('/')
                && !to.starts_with('\\')
                && !to.contains(':')
        })
    };
    alias_entries(resolve)
        .into_iter()
        .filter(|(_, replacement)| !package(*replacement))
        .filter_map(|(find, _)| {
            let mut segments = find.split('/');
            let first = segments.next()?;
            let name = if first.starts_with('@') {
                format!("{first}/{}", segments.next()?)
            } else {
                first.to_owned()
            };
            (!name.is_empty()
                && !name
                    .split('/')
                    .any(|segment| segment.is_empty() || segment == "." || segment == ".."))
            .then_some(name)
        })
        .collect()
}

/// Whether a package named `name` is installed for a project at `root`: under a
/// `node_modules` of the root or an ancestor, or in pnpm's hoisted store there
/// (`node_modules/.pnpm/node_modules`, where every installed package's name is linked).
fn installed(root: &Path, name: &str) -> bool {
    root.ancestors().any(|directory| {
        let modules = directory.join("node_modules");
        [
            modules.join(name),
            modules.join(".pnpm/node_modules").join(name),
        ]
        .iter()
        .any(|path| path.symlink_metadata().is_ok())
    })
}

/// What a Vite config proves of Solid's compiles (see the module documentation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compile {
    /// `generate`, `hydratable`, `server_render`, `effect_wrapper`, `static_marker` and
    /// `built_ins` where the config proves them; every other field unknown.
    pub render: RenderConfig,
    /// A test runner's compile, `None` where nothing is proven of it: `render` with only the
    /// `hydratable` the `solid` object says.
    pub runner: Option<RenderConfig>,
    /// The server-function pass runs on the modules of its default filter, with `use server`
    /// ([`server_functions_hold`]).
    pub server_functions: bool,
    /// Why the config may add a module or code to the program beyond the project's modules and
    /// the plugin's own injections (`crate::instrumentation`): start mode or the server-function
    /// pass (their generated entries), or a key that may add an entry, an alias, a transform or
    /// a defined expression ([`adds_code`]). `None`: it adds none.
    pub adds: Option<&'static str>,
}

/// The config keys [`adds_code`] reads past: where the dev server listens, where output is
/// written, how CSS and JSON are read. None of them adds an entry, remaps a specifier,
/// transforms a module or defines an expression (`define`, `esbuild`, `oxc`, `optimizeDeps`,
/// `worker`, `ssr`, `experimental`, `html`, `assetsInclude` are refused).
const ADD_FREE_KEYS: [&str; 15] = [
    "plugins",
    "server",
    "preview",
    "base",
    "publicDir",
    "clearScreen",
    "logLevel",
    "envDir",
    "envPrefix",
    "cacheDir",
    "appType",
    "css",
    "json",
    "test",
    "build",
];

/// The `build` keys [`adds_code`] reads past: what is written where (no `rollupOptions` or
/// `rolldownOptions`, whose `input` adds entries and whose plugins transform; no `ssr` entry; no
/// `lib`; no `modulePreload` polyfill options).
const ADD_FREE_BUILD_KEYS: [&str; 9] = [
    "outDir",
    "emptyOutDir",
    "assetsDir",
    "sourcemap",
    "minify",
    "target",
    "manifest",
    "ssrManifest",
    "cssCodeSplit",
];

/// The Vitest keys [`adds_code`] reads past: which files are tests and how they report (no
/// `setupFiles`, `globalSetup`, `alias`, `deps`, `server`, `environmentOptions`, `coverage`).
const ADD_FREE_TEST_KEYS: [&str; 8] = [
    "environment",
    "globals",
    "include",
    "exclude",
    "testTimeout",
    "hookTimeout",
    "reporters",
    "passWithNoTests",
];

/// Why the config object may add a module or code to the program (see [`Compile::adds`]).
fn adds_code(config: &ObjectExpression<'_>) -> Option<&'static str> {
    if !plain_properties(config, Some(&ADD_FREE_KEYS)) {
        return Some("a Vite config key that may add an entry, an alias, a transform or code");
    }
    let only = |name: &str, keys: &[&str]| match property(config, name) {
        Property::Absent => true,
        Property::Value(Expression::ObjectExpression(object)) => {
            plain_properties(object, Some(keys))
        }
        Property::Value(_) | Property::Unknown => false,
    };
    if !only("build", &ADD_FREE_BUILD_KEYS) {
        return Some("a Vite `build` option that may add an entry or a transform");
    }
    if !only("test", &ADD_FREE_TEST_KEYS) {
        return Some("a Vitest option that may load modules (setup files, aliases, deps)");
    }
    None
}

/// Whether `object` holds only `name: value` properties with a static name, none of them
/// `__proto__` (which sets the object's prototype: the plugin reads what it inherits), every
/// name in `allowed` when one is given.
fn plain_properties(object: &ObjectExpression<'_>, allowed: Option<&[&str]>) -> bool {
    object.properties.iter().all(|item| {
        solid_kernel::work::tick();
        match item {
            ObjectPropertyKind::ObjectProperty(item) => match key_name(&item.key) {
                Ok(Some(name)) => {
                    name != "__proto__" && allowed.is_none_or(|allowed| allowed.contains(&name))
                }
                _ => false,
            },
            ObjectPropertyKind::MethodProperty(_) | ObjectPropertyKind::SpreadProperty(_) => false,
        }
    })
}

/// Whether `object` has a property keyed `__proto__` (quoted or not, shorthand or not).
fn has_proto(object: &ObjectExpression<'_>) -> bool {
    object.properties.iter().any(|item| {
        solid_kernel::work::tick();
        match item {
            ObjectPropertyKind::ObjectProperty(item) => {
                matches!(key_name(&item.key), Ok(Some("__proto__")))
            }
            ObjectPropertyKind::MethodProperty(method) => {
                matches!(key_name(&method.key), Ok(Some("__proto__")))
            }
            ObjectPropertyKind::SpreadProperty(_) => false,
        }
    })
}

/// A boolean option as written: `absent` when it is not there, `None` when it is not a
/// boolean literal.
fn boolean(object: &ObjectExpression<'_>, name: &str, absent: Option<bool>) -> Option<bool> {
    match property(object, name) {
        Property::Absent => absent,
        Property::Value(Expression::BooleanLiteral(flag)) => Some(flag.value),
        Property::Value(_) | Property::Unknown => None,
    }
}

/// Whether the config's `test` (Vitest's options) may make Vitest compile test modules under
/// another config: anything but absent or an object literal of plain properties naming no
/// `projects` or `workspace`.
fn test_elsewhere(config: &ObjectExpression<'_>) -> bool {
    match property(config, "test") {
        Property::Absent => false,
        Property::Value(Expression::ObjectExpression(test)) => {
            !plain_properties(test, None)
                || !matches!(property(test, "projects"), Property::Absent)
                || !matches!(property(test, "workspace"), Property::Absent)
        }
        Property::Value(_) | Property::Unknown => true,
    }
}

/// What the Vite config at `path` (`text`) proves of Solid's compiles, `None` when it proves
/// nothing (see the module documentation; what the files beside it say is [`root_compile`]'s).
/// Whether the config may change the environment Vite reads when it loads it (review 6 of lane
/// B): a write through `process.env` (`process.env.NODE_ENV = "production"` makes
/// `import.meta.env.DEV` false under `vite` dev), `process.env` handed to a call
/// (`Object.assign(process.env, …)`, `expand({ processEnv: process.env })`), or `dotenv`
/// loaded (`import "dotenv/config"`, a call of `dotenv`'s `config`), anywhere in its code.
fn writes_env(program: &oxc_ast::ast::Program<'_>) -> bool {
    use oxc_ast::ast::{
        AssignmentTarget, CallExpression, ImportDeclaration, SimpleAssignmentTarget,
        UnaryExpression, UpdateExpression,
    };
    use oxc_ast_visit::{Visit, walk};
    struct Env(bool);
    fn is_env(expression: &Expression<'_>) -> bool {
        match expression.get_inner_expression() {
            Expression::StaticMemberExpression(member) => {
                (member.property.name == "env"
                    && matches!(member.object.get_inner_expression(),
                        Expression::Identifier(process) if process.name == "process"))
                    || is_env(&member.object)
            }
            Expression::ComputedMemberExpression(member) => is_env(&member.object),
            Expression::Identifier(process) => process.name == "process",
            _ => false,
        }
    }
    fn target_is_env(target: &SimpleAssignmentTarget<'_>) -> bool {
        target
            .as_member_expression()
            .is_some_and(|member| is_env(member.object()))
    }
    impl<'a> Visit<'a> for Env {
        fn visit_assignment_target(&mut self, target: &AssignmentTarget<'a>) {
            if let Some(target) = target.as_simple_assignment_target()
                && target_is_env(target)
            {
                self.0 = true;
            }
            walk::walk_assignment_target(self, target);
        }
        fn visit_update_expression(&mut self, update: &UpdateExpression<'a>) {
            if target_is_env(&update.argument) {
                self.0 = true;
            }
            walk::walk_update_expression(self, update);
        }
        fn visit_unary_expression(&mut self, unary: &UnaryExpression<'a>) {
            if unary.operator == oxc_syntax::operator::UnaryOperator::Delete
                && unary
                    .argument
                    .get_inner_expression()
                    .as_member_expression()
                    .is_some_and(|member| is_env(member.object()))
            {
                self.0 = true;
            }
            walk::walk_unary_expression(self, unary);
        }
        fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
            let passes_env = call.arguments.iter().any(|argument| {
                argument.as_expression().is_some_and(|argument| {
                    matches!(argument.get_inner_expression(),
                        Expression::StaticMemberExpression(member)
                            if member.property.name == "env" && is_env(argument))
                        || matches!(argument.get_inner_expression(), Expression::ObjectExpression(object)
                            if object.properties.iter().any(|property| matches!(property,
                                ObjectPropertyKind::ObjectProperty(property) if is_env(&property.value))))
                })
            });
            if passes_env {
                self.0 = true;
            }
            walk::walk_call_expression(self, call);
        }
        fn visit_import_declaration(&mut self, import: &ImportDeclaration<'a>) {
            if import.source.value.starts_with("dotenv") && !import.import_kind.is_type() {
                self.0 = true;
            }
        }
    }
    let mut env = Env(false);
    env.visit_program(program);
    env.0
}

pub fn compile(path: &str, text: &str) -> Option<Compile> {
    let allocator = Allocator::default();
    let source_type = solid_syntax::source_type(path).ok()?;
    let module = solid_syntax::parse_source(&allocator, text, source_type).ok()?;
    let (config, imported) = config_object(&module.program)?;
    if has_proto(config)
        || !matches!(property(config, "mode"), Property::Absent)
        || writes_env(&module.program)
    {
        return None;
    }
    let Property::Value(Expression::ArrayExpression(plugins)) = property(config, "plugins") else {
        return None;
    };
    // Every plugin a known one's call, and exactly one of them Solid's.
    let mut solid = None;
    for plugin in &plugins.elements {
        solid_kernel::work::tick();
        let ArrayExpressionElement::CallExpression(call) = plugin else {
            return None;
        };
        let Expression::Identifier(callee) = &call.callee else {
            return None;
        };
        let &(source, name) = imported.get(callee.name.as_str())?;
        if !KNOWN_PLUGINS.contains(&source) {
            return None;
        }
        if SOLID_PLUGINS.contains(&source) {
            // Another export of the package (the fork's standalone `serverFunctions`) is no
            // compile of Solid's.
            if name != "default" || call.optional || solid.is_some() {
                return None;
            }
            solid = Some((source, &call.arguments));
        }
    }
    let (source, arguments) = solid?;
    if source != READ_PLUGIN {
        return None;
    }
    let options = match arguments.as_slice() {
        [] => None,
        [argument] => match argument.as_expression()?.without_parentheses() {
            Expression::ObjectExpression(options)
                if plain_properties(options, Some(&PLUGIN_OPTIONS)) =>
            {
                Some(&**options)
            }
            _ => return None,
        },
        _ => return None,
    };
    let ssr = options.map_or(Some(false), |options| boolean(options, "ssr", Some(false)));
    let start = match options.map(|options| property(options, "start")) {
        None | Some(Property::Absent) => Some(false),
        Some(Property::Value(Expression::BooleanLiteral(flag))) => Some(flag.value),
        Some(Property::Value(Expression::ObjectExpression(start)))
            if plain_properties(start, None) =>
        {
            Some(true)
        }
        Some(Property::Value(_) | Property::Unknown) => None,
    };
    // The compiler's options as written: `None` when there are none.
    let compiler = match options.map(|options| property(options, "solid")) {
        None | Some(Property::Absent) => None,
        Some(Property::Value(Expression::ObjectExpression(solid)))
            if plain_properties(solid, Some(&COMPILER_OPTIONS)) =>
        {
            Some(&**solid)
        }
        Some(Property::Value(_) | Property::Unknown) => return None,
    };
    // The pass's options: whether it runs with `use server` on its default filter.
    let server_functions = match options.map(|options| property(options, "serverFunctions")) {
        None | Some(Property::Absent) => false,
        Some(Property::Value(Expression::BooleanLiteral(flag))) => flag.value,
        Some(Property::Value(Expression::ObjectExpression(server)))
            if plain_properties(server, Some(&SERVER_FUNCTION_OPTIONS)) =>
        {
            match property(server, "directive") {
                Property::Absent => true,
                Property::Value(directive) if string(directive) == Some("use server") => true,
                Property::Value(_) | Property::Unknown => return None,
            }
        }
        Some(Property::Value(_) | Property::Unknown) => return None,
    } && matches!(property(config, "root"), Property::Absent);
    let mut render = RenderConfig::UNKNOWN;
    if ssr == Some(true) || start == Some(true) {
        render.server_render = Known::Known(true);
    }
    let written = compiler.and_then(|solid| match property(solid, "hydratable") {
        Property::Absent => None,
        _ => Some(boolean(solid, "hydratable", None)),
    });
    render.hydratable = match written {
        Some(hydratable) => hydratable.into(),
        None => ssr.into(),
    };
    render.generate = match compiler.map(|solid| property(solid, "generate")) {
        None | Some(Property::Absent) => Known::Known(OutputMode::Web),
        Some(Property::Value(generate)) => match string(generate) {
            Some("dom") => Known::Known(OutputMode::Dom),
            Some("ssr") => Known::Known(OutputMode::Ssr),
            Some("universal") => Known::Known(OutputMode::Universal),
            _ => Known::Unknown,
        },
        Some(Property::Unknown) => Known::Unknown,
    };
    // Absent, the compiler's own default (`effectWrapper: "effect"`): bound in an effect.
    // Anything but a boolean literal (`null`, a string naming another wrapper, a value read
    // from elsewhere) stays unknown, and nothing fills it in (`crate::config::Config::checks` lays
    // no default under a config read).
    render.effect_wrapper = match compiler {
        None => Some(true),
        Some(solid) => boolean(solid, "effectWrapper", Some(true)),
    }
    .into();
    // The plugin passes no `staticMarker` and no `builtIns` of its own (`getSolidOptions`):
    // the `solid` object's, written as literals, else the compiler's defaults, which the
    // native compiler and the babel one share (`@static`, `DEFAULT_BUILT_INS`).
    render.static_marker = match compiler.map(|solid| property(solid, "staticMarker")) {
        None | Some(Property::Absent) => {
            Known::Known(solid_compile::DEFAULT_STATIC_MARKER.to_owned())
        }
        Some(Property::Value(marker)) => match string(marker) {
            Some(marker) if !marker.is_empty() => Known::Known(marker.to_owned()),
            _ => Known::Unknown,
        },
        Some(Property::Unknown) => Known::Unknown,
    };
    render.built_ins = match compiler.map(|solid| property(solid, "builtIns")) {
        None | Some(Property::Absent) => Known::Known(solid_compile::default_built_ins()),
        Some(Property::Value(Expression::ArrayExpression(names))) => names
            .elements
            .iter()
            .map(|element| {
                solid_kernel::work::tick();
                element.as_expression().and_then(string).map(str::to_owned)
            })
            .collect::<Option<Vec<_>>>()
            .map_or(Known::Unknown, Known::Known),
        Some(Property::Value(_) | Property::Unknown) => Known::Unknown,
    };
    if property_reads_kept(config) {
        render.property_reads_kept = Known::Known(true);
    }
    if env_aligned(config) {
        render.vite_env = Known::Known(true);
    }
    // A test runner picks the environment a module is transformed in.
    let runner = (!test_elsewhere(config)).then(|| RenderConfig {
        hydratable: written.flatten().into(),
        vite_env: Known::Unknown,
        ..render.clone()
    });
    let adds = if start != Some(false) {
        Some("start mode (its generated entries load Solid's server runtime subpaths)")
    } else if server_functions {
        Some("the server-function pass (its runtime is a subpath of @solidjs/web)")
    } else {
        adds_code(config)
    };
    Some(Compile {
        render,
        runner,
        server_functions,
        adds,
    })
}

/// Whether the server-function pass's default filter holds the module at `path`, for an app
/// whose Vite root is `directory`: `src/**/*.{jsx,tsx,tsrx,ts,js,mjs,cjs}` under it, outside
/// `node_modules`.
pub fn server_functions_hold(directory: &str, path: &str) -> bool {
    let directory = directory.trim_end_matches('/');
    let Some(rest) = path
        .strip_prefix(directory)
        .and_then(|rest| rest.strip_prefix("/src/"))
    else {
        return false;
    };
    let name = rest.rsplit('/').next().unwrap_or(rest);
    !rest.split('/').any(|segment| segment == "node_modules")
        && name.rsplit_once('.').is_some_and(|(stem, extension)| {
            !stem.is_empty() && SERVER_FUNCTION_EXTENSIONS.contains(&extension)
        })
}

/// Whether a file named `name` may be a config Vite or Vitest reads, by its default name or
/// one a command names (`vite.config.ts`, `vite.ssr.config.ts`, `vitest.config.ts`,
/// `vitest.workspace.json`, …).
pub fn is_host_config_name(name: &str) -> bool {
    (name.starts_with("vite.") || name.starts_with("vitest."))
        && ["config", "workspace", "projects"]
            .iter()
            .any(|part| name.contains(part))
}

/// Yarn Plug'n'Play's loader: where it sits, Node resolves packages through it, not through a
/// `node_modules` ([`read_plugin_installed`]).
const PNP_FILES: [&str; 2] = [".pnp.cjs", ".pnp.js"];

/// Whether a file named `name` may move what [`root_compile`] or [`workspace_compiles`]
/// answers: a config ([`is_host_config_name`]), a manifest (its scripts, its `workspaces`), a
/// workspace's marker, a Babel configuration, Yarn's Plug'n'Play loader, or an ignore file
/// (which configs the walk sees).
pub fn is_host_input(name: &str) -> bool {
    is_host_config_name(name)
        || WORKSPACE_MARKERS.contains(&name)
        || BABEL_DATA_CONFIGS.contains(&name)
        || PNP_FILES.contains(&name)
        || matches!(name, "package.json" | ".gitignore" | ".ignore")
}

/// Whether the directory `directory` is a workspace's root (see [`WORKSPACE_MARKERS`]; a
/// `package.json` with `workspaces`, or one not read).
fn workspace_root(directory: &Path) -> bool {
    if WORKSPACE_MARKERS
        .iter()
        .any(|marker| directory.join(marker).exists())
    {
        return true;
    }
    let manifest = directory.join("package.json");
    manifest.exists()
        && std::fs::read_to_string(&manifest)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .is_none_or(|package| {
                package
                    .as_object()
                    .is_none_or(|package| package.contains_key("workspaces"))
            })
}

/// Whether a file of a config's name ([`is_host_config_name`]) sits in `directory`.
fn holds_host_config(directory: &Path) -> bool {
    std::fs::read_dir(directory).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            solid_kernel::work::tick();
            entry.file_name().to_str().is_some_and(is_host_config_name)
        })
    })
}

/// The repository `root` lies in: the nearest directory at or above it holding a `.git`
/// directory, `None` when there is none, when that `.git` is a file (a submodule's, a
/// worktree's), or when another repository holds that one.
pub fn repository(root: &Path) -> Option<&Path> {
    let mut found = root
        .ancestors()
        .filter(|directory| directory.join(".git").exists());
    let repository = found.next()?;
    (repository.join(".git").is_dir() && found.next().is_none()).then_some(repository)
}

/// Whether a file named `name` is code [`names_vite`] reads: not a declaration file, which runs
/// nothing (`vite-env.d.ts`'s `/// <reference types="vite/client" />`).
pub fn is_code_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        CODE_EXTENSIONS.contains(&extension) && !stem.is_empty() && !stem.ends_with(".d")
    })
}

/// Whether `text` names Vite: a quoted token one of whose `/`, `@` or `-` separated segments is
/// `vite` (`'vite'`, `"vite/client"`, `'@solidjs/vite-plugin'`, `'vite-plugin-solid'`,
/// `'@storybook/solid-vite'`; not `'vitest'` or `'@vitejs/…'`), outside a `///` directive.
pub fn names_vite(text: &str) -> bool {
    // One forward pass (a committed bundle may be one long line): each token (a run of
    // neither quotes nor whitespace) once, and the start of each line once.
    let bytes = text.as_bytes();
    let quote = |byte: u8| matches!(byte, b'"' | b'\'' | b'`');
    let token = |byte: u8| !quote(byte) && !byte.is_ascii_whitespace();
    // Whether the line so far is whitespace, and whether it is a `///` directive.
    let (mut line_start, mut directive) = (true, false);
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'\n' {
            (line_start, directive) = (true, false);
            index += 1;
            continue;
        }
        if line_start && !byte.is_ascii_whitespace() {
            line_start = false;
            directive = bytes[index..].starts_with(b"///");
        }
        if directive || !token(byte) {
            index += 1;
            continue;
        }
        solid_kernel::work::tick();
        let start = index;
        while index < bytes.len() && token(bytes[index]) {
            index += 1;
        }
        let quoted = start
            .checked_sub(1)
            .is_some_and(|before| quote(bytes[before]))
            && bytes.get(index).is_some_and(|&after| quote(after));
        if !quoted {
            continue;
        }
        // A segment `vite`: after the token's start or a `/`, `@` or `-`; before its end or a
        // `/` or `-`.
        let word = &bytes[start..index];
        if memchr::memmem::find_iter(word, b"vite").any(|at| {
            let before = at
                .checked_sub(1)
                .is_none_or(|before| matches!(word[before], b'/' | b'@' | b'-'));
            let after = word
                .get(at + 4)
                .is_none_or(|&after| matches!(after, b'/' | b'-'));
            before && after
        }) {
            return true;
        }
    }
    false
}

/// Whether the file at `path` (named `name`) is code that names Vite ([`names_vite`]).
pub fn code_names_vite(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(is_code_name)
        && std::fs::read_to_string(path).is_ok_and(|text| names_vite(&text))
}

/// Whether the file at `path` is code that names Vite ([`names_vite`]) or another compiler of
/// Solid's JSX ([`names_solid_compiler`]): one whose edit may move what [`root_compile`] or
/// [`workspace_compiles`] answers.
pub fn code_names_host(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(is_code_name)
        && std::fs::read_to_string(path)
            .is_ok_and(|text| names_vite(&text) || names_solid_compiler(&text))
}

/// What a walk of a repository finds, as the command line walks it (`.gitignore` respected,
/// hidden directories read, `.git` and `node_modules` skipped): shared by [`root_compile`]
/// ([`sole_vite_app`]) and [`workspace_compiles`].
struct RepositoryFiles {
    /// Each directory holding a `package.json`.
    packages: Vec<PathBuf>,
    /// Each file of a config's name, Vite's or Vitest's ([`is_host_config_name`]).
    configs: Vec<PathBuf>,
    /// Each other code file ([`is_code_name`]).
    code: Vec<PathBuf>,
}

impl RepositoryFiles {
    /// The walk of `repository`; `None` where a Babel configuration sits in it (any of them may
    /// compile JSX with Solid's preset by its short name), or a link the walk does not follow:
    /// to a directory (a package, configs, code elsewhere), a config, a manifest or code.
    fn walk(repository: &Path) -> Option<RepositoryFiles> {
        // A repository reached through a link (a language server's workspace folder, which
        // nothing canonicalizes) is a link the walk does not follow: the serial walk saw its
        // root as one, the parallel walker descends it without a word.
        if repository.is_symlink() && repository.is_dir() {
            return None;
        }
        // On every core (a repository of tens of thousands of entries); sorted after, so the
        // order the threads met them in does not matter.
        let files = std::sync::Mutex::new(RepositoryFiles {
            packages: Vec::new(),
            configs: Vec::new(),
            code: Vec::new(),
        });
        let refused = std::sync::atomic::AtomicBool::new(false);
        ignore::WalkBuilder::new(repository)
            .require_git(false)
            .hidden(false)
            .threads(crate::store::threads())
            .filter_entry(|entry| {
                entry.file_name() != "node_modules" && entry.file_name() != ".git"
            })
            .build_parallel()
            .run(|| {
                Box::new(|entry| {
                    use ignore::WalkState;
                    let Ok(entry) = entry else {
                        return WalkState::Continue;
                    };
                    solid_kernel::work::tick();
                    let refuse = || {
                        refused.store(true, std::sync::atomic::Ordering::Relaxed);
                        WalkState::Quit
                    };
                    if entry.path_is_symlink()
                        && (entry.path().is_dir()
                            || entry
                                .file_name()
                                .to_str()
                                .is_some_and(|name| is_host_input(name) || is_code_name(name)))
                    {
                        return refuse();
                    }
                    if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                        return WalkState::Continue;
                    }
                    let Some(name) = entry.file_name().to_str() else {
                        return WalkState::Continue;
                    };
                    let Some(directory) = entry.path().parent() else {
                        return WalkState::Continue;
                    };
                    if BABEL_DATA_CONFIGS.contains(&name) {
                        return refuse();
                    }
                    let mut files = files.lock().unwrap_or_else(|poison| poison.into_inner());
                    if name == "package.json" {
                        files.packages.push(directory.to_path_buf());
                    } else if is_host_config_name(name) {
                        files.configs.push(entry.into_path());
                    } else if is_code_name(name) {
                        files.code.push(entry.into_path());
                    }
                    WalkState::Continue
                })
            });
        if refused.into_inner() || babel_ignored(repository) {
            return None;
        }
        let mut files = files
            .into_inner()
            .unwrap_or_else(|poison| poison.into_inner());
        files.packages.sort_unstable();
        files.configs.sort_unstable();
        files.code.sort_unstable();
        Some(files)
    }

    /// Whether something but the configs read may compile the repository's modules: a script of
    /// any package that runs `vite` with another config, root or mode ([`scripts_elsewhere`]), a
    /// manifest not read or with a `babel` key (Babel's configuration, which may name Solid's
    /// preset), or a code file but the configs that names Vite ([`names_vite`]: a programmatic
    /// build, a tool's config) or another compiler of Solid's JSX ([`names_solid_compiler`]).
    fn foreign_compile(&self) -> bool {
        self.packages.iter().any(|package| {
            solid_kernel::work::tick();
            scripts_elsewhere(package).0
                || std::fs::read_to_string(package.join("package.json"))
                    .ok()
                    .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                    .is_none_or(|manifest| manifest.get("babel").is_some())
        }) || self.code.iter().any(|path| {
            solid_kernel::work::tick();
            std::fs::read_to_string(path)
                .is_ok_and(|text| names_vite(&text) || names_solid_compiler(&text))
        })
    }
}

/// Whether nothing but the configs at `root` may compile its modules: no config of Vite or
/// Vitest in a directory above the root, and, in `repository` ([`RepositoryFiles`], #338, the
/// workspace's refusals): no Babel configuration nor link the walk does not follow, no config
/// of Vite or Vitest but at the root, and nothing else that may compile its modules
/// ([`RepositoryFiles::foreign_compile`]: a script running `vite` with another config, root or
/// mode, a manifest's `babel`, code naming Vite or another compiler of Solid's JSX).
pub fn sole_vite_app(root: &Path, repository: &Path) -> bool {
    if root.ancestors().skip(1).any(holds_host_config) {
        return false;
    }
    let Some(files) = RepositoryFiles::walk(repository) else {
        return false;
    };
    files
        .configs
        .iter()
        .all(|config| config.parent() == Some(root))
        && !files.foreign_compile()
}

/// Whether `root` or a directory above it is a workspace's root ([`workspace_root`]).
pub fn in_workspace(root: &Path) -> bool {
    root.ancestors().any(workspace_root)
}

/// What the scripts of the `package.json` at `root` say of the configs `vite` and `vitest`
/// read: `(vite, vitest)`, each `true` when a script may run it with another config (or
/// another root), or the manifest is not read.
pub(crate) fn scripts_elsewhere(root: &Path) -> (bool, bool) {
    let manifest = root.join("package.json");
    if !manifest.exists() {
        return (false, false);
    }
    let Some(package) = std::fs::read_to_string(&manifest)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
    else {
        return (true, true);
    };
    let scripts = match package.get("scripts") {
        None => return (false, false),
        Some(Value::Object(scripts)) => scripts,
        Some(_) => return (true, true),
    };
    let (mut vite, mut vitest) = (false, false);
    for script in scripts.values() {
        let Some(script) = script.as_str() else {
            return (true, true);
        };
        let (script_vite, script_vitest) = script_elsewhere(script);
        vite |= script_vite;
        vitest |= script_vitest;
    }
    (vite, vitest)
}

/// See [`scripts_elsewhere`], for one script.
pub fn script_elsewhere(script: &str) -> (bool, bool) {
    let (mut vite, mut vitest) = (false, false);
    for command in script.split(['&', '|', ';', '\n', '(', ')']) {
        solid_kernel::work::tick();
        let words: Vec<&str> = command
            .split_whitespace()
            .map(|word| word.trim_matches(['"', '\'']))
            .collect();
        let Some(at) = words
            .iter()
            .position(|word| matches!(word.rsplit('/').next(), Some("vite" | "vitest")))
        else {
            continue;
        };
        let is_vite = words[at].ends_with("vite");
        let arguments = &words[at + 1..];
        // Another config, root or mode (the plugin compiles `mode: "test"` without
        // hydration; a config may read the mode).
        let config = arguments.iter().any(|word| {
            matches!(
                *word,
                "-c" | "--config" | "-r" | "--root" | "--workspace" | "--project" | "-m" | "--mode"
            ) || [
                "-c=",
                "--config=",
                "-r=",
                "--root=",
                "--workspace=",
                "--project=",
                "-m=",
                "--mode=",
            ]
            .iter()
            .any(|prefix| word.starts_with(prefix))
        });
        if is_vite {
            // A positional argument is the root Vite reads its config in: one after a flag may
            // be the flag's value.
            let root = arguments.iter().enumerate().any(|(index, word)| {
                !word.starts_with('-')
                    && !(index == 0 && VITE_COMMANDS.contains(word))
                    && (index == 0 || !arguments[index - 1].starts_with('-'))
            });
            vite |= config || root;
        } else {
            vitest |= config;
        }
    }
    (vite, vitest)
}

/// Whether the `@solidjs/vite-plugin` Node resolves from `root` (the first `node_modules` at
/// the root or above it holding it) is that package at a release of [`READ_VERSION`]
/// (`3.0.<n>`: no prerelease, whose `getSolidOptions` may differ, no build metadata). Never
/// where Yarn's Plug'n'Play resolves packages for the root ([`PNP_FILES`] at the root or above
/// it): Node then resolves from Yarn's cache, and a `node_modules` left beside it may hold
/// another version.
pub fn read_plugin_installed(root: &Path) -> bool {
    if root
        .ancestors()
        .any(|directory| PNP_FILES.iter().any(|name| directory.join(name).exists()))
    {
        return false;
    }
    root.ancestors()
        .map(|directory| {
            directory
                .join("node_modules")
                .join(READ_PLUGIN)
                .join("package.json")
        })
        .find(|manifest| manifest.exists())
        .and_then(|manifest| std::fs::read_to_string(manifest).ok())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|package| {
            package.get("name").and_then(Value::as_str) == Some(READ_PLUGIN)
                && package
                    .get("version")
                    .and_then(Value::as_str)
                    .and_then(|version| version.strip_prefix(READ_VERSION))
                    .is_some_and(|patch| {
                        !patch.is_empty() && patch.bytes().all(|byte| byte.is_ascii_digit())
                    })
        })
}

/// The release of the native `@solidjs/compiler` whose output the rules read as this
/// compiler's (`RenderConfig::native_compiler`).
pub const NATIVE_COMPILER_READ: &str = "2.0.3";

/// Whether the `@solidjs/compiler` that `@solidjs/vite-plugin` loads from `root` is the release
/// read ([`NATIVE_COMPILER_READ`]): the plugin found as [`read_plugin_installed`] finds it, its
/// real directory, and from there Node's lookup (each ancestor's `node_modules` but a
/// `node_modules` directory's own).
pub fn native_compiler_read(root: &Path) -> bool {
    let Some(plugin) = root
        .ancestors()
        .map(|directory| directory.join("node_modules").join(READ_PLUGIN))
        .find(|directory| directory.join("package.json").exists())
        .and_then(|directory| std::fs::canonicalize(directory).ok())
    else {
        return false;
    };
    plugin
        .ancestors()
        .filter(|directory| {
            directory
                .file_name()
                .is_some_and(|name| name != "node_modules")
        })
        .map(|directory| directory.join("node_modules/@solidjs/compiler/package.json"))
        .find(|manifest| manifest.exists())
        .and_then(|manifest| std::fs::read_to_string(manifest).ok())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|package| {
            package.get("name").and_then(Value::as_str) == Some("@solidjs/compiler")
                && package.get("version").and_then(Value::as_str) == Some(NATIVE_COMPILER_READ)
        })
}

/// The Vite configs Vite reads in `directory` (by its default names) that exist on disk.
pub(crate) fn configs_in(directory: &Path) -> Vec<PathBuf> {
    VITE_CONFIG_NAMES
        .iter()
        .map(|name| directory.join(name))
        .filter(|path| path.is_file())
        .collect()
}

/// Whether a file of a Vite config's name other than `config` sits in `root` (one a command
/// may name: `vite.ssr.config.ts`), and whether one of Vitest's does.
pub(crate) fn other_configs_at(root: &Path, config: &Path) -> (bool, bool) {
    let (mut vite, mut vitest) = (false, false);
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            solid_kernel::work::tick();
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !is_host_config_name(&name) {
                continue;
            }
            if name.starts_with("vitest.") {
                vitest = true;
            } else if entry.path() != config {
                vite = true;
            }
        }
    }
    (vite, vitest)
}

/// What the Vite config at the project's `root` proves of Solid's compiles ([`compile`]), read
/// from disk: `None` when the root holds no Vite config or more than one of Vite's names, when
/// it lies in no one repository ([`repository`]), when another config or a programmatic build
/// may compile its modules, when the installed plugin is not the one read (see the module
/// documentation), or when the config proves nothing.
pub fn root_compile(root: &Path) -> Option<Compile> {
    let [config] = configs_in(root).try_into().ok()?;
    let (other_vite, other_vitest) = other_configs_at(root, &config);
    let (script_vite, script_vitest) = scripts_elsewhere(root);
    if other_vite || script_vite || in_workspace(root) || !read_plugin_installed(root) {
        return None;
    }
    if !sole_vite_app(root, repository(root)?) {
        return None;
    }
    let path = config.to_string_lossy();
    let text = std::fs::read_to_string(&config).ok()?;
    let mut compile = compile(&path, &text)?;
    if other_vitest || script_vitest {
        compile.runner = None;
    }
    if native_compiler_read(root) {
        compile.render.native_compiler = Known::Known(true);
    }
    // An alias sending an installed package's name to a file: a package's import of it may
    // load a module of the project, so no loader premise (`RenderConfig::vite_env`: a package
    // is a leaf of a module's import closure, research F1) holds of it.
    if aliased_packages(&path, &text)
        .iter()
        .any(|name| installed(root, name))
    {
        compile.render.vite_env = Known::Unknown;
    }
    Some(compile)
}

/// The packages that name another compiler of Solid's JSX than Vite's plugin: a build of their
/// own (a library's `tsdown`/`rolldown` with `unplugin-solid`, Babel's preset, SolidStart 1's
/// Vinxi config) compiles the modules it reads with options of its own, whatever a Vite config
/// says. A deny-list, which only refuses more ([`names_solid_compiler`]).
const SOLID_COMPILERS: [&str; 18] = [
    "unplugin-solid",
    "babel-preset-solid",
    "@solidjs/babel-plugin",
    "babel-plugin-jsx-dom-expressions",
    "@solidjs/compiler",
    "esbuild-plugin-solid",
    "rollup-preset-solid",
    "tsup-preset-solid",
    "bun-plugin-solid",
    "@rsbuild/plugin-solid",
    "@solidjs/start",
    "vinxi",
    "@astrojs/solid-js",
    "@farmfe/js-plugin-solid",
    // Babel's runners: each may run Solid's preset by its short name (`presets: ["solid"]`).
    "babel-loader",
    "@rollup/plugin-babel",
    "rollup-plugin-babel",
    "@babel/core",
];

/// The names of Babel's configuration files (as data or code: either may name Solid's preset
/// by its short name, `"solid"`): any of them may compile JSX with Solid's preset (a manifest's
/// `babel` key likewise, [`workspace_compiles`]).
pub(crate) const BABEL_DATA_CONFIGS: [&str; 15] = [
    ".babelrc",
    ".babelrc.mts",
    "babel.config.mts",
    ".babelrc.json",
    "babel.config.json",
    ".babelrc.json5",
    ".babelrc.js",
    ".babelrc.cjs",
    ".babelrc.mjs",
    ".babelrc.cts",
    "babel.config.js",
    "babel.config.cjs",
    "babel.config.mjs",
    "babel.config.cts",
    "babel.config.ts",
];

/// Whether a Babel configuration file sits anywhere in `repository` the ignore files hide
/// (review 10 of lane B, B8: Babel reads an ignored `.babelrc` all the same), `node_modules` and
/// `.git` skipped.
fn babel_ignored(repository: &Path) -> bool {
    ignore::WalkBuilder::new(repository)
        .standard_filters(false)
        .filter_entry(|entry| entry.file_name() != "node_modules" && entry.file_name() != ".git")
        .build()
        .flatten()
        .any(|entry| {
            solid_kernel::work::tick();
            entry.file_type().is_some_and(|kind| kind.is_file())
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| BABEL_DATA_CONFIGS.contains(&name))
        })
}

/// Whether `text` names a compiler of Solid's JSX other than Vite's plugin ([`SOLID_COMPILERS`]):
/// a quoted token that is one of them or a subpath of one (`'unplugin-solid/rolldown'`).
pub fn names_solid_compiler(text: &str) -> bool {
    let bytes = text.as_bytes();
    let quote = |byte: u8| matches!(byte, b'"' | b'\'' | b'`');
    let mut index = 0;
    while index < bytes.len() {
        if !quote(bytes[index]) {
            index += 1;
            continue;
        }
        solid_kernel::work::tick();
        let start = index + 1;
        let mut end = start;
        while end < bytes.len() && !quote(bytes[end]) && !bytes[end].is_ascii_whitespace() {
            end += 1;
        }
        let word = &bytes[start..end];
        if end < bytes.len()
            && quote(bytes[end])
            && SOLID_COMPILERS.iter().any(|name| {
                word.strip_prefix(name.as_bytes())
                    .is_some_and(|rest| rest.is_empty() || matches!(rest[0], b'/' | b'?'))
            })
        {
            return true;
        }
        index = end;
    }
    false
}

/// The meet of two readings of Solid's compiles: each field both state alike, unknown where they
/// differ (a module either one may compile is compiled with that value only where both agree).
fn meet(a: RenderConfig, b: &RenderConfig) -> RenderConfig {
    fn same<T: PartialEq>(a: Known<T>, b: &Known<T>) -> Known<T> {
        if a == *b { a } else { Known::Unknown }
    }
    RenderConfig {
        generate: same(a.generate, &b.generate),
        hydratable: same(a.hydratable, &b.hydratable),
        server_render: same(a.server_render, &b.server_render),
        server_runtime: same(a.server_runtime, &b.server_runtime),
        server_installs_dom: same(a.server_installs_dom, &b.server_installs_dom),
        server_directive: same(a.server_directive, &b.server_directive),
        aliases: same(a.aliases, &b.aliases),
        dev: same(a.dev, &b.dev),
        vite_env: same(a.vite_env, &b.vite_env),
        uninstrumented: a.uninstrumented.meet(&b.uninstrumented),
        effect_wrapper: same(a.effect_wrapper, &b.effect_wrapper),
        native_compiler: same(a.native_compiler, &b.native_compiler),
        static_marker: same(a.static_marker, &b.static_marker),
        built_ins: same(a.built_ins, &b.built_ins),
        property_reads_kept: same(a.property_reads_kept, &b.property_reads_kept),
        build: if a.build == b.build {
            a.build
        } else {
            Err(solid_semantic::host::Unbuilt::Unstated)
        },
    }
}

/// Whether the config at `path` is a test runner's alone: its default export an object literal
/// whose one key is `test` (no `plugins`: nothing compiles Solid's JSX under it, and no
/// `vite build` of it builds an app of Solid's).
fn test_only(path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let allocator = Allocator::default();
    let Ok(source_type) = solid_syntax::source_type(&path.to_string_lossy()) else {
        return false;
    };
    let Ok(module) = solid_syntax::parse_source(&allocator, &text, source_type) else {
        return false;
    };
    config_object(&module.program)
        .is_some_and(|(config, _)| plain_properties(config, Some(&["test"])))
}

/// What the Vite configs of a workspace prove of Solid's compiles, package by package
/// ([`workspace_compiles`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    /// Every package's directory in the repository (a directory holding a `package.json`,
    /// `node_modules` left out), normalized, sorted: a module belongs to the nearest one above
    /// it.
    pub packages: Vec<String>,
    /// The apps: the packages whose own Vite config was read, each with what every config of
    /// the repository agrees on ([`meet`]); a test runner's compile is never proven here.
    pub apps: Vec<(String, Compile)>,
    /// Each config's own reading, before [`meet`]: a value the project's configuration states
    /// (`solid-check.json`'s `staticMarker`, `builtIns`) that one of them contradicts attests
    /// nothing in an app (`crate::config::Config::checks`).
    pub readings: Vec<RenderConfig>,
}

/// The package that owns the module at `path`: the nearest of `packages` (normalized, sorted
/// directories) above it; `None` when there is none, or the module lies in a `node_modules`
/// (a dependency's own package, which the walk does not list).
pub fn owning_package<'p>(packages: &'p [String], path: &str) -> Option<&'p str> {
    if path.split('/').any(|segment| segment == "node_modules") {
        return None;
    }
    path.rmatch_indices('/')
        .map(|(at, _)| &path[..at])
        .find_map(|directory| {
            solid_kernel::work::tick();
            packages
                .binary_search_by(|package| package.as_str().cmp(directory))
                .ok()
                .map(|at| packages[at].as_str())
        })
}

/// What the Vite configs of the workspace `root` lies in prove of Solid's compiles, per package
/// (see the module documentation, *Workspaces*). `None` when `root` lies in no workspace or no
/// one repository, or when anything below refuses: then nothing is proven of any package.
pub fn workspace_compiles(root: &Path) -> Option<Workspace> {
    if !in_workspace(root) {
        return None;
    }
    let repository = repository(root)?;
    // Configs above the repository, or a workspace's root there (its packages outside the
    // repository, which the walk does not see): another app may compile its modules.
    if repository
        .ancestors()
        .skip(1)
        .any(|directory| holds_host_config(directory) || workspace_root(directory))
    {
        return None;
    }
    let RepositoryFiles {
        packages,
        configs: config_files,
        code,
    } = RepositoryFiles::walk(repository)?;
    // Each directory holding a config of Vite's (by any name a command may give it), with them.
    // Vitest's own files compile only its test modules (never proven here).
    let mut configs: rustc_hash::FxHashMap<PathBuf, Vec<PathBuf>> = Default::default();
    for config in config_files {
        solid_kernel::work::tick();
        let vitest = config
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("vitest."));
        if let (false, Some(directory)) = (vitest, config.parent()) {
            configs
                .entry(directory.to_path_buf())
                .or_default()
                .push(config.clone());
        }
    }
    let package_set: rustc_hash::FxHashSet<&PathBuf> = packages.iter().collect();
    // The apps: a package (not the workspace's root) with exactly one config of Vite's, by one
    // of its default names. Every other config is read too: it may compile any package's
    // modules.
    let mut readings = Vec::new();
    let mut apps = Vec::new();
    for (directory, files) in &configs {
        solid_kernel::work::tick();
        let [config] = files.as_slice() else {
            return None;
        };
        if test_only(config) {
            continue;
        }
        let default = config
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| VITE_CONFIG_NAMES.contains(&name));
        if !default || !read_plugin_installed(directory) {
            return None;
        }
        let text = std::fs::read_to_string(config).ok()?;
        let mut compile = compile(&config.to_string_lossy(), &text)?;
        if may_drop_property_reads(&text) {
            compile.render.property_reads_kept = Known::Known(false);
        }
        if native_compiler_read(directory) {
            compile.render.native_compiler = Known::Known(true);
        }
        if package_set.contains(directory) && !workspace_root(directory) {
            apps.push(directory.clone());
        }
        readings.push(compile);
    }
    if apps.is_empty() {
        return None;
    }
    // Any script of the workspace's that runs Vite with another config, root or mode, a
    // manifest's `babel`, a programmatic build, a tool compiling with Vite, or another compiler
    // of Solid's.
    let files = RepositoryFiles {
        packages,
        configs: Vec::new(),
        code,
    };
    if files.foreign_compile() {
        return None;
    }
    let packages = files.packages;
    // A config that may drop a property read makes the premise fail everywhere: `false`, never
    // the unknown a meet would leave (which keeps the premise).
    let drops = readings
        .iter()
        .any(|reading| reading.render.property_reads_kept == Known::Known(false));
    let mut own: Vec<RenderConfig> = readings
        .iter()
        .map(|reading| reading.render.clone())
        .collect();
    own.sort_unstable_by_key(|render| format!("{render:?}"));
    let mut readings = readings.into_iter();
    let first = readings.next()?;
    let agreed = readings.fold(first, |agreed, reading| Compile {
        render: meet(agreed.render, &reading.render),
        runner: None,
        server_functions: agreed.server_functions && reading.server_functions,
        adds: agreed.adds.or(reading.adds),
    });
    let mut agreed = Compile {
        runner: None,
        ..agreed
    };
    if drops {
        agreed.render.property_reads_kept = Known::Known(false);
    }
    let normalize = |path: &Path| crate::resolve::normalize_path(&path.to_string_lossy());
    let mut packages: Vec<String> = packages.iter().map(|path| normalize(path)).collect();
    packages.sort_unstable();
    let mut apps: Vec<(String, Compile)> = apps
        .iter()
        .map(|directory| (normalize(directory), agreed.clone()))
        .collect();
    apps.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Some(Workspace {
        packages,
        apps,
        readings: own,
    })
}

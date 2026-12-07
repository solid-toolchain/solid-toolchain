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
//!   config, compiles with options of its own; [`names_vite`]);
//! - the root, nor any directory above it, is no workspace's (`pnpm-workspace.yaml`,
//!   `lerna.json`, `nx.json`, `turbo.json`, `rush.json`, a `package.json` with `workspaces`):
//!   another package's app may compile this one's sources;
//! - no other file of a config's name at the root (`vite.ssr.config.ts`,
//!   `vite.config.prod.ts`), and no script of the root's `package.json` runs `vite` with
//!   `--config` (`-c`), another root (a positional argument) or a `--mode` (`-m`; the plugin
//!   compiles `mode: "test"` without hydration): the build may read another;
//! - the `@solidjs/vite-plugin` Node resolves from the root (its `package.json` in a
//!   `node_modules` at the root or above it) is that package, at a release of [`READ_VERSION`]
//!   (`3.0.<n>`, no prerelease):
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
//!   them ([`ENV_KEYS`], [`env_aligned`]). Never for a test runner's compile.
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
//! (`OutputMode::Web`'s, `removed-api`'s) does not read.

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
/// its `resolve` holds only `dedupe` and aliases that match no Solid specifier, and its
/// `build` only keys of [`BUILD_ENV_KEYS`], its bundler options only an `input`.
fn env_aligned(config: &ObjectExpression<'_>) -> bool {
    let only =
        |name: &str, check: &dyn Fn(&ObjectExpression<'_>) -> bool| match property(config, name) {
            Property::Absent => true,
            Property::Value(Expression::ObjectExpression(object)) => check(object),
            Property::Value(_) | Property::Unknown => false,
        };
    plain_properties(config, Some(&ENV_KEYS))
        && only("resolve", &|resolve| super::resolve_clear(resolve))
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
pub fn compile(path: &str, text: &str) -> Option<Compile> {
    let allocator = Allocator::default();
    let source_type = solid_syntax::source_type(path).ok()?;
    let module = solid_syntax::parse_source(&allocator, text, source_type).ok()?;
    let (config, imported) = config_object(&module.program)?;
    if has_proto(config) || !matches!(property(config, "mode"), Property::Absent) {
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
    Some(Compile {
        render,
        runner,
        server_functions,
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

/// Whether a file named `name` may move what [`root_compile`] answers: a config
/// ([`is_host_config_name`]), a manifest (its scripts, its `workspaces`), a workspace's marker,
/// or an ignore file (which configs the walk sees).
pub fn is_host_input(name: &str) -> bool {
    is_host_config_name(name)
        || WORKSPACE_MARKERS.contains(&name)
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

/// Whether nothing but the configs at `root` may compile its modules: no config of Vite or
/// Vitest elsewhere in `repository` and no code file there but the root's configs naming Vite
/// ([`names_vite`]), as the command line walks it (`.gitignore` respected, hidden directories
/// read, `.git` and `node_modules` skipped), and no config of either in a directory above the
/// root.
pub fn sole_vite_app(root: &Path, repository: &Path) -> bool {
    if root.ancestors().skip(1).any(holds_host_config) {
        return false;
    }
    for entry in ignore::WalkBuilder::new(repository)
        .require_git(false)
        .hidden(false)
        .filter_entry(|entry| entry.file_name() != "node_modules" && entry.file_name() != ".git")
        .build()
        .flatten()
    {
        solid_kernel::work::tick();
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let Some(name) = entry.file_name().to_str() else {
            continue;
        };
        let at_root = entry.path().parent() == Some(root);
        if is_host_config_name(name) {
            if !at_root {
                return false;
            }
        } else if code_names_vite(entry.path()) {
            return false;
        }
    }
    true
}

/// Whether `root` or a directory above it is a workspace's root ([`workspace_root`]).
pub fn in_workspace(root: &Path) -> bool {
    root.ancestors().any(workspace_root)
}

/// What the scripts of the `package.json` at `root` say of the configs `vite` and `vitest`
/// read: `(vite, vitest)`, each `true` when a script may run it with another config (or
/// another root), or the manifest is not read.
fn scripts_elsewhere(root: &Path) -> (bool, bool) {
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
/// (`3.0.<n>`: no prerelease, whose `getSolidOptions` may differ, no build metadata).
pub fn read_plugin_installed(root: &Path) -> bool {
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

/// The Vite configs Vite reads in `directory` (by its default names) that exist on disk.
fn configs_in(directory: &Path) -> Vec<PathBuf> {
    VITE_CONFIG_NAMES
        .iter()
        .map(|name| directory.join(name))
        .filter(|path| path.is_file())
        .collect()
}

/// Whether a file of a Vite config's name other than `config` sits in `root` (one a command
/// may name: `vite.ssr.config.ts`), and whether one of Vitest's does.
fn other_configs_at(root: &Path, config: &Path) -> (bool, bool) {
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
    let text = std::fs::read_to_string(&config).ok()?;
    let mut compile = compile(&config.to_string_lossy(), &text)?;
    if other_vitest || script_vitest {
        compile.runner = None;
    }
    Some(compile)
}

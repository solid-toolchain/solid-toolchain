//! The napi option and result types of the `transform*` exports. `index.js` validates and
//! normalizes the options JavaScript passes before they reach these types; `types.d.ts` is the
//! public contract. `rebuilt.rs` turns them into the pipeline's options.

use napi::Either;
use napi_derive::napi;

#[napi(object)]
#[derive(Default)]
pub struct RendererOption {
    pub name: String,
    pub module_name: Option<String>,
    pub elements: Vec<String>,
}

/// The object form of `sourceNames`: which kinds of source name to carry
/// into output. Babel's `SourceNamesConfig`.
#[napi(object)]
#[derive(Default, Clone)]
pub struct SourceNamesOption {
    /// Component owner labels: the tag as written, as `createComponent`'s
    /// third argument.
    pub components: Option<bool>,
    /// Binding effect labels: the element and attribute (or hole) each
    /// compiled effect writes.
    pub bindings: Option<bool>,
    /// Source locations (`file:line:col`, relative to `root`) beside each
    /// emitted name: `createComponent`'s fourth argument, `loc` after
    /// `name` in a binding's options. Only where the name is emitted, and
    /// only with a `filename`.
    pub locations: Option<bool>,
}

#[napi(object)]
#[derive(Default)]
pub struct TransformOptions {
    pub filename: Option<String>,
    /// Project root the `sourceNames.locations` paths are made relative to.
    /// Defaults to the working directory, like `transformDirectives`'s
    /// `root`.
    pub root: Option<String>,
    /// Source syntax routing, matching `@solidjs/babel-plugin`'s `syntax`:
    /// `"auto"` (default) compiles `.tsrx` filenames with the TSRX frontend,
    /// `"jsx"` never does, `"tsrx"` forces TSRX for every file.
    pub syntax: Option<String>,
    /// Runtime module compiled output imports helpers from.
    /// Default `"@solidjs/web"`.
    pub module_name: Option<String>,
    pub generate: Option<String>,
    pub hydratable: Option<bool>,
    pub dev: Option<bool>,
    /// Babel's `sourceNames`: names as written in source, carried into output
    /// so the dev and observe runtimes can label the reactive graph after
    /// minification. `components` emits the source tag name as a third
    /// `createComponent` argument (`createComponent(Home, props, "Home")`) —
    /// DOM and SSR output (SSR keeps the `createComponent` call it would
    /// otherwise inline to `Comp(props)`); not universal or dynamic.
    /// `bindings` names every compiled binding effect by what it writes
    /// (`span.textContent`, `div.class:active`, a hole `div.children`, a
    /// spread `div.spread`) through an options argument on
    /// `effect`/`insert`/`spread`; DOM output only. `locations` adds the
    /// source position (`src/App.tsx:12:5`, `filename` relative to `root`)
    /// beside each emitted name — a fourth `createComponent` argument, `loc`
    /// after `name` in a binding's options — so a console report can point
    /// at the line; nothing without a `filename`. The production runtimes
    /// ignore the names. Defaults to `dev`: unset, every kind is on in dev
    /// and off otherwise; `true`/`false` sets every kind; the object form
    /// picks, and each kind it leaves unspecified follows `dev`. Primitive
    /// names are not a kind here: they come from the standalone
    /// `transformSourceNames` pass the build tool runs on every module.
    pub source_names: Option<Either<bool, SourceNamesOption>>,
    pub source_map: Option<bool>,
    pub context_to_custom_elements: Option<bool>,
    pub delegate_events: Option<bool>,
    pub delegated_events: Option<Vec<String>>,
    pub omit_quotes: Option<bool>,
    pub omit_attribute_spacing: Option<bool>,
    pub inline_styles: Option<bool>,
    /// The reactive wrapper import name (Babel's `effectWrapper: string`).
    /// `false` or `""` disables wrapping; `true`/unset means the default
    /// `"effect"`.
    pub effect_wrapper: Option<Either<bool, String>>,
    pub wrap_conditionals: Option<bool>,
    /// Babel's `lowerShow` (default `!dev`): a `<Show>` that needs no
    /// component compiles to the ternary it renders.
    pub lower_show: Option<bool>,
    /// The memo wrapper import name (Babel's `memoWrapper: string`), with the
    /// same boolean shorthand as `effect_wrapper`. Default `"memo"`.
    pub memo_wrapper: Option<Either<bool, String>>,
    pub static_marker: Option<String>,
    /// Babel's `requireImportSource`: when set, only files carrying a
    /// `@jsxImportSource <value>` comment are transformed; other files are
    /// returned untouched.
    pub require_import_source: Option<String>,
    /// Babel's `validate` (default `true`): warn on template HTML that a
    /// browser would re-parse differently (implied end tags, foster
    /// parenting, nested `<a>`/`<form>`, …).
    pub validate: Option<bool>,
    pub omit_nested_closing_tags: Option<bool>,
    pub omit_last_closing_tag: Option<bool>,
    /// SSR-only (default `true`): a component's props literal with getters
    /// compiles to a module-level constructor with shared getters instead of
    /// an object literal — same own keys, order and descriptors, prototype
    /// `Object.prototype`; a getter is defined only for a read through its
    /// own object (#3511). `false` keeps the literal.
    pub hoist_props: Option<bool>,
    /// Component exports from `moduleName` that are auto-imported.
    /// Default `["For", "Show", "Switch", "Match", "Loading", "Reveal", "Portal", "Repeat", "Dynamic", "Errored"]`.
    pub built_ins: Option<Vec<String>>,
    pub renderers: Option<Vec<RendererOption>>,
    /// The directive the server-function pass extracts on this module (default `"use
    /// server"`), or `false` where no server-function pass runs on it (server functions off,
    /// or their filter leaves the module out): what the lint rules read as server functions.
    pub server_directive: Option<Either<bool, String>>,
    /// Whether TypeScript checks this module when it is JavaScript with no `// @ts-check` or
    /// `// @ts-nocheck`, as the host knows the TypeScript programs that hold it
    /// (`checksJs(path)` answers it). The lint rules that report only what TypeScript accepts
    /// read it. Left out: unknown, where those rules stay silent as in a checked file.
    pub check_js: Option<bool>,
    /// What the host knows of the project beyond this compile, for the lint rules.
    pub render: Option<RenderOption>,
    /// The project's root, whose own files the binding reads for the lint rules as the command
    /// line and the language server read their root's (`crate::project_facts`): whether the
    /// pages' browser checks spelling (a VS Code extension), the packages another JSX runtime
    /// owns (the module's by `filename`), the stylesheets' drag rules. Left out: none read, each
    /// fact what a host without a root has (never the working directory's).
    pub project_root: Option<String>,
    /// Passes to run before the JSX transform, on the same parse and print:
    /// what `transformLazy` and then `transformRefresh` (with this call's
    /// `filename` and `sourceMap`) would have done to the module.
    pub passes: Option<TransformPassesOption>,
    /// Lint rules to run on the compile's own analysis (ARCHITECTURE.md D6): `true` runs every
    /// rule `solid/v2-strict` turns on, as a warning; otherwise eslint-plugin-solid's
    /// configuration as JSON (`index.js` serializes it): a preset name or an array of them,
    /// `{ extends, rules }`, or a map of rule ids to levels, which runs the rules it turns on.
    /// Their diagnostics join the result's `diagnostics` (an `"error"` fails the compile); the
    /// output is the same with or without them.
    pub checks: Option<Either<bool, String>>,
}

/// `transform`'s `passes`: each one present runs, in the order sourceNames, lazy, refresh.
#[napi(object)]
#[derive(Default, Clone)]
pub struct TransformPassesOption {
    /// The reactive-primitive naming pass, with `transformSourceNames`'s `locations`.
    pub source_names: Option<SourceNamesPassOption>,
    /// The `lazy()` module-URL pass (nothing without a `filename`).
    pub lazy: Option<bool>,
    /// The solid-refresh pass, with `transformRefresh`'s options (`jsx: false`).
    pub refresh: Option<RefreshPassOption>,
}

/// `transformSourceNames`'s options other than `filename`, `root` and `sourceMap`, which
/// `transform` gives.
#[napi(object)]
#[derive(Default, Clone)]
pub struct SourceNamesPassOption {
    /// Default `true`, as `transformSourceNames`.
    pub locations: Option<bool>,
}

/// `transformRefresh`'s options other than `filename`, `sourceMap` and `jsx`, which `transform`
/// gives.
#[napi(object)]
#[derive(Default, Clone)]
pub struct RefreshPassOption {
    pub bundler: Option<String>,
    pub fix_render: Option<bool>,
    pub granular: Option<bool>,
    pub import_source: Option<String>,
}

#[napi(object)]
pub struct TransformResult {
    pub code: String,
    pub map: Option<String>,
    /// Extracted TSRX stylesheet output. Absent for ordinary JSX transforms.
    pub css: Option<String>,
    /// Space-separated TSRX scope hashes. Absent when no stylesheet was emitted.
    pub css_hash: Option<String>,
    /// `transform`'s diagnostics as a JSON array (`index.js` parses it into
    /// `TransformResult.diagnostics` or the thrown error's `diagnostics`): offsets in UTF-16
    /// code units of the source. Absent when there are none.
    pub diagnostics: Option<String>,
    /// `transform` failed with this message (the first diagnostic is the error): `index.js`
    /// throws it. Absent on success, and for the other exports, which throw.
    pub error: Option<String>,
    /// A check whose outcome rests on Solid's identity where the host can still ask its resolver
    /// for it (`render.aliases`' `solidAsk`, read as kept) reported something: `diagnostics`
    /// hold only if the resolver keeps Solid's packages in place there, else the host checks
    /// again with the entry opaque. Those checks' errors failed nothing, through any pass; every
    /// other check's fail the compile as without the entry. Absent otherwise.
    pub identity_read: Option<bool>,
}

/// A runtime import override, mirroring the Babel plugin's
/// `ImportDefinition` (`kind: "named" | "default"`).
#[napi(object)]
#[derive(Default, Clone)]
pub struct DirectiveImportOption {
    pub kind: Option<String>,
    pub name: Option<String>,
    pub source: String,
}

#[napi(object)]
#[derive(Default, Clone)]
pub struct TransformDirectivesOptions {
    pub filename: Option<String>,
    /// Project root; function IDs hash the root-relative path so client and
    /// server builds of the same checkout agree on every ID without baking
    /// machine-specific absolute paths into the output.
    pub root: Option<String>,
    /// `"server"` keeps the module and registers extracted functions;
    /// `"client"` replaces them with reference proxies.
    pub mode: Option<String>,
    /// `"development"` passes the function name to the runtime for
    /// devtools; ids themselves are identical across envs.
    pub env: Option<String>,
    /// The directive text. Default `"use server"`.
    pub directive: Option<String>,
    pub source_map: Option<bool>,
    /// Runtime import for `registerServerReference` (server output).
    pub register: Option<DirectiveImportOption>,
    /// Runtime import for `createServerReference` (both outputs).
    pub create: Option<DirectiveImportOption>,
}

/// One extracted server function, for the bundler plugin's manifest.
#[napi(object)]
pub struct ServerFunctionMeta {
    /// The wire ID (`<name>-<hash>[-<ordinal>]`).
    pub id: String,
    /// The dotted binding path that names the function, such as
    /// `handlers.save`. `anonymous` when no enclosing binding applies.
    pub name: String,
    /// Export names bound to this function (module-level directives only;
    /// empty for function-level extractions).
    pub exports: Vec<String>,
}

#[napi(object)]
pub struct TransformDirectivesResult {
    pub code: String,
    pub map: Option<String>,
    /// Whether the pass transformed anything — mirrors the Babel
    /// implementation's `valid` flag; callers should keep the original
    /// module when false.
    pub valid: bool,
    pub functions: Vec<ServerFunctionMeta>,
}

#[napi(object)]
#[derive(Default, Clone)]
pub struct TransformLazyOptions {
    /// Mirrors the Babel plugin: without a filename the pass is a no-op
    /// (the placeholder is only useful to a bundler resolving relative to a
    /// module id).
    pub filename: Option<String>,
    pub source_map: Option<bool>,
}

#[napi(object)]
#[derive(Default, Clone)]
pub struct TransformRefreshOptions {
    /// Used for `location` metadata (relative to `root`) and to pick the
    /// parser dialect. Without it no locations are emitted.
    pub filename: Option<String>,
    /// Project root the `location` paths are made relative to; the working
    /// directory when unset, like the Babel plugin.
    pub root: Option<String>,
    /// `"vite" | "standard"` (default `"standard"`) — the runtime modes
    /// `solid-js/refresh` knows: `import.meta.hot`, or the `module.hot` /
    /// `import.meta.webpackHot` shape (webpack, Rspack) the runtime probes
    /// itself.
    pub bundler: Option<String>,
    /// Wrap top-level `render()`/`hydrate()` calls (imported from
    /// `@solidjs/web`) with `hot.dispose` cleanup. Default `true`.
    pub fix_render: Option<bool>,
    /// Emit per-component `signature`/`dependencies` metadata for granular
    /// HMR. Default `true`.
    pub granular: Option<bool>,
    /// The Babel plugin's JSX-granularity mode. Only `false` is supported by
    /// the native port (vite-plugin-solid always passes `false`); validated
    /// in `index.js`.
    pub jsx: Option<bool>,
    /// Module the runtime helpers are imported from. Default
    /// `"solid-refresh"`; set to `"solid-js/refresh"` for the Solid core
    /// entry (same frozen ABI).
    pub import_source: Option<String>,
    pub source_map: Option<bool>,
}

#[napi(object)]
#[derive(Default, Clone)]
pub struct TransformSourceNamesOptions {
    /// Decides the source type (`.ts`, `.tsx`, `.js`, `.jsx`); TSX without
    /// one. Also the file the `loc` strings name: without one no `loc` is
    /// written.
    pub filename: Option<String>,
    /// Write `loc` (`src/store.ts:3:22`, the call's position) after `name`.
    /// Default `true`: the pass only ever runs for the dev and observe
    /// postures.
    pub locations: Option<bool>,
    /// Project root the `loc` paths are made relative to; the working
    /// directory when unset.
    pub root: Option<String>,
    pub source_map: Option<bool>,
}

/// `render`: what the host knows of the project beyond the compile (`solid_semantic::host`).
#[napi(object)]
#[derive(Clone, Debug, Default)]
pub struct RenderOption {
    /// Whether any server render exists (Vite plugin `ssr` or `start`).
    pub server_render: Option<bool>,
    /// The runtime server code runs on (`node`, `webworker`, ...).
    pub server_runtime: Option<String>,
    /// Whether the server may run with DOM globals something installs (a DOM installer among
    /// the project's packages, a preload, a shim): `false` only as the project's attestation of
    /// a DOM-free server (#291).
    pub server_installs_dom: Option<bool>,
    /// Whether the browser the pages render in checks spelling (`solid-check.json`'s
    /// `render.spellChecker`): `false` where it checks none. `projectRoot`'s manifests make it
    /// `false` for a VS Code extension, whatever this says.
    pub spell_checker: Option<bool>,
    /// The bundler's import aliases, in order: a string `find` and its `replacement`, a regular
    /// expression's `regex` (its source) and `flags`, or `opaque: true` (with `solidAsk: true`
    /// when the host can ask its resolver whether it keeps Solid's packages where they are).
    pub aliases: Option<Vec<AliasOption>>,
}

/// One `render.aliases` entry (validated in `index.js`): `{ find, replacement }` strings,
/// `{ regex, flags }` (a `RegExp` `find`'s source and flags), or `{ opaque: true }` (an entry
/// the host cannot describe: a custom resolver), with `solidAsk: true` when the host can ask its
/// own resolver whether it keeps Solid's packages where they are (`Alias::OpaqueSolidAsk`, read
/// as kept: the result's `identityRead` says whether the checks read it).
#[napi(object)]
#[derive(Clone, Debug)]
pub struct AliasOption {
    pub find: Option<String>,
    pub replacement: Option<String>,
    pub regex: Option<String>,
    pub flags: Option<String>,
    pub opaque: Option<bool>,
    pub solid_ask: Option<bool>,
}

impl RenderOption {
    pub(crate) fn config(self) -> solid_compile::host::RenderConfig {
        use solid_compile::host::{Alias, Known, RenderConfig};
        RenderConfig {
            server_render: self.server_render.into(),
            server_runtime: self.server_runtime.into(),
            server_installs_dom: self.server_installs_dom.into(),
            spell_checker: self.spell_checker.into(),
            // An entry that is none of them (a binding called without `index.js`): opaque.
            aliases: Known::from(self.aliases.map(|aliases| {
                aliases
                    .into_iter()
                    .map(|alias| match alias {
                        AliasOption {
                            find: Some(find),
                            replacement: Some(replacement),
                            regex: None,
                            opaque: None | Some(false),
                            ..
                        } => Alias::Text { find, replacement },
                        AliasOption {
                            regex: Some(source),
                            flags,
                            find: None,
                            opaque: None | Some(false),
                            ..
                        } => Alias::Regex {
                            source,
                            flags: flags.unwrap_or_default(),
                        },
                        AliasOption {
                            opaque: Some(true),
                            solid_ask: Some(true),
                            find: None,
                            regex: None,
                            ..
                        } => Alias::OpaqueSolidAsk,
                        _ => Alias::Opaque,
                    })
                    .collect()
            })),
            ..RenderConfig::UNKNOWN
        }
    }
}

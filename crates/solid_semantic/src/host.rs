//! What the host knows of the project around a module: two facts every rule reads, never a
//! rule-local copy (ARCHITECTURE.md D6, D12; `docs/lint-design.md`).
//!
//! - **TypeScript coverage** ([`TypeScope`]): whether TypeScript checks the file. A rule that
//!   leaves to TypeScript what it reports (D12) asks it, and treats [`TypeScope::Unknown`] as
//!   [`TypeScope::Checked`]: it reports only what TypeScript would not, whatever the answer.
//! - **Host render configuration** ([`RenderConfig`]): what the project builds (output mode,
//!   hydration, whether a server render exists, the server runtime, the server-function
//!   directive, import aliases, development or production, the effect wrapper, Vite's
//!   `import.meta.env` flags). Each field is [`Known`] or
//!   [`Known::Unknown`]; a rule whose premise is a field reports only when it is known.
//!
//! Neither is a fact any analysis computes from the tree: they come in through
//! [`crate::AnalysisOptions::host`], and no fact or plan reads them, so two analyses that differ
//! only in them are the same analysis (a compile's cache keys on
//! [`crate::AnalysisOptions::facts_key`]).

use oxc_ast::ast::Program;

/// Whether TypeScript checks a file (D12): three-valued, since a host may not know.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TypeScope {
    /// TypeScript checks the file: a TypeScript dialect, JavaScript under `// @ts-check`, or
    /// JavaScript that a program with an effective `checkJs` holds.
    Checked,
    /// It does not: `// @ts-nocheck` as the last pragma, or JavaScript that the host knows no
    /// checking program holds.
    Unchecked,
    /// The host cannot tell (JavaScript with no pragma, and no or partial knowledge of the
    /// TypeScript programs). A rule that leaves checked files to TypeScript is silent where it
    /// would be in a checked file.
    #[default]
    Unknown,
}

impl TypeScope {
    /// The scope of `program`: its last leading pragma as TypeScript reads it
    /// ([`crate::pragmas::ts_check`]) decides; else a TypeScript dialect (`.ts`, `.tsx`, `.mts`,
    /// `.cts`, and `.tsrx` lowered to TSX) is checked; else (JavaScript with no pragma) the
    /// host's knowledge of the programs that hold the file, `programs`.
    pub fn of(program: &Program<'_>, programs: TypeScope) -> TypeScope {
        Self::of_asking(program, || programs)
    }

    /// [`TypeScope::of`], asking `programs` only for JavaScript with no pragma (a host's
    /// answer may cost a search of the workspace's configs: [`Host::programs`]).
    pub fn of_asking(program: &Program<'_>, programs: impl FnOnce() -> TypeScope) -> TypeScope {
        Self::of_file(program).unwrap_or_else(programs)
    }

    /// What the file alone decides of [`TypeScope::of`] (its last leading pragma, its
    /// dialect): `None` for JavaScript with no pragma, which the host's answer decides;
    /// [`TypeScope::Unknown`] where a comment spelled like a pragma, not canonically, may be
    /// read by one TypeScript version and not another ([`crate::pragmas::ambiguous`]).
    pub fn of_file(program: &Program<'_>) -> Option<TypeScope> {
        if crate::pragmas::ambiguous(program) {
            return Some(TypeScope::Unknown);
        }
        match crate::pragmas::ts_check(program) {
            Some(true) => Some(TypeScope::Checked),
            Some(false) => Some(TypeScope::Unchecked),
            None if program.source_type.is_typescript() => Some(TypeScope::Checked),
            None => None,
        }
    }

    /// Whether TypeScript may check the file: [`TypeScope::Checked`] or
    /// [`TypeScope::Unknown`]. A rule that leaves checked files to TypeScript reads this.
    pub fn may_be_checked(self) -> bool {
        self != TypeScope::Unchecked
    }

    /// A stable spelling, for caches and the tools' options.
    pub fn as_str(self) -> &'static str {
        match self {
            TypeScope::Checked => "checked",
            TypeScope::Unchecked => "unchecked",
            TypeScope::Unknown => "unknown",
        }
    }

    /// A host's boolean answer, `None` when it has none.
    pub fn from_option(checked: Option<bool>) -> TypeScope {
        match checked {
            Some(true) => TypeScope::Checked,
            Some(false) => TypeScope::Unchecked,
            None => TypeScope::Unknown,
        }
    }
}

/// [`RenderConfig::uninstrumented`]: per premise of Solid 2.0.4's runtime the facts read
/// ([`crate::instrumentation::Premise`]), whether a module of the program reaches a hook that
/// breaks it. `Known(false)` refutes it (a host read a module that reaches one: an
/// `enableExternalSource` bridge, a write hook, a read watch, a diagnostics listener);
/// `Known(true)` and `Unknown` leave it to the premise of an ordinary program, which installs
/// none (the owner's ruling of 2026-12-10: a project whose packages are not installed, a host
/// that reads no other module).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Uninstrumented {
    /// [`crate::instrumentation::Premise::Write`]: every compute function runs as written, and
    /// Solid's owned-scope guard sees each write.
    pub write: Known<bool>,
    /// [`crate::instrumentation::Premise::Warn`]: a development warning runs no code that may
    /// throw (a store write outside its setter completes).
    pub warn: Known<bool>,
    /// [`crate::instrumentation::Premise::Read`]: a read of a signal or a store runs no code.
    pub read: Known<bool>,
    /// Review 10 of lane B, B5: the premises a module of the program certainly breaks by a hook
    /// it installs (a positive installation shape: a leading `enableExternalSource(…)` bridge,
    /// `solid_semantic::instrumentation::installed`; it wraps computations alone, so a
    /// consumer withdraws only a compute's report with it: review 12 of lane B, R12-1), within
    /// the refuted ones. A `Known(false)` premise outside it is one a module may break (a hook
    /// escaping as a value, a facade, a load of Solid's module, a Babel configuration): it keeps
    /// every proof that stands on the premise from adding a report, and withdraws none; only an
    /// installed one withdraws a report `main` makes.
    pub installed: crate::instrumentation::Premises,
    /// Review 11 of lane B, B7 and B8: the program may run code other than its sources as read
    /// (a Babel configuration may compile them into anything; an HTML page loads code the host
    /// did not read): every rule gives `main`'s answer, no candidate added and no report
    /// withdrawn on any fact the host reads ([`Uninstrumented::MAYBE`]).
    pub opaque: bool,
}

impl Uninstrumented {
    /// Nothing proven.
    pub const UNKNOWN: Uninstrumented = Uninstrumented {
        write: Known::Unknown,
        warn: Known::Unknown,
        read: Known::Unknown,
        installed: crate::instrumentation::Premises::NONE,
        opaque: false,
    };
    /// Every premise refuted (a host read a module that installs every hook).
    pub const REFUTED: Uninstrumented = Uninstrumented {
        write: Known::Known(false),
        warn: Known::Known(false),
        read: Known::Known(false),
        installed: crate::instrumentation::Premises::ALL,
        opaque: false,
    };
    /// Every premise one a module may break, none installed (review 10 of lane B, B5 and B8: a
    /// hook escaping as a value, a Babel configuration): no proof stands on a premise, and no
    /// report is withdrawn for one (`main`'s answer).
    pub const MAYBE: Uninstrumented = Uninstrumented {
        write: Known::Known(false),
        warn: Known::Known(false),
        read: Known::Known(false),
        installed: crate::instrumentation::Premises::NONE,
        opaque: true,
    };
    /// Every premise proven (a twin's host: the module and Solid alone).
    pub const PROVEN: Uninstrumented = Uninstrumented {
        write: Known::Known(true),
        warn: Known::Known(true),
        read: Known::Known(true),
        installed: crate::instrumentation::Premises::NONE,
        opaque: false,
    };

    /// The proof of `premise`.
    pub fn get(&self, premise: crate::instrumentation::Premise) -> &Known<bool> {
        use crate::instrumentation::Premise;
        match premise {
            Premise::Write => &self.write,
            Premise::Warn => &self.warn,
            Premise::Read => &self.read,
        }
    }

    /// Whether `premise` holds: no host refuted it (`Known(false)`).
    pub fn proven(&self, premise: crate::instrumentation::Premise) -> bool {
        *self.get(premise) != Known::Known(false)
    }

    /// Whether a module of the program certainly installs a hook breaking `premise`
    /// ([`Uninstrumented::installed`], review 10 of lane B, B5): only this withdraws a report.
    pub fn installs(&self, premise: crate::instrumentation::Premise) -> bool {
        !self.opaque && *self.get(premise) == Known::Known(false) && self.installed.breaks(premise)
    }

    /// `self`'s known premises, then `under`'s.
    pub fn or(self, under: Uninstrumented) -> Uninstrumented {
        use crate::instrumentation::{Premise, Premises};
        // Each premise's installation from whichever side's answer is kept.
        let mut installed = Premises::NONE;
        for (premise, bit) in [
            (Premise::Write, Premises::WRITE),
            (Premise::Warn, Premises::WARN),
            (Premise::Read, Premises::READ),
        ] {
            let from = if self.get(premise).known().is_some() {
                &self
            } else {
                &under
            };
            if from.installed.breaks(premise) {
                installed = installed.with(bit);
            }
        }
        Uninstrumented {
            write: self.write.or(under.write),
            warn: self.warn.or(under.warn),
            read: self.read.or(under.read),
            installed,
            opaque: self.opaque || under.opaque,
        }
    }

    /// Each premise kept where `self` and `other` agree, unknown elsewhere.
    pub fn meet(self, other: &Uninstrumented) -> Uninstrumented {
        let same = |a: Known<bool>, b: &Known<bool>| if a == *b { a } else { Known::Unknown };
        Uninstrumented {
            write: same(self.write, &other.write),
            warn: same(self.warn, &other.warn),
            read: same(self.read, &other.read),
            installed: self.installed.and(other.installed),
            opaque: self.opaque || other.opaque,
        }
    }
}

/// A piece of host configuration: known, or not.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Known<T> {
    Known(T),
    #[default]
    Unknown,
}

impl<T> Known<T> {
    pub fn known(&self) -> Option<&T> {
        match self {
            Known::Known(value) => Some(value),
            Known::Unknown => None,
        }
    }

    pub fn is_known(&self) -> bool {
        matches!(self, Known::Known(_))
    }

    /// `self` where it is known, else `other` (a setting over a default).
    pub fn or(self, other: Known<T>) -> Known<T> {
        match self {
            Known::Known(_) => self,
            Known::Unknown => other,
        }
    }
}

impl<T> From<Option<T>> for Known<T> {
    fn from(value: Option<T>) -> Self {
        value.map_or(Known::Unknown, Known::Known)
    }
}

/// The renderer the JSX compiles for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum OutputMode {
    Dom,
    Ssr,
    /// The DOM's in the client build and the server's in the server build: each build compiles
    /// the module for itself, as Solid's Vite plugin does (a project host that read the plugin's
    /// options in the project's Vite config; a compile always knows which one it is). Every
    /// native element is the DOM's or the server's HTML; which of the two lays a module out
    /// depends on the build that loads it.
    Web,
    /// A custom renderer (`moduleName`) lays out every native element.
    Universal,
    /// The DOM renderer lays out the native tags listed (as written); the universal renderer
    /// every other.
    Dynamic(Vec<String>),
}

impl OutputMode {
    /// Whether `tag`, a native element, is the DOM's (or the server's HTML).
    pub fn dom_tag(&self, tag: &str) -> bool {
        match self {
            OutputMode::Dom | OutputMode::Ssr | OutputMode::Web => true,
            OutputMode::Universal => false,
            OutputMode::Dynamic(elements) => elements.iter().any(|element| element == tag),
        }
    }
}

/// An import alias the host's bundler applies before resolution (Vite's `resolve.alias`), in
/// its place in the order (the first that matches applies).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Alias {
    /// A specifier equal to `find`, or starting with `find` and `/`, has `find` replaced.
    Text { find: String, replacement: String },
    /// A regular expression's `find`, as JavaScript spells it (`RegExp.prototype.source` and
    /// `flags`): which specifiers it can match is [`Alias::prefixes`]' answer. Vite adds
    /// `/^\/?@vite\/env/` and `/^\/?@vite\/client/` to every config.
    Regex { source: String, flags: String },
    /// An entry the host cannot describe (a `customResolver`, a `find` or a `replacement` of
    /// another kind): it may send any specifier anywhere.
    Opaque,
    /// An entry the host cannot describe (another plugin's `resolveId` hook) that its own
    /// resolver can show, on request, keeps Solid's packages where they are. Read as keeping
    /// them (Solid's identity stands; anything else may still go anywhere, so a stylesheet
    /// import is not closed data: [`crate::calls::Host::bundled`] stays off) by a compile that
    /// then says whether a check whose outcome rests on that reported something, and keeps
    /// those checks' diagnostics apart (`solid_check::identity_rules`): the host asks its
    /// resolver only for such a module, and compiles it again with the entry [`Alias::Opaque`]
    /// when the answer is no (the Vite plugin: `solid-identity.ts`, #86). Only for a host that
    /// decides so; never in a project's configuration.
    OpaqueSolidAsk,
}

/// Why a regular expression's matches are not bounded ([`Alias::prefixes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unbounded {
    /// It has a flag (`i` folds case, `m` moves `^`, `y` and `g` make `test` depend on the
    /// last match).
    Flags,
    /// It does not start with `^`: it matches anywhere in a specifier.
    Unanchored,
    /// An alternation (`|`) somewhere: a branch may not be anchored.
    Alternation,
    /// Nothing literal follows the `^` (`^.*`, `^[a-z]`, `^(?:…)`).
    NoLiteral,
    /// More optional characters than [`Alias::MAX_PREFIXES`] spellings hold.
    TooManySpellings,
}

impl Alias {
    /// The most spellings [`Alias::prefixes`] lists.
    pub const MAX_PREFIXES: usize = 8;

    /// What every specifier this alias can apply to starts with: a string `find` itself; for a
    /// regular expression, the literal text that must follow its `^`, in each spelling its
    /// optional characters allow (`^\/?@vite\/env`: `@vite/env` and `/@vite/env`), read off
    /// its source without running it. Only this much is read: no flags, a leading `^`, then
    /// characters that match themselves (a `\` before punctuation included), each optionally
    /// followed by `?` or `??`; reading stops at anything else (a class, a group, a dot, `$`,
    /// a character a quantifier repeats), and what was read by then is the prefix. An
    /// alternation anywhere, a flag, no `^` or no literal is [`Unbounded`]: the alias may match
    /// any specifier. Linear in the source.
    pub fn prefixes(&self) -> Result<Vec<String>, Unbounded> {
        let (source, flags) = match self {
            Alias::Text { find, .. } => return Ok(vec![find.clone()]),
            Alias::Regex { source, flags } => (source, flags),
            Alias::Opaque | Alias::OpaqueSolidAsk => {
                return Err(Unbounded::NoLiteral);
            }
        };
        if !flags.is_empty() {
            return Err(Unbounded::Flags);
        }
        let Some(rest) = source.strip_prefix('^') else {
            return Err(Unbounded::Unanchored);
        };
        // An alternation at any depth (in a class it is a literal: refused all the same).
        if rest.contains('|') {
            return Err(Unbounded::Alternation);
        }
        let mut prefixes = vec![String::new()];
        let mut characters = rest.chars().peekable();
        loop {
            let literal = match characters.next() {
                Some('\\') => match characters.next() {
                    // An identity escape: punctuation only (`\d`, `\b`, `\1`, `\x41`, `\u…`,
                    // `\p{…}` and `\k<…>` are a letter or a digit).
                    Some(escaped) if escaped.is_ascii_punctuation() => escaped,
                    _ => break,
                },
                Some('.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '^' | '$')
                | None => break,
                Some(literal) => literal,
            };
            match characters.peek() {
                // Repeated or counted: the character may be absent or many.
                Some('*' | '+' | '{') => break,
                Some('?') => {
                    characters.next();
                    // `??` (lazy): the same two spellings.
                    if characters.peek() == Some(&'?') {
                        characters.next();
                    }
                    if prefixes.len() * 2 > Self::MAX_PREFIXES {
                        return Err(Unbounded::TooManySpellings);
                    }
                    let with: Vec<String> = prefixes
                        .iter()
                        .map(|prefix| {
                            let mut with = prefix.clone();
                            with.push(literal);
                            with
                        })
                        .collect();
                    prefixes.extend(with);
                }
                _ => {
                    for prefix in &mut prefixes {
                        prefix.push(literal);
                    }
                }
            }
        }
        if prefixes.iter().any(String::is_empty) {
            return Err(Unbounded::NoLiteral);
        }
        Ok(prefixes)
    }
}

/// What the project builds (see the module documentation). Every field [`Known::Unknown`] by
/// default ([`RenderConfig::UNKNOWN`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RenderConfig {
    /// The output mode the project's client code compiles to (in a compile: the compile's own).
    pub generate: Known<OutputMode>,
    /// Whether the output hydrates server-rendered markup.
    pub hydratable: Known<bool>,
    /// Whether any server render exists (Vite plugin `ssr`, `start`, an SSR transform).
    pub server_render: Known<bool>,
    /// The runtime server code runs on (`node`, `webworker`, `workerd`, `bun`, `deno`, ...).
    pub server_runtime: Known<String>,
    /// Whether the server may run with browser globals something installs on its global object
    /// (a DOM implementation among the project's packages, a module its start command
    /// preloads, a hand-written shim): `Known(false)` only where the project attests a DOM-free
    /// server (`render.serverInstallsDom: false`, a compile's option; #291) and its manifests
    /// name no known DOM installer (`solid_project`'s `Config::with_server_installs`, which
    /// turns it `Known(true)` then). No host infers absence. No server runtime Solid 2.0.4 publishes a condition for
    /// defines `document`; this is the other half of "it is missing there".
    pub server_installs_dom: Known<bool>,
    /// The directive the server-function pass extracts on the module, `None` when no pass runs
    /// on it (server functions off, or their filter leaves the module out).
    pub server_directive: Known<Option<String>>,
    /// The bundler's import aliases, in order (the first that matches applies). Unknown when
    /// no bundler's configuration reached the checker (the command line): the host's premise
    /// then stands alone ([`crate::calls::Host::SOLID`]). A bundler host always knows them,
    /// with [`Alias::Opaque`] for an entry it cannot describe ([`Alias::OpaqueSolidAsk`] when
    /// it can ask its own resolver whether the entry keeps Solid's packages where they are).
    pub aliases: Known<Vec<Alias>>,
    /// A development build (`dev`), or production.
    pub dev: Known<bool>,
    /// Vite compiles the module and replaces `import.meta.env.SSR` with `true` in the server
    /// build and `false` in the client build (and `DEV`, `PROD` as `dev` says, where it is
    /// known): a project host's reading of the one Vite config that compiles it, with nothing
    /// in it that may replace a flag or move Solid's resolution in one environment
    /// (`solid_project::builds::compile`). Never a test runner's module (whose runner picks
    /// the environment). Only `Known(true)` attests anything.
    pub vite_env: Known<bool>,
    /// Whether a module of the program reaches one of Solid 2.0.4's runtime hooks that breaks a
    /// premise, per premise ([`Uninstrumented`], [`crate::instrumentation::Premise`]): a
    /// project host's reading of every module the program may load, its own and every
    /// installed package's, and of what its development server injects. What a module's own
    /// code may install it sees itself; this says whether another module installs one before
    /// or while it runs. Only `Known(false)` refutes a premise: the CLI host reads the program
    /// (`solid_project::instrumentation::program`) and stamps it into every render a module may
    /// be checked under; the napi and LSP hosts leave it Unknown (a follow-up: review 8 of
    /// lane B, B7, `docs/rules/no-write-in-pure-computation.md`), an ordinary program's premise (the owner's ruling of 2026-12-10: no program pollutes a
    /// built-in, compiles code from strings or edits Solid's internals).
    pub uninstrumented: Uninstrumented,
    /// Whether the compiler binds reactive values in an effect (`effectWrapper`, on by
    /// default): with it off, every value is written once and nothing is run again.
    pub effect_wrapper: Known<bool>,
    /// The module's JSX is compiled by the native `@solidjs/compiler` at 2.0.3, the release
    /// read, as `@solidjs/vite-plugin` 3.0.x runs it by default (no `compiler: "babel"`): a
    /// project host's reading of the one config that compiles it
    /// (`solid_project::builds::compile`). Its output agrees with this compiler's on what the
    /// rules read of a quoted attribute's text (references decoded, backslashes kept) and of a
    /// folded `<textarea>` value (kept raw), twins
    /// `crates/solid_equiv/tests/native_compiler.rs`. Only `Known(true)` attests anything.
    pub native_compiler: Known<bool>,
    /// The static marker the compiler reads (`staticMarker`): known only where the host attests
    /// it (a compile's own option; a project's `staticMarker`; a Vite config read whole, which
    /// passes none, so the compiler's default). The analysis reads its own
    /// (`AnalysisOptions::static_marker`); where this does not say that one is the build's,
    /// a module a marker may change is not checked (`solid_check`'s `run_typed`).
    pub static_marker: Known<String>,
    /// The components the compiler imports for an unbound tag (`builtIns`), attested as
    /// [`RenderConfig::static_marker`] is (the analysis's own: `AnalysisOptions::built_ins`).
    pub built_ins: Known<Vec<String>>,
    /// Whether the production build keeps a property read whose value is unused, so that a
    /// read of `null` or `undefined` still throws there (research D2's premise, W5):
    /// `Known(false)` where the project's Vite config may opt into deleting it (Rollup's or
    /// Rolldown's `treeshake.propertyReadSideEffects: false`, a minifier's `pure_getters`, the
    /// `smallest` preset; `solid_project`'s `Config::with_vite`), `Known(true)` where a Vite
    /// config read whole names no option of the build's optimizer but `minify` (Oxc's and
    /// esbuild's defaults keep the read; `solid_project::builds::compile`). Unknown otherwise,
    /// where the premise stands alone.
    pub property_reads_kept: Known<bool>,
    /// The build that runs this module ([`Build`]), which picks the entry of Solid's packages
    /// it runs, or why the host does not know it ([`Unbuilt`]). A compile knows its own
    /// (`generate`: the DOM's is the client build's, `ssr` the server build's;
    /// `solid_compile`); a project host knows it only for a project that has no server render,
    /// where what it resolves for picks the entry ([`RenderConfig::resolved_with`]). Read
    /// through [`RenderConfig::module_build`].
    pub build: Result<Build, Unbuilt>,
}

impl Default for RenderConfig {
    fn default() -> Self {
        RenderConfig::UNKNOWN
    }
}

/// Which of Solid 2.0.4's builds runs a module: which entry of `solid-js` its imports load
/// (the package's `exports`, `solid-js/package.json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Build {
    /// The client build: `solid-js`'s browser entry (`dist/solid.js`, `solid.dev.js`), what a
    /// bundler's client environment resolves (Vite's `browser` condition).
    Client,
    /// The server build: `solid-js`'s server entry (`dist/server.js`), under the `worker`,
    /// `deno` or `node` condition.
    Server,
}

/// What a project resolves for ([`Build::of_resolution`]): it decides a resolver's default
/// `exports` conditions, and which conditions hold whatever the project lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Platform {
    /// A bundle for the browser. By default `solid`, `browser`, `import`, `module`, `default`
    /// (and the `browser` field).
    #[default]
    Browser,
    /// Node (or a runtime that resolves as it does: Bun). By default `solid`, `node`, `import`,
    /// `module`, `default`; `node` holds whatever conditions are listed, as Node adds its own
    /// to `--conditions`.
    Node,
}

impl Platform {
    pub fn parse(name: &str) -> Option<Platform> {
        match name {
            "browser" => Some(Platform::Browser),
            "node" | "ssr" | "server" => Some(Platform::Node),
            _ => None,
        }
    }
}

/// Conditions that name a server runtime and are no key of `solid-js`'s `exports` (the
/// WinterCG runtime keys, less the four Solid lists and `react-native`): a runtime that sets
/// one resolves with conditions of its own beside it (Bun adds `node`, Cloudflare's `workerd`
/// comes with `worker` and `browser`), which a resolver given the one name does not know.
const RUNTIME_CONDITIONS: [&str; 13] = [
    "alinode",
    "azion",
    "bun",
    "edge-light",
    "edge-routine",
    "electron",
    "fastly",
    "kiesel",
    "lagon",
    "moddable",
    "netlify",
    "wasmer",
    "workerd",
];

impl Build {
    /// The build `solid-js` 2.0.4 resolves to for a project that resolves for `platform` with
    /// the `conditions` it lists (`None`: the platform's defaults), or why that is not known.
    /// The package's `exports` lists `worker`, `browser`, `deno`, `node`, then `development`,
    /// `observe` and `default` (the browser entry, `dist/solid.js`), and the first key that
    /// holds wins, whatever the order they are listed in. Executed against the package under
    /// Node 26 and Bun 1.4 (`solid_equiv`'s `no_single_arg_create_effect`):
    ///
    /// - `worker` listed: the server entry, under either platform.
    /// - `browser` listed (and no `worker`): the browser entry, under Node too
    ///   (`node --conditions=browser` loads `dist/solid.js`).
    /// - [`Platform::Node`] otherwise: the server entry. Node resolves with `node` whatever
    ///   `--conditions` adds, so `--conditions=development` alone is `dist/server.dev.js`.
    /// - [`Platform::Browser`] with its defaults, or with conditions that name no runtime
    ///   (`development`, `production`, `react-native`): the browser entry (`default`).
    /// - [`Platform::Browser`] with `node`, `deno` or another runtime's condition and no
    ///   `browser`: not known ([`Unbuilt::Conditions`]). The two say different things: a
    ///   browser bundler adds `browser` to what it is given (esbuild), which wins; the runtime
    ///   named resolves the server entry.
    pub fn of_resolution<S: AsRef<str>>(
        platform: Platform,
        conditions: Option<&[S]>,
    ) -> Result<Build, Unbuilt> {
        let has = |name: &str| {
            conditions.is_some_and(|conditions| {
                conditions
                    .iter()
                    .any(|condition| condition.as_ref() == name)
            })
        };
        if has("worker") {
            return Ok(Build::Server);
        }
        if has("browser") {
            return Ok(Build::Client);
        }
        match platform {
            Platform::Node => Ok(Build::Server),
            Platform::Browser
                if has("node")
                    || has("deno")
                    || RUNTIME_CONDITIONS.iter().any(|name| has(name)) =>
            {
                Err(Unbuilt::Conditions)
            }
            Platform::Browser => Ok(Build::Client),
        }
    }
}

/// Why the build that runs a module is not known ([`RenderConfig::module_build`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unbuilt {
    /// A universal renderer's output (`generate: "universal"`, or `"dynamic"`, whose tags
    /// outside its DOM list are the universal renderer's): where it runs, and which of Solid's
    /// entries it loads, is the renderer's.
    Universal,
    /// A project whose output mode is the server's (`generate: "ssr"`): it has a server
    /// build, and the project host does not know which modules each build loads.
    ServerOutput,
    /// The project has a server render: a module may be loaded by the server build alone (a
    /// helper only the server entry imports), and the project host's configuration does not
    /// say which modules each build loads (its module graph may prove it per module:
    /// [`Host::asks_loaded`]).
    ServerRender,
    /// The host does not say whether a server render exists (a command line or editor with
    /// no `render.serverRender`), or what it resolves for.
    Unstated,
    /// The project's platform and the conditions it lists pick different entries of
    /// `solid-js` ([`Build::of_resolution`]: a browser platform with `node`, `deno` or another
    /// runtime's condition).
    Conditions,
    /// The module is a test runner's ([`test_module`]): the runner's environment picks the
    /// entry (Vitest's `environment: "node"` resolves Solid's server entries, `jsdom` the
    /// browser's), and the project host reads no runner's configuration.
    TestRunner,
}

/// Some packages that install DOM globals (`document`, `window`) on the global object when a
/// module loads or calls them: jsdom and its registrars, happy-dom (and every `@happy-dom/`
/// package: its global registrator), linkedom, domino. A server that loads one may define
/// `document` ([`RenderConfig::server_installs_dom`]). Not every one (`browser-env`,
/// `basichtml`, `happy-dom-without-node`, #291): it overrides a project's attestation of a
/// DOM-free server, and never stands in for one.
pub const DOM_INSTALLERS: [&str; 6] = [
    "jsdom",
    "happy-dom",
    "linkedom",
    "global-jsdom",
    "jsdom-global",
    "domino",
];

/// Whether the import specifier or package name `specifier` names a package of
/// [`DOM_INSTALLERS`] (or one of its subpaths).
pub fn dom_installer(specifier: &str) -> bool {
    let package = specifier.split('/').next().unwrap_or_default();
    specifier.starts_with("@happy-dom/") || DOM_INSTALLERS.contains(&package)
}

/// Whether the file at `path` is one a test runner loads by its default patterns, whatever
/// the project's build: Vitest's and Jest's `*.test.*` and `*.spec.*`, Jest's `__tests__`
/// directories, Node's runner's `*-test.*`, `*_test.*`, `test-*.*`, `test.*` and `test`
/// directories, Bun's `*_test.*` and `*_spec.*`, Deno's `*_test.*`. By its name alone: a
/// runner's own `include` is not read.
pub fn test_module(path: &str) -> bool {
    let (directories, file) = path.rsplit_once(['/', '\\']).unwrap_or(("", path));
    if directories
        .split(['/', '\\'])
        .any(|segment| matches!(segment, "__tests__" | "test"))
    {
        return true;
    }
    // The name less its extension (`.jsx`, `.mjs`, ...).
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    stem == "test"
        || stem.starts_with("test-")
        || [".test", ".spec", "_test", "_spec", "-test"]
            .iter()
            .any(|suffix| stem.ends_with(suffix))
}

impl RenderConfig {
    /// Nothing known.
    pub const UNKNOWN: RenderConfig = RenderConfig {
        generate: Known::Unknown,
        hydratable: Known::Unknown,
        server_render: Known::Unknown,
        server_runtime: Known::Unknown,
        server_installs_dom: Known::Unknown,
        server_directive: Known::Unknown,
        aliases: Known::Unknown,
        dev: Known::Unknown,
        vite_env: Known::Unknown,
        uninstrumented: Uninstrumented::UNKNOWN,
        effect_wrapper: Known::Unknown,
        native_compiler: Known::Unknown,
        static_marker: Known::Unknown,
        built_ins: Known::Unknown,
        property_reads_kept: Known::Unknown,
        build: Err(Unbuilt::Unstated),
    };

    /// This configuration with every entry the host can ask about ([`Alias::OpaqueSolidAsk`])
    /// as one it cannot describe ([`Alias::Opaque`]): what holds if its resolver says no.
    /// `None` when it has none.
    pub fn solid_unasked(&self) -> Option<RenderConfig> {
        let aliases = self.aliases.known()?;
        if !aliases.contains(&Alias::OpaqueSolidAsk) {
            return None;
        }
        let opaque = aliases
            .iter()
            .map(|alias| match alias {
                Alias::OpaqueSolidAsk => Alias::Opaque,
                other => other.clone(),
            })
            .collect();
        Some(RenderConfig {
            aliases: Known::Known(opaque),
            ..self.clone()
        })
    }

    /// `self`'s known fields, then `under`'s where `self` does not know.
    pub fn over(self, under: RenderConfig) -> RenderConfig {
        RenderConfig {
            generate: self.generate.or(under.generate),
            hydratable: self.hydratable.or(under.hydratable),
            server_render: self.server_render.or(under.server_render),
            server_runtime: self.server_runtime.or(under.server_runtime),
            server_installs_dom: self.server_installs_dom.or(under.server_installs_dom),
            server_directive: self.server_directive.or(under.server_directive),
            aliases: self.aliases.or(under.aliases),
            dev: self.dev.or(under.dev),
            vite_env: self.vite_env.or(under.vite_env),
            uninstrumented: self.uninstrumented.or(under.uninstrumented),
            effect_wrapper: self.effect_wrapper.or(under.effect_wrapper),
            native_compiler: self.native_compiler.or(under.native_compiler),
            static_marker: self.static_marker.or(under.static_marker),
            built_ins: self.built_ins.or(under.built_ins),
            property_reads_kept: self.property_reads_kept.or(under.property_reads_kept),
            // A known build first; else the first reason that says more than "unstated".
            build: match (self.build, under.build) {
                (Err(Unbuilt::Unstated), under) => under,
                (build, _) => build,
            },
        }
    }

    /// This project's configuration with the build its modules run in known where it follows
    /// from the project and what it resolves for (a project host's: `solid-check`, the
    /// language server): with no server render (`server_render` known `false`) and an output
    /// mode that is the DOM's (or [`OutputMode::Web`]'s, whose one build is then the client's),
    /// or unknown, every module runs in the one build the resolver's `platform`
    /// and listed `conditions` (`None`: the platform's defaults) pick
    /// ([`Build::of_resolution`]: `--platform node` is the server's, with or without
    /// `--conditions`). Otherwise the reason it is not known ([`Unbuilt`]). A build already
    /// known is kept.
    pub fn resolved_with<S: AsRef<str>>(
        mut self,
        platform: Platform,
        conditions: Option<&[S]>,
    ) -> RenderConfig {
        if self.build.is_ok() {
            return self;
        }
        self.build = match self.unbuilt() {
            Unbuilt::Unstated if self.server_render == Known::Known(false) => {
                Build::of_resolution(platform, conditions)
            }
            reason => Err(reason),
        };
        self
    }

    /// The build that runs this module ([`RenderConfig::build`]), or why it is not known.
    pub fn module_build(&self) -> Result<Build, Unbuilt> {
        match self.build {
            Err(Unbuilt::Unstated) => Err(self.unbuilt()),
            build => build,
        }
    }

    /// Why the other fields leave the build unknown, for a host that did not say
    /// ([`Unbuilt::Unstated`] when they do not either).
    fn unbuilt(&self) -> Unbuilt {
        match (&self.generate, &self.server_render) {
            (Known::Known(OutputMode::Universal | OutputMode::Dynamic(_)), _) => Unbuilt::Universal,
            (Known::Known(OutputMode::Ssr), _) => Unbuilt::ServerOutput,
            (_, Known::Known(true)) => Unbuilt::ServerRender,
            _ => Unbuilt::Unstated,
        }
    }

    /// Whether `tag`, a native element, is laid out by the DOM renderer (or written as HTML by
    /// the server's): `None` when the output mode is unknown.
    pub fn dom_tag(&self, tag: &str) -> Option<bool> {
        self.generate.known().map(|mode| mode.dom_tag(tag))
    }

    /// Whether the native element `tag` may be a universal renderer's, whose `createElement`
    /// receives the props as written (no attribute, no DOM event): the output mode says so
    /// ([`RenderConfig::dom_tag`] is `false`), or the mode is unknown and `tag` is a lower-case
    /// name without a dash that is no HTML, SVG or MathML element (`mesh`, `box`: an
    /// `HTMLUnknownElement` in a DOM build, so a DOM project loses nothing a browser would do).
    pub fn may_be_universal(&self, tag: &str) -> bool {
        match self.dom_tag(tag) {
            Some(dom) => !dom,
            None => !tag.contains('-') && !solid_html::is_known_element(tag),
        }
    }
}

/// The host's knowledge, as the analysis options carry it to the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Host<'h> {
    /// For a JavaScript file with no pragma: what the host knows of the TypeScript programs
    /// that hold it ([`TypeScope::of`] reads it). Ignored for any other file, and when
    /// `ask_programs` is given.
    pub programs: TypeScope,
    /// The host's answer for `programs`, asked only when a rule needs it ([`Host::programs`]):
    /// a host whose answer costs a search of the workspace's configs (`solid_project`'s store)
    /// gives it, so a run no rule asks it of costs nothing.
    pub ask_programs: Option<AskPrograms<'h>>,
    pub render: &'h RenderConfig,
    /// What the host's own resolver says of the Solid specifiers written in this module,
    /// asked only when a fact needs it ([`Host::redirects`]). `None` for a host with no
    /// resolver of its own (a compile: its bundler's aliases say, [`RenderConfig::aliases`]).
    pub ask_redirects: Option<AskRedirects<'h>>,
    /// What the module summaries (D8) prove of an import, asked per imported name
    /// ([`Host::imported`]): a project host resolves `import { name } from "specifier"`
    /// through its graph and answers the exporting module's `const` line
    /// ([`crate::values::Exported`]), or `None` (not proven: opaque, as without it). `None`
    /// for a host with no module summaries (a compile).
    pub ask_import: Option<AskImport<'h>>,
    /// [`Host::ask_import`]'s answer for the import a component tag names
    /// ([`crate::in_place`], #134; [`Host::imported_component`]): the same answer, but a project
    /// host may then load, summaries only, a module a relative step names that it does not hold
    /// (a file its walk skips: a hidden or ignored directory's), and answer again once it does.
    /// `None`: asked as [`Host::ask_import`].
    pub ask_component: Option<AskImport<'h>>,
    /// What the host proves of an import's binding being initialized wherever the module's
    /// code reads it (research F1, [`Host::initialized`]): `(specifier, name)`, the name
    /// `"default"` for a default import and `"*"` for a namespace import. A project host
    /// answers over its graph and the module summaries ([`Initialized`]); `None` for a host
    /// with neither (a compile).
    pub ask_initialized: Option<AskInitialized<'h>>,
    /// The module is a test runner's, not the project's build's ([`test_module`]): a project
    /// host says so from the file's path; a compile knows its own build.
    pub test_module: bool,
    /// The host compiles the module after its checks run (a transform with checks,
    /// `solid_compile::transform_with_checks`): the selected backend then reports its own
    /// refusals (`solid/removed-attribute`, ...), and a rule that only renames a compiler verdict
    /// leaves them to it (FACTS.md V: one owner per problem; in a check-only host, the rule).
    /// `false` by default: a check-only host (`solid_compile::check`, the project store).
    pub compiles: bool,
    /// The host answers, after the checks, which builds load the module (`solid_check`'s
    /// `Ask::Loaded` gate): a project host proves it over its module graph from the builds'
    /// entries (`solid_project`'s build fact). A rule whose premise is a build the host does
    /// not know ([`Host::module_build`] unknown for want of that graph: [`Unbuilt::Unstated`],
    /// [`Unbuilt::ServerRender`]) then reports gated on it. `false` by default (a compile knows
    /// its own build).
    pub answers_loaded: bool,
    /// The host answers the rules' type questions after the checks (a type layer:
    /// `solid_check::types`), so a grant that only a type answer can make is worth its cost:
    /// F4's keys a type may tell (R4b, `solid_check`'s second run of the rules where they change
    /// its verdict). `false` by default: a host with no type layer resolves every question
    /// unknown, and that run would change nothing.
    pub answers_types: bool,
}

impl Host<'_> {
    /// What the host knows of the programs that hold the file: `ask_programs`' answer, asked
    /// now, else `programs`. A rule reads it through [`TypeScope::of_asking`], only for
    /// JavaScript with no pragma.
    pub fn programs(&self) -> TypeScope {
        self.ask_programs.map_or(self.programs, |ask| (ask.0)())
    }
}

impl Host<'_> {
    /// What the module summaries prove of the import of `name` (`"default"` for a default
    /// import) from `specifier` as written ([`Host::ask_import`]); `None` without them.
    pub fn imported(&self, specifier: &str, name: &str) -> Option<crate::values::Exported> {
        self.ask_import.and_then(|ask| (ask.0)(specifier, name))
    }

    /// [`Host::imported`], for the import a component tag names ([`Host::ask_component`]).
    pub fn imported_component(
        &self,
        specifier: &str,
        name: &str,
    ) -> Option<crate::values::Exported> {
        self.ask_component
            .or(self.ask_import)
            .and_then(|ask| (ask.0)(specifier, name))
    }

    /// The Solid specifiers that, written in this module, the host's own resolver does not
    /// send to that package's installed copy ([`crate::calls::Redirected`]): a
    /// `tsconfig.json`/`jsconfig.json` `paths` pattern or `baseUrl`, a workspace package or a
    /// linked directory of that name, a package installed under another's name, a `browser`
    /// field. None for a host with no resolver, and for a specifier that resolves to nothing
    /// (not installed: the host's premise stands, Solid 2). Asked now.
    pub fn redirects(&self) -> crate::calls::Redirected {
        self.ask_redirects
            .map_or(crate::calls::Redirected::NONE, |ask| (ask.0)())
    }

    /// What the host proves of the binding `import { name } from "specifier"` reads (`"default"`
    /// for a default import, `"*"` for a namespace import) being initialized
    /// ([`Host::ask_initialized`]); `None` without such a host, or not proven.
    pub fn initialized(&self, specifier: &str, name: &str) -> Option<Initialized> {
        self.ask_initialized
            .and_then(|ask| (ask.0)(specifier, name))
    }

    /// The build that runs this module ([`RenderConfig::module_build`]), unknown for a test
    /// runner's module ([`Host::test_module`], [`Unbuilt::TestRunner`]).
    pub fn module_build(&self) -> Result<Build, Unbuilt> {
        if self.test_module {
            return Err(Unbuilt::TestRunner);
        }
        self.render.module_build()
    }

    /// Whether the host may prove which builds load the module where its build is not known
    /// ([`Host::answers_loaded`]): the reason is only that a project host does not know it
    /// without its module graph ([`Unbuilt::Unstated`], [`Unbuilt::ServerRender`]). A test
    /// runner's module, a universal output, a server output mode and conditions that pick
    /// different entries stay unknown.
    pub fn asks_loaded(&self) -> bool {
        self.answers_loaded
            && matches!(
                self.module_build(),
                Err(Unbuilt::Unstated | Unbuilt::ServerRender)
            )
    }
}

/// A host's resolver's answer for the module's Solid specifiers ([`Host::ask_redirects`],
/// memoized by the host).
#[derive(Clone, Copy)]
pub struct AskRedirects<'h>(pub &'h dyn Fn() -> crate::calls::Redirected);

impl std::fmt::Debug for AskRedirects<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AskRedirects")
    }
}

impl PartialEq for AskRedirects<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::addr_eq(self.0, other.0)
    }
}

impl Eq for AskRedirects<'_> {}

/// A host's answer for one imported name ([`Host::ask_import`]): `(specifier, name)`.
#[derive(Clone, Copy)]
pub struct AskImport<'h>(pub &'h dyn Fn(&str, &str) -> Option<crate::values::Exported>);

impl std::fmt::Debug for AskImport<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AskImport")
    }
}

impl PartialEq for AskImport<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::addr_eq(self.0, other.0)
    }
}

impl Eq for AskImport<'_> {}

/// Why an import's binding is initialized wherever the importing module's code reads it
/// ([`Host::initialized`]; research F1, the read alone: what is done with the value is a step of
/// its own). Every step from the import to the binding is an ES module every host compiles as
/// one (no CommonJS interop: a bundler compiles a read of a CommonJS module's export to a member
/// read, which may run a getter), loaded from the one file every host loads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Initialized {
    /// The binding is a function declaration's: initialized when its module is instantiated,
    /// before any module of the graph runs, so even inside an import cycle. Vite's dev server
    /// may read an anonymous `export default function` there as `undefined` (a read that
    /// completes all the same).
    Hoisted,
    /// The binding's module finishes running before any code of the importer can run: the
    /// importer is in no import cycle, over a graph the host proves complete (every module the
    /// importer reaches is one whose imports it lists, through specifiers every host resolves
    /// alike), so each module it reaches runs, and completes, before it. Holds only under a
    /// loader that never hands out a module whose evaluation failed: the importer's checks add
    /// that premise (Vite attested). Webpack under its defaults reuses such a module, whose
    /// unset `const` then throws when read.
    Evaluated,
}

/// A host's answer for an import's binding ([`Host::ask_initialized`]): `(specifier, name)`.
#[derive(Clone, Copy)]
pub struct AskInitialized<'h>(pub &'h dyn Fn(&str, &str) -> Option<Initialized>);

impl std::fmt::Debug for AskInitialized<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AskInitialized")
    }
}

impl PartialEq for AskInitialized<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::addr_eq(self.0, other.0)
    }
}

impl Eq for AskInitialized<'_> {}

/// A host's coverage answer, asked on a rule's first use ([`Host::ask_programs`], memoized by
/// the host).
#[derive(Clone, Copy)]
pub struct AskPrograms<'h>(pub &'h dyn Fn() -> TypeScope);

impl std::fmt::Debug for AskPrograms<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AskPrograms")
    }
}

impl PartialEq for AskPrograms<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::addr_eq(self.0, other.0)
    }
}

impl Eq for AskPrograms<'_> {}

/// [`RenderConfig::UNKNOWN`], to borrow.
pub static UNKNOWN_RENDER: RenderConfig = RenderConfig::UNKNOWN;

impl Default for Host<'_> {
    fn default() -> Self {
        Self {
            programs: TypeScope::Unknown,
            ask_programs: None,
            render: &UNKNOWN_RENDER,
            ask_redirects: None,
            ask_import: None,
            ask_component: None,
            ask_initialized: None,
            test_module: false,
            compiles: false,
            answers_loaded: false,
            answers_types: false,
        }
    }
}

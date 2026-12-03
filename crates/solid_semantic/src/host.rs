//! What the host knows of the project around a module: two facts every rule reads, never a
//! rule-local copy (ARCHITECTURE.md D6, D12; `docs/lint-design.md`).
//!
//! - **TypeScript coverage** ([`TypeScope`]): whether TypeScript checks the file. A rule that
//!   leaves to TypeScript what it reports (D12) asks it, and treats [`TypeScope::Unknown`] as
//!   [`TypeScope::Checked`]: it reports only what TypeScript would not, whatever the answer.
//! - **Host render configuration** ([`RenderConfig`]): what the project builds (output mode,
//!   hydration, whether a server render exists, the server runtime, the server-function
//!   directive, import aliases, development or production, the effect wrapper). Each field is [`Known`] or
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
    /// dialect): `None` for JavaScript with no pragma, which the host's answer decides.
    pub fn of_file(program: &Program<'_>) -> Option<TypeScope> {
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
            OutputMode::Dom | OutputMode::Ssr => true,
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
            Alias::Opaque => return Err(Unbounded::NoLiteral),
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
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RenderConfig {
    /// The output mode the project's client code compiles to (in a compile: the compile's own).
    pub generate: Known<OutputMode>,
    /// Whether the output hydrates server-rendered markup.
    pub hydratable: Known<bool>,
    /// Whether any server render exists (Vite plugin `ssr`, `start`, an SSR transform).
    pub server_render: Known<bool>,
    /// The runtime server code runs on (`node`, `webworker`, `workerd`, `bun`, `deno`, ...).
    pub server_runtime: Known<String>,
    /// The directive the server-function pass extracts on the module, `None` when no pass runs
    /// on it (server functions off, or their filter leaves the module out).
    pub server_directive: Known<Option<String>>,
    /// The bundler's import aliases, in order (the first that matches applies). Unknown when
    /// no bundler's configuration reached the checker (the command line): the host's premise
    /// then stands alone ([`crate::calls::Host::SOLID`]). A bundler host always knows them,
    /// with [`Alias::Opaque`] for an entry it cannot describe.
    pub aliases: Known<Vec<Alias>>,
    /// A development build (`dev`), or production.
    pub dev: Known<bool>,
    /// Whether the compiler binds reactive values in an effect (`effectWrapper`, on by
    /// default): with it off, every value is written once and nothing is run again.
    pub effect_wrapper: Known<bool>,
    /// The build that runs this module ([`Build`]), which picks the entry of Solid's packages
    /// it runs. A compile knows its own (`generate`: the DOM's is the client build's, `ssr` the
    /// server build's; `solid_compile`); a project host knows it only for a project that has no
    /// server render, where its resolution's conditions pick the entry
    /// ([`RenderConfig::resolved_with`]). Read through [`RenderConfig::module_build`].
    pub build: Known<Build>,
}

/// Which of Solid 2.0.4's builds runs a module: which entry of `solid-js` its imports load
/// (the package's `exports`, `solid-js/package.json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Build {
    /// The client build: `solid-js`'s browser entry (`dist/solid.js`, `solid.dev.js`), what a
    /// bundler's client environment resolves (Vite's `browser` condition).
    Client,
    /// The server build: `solid-js`'s server entry (`dist/server.js`), under the `worker`,
    /// `deno` or `node` condition.
    Server,
}

impl Build {
    /// The build `solid-js` 2.0.4 resolves to under `conditions` (a resolver's set; the order
    /// of the set does not matter): its `exports` lists `worker`, `browser`, `deno`, `node`,
    /// then `development`, `observe` and `default`, and the first key in the set wins. So the
    /// server entry when `worker` is in the set, or `deno` or `node` without `browser`; the
    /// browser entry otherwise (`default` is `dist/solid.js`).
    pub fn of_conditions<S: AsRef<str>>(conditions: &[S]) -> Build {
        let has = |name: &str| {
            conditions
                .iter()
                .any(|condition| condition.as_ref() == name)
        };
        if has("worker") || (!has("browser") && (has("deno") || has("node"))) {
            Build::Server
        } else {
            Build::Client
        }
    }
}

/// Why the build that runs a module is not known ([`RenderConfig::module_build`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unbuilt {
    /// A universal renderer's output: where it runs, and which of Solid's entries it loads,
    /// is the renderer's.
    Universal,
    /// The project has a server render: a module may be loaded by the server build alone (a
    /// helper only the server entry imports), and the project host does not know which
    /// modules each build loads.
    ServerRender,
    /// The host does not say whether a server render exists (a command line or editor with
    /// no `render.serverRender`).
    Unstated,
}

impl RenderConfig {
    /// Nothing known.
    pub const UNKNOWN: RenderConfig = RenderConfig {
        generate: Known::Unknown,
        hydratable: Known::Unknown,
        server_render: Known::Unknown,
        server_runtime: Known::Unknown,
        server_directive: Known::Unknown,
        aliases: Known::Unknown,
        dev: Known::Unknown,
        effect_wrapper: Known::Unknown,
        build: Known::Unknown,
    };

    /// `self`'s known fields, then `under`'s where `self` does not know.
    pub fn over(self, under: RenderConfig) -> RenderConfig {
        RenderConfig {
            generate: self.generate.or(under.generate),
            hydratable: self.hydratable.or(under.hydratable),
            server_render: self.server_render.or(under.server_render),
            server_runtime: self.server_runtime.or(under.server_runtime),
            server_directive: self.server_directive.or(under.server_directive),
            aliases: self.aliases.or(under.aliases),
            dev: self.dev.or(under.dev),
            effect_wrapper: self.effect_wrapper.or(under.effect_wrapper),
            build: self.build.or(under.build),
        }
    }

    /// This project's configuration with the build its modules run in known where it follows
    /// from the project and its resolution (a project host's: `solid-check`, the language
    /// server): with no server render (`server_render` known `false`) and an output mode that
    /// is not the server's nor a universal renderer's, every module runs in the one build the
    /// resolver's `conditions` pick ([`Build::of_conditions`]: `--platform node` is the
    /// server's). A build already known is kept.
    pub fn resolved_with<S: AsRef<str>>(mut self, conditions: &[S]) -> RenderConfig {
        let client_output = !matches!(
            self.generate,
            Known::Known(OutputMode::Ssr | OutputMode::Universal)
        );
        if !self.build.is_known() && self.server_render == Known::Known(false) && client_output {
            self.build = Known::Known(Build::of_conditions(conditions));
        }
        self
    }

    /// The build that runs this module ([`RenderConfig::build`]), or why it is not known.
    pub fn module_build(&self) -> Result<Build, Unbuilt> {
        if let Known::Known(build) = self.build {
            return Ok(build);
        }
        if self.generate == Known::Known(OutputMode::Universal) {
            return Err(Unbuilt::Universal);
        }
        if self.server_render == Known::Known(true) {
            return Err(Unbuilt::ServerRender);
        }
        Err(Unbuilt::Unstated)
    }

    /// Whether `tag`, a native element, is laid out by the DOM renderer (or written as HTML by
    /// the server's): `None` when the output mode is unknown.
    pub fn dom_tag(&self, tag: &str) -> Option<bool> {
        self.generate.known().map(|mode| mode.dom_tag(tag))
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
}

impl Host<'_> {
    /// What the host knows of the programs that hold the file: `ask_programs`' answer, asked
    /// now, else `programs`. A rule reads it through [`TypeScope::of_asking`], only for
    /// JavaScript with no pragma.
    pub fn programs(&self) -> TypeScope {
        self.ask_programs.map_or(self.programs, |ask| (ask.0)())
    }
}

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
        }
    }
}

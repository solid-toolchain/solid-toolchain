//! Type questions (ARCHITECTURE.md D12): what a check asks the type layer where the compiler's
//! facts and the module summaries cannot decide, and the diagnostics that hang on the answer.
//!
//! A check that declares [`crate::Needs::TYPES`] reports such a case with [`CheckCx::ask`]
//! instead of [`CheckCx::report`]: one [`Pending`] holding the [`Question`]s (each at an
//! identifier's span, where the type layer types the token) and the diagnostic to report for
//! each outcome. The host answers the questions when it has a type oracle (the tsrs sidecar,
//! `solid_tsrs`), batched per file, and resolves each pending case with [`Pending::resolve`];
//! without one every answer is [`Answer::Unknown`], which gives the fast-facts result: what
//! the rule reported before it asked anything. So a run with no type layer reports exactly
//! what the rules reported without one, and answers only refine it (a fix added, a case
//! dropped as proven wrong, a case reported as proven right).
//!
//! [`CheckCx::ask`]: crate::CheckCx::ask
//! [`CheckCx::report`]: crate::CheckCx::report

use solid_kernel::{Diagnostic, Span};
use solid_semantic::host::Build;

/// What a check wants to know about the token at a span.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Ask {
    /// Whether the identifier's type is one of Solid's accessor types: the alias `Accessor`
    /// or `SourceAccessor` (or `Resource`, `InitializedResource`) declared in `solid-js` or
    /// `@solidjs/signals`, checked by the alias declaration's module, not by name alone. A
    /// custom primitive or a library that returns `Accessor<T>` answers yes; `() => T` written
    /// out, or an alias of one's own, answers no.
    Accessor,
    /// Whether the member name at the span (`map` in `items.map(...)`) is the `map` method of
    /// the standard library's `Array` or `ReadonlyArray`: the receiver is an array.
    ArrayMap,
    /// Whether the value read at the token (an identifier, or a member's name: `tags` in
    /// `props.tags`) is an array that holds its first `n` elements at the indices `0..n`: the
    /// read is not narrowed (its type is the one its declaration gives it, the type of the
    /// token's symbol: a later read, where nothing narrows, has it too), and every member of
    /// that type is the standard library's `Array` or `ReadonlyArray` (`T[]`, `readonly T[]`,
    /// `Array<T>`: TypeScript's own `isArrayType`, so no subclass, typed array, `ArrayLike` or
    /// `Iterable`) or a tuple whose first `n` elements are fixed (required or optional: its
    /// `fixedLength` is at least `n`, so no rest or variadic element sits at an index read).
    /// Yes then: `x[i]` reads what `const [..] = x` binds at `i` (rule: no-destructure, for
    /// its array-pattern fix). No: a narrowed read, or a tuple too short (or with a rest
    /// element) for `n`. Unknown otherwise: no type layer, `any`, `unknown`, a type parameter,
    /// an intersection, a union with any other member, a `Set`, a string, a type error.
    ArrayOrTuple(Elements),
    /// Whether the read at the token (an identifier, or a member's name) is not narrowed: its
    /// type is the one its declaration gives it (the type of the token's symbol), so a later
    /// read of the same name sees that type too. Asked at the links of a chain before the
    /// member an [`Ask::ArrayOrTuple`] is asked about (`props` in `props.tags`): a member's
    /// declared type is read in its object's type, which a narrowed object (a discriminated
    /// union of props an early `return` narrowed) would change.
    Unnarrowed,
    /// Whether TypeScript accepts a function as the value of the JSX attribute whose name is
    /// at the span (an identifier name, not a namespaced one): the attribute's contextual
    /// type is absent (a hyphenated name the element's attributes do not declare, or no JSX
    /// types), `any` or `unknown`, or it (or a member of its union) has a call signature. A
    /// type that rejects a function answers no, and so does a hyphenated name typed only by
    /// an index signature (TypeScript does not check those in JSX: a miss, never a false
    /// report). It is a **gate** ([`Ask::is_gate`]): a case holding one is reported only when
    /// it answers yes, so a run without a type layer reports nothing there. This keeps a rule
    /// out of what TypeScript's own check reports (D12), asked only where the attribute's
    /// name cannot tell.
    AcceptsFunction,
    /// Whether TypeScript reports one of `codes` on the span (rule: no-invalid-server-capture):
    /// a diagnostic of TypeScript's semantic check of the file (`getSemanticDiagnostics`, in
    /// every program that holds it) whose code is one of `codes` and whose start lies in the
    /// span (at its start, for an empty span). TypeScript reports a node's error at the node's
    /// first token, after its trivia: ask at the token. Yes: reported there; no: the file's
    /// diagnostics came back and none is (a file TypeScript does not check reports none,
    /// under `// @ts-nocheck`, `noCheck` or JavaScript without `checkJs`, so it answers no;
    /// so does a diagnostic `// @ts-ignore` or `// @ts-expect-error` suppresses, which
    /// TypeScript does not report). Unknown: no type layer, no program holds the file, or the
    /// request failed. A file no config holds is answered from the inferred project TypeScript
    /// gives it (strict by default in TypeScript 7), where no `tsc` run of a config has a
    /// program: yes there means an editor reports it (fable-pr50 N1). Only the top-level code is read (not a chained message's), and only the
    /// semantic diagnostics: a parse error (`getSyntacticDiagnostics`, TS1xxx from the
    /// parser) or an options or global diagnostic (no file, no span) is never matched. Not a
    /// gate by itself; a rule picks the form by what it proved (FACTS2 T2): the non-gate
    /// `CheckCx::report_unless_rejected` (reports on no and unknown: a value form the rule
    /// proved accepted) or the gate `CheckCx::report_where_accepted` (reports only on no, and
    /// unasked in a file TypeScript does not check: any other form).
    Rejected(Codes),
    /// Whether TypeScript checks the file (the span is not read: ask at
    /// [`Question::checked`]): a TypeScript program of the workspace holds it and checks it.
    /// Yes: a project of a `tsconfig*`/`jsconfig*` (or any config whose `extends` chain sets
    /// `checkJs`, as `tsc -p` opens any) has the file among its source files, with an
    /// effective `checkJs` for JavaScript and no `noCheck`, and the file is its own (a root of
    /// a program with project references). No: every config of the workspace whose chain may
    /// set `checkJs` was opened, the search for them was complete and certain (the coverage
    /// fact's conditions, [`TypeScope`]), and none of their programs holds the file. Unknown
    /// otherwise: no type layer, a doubt anywhere (a config with errors, a program holding the
    /// file through a project reference or as an external library, `noCheck`, a file in a
    /// skipped cache or under `node_modules`). Pragmas are not read: [`TypeScope::of_file`]
    /// decides a file with one first (`CheckCx::type_scope_asked`).
    Checked,
    /// Whether the type at the token is `any`. Asked at a spread on a native element (`{...rest}`,
    /// the identifier or the member's name): TypeScript checks none of the element's attributes
    /// when a spread is `any`. A **gate** ([`Ask::is_gate`]): `unknown` (no type there) and any
    /// other type report nothing.
    Any,
    // imports:begin
    /// Whether the import of a name (an [`ImportedToken`]: `import { X } from M`, asked at
    /// `X`) is proven not to link when the module runs: no file M can load for the importer,
    /// from any installed copy and under any `exports` condition set, exports the name, and the
    /// importer runs as written (JavaScript no TypeScript program can emit). The project host
    /// answers it from its resolver's runtime link fact
    /// (`solid_project::Resolver::runtime_export`, read from the installed packages' own
    /// modules), never the type layer (it answers unknown); no, when every such file exports
    /// the name; unknown otherwise. A **gate** (rule: imports).
    MissingExport,
    /// Whether `import { X }` from the module named, written in the same file, is proven to
    /// link (as [`Ask::MissingExport`] is answered: every file it can load exports the name as
    /// a value). The rule names the module ([`SolidModule`]: the one it moves the import to);
    /// the host derives nothing (rule: imports, for its fix).
    ExportedBy(SolidModule),
    // imports:end
    // removed-api:begin
    /// Whether the module an import names (the [`ImportedToken`] at the module's string
    /// literal, whose `imported` is empty) is proven to load nowhere when the importer runs:
    /// every installed copy of the package has an `exports` field that names no such subpath
    /// and no pattern that could (Node's `ERR_PACKAGE_PATH_NOT_EXPORTED`, a bundler's resolve
    /// error), and the importer runs as written, as [`Ask::MissingExport`] requires. The
    /// project host answers it from its resolver's runtime module fact
    /// (`solid_project::Resolver::runtime_module`), never the type layer; unknown otherwise.
    /// A **gate** (rule: removed-api).
    MissingModule,
    /// Whether `import { R }` from the module the token's import names, written in the same
    /// file, is proven to link, where `R` is the Solid 2 name [`Rename`] gives (as
    /// [`Ask::ExportedBy`] is answered). The rule names the name; the host derives nothing
    /// (rule: removed-api, for its rename fix).
    Renamed(Rename),
    // removed-api:end
    /// Whether the build named loads the module (the span is not read: ask at
    /// [`Question::loaded`]): some entry of that build reaches it through imports every
    /// bundler resolves alike, whose bindings the module that imports them uses (so no
    /// TypeScript elision or tree-shaking drops them). For [`Build::Server`], also that this
    /// server build renders on the server (its entry calls `@solidjs/web`'s `renderToString` or
    /// `renderToStream`). The project host answers it from its module graph (`solid_project`'s
    /// build fact, from a Vite app's entries: its `index.html`'s module scripts, the SSR entries
    /// its config names), never the type layer (it answers unknown): yes
    /// when proven; unknown otherwise. Asked only where the host's own build is unknown for
    /// want of that graph ([`solid_semantic::host::Host::asks_loaded`]). A **gate**.
    Loaded(Build),
    /// Whether a server build renders, for each request, the function the module exports at
    /// the span (the function's node, as `solid_semantic::calls::FnInfo::span` spells it): an
    /// SSR entry a [`Ask::Loaded`] yes reads exports a function whose own body calls
    /// `renderToString` or `renderToStream` (the server calls it per request: the premise),
    /// and the tree its render callback returns renders the function's tag, or that of an
    /// exported function that renders it the same way, through imports the build keeps (each
    /// tag one a run evaluates: not a branch, not a component's children). A top-level render
    /// call runs once per process: no request renders through it. The project host answers it
    /// from its module graph (`solid_project`'s build fact, `Builds::rendered`): yes when
    /// proven, unknown otherwise. Asked where [`Ask::Loaded`] would be. A **gate**.
    Rendered,
}

impl Ask {
    /// A stable spelling, for caches and logs: `rejected:2304,2683` for [`Ask::Rejected`].
    pub fn as_str(self) -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed(match self {
            Ask::Accessor => "accessor",
            Ask::ArrayMap => "array-map",
            Ask::Unnarrowed => "unnarrowed",
            Ask::AcceptsFunction => "accepts-function",
            Ask::Any => "any",
            Ask::Checked => "checked",
            // imports:begin
            Ask::MissingExport => "missing-export",
            Ask::ExportedBy(SolidModule::Solid) => "exported-by:solid-js",
            Ask::ExportedBy(SolidModule::Web) => "exported-by:@solidjs/web",
            // imports:end
            // removed-api:begin
            Ask::MissingModule => "missing-module",
            Ask::Renamed(Rename::IsEqual) => "renamed:isEqual",
            // removed-api:end
            Ask::Loaded(Build::Client) => "loaded:client",
            Ask::Loaded(Build::Server) => "loaded:server",
            Ask::Rendered => "rendered",
            Ask::Rejected(codes) => {
                let codes: Vec<String> = codes.iter().map(|code| code.to_string()).collect();
                return std::borrow::Cow::Owned(format!("rejected:{}", codes.join(",")));
            }
            Ask::ArrayOrTuple(elements) => {
                return std::borrow::Cow::Owned(format!("array-or-tuple:{}", elements.get()));
            }
        })
    }

    /// [`Ask::Rejected`] with `codes` (see [`Codes::new`]).
    pub fn rejected(codes: &[u32]) -> Option<Ask> {
        Codes::new(codes).map(Ask::Rejected)
    }

    /// The codes an [`Ask::Rejected`] asks about; `None` for another question.
    pub fn rejected_codes(self) -> Option<Codes> {
        match self {
            Ask::Rejected(codes) => Some(codes),
            _ => None,
        }
    }

    /// Whether the question gates its case ([`Pending`]): unless it answers yes, the case
    /// reports nothing, whatever its other answers.
    pub fn is_gate(self) -> bool {
        matches!(
            self,
            Ask::AcceptsFunction
                | Ask::Any
                | Ask::MissingExport
                | Ask::MissingModule
                | Ask::Loaded(_)
                | Ask::Rendered
        )
    }

    /// Whether the project's build fact answers the question ([`Ask::Loaded`],
    /// [`Ask::Rendered`]), never the type layer.
    pub fn reads_builds(self) -> bool {
        matches!(self, Ask::Loaded(_) | Ask::Rendered)
    }

    pub fn parse(name: &str) -> Option<Ask> {
        match name {
            "accessor" => Some(Ask::Accessor),
            "array-map" => Some(Ask::ArrayMap),
            "unnarrowed" => Some(Ask::Unnarrowed),
            "accepts-function" => Some(Ask::AcceptsFunction),
            "any" => Some(Ask::Any),
            "checked" => Some(Ask::Checked),
            // imports:begin
            "missing-export" => Some(Ask::MissingExport),
            "exported-by:solid-js" => Some(Ask::ExportedBy(SolidModule::Solid)),
            "exported-by:@solidjs/web" => Some(Ask::ExportedBy(SolidModule::Web)),
            // imports:end
            // removed-api:begin
            "missing-module" => Some(Ask::MissingModule),
            "renamed:isEqual" => Some(Ask::Renamed(Rename::IsEqual)),
            // removed-api:end
            "loaded:client" => Some(Ask::Loaded(Build::Client)),
            "loaded:server" => Some(Ask::Loaded(Build::Server)),
            "rendered" => Some(Ask::Rendered),
            _ if name.starts_with("array-or-tuple:") => {
                let count = &name["array-or-tuple:".len()..];
                // One spelling per question: no sign, no leading zero.
                if count.starts_with(['+', '0']) {
                    return None;
                }
                Elements::new(count.parse().ok()?).map(Ask::ArrayOrTuple)
            }
            _ => {
                let codes = name.strip_prefix("rejected:")?;
                let codes: Vec<u32> = codes
                    .split(',')
                    .map(|code| code.parse().ok().filter(|_| !code.starts_with(['+', '0'])))
                    .collect::<Option<_>>()?;
                let ask = Ask::rejected(&codes)?;
                // One spelling per question: sorted, no duplicates.
                (ask.as_str() == name).then_some(ask)
            }
        }
    }
}

// imports:begin
/// One of Solid 2's two modules a component imports from ([`Ask::ExportedBy`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SolidModule {
    /// `solid-js`.
    Solid,
    /// `@solidjs/web`.
    Web,
}

impl SolidModule {
    pub fn as_str(self) -> &'static str {
        match self {
            SolidModule::Solid => "solid-js",
            SolidModule::Web => "@solidjs/web",
        }
    }

    /// The module written `source`, when it is one of the two.
    pub fn of(source: &str) -> Option<SolidModule> {
        match source {
            "solid-js" => Some(SolidModule::Solid),
            "@solidjs/web" => Some(SolidModule::Web),
            _ => None,
        }
    }
}
// imports:end

// removed-api:begin
/// A Solid 2 export a Solid 1.x name was renamed to, with the same behaviour
/// ([`Ask::Renamed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rename {
    /// `isEqual`, 1.x's `equalFn` (`a === b`).
    IsEqual,
}

impl Rename {
    /// The Solid 2 name.
    pub fn as_str(self) -> &'static str {
        match self {
            Rename::IsEqual => "isEqual",
        }
    }
}
// removed-api:end

/// How many elements an [`Ask::ArrayOrTuple`] reads: the indices `0..n`, `n` at least 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Elements(u32);

impl Elements {
    /// `n` elements; `None` for none.
    pub fn new(n: u32) -> Option<Elements> {
        (n > 0).then_some(Elements(n))
    }

    pub fn get(self) -> u32 {
        self.0
    }
}

/// The diagnostic codes an [`Ask::Rejected`] asks about: one to [`Codes::MAX`] of them, sorted,
/// without duplicates (so a question has one spelling and one hash).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Codes {
    len: u8,
    codes: [u32; Codes::MAX],
}

impl Codes {
    /// The most codes one question asks about.
    pub const MAX: usize = 8;

    /// The set of `codes`; `None` when it is empty, holds more than [`Codes::MAX`] distinct
    /// codes, or a 0.
    pub fn new(codes: &[u32]) -> Option<Codes> {
        let mut sorted = codes.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        if sorted.is_empty() || sorted.len() > Codes::MAX || sorted[0] == 0 {
            return None;
        }
        let mut out = Codes {
            len: sorted.len() as u8,
            codes: [0; Codes::MAX],
        };
        out.codes[..sorted.len()].copy_from_slice(&sorted);
        Some(out)
    }

    /// The codes, sorted.
    pub fn as_slice(&self) -> &[u32] {
        &self.codes[..usize::from(self.len)]
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.as_slice().iter().copied()
    }

    pub fn contains(&self, code: u32) -> bool {
        self.as_slice().binary_search(&code).is_ok()
    }
}

/// One question: what to ask about the token at `span` (byte offsets of the checked source).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Question {
    pub ask: Ask,
    pub span: Span,
}

impl Question {
    pub fn new(ask: Ask, span: Span) -> Self {
        Self { ask, span }
    }

    /// [`Ask::Checked`]: one question per file, whose span is not read (at the file's start).
    pub fn checked() -> Self {
        Self::new(Ask::Checked, Span::new(0, 0))
    }

    /// [`Ask::Loaded`] for `build`: one question per file and build, whose span is not read.
    pub fn loaded(build: Build) -> Self {
        Self::new(Ask::Loaded(build), Span::new(0, 0))
    }

    /// [`Ask::Rendered`] for the exported function whose node spans `function`.
    pub fn rendered(function: Span) -> Self {
        Self::new(Ask::Rendered, function)
    }

    /// [`Ask::Rejected`] for `codes` at `span`; `None` when `codes` is no [`Codes`] set.
    pub fn rejected(codes: &[u32], span: Span) -> Option<Self> {
        Some(Self::new(Ask::rejected(codes)?, span))
    }
}

/// The type layer's answer to a [`Question`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Answer {
    /// Proven.
    Yes,
    /// Typed, and not what was asked (including `any` or an unresolved type: not proven).
    No,
    /// Not typed: no type layer, it failed, or the file is in no program it could build.
    #[default]
    Unknown,
}

impl Answer {
    pub fn as_char(self) -> char {
        match self {
            Answer::Yes => 'y',
            Answer::No => 'n',
            Answer::Unknown => '?',
        }
    }

    pub fn from_char(c: char) -> Option<Answer> {
        match c {
            'y' => Some(Answer::Yes),
            'n' => Some(Answer::No),
            '?' => Some(Answer::Unknown),
            _ => None,
        }
    }
}

/// A case a check reported pending type answers: the diagnostics for each outcome of its
/// questions taken together. `yes` when every answer is [`Answer::Yes`], `no` when any is
/// [`Answer::No`], `unknown` otherwise (some unknown, none no). `unknown` is the rule's
/// fast-facts result, what it reports with no type layer. A gate question ([`Ask::is_gate`])
/// stands apart: unless every gate answers yes the case reports nothing (so its fast-facts
/// result is nothing), and the outcome is that of the other questions (`yes` when there are
/// none). An outcome usually holds one diagnostic or none; several diagnostics that hang on
/// the same questions share one case ([`CheckCx::ask_shared`]), so the questions are asked,
/// stored and settled once, not once per diagnostic.
///
/// [`CheckCx::ask_shared`]: crate::CheckCx::ask_shared
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub questions: Vec<Question>,
    pub yes: Vec<Diagnostic>,
    pub no: Vec<Diagnostic>,
    pub unknown: Vec<Diagnostic>,
}

impl Pending {
    /// The outcome of the questions under `answer`.
    pub fn outcome(&self, mut answer: impl FnMut(&Question) -> Answer) -> Answer {
        let mut all_yes = true;
        for question in self
            .questions
            .iter()
            .filter(|question| !question.ask.is_gate())
        {
            match answer(question) {
                Answer::No => return Answer::No,
                Answer::Unknown => all_yes = false,
                Answer::Yes => {}
            }
        }
        if all_yes && !self.questions.is_empty() {
            Answer::Yes
        } else {
            Answer::Unknown
        }
    }

    /// The diagnostics to report under `answer` (see [`Pending`]).
    pub fn resolve(&self, mut answer: impl FnMut(&Question) -> Answer) -> &[Diagnostic] {
        let gated = self
            .questions
            .iter()
            .filter(|question| question.ask.is_gate())
            .any(|question| answer(question) != Answer::Yes);
        if gated {
            return &[];
        }
        match self.outcome(answer) {
            Answer::Yes => &self.yes,
            Answer::No => &self.no,
            Answer::Unknown => &self.unknown,
        }
    }

    /// The fast-facts result: every answer unknown.
    pub fn unknown(&self) -> &[Diagnostic] {
        // Nothing to report whatever the questions: none read.
        if self.unknown.is_empty() {
            return &[];
        }
        self.resolve(|_| Answer::Unknown)
    }

    /// Whether no outcome reports anything.
    pub fn is_empty(&self) -> bool {
        self.yes.is_empty() && self.no.is_empty() && self.unknown.is_empty()
    }

    /// The case under the answers `known` gives where it knows one (the facts', the module
    /// summaries'), before any type layer: [`Settled::Decided`] with what it reports when they
    /// settle it, [`Settled::Open`] with the case holding only the questions left to ask
    /// otherwise. Resolving the open case with any answers to those gives what resolving
    /// `self` with the known answers and the same others gives.
    pub fn settle(&self, mut known: impl FnMut(&Question) -> Option<Answer>) -> Settled {
        let answers: Vec<Option<Answer>> = self.questions.iter().map(&mut known).collect();
        if answers.iter().all(Option::is_some) {
            return Settled::Decided(
                self.resolve(|question| known(question).unwrap_or_default())
                    .to_vec(),
            );
        }
        let questions = self.questions.iter().zip(&answers);
        // A gate known to answer anything but yes: nothing, whatever the rest.
        if questions.clone().any(|(question, answer)| {
            question.ask.is_gate() && answer.is_some_and(|a| a != Answer::Yes)
        }) {
            return Settled::Decided(Vec::new());
        }
        let disproven = questions
            .clone()
            .any(|(question, answer)| !question.ask.is_gate() && *answer == Some(Answer::No));
        if disproven {
            if self.no.is_empty() {
                return Settled::Decided(Vec::new());
            }
            // The outcome is `no`: only the unknown gates are left to decide whether it shows.
            let gates: Vec<Question> = questions
                .filter(|(question, answer)| question.ask.is_gate() && answer.is_none())
                .map(|(question, _)| *question)
                .collect();
            if gates.is_empty() {
                return Settled::Decided(self.no.clone());
            }
            return Settled::Open(Pending {
                questions: gates,
                yes: self.no.clone(),
                no: Vec::new(),
                unknown: Vec::new(),
            });
        }
        // Known answers are yes or unknown here; a known unknown keeps the outcome from being
        // yes: what the rest answer yes then reports what unknown does.
        let unproven = questions
            .clone()
            .any(|(question, answer)| !question.ask.is_gate() && *answer == Some(Answer::Unknown));
        Settled::Open(Pending {
            questions: questions
                .filter(|(_, answer)| answer.is_none())
                .map(|(question, _)| *question)
                .collect(),
            yes: if unproven {
                self.unknown.clone()
            } else {
                self.yes.clone()
            },
            no: self.no.clone(),
            unknown: self.unknown.clone(),
        })
    }

    /// Where the case is reported, for ordering: the first diagnostic of its first outcome
    /// that reports one.
    pub fn span(&self) -> Span {
        self.yes
            .iter()
            .chain(&self.unknown)
            .chain(&self.no)
            .next()
            .map_or_else(|| self.questions[0].span, |diagnostic| diagnostic.span)
    }
}

/// A question's token that names an import: the callee of `useThing()` imported from
/// `./thing` (`specifier` as written, `imported` the name taken there; a namespace's member by
/// its name). The project host decides an [`Ask::Accessor`] there from the module summaries
/// first (ARCHITECTURE.md D8: a function or value of its own type is no accessor), and asks the
/// type layer only what they cannot settle.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ImportedToken {
    pub token: Span,
    pub specifier: String,
    /// Empty for a token that names the module alone ([`Ask::MissingModule`], at its string
    /// literal).
    pub imported: String,
}

/// What [`Pending::settle`] leaves of a case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settled {
    /// The known answers decide it: what it reports.
    Decided(Vec<Diagnostic>),
    /// Still open: the case with only the questions left to ask.
    Open(Pending),
}

/// `pending` resolved with no type layer, merged into `diagnostics` in source order.
pub fn resolve_unknown(diagnostics: &mut Vec<Diagnostic>, pending: &[Pending]) {
    diagnostics.extend(pending.iter().flat_map(|case| case.unknown()).cloned());
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
}

/// Whether TypeScript checks the file (D12: a rule reports only what TypeScript accepts): the
/// shared fact, three-valued ([`solid_semantic::host`]). A rule treats
/// [`TypeScope::Unknown`] as [`TypeScope::Checked`] ([`TypeScope::may_be_checked`]).
pub use solid_semantic::host::TypeScope;

#[cfg(test)]
mod tests {
    use super::{Ask, Codes};

    /// Every question's spelling reads back as the question (caches store it).
    #[test]
    fn spellings_round_trip() {
        for ask in [
            Ask::Accessor,
            Ask::ArrayMap,
            Ask::ArrayOrTuple(super::Elements::new(1).unwrap()),
            Ask::ArrayOrTuple(super::Elements::new(12).unwrap()),
            Ask::Unnarrowed,
            Ask::AcceptsFunction,
            Ask::Any,
            Ask::Checked,
            Ask::MissingExport,
            Ask::ExportedBy(super::SolidModule::Solid),
            Ask::ExportedBy(super::SolidModule::Web),
            Ask::MissingModule,
            Ask::Renamed(super::Rename::IsEqual),
            Ask::rejected(&[2683]).unwrap(),
            Ask::rejected(&[7005, 2454, 2454, 18048]).unwrap(),
            Ask::rejected(&[1, 2, 3, 4, 5, 6, 7, 80_001]).unwrap(),
        ] {
            assert_eq!(Ask::parse(&ask.as_str()), Some(ask), "{ask:?}");
        }
        assert_eq!(
            Ask::rejected(&[7005, 2454]).unwrap().as_str(),
            "rejected:2454,7005"
        );
        // One spelling per question, and only sets that are one.
        for spelling in [
            "rejected:",
            "rejected:7005,2454",
            "rejected:2454,2454",
            "rejected:02454",
            "rejected:+2454",
            "rejected:0",
            "rejected:1,2,3,4,5,6,7,8,9",
            "rejected:2454,",
            "rejected 2454",
            "array-or-tuple:",
            "array-or-tuple:0",
            "array-or-tuple:01",
            "array-or-tuple:+1",
            "array-or-tuple:-1",
            "array-or-tuple:1,2",
            "array-or-tuple:4294967296",
            "this-accepted",
        ] {
            assert_eq!(Ask::parse(spelling), None, "{spelling}");
        }
        assert_eq!(Ask::rejected(&[]), None);
        assert_eq!(Ask::rejected(&[1, 2, 3, 4, 5, 6, 7, 8, 9]), None);
        assert_eq!(
            Ask::rejected(&[1, 1, 2, 3, 4, 5, 6, 7, 8]).map(|ask| ask.as_str().into_owned()),
            Some("rejected:1,2,3,4,5,6,7,8".to_owned())
        );
        let codes = Codes::new(&[7005, 2454]).unwrap();
        assert!(codes.contains(2454) && codes.contains(7005) && !codes.contains(2683));
    }
}

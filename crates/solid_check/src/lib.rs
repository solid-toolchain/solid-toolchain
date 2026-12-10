//! Checks: read-only passes over the compiler's own analysis (ARCHITECTURE.md D6).
//!
//! A [`Check`] is the read-only sibling of `solid_passes::Pass`. It receives the tree
//! (`&Module`), the facts the JSX transform computed on it (`&Facts`), the render plans when the
//! caller has them, and the [`AnalysisOptions`] they were computed under, and reports
//! [`Diagnostic`]s, with fix suggestions where one is known to be safe. It never mutates the tree
//! and never emits code: this crate sits in the analysis layer, below every emitter and pass, so
//! it cannot name an `AstBuilder` user, an emitter or a pass, and it only ever holds `&Module`.
//!
//! Lint rules are checks; each one's diagnostic code is its rule id (`solid/no-destructure`).
//! [`RULES`] lists them all, and [`run`] runs a selection ([`RuleSetting`]: a rule and the
//! severity to report it at) on one analyzed module. A check only reads facts the JSX transform
//! computes anyway ([`NEEDS`]), so a host runs checks on the transform's own analysis at no extra
//! parse or analysis (`solid_compile` asserts the inclusion).
//!
//! # Precision
//!
//! A rule reports only what it can decide from the compiler's facts: scopes and references as
//! the compiler resolved them, which tags are built-ins the compiler imports, which JSX
//! expressions carry a static marker, which elements the DOM renderer lays out. The built-ins
//! and the static marker are the analysis options' own; where the host does not attest them to
//! be the build's (`RenderConfig::static_marker`, `RenderConfig::built_ins`), a module whose
//! meaning they may change is not checked (`attested`). Where a rule
//! cannot be sure, it stays silent; a fix is offered only where the edit is known to compile
//! and to remove the diagnostic.

use oxc_ast::ast::{CallExpression, JSXChild, JSXElement, JSXOpeningElement};
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeId;
use solid_kernel::{Diagnostic, Severity, Span, Suggestion};
use solid_plan::Plans;
pub use solid_semantic::Needs;
use solid_semantic::{AnalysisOptions, Facts};
use solid_syntax::Module;
use types::{ImportedToken, Pending, Question};

mod attested;
pub use attested::{Unattested, marker_excerpt, marker_reason};
mod built_ins;
mod cx;
pub mod depth;
pub mod fix;
mod model;
mod rules;
pub mod types;
pub mod writers;

pub use cx::{
    Effects, Forward, Guards, InvalidTemplate, Layout, LayoutRefused, Loads, Place, Render, Shared,
    Stabbed, StyleEntry, StyleObject, StyleValue, TooDeep, Unbuilt, Unlaid, Unlowered, Unrendered,
    Unused, Unvalued,
};
pub use model::{
    ComponentFn, ComponentShapes, Import, Imports, Origins, Primitive, ServerOnly, is_solid_module,
    primitive,
};
pub use oxc_syntax::scope::ScopeId as Scope;
pub use rules::StyleProp;
pub use rules::preferred_source;
pub use rules::{Components as SelfClosingComponents, Html as SelfClosingHtml, SelfClosingComp};

/// A read-only pass that reports diagnostics (see the crate documentation).
pub trait Check: Sync {
    /// The rule id, used as every diagnostic's code: `solid/<rule>`.
    fn rule(&self) -> &'static str;
    /// One sentence on what the rule reports.
    fn description(&self) -> &'static str;
    /// The options this instance runs with, as they change what it reports (empty for a rule
    /// with none): part of a [`RuleSetting`]'s identity, its equality and its `Debug` (which a
    /// persistent cache keys on), so two configurations are never taken for one.
    fn options(&self) -> String {
        String::new()
    }
    /// The facts it reads: within [`NEEDS`], plus [`Needs::PLANS`] when it reads
    /// [`CheckCx::plans`]. A host that analyzes only for checks builds the render plans only
    /// when a rule it runs declares them ([`reads_plans`]), so a rule that reads plans without
    /// declaring them finds `None` there ([`CheckCx::render`] plans the module on first use
    /// instead). [`Needs::TYPES`] when it may ask the type layer
    /// ([`CheckCx::ask`]; [`asks_types`]). [`Needs::executes`] for a build when every report
    /// must be at a node proven to run there ([`CheckCx::push`]). [`EXECUTES_OPT_OUTS`] lists
    /// the rules that decline the filter on purpose, with why; nothing checks that a rule
    /// neither flagged nor listed stays silent in dead code (the probe bank's audit reports
    /// those, issues #259 to #267), only that a listed rule exists and does not flag.
    fn needs(&self) -> Needs {
        Needs::JSX
    }
    /// Whether nothing this check reads depends on which comment is the static marker (it reads
    /// the syntax alone): it still runs where the host does not attest the build's
    /// `staticMarker` and a comment sits where one is read (`attested`, W4). `false` unless
    /// shown: every fact over JSX (the JSX facts, the plans, the `<Show>` facts, prop
    /// constancy, placements) may read the marker.
    fn marker_blind(&self) -> bool {
        false
    }
    /// Whether the check's premise holds in a module another JSX runtime compiles
    /// (`cx::host::jsx_elsewhere`, a React package's): it reads Solid's API, imports or plain
    /// bindings, never the module's JSX or components as Solid's (review 3 F1: an import of a
    /// removed name fails to link whoever compiles the JSX). `false` unless shown; a check
    /// that also reads JSX skips that part there ([`CheckCx::jsx_elsewhere`]).
    fn premise_outside_jsx(&self) -> bool {
        false
    }
    /// Checks the whole module, in a walk of its own.
    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        let _ = cx;
    }
    /// What the runner's one shared walk of the module calls this check with. Checks that
    /// read components or JSX use these hooks rather than a walk of their own, so every
    /// check together costs one walk.
    fn visits(&self) -> Visits {
        Visits::default()
    }
    /// One component (a function [`ComponentShapes`] holds), with [`Visits::components`].
    fn component(&self, cx: &mut CheckCx<'_, '_>, component: ComponentFn<'_, '_>) {
        let _ = (cx, component);
    }
    /// A JSX element's opening tag, with [`Visits::jsx_elements`].
    fn jsx_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXOpeningElement<'_>) {
        let _ = (cx, element);
    }
    /// A JSX child and the scope it is written in, with [`Visits::jsx_children`].
    fn jsx_child(&self, cx: &mut CheckCx<'_, '_>, child: &JSXChild<'_>, scope: ScopeId) {
        let _ = (cx, child, scope);
    }
    // whole-element hook:begin
    /// A JSX element with its attributes and children, before either is walked, with
    /// [`Visits::jsx_whole_elements`].
    fn jsx_whole_element(&self, cx: &mut CheckCx<'_, '_>, element: &JSXElement<'_>) {
        let _ = (cx, element);
    }
    // whole-element hook:end
    /// A call expression, before its callee and arguments are walked, with [`Visits::calls`].
    fn call(&self, cx: &mut CheckCx<'_, '_>, call: &CallExpression<'_>) {
        let _ = (cx, call);
    }
    /// What the rule's fixes do to the compiled output, which decides whether the fix-offer
    /// gate ([`CheckCx::push`]) withholds them where the module visibly replaces or observes a
    /// built-in ([`FixOutput::Changes`], the default: a rule that says nothing is gated).
    fn fix_output(&self) -> FixOutput {
        FixOutput::Changes
    }
}

/// What a rule's fixes do to the compiled output ([`Check::fix_output`]).
///
/// The fix-offer gate (#232 part A, #350): a fix whose compiled output differs runs other
/// built-ins, or the same ones in another order, at the first render (`.map` → `<For>` stops
/// calling `Array.prototype.map` and pushes other runtime work; `onclick` → `onClick` swaps a
/// `setAttribute` for a delegated listener; `innerHTML` → `textContent` calls another setter).
/// A patch or observer the module makes sees that (`Element.prototype.setAttribute`,
/// `Array.prototype.push`, a `MutationObserver`), so such a fix is offered only where fact F4
/// finds every group intact ([`CheckCx::builtins_intact`]). The report always stays. The gate
/// is checked in one place, where a case is recorded, so no rule can forget it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixOutput {
    /// The fixed module compiles to other code: its fixes are withheld unless
    /// [`CheckCx::builtins_intact`].
    Changes,
    /// The fixed module compiles to the same code (a self-closed element without children is
    /// the element with its closing tag): nothing to withhold.
    Same,
    /// The reported module does not load (an import that does not link): there is no
    /// behaviour of it to keep, and the fix is not gated on F4.
    NotLoaded,
}

/// Which hooks of a [`Check`] the shared walk calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Visits {
    pub components: bool,
    pub jsx_elements: bool,
    pub jsx_children: bool,
    // whole-element hook:begin
    pub jsx_whole_elements: bool,
    // whole-element hook:end
    pub calls: bool,
}

/// What every check reads: what the JSX transform computes, no more. A host that runs checks
/// on the transform's analysis needs nothing beyond it.
pub const NEEDS: Needs = Needs::JSX.union(Needs::BUILTIN_SHADOWING);

/// Whether any of `rules` reads the render plans ([`Needs::PLANS`] in its [`Check::needs`]): a
/// host that analyzes only for checks builds them then, and only then.
pub fn reads_plans(rules: &[RuleSetting]) -> bool {
    rules
        .iter()
        .any(|setting| setting.check.needs().contains(Needs::PLANS))
}

/// Whether any of `rules` may ask the type layer ([`Needs::TYPES`] in its [`Check::needs`]): a
/// host starts a type oracle only for a run that can ask it something.
pub fn asks_types(rules: &[RuleSetting]) -> bool {
    rules
        .iter()
        .any(|setting| setting.check.needs().contains(Needs::TYPES))
}

/// The ids of `rules` that read the coverage ([`Needs::COVERAGE`]: [`CheckCx::type_scope`] and
/// the gates built on it), in their order: the rules whose reports in a file rest on whether
/// TypeScript checks it, or accepts the code, named by a host's notice when that cannot be
/// known.
pub fn reading_coverage(rules: &[RuleSetting]) -> Vec<&'static str> {
    rules
        .iter()
        .filter(|setting| setting.check.needs().contains(Needs::COVERAGE))
        .map(|setting| setting.check.rule())
        .collect()
}

/// Every rule, in id order: each rule module's [`RuleMeta`] (`src/rules/<rule>.rs`, a
/// `pub(crate) const RULE`), collected by `build.rs`. A new rule is a new file: no list here.
pub static REGISTRY: &[RuleMeta] = rules::REGISTRY;

/// Every rule's check, in [`REGISTRY`]'s order.
pub static RULES: &[&dyn Check] = rules::RULES;

thread_local! {
    /// [`unfiltered`] is running on this thread.
    static UNFILTERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `run` with every rule's [`Needs::executes`] ignored on this thread: what a flagged
/// rule's own logic reports, for its tests (the dead-path harness's reference, the fixes'
/// tests). Never for a host.
#[doc(hidden)]
pub fn unfiltered<R>(run: impl FnOnce() -> R) -> R {
    let before = UNFILTERED.replace(true);
    let result = run();
    UNFILTERED.set(before);
    result
}

/// The rules that do not filter on `executes` (research F1, [`Needs::executes`]) although
/// they report code that may never run, each with why: what they report is wrong as written
/// wherever it is, or their reports sit where `executes` proves nothing yet. Listed in
/// `crates/solid_check/README.md` (`rule-list:check-executes`).
pub const EXECUTES_OPT_OUTS: &[(&str, &str)] = &[
    (
        "solid/jsx-no-script-url",
        "the claim is the source's (#388): JSX that writes a `javascript:` URL into a URL sink is the defect wherever it is, run or not",
    ),
    (
        "solid/reactivity",
        "a read that loses reactivity is wrong in the code as written; it misbehaves whenever the component runs, and the fix keeps code that never runs correct",
    ),
    (
        "solid/components-return-once",
        "its claim is about the condition, not about the return running (an early return is conditional by definition): filtering would need a span of its own",
    ),
    (
        "solid/no-browser-globals-in-server-function",
        "it reports in server functions, which executes does not accept as entries until server functions are",
    ),
];

/// What a rule declares besides its [`Check`]: its levels in eslint-plugin-solid's presets and
/// the options it reads. `solid_project` builds the presets and the option checks from it.
#[derive(Clone, Copy)]
pub struct RuleMeta {
    pub check: &'static dyn Check,
    pub presets: Presets,
    /// The option names it reads (a subset of the plugin's schema); the others are accepted
    /// and reported as unsupported.
    pub options: &'static [&'static str],
}

impl RuleMeta {
    /// A rule with no options.
    pub const fn new(check: &'static dyn Check, presets: Presets) -> Self {
        Self {
            check,
            presets,
            options: &[],
        }
    }

    pub const fn with_options(self, options: &'static [&'static str]) -> Self {
        Self { options, ..self }
    }
}

impl std::fmt::Debug for RuleMeta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuleMeta")
            .field("rule", &self.check.rule())
            .field("presets", &self.presets)
            .field("options", &self.options)
            .finish()
    }
}

/// A rule's level in each of eslint-plugin-solid's presets (`solid/recommended`,
/// `solid/typescript`, `solid/v2`, `solid/v2-strict`): `None` when the preset does not name
/// it, else `0` (off), `1` (warn) or `2` (error), as the plugin's `configs` write them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Presets {
    pub recommended: Option<u8>,
    pub typescript: Option<u8>,
    pub v2: Option<u8>,
    pub v2_strict: Option<u8>,
}

impl Presets {
    /// `[recommended, typescript, v2, v2-strict]`.
    pub const fn levels(levels: [Option<u8>; 4]) -> Self {
        Self {
            recommended: levels[0],
            typescript: levels[1],
            v2: levels[2],
            v2_strict: levels[3],
        }
    }

    /// In every preset at one level.
    pub const fn all(level: u8) -> Self {
        Self::levels([Some(level); 4])
    }

    /// Only in `v2` and `v2-strict`.
    pub const fn v2(v2: u8, strict: u8) -> Self {
        Self::levels([None, None, Some(v2), Some(strict)])
    }

    /// Only in `v2-strict`.
    pub const fn strict(level: u8) -> Self {
        Self::levels([None, None, None, Some(level)])
    }

    /// In `recommended` and `typescript` at one level, in `v2`/`v2-strict` at another.
    pub const fn split(v1: u8, v2: u8) -> Self {
        Self::levels([Some(v1), Some(v1), Some(v2), Some(v2)])
    }

    /// In no preset.
    pub const NONE: Self = Self::levels([None; 4]);
}

/// The registered rule with id `id`.
pub fn registered(id: &str) -> Option<&'static RuleMeta> {
    REGISTRY.iter().find(|meta| meta.check.rule() == id)
}

/// The rule with id `id` (`solid/prefer-for`).
pub fn rule(id: &str) -> Option<&'static dyn Check> {
    RULES.iter().copied().find(|check| check.rule() == id)
}

/// A rule to run and the severity its diagnostics carry.
#[derive(Clone, Copy)]
pub struct RuleSetting {
    pub check: &'static dyn Check,
    pub severity: Severity,
}

impl RuleSetting {
    pub fn new(check: &'static dyn Check, severity: Severity) -> Self {
        Self { check, severity }
    }
}

impl std::fmt::Debug for RuleSetting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuleSetting")
            .field("rule", &self.check.rule())
            .field("options", &self.check.options())
            .field("severity", &self.severity)
            .finish()
    }
}

/// The same rule, with the same options ([`Check::options`]), at the same severity.
impl PartialEq for RuleSetting {
    fn eq(&self, other: &Self) -> bool {
        self.check.rule() == other.check.rule()
            && self.severity == other.severity
            && self.check.options() == other.check.options()
    }
}

impl Eq for RuleSetting {}

/// Every rule as a warning.
pub fn recommended() -> Vec<RuleSetting> {
    RULES
        .iter()
        .map(|check| RuleSetting::new(*check, Severity::Warning))
        .collect()
}

/// What a check reads, and where it reports.
pub struct CheckCx<'c, 'a> {
    pub module: &'c Module<'a>,
    pub facts: &'c Facts,
    /// The render plans, when the caller computed them: always when a rule of the run declares
    /// [`Needs::PLANS`] ([`Check::needs`]), and on any compile's own analysis.
    pub plans: Option<&'c Plans>,
    pub options: &'c AnalysisOptions<'c>,
    shared: &'c Shared,
    rule: &'static str,
    severity: Severity,
    /// Whether the rule declared [`Needs::TYPES`].
    types: bool,
    /// Whether the rule declared [`Needs::COVERAGE`] (it reads [`CheckCx::type_scope`]).
    coverage: bool,
    /// The build the rule declared [`Needs::executes`] for: its reports at a node not proven
    /// to run there are dropped ([`CheckCx::push`]).
    filtered: Option<solid_semantic::host::Build>,
    /// The invoked functions with the entries the rule opts in to ([`CheckCx::opt_in`]):
    /// what [`CheckCx::push`] asks instead of [`CheckCx::executes`] once set.
    opted: Option<solid_semantic::executes::Executes>,
    /// The rule's [`Check::fix_output`]: whether the fix-offer gate applies to its cases.
    fix_output: FixOutput,
    out: &'c mut Checked,
}

impl<'c, 'a> CheckCx<'c, 'a> {
    pub fn source(&self) -> &'a str {
        self.module.source()
    }

    /// The source text of `node`.
    pub fn text(&self, node: &impl GetSpan) -> &'a str {
        let span = node.span();
        &self.module.source()[span.start as usize..span.end as usize]
    }

    /// Reports `message` at `span` under this rule's id and severity, with `suggestions` (each
    /// a complete alternative). Nothing is reported in server-only code ([`ServerOnly`]).
    pub fn report(&mut self, span: Span, message: impl Into<String>, suggestions: Vec<Suggestion>) {
        if self.server_code().holds(span) {
            return;
        }
        self.push(Case::Reported(Diagnostic {
            code: self.rule,
            severity: self.severity,
            span,
            message: message.into(),
            suggestions,
        }));
    }

    /// [`CheckCx::report`], with the [`Needs::executes`] filter asking whether the node at `at`
    /// runs instead of the reported one at `span`: `at` is a node whose running runs the
    /// reported one, where `executes` proves nothing of the reported node itself (a native
    /// element's tag, for a value in its attribute: the renderer applies it in an effect created
    /// with the element; `Completion::deferred`). The caller vouches that `at` running runs
    /// `span`; nothing checks it. For an attribute that holds only in part: Solid's compiler
    /// runs the element's template's eager parts and inserts first, then one effect with all its
    /// attributes, so a throw in another of those stops the value (#277); the caller proves
    /// those parts complete too (fact M6: `CheckCx::template`).
    pub(crate) fn report_ran_at(
        &mut self,
        at: Span,
        span: Span,
        message: impl Into<String>,
        suggestions: Vec<Suggestion>,
    ) {
        if self.server_code().holds(span) {
            return;
        }
        let diagnostic = Diagnostic {
            code: self.rule,
            severity: self.severity,
            span,
            message: message.into(),
            suggestions,
        };
        self.push(Case::ReportedAt(diagnostic, at));
    }

    /// The one way a rule's report reaches the output, whichever helper made it: a rule that
    /// declared [`Needs::executes`] for a build reports nothing at a node not proven to run
    /// there ([`CheckCx::executes`]: `Exec::Proven`; for [`Case::ReportedAt`], at the node it
    /// names); a case left to the host's questions keeps only its diagnostics that do (none
    /// left: no case).
    ///
    /// It is also the fix-offer gate (#232 part A, [`FixOutput`]): where the rule's fixes
    /// change the compiled output and the module visibly replaces or observes a built-in
    /// ([`CheckCx::builtins_intact`] false), every suggestion is withheld; the report stays.
    pub(crate) fn push(&mut self, mut case: Case) {
        // F4 is asked only of a case that offers a fix.
        let offers = match &case {
            Case::Reported(diagnostic) | Case::ReportedAt(diagnostic, _) => {
                !diagnostic.suggestions.is_empty()
            }
            Case::Asked {
                yes, no, unknown, ..
            } => yes
                .iter()
                .chain(no)
                .chain(unknown)
                .any(|diagnostic| !diagnostic.suggestions.is_empty()),
        };
        if offers && self.withholds_fixes() {
            match &mut case {
                Case::Reported(diagnostic) | Case::ReportedAt(diagnostic, _) => {
                    diagnostic.suggestions.clear();
                }
                Case::Asked {
                    yes, no, unknown, ..
                } => {
                    for diagnostic in yes.iter_mut().chain(no).chain(unknown) {
                        diagnostic.suggestions.clear();
                    }
                }
            }
        }
        match case {
            Case::Reported(diagnostic) => {
                if self.runs(diagnostic.span) {
                    self.out.diagnostics.push(diagnostic);
                }
            }
            Case::ReportedAt(diagnostic, at) => {
                if self.runs(at) {
                    self.out.diagnostics.push(diagnostic);
                }
            }
            Case::Asked {
                questions,
                mut yes,
                mut no,
                mut unknown,
            } => {
                if self.filtered.is_some() {
                    for diagnostics in [&mut yes, &mut no, &mut unknown] {
                        diagnostics.retain(|diagnostic| self.runs(diagnostic.span));
                    }
                    if yes.is_empty() && no.is_empty() && unknown.is_empty() {
                        return;
                    }
                }
                self.out
                    .pending
                    .push(Pending::new(questions, yes, no, unknown));
            }
        }
    }

    /// Whether the fix-offer gate withholds this rule's fixes in this module ([`FixOutput`]):
    /// they change the compiled output, and some F4 group is not intact.
    pub(crate) fn withholds_fixes(&self) -> bool {
        self.fix_output == FixOutput::Changes && !self.builtins_intact()
    }

    /// The node at `span` may be reported: the rule filters on no build, or it runs in that
    /// one.
    fn runs(&self, span: Span) -> bool {
        self.filtered.is_none_or(|build| {
            let exec = match &self.opted {
                Some(executes) => self.executes_by(executes, span, build),
                None => self.executes(span, build),
            };
            exec == solid_semantic::executes::Exec::Proven
        })
    }

    /// For a rule that declares [`Needs::executes`]: its later reports are filtered with the
    /// extra `entries` it opts in to (ruling E: only for a claim that holds whatever context
    /// the entry runs in). The claims are the rule's own: they hold for
    /// this rule's reports alone. A rule that does not filter: nothing.
    pub(crate) fn opt_in(&mut self, entries: solid_semantic::executes::Entries) {
        if let Some(build) = self.filtered {
            self.opted = self.executes_with(build, entries);
        }
    }

    /// The entry the chain invoking `function` starts from, by the executes
    /// [`CheckCx::opt_in`] made (`solid_semantic::executes::Executes::entry`); `None` where
    /// none was made or the function is not proven invoked.
    pub(crate) fn opted_entry(
        &self,
        function: solid_semantic::calls::FnId,
    ) -> Option<solid_semantic::executes::Entry> {
        self.opted.as_ref()?.entry(function)
    }

    // no-invalid-server-capture: begin
    /// [`CheckCx::report`], in server-only code too: for what is wrong with the server code
    /// itself (a server function's captures), with no fix. (`valid-use-server`'s helper too.)
    pub(crate) fn report_in_server_code(&mut self, span: Span, message: impl Into<String>) {
        self.push(Case::Reported(Diagnostic {
            code: self.rule,
            severity: self.severity,
            span,
            message: message.into(),
            suggestions: Vec::new(),
        }));
    }
    // no-invalid-server-capture: end

    /// A diagnostic under this rule's id and severity, to hand to [`CheckCx::ask`].
    pub fn diagnostic(
        &self,
        span: Span,
        message: impl Into<String>,
        suggestions: Vec<Suggestion>,
    ) -> Diagnostic {
        Diagnostic {
            code: self.rule,
            severity: self.severity,
            span,
            message: message.into(),
            suggestions,
        }
    }

    /// Records that the question at `token` names `import` ([`ImportedToken`]): a host with the
    /// module summaries may settle it from them before asking the type layer.
    pub fn imported_token(&mut self, token: Span, import: &Import) {
        if self.server_code().holds(token) {
            return;
        }
        self.imported_token_in_server_code(token, import);
    }

    /// [`CheckCx::imported_token`], in server-only code too: for a question a rule asks there
    /// ([`CheckCx::ask_in_server_code`]: `valid-use-server`'s import that fails to link in a
    /// module-level directive file, which the server build runs as written).
    pub(crate) fn imported_token_in_server_code(&mut self, token: Span, import: &Import) {
        self.out.imported.push(ImportedToken {
            token,
            specifier: import.source.to_string(),
            imported: import.imported.clone(),
        });
    }

    /// Reports a case that depends on the type layer's answers to `questions` (ARCHITECTURE.md
    /// D12, [`types`]): `yes` when every answer proves it, `no` when one disproves it,
    /// `unknown` otherwise, which must be what the rule reports without a type layer (its
    /// fast-facts result). Only for a rule declaring [`Needs::TYPES`]; nothing in server-only
    /// code, as [`CheckCx::report`].
    pub fn ask(
        &mut self,
        questions: Vec<Question>,
        yes: Option<Diagnostic>,
        no: Option<Diagnostic>,
        unknown: Option<Diagnostic>,
    ) {
        debug_assert!(self.types, "{} asks types without Needs::TYPES", self.rule);
        debug_assert!(!questions.is_empty());
        let span = yes
            .iter()
            .chain(&unknown)
            .chain(&no)
            .next()
            .map(|diagnostic| diagnostic.span);
        if span.is_some_and(|span| self.server_code().holds(span)) {
            return;
        }
        self.ask_in_server_code(questions, yes, no, unknown);
    }

    // no-invalid-server-capture: begin
    /// [`CheckCx::ask`], in server-only code too ([`CheckCx::report_in_server_code`]'s
    /// counterpart).
    pub(crate) fn ask_in_server_code(
        &mut self,
        questions: Vec<Question>,
        yes: Option<Diagnostic>,
        no: Option<Diagnostic>,
        unknown: Option<Diagnostic>,
    ) {
        debug_assert!(self.types, "{} asks types without Needs::TYPES", self.rule);
        debug_assert!(!questions.is_empty());
        if yes.is_none() && no.is_none() && unknown.is_none() {
            return;
        }
        self.push(Case::Asked {
            questions,
            yes: yes.into_iter().collect(),
            no: no.into_iter().collect(),
            unknown: unknown.into_iter().collect(),
        });
    }
    // no-invalid-server-capture: end

    /// [`CheckCx::ask`] for several diagnostics reported only when every answer to the same
    /// `questions` proves them (nothing on no or unknown): one case, so the questions are asked
    /// once however many diagnostics hang on them. Nothing in server-only code.
    pub fn ask_shared(&mut self, questions: Vec<Question>, mut yes: Vec<Diagnostic>) {
        debug_assert!(self.types, "{} asks types without Needs::TYPES", self.rule);
        debug_assert!(!questions.is_empty());
        let server = self.server_code();
        yes.retain(|diagnostic| !server.holds(diagnostic.span));
        if yes.is_empty() {
            return;
        }
        self.push(Case::Asked {
            questions,
            yes,
            no: Vec::new(),
            unknown: Vec::new(),
        });
    }
}

/// What a rule records ([`CheckCx::push`]): a diagnostic, or a case the host's answers to
/// `questions` resolve ([`Pending`]).
pub(crate) enum Case {
    Reported(Diagnostic),
    /// A diagnostic whose node runs when the node at the span does ([`CheckCx::report_ran_at`]).
    ReportedAt(Diagnostic, Span),
    Asked {
        questions: Vec<Question>,
        yes: Vec<Diagnostic>,
        no: Vec<Diagnostic>,
        unknown: Vec<Diagnostic>,
    },
}

/// Runs `rules` on `module`, analyzed into `facts` (and `plans`) under `options`; their
/// diagnostics in source order. A lowered TSRX module is checked like any other: its spans are
/// the `.tsrx` file's, and the tools drop what lands on generated code and the fixes that do not
/// reload as TSRX (`solid_frontend`'s `admit`, ARCHITECTURE.md D11); the compile's own entries
/// (`transform` with checks, `check`) do not run the rules on TSRX.
///
/// With no type layer: the cases a rule left to the type layer ([`CheckCx::ask`]) are resolved
/// as unknown, the rules' fast-facts results ([`run_typed`] keeps them pending).
pub fn run(
    module: &Module<'_>,
    facts: &Facts,
    plans: Option<&Plans>,
    options: &AnalysisOptions<'_>,
    rules: &[RuleSetting],
) -> Vec<Diagnostic> {
    let Checked {
        mut diagnostics,
        pending,
        ..
    } = run_typed(module, facts, plans, options, rules, &Shared::default());
    types::resolve_unknown(&mut diagnostics, &pending);
    diagnostics
}

/// The rules whose outcome, in the run on `shared`, rests on Solid's identity where the host
/// can still ask its resolver for it ([`solid_semantic::host::Alias::OpaqueSolidAsk`], read as
/// kept): those that read a fact built on it ([`Shared::identity_rules`]), when the entry
/// opaque would have answered otherwise (no other reason holds the identity unproven; none
/// then). What those rules found holds only if the host's resolver keeps Solid's packages in
/// place there; otherwise the host checks again with the entry opaque (#86). A rule not listed
/// found what it finds with the entry opaque.
pub fn identity_rules(options: &AnalysisOptions<'_>, shared: &Shared) -> Vec<&'static str> {
    let Some(asked) = shared.asked_solid_host() else {
        return Vec::new();
    };
    let Some(unasked) = options.host.render.solid_unasked() else {
        return Vec::new();
    };
    let unasked =
        solid_semantic::calls::Host::of_bundler(unasked.aliases.known().map(Vec::as_slice))
            .resolved(options.host.redirects())
            .jsx_elsewhere(shared.jsx_elsewhere_read(options))
            .pragma_ignored(
                options.host.render.pragma_ignored == solid_semantic::host::Known::Known(true),
            );
    if unasked == asked {
        return Vec::new();
    }
    shared.identity_rules()
}

/// Whether code outside an element may write it (`CheckCx::writers_outside`), answered once
/// into `shared` for a host's `solid/no-accessor-as-prop`, which reads the answer without facts
/// (`Shared::writers_outside`): [`run_typed`] asks it, and a host that runs no lint rule on the
/// module but the project rule asks it here (`solid_compile`'s `Session::checked`).
pub fn prime_writers_outside(
    module: &Module<'_>,
    facts: &Facts,
    plans: Option<&Plans>,
    options: &AnalysisOptions<'_>,
    shared: &Shared,
) {
    // The same for every element whatever else the run asked (review 4 F3). Only a module
    // with a JSX expression attribute has a candidate.
    if module.source().contains("={") || module.source().contains("= {") {
        let mut scratch = Checked::default();
        let cx = CheckCx {
            module,
            facts,
            plans,
            options,
            shared,
            rule: "solid/no-accessor-as-prop",
            severity: Severity::Warning,
            types: false,
            coverage: false,
            filtered: None,
            opted: None,
            fix_output: FixOutput::Changes,
            out: &mut scratch,
        };
        cx.outside_writers();
    }
}

/// What [`run_typed`] found: the diagnostics the facts decide, and the cases that depend on
/// type answers ([`types::Pending`]).
#[derive(Clone, Debug, Default)]
pub struct Checked {
    /// In source order.
    pub diagnostics: Vec<Diagnostic>,
    /// In source order of where they report.
    pub pending: Vec<Pending>,
    /// The questions' tokens that name an import, sorted, without repeats.
    pub imported: Vec<ImportedToken>,
    /// What an unattested static marker or built-in left unchecked (`attested`, W4).
    pub unattested: Unattested,
}

/// [`run`], keeping the cases the rules left to the type layer: a host with a type oracle
/// answers their questions and resolves them ([`types::Pending::resolve`]). `shared`: the
/// module's facts slots ([`Shared`]), which a host keeping the module across runs keeps with it.
pub fn run_typed(
    module: &Module<'_>,
    facts: &Facts,
    plans: Option<&Plans>,
    options: &AnalysisOptions<'_>,
    rules: &[RuleSetting],
    shared: &Shared,
) -> Checked {
    let mut out = Checked::default();
    prime_writers_outside(module, facts, plans, options, shared);
    // Another JSX runtime compiles the module (`cx::host::jsx_elsewhere`: its package names
    // React's or Preact's and none of Solid's, and neither a Solid pragma nor a JSX-free Solid
    // module says otherwise, review lane-a F1): its JSX and components are not Solid's, and
    // every rule whose premise reads them (Solid's components, props, reactivity, JSX) is not
    // run (the lane A delta: `no-destructure` on a React site's components). The rules that
    // read only Solid's API, imports or plain bindings still run ([`Check::premise_outside_jsx`],
    // review 3 F1).
    let outside_jsx: Vec<RuleSetting>;
    let rules = if shared.jsx_elsewhere(module, options) {
        outside_jsx = rules
            .iter()
            .filter(|setting| setting.check.premise_outside_jsx())
            .copied()
            .collect();
        &outside_jsx[..]
    } else {
        rules
    };
    // A pragma TypeScript versions may read apart (`solid_semantic::pragmas::ambiguous`): whether
    // TypeScript checks the file is unknowable, so every rule whose reports rest on it
    // ([`Needs::COVERAGE`]) is silent there, neither reporting nor asking the host.
    let kept: Vec<RuleSetting>;
    let rules = if solid_semantic::pragmas::ambiguous(&module.program) {
        kept = rules
            .iter()
            .filter(|setting| !setting.check.needs().contains(Needs::COVERAGE))
            .copied()
            .collect();
        &kept[..]
    } else {
        rules
    };
    if rules.is_empty() {
        return out;
    }
    // A static marker or a built-in the host does not attest to be the analysis's, where the
    // module's meaning may rest on it (`attested`, W4): nothing is checked, or, for the marker,
    // only what reads the syntax alone.
    out.unattested = attested::unattested(module, facts, options);
    let blind: Vec<RuleSetting>;
    let rules = match out.unattested {
        Unattested::No => rules,
        Unattested::BuiltIns => return out,
        Unattested::Marker(_) => {
            blind = rules
                .iter()
                .filter(|setting| setting.check.marker_blind())
                .copied()
                .collect();
            if blind.is_empty() {
                return out;
            }
            &blind[..]
        }
    };
    check_rules(module, facts, plans, options, rules, shared, &mut out);
    // R4b: where the type layer may tell keys F4 could not, and telling them changes its
    // verdict, the rules run again under that verdict; what differs is reported by the
    // answers (`combine_told`).
    if options.host.answers_types
        && let Some(told) = shared.told(module, &facts.scoping, options)
    {
        let assuming = shared.assuming(told.intrinsics);
        let mut second = Checked {
            unattested: out.unattested,
            ..Checked::default()
        };
        check_rules(module, facts, plans, options, rules, &assuming, &mut second);
        combine_told(&mut out, second, &told.questions);
    }
    verify_fixes(&mut out, module, options, shared, rules);
    out.diagnostics
        .sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
    out.pending.sort_by_key(|case| {
        let span = case.span();
        (span.start, span.end)
    });
    out.imported.sort();
    out.imported.dedup();
    out
}

/// R4b: `told`, the rules' output where every key the type layer may tell is told, into `out`,
/// theirs where none is. `out` stays as it is: its facts hold whatever the answers, so what it
/// reports is right in either case. What only `told` reports (a diagnostic, or a case left to
/// the type layer that `out` does not leave) is reported only where every one of `questions`
/// answers yes: they are gates ([`types::Ask::KeyNames`]).
fn combine_told(out: &mut Checked, told: Checked, questions: &[Question]) {
    let key =
        |diagnostic: &Diagnostic| (diagnostic.span.start, diagnostic.span.end, diagnostic.code);
    // `out`'s diagnostics by where and what they report: each of `told`'s takes an equal one.
    let mut ours: std::collections::BTreeMap<(u32, u32, &str), Vec<&Diagnostic>> =
        std::collections::BTreeMap::new();
    for diagnostic in &out.diagnostics {
        ours.entry(key(diagnostic)).or_default().push(diagnostic);
    }
    let mut only_told = Vec::new();
    for diagnostic in told.diagnostics {
        solid_kernel::work::tick();
        let same = ours.get_mut(&key(&diagnostic)).and_then(|same| {
            let index = same.iter().position(|other| **other == diagnostic)?;
            Some(same.swap_remove(index))
        });
        if same.is_none() {
            only_told.push(diagnostic);
        }
    }
    let mut added = Vec::new();
    for diagnostic in only_told {
        added.push(Pending::new(
            questions.to_vec(),
            vec![diagnostic.clone()],
            vec![diagnostic.clone()],
            vec![diagnostic],
        ));
    }
    // `out`'s cases by where they report: each of `told`'s takes an equal one.
    let mut cases: std::collections::BTreeMap<(u32, u32), Vec<&Pending>> =
        std::collections::BTreeMap::new();
    for case in &out.pending {
        let span = case.span();
        cases.entry((span.start, span.end)).or_default().push(case);
    }
    for case in told.pending {
        solid_kernel::work::tick();
        let span = case.span();
        let same = cases.get_mut(&(span.start, span.end)).and_then(|same| {
            let index = same.iter().position(|other| **other == case)?;
            Some(same.swap_remove(index))
        });
        if same.is_some() {
            continue;
        }
        let mut own = case.own().to_vec();
        own.extend_from_slice(questions);
        let mut gated = Pending::new(own, case.yes, case.no, case.unknown);
        for fix in case.fixes {
            gated.gate(fix.suggestion, fix.questions);
        }
        added.push(gated);
    }
    out.pending.extend(added);
    // Sorted and deduplicated by `run_typed`.
    out.imported.extend(told.imported);
}

/// The rules of `rules` on `module`, under the slots `shared`, into `out`.
fn check_rules(
    module: &Module<'_>,
    facts: &Facts,
    plans: Option<&Plans>,
    options: &AnalysisOptions<'_>,
    rules: &[RuleSetting],
    shared: &Shared,
    out: &mut Checked,
) {
    for setting in rules {
        let needs = setting.check.needs();
        debug_assert!(
            NEEDS
                .union(Needs::PLANS)
                .union(Needs::TYPES)
                .union(Needs::COVERAGE)
                .union(Needs::EXECUTES_CLIENT)
                .union(Needs::EXECUTES_SERVER)
                .contains(needs)
        );
        debug_assert!(
            plans.is_some() || !needs.contains(Needs::PLANS),
            "{} reads the render plans",
            setting.check.rule()
        );
        let mut cx = context(module, facts, plans, options, shared, setting, out);
        setting.check.run(&mut cx);
    }
    let hooked = |pick: fn(Visits) -> bool| -> Vec<&RuleSetting> {
        rules
            .iter()
            .filter(|setting| pick(setting.check.visits()))
            .collect()
    };
    let mut runner = Runner {
        module,
        facts,
        plans,
        options,
        shared,
        components: hooked(|visits| visits.components),
        elements: hooked(|visits| visits.jsx_elements),
        children: hooked(|visits| visits.jsx_children),
        whole: hooked(|visits| visits.jsx_whole_elements),
        calls: hooked(|visits| visits.calls),
        out,
    };
    if !(runner.components.is_empty()
        && runner.elements.is_empty()
        && runner.children.is_empty()
        && runner.whole.is_empty()
        && runner.calls.is_empty())
    {
        let components = !runner.components.is_empty();
        let renderers = components && solid_semantic::components::renderers(shared.imports(module));
        model::walk_module(module, components, renderers, &mut runner);
    }
}

/// Turns the suggestions the rules made [`Suggestion::verified`] into fix gates (research 2.3,
/// T1 and T4), and clears their mark: in a file TypeScript does not check
/// ([`types::TypeScope::Unchecked`]) each is offered as it is, nothing to compare; in one it may
/// check, each is gated on its [`types::Ask::Verify`] question, a diagnostic reported outright
/// becoming a case with no question of its own; where TypeScript versions may read the file's
/// pragmas apart (`solid_semantic::pragmas::ambiguous`), each is withheld (the type layer reads
/// them as one version does). A rule that does not declare [`Needs::TYPES`] cannot ask: its
/// verified suggestions are withheld in a file TypeScript may check.
fn verify_fixes(
    out: &mut Checked,
    module: &Module<'_>,
    options: &AnalysisOptions<'_>,
    shared: &Shared,
    rules: &[RuleSetting],
) {
    let marked = |diagnostic: &Diagnostic| diagnostic.suggestions.iter().any(|fix| fix.verify);
    if !out.diagnostics.iter().any(marked)
        && !out.pending.iter().any(|case| {
            case.yes
                .iter()
                .chain(&case.no)
                .chain(&case.unknown)
                .any(marked)
        })
    {
        return;
    }
    // `None`: withheld; `Some(false)`: offered; `Some(true)`: asked.
    let ask = if solid_semantic::pragmas::ambiguous(&module.program) {
        None
    } else {
        Some(shared.type_scope(&module.program, options) != types::TypeScope::Unchecked)
    };
    let asks = |code: &str| {
        let asks = rules.iter().any(|setting| {
            setting.check.rule() == code && setting.check.needs().contains(Needs::TYPES)
        });
        debug_assert!(asks, "{code} verifies a suggestion without Needs::TYPES");
        asks
    };
    // Clears the marks of `diagnostic`'s suggestions; the verified ones, by what `ask` says
    // of them.
    let settle = |diagnostic: &mut Diagnostic, asked: &mut Vec<Suggestion>| {
        let ask = ask.filter(|_| diagnostic.suggestions.iter().any(|fix| fix.verify));
        let ask = match ask {
            Some(true) if !asks(diagnostic.code) => None,
            ask => ask,
        };
        diagnostic.suggestions.retain_mut(|fix| {
            if !std::mem::take(&mut fix.verify) {
                return true;
            }
            match ask {
                None => false,
                Some(false) => true,
                Some(true) => {
                    if !asked.contains(fix) {
                        asked.push(fix.clone());
                    }
                    true
                }
            }
        });
    };
    let gate = |case: &mut Pending, asked: Vec<Suggestion>| {
        for fix in asked {
            let question = Question::verify(&fix);
            case.gate(fix, question.into_iter().collect());
        }
    };
    let mut kept = Vec::with_capacity(out.diagnostics.len());
    for mut diagnostic in std::mem::take(&mut out.diagnostics) {
        if !marked(&diagnostic) {
            kept.push(diagnostic);
            continue;
        }
        let mut asked = Vec::new();
        settle(&mut diagnostic, &mut asked);
        if asked.is_empty() {
            kept.push(diagnostic);
            continue;
        }
        // Reported whatever the answers: every outcome holds it.
        let mut case = Pending::new(
            Vec::new(),
            vec![diagnostic.clone()],
            vec![diagnostic.clone()],
            vec![diagnostic],
        );
        gate(&mut case, asked);
        out.pending.push(case);
    }
    out.diagnostics = kept;
    for case in &mut out.pending {
        if !case
            .yes
            .iter()
            .chain(&case.no)
            .chain(&case.unknown)
            .any(marked)
        {
            continue;
        }
        let mut asked = Vec::new();
        for diagnostic in case
            .yes
            .iter_mut()
            .chain(&mut case.no)
            .chain(&mut case.unknown)
        {
            settle(diagnostic, &mut asked);
        }
        gate(case, asked);
    }
}

/// The shared walk's hooks, dispatched to the checks that asked for them.
struct Runner<'r, 'c, 'a> {
    module: &'c Module<'a>,
    facts: &'c Facts,
    plans: Option<&'c Plans>,
    options: &'c AnalysisOptions<'c>,
    shared: &'c Shared,
    components: Vec<&'r RuleSetting>,
    elements: Vec<&'r RuleSetting>,
    children: Vec<&'r RuleSetting>,
    whole: Vec<&'r RuleSetting>,
    calls: Vec<&'r RuleSetting>,
    out: &'r mut Checked,
}

impl<'a> model::Hooks<'a> for Runner<'_, '_, 'a> {
    fn component(
        &mut self,
        component: ComponentFn<'_, 'a>,
        shape: solid_semantic::components::Shape,
    ) {
        // Shaped like a component, but only ever called where the compiler re-evaluates it:
        // its body runs again on every change it reads, which no component rule assumes.
        let rerendered = self.shared.rerendered(self.module, self.facts);
        if rerendered.contains(component.node_id()) {
            return;
        }
        // The checks run first, into the output. A candidate is a component; a function excluded
        // by its name only keeps what they said only when a proven Solid render site renders it
        // (`Shape::decide`), asked of the call graph only when they said something, so the call
        // graph is built for a report, not for every lowercase function with JSX.
        let marks = (
            self.out.diagnostics.len(),
            self.out.pending.len(),
            self.out.imported.len(),
        );
        for setting in &self.components {
            let mut cx = context(
                self.module,
                self.facts,
                self.plans,
                self.options,
                self.shared,
                setting,
                self.out,
            );
            setting.check.component(&mut cx, component);
        }
        if marks
            == (
                self.out.diagnostics.len(),
                self.out.pending.len(),
                self.out.imported.len(),
            )
            || shape == solid_semantic::components::Shape::Candidate
        {
            return;
        }
        let Some(setting) = self.components.first() else {
            return;
        };
        let (module, facts, plans, options, shared) = (
            self.module,
            self.facts,
            self.plans,
            self.options,
            self.shared,
        );
        let out = &mut *self.out;
        let component_shape = shape.decide(|| {
            context(module, facts, plans, options, shared, setting, out)
                .calls()
                .function_use(component.node_id())
        });
        if !component_shape {
            self.out.diagnostics.truncate(marks.0);
            self.out.pending.truncate(marks.1);
            self.out.imported.truncate(marks.2);
        }
    }

    fn jsx_element(&mut self, element: &JSXOpeningElement<'a>) {
        for setting in &self.elements {
            let mut cx = context(
                self.module,
                self.facts,
                self.plans,
                self.options,
                self.shared,
                setting,
                self.out,
            );
            setting.check.jsx_element(&mut cx, element);
        }
    }

    fn jsx_whole_element(&mut self, element: &JSXElement<'a>) {
        for setting in &self.whole {
            let mut cx = context(
                self.module,
                self.facts,
                self.plans,
                self.options,
                self.shared,
                setting,
                self.out,
            );
            setting.check.jsx_whole_element(&mut cx, element);
        }
    }

    fn jsx_child(&mut self, child: &JSXChild<'a>, scope: ScopeId) {
        for setting in &self.children {
            let mut cx = context(
                self.module,
                self.facts,
                self.plans,
                self.options,
                self.shared,
                setting,
                self.out,
            );
            setting.check.jsx_child(&mut cx, child, scope);
        }
    }

    fn call(&mut self, call: &CallExpression<'a>) {
        for setting in &self.calls {
            let mut cx = context(
                self.module,
                self.facts,
                self.plans,
                self.options,
                self.shared,
                setting,
                self.out,
            );
            setting.check.call(&mut cx, call);
        }
    }
}

fn context<'c, 'a>(
    module: &'c Module<'a>,
    facts: &'c Facts,
    plans: Option<&'c Plans>,
    options: &'c AnalysisOptions<'c>,
    shared: &'c Shared,
    setting: &RuleSetting,
    out: &'c mut Checked,
) -> CheckCx<'c, 'a> {
    CheckCx {
        module,
        facts,
        plans,
        options,
        shared,
        rule: setting.check.rule(),
        severity: setting.severity,
        types: setting.check.needs().contains(Needs::TYPES),
        coverage: setting.check.needs().contains(Needs::COVERAGE),
        filtered: if UNFILTERED.get() {
            None
        } else {
            setting.check.needs().executes_build()
        },
        opted: None,
        fix_output: setting.check.fix_output(),
        out,
    }
}

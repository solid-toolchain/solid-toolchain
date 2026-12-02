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
//! expressions carry a static marker, which elements the DOM renderer lays out. Where a rule
//! cannot be sure, it stays silent; a fix is offered only where the edit is known to compile
//! and to remove the diagnostic.

use std::cell::OnceCell;

use oxc_ast::ast::{Expression, JSXChild, JSXElement, JSXOpeningElement};
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeId;
use solid_kernel::{Diagnostic, Severity, Span, Suggestion};
use solid_plan::Plans;
pub use solid_semantic::Needs;
use solid_semantic::{AnalysisOptions, Facts};
use solid_syntax::Module;
use types::{ImportedToken, Pending, Question};

mod model;
mod rules;
pub mod types;

pub use model::{
    ComponentFn, ComponentShapes, Import, Imports, Origins, Primitive, ServerOnly, is_solid_module,
    primitive,
};
pub use oxc_syntax::scope::ScopeId as Scope;
pub use rules::EventHandlers; // rule: event-handlers
pub use rules::{ComponentsReturnOnce, NoDestructure, NoReactSpecificProps, PreferFor, Reactivity};
// no-unassigned-vars:begin
pub use rules::NoUnassignedVars;
// no-unassigned-vars:end
// self-closing-comp:begin
pub use rules::{Components as SelfClosingComponents, Html as SelfClosingHtml, SelfClosingComp};
// self-closing-comp:end
// no-invalid-server-capture: begin
pub use rules::NoInvalidServerCapture;
// no-invalid-server-capture: end
// no-unused-signal: begin
pub use rules::NoUnusedSignal;
// no-unused-signal: end
// no-write-in-pure-computation: begin
pub use rules::NoWriteInPureComputation;
// no-write-in-pure-computation: end

/// A read-only pass that reports diagnostics (see the crate documentation).
pub trait Check: Sync {
    /// The rule id, used as every diagnostic's code: `solid/<rule>`.
    fn rule(&self) -> &'static str;
    /// One sentence on what the rule reports.
    fn description(&self) -> &'static str;
    /// The facts it reads: within [`NEEDS`], plus [`Needs::PLANS`] when it reads
    /// [`CheckCx::plans`]. A host that analyzes only for checks builds the render plans only
    /// when a rule it runs declares them ([`reads_plans`]), so a rule that reads plans without
    /// declaring them finds `None` there. [`Needs::TYPES`] when it may ask the type layer
    /// ([`CheckCx::ask`]; [`asks_types`]).
    fn needs(&self) -> Needs {
        Needs::JSX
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

/// Every rule, in id order.
pub static RULES: [&dyn Check; 11] = [
    &ComponentsReturnOnce,
    &EventHandlers, // rule: event-handlers
    &NoDestructure,
    // no-invalid-server-capture: begin
    &NoInvalidServerCapture,
    // no-invalid-server-capture: end
    &NoReactSpecificProps,
    // no-unassigned-vars:begin
    &NoUnassignedVars,
    // no-unassigned-vars:end
    // no-unused-signal: begin
    &NoUnusedSignal,
    // no-unused-signal: end
    // no-write-in-pure-computation: begin
    &NoWriteInPureComputation,
    // no-write-in-pure-computation: end
    &PreferFor,
    &Reactivity,
    // self-closing-comp:begin
    &SelfClosingComp::DEFAULT,
    // self-closing-comp:end
];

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
            .field("severity", &self.severity)
            .finish()
    }
}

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
    out: &'c mut Checked,
}

/// The module's render facts ([`CheckCx::render`]): `solid_plan::effective::RenderFacts` over
/// its plans, without the host's output options (what depends on them is unknown).
#[derive(Clone, Copy)]
pub struct Render<'c> {
    plans: &'c Plans,
    facts: &'c solid_plan::effective::RenderFacts,
}

impl<'c> Render<'c> {
    /// What the native element at `node` (its `JSXElement`) writes in `mode`.
    pub fn effective(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> Option<&'c solid_plan::effective::Effective> {
        self.facts.effective(self.plans, node, mode)
    }

    /// Whether `mode` emits the native element at `node`; `None` when not known.
    pub fn emitted(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> Option<bool> {
        self.facts.emitted(self.plans, node, mode)
    }

    /// Whether the native element at `node` is in its root's tree in `mode` (not whether the
    /// root is mounted: see `RenderFacts::in_root_tree`); `None` when not known.
    pub fn in_root_tree(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> Option<bool> {
        self.facts.in_root_tree(self.plans, node, mode)
    }

    /// The backend's verdicts on the native element at `node` in `mode`.
    pub fn verdicts(
        self,
        node: oxc_syntax::node::NodeId,
        mode: solid_plan::effective::Mode,
    ) -> &'c [solid_plan::effective::Verdict] {
        self.facts.verdicts(self.plans, node, mode)
    }

    /// The plans the facts are read from.
    pub fn plans(self) -> &'c Plans {
        self.plans
    }
}

/// What several rules derive from the tree, computed once per run on first use.
#[derive(Default)]
struct Shared {
    /// The render facts over the plans, built on first use.
    render: OnceCell<solid_plan::effective::RenderFacts>,
    imports: OnceCell<Imports>,
    origins: OnceCell<Origins>,
    server: OnceCell<ServerOnly>,
    rerendered: OnceCell<solid_semantic::components::ReRendered>,
    calls: OnceCell<solid_semantic::Calls>,
    type_scope: OnceCell<types::TypeScope>,
    file_scope: OnceCell<Option<types::TypeScope>>,
    values: OnceCell<solid_semantic::Values>,
}

impl<'c, 'a> CheckCx<'c, 'a> {
    pub fn source(&self) -> &'a str {
        self.module.source()
    }

    /// The render facts (`solid_plan::effective`): per native element and output mode, each
    /// attribute's planned writes and, in the narrowed confident core the module documents
    /// (`solid_plan::effective`, "The confident core"), its final static value or omission,
    /// the content writer, membership in its root's tree (not reachability), emission, and the
    /// backend's verdicts. Everything outside that core is unknown; a spread element's
    /// ownership and content always are. Built once per module on
    /// first use, from the plans: `None` without them, so a rule reading it declares
    /// [`Needs::PLANS`]. The host's output options are not known here: what depends on them
    /// (a runtime write's helper and timing, the DOM's style merging) is unknown, and the
    /// universal mode's facts are known only over plans built universal. No tree is answered
    /// of the server's markup (SSR, hydratable SSR, a hydrating client): it is parsed where
    /// it is written. There, every fate in the module is unknown when it has any `<script>`
    /// (it runs at parse), a custom element (upgraded at parse), other raw server HTML, a
    /// spread on a native element, or `Dynamic` or a component given `innerHTML`/`is`; a
    /// hydratable server's `_hk` and `$key`'s `_key` share their sink with every case spelling
    /// of their names; a document shell's (`html`, `head`, `body`) attributes are unknown (the
    /// parser merges them into the page's). An attribute the browser rewrites on insertion
    /// (`nonce`, a named `details`' `open`) is never final, in any mode, nor is a
    /// `<selectedcontent>`'s content (the platform fills it). Code in other modules (a
    /// component's body, a library) is outside the facts.
    pub fn render(&self) -> Option<Render<'c>> {
        let plans = self.plans?;
        let facts = self
            .shared
            .render
            .get_or_init(|| solid_plan::effective::RenderFacts::without_options(plans));
        Some(Render { plans, facts })
    }

    /// The source text of `node`.
    pub fn text(&self, node: &impl GetSpan) -> &'a str {
        let span = node.span();
        &self.module.source()[span.start as usize..span.end as usize]
    }

    /// The module's imports, by local symbol (`solid_semantic::imports`).
    pub fn imports(&self) -> &Imports {
        self.shared
            .imports
            .get_or_init(|| Imports::find(&self.module.program))
    }

    /// What the module's bindings are known to hold (`solid_semantic::origins`): Solid's
    /// primitives, arrays, functions and values of their own types.
    pub fn origins(&self) -> &Origins {
        self.shared.origins.get_or_init(|| {
            Origins::find(&self.module.program, &self.facts.scoping, self.imports())
        })
    }

    /// Who calls what, which calls are Solid's primitives, and which functions are rendered as
    /// components (`solid_semantic::calls`), computed on first use. The checker targets Solid 2
    /// only (Solid 1.x is out of scope): `solid-js`, `@solidjs/signals` and `@solidjs/web` are
    /// Solid 2.0.4's by premise, and its JSX is compiled by Solid's transform
    /// ([`solid_semantic::Host::SOLID`]). A bundler alias that may match any of them, or the
    /// relative imports inside their packages, unproves them all ([`solid_semantic::Host::aliased`]); no host passes its aliases to the checker
    /// yet, so none is redirected here.
    pub fn calls(&self) -> &solid_semantic::Calls {
        self.shared.calls.get_or_init(|| {
            solid_semantic::Calls::find(
                &self.module.program,
                &self.facts.scoping,
                self.imports(),
                solid_semantic::Host::SOLID,
            )
        })
    }

    /// The module's constants, folded once (`solid_semantic::values`), computed on first use:
    /// what JavaScript computes for an expression at compile time ([`solid_semantic::Value`]:
    /// `Known`, `OneOf`, `Dynamic` with its source, or `Unknown`), in the confident core the
    /// module documents. Imports are `Dynamic` (no host passes constants from the module
    /// summaries yet), and an opaque module (`eval`, a classic script) answers `Unknown`.
    pub fn values(&self) -> &solid_semantic::Values {
        self.shared.values.get_or_init(|| {
            solid_semantic::Values::find(
                &self.module.program,
                &self.facts.scoping,
                self.imports(),
                None,
            )
        })
    }

    /// The value of `expression` ([`CheckCx::values`]), kept by node.
    pub fn value(&self, expression: &Expression<'_>) -> solid_semantic::Value {
        self.values().of(&self.facts.scoping, expression)
    }

    /// Whether the module imports one of Solid's props helpers (`merge`/`mergeProps`, `omit`,
    /// `splitProps`): when it does not, the props are the parameter alone.
    pub(crate) fn imports_props_helpers(&self) -> bool {
        self.imports()
            .imports_solid(&["merge", "mergeProps", "omit", "splitProps"])
    }

    /// Whether TypeScript checks the module (D12: [`types::TypeScope`], from its leading
    /// `// @ts-check`/`// @ts-nocheck`, its dialect, then the host's knowledge of the programs
    /// that hold it). Computed once per run.
    pub fn type_scope(&self) -> types::TypeScope {
        *self.shared.type_scope.get_or_init(|| {
            self.file_type_scope()
                .unwrap_or_else(|| self.options.host.programs())
        })
    }

    /// What the module alone decides of [`CheckCx::type_scope`] (its pragma, its dialect:
    /// [`types::TypeScope::of_file`]): `None` for JavaScript with no pragma, whose host answer a
    /// rule asks only when it needs it (it may cost a search of the workspace's configs).
    /// Computed once per run.
    pub fn file_type_scope(&self) -> Option<types::TypeScope> {
        *self
            .shared
            .file_scope
            .get_or_init(|| types::TypeScope::of_file(&self.module.program))
    }

    /// What the host says the project builds ([`solid_semantic::host::RenderConfig`]): a rule
    /// whose premise is a field reports only when the field is known.
    pub fn render_config(&self) -> &'c solid_semantic::host::RenderConfig {
        self.options.host.render
    }

    /// The module's server-only code (`solid_semantic::server::ServerOnly`).
    pub fn server_code(&self) -> &ServerOnly {
        self.shared.server.get_or_init(|| {
            ServerOnly::find(
                self.module,
                &self.facts.scoping,
                self.options.server.directive,
            )
        })
    }

    /// Reports `message` at `span` under this rule's id and severity, with `suggestions` (each
    /// a complete alternative). Nothing is reported in server-only code ([`ServerOnly`]).
    pub fn report(&mut self, span: Span, message: impl Into<String>, suggestions: Vec<Suggestion>) {
        if self.server_code().holds(span) {
            return;
        }
        self.out.diagnostics.push(Diagnostic {
            code: self.rule,
            severity: self.severity,
            span,
            message: message.into(),
            suggestions,
        });
    }

    // no-invalid-server-capture: begin
    /// [`CheckCx::report`], in server-only code too: for what is wrong with the server code
    /// itself (a server function's captures), with no fix. (`valid-use-server`'s helper too.)
    pub(crate) fn report_in_server_code(&mut self, span: Span, message: impl Into<String>) {
        self.out.diagnostics.push(Diagnostic {
            code: self.rule,
            severity: self.severity,
            span,
            message: message.into(),
            suggestions: Vec::new(),
        });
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
        self.out.imported.push(ImportedToken {
            token,
            specifier: import.source.clone(),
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
        self.out.pending.push(Pending {
            questions,
            yes,
            no,
            unknown,
        });
    }
    // no-invalid-server-capture: end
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
    } = run_typed(module, facts, plans, options, rules);
    types::resolve_unknown(&mut diagnostics, &pending);
    diagnostics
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
}

/// [`run`], keeping the cases the rules left to the type layer: a host with a type oracle
/// answers their questions and resolves them ([`types::Pending::resolve`]).
pub fn run_typed(
    module: &Module<'_>,
    facts: &Facts,
    plans: Option<&Plans>,
    options: &AnalysisOptions<'_>,
    rules: &[RuleSetting],
) -> Checked {
    let mut out = Checked::default();
    if rules.is_empty() {
        return out;
    }
    let shared = Shared::default();
    for setting in rules {
        let needs = setting.check.needs();
        debug_assert!(
            NEEDS
                .union(Needs::PLANS)
                .union(Needs::TYPES)
                .contains(needs)
        );
        debug_assert!(
            plans.is_some() || !needs.contains(Needs::PLANS),
            "{} reads the render plans",
            setting.check.rule()
        );
        let mut cx = context(module, facts, plans, options, &shared, setting, &mut out);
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
        shared: &shared,
        components: hooked(|visits| visits.components),
        elements: hooked(|visits| visits.jsx_elements),
        children: hooked(|visits| visits.jsx_children),
        whole: hooked(|visits| visits.jsx_whole_elements),
        out: &mut out,
    };
    if !(runner.components.is_empty()
        && runner.elements.is_empty()
        && runner.children.is_empty()
        && runner.whole.is_empty())
    {
        let components = !runner.components.is_empty();
        model::walk_module(module, components, &mut runner);
    }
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
    out: &'r mut Checked,
}

impl<'a> model::Hooks<'a> for Runner<'_, '_, 'a> {
    fn component(&mut self, component: ComponentFn<'_, 'a>) {
        // Shaped like a component, but only ever called where the compiler re-evaluates it:
        // its body runs again on every change it reads, which no component rule assumes.
        let rerendered = self.shared.rerendered.get_or_init(|| {
            solid_semantic::components::ReRendered::find(
                &self.module.program,
                &self.facts.scoping,
                self.facts.jsx(),
            )
        });
        if rerendered.contains(component.node_id()) {
            return;
        }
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
        out,
    }
}

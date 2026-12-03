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

use cx::Shared;
use oxc_ast::ast::{JSXChild, JSXElement, JSXOpeningElement};
use oxc_span::GetSpan;
use oxc_syntax::scope::ScopeId;
use solid_kernel::{Diagnostic, Severity, Span, Suggestion};
use solid_plan::Plans;
pub use solid_semantic::Needs;
use solid_semantic::{AnalysisOptions, Facts};
use solid_syntax::Module;
use types::{ImportedToken, Pending, Question};

mod cx;
mod model;
mod rules;
pub mod types;

pub use cx::Render;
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

// fine-grained sites:begin
/// One hook call of the shared walk ([`run_sites`]): which hook, at which node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Site {
    /// [`Check::component`], at the function's span (called after its body was walked).
    Component(Span),
    /// [`Check::jsx_element`], at the opening element's span.
    Element(Span),
    /// [`Check::jsx_whole_element`], at the element's span.
    WholeElement(Span),
    /// [`Check::jsx_child`], at the child's span.
    Child(Span),
}

impl Site {
    pub fn span(self) -> Span {
        match self {
            Site::Component(span)
            | Site::Element(span)
            | Site::WholeElement(span)
            | Site::Child(span) => span,
        }
    }
}

/// [`run`]'s hooks only, at the sites `want` accepts, each site's diagnostics handed to `got`
/// as they are found: those the rules reported, in their order, then the cases left to the
/// type layer resolved as unknown (as [`run`] resolves them; [`run`] places those after every
/// other diagnostic before its stable sort by span). For a host that keeps each site's
/// results and recomputes only some (a fine-grained incremental host: research, see
/// `docs/research/fine-grained-incremental.md`). `rules` must not hold a rule with a
/// whole-module [`Check::run`]: only the hooks are called. The walk itself is the same as
/// [`run`]'s; with `want` accepting every site the diagnostics are [`run`]'s, in source order
/// once sorted.
pub fn run_sites(
    module: &Module<'_>,
    facts: &Facts,
    plans: Option<&Plans>,
    options: &AnalysisOptions<'_>,
    rules: &[RuleSetting],
    want: &mut dyn FnMut(Site) -> bool,
    got: &mut dyn FnMut(Site, Vec<Diagnostic>, Vec<Diagnostic>),
) {
    let shared = Shared::default();
    let hooked = |pick: fn(Visits) -> bool| -> Vec<&RuleSetting> {
        rules
            .iter()
            .filter(|setting| pick(setting.check.visits()))
            .collect()
    };
    let mut runner = SiteRunner {
        module,
        facts,
        plans,
        options,
        shared: &shared,
        components: hooked(|visits| visits.components),
        elements: hooked(|visits| visits.jsx_elements),
        children: hooked(|visits| visits.jsx_children),
        whole: hooked(|visits| visits.jsx_whole_elements),
        want,
        got,
    };
    let components = !runner.components.is_empty();
    model::walk_module(module, components, &mut runner);
}

struct SiteRunner<'r, 'c, 'a> {
    module: &'c Module<'a>,
    facts: &'c Facts,
    plans: Option<&'c Plans>,
    options: &'c AnalysisOptions<'c>,
    shared: &'c Shared,
    components: Vec<&'r RuleSetting>,
    elements: Vec<&'r RuleSetting>,
    children: Vec<&'r RuleSetting>,
    whole: Vec<&'r RuleSetting>,
    want: &'r mut dyn FnMut(Site) -> bool,
    got: &'r mut dyn FnMut(Site, Vec<Diagnostic>, Vec<Diagnostic>),
}

impl SiteRunner<'_, '_, '_> {
    fn site(
        &mut self,
        site: Site,
        settings: fn(&Self) -> &[&RuleSetting],
        call: &mut dyn FnMut(&RuleSetting, &mut CheckCx<'_, '_>),
    ) {
        if settings(self).is_empty() || !(self.want)(site) {
            return;
        }
        let mut out = Checked::default();
        for setting in settings(self) {
            let mut cx = context(
                self.module,
                self.facts,
                self.plans,
                self.options,
                self.shared,
                setting,
                &mut out,
            );
            call(setting, &mut cx);
        }
        let Checked {
            diagnostics,
            mut pending,
            ..
        } = out;
        // `run_typed` sorts the pending cases by span (stably) before `run` resolves them.
        pending.sort_by_key(|case| {
            let span = case.span();
            (span.start, span.end)
        });
        let unknown = pending
            .iter()
            .filter_map(|case| case.unknown().cloned())
            .collect();
        (self.got)(site, diagnostics, unknown);
    }
}

impl<'a> model::Hooks<'a> for SiteRunner<'_, '_, 'a> {
    fn component(&mut self, component: ComponentFn<'_, 'a>) {
        if self.components.is_empty() {
            return;
        }
        let rerendered = self.shared.rerendered(self.module, self.facts);
        if rerendered.contains(component.node_id()) {
            return;
        }
        let span = match component {
            ComponentFn::Function(function) => function.span,
            ComponentFn::Arrow(arrow) => arrow.span,
        };
        self.site(
            Site::Component(span),
            |runner| &runner.components,
            &mut |setting, cx| setting.check.component(cx, component),
        );
    }

    fn jsx_element(&mut self, element: &JSXOpeningElement<'a>) {
        self.site(
            Site::Element(element.span),
            |runner| &runner.elements,
            &mut |setting, cx| setting.check.jsx_element(cx, element),
        );
    }

    fn jsx_whole_element(&mut self, element: &JSXElement<'a>) {
        self.site(
            Site::WholeElement(element.span),
            |runner| &runner.whole,
            &mut |setting, cx| setting.check.jsx_whole_element(cx, element),
        );
    }

    fn jsx_child(&mut self, child: &JSXChild<'a>, scope: ScopeId) {
        self.site(
            Site::Child(child.span()),
            |runner| &runner.children,
            &mut |setting, cx| setting.check.jsx_child(cx, child, scope),
        );
    }
}
// fine-grained sites:end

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
        let rerendered = self.shared.rerendered(self.module, self.facts);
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

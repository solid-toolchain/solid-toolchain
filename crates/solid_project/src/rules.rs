//! Cross-module checks: rules whose answer depends on what another module exports
//! (ARCHITECTURE.md D10, reading D8's queries).
//!
//! A cross-module rule has two halves, so that a dependency's edit never re-reads the file:
//!
//! - **The file's side** ([`collect_uses`]): what the file does with its imports, read from its
//!   tree when its text (or the check options) changed, in the same parse as everything else.
//!   It is stored with the file's other results ([`crate::Project`]) and holds positions, never
//!   a dependency's answer.
//! - **The resolution** ([`check_uses`]): the stored uses against the summaries of the modules
//!   they name, through [`crate::query`]. It is all that runs when only a dependency changed (the
//!   file is dirty but its text is not), and it reads no syntax.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
use oxc_syntax::reference::ReferenceId;
use rustc_hash::FxHashMap;
use solid_check::types::{Answer, Ask, ImportedToken, Pending, Question, Settled};
use solid_check::{ServerOnly, Shared};
use solid_kernel::{Diagnostic, Edit, Severity, Span, Suggestion};
use solid_semantic::origins::{Accessor, Holds};
use solid_summary::{ExportKind, Imported};
use solid_syntax::Module;

use crate::ModuleGraph;
use crate::graph::FileId;
use crate::query::{self, Resolved, Summaries};
use crate::resolve::Resolver;

/// A cross-module rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ProjectRule {
    /// `solid/no-accessor-as-prop` (eslint-plugin-solid's id for the same check): a signal set
    /// as the value of a native element's attribute without being called:
    /// `<div data-count={count}>`. The DOM output writes the value once (`setAttribute(el,
    /// "data-count", count)`) or through a helper that does not call functions (`className`,
    /// `style`), so the attribute holds the function and never tracks the signal. The signal
    /// is imported (D8's [`ExportKind::Signal`]: an accessor or a signal tuple, followed
    /// through re-exports; no fix, a tuple is not called) or declared in the file itself (an
    /// accessor from Solid's primitives, `solid_check::primitive`: `const [count] =
    /// createSignal(0)`, `createMemo`, ...; fixed to `count()`, decided from the file alone).
    /// A function written there is the same bug (eslint-plugin-solid's invalid #2 and #3,
    /// proven on Solid 2.0.4: an attribute holds its source text): a binding the value origins
    /// know holds one (`const getTitle = () => "a"`, a `function` or class declared), or a
    /// function or arrow written in place (not on `class` or `style`), reported with no fix.
    ///
    /// It never duplicates TypeScript's check (D12): in a file TypeScript checks
    /// ([`TypeScope`]), only attributes whose value TypeScript accepts are looked at
    /// ([`Typing`]): `data-*` always; another
    /// hyphenated name when the type layer proves it accepts a function
    /// ([`Ask::AcceptsFunction`], a gate); a plain name (`class`, `title`) or `aria-*` never,
    /// and never asked about. In a file TypeScript does not check, every value attribute; a
    /// file whose coverage the host cannot tell ([`TypeScope::Unknown`]) is read as checked.
    NoAccessorAsProp,
}

impl ProjectRule {
    pub const ALL: [ProjectRule; 1] = [ProjectRule::NoAccessorAsProp];

    /// The rule id, every diagnostic's code.
    pub fn id(self) -> &'static str {
        match self {
            ProjectRule::NoAccessorAsProp => "solid/no-accessor-as-prop",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            ProjectRule::NoAccessorAsProp => {
                "a signal or a function set as a native element's attribute without being \
                 called, where TypeScript accepts it"
            }
        }
    }

    /// Whether its reports in a file rest on whether TypeScript checks it (the coverage,
    /// [`TypeScope`]): a host's notice names it where that cannot be known.
    pub fn reads_coverage(self) -> bool {
        match self {
            ProjectRule::NoAccessorAsProp => true,
        }
    }

    /// Its levels in eslint-plugin-solid's presets.
    pub fn presets(self) -> solid_check::Presets {
        match self {
            ProjectRule::NoAccessorAsProp => solid_check::Presets::v2(2, 2),
        }
    }

    pub fn from_id(id: &str) -> Option<ProjectRule> {
        ProjectRule::ALL.into_iter().find(|rule| rule.id() == id)
    }
}

/// A cross-module rule to run, and its severity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectRuleSetting {
    pub rule: ProjectRule,
    pub severity: Severity,
}

/// One use of an imported binding that a cross-module rule decides once it knows what the
/// binding is: the file's side of the rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportUse {
    pub rule: ProjectRule,
    /// The import's specifier, as written.
    pub specifier: String,
    /// The exported name the use reads (`"default"` for a default import; the member for
    /// `ns.member` on a namespace import).
    pub imported: String,
    /// The expression as written (`count`, `ns.count`).
    pub local: String,
    /// The attribute (`class`, `data-title`) and the element (`div`).
    pub attribute: String,
    pub tag: String,
    /// The attribute value's expression.
    pub span: Span,
    /// The token the type layer is asked about (D12): the identifier, or the namespace member's
    /// name (`count` in `ns.count`).
    pub token: Span,
    /// The attribute's name, when the case is gated on [`Ask::AcceptsFunction`] (a hyphenated
    /// attribute in a file TypeScript checks, [`Typing::Ask`]).
    pub gate: Option<Span>,
}

pub use solid_check::types::TypeScope;

/// What TypeScript checks of a native element's attribute value, from the attribute's name
/// alone, under Solid's JSX types (`@solidjs/web`'s `jsx.d.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typing {
    /// Declared and typed (`class`, `title`, `style`, `aria-*`): TypeScript rejects a function
    /// there, or the attribute itself, so the rule leaves it to TypeScript and asks nothing.
    Checked,
    /// Not checked: `data-*` (a hyphenated name, which TypeScript does not check against the
    /// `data-${string}` index signature).
    Unchecked,
    /// Another hyphenated name (`stroke-width`, `my-attr`): declared or not depending on the
    /// element and the types in use, so the type layer is asked ([`Ask::AcceptsFunction`]).
    Ask,
}

impl Typing {
    pub fn of(name: &JSXAttributeName<'_>) -> Typing {
        match name {
            // Never a value attribute here ([`value_attribute`]); TypeScript rejects every
            // namespaced name Solid's types do not declare.
            JSXAttributeName::NamespacedName(_) => Typing::Checked,
            JSXAttributeName::Identifier(identifier) => {
                let name = identifier.name.as_str();
                if !name.contains('-') || name.starts_with("aria-") {
                    Typing::Checked
                } else if name.starts_with("data-") {
                    Typing::Unchecked
                } else {
                    Typing::Ask
                }
            }
        }
    }
}

/// Through parentheses and TypeScript's expression wrappers.
fn unwrap<'p, 'a>(expression: &'p Expression<'a>) -> &'p Expression<'a> {
    match expression {
        Expression::ParenthesizedExpression(inner) => unwrap(&inner.expression),
        Expression::TSAsExpression(inner) => unwrap(&inner.expression),
        Expression::TSSatisfiesExpression(inner) => unwrap(&inner.expression),
        Expression::TSNonNullExpression(inner) => unwrap(&inner.expression),
        Expression::TSTypeAssertion(inner) => unwrap(&inner.expression),
        other => other,
    }
}

/// Whether an attribute takes its value as data: not an event handler (`on*`), a ref or
/// `children`, and not namespaced: a property (`prop:`) may legitimately hold a function, and
/// `attr:`, `bool:`, `on:` and `use:` were removed in Solid 2 (the compiler's
/// `solid/removed-attribute` error, which TypeScript duplicates for any value: no read of the
/// signal would make them compile).
fn value_attribute(name: &JSXAttributeName<'_>) -> Option<String> {
    match name {
        JSXAttributeName::Identifier(identifier) => {
            let name = identifier.name.as_str();
            (!name.starts_with("on") && name != "ref" && name != "children")
                .then(|| name.to_owned())
        }
        JSXAttributeName::NamespacedName(_) => None,
    }
}

/// The candidate uses of a module: attribute values that name an import (by name, through the
/// module's import table, `CheckCx::imports`'s slot), with the reference to resolve.
struct Candidates<'b> {
    bindings: &'b FxHashMap<&'b str, (&'b str, Imported)>,
    /// The module's server-only code (`CheckCx::server_code`'s slot): rendered once, on the
    /// server, as D6's rules skip it. Asked for the first candidate only: a module without one
    /// never finds it.
    server: &'b dyn Fn() -> &'b ServerOnly,
    found: Vec<(Option<ReferenceId>, String, ImportUse, Gate)>,
    /// Attribute values that name something else: a signal the file may declare.
    locals: Vec<LocalCandidate>,
    /// The file's coverage as the file decides it alone ([`TypeScope::of_file`]): `None` for
    /// JavaScript with no pragma, whose gates the host's coverage decides ([`Gate::Host`]).
    scope: Option<TypeScope>,
    /// The analysis's options, for its output mode: a universal renderer's element (the
    /// `universal` option, or the host's `render.generate`) takes the props as written.
    options: solid_semantic::AnalysisOptions<'b>,
    /// The module's scopes and `const` objects, for an element's last writer
    /// (`solid_check::writers`).
    scoping: &'b Scoping,
    consts: &'b solid_check::writers::ConstObjects,
    /// The module's native elements' proven namespaces (`solid_check::writers::Namespaces`).
    namespaces: &'b solid_check::writers::Namespaces,
    /// The rules' slots, for what code outside an element may write
    /// (`solid_check::Shared::outside_writers`).
    shared: &'b Shared,
    /// Another JSX runtime may compile the module (`solid_check::Shared::jsx_elsewhere`): no
    /// report base never made.
    elsewhere: bool,
}

/// What TypeScript leaves of a candidate's attribute (its [`ImportUse::gate`]).
#[derive(Clone, Copy)]
enum Gate {
    /// Decided: no gate, or the attribute name to ask about.
    Decided(Option<Span>),
    /// Left to the host's coverage of the file (JavaScript with no pragma), asked only for a
    /// candidate that is a use ([`UseCandidates::resolve`], [`UseCandidates::local_diagnostics`]):
    /// the attribute's typing and name.
    Host(Typing, Span),
}

impl Gate {
    /// What TypeScript checks is left to it, unasked (D12); a file whose coverage the host
    /// cannot tell is read as checked. `None`: the attribute is TypeScript's, not a use.
    fn of(typing: Typing, name: Span, scope: TypeScope) -> Option<Option<Span>> {
        match (scope.may_be_checked(), typing) {
            (false, _) | (true, Typing::Unchecked) => Some(None),
            (true, Typing::Checked) => None,
            (true, Typing::Ask) => Some(Some(name)),
        }
    }

    /// The gate, with the host's coverage asked of `programs` when it decides.
    fn decide(self, programs: &dyn Fn() -> TypeScope) -> Option<Option<Span>> {
        match self {
            Gate::Decided(gate) => Some(gate),
            Gate::Host(typing, name) => Gate::of(typing, name, programs()),
        }
    }
}

/// An attribute value naming a binding of the file, by syntax, or a function written there.
struct LocalCandidate {
    reference: Option<ReferenceId>,
    /// The value is a function or arrow expression written in place (`title={() => "a"}`).
    inline: bool,
    /// The attribute is proven what the element keeps (`solid_check::writers::Last::kept`: no
    /// writer outside it, no spread the model cannot read) and Solid's transform compiles the
    /// module: what a report base (main) does not make needs (a function's, review 6's base
    /// floor).
    kept: bool,
    name: String,
    attribute: String,
    tag: String,
    span: Span,
    /// See [`ImportUse::gate`].
    gate: Gate,
}

impl<'a> Visit<'a> for Candidates<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        walk::walk_jsx_opening_element(self, element);
        // Server-only code renders once, on the server (as D6's rules skip it): asked when
        // the element first has a candidate.
        let mut in_server: Option<bool> = None;
        let server = self.server;
        let mut in_server = || *in_server.get_or_insert_with(|| server().holds(element.span));
        // A native element whose attributes the DOM output writes: not a component, not a
        // custom element (`my-el`, `is="…"`: its properties may hold functions).
        let JSXElementName::Identifier(tag) = &element.name else {
            return;
        };
        let tag = tag.name.as_str();
        if tag.contains('-') || !tag.starts_with(|c: char| c.is_ascii_lowercase()) {
            return;
        }
        // A universal renderer's element (the output mode's, or, the mode unknown, a name no
        // HTML, SVG or MathML element has): its `createElement` receives the props as written
        // (a function prop is the renderer's to read), not an attribute the DOM writes.
        if self.options.universal_tag(tag) || self.options.host.render.may_be_universal(tag) {
            return;
        }
        let custom = element.attributes.iter().any(|attribute| {
            matches!(attribute, JSXAttributeItem::Attribute(attribute)
                if matches!(&attribute.name, JSXAttributeName::Identifier(name) if name.name == "is"))
        });
        if custom {
            return;
        }
        let writers = std::cell::OnceCell::new();
        for (index, attribute) in element.attributes.iter().enumerate() {
            let JSXAttributeItem::Attribute(attribute) = attribute else {
                continue;
            };
            let Some(name) = value_attribute(&attribute.name) else {
                continue;
            };
            // Only the last writer of the name is what the element keeps, in the compiler's
            // order (`solid_check::writers`: the template's statics first where no spread
            // merges the props, else source order; a `prop:` that may reflect, a literal or
            // `const` object's key, a spread the rule cannot see; review-a B3, lane-a B4, F2).
            // A writer proven later drops the candidate; one only possible (a spread, a `ref`,
            // code outside) leaves base's report standing (review 6's base floor) and only
            // keeps a function's, which base never made ([`LocalCandidate::kept`]).
            let last = writers
                .get_or_init(|| {
                    solid_check::writers::Writers::of(
                        &element.attributes,
                        tag,
                        self.namespaces.space(element.span.start),
                        self.options.host.render.generate.known()
                            != Some(&solid_semantic::host::OutputMode::Dom),
                        self.scoping,
                        self.consts,
                        self.shared.outside_writers(),
                    )
                })
                .last(solid_check::writers::Sink::Attribute(&name));
            let at = solid_check::writers::At::new(index, attribute.span.start);
            // Not where Babel or another JSX runtime may compile the module: a plugin may
            // rewrite the JSX the proof reads (review 8 B3).
            if last.replaced(at) && !self.elsewhere {
                continue;
            }
            // A report base never made needs the element proven placed in a page too
            // (`solid_check::Shared::placed`, review 7 B7).
            let kept = last.kept(at) && !self.elsewhere && self.shared.placed(element.span.start);
            let Some(JSXAttributeValue::ExpressionContainer(container)) = &attribute.value else {
                continue;
            };
            let Some(expression) = container.expression.as_expression() else {
                continue;
            };
            let expression = unwrap(expression);
            // What TypeScript checks is left to it (D12): decided now when the file decides its
            // coverage alone, else when the candidate turns out a use (the host's coverage may
            // cost a search of the workspace's configs).
            let typing = Typing::of(&attribute.name);
            let gate = match (typing, self.scope) {
                (Typing::Unchecked, _) => Gate::Decided(None),
                (_, Some(scope)) => match Gate::of(typing, attribute.name.span(), scope) {
                    Some(gate) => Gate::Decided(gate),
                    None => continue,
                },
                (_, None) => Gate::Host(typing, attribute.name.span()),
            };
            let (reference, binding, imported, local, token) = match expression {
                Expression::Identifier(identifier) => {
                    let Some((_, Imported::Name(imported))) =
                        self.bindings.get(identifier.name.as_str())
                    else {
                        if !self.bindings.contains_key(identifier.name.as_str()) {
                            if in_server() {
                                return;
                            }
                            self.locals.push(LocalCandidate {
                                reference: identifier.reference_id.get(),
                                inline: false,
                                kept,
                                name: identifier.name.to_string(),
                                attribute: name,
                                tag: tag.to_owned(),
                                span: identifier.span,
                                gate,
                            });
                        }
                        continue;
                    };
                    (
                        &**identifier,
                        identifier.name.as_str(),
                        imported.clone(),
                        identifier.name.to_string(),
                        identifier.span,
                    )
                }
                Expression::StaticMemberExpression(member) => {
                    let Expression::Identifier(object) = &member.object else {
                        continue;
                    };
                    let Some((_, Imported::Namespace)) = self.bindings.get(object.name.as_str())
                    else {
                        continue;
                    };
                    (
                        &**object,
                        object.name.as_str(),
                        member.property.name.to_string(),
                        format!("{}.{}", object.name, member.property.name),
                        member.property.span,
                    )
                }
                // A function written in place: Solid writes it as the value (its source text
                // as an attribute), never calls it. Not on `class` or `style`, whose helpers
                // this rule does not read for a function (a follow-up).
                Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)
                    if name != "class" && name != "style" =>
                {
                    if in_server() {
                        return;
                    }
                    self.locals.push(LocalCandidate {
                        reference: None,
                        inline: true,
                        kept,
                        name: String::new(),
                        attribute: name,
                        tag: tag.to_owned(),
                        span: expression.span(),
                        gate,
                    });
                    continue;
                }
                _ => continue,
            };
            if in_server() {
                return;
            }
            let specifier = self.bindings[binding].0;
            self.found.push((
                reference.reference_id.get(),
                binding.to_owned(),
                ImportUse {
                    rule: ProjectRule::NoAccessorAsProp,
                    specifier: specifier.to_owned(),
                    imported,
                    local,
                    attribute: name,
                    tag: tag.to_owned(),
                    span: expression.span(),
                    token,
                    gate: None,
                },
                gate,
            ));
        }
    }
}

/// Whether `rules` hold a rule [`collect_uses`] collects for: a host builds the module's scopes
/// for it only then.
pub fn collects_uses(rules: &[ProjectRuleSetting]) -> bool {
    rules
        .iter()
        .any(|setting| setting.rule == ProjectRule::NoAccessorAsProp)
}

/// The file's side of the cross-module rules in `rules`: attribute values that name an import,
/// by name, through the module's import table. [`UseCandidates::resolve`] then keeps those
/// whose reference resolves to the module's import binding (not a local that shadows it).
/// Nothing in server-only code (a `"use server"` module has none), under the analysis's server
/// directive, and nothing on a universal renderer's element (`options`' output mode). The
/// import table, the server-only code and the file's own coverage are the lint rules' slots in
/// `shared` (`solid_check::Shared`, for `module` and its `scoping`): never
/// derived again here. What the host knows of the TypeScript programs that hold the file is
/// asked only for a use it decides ([`UseCandidates::resolve`],
/// [`UseCandidates::local_diagnostics`]).
pub fn collect_uses(
    module: &Module<'_>,
    scoping: &Scoping,
    shared: &Shared,
    options: solid_semantic::AnalysisOptions<'_>,
    rules: &[ProjectRuleSetting],
) -> UseCandidates {
    let directive = options.server.directive;
    let Some(setting) = rules
        .iter()
        .find(|setting| setting.rule == ProjectRule::NoAccessorAsProp)
    else {
        return UseCandidates::none();
    };
    let program = &module.program;
    // A pragma TypeScript versions may read apart: whether TypeScript checks the file, which
    // the rule's gates rest on, is unknowable, so the rule is silent there (as every rule
    // reading the coverage is: `solid_check::run_typed`).
    if solid_semantic::pragmas::ambiguous(program) {
        return UseCandidates::none();
    }
    // A signal comes from an import: Solid's primitives, or another module's export.
    let bindings: FxHashMap<&str, (&str, Imported)> = shared
        .imports(module)
        .iter()
        .map(|(symbol, import)| {
            let imported = if import.is_namespace() {
                Imported::Namespace
            } else {
                Imported::Name(import.imported.clone())
            };
            (scoping.symbol_name(symbol), (&*import.source, imported))
        })
        .collect();
    // A function written as a value needs no import: a module with neither has no candidate.
    if bindings.is_empty()
        && !["=>", "function", "class"]
            .iter()
            .any(|word| module.source().contains(word))
    {
        return UseCandidates::none();
    }
    let server = || shared.server_code(module, scoping, directive);
    let mut candidates = Candidates {
        bindings: &bindings,
        server: &server,
        found: Vec::new(),
        locals: Vec::new(),
        scope: shared.file_type_scope(program),
        options,
        scoping,
        consts: shared.const_objects(module, scoping),
        namespaces: shared.namespaces(module, &options),
        shared,
        elsewhere: shared.jsx_elsewhere(module, &options),
    };
    candidates.visit_program(program);
    UseCandidates {
        imported: candidates.found,
        locals: candidates.locals,
        severity: setting.severity,
    }
}

/// Uses found by syntax ([`collect_uses`]), not yet checked against the scopes.
pub struct UseCandidates {
    imported: Vec<(Option<ReferenceId>, String, ImportUse, Gate)>,
    locals: Vec<LocalCandidate>,
    severity: Severity,
}

impl UseCandidates {
    fn none() -> Self {
        Self {
            imported: Vec::new(),
            locals: Vec::new(),
            severity: Severity::Warning,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.imported.is_empty() && self.locals.is_empty()
    }

    /// The diagnostics of the uses naming a signal the file declares itself (an accessor from
    /// one of Solid's primitives in a `const` never written, as the value origins know it:
    /// `solid_semantic::origins`), in `program`, whose scopes are `scoping`: decided from the
    /// file alone, so they are single-file results. With them, the cases left to the type layer
    /// (D12): every other use naming a binding of the file that the origins do not know is no
    /// accessor (a parameter, a local holding a call's result: a custom primitive's or a
    /// library's accessor), reported, with the `name()` fix, only when its type is proven one
    /// of Solid's accessors; never without a type layer. A binding known to be no accessor (a
    /// function or value of its own type) asks nothing.
    /// `programs`: the host's coverage of the file, asked only for a use it decides.
    /// The import table and the origins are the lint rules' slots in `shared`
    /// (`solid_check::Shared`), for `module` and its `scoping`.
    pub fn local_diagnostics(
        &self,
        module: &Module<'_>,
        scoping: &Scoping,
        shared: &Shared,
        programs: &dyn Fn() -> TypeScope,
    ) -> (Vec<Diagnostic>, Vec<Pending>) {
        if self.locals.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let imports = shared.imports(module);
        let origins = shared.origins(module, scoping);
        let mut found = Vec::new();
        let mut asked = Vec::new();
        let function =
            |local: &LocalCandidate, found: &mut Vec<Diagnostic>, asked: &mut Vec<Pending>| {
                let Some(gate) = local.gate.decide(programs) else {
                    return;
                };
                let diagnostic = self.function_diagnostic(local);
                match gate.map(|name| Question::new(Ask::AcceptsFunction, name)) {
                    None => found.push(diagnostic),
                    Some(gate) => asked.push(Pending::new(
                        vec![gate],
                        vec![diagnostic],
                        Vec::new(),
                        Vec::new(),
                    )),
                }
            };
        for local in &self.locals {
            // A function written in place: a report base never made (review 6's base floor).
            if local.inline {
                if local.kept {
                    function(local, &mut found, &mut asked);
                }
                continue;
            }
            let Some(symbol) = local
                .reference
                .and_then(|reference| scoping.get_reference(reference).symbol_id())
            else {
                continue;
            };
            let accessor = origins.accessor(symbol, imports);
            // A binding the origins know holds a function (a `function` or class declared, a
            // `const` bound to one): written as the value, never called. A report base never
            // made: only where the attribute is proven kept; else base's question below.
            if accessor != Accessor::Yes
                && local.kept
                && origins.holds(symbol) == Some(Holds::Function)
            {
                function(local, &mut found, &mut asked);
                continue;
            }
            if accessor == Accessor::No
                || (accessor == Accessor::Unknown && scoping.symbol_flags(symbol).is_import())
            {
                continue;
            }
            let Some(gate) = local.gate.decide(programs) else {
                continue;
            };
            let gate = gate.map(|name| Question::new(Ask::AcceptsFunction, name));
            if accessor == Accessor::Yes {
                let diagnostic = self.local_diagnostic(local, "a signal");
                match gate {
                    None => found.push(diagnostic),
                    Some(gate) => asked.push(Pending::new(
                        vec![gate],
                        vec![diagnostic],
                        Vec::new(),
                        Vec::new(),
                    )),
                }
            } else if accessor == Accessor::Unknown && !scoping.symbol_flags(symbol).is_import() {
                asked.push(Pending::new(
                    std::iter::once(Question::new(Ask::Accessor, local.span))
                        .chain(gate)
                        .collect(),
                    vec![self.local_diagnostic(local, "an accessor")],
                    Vec::new(),
                    Vec::new(),
                ));
            }
        }
        (found, asked)
    }

    /// A function written as an attribute's value: no fix (what the author meant to write is
    /// not known: its result, or a handler under another name).
    fn function_diagnostic(&self, found: &LocalCandidate) -> Diagnostic {
        let what = if found.inline {
            "This function".to_owned()
        } else {
            format!("`{}` is a function:", found.name)
        };
        let mut diagnostic = Diagnostic::error(
            ProjectRule::NoAccessorAsProp.id(),
            found.span,
            format!(
                "{what} as the value of `{attribute}` on `<{tag}>` the function itself is set \
                 (an attribute holds its source text), never called; write the value it \
                 returns",
                attribute = found.attribute,
                tag = found.tag,
            ),
        );
        diagnostic.severity = self.severity;
        diagnostic
    }

    fn local_diagnostic(&self, found: &LocalCandidate, what: &str) -> Diagnostic {
        let mut diagnostic = Diagnostic::error(
            ProjectRule::NoAccessorAsProp.id(),
            found.span,
            format!(
                "`{local}` is {what}: as the value of `{attribute}` on `<{tag}>` the \
                 function itself is set, never called or tracked; read the signal there \
                 (`{local}()`)",
                local = found.name,
                attribute = found.attribute,
                tag = found.tag,
            ),
        );
        diagnostic.severity = self.severity;
        diagnostic
            .suggestions
            .push(call_fix(&found.name, found.span));
        diagnostic
    }

    /// The candidates whose reference resolves to the module's import binding of that name, in
    /// `scoping` (the scopes of the tree they were collected from); `programs`: the host's
    /// coverage of the file, asked only for such a use it decides.
    pub fn resolve(self, scoping: &Scoping, programs: &dyn Fn() -> TypeScope) -> Vec<ImportUse> {
        let root = scoping.root_scope_id();
        self.imported
            .into_iter()
            .filter(|(reference, name, _, _)| {
                reference
                    .and_then(|reference| scoping.get_reference(reference).symbol_id())
                    .is_some_and(|symbol| {
                        scoping.symbol_scope_id(symbol) == root
                            && scoping.symbol_flags(symbol).is_import()
                            && scoping.symbol_name(symbol) == name.as_str()
                    })
            })
            .filter_map(|(_, _, mut found, gate)| {
                found.gate = gate.decide(programs)?;
                Some(found)
            })
            .collect()
    }
}

/// What [`check_uses`] decides: the diagnostics, and the cases left to the type layer.
pub type Checked = (Vec<Diagnostic>, Vec<Pending>);

/// The `name()` fix: read the accessor where its value is set.
fn call_fix(name: &str, span: Span) -> Suggestion {
    Suggestion::new(
        format!("Call `{name}`"),
        vec![Edit::new(span, format!("{name}()"))],
    )
}

/// The resolution half: `uses` (the file's, from [`collect_uses`]) against the summaries the
/// graph reaches, for the rules in `rules`. Reads no syntax. With the diagnostics the summaries
/// decide, the cases left to the type layer (D12): a `signal` export's `name()` fix (the summary
/// does not tell an accessor from a tuple; a proven accessor is called), and a use whose
/// summary cannot decide (a plain function, an unknown value, a package's export, an
/// unresolved or opaque module) reported only when its type is proven one of Solid's
/// accessors. Each use's signal resolved to another module is pushed to `origins` (its span,
/// the declaring module).
pub fn check_uses<R: Resolver>(
    graph: &ModuleGraph<R>,
    summaries: &impl Summaries,
    file: FileId,
    uses: &[ImportUse],
    rules: &[ProjectRuleSetting],
    origins: &mut Vec<(Span, FileId)>,
) -> Checked {
    let diagnostics = Vec::new();
    let mut pending = Vec::new();
    for found in uses {
        let Some(setting) = rules.iter().find(|setting| setting.rule == found.rule) else {
            continue;
        };
        let resolved = query::resolve_import(
            graph,
            summaries,
            file,
            &found.specifier,
            &Imported::Name(found.imported.clone()),
        );
        let question: Vec<Question> = std::iter::once(Question::new(Ask::Accessor, found.token))
            .chain(
                found
                    .gate
                    .map(|name| Question::new(Ask::AcceptsFunction, name)),
            )
            .collect();
        let with_fix = |mut diagnostic: Diagnostic| {
            diagnostic
                .suggestions
                .push(call_fix(&found.local, found.span));
            diagnostic
        };
        let (name, origin) = match resolved {
            Resolved::Export {
                file: origin,
                name,
                kind: ExportKind::Signal,
            } => (name, origin),
            // A value of its declaration's own type (D8's `plain`: a function, a literal) is no
            // accessor: nothing to report, nothing to ask.
            Resolved::Export {
                file: origin,
                ref name,
                kind: ExportKind::Function,
            } if summaries
                .summary(origin)
                .is_some_and(|summary| summary.plain(name)) =>
            {
                continue;
            }
            Resolved::Export {
                kind: ExportKind::Function | ExportKind::Unknown,
                ..
            }
            | Resolved::External { .. }
            | Resolved::Unresolved { .. }
            | Resolved::Opaque(_) => {
                let mut diagnostic = Diagnostic::error(
                    found.rule.id(),
                    found.span,
                    format!(
                        "`{local}` is an accessor: as the value of `{attribute}` on `<{tag}>` \
                         the function itself is set, never called or tracked; read it there \
                         (`{local}()`)",
                        local = found.local,
                        attribute = found.attribute,
                        tag = found.tag,
                    ),
                );
                diagnostic.severity = setting.severity;
                pending.push(Pending::new(
                    question,
                    vec![with_fix(diagnostic)],
                    Vec::new(),
                    Vec::new(),
                ));
                continue;
            }
            _ => continue,
        };
        // The module declaring the signal, for the reports resting on its Solid identity
        // (`Project::rests_on`).
        if origin != file {
            origins.push((found.span, origin));
        }
        // The origin as a path from the importer's directory (`./state.ts`, `../lib/a.ts`).
        let importer = graph.path(file).unwrap_or("");
        let directory = importer
            .rfind('/')
            .map_or("", |slash| &importer[..slash.max(1)]);
        let origin = solid_kernel::location::relative_path(
            Some(directory),
            graph.path(origin).unwrap_or(""),
        );
        let origin = if origin.starts_with("..") {
            origin
        } else {
            format!("./{origin}")
        };
        let mut diagnostic = Diagnostic::error(
            found.rule.id(),
            found.span,
            format!(
                "`{local}` is a signal (`{name}` in {origin}): as the value of `{attribute}` on \
                 `<{tag}>` the function itself is set, never called or tracked; read the signal \
                 there (`{local}()` for an accessor)",
                local = found.local,
                attribute = found.attribute,
                tag = found.tag,
            ),
        );
        diagnostic.severity = setting.severity;
        // Reported whatever the answer; the fix only when the type proves an accessor.
        pending.push(Pending::new(
            question,
            vec![with_fix(diagnostic.clone())],
            vec![diagnostic.clone()],
            vec![diagnostic],
        ));
    }
    (diagnostics, pending)
}

/// The single-file cases with a question on an imported token ([`ImportedToken`]:
/// `solid/reactivity`'s callees, D12) against the summaries the graph reaches: an
/// [`Ask::Accessor`] there answers no when the import resolves to an export whose type is its
/// declaration's own (D8's [`solid_summary::Summary::plain`]: a function, a class, a literal,
/// never Solid's `Accessor<T>`), and every other question is left to the type layer. Reads no
/// syntax: it runs again when a dependency's summary changes, as [`check_uses`] does. The
/// diagnostics the summaries settle, and the cases left to ask (with only their open questions).
pub fn settle_imported<R: Resolver>(
    graph: &ModuleGraph<R>,
    summaries: &impl Summaries,
    file: FileId,
    cases: &[Pending],
    imported: &[ImportedToken],
    builds: &dyn Fn(Question) -> Answer,
) -> Checked {
    let mut settled = Vec::new();
    let mut pending = Vec::new();
    let mut known: FxHashMap<Span, Option<Answer>> = FxHashMap::default();
    // imports:begin
    let exports = ExportAnswers::new(graph, file);
    // imports:end
    for case in cases {
        let result = case.settle(|question| {
            // Which builds load the file, or render its exports: the graph's build fact
            // (`crate::builds`), never the type layer.
            if question.ask.reads_builds() {
                return Some(builds(*question));
            }
            // imports:begin
            if matches!(
                question.ask,
                Ask::MissingExport
                    | Ask::ExportedBy(_)
                    | Ask::MissingModule
                    | Ask::Renamed(_)
                    | Ask::SolidTwo
            ) {
                return Some(
                    imported
                        .binary_search_by_key(&question.span, |token| token.token)
                        .map_or(Answer::Unknown, |index| {
                            exports.answer(question.ask, &imported[index])
                        }),
                );
            }
            // imports:end
            if question.ask != Ask::Accessor {
                return None;
            }
            *known.entry(question.span).or_insert_with(|| {
                let token = imported
                    .binary_search_by_key(&question.span, |token| token.token)
                    .ok()
                    .map(|index| &imported[index])?;
                match query::resolve_import(
                    graph,
                    summaries,
                    file,
                    &token.specifier,
                    &Imported::Name(token.imported.clone()),
                ) {
                    Resolved::Export {
                        file: origin, name, ..
                    } if summaries
                        .summary(origin)
                        .is_some_and(|summary| summary.plain(&name)) =>
                    {
                        Some(Answer::No)
                    }
                    _ => None,
                }
            })
        });
        match result {
            Settled::Decided(diagnostic) => settled.extend(diagnostic),
            Settled::Open(left) => pending.push(left),
        }
    }
    (settled, pending)
}

// imports:begin
/// `solid/imports`' questions ([`Ask::MissingExport`], [`Ask::ExportedBy`]) for one file: the
/// resolver's runtime link fact ([`Resolver::runtime_export`]), never the graph's edges (they
/// are resolved for analysis and may name a file no loader loads, sol-pr34 1) and never the
/// type layer. Each (module, name) is asked once per settlement, by the names the tokens hold
/// (no copy), so a file with n specifiers costs n lookups; the resolver keeps what it read of
/// the packages across files. Always decided: unknown wherever the link is not proven.
struct ExportAnswers<'g, R> {
    graph: &'g ModuleGraph<R>,
    file: FileId,
    answers: std::cell::RefCell<FxHashMap<(&'g str, &'g str), crate::RuntimeExport>>,
}

impl<'g, R: Resolver> ExportAnswers<'g, R> {
    fn new(graph: &'g ModuleGraph<R>, file: FileId) -> Self {
        ExportAnswers {
            graph,
            file,
            answers: std::cell::RefCell::default(),
        }
    }

    fn answer(&self, ask: Ask, token: &'g ImportedToken) -> Answer {
        use crate::{RuntimeExport, RuntimeModule};
        solid_kernel::work::tick();
        // removed-api:begin
        if ask == Ask::MissingModule {
            // Asked once per declaration: not memoized.
            let link = match self.graph.path(self.file) {
                Some(importer) => self
                    .graph
                    .resolver()
                    .runtime_module(importer, &token.specifier),
                None => RuntimeModule::Unknown(crate::RuntimeUnknown::NotAttested),
            };
            return match link {
                RuntimeModule::NotExported => Answer::Yes,
                RuntimeModule::Loads => Answer::No,
                RuntimeModule::Unknown(_) => Answer::Unknown,
            };
        }
        // removed-api:end
        // Solid 2's `isEqual` (1.x's `equalFn`): every copy the specifier can load is Solid 2,
        // whatever compiles the importer. Asked once per file.
        if ask == Ask::SolidTwo {
            let link = match self.graph.path(self.file) {
                Some(importer) => {
                    self.graph
                        .resolver()
                        .installed_export(importer, &token.specifier, "isEqual")
                }
                None => RuntimeExport::Unknown(crate::RuntimeUnknown::NotAttested),
            };
            return match link {
                RuntimeExport::Exported => Answer::Yes,
                RuntimeExport::Unknown(_) => Answer::Unknown,
                _ => Answer::No,
            };
        }
        let (specifier, name) = match ask {
            Ask::ExportedBy(module) => (module.as_str(), token.imported.as_str()),
            // removed-api
            Ask::Renamed(rename) => (token.specifier.as_str(), rename.as_str()),
            _ => (token.specifier.as_str(), token.imported.as_str()),
        };
        let link = *self
            .answers
            .borrow_mut()
            .entry((specifier, name))
            .or_insert_with(|| match self.graph.path(self.file) {
                Some(importer) => self
                    .graph
                    .resolver()
                    .runtime_export(importer, specifier, name),
                None => RuntimeExport::Unknown(crate::RuntimeUnknown::NotAttested),
            });
        match (ask, link) {
            (_, RuntimeExport::Unknown(_)) => Answer::Unknown,
            (Ask::MissingExport, RuntimeExport::Missing)
            | (Ask::ExportedBy(_) | Ask::Renamed(_), RuntimeExport::Exported) => Answer::Yes,
            _ => Answer::No,
        }
    }
}
// imports:end

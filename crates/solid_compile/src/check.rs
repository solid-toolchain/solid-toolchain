//! Checks as an entry point (ARCHITECTURE.md D6): [`check`] runs the JSX transform's analysis
//! and the selected rules ([`solid_check`]) on one `Session`, with no pass and no emit;
//! [`crate::transform_with_checks`] runs them inside a compile, on the transform's own analysis;
//! and [`analyze_for_checks`] computes only what the rules and a module summary read, for a host
//! that checks without compiling (the project store, D10).

use oxc_allocator::Allocator;
use oxc_ast::ast::{JSXElementName, JSXOpeningElement};
use oxc_ast_visit::Visit;
pub use solid_check::{
    Check, NEEDS, RULES, RuleSetting, asks_types, reading_coverage, reads_plans, recommended, rule,
    types,
};
use solid_kernel::Diagnostic;
use solid_passes::Jsx;
use solid_semantic::{BuiltinShadowing, Needs, Shadowing};

use crate::facts::{
    Analysis, AnalyzeOptions, ComponentFact, ElementKind, attribute_value_candidate, tsrx_session,
};
use crate::{Session, TransformOptions};

/// What [`check`] runs, and with which options.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct CheckOptions<'t, 'o> {
    /// The options the module is compiled with: the analysis reads what its facts and plans
    /// depend on (as [`crate::analyze`] does), never a printing option; `passes` are ignored
    /// (the rules read the module as written).
    pub transform: &'t TransformOptions<'o>,
    /// The rules to run, each with its severity.
    pub rules: &'t [RuleSetting],
}

impl<'t, 'o> CheckOptions<'t, 'o> {
    pub fn new(transform: &'t TransformOptions<'o>, rules: &'t [RuleSetting]) -> Self {
        Self { transform, rules }
    }
}

/// Analyzes `source` as the JSX transform would (parse, facts, render plans: no pass, no emit,
/// no print) and runs `options.rules` on it. Returns the analysis's own warnings, then the
/// rules' diagnostics in source order. A module that does not parse, or that the analysis
/// refuses, is the compile error `transform` reports; a module `requireImportSource` skips has
/// no diagnostics; a TSRX module gets its analysis's diagnostics only (rules read TSX).
pub fn check(source: &str, options: &CheckOptions<'_, '_>) -> Result<Vec<Diagnostic>, Diagnostic> {
    solid_kernel::stack::for_source(source, move || check_on_stack(source, options))
}

fn check_on_stack(
    source: &str,
    options: &CheckOptions<'_, '_>,
) -> Result<Vec<Diagnostic>, Diagnostic> {
    let transform = options.transform;
    let render = transform.render_config();
    let allocator = Allocator::default();
    let path = transform.filename.unwrap_or("");
    let mut session = if transform.tsrx {
        tsrx_session(&allocator, source, transform)?
    } else {
        let source_type = solid_syntax::source_type(path)?;
        Session::parse(
            &allocator,
            source,
            path,
            source_type,
            transform.analysis_with(Some(&render)),
        )?
    };
    if transform.require_import_source.is_some_and(|required| {
        !session
            .module()
            .comment_table()
            .declares_jsx_import_source(required)
    }) {
        return Ok(Vec::new());
    }
    // As the transform prepares the module: `a=<b />` means `a={<b />}`.
    if attribute_value_candidate(session.source()) {
        let allocator = session.allocator();
        solid_syntax::normalize_jsx_attribute_values(allocator, &mut session.module_mut().program);
    }
    debug_assert!(Jsx::NEEDS.contains(NEEDS));
    session.analyze_jsx(Jsx::NEEDS)?;
    // The rules read a lowered TSRX tree as any other (ARCHITECTURE.md D11), but only the tools
    // filter what they report there (`solid_frontend`'s `admit`: nothing on generated code,
    // fixes that reload as TSRX); this entry, the napi `check`'s, keeps TSRX unchecked.
    if !session.module().is_tsrx() {
        session.run_checks(options.rules);
    }
    Ok(session.all_diagnostics())
}

/// What [`analyze_for_checks`] gives a host besides the facts its rules read on the session: the
/// part of D4's [`Analysis`] a module summary (D8) reads, and nothing else.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CheckAnalysis {
    /// `requireImportSource` skips the module ([`Analysis::skipped`]).
    pub skipped: bool,
    /// With [`AnalyzeOptions::refresh`]: the registered components ([`Analysis::components`]).
    pub components: Vec<ComponentFact>,
    /// The identifier tags rendered as components, a built-in the compiler imports excepted:
    /// the `tag` of [`Analysis::elements`]' [`ElementKind::Component`] entries spelled as an
    /// identifier (no member, namespace or `this` tag), sorted and deduplicated.
    pub component_tags: Vec<String>,
}

impl CheckAnalysis {
    /// The same projection of a full analysis: what [`analyze_for_checks`] returns for the module
    /// [`crate::analyze`] analyzed into `analysis`, under the same options.
    pub fn of(analysis: &Analysis) -> Self {
        let mut component_tags: Vec<String> = analysis
            .elements
            .iter()
            .filter(|element| {
                element.kind == ElementKind::Component && is_identifier_tag(&element.tag)
            })
            .map(|element| element.tag.clone())
            .collect();
        component_tags.sort_unstable();
        component_tags.dedup();
        Self {
            skipped: analysis.skipped,
            components: analysis.components.clone(),
            component_tags,
        }
    }
}

/// The facts a check-only analysis computes without plans: what the rules read ([`NEEDS`]).
/// The component tags read the built-in shadowing too, which [`NEEDS`] holds.
const CHECK_NEEDS: Needs = NEEDS;

/// The analysis `rules` and a module summary read, and only that, on `session`: the
/// preparation [`crate::analyze_in`] does (the `requireImportSource` skip, the refresh facts on
/// the module as written, the attribute-value normalization), the JSX precheck (a module the
/// transform refuses is the same compile error), the facts the rules read ([`NEEDS`]), and a
/// [`CheckAnalysis`]. The render plans are built only when a rule declares them
/// ([`reads_plans`]), and D4's expression, element and identifier tables never: a host that
/// needs those for one file (a hover) calls [`crate::analyze`] then. Run the rules after it with
/// [`Session::run_checks`], which then computes nothing.
///
/// Equal to the full analysis wherever that succeeds: the same facts reach the rules, and
/// [`CheckAnalysis::of`] of [`crate::analyze_in`]'s result is what this returns. Without plans
/// one difference remains by construction: the plans' own error, an internal compile error on a
/// broken invariant that no valid module reaches ([`solid_plan::Unsupported`]), is not raised.
pub fn analyze_for_checks(
    session: &mut Session<'_, '_>,
    options: &AnalyzeOptions<'_, '_>,
    rules: &[RuleSetting],
) -> Result<CheckAnalysis, Diagnostic> {
    check_analysis(session, options, rules, None).expect("the analysis may normalize the tree")
}

/// [`analyze_for_checks`] on a session whose tree a transform goes on to change: the Vite dev
/// server's project store (ARCHITECTURE.md D10) reads the compile's own session, on the module
/// as written, before the passes run. The same answer, and the tree, its generation and its
/// diagnostics are left as they were, so the compile after it is the compile without it. The
/// facts are requested together with `with` (what the transform's next step reads, before any
/// edit), so they are computed once for both.
///
/// `None`, computing nothing, when that answer needs a tree other than the one as written: the
/// analysis normalizes a bare JSX attribute value (`a=<b />` as `a={<b />}`), or a rule reads
/// the render plans. The host then analyzes on a load of its own.
pub fn analyze_for_checks_as_written(
    session: &mut Session<'_, '_>,
    options: &AnalyzeOptions<'_, '_>,
    rules: &[RuleSetting],
    with: Needs,
) -> Option<Result<CheckAnalysis, Diagnostic>> {
    check_analysis(session, options, rules, Some(with))
}

/// [`analyze_for_checks`], or with `as_written` ([`analyze_for_checks_as_written`]) without
/// editing the tree: `None` when the answer needs the edit or the plans.
fn check_analysis(
    session: &mut Session<'_, '_>,
    options: &AnalyzeOptions<'_, '_>,
    rules: &[RuleSetting],
    as_written: Option<Needs>,
) -> Option<Result<CheckAnalysis, Diagnostic>> {
    let transform = options.transform;
    if transform.require_import_source.is_some_and(|required| {
        !session
            .module()
            .comment_table()
            .declares_jsx_import_source(required)
    }) {
        return Some(Ok(CheckAnalysis {
            skipped: true,
            ..CheckAnalysis::default()
        }));
    }
    let plans = reads_plans(rules);
    if as_written.is_some()
        && (plans || solid_syntax::has_bare_jsx_attribute_values(&session.module().program))
    {
        return None;
    }
    // With plans, what `analyze_in` computes; without, what the rules read.
    let needs = if plans {
        Needs::JSX | Needs::STATIC_VALUES | Needs::BUILTIN_SHADOWING | Needs::SHOW | Needs::PLANS
    } else {
        CHECK_NEEDS
    };
    debug_assert!(Jsx::NEEDS.contains(needs) && needs.contains(NEEDS));
    // As written, nothing to normalize (checked above): one request with what the transform
    // reads next.
    let normalizes = as_written.is_none() && attribute_value_candidate(session.source());
    let mut components = Vec::new();
    if let Some(with) = as_written {
        let refresh = if options.refresh {
            Needs::REFRESH
        } else {
            Needs::default()
        };
        session.facts(needs | refresh | with);
    }
    if options.refresh {
        session.facts(if normalizes {
            Needs::REFRESH
        } else {
            needs | Needs::REFRESH
        });
        let facts = session.computed_facts().expect("just computed");
        components = crate::facts::components(session.module(), facts).1;
    }
    if normalizes {
        session.edit(|allocator, module| {
            solid_syntax::normalize_jsx_attribute_values(allocator, &mut module.program)
        });
    }
    if plans {
        if let Err(error) = session.analyze_jsx(needs) {
            return Some(Err(error));
        }
    } else {
        if let Err(error) = solid_plan::precheck(session.module()) {
            return Some(Err(error));
        }
        session.facts(needs);
    }
    let facts = session.computed_facts().expect("just computed");
    let mut tags = ComponentTags {
        shadowing: facts.builtin_shadowing(),
        built_ins: transform.built_ins,
        found: Vec::new(),
    };
    tags.visit_program(&session.module().program);
    let mut component_tags = tags.found;
    component_tags.sort_unstable();
    component_tags.dedup();
    Some(Ok(CheckAnalysis {
        skipped: false,
        components,
        component_tags,
    }))
}

/// Whether a tag label is a plain identifier (`Foo`, not `a.B`, `a:b` or `this`).
fn is_identifier_tag(tag: &str) -> bool {
    !tag.contains(['.', ':']) && tag != "this"
}

/// The identifier tags the render plan makes components (`solid_semantic::jsx::is_component_tag` and
/// its callee rule): a component tag spelled as an identifier, unless it is a built-in the
/// compiler imports (in `built_ins` and unshadowed).
struct ComponentTags<'f> {
    shadowing: &'f BuiltinShadowing,
    built_ins: &'f [String],
    found: Vec<String>,
}

impl<'a> Visit<'a> for ComponentTags<'_> {
    fn enter_node(&mut self, _: oxc_ast::AstKind<'a>) {
        solid_kernel::work::tick();
    }

    fn visit_jsx_opening_element(&mut self, element: &JSXOpeningElement<'a>) {
        if let JSXElementName::IdentifierReference(identifier) = &element.name
            && solid_semantic::jsx::is_component_tag(&element.name)
        {
            let name = identifier.name.as_str();
            let built_in = self.built_ins.iter().any(|built_in| built_in == name)
                && self.shadowing.get(identifier.node_id()) == Some(Shadowing::Unshadowed);
            if !built_in {
                self.found.push(name.to_owned());
            }
        }
        oxc_ast_visit::walk::walk_jsx_opening_element(self, element);
    }
}

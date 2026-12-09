//! The backends' verdicts the compile reports one at a time, all of them, from the emitters' own
//! path: every template the selected mode's `validate` refuses (`solid/invalid-markup`).
//!
//! Template validity needs the template markup, which only the emitters' layout builds, so this
//! sits above them; the verdicts the plans decide alone (removed attributes, option values) are
//! `solid_plan::effective`'s, which the rules read in check-only hosts too. [`layout`] lends the
//! same layout to the rules (`solid_check::CheckCx::invalid_templates`), on their own plans.

use oxc_allocator::Allocator;
use solid_check::{InvalidTemplate, LayoutRefused};
use solid_emit_dom::{DomEmitter, Refusal as DomRefusal};
use solid_emit_ssr::{Refusal as SsrRefusal, SsrEmitter};
use solid_kernel::location::LineIndex;
use solid_kernel::{Diagnostic, Imports, Names};
use solid_plan::Plans;
use solid_plan::effective::Mode;
use solid_semantic::{AnalysisOptions, Facts};
use solid_syntax::Module;

use crate::{DomOptions, Generate, Session, SsrOptions, TransformOptions, analyze_transform};

/// Every template of `source` the output mode of `options` would refuse as markup a browser
/// parses differently (`solid/invalid-markup`), in the order the compile meets them: the
/// compile reports the first. Empty when the mode does not validate (`validate` off, universal
/// output). A compile error the compile meets before any refused template (a refused attribute,
/// an internal error) is the error, as the compile's.
///
/// Where collection stops: at the first compile error that is not a refused template, as the
/// compile does (the server meets a removed attribute after the templates before it; the DOM
/// lays every template out before it validates any, so a removed attribute anywhere is the
/// error). This is a layout verdict: `Ok([])` says no template is refused, not that the compile
/// succeeds (checks after the layout, such as the root accounting's internal errors, are not
/// run).
pub fn invalid_templates(
    source: &str,
    options: &TransformOptions<'_>,
) -> Result<Vec<Diagnostic>, Diagnostic> {
    solid_kernel::stack::for_source(source, move || invalid_templates_on_stack(source, options))
}

fn invalid_templates_on_stack(
    source: &str,
    options: &TransformOptions<'_>,
) -> Result<Vec<Diagnostic>, Diagnostic> {
    let allocator = Allocator::default();
    let path = options.filename.unwrap_or("");
    let mut session = Session::parse(
        &allocator,
        source,
        path,
        solid_syntax::lenient_source_type(path),
        options.analysis(),
    )?;
    let Some(analysis) = analyze_transform(&mut session, options)? else {
        return Ok(Vec::new());
    };
    let (facts, plans) = (analysis.facts, analysis.plans);
    let taken = facts.taken_names();
    let is_taken = |name: &str| taken.contains(name);
    let mut names = Names::new(&is_taken);
    let mut imports = Imports::default();
    let lines = LineIndex::default();
    let extents = facts.jsx().extents();
    let dom = |emitter: DomEmitter<'_>| {
        if !emitter.options.validate {
            return Ok(Vec::new());
        }
        let mut names = Names::new(&is_taken);
        let mut imports = Imports::default();
        match emitter.lay_out_roots(plans, extents, &mut names, &mut imports, source, &lines) {
            Ok(layout) => Ok(emitter.invalid_templates(&layout, source).collect()),
            Err(DomRefusal::Error(error)) => Err(error),
            Err(DomRefusal::Unsupported(unsupported)) => Err(unsupported.diagnostic()),
        }
    };
    match &options.generate {
        Generate::Dom(options) => dom(DomEmitter::new(options)),
        Generate::Dynamic(options) => dom(DomEmitter::dynamic(&options.dom, options.module_name)),
        Generate::Universal(_) => Ok(Vec::new()),
        Generate::Ssr(options) => {
            if !options.validate {
                return Ok(Vec::new());
            }
            // The server validates each template as it lays it out: a refusal after a refused
            // template ends the collection, which the compile would have stopped before.
            let emitter = SsrEmitter::collecting(options);
            let laid_out = emitter.layout(plans, extents, &mut names, &mut imports, source, &lines);
            let found = emitter.invalid_templates();
            match laid_out {
                Ok(_) => Ok(found),
                Err(_) if !found.is_empty() => Ok(found),
                Err(SsrRefusal::Error(error)) => Err(error),
                Err(SsrRefusal::Unsupported(unsupported)) => Err(unsupported.diagnostic()),
            }
        }
    }
}

/// `solid_check`'s [`solid_check::Layout`]: the templates `mode`'s `validate` refuses on
/// `plans`, each with the markup it read and what the parser made of it, the markup carrying
/// the attributes that decide how the parser builds their element, which the compile's
/// `validate` drops (`solid_emit_dom::Template::decided`, `SsrEmitter::deciding`: where a value
/// or a spread is written inside such a tag on the server, the template is left out), as
/// [`invalid_templates`] finds them with `validate` on and the analysis options' runtime
/// choices (`wrap_conditionals`, `memo_wrapper`); no other output option changes a template's
/// validated markup (tags, text, placeholders). `Err` where the layout refuses the module
/// otherwise; universal output lays out no HTML template (empty).
pub fn layout(
    module: &Module<'_>,
    facts: &Facts,
    plans: &Plans,
    options: &AnalysisOptions<'_>,
    mode: Mode,
    closed: &rustc_hash::FxHashSet<solid_kernel::Span>,
) -> Result<Vec<InvalidTemplate>, LayoutRefused> {
    let source = module.source();
    // Names only name the emitted code's identifiers, never a template's markup.
    let is_taken = |_: &str| false;
    let mut names = Names::new(&is_taken);
    let mut imports = Imports::default();
    let lines = LineIndex::default();
    let extents = facts.jsx().extents();
    let module_name = options.lower_show.unwrap_or("@solidjs/web");
    let memo_wrapper = options.memo_wrapper.then_some("memo");
    let hydratable = mode.hydratable();
    let refused = |span: solid_kernel::Span, markup: &str| {
        let invalid = solid_html::validate::is_invalid_markup(markup)?;
        Some(InvalidTemplate {
            span,
            html: invalid.html,
            browser: invalid.browser,
        })
    };
    match mode {
        Mode::Dom | Mode::DomHydratable => {
            let dom = DomOptions {
                module_name,
                hydratable,
                context_to_custom_elements: true,
                omit_quotes: true,
                omit_attribute_spacing: true,
                inline_styles: true,
                omit_nested_closing_tags: false,
                omit_last_closing_tag: true,
                validate: true,
                wrap_conditionals: options.wrap_conditionals,
                effect_wrapper: Some("effect"),
                dev: false,
                delegate_events: true,
                delegated_events: &[],
                memo_wrapper,
                binding_names: false,
                location_base: None,
                component_names: false,
            };
            let emitter = DomEmitter::new(&dom);
            let layout = emitter
                .lay_out_roots(plans, extents, &mut names, &mut imports, source, &lines)
                .map_err(|_| LayoutRefused)?;
            // Each root built from a refused markup: identical markup is registered once
            // (review 4 F4).
            Ok(layout
                .templates
                .iter()
                .flat_map(|template| {
                    template.uses.iter().filter_map(|&span| {
                        refused(
                            span,
                            template.decided.as_deref().unwrap_or(&template.closed),
                        )
                    })
                })
                .collect())
        }
        Mode::Ssr | Mode::SsrHydratable => {
            let ssr = SsrOptions {
                module_name,
                hydratable,
                validate: true,
                wrap_conditionals: options.wrap_conditionals,
                memo_wrapper,
                component_names: false,
                location_base: None,
                hoist_props: true,
                dev: false,
            };
            let emitter = SsrEmitter::deciding(&ssr).with_closed_spreads(closed.clone());
            let laid_out = emitter.layout(plans, extents, &mut names, &mut imports, source, &lines);
            let found = emitter.invalid_markup();
            // As [`invalid_templates`]: a refusal after a refused template ends the collection.
            if laid_out.is_err() && found.is_empty() {
                return Err(LayoutRefused);
            }
            Ok(found
                .iter()
                .filter_map(|(error, markup)| refused(error.span, markup))
                .collect())
        }
        Mode::Universal => Ok(Vec::new()),
    }
}

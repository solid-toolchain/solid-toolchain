//! The backends' verdicts the compile reports one at a time, all of them, from the emitters' own
//! path: every template the selected mode's `validate` refuses (`solid/invalid-markup`).
//!
//! Template validity needs the template markup, which only the emitters' layout builds, so this
//! sits above them; the verdicts the plans decide alone (removed attributes, option values) are
//! `solid_plan::effective`'s, which the rules read in check-only hosts too.

use oxc_allocator::Allocator;
use solid_emit_dom::{DomEmitter, Refusal as DomRefusal};
use solid_emit_ssr::{Refusal as SsrRefusal, SsrEmitter};
use solid_kernel::location::LineIndex;
use solid_kernel::{Diagnostic, Imports, Names};

use crate::{Generate, Session, TransformOptions, analyze_transform};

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

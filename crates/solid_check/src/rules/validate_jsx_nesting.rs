//! `solid/validate-jsx-nesting`: a template the HTML parser does not keep as written
//! (eslint-plugin-solid 0.20.1's rule of the same name: `<p><div/></p>`, `<a>` in `<a>`,
//! `<tr>` straight in `<table>`).
//!
//! The compiler already decides it: each web output mode's `validate` re-parses every template's
//! markup and refuses one the parser rebuilds (`solid/invalid-markup`). This rule renames that
//! verdict (FACTS.md V) and decides nothing of its own:
//!
//! - **One owner** ([`CheckCx::host_compiles`]): a compile reports its own error, so the rule is
//!   silent in a transform; in a check-only host (`check`, the CLI, the language server) it is
//!   the only report.
//! - **The verdict** ([`CheckCx::invalid_templates`]): the templates the mode's layout refuses,
//!   on the module's render plans, from the compiler's own layout and validator. In every mode
//!   the host may compile with: its `generate` (both the DOM and the server when unknown: a web
//!   project, client or server-only), each `hydratable` setting it may have; a template is
//!   reported only when every one of them refuses it (a hydratable client keeps some document
//!   shells the plain DOM refuses; the server writes a `<textarea>`'s holes as text where the
//!   DOM puts markers). Silent for universal and dynamic output, whose renderer lays the
//!   elements out.
//! - **Solid's JSX** (`Calls::solid_jsx`, the host's attestation): no `@jsx…` pragma, no
//!   redirected `@solidjs/web`; asked only of a module with a refused template.
//! - **A build renders it** ([`CheckCx::reach`], FACTS.md M): only where the template root may
//!   run in the build of one of those modes ([`Run::possible`](solid_semantic::modes::Run::possible)
//!   is `Some(true)`); unknown is silent.
//!
//! The message states the validator's finding: the markup the parser reads (tags without
//! attributes, `#text` for text, the mode's placeholder comments) and what it makes of it.
//!
//! - **The attributes that decide a parse** (`solid_html::validate::decided_attributes`): the
//!   compile's validator reads its markup without attributes, as the official compiler does,
//!   but `annotation-xml`'s `encoding` makes it an HTML integration point, a `font`'s `color`,
//!   `face` or `size` takes it out of SVG and MathML content, and an `input`'s `type="hidden"`
//!   keeps it in a table. The layout the rule reads validates the markup with them
//!   (`solid_emit_dom::Template::decided`: the template's own attributes, what `template()`
//!   parses; `SsrEmitter::deciding`: the server's, the template left out where a value or a
//!   spread is written inside such a tag), so `<math><annotation-xml encoding="text/html">`
//!   with an `<a>` in an `<a>` and `<svg><font color>` are reported, and an `input
//!   type="hidden"` in a table is not.
//!
//! Not reported: an element inserted where the server's parser moves it
//! (`<p>{c && <div/>}</p>`: each template is valid), nesting through components.
//!
//! Cost: a module whose native elements' nesting certainly round-trips
//! (`JsxFacts::may_restructure`, a bit of the JSX facts' walk: HTML nesting, SVG content and
//! raw text within the template that holds them, `solid_html::validate::Nesting`) returns at
//! once; otherwise one layout per mode asked, on the plans the render facts build once per
//! module (the first mode's alone where it refuses nothing, as nearly every module), then, only
//! with a refused template, the call graph and the mode facts (each once per module) and hash
//! lookups.

use rustc_hash::FxHashSet;
use solid_plan::effective::Mode;
use solid_semantic::host::OutputMode;
use solid_semantic::modes::Reach;

use crate::{Check, CheckCx};

pub struct ValidateJsxNesting;

pub(crate) const RULE: crate::RuleMeta =
    crate::RuleMeta::new(&ValidateJsxNesting, crate::Presets::all(2));

impl Check for ValidateJsxNesting {
    fn rule(&self) -> &'static str {
        "solid/validate-jsx-nesting"
    }

    fn description(&self) -> &'static str {
        "Disallow JSX nesting the HTML parser does not keep as written (the compiler's template validation)."
    }

    fn run(&self, cx: &mut CheckCx<'_, '_>) {
        // A module whose every template round-trips by its tags alone (nearly every one) is
        // never planned for this rule.
        if cx.host_compiles() || !cx.facts.jsx().may_restructure() {
            return;
        }
        let modes = modes(cx);
        let Some((&first, rest)) = modes.split_first() else {
            return;
        };
        let Ok(refused) = cx.invalid_templates(first) else {
            return;
        };
        // Solid's transform compiles the JSX: no `@jsx…` pragma, no redirected `@solidjs/web`
        // (another runtime builds no HTML template).
        if refused.is_empty() || !cx.calls().solid_jsx() {
            return;
        }
        // Refused in every other mode too: the same template root.
        let mut others: Vec<FxHashSet<_>> = Vec::with_capacity(rest.len());
        for &mode in rest {
            let Ok(templates) = cx.invalid_templates(mode) else {
                return;
            };
            others.push(templates.iter().map(|template| template.span).collect());
        }
        let renders = |mode: Mode, reach: Reach| match mode {
            Mode::Ssr | Mode::SsrHydratable => reach.server.possible() == Some(true),
            _ => reach.client.possible() == Some(true),
        };
        let elsewhere = cx.jsx_elsewhere();
        for template in refused {
            if !others.iter().all(|spans| spans.contains(&template.span)) {
                continue;
            }
            // Where Babel or another JSX runtime may compile the module, only what base (main)
            // reports: its markup without the attributes that decide a parse, never a template
            // holding an `annotation-xml` or an `input` (review 8 B5).
            if elsewhere && !base_refuses(&template.html) {
                continue;
            }
            let reach = cx.reach(template.span);
            if !modes.iter().any(|&mode| renders(mode, reach)) {
                continue;
            }
            let message = format!(
                "The HTML parser does not keep this template as written: it reads `{}` as `{}`",
                template.html, template.browser
            );
            cx.report(template.span, message, Vec::new());
        }
    }
}

/// The modes the host may compile the module with (see the module documentation); none for
/// a renderer of its own.
fn modes(cx: &CheckCx<'_, '_>) -> Vec<Mode> {
    let config = cx.render_config();
    let families: &[(Mode, Mode)] = match config.generate.known() {
        Some(OutputMode::Dom) => &[(Mode::Dom, Mode::DomHydratable)],
        Some(OutputMode::Ssr) => &[(Mode::Ssr, Mode::SsrHydratable)],
        // Each build its own (`web`), or not known: the client's and the server's.
        Some(OutputMode::Web) | None => &[
            (Mode::Dom, Mode::DomHydratable),
            (Mode::Ssr, Mode::SsrHydratable),
        ],
        Some(OutputMode::Universal | OutputMode::Dynamic(_)) => return Vec::new(),
    };
    let hydratable = config.hydratable.known().copied();
    let mut modes = Vec::with_capacity(4);
    for &(plain, hydrating) in families {
        if hydratable != Some(true) {
            modes.push(plain);
        }
        if hydratable != Some(false) {
            modes.push(hydrating);
        }
    }
    modes
}

/// Whether base (main) refuses a template the layout reads as `html`: the same markup without
/// the attributes that decide a parse (`solid_html::validate::decided_attributes`), refused by
/// the validator, holding no `annotation-xml` or `input` (whose parse an attribute decides,
/// which base's markup drops).
fn base_refuses(html: &str) -> bool {
    let mut base = html.to_owned();
    for decided in [
        " encoding=\"text/html\"",
        " encoding=\"application/xhtml+xml\"",
        " color=\"\"",
        " type=\"hidden\"",
    ] {
        base = base.replace(decided, "");
    }
    let lower = base.to_ascii_lowercase();
    if lower.contains("<annotation-xml") || lower.contains("<input") {
        return false;
    }
    base == html || solid_html::validate::is_invalid_markup(&base).is_some()
}

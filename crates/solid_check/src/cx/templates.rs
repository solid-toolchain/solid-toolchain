//! The compiler's template verdicts (FACTS.md V, layout half): [`CheckCx::invalid_templates`],
//! every template a web output mode's `validate` refuses (`solid/invalid-markup`).
//!
//! Question: which of the module's templates does the HTML parser not keep as written, in a
//! mode? Answer: the refused templates, each at its root's span with the markup the validator
//! read and what the parser made of it, or `Unknown` with its reason ([`Unlaid`]).
//!
//! Template validity needs the template markup, which only an emitter's layout builds, and this
//! crate sits below every emitter: the host lends its layout ([`Layout`], installed with
//! [`Shared::with_layout`](crate::Shared::with_layout); `solid_compile::Session` installs
//! `solid_compile::verdicts::layout`), run on the render facts' plans
//! ([`CheckCx::try_render`]), once per mode on first use. A host that lends none answers
//! `Unknown(NoLayout)`.

use std::cell::OnceCell;

use solid_kernel::Span;
use solid_plan::Plans;
use solid_plan::effective::Mode;
use solid_semantic::{AnalysisOptions, Facts};
use solid_syntax::Module;

use crate::{CheckCx, Unrendered};

/// A template a mode's `validate` refuses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidTemplate {
    /// The template root's span (where the compile reports it).
    pub span: Span,
    /// The markup the validator read (`solid_html::validate::InvalidMarkup::html`: tags without
    /// attributes, `#text` for text, the mode's placeholder comments).
    pub html: String,
    /// What the HTML parser made of it (`InvalidMarkup::browser`).
    pub browser: String,
}

/// An emitter's layout run on the module's plans in a mode: the templates that mode's
/// `validate` refuses, in source order, or `Err` when the layout itself refuses the module
/// (another compile error, which the compile reports first).
///
/// `closed`: the spans of the native elements whose every spread is closed and writes none of
/// the attributes that decide a parse ([`CheckCx::closed_for_parse`]): a layout that writes such
/// an element as a hole of its own (the server's `ssrElement`) may read it as its tag.
pub type Layout = fn(
    module: &Module<'_>,
    facts: &Facts,
    plans: &Plans,
    options: &AnalysisOptions<'_>,
    mode: Mode,
    closed: &rustc_hash::FxHashSet<Span>,
) -> Result<Vec<InvalidTemplate>, LayoutRefused>;

/// The layout refuses the module with a compile error other than a refused template (which the
/// compile reports first).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutRefused;

/// Why [`CheckCx::invalid_templates`] answers nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unlaid {
    /// The host lent no layout ([`Layout`]): a host below the emitters.
    NoLayout,
    /// No render facts: the module is too deep, or the planning refuses it.
    Unrendered(Unrendered),
    /// The layout refuses the module with another compile error.
    Refused,
    /// The mode lays out no HTML template (universal output).
    NoTemplates,
}

/// One answer per web mode, and the host's layout.
#[derive(Default)]
pub(crate) struct Cells {
    layout: Option<Layout>,
    /// `Mode::Dom`, `DomHydratable`, `Ssr`, `SsrHydratable`.
    by_mode: [OnceCell<Result<Vec<InvalidTemplate>, Unlaid>>; 4],
}

impl Cells {
    pub(crate) fn with_layout(layout: Layout) -> Self {
        Self {
            layout: Some(layout),
            by_mode: Default::default(),
        }
    }

    /// The host's layout, for another set of slots of the same module.
    pub(crate) fn layout(&self) -> Option<Layout> {
        self.layout
    }
}

impl<'c> CheckCx<'c, '_> {
    /// The templates `mode`'s `validate` refuses, in source order: the compile's own verdicts
    /// (`solid/invalid-markup`), from the host's layout on the render facts' plans
    /// ([`Layout`]), computed once per mode on first use. `Unknown` ([`Unlaid`]) without a
    /// layout, without render facts, where the layout refuses the module otherwise, and for
    /// universal output.
    pub fn invalid_templates(&self, mode: Mode) -> Result<&'c [InvalidTemplate], Unlaid> {
        let index = match mode {
            Mode::Dom => 0,
            Mode::DomHydratable => 1,
            Mode::Ssr => 2,
            Mode::SsrHydratable => 3,
            Mode::Universal => return Err(Unlaid::NoTemplates),
        };
        let cells = &self.shared.templates;
        cells.by_mode[index]
            .get_or_init(|| {
                let layout = cells.layout.ok_or(Unlaid::NoLayout)?;
                let render = self.try_render().map_err(Unlaid::Unrendered)?;
                let closed = self.closed_for_parse();
                layout(
                    self.module,
                    self.facts,
                    render.plans(),
                    self.options,
                    mode,
                    &closed,
                )
                .map_err(|LayoutRefused| Unlaid::Refused)
            })
            .as_deref()
            .map_err(|unlaid| *unlaid)
    }
}

/// The attributes that decide how the HTML parser builds their element
/// (`solid_html::validate::decided_attributes`).
const DECIDING: [&str; 5] = ["type", "encoding", "color", "face", "size"];

impl CheckCx<'_, '_> {
    /// The spans of the native elements with a spread, every one of which is closed and writes
    /// none of the attributes that decide a parse (`type`, `encoding`, `color`, `face`, `size`:
    /// [`CheckCx::spreads_closed`], whose keys are plain attributes, never content, a `ref` or a
    /// handler, and whose evaluation runs no user code): the element is built from its tag as
    /// written, whatever the spread holds (review lane-a F4).
    pub(crate) fn closed_for_parse(&self) -> rustc_hash::FxHashSet<Span> {
        use oxc_ast::ast::{JSXAttributeItem, JSXElement};
        use oxc_ast_visit::{Visit, walk};
        struct Walk<'c, 'x, 'y> {
            cx: &'c CheckCx<'x, 'y>,
            found: rustc_hash::FxHashSet<Span>,
        }
        impl<'a> Visit<'a> for Walk<'_, '_, '_> {
            fn visit_jsx_element(&mut self, element: &JSXElement<'a>) {
                if element
                    .opening_element
                    .attributes
                    .iter()
                    .any(|item| matches!(item, JSXAttributeItem::SpreadAttribute(_)))
                    && self.cx.spreads_closed(element, &DECIDING)
                {
                    self.found.insert(element.span);
                }
                walk::walk_jsx_element(self, element);
            }
        }
        let mut walk = Walk {
            cx: self,
            found: rustc_hash::FxHashSet::default(),
        };
        walk.visit_program(&self.module.program);
        walk.found
    }
}

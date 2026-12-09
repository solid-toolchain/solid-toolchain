//! The JSX pass: lowers every JSX root to the output mode's code.
//!
//! Every decision was made before this pass runs: the plans (`solid_plan::build`) on the
//! untouched tree, and the emitter's layout, computed here in source order
//! ([`solid_plan::lay_out`]) with one shared `Names` and `Imports` before anything changes.
//! Only then are the roots built and spliced into the tree, each at its site (a nested root
//! when the expression holding it is moved into its parent's output), and the helper imports
//! and template declarations prepended.
//!
//! If the emitter refuses a module, nothing changes: the pass records why in
//! [`PassCx::unsupported`] (or reports the compile error) and returns.

use solid_emit_dom::{DomEmitter, DomOptions, DynamicOptions, UniversalOptions};
use solid_emit_ssr::SsrOptions;
use solid_semantic::Needs;
use solid_syntax::Module;

use crate::{Pass, PassCx};

mod dom;
mod ssr;

/// The output mode, with its options.
pub enum Generate<'o> {
    Dom(DomOptions<'o>),
    Ssr(SsrOptions<'o>),
    Universal(UniversalOptions<'o>),
    Dynamic(DynamicOptions<'o>),
}

pub struct Jsx<'o> {
    pub generate: Generate<'o>,
}

impl Jsx<'_> {
    /// The facts the JSX pass reads, whatever its mode.
    pub const NEEDS: Needs = Needs::JSX
        .union(Needs::STATIC_VALUES)
        .union(Needs::TAKEN_NAMES)
        .union(Needs::BUILTIN_SHADOWING)
        .union(Needs::SHOW)
        .union(Needs::PLANS);
}

impl Pass for Jsx<'_> {
    fn name(&self) -> &'static str {
        "jsx"
    }

    fn needs(&self) -> Needs {
        Self::NEEDS
    }

    fn run<'a>(&self, module: &mut Module<'a>, cx: &mut PassCx<'a, '_>) {
        match &self.generate {
            Generate::Dom(options) => dom::run(options, module, cx),
            Generate::Ssr(options) => ssr::run(options, module, cx),
            // Universal output shares the DOM's lowering and splicer.
            Generate::Universal(options) => {
                let shared = options.shared();
                dom::splice(&DomEmitter::universal(&shared), module, cx);
            }
            // Each element by its renderer, under the universal transform's walk.
            Generate::Dynamic(options) => {
                let emitter = DomEmitter::dynamic(&options.dom, options.module_name);
                dom::splice(&emitter, module, cx);
            }
        }
    }
}

/// Re-attaches each coverage pragma to the start of its run, which the `children` getter it
/// guards takes as its span (`solid_plan::Coverage`); a run no getter takes prints nowhere.
fn anchor_coverage_pragmas(module: &mut Module<'_>, plans: &solid_plan::Plans) {
    let anchors = &plans.coverage.anchors;
    if anchors.is_empty() {
        return;
    }
    for comment in module.program.comments.iter_mut() {
        if let Some(&anchor) = anchors.get(&comment.span.start) {
            comment.attached_to = anchor;
            comment.position = oxc_ast::ast::CommentPosition::Leading;
        }
    }
}

/// An internal error when an import would bind a local the module already spells: every helper
/// requested after [`solid_kernel::Imports::colliding_locals`] ran must have been in its list,
/// or the output would declare the name twice or capture the user's (issue #359).
fn unrenamed_helper(
    imports: &solid_kernel::Imports,
    is_taken: &dyn Fn(&str) -> bool,
) -> Option<solid_plan::Unsupported> {
    imports
        .sorted()
        .into_iter()
        .any(|import| solid_kernel::helper_local(&import.local, is_taken))
        .then(|| {
            solid_plan::Unsupported::internal(
                oxc_span::Span::default(),
                "a helper import whose local the module already spells",
            )
        })
}

/// Puts each `(index, before)` of `inserts` (ascending, one per index) before the statement at
/// `index`, rebuilding `statements` once; with nothing to insert, the list is left as it is.
fn insert_before<'a>(
    ast: &oxc_ast::builder::AstBuilder<'a>,
    statements: &mut oxc_allocator::Vec<'a, oxc_ast::ast::Statement<'a>>,
    inserts: Vec<(usize, Vec<oxc_ast::ast::Statement<'a>>)>,
) {
    if inserts.is_empty() {
        return;
    }
    let added: usize = inserts.iter().map(|(_, before)| before.len()).sum();
    let mut body = oxc_allocator::Vec::with_capacity_in(statements.len() + added, ast);
    let mut inserts = inserts.into_iter().peekable();
    for (index, statement) in statements.drain(..).enumerate() {
        if let Some((_, before)) = inserts.next_if(|(at, _)| *at == index) {
            body.extend(before);
        }
        body.push(statement);
    }
    debug_assert!(inserts.next().is_none(), "every insert has its statement");
    *statements = body;
}

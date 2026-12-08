//! Whether the module visibly replaces a built-in (`solid_semantic::intrinsics`, fact F4):
//! [`CheckCx::intrinsics`], and the keys the type layer may tell it (R4b, [`Shared::told`]).

use std::cell::OnceCell;

use rustc_hash::FxHashSet;
use solid_kernel::Span;
use solid_semantic::intrinsics::{Builtin, Intrinsics, TypedKey};

use crate::types::{Ask, Question, TypeScope};
use solid_syntax::Module;

use crate::{CheckCx, Shared};

pub(crate) type Cells = OnceCell<Intrinsics>;

impl CheckCx<'_, '_> {
    /// Which built-ins the module may replace or observe, and whether it reaches the global
    /// object or code from a string (`solid_semantic::intrinsics::Intrinsics`), computed on
    /// first use. A module deeper than [`MAX_PLANNED_DEPTH`](crate::depth::MAX_PLANNED_DEPTH)
    /// is not walked: nothing is intact
    /// ([`Intrinsics::unknown`](solid_semantic::intrinsics::Intrinsics::unknown)). In the run
    /// where the type layer is taken to tell the module's keys ([`Shared::told`]), the
    /// verdict where each is told.
    pub fn intrinsics(&self) -> &Intrinsics {
        self.shared.intrinsics.get_or_init(|| {
            if self.depth().is_err() {
                return Intrinsics::unknown();
            }
            Intrinsics::find(&self.module.program, &self.facts.scoping)
        })
    }

    /// Whether the module visibly replaces or observes no built-in at all: every F4 group
    /// [intact](Intrinsics::intact), so neither the global object reached nor code from a
    /// string. A fix that moves what the first render does from the element's creation into a
    /// computation (a local's read into an effect, a returned branch into `<Show>` or a
    /// fragment) changes which DOM methods and built-ins the runtime calls, and in what order,
    /// with no prop changing: a patch the module makes sees it (#350:
    /// `Element.prototype.setAttribute` sees `title` set after `data-a`,
    /// `Array.prototype.push` counts the calls the effect adds). Such fixes are withheld where
    /// this is `false`, by the fix-offer gate (`FixOutput`, `CheckCx::push`, #232 part A) for
    /// every rule whose fixes change the compiled output. Which built-ins Solid's runtime calls in the code a fix adds is not
    /// enumerated here: any group touched withholds them. A patch in another module is not
    /// seen (#350's part 2, the premise awaits a ruling).
    pub fn builtins_intact(&self) -> bool {
        let intrinsics = self.intrinsics();
        Builtin::ALL.iter().all(|&group| intrinsics.intact(group))
    }
}

/// The most keys a module's told verdict asks of the type layer (R4b, [`Shared::told`]).
pub(crate) const MAX_TOLD_KEYS: usize = 64;

/// The keys of a module the type layer may tell (R4b): the questions that tell them all, and
/// F4's verdict once they are.
pub(crate) struct Told {
    pub questions: Vec<Question>,
    pub intrinsics: Intrinsics,
}

impl Shared {
    /// R4b: where F4 leaves keys that TypeScript may tell ([`TypedKey`]), and telling them all
    /// changes its verdict, the questions that tell them, one per key ([`Ask::KeyNames`] at a
    /// binding's declaration, [`Ask::KeyNamesMember`] at a member's name,
    /// [`Ask::KeyNamesCalled`] at a callee's: gates, each yes only where the file is checked,
    /// TypeScript reports nothing in it, and a member's declaration is checked), and the
    /// verdict where each is told. Never where the file is unchecked, its pragmas TypeScript
    /// versions read apart, or a comment suppresses a TypeScript report (`@ts-ignore`,
    /// `@ts-expect-error`, `@ts-nocheck`, any case): a report TypeScript does not show may hide
    /// a value its type does not hold.
    ///
    /// `None`: no such key, a module too deep to walk, or a verdict the keys do not change.
    pub(crate) fn told(
        &self,
        module: &Module<'_>,
        scoping: &oxc_semantic::Scoping,
        options: &solid_semantic::AnalysisOptions<'_>,
    ) -> Option<Told> {
        let program = &module.program;
        if solid_semantic::pragmas::ambiguous(program)
            || !*self.depth.get_or_init(|| crate::depth::plannable(program))
        {
            return None;
        }
        let source = module.source();
        let suppressed = program.comments.iter().any(|comment| {
            let text = comment.span.source_text(source).to_ascii_lowercase();
            ["@ts-ignore", "@ts-expect-error", "@ts-nocheck"]
                .iter()
                .any(|pragma| text.contains(pragma))
        });
        if suppressed || self.type_scope(program, options) == TypeScope::Unchecked {
            return None;
        }
        let (found, keys) = Intrinsics::find_keys(program, scoping);
        // Each case the told run adds carries every key's question: past `MAX_TOLD_KEYS`, the
        // facts' verdict, so the questions stay linear in the module.
        if keys.is_empty() || keys.len() > MAX_TOLD_KEYS {
            return None;
        }
        let sites: FxHashSet<Span> = keys.iter().map(|key| key.site).collect();
        let intrinsics = Intrinsics::find_told(program, scoping, &sites);
        if intrinsics == found {
            return None;
        }
        let mut questions: Vec<Question> = keys
            .iter()
            .map(
                |&TypedKey {
                     token,
                     called,
                     declared,
                     ..
                 }| {
                    let ask = match (called, declared) {
                        (true, _) => Ask::KeyNamesCalled,
                        (false, true) => Ask::KeyNamesMember,
                        (false, false) => Ask::KeyNames,
                    };
                    Question::new(ask, token)
                },
            )
            .collect();
        questions.sort();
        questions.dedup();
        Some(Told {
            questions,
            intrinsics,
        })
    }

    /// Fresh slots for the same module, its F4 verdict taken as `intrinsics` (R4b's told
    /// run): every fact that reads it is computed again from it.
    pub(crate) fn assuming(&self, intrinsics: Intrinsics) -> Shared {
        let shared = match self.templates.layout() {
            Some(layout) => Shared::with_layout(layout),
            None => Shared::default(),
        };
        let _ = shared.intrinsics.set(intrinsics);
        shared
    }
}

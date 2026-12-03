//! What the module's comments mean (FACTS2 K, `solid_syntax::comments`): [`CheckCx::comments`]
//! and [`CheckCx::comment_meaning`]; the edits built on them are [`crate::fix`].
//!
//! No cell here: the table is the module's own slot (`Module::comment_table`), filled once per
//! document on first use and shared with the compile's readers of the same comments
//! (`requireImportSource`, the refresh pass), which run before any check and hold no
//! [`CheckCx`]. A second table in [`super::Shared`] would be the re-derivation the README
//! forbids.
//!
//! Confident core: `Meaning::None` only when no comment starts inside the span; a comment no
//! known reader takes is plain unless its text opens with `@` or `#` (then `ANNOTATION`,
//! meaningful). A static marker configured to something else is not known to the table: a rule
//! that cares reads `AnalysisOptions::static_marker` beside it.

use oxc_span::Span;
use solid_syntax::comments::{Comments, Meaning};

use crate::CheckCx;

impl CheckCx<'_, '_> {
    /// The module's comments with what each means, built once per document.
    pub fn comments(&self) -> Comments<'_> {
        self.module.comment_table()
    }

    /// What the comments starting inside `span` mean (O(log n)).
    pub fn comment_meaning(&self, span: Span) -> Meaning {
        self.comments().meaning(span)
    }
}

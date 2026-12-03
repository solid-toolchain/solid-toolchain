//! The `<Show>` lowering as a production build computes it (`solid_semantic::show`):
//! [`CheckCx::show_lowering`].
//!
//! Question: does `lowerShow` rewrite this `<Show>`, and would it once an attribute is removed
//! (`ShowFacts::lowered_without`)? Answered as if `lowerShow` were on, its production default:
//! the same source builds both ways, so an edit is safe only where the verdict holds with it on.
//! Computed once per document, on first use; a host that lowers already built these facts with
//! its own options (`Facts::lowered_show`), and they are read from there.

use std::cell::OnceCell;

use solid_semantic::ShowFacts;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Result<ShowFacts, Unlowered>>;

/// Why [`CheckCx::show_lowering`] answers nothing for the module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unlowered {
    /// The analysis options carry no runtime module (`lower_show` unset: the host does not
    /// lower, or does not say from which module), and the module imports a name whose import
    /// from that module would change a verdict (`ShowFacts::RUNTIME_NAMES`: `Show`, the
    /// primitives a lowered callback reads through) from a module other than `solid-js` and
    /// `@solidjs/web`: it may be the configured one.
    UnknownRuntime,
}

impl CheckCx<'_, '_> {
    /// The module's `<Show>` lowering as if `lowerShow` were on ([`solid_semantic::ShowFacts`]),
    /// with the analysis options' runtime module when they carry it, `@solidjs/web` (the
    /// default `moduleName`) otherwise, unless that may be wrong ([`Unlowered`]). One walk of
    /// the module, on first use; reused from the analysis when the host lowers.
    pub fn show_lowering(&self) -> Result<&ShowFacts, Unlowered> {
        if let Some(show) = self.facts.lowered_show(self.options) {
            return Ok(show);
        }
        self.shared
            .show
            .get_or_init(|| {
                let module_name = match self.options.lower_show {
                    Some(module_name) => module_name,
                    None => {
                        let unknown_runtime = self.imports().iter().any(|(_, import)| {
                            ShowFacts::RUNTIME_NAMES.contains(&import.imported.as_str())
                                && !ShowFacts::SOLID_SOURCES.contains(&&*import.source)
                        });
                        if unknown_runtime {
                            return Err(Unlowered::UnknownRuntime);
                        }
                        ShowFacts::SOLID_SOURCES[1]
                    }
                };
                Ok(ShowFacts::as_if_lowered(
                    self.module,
                    &self.facts.scoping,
                    module_name,
                    self.options.built_ins,
                    self.options.static_marker,
                ))
            })
            .as_ref()
            .map_err(|why| *why)
    }
}

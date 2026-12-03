//! Whether the module leaves the standard prototypes alone: [`CheckCx::standard_prototypes`].
//!
//! Question: may this module define a property on `Object.prototype`, which every options and
//! props object inherits from? A fact that says "this property is absent" (an option left out
//! reads as its default, `solid_semantic::defaults`) rests on the realm's built-ins being
//! intact, as the call graph and the constants do. No module can prove that of its program
//! (another module, a script of the page), so it stays a premise; this slot is the evidence
//! against it that the module itself holds.
//!
//! Answered from the source text, once per run on first use: any mention of `prototype`,
//! `Prototype` (`getPrototypeOf`, `setPrototypeOf`) or `__proto__`, in code, a string or a
//! comment, is [`Extended::Named`]. Coarser than the tree on purpose: a computed
//! `Object["prototype"]` and `Reflect.getPrototypeOf({})` are caught, and a rule that asks is
//! silent where a comment says the word. A name built at run time (`"proto" + "type"`) or
//! spelled with an escape is not caught: the premise covers it.

use std::cell::OnceCell;

use crate::CheckCx;

pub(crate) type Cells = OnceCell<Result<(), Extended>>;

/// Why [`CheckCx::standard_prototypes`] does not hold for the module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extended {
    /// The source names a prototype (`prototype`, `getPrototypeOf`, `setPrototypeOf`,
    /// `__proto__`): it may define a property every object inherits.
    Named,
}

impl CheckCx<'_, '_> {
    /// Whether nothing in the module names a prototype (the module documentation): `Ok` is the
    /// premise with no evidence against it, never a proof. Three linear searches of the source,
    /// once per run.
    pub fn standard_prototypes(&self) -> Result<(), Extended> {
        *self.shared.prototypes.get_or_init(|| {
            let source = self.module.source();
            if ["prototype", "Prototype", "__proto__"]
                .iter()
                .any(|name| source.contains(name))
            {
                Err(Extended::Named)
            } else {
                Ok(())
            }
        })
    }
}

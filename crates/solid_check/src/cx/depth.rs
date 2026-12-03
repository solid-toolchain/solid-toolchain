//! The depth gate of the module-wide facts ([`CheckCx::depth`]): whether the module is shallow
//! enough for the walks behind [`CheckCx::render`], [`CheckCx::values`] and [`CheckCx::calls`],
//! measured once per module on first use, and the reason those facts give when it is not.

use std::cell::OnceCell;

use crate::CheckCx;
use crate::depth::{MAX_PLANNED_DEPTH, plannable};

/// Whether the module is at most [`MAX_PLANNED_DEPTH`] deep, walked once.
pub(crate) type Cells = OnceCell<bool>;

/// Why [`CheckCx::render`], [`CheckCx::values`] and [`CheckCx::calls`] answer nothing for a
/// module: its tree nests deeper than `limit` oxc AST nodes ([`MAX_PLANNED_DEPTH`]), and the
/// walks behind them recurse on it. The render facts are `None`
/// ([`Unrendered::TooDeep`](crate::Unrendered)), the constants and the call graph are opaque
/// (every answer `Unknown`, every function escaping).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooDeep {
    pub limit: usize,
}

impl CheckCx<'_, '_> {
    /// `Err` when the module nests deeper than [`MAX_PLANNED_DEPTH`]: the render facts, the
    /// constants and the call graph then answer nothing, whoever asks and from where, and this
    /// is their reason. Measured once per module, on first use, by a walk that stops descending
    /// past the depth: asking costs no more stack than planning a module the gate lets through,
    /// however deep the module or the place the check asks from, and a linear walk at most once.
    pub fn depth(&self) -> Result<(), TooDeep> {
        let within = *self
            .shared
            .depth
            .get_or_init(|| plannable(&self.module.program));
        if within {
            Ok(())
        } else {
            Err(TooDeep {
                limit: MAX_PLANNED_DEPTH,
            })
        }
    }
}

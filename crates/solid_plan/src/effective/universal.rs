//! The universal transform's attribute planning, shared with the render facts: every attribute
//! of a native element is a prop of its renderer, in source order (no dedupe, no special case),
//! set when the element is created or, when it reads something reactive, in the root's effect.

use crate::AttrSlot;

/// Whether the universal transform sets `slot` in the root's effect (`setProp` on change) rather
/// than when the element is created; `effect` is whether the effect wrapper is on.
pub fn in_effect(slot: &AttrSlot, effect: bool) -> bool {
    effect
        && match slot {
            AttrSlot::Write {
                dynamic, marked, ..
            } => *dynamic && !*marked,
            AttrSlot::Event { dynamic, .. } => *dynamic,
            AttrSlot::Inline { .. } | AttrSlot::Ref(_) | AttrSlot::Children(_) => false,
        }
}

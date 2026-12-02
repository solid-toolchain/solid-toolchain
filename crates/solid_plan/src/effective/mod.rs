//! Render facts: what each native element really writes, per output mode.
//!
//! The emitters' per-mode attribute normalization lives here ([`dom`], [`ssr`], [`universal`]):
//! each emitter lays an element out from it, and [`effective`] reads the same functions, so the
//! fact and the output cannot differ.

pub mod dom;
pub mod ssr;
pub mod universal;

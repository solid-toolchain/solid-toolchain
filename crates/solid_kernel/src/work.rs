//! The work counter: units of work the facts, the passes and the checks do on the current thread
//! (a node a walk enters, an item a scan looks at), counted by hand. Exact and
//! platform-independent.
//!
//! The scaling gate (`crates/solid_scaling`, FACTS2 Z) no longer depends on these hooks to see a
//! loop: its per-PR meter is LLVM's coverage counters over the whole graph, which count every
//! loop iteration and call of compiled code we build. The hooks stay for two jobs the counters
//! cannot do:
//!
//! - **a scan inside the standard library** (`slice::contains`, a lookup without a closure):
//!   std comes prebuilt, without counters, so such a scan is charged here with [`add`]
//!   (`add(read.len())` beside a `read.contains(..)`), and the gate's counter meter adds these
//!   units to its sum;
//! - **a fact's own linearity test** (`solid_check`'s `tests/support/scaling.rs`,
//!   `assert_linear`), which runs in an ordinary `cargo test`, without the coverage build: there
//!   every walk counts its nodes in `enter_node` ([`tick`]).
//!
//! Off unless the `count-work` feature is on (or in this crate's own unit tests): [`tick`] and
//! [`add`] are then empty and inlined away, so a release build pays nothing.

#[cfg(any(test, feature = "count-work"))]
thread_local! {
    static COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// One unit of work.
#[inline(always)]
pub fn tick() {
    add(1);
}

/// `units` units of work (a scan that looked at `units` items).
#[inline(always)]
pub fn add(units: usize) {
    #[cfg(any(test, feature = "count-work"))]
    COUNT.with(|count| count.set(count.get() + units as u64));
    #[cfg(not(any(test, feature = "count-work")))]
    let _ = units;
}

/// Whether this build counts (the `count-work` feature).
pub const COUNTS: bool = cfg!(any(test, feature = "count-work"));

/// The units counted on this thread so far (0 without the feature).
pub fn count() -> u64 {
    #[cfg(any(test, feature = "count-work"))]
    return COUNT.with(std::cell::Cell::get);
    #[cfg(not(any(test, feature = "count-work")))]
    0
}

/// The units `run` counts on this thread, and its result.
pub fn counted<T>(run: impl FnOnce() -> T) -> (u64, T) {
    let before = count();
    let result = run();
    (count() - before, result)
}

/// Whether the scaling gate's regression test turned on the deliberate super-linear mutant
/// `name` (`SOLID_SCALING_MUTANT=<name>`; `crates/solid_scaling/tests/mutants.rs`). Only in the
/// counter meter's build (`--cfg solid_scaling`, set by `crates/solid_scaling/coverage/cargo`):
/// no other build has the mutants or this function.
#[cfg(solid_scaling)]
pub fn mutant(name: &str) -> bool {
    static MUTANT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    MUTANT
        .get_or_init(|| std::env::var("SOLID_SCALING_MUTANT").ok())
        .as_deref()
        == Some(name)
}

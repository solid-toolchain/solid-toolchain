//! The work counter (FACTS2 Z, the scaling gate): a count of the units of work the facts, the
//! passes and the checks do on the current thread (a node a walk enters, an item a scan looks
//! at), for `solid_scaling`'s gate, which asserts that the count grows linearly in the module's
//! size. Exact and platform-independent, unlike a timer: the same module counts the same on every
//! machine and every run.
//!
//! Off unless the `count-work` feature is on: [`tick`] and [`add`] are then empty and inlined
//! away, so a release build pays nothing. A dev harness (`solid_scaling`) turns it on.
//!
//! Where to count: every `oxc_ast_visit` walk counts the nodes it enters (its `enter_node`: a
//! new walk adds `solid_kernel::work::tick()` there); a loop over something that grows with the
//! module (a scan of siblings, of attributes, of a table) counts what it looks at
//! (`solid_kernel::work::add`). A walk or a scan that counts nothing is invisible to the counter;
//! the instruction counts of the CI job see it.

#[cfg(feature = "count-work")]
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
    #[cfg(feature = "count-work")]
    COUNT.with(|count| count.set(count.get() + units as u64));
    #[cfg(not(feature = "count-work"))]
    let _ = units;
}

/// Whether this build counts (the `count-work` feature).
pub const COUNTS: bool = cfg!(feature = "count-work");

/// The units counted on this thread so far (0 without the feature).
pub fn count() -> u64 {
    #[cfg(feature = "count-work")]
    return COUNT.with(std::cell::Cell::get);
    #[cfg(not(feature = "count-work"))]
    0
}

/// The units `run` counts on this thread, and its result.
pub fn counted<T>(run: impl FnOnce() -> T) -> (u64, T) {
    let before = count();
    let result = run();
    (count() - before, result)
}

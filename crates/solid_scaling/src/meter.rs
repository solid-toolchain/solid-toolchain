//! The exact meters' counters ([`crate::Meter::Counters`], [`crate::Meter::Allocations`]), in the
//! counter meter's build only (`coverage/cargo`: every crate of the graph built with
//! `-Cinstrument-coverage --cfg solid_scaling`). In any other build [`BUILT`] is false and
//! [`counted`] counts nothing: the instruction meter runs the plain build.
//!
//! - **counters**: the sum of LLVM's coverage counters, plus `solid_kernel::work`'s units.
//!   `-Cinstrument-coverage` puts counters on the code's regions as rustc lowers it, enough that
//!   every region's count follows: each iteration of a loop, each call of a function or a closure
//!   adds at least one, in our crates and in every dependency (oxc's lexer counts per byte, so a
//!   cost per character shows). Nothing is instrumented by hand, so a new scan counts the day it
//!   is written. Not counted: the standard library, which comes prebuilt (a closure-free scan,
//!   `slice::contains`, `str::find`, memcpy, memmove). The few such scans the gate knows of are
//!   charged by hand with `solid_kernel::work::add`, which this sum includes; the rest is the
//!   instruction gate's. The counters are the process's, not a thread's, so a process measures
//!   one case at a time (`solid-scaling work` shards the cases over processes).
//! - **allocations**: the number of allocations and reallocations of the global allocator on
//!   the measuring thread, so a copy that grows with the module (a list of strings cloned per
//!   item) shows though no loop of ours runs. Not the bytes: oxc's arena grows by doubling
//!   chunks, which makes the bytes requested a step function of the size.

/// The exact meters' counts of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub counters: u64,
    pub allocations: u64,
}

/// Whether this build counts (the counter meter's build: `coverage/cargo`).
pub const BUILT: bool = cfg!(solid_scaling);

/// What `run` counts, and its result.
pub fn counted<T>(run: impl FnOnce() -> T) -> (Counts, T) {
    let before = now();
    let result = run();
    let after = now();
    (
        Counts {
            counters: after.counters - before.counters,
            allocations: after.allocations - before.allocations,
        },
        result,
    )
}

fn now() -> Counts {
    Counts {
        counters: coverage::total() + solid_kernel::work::count(),
        allocations: allocations::count(),
    }
}

/// Points the coverage runtime's profile, which it writes at exit, at nothing (the counters are
/// read in the process; a `.profraw` per run would only litter the working directory).
pub fn quiet() {
    coverage::quiet();
}

#[cfg(solid_scaling)]
mod coverage {
    unsafe extern "C" {
        fn __llvm_profile_begin_counters() -> *const u64;
        fn __llvm_profile_end_counters() -> *const u64;
        fn __llvm_profile_set_filename(name: *const std::ffi::c_char);
    }

    /// The sum of every coverage counter of the process.
    pub fn total() -> u64 {
        // SAFETY: the profile runtime's counters section, `[begin, end)`, of 8-byte counters
        // (rustc's coverage counters); this build's other threads are idle while a case runs.
        unsafe {
            let begin = __llvm_profile_begin_counters();
            let end = __llvm_profile_end_counters();
            let len = usize::try_from(end.offset_from(begin)).expect("the counters' section");
            std::slice::from_raw_parts(begin, len)
                .iter()
                .copied()
                .fold(0u64, u64::wrapping_add)
        }
    }

    pub fn quiet() {
        let null = if cfg!(windows) { c"NUL" } else { c"/dev/null" };
        // SAFETY: a NUL-terminated name that lives for the program.
        unsafe { __llvm_profile_set_filename(null.as_ptr()) };
    }
}

#[cfg(not(solid_scaling))]
mod coverage {
    pub fn total() -> u64 {
        0
    }

    pub fn quiet() {}
}

#[cfg(solid_scaling)]
mod allocations {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static COUNT: Cell<u64> = const { Cell::new(0) };
    }

    fn add() {
        // `try_with`: an allocation during the thread's teardown, after the slot is gone.
        let _ = COUNT.try_with(|count| count.set(count.get() + 1));
    }

    pub fn count() -> u64 {
        COUNT.with(Cell::get)
    }

    struct Counting;

    // SAFETY: every call forwards to the system allocator with the same arguments.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            add();
            // SAFETY: the caller's contract.
            unsafe { System.alloc(layout) }
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            add();
            // SAFETY: the caller's contract.
            unsafe { System.alloc_zeroed(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: the caller's contract.
            unsafe { System.dealloc(ptr, layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            add();
            // SAFETY: the caller's contract.
            unsafe { System.realloc(ptr, layout, new_size) }
        }
    }

    #[global_allocator]
    static COUNTING: Counting = Counting;
}

/// The plain build's allocator (the instruction meter's): the system's, or the bump allocator
/// once a measuring child switched it on ([`crate::bump`]). Not in the counter meter's build,
/// whose allocator above stays as it is: a branch of ours per allocation would add to the
/// coverage counters of every case.
#[cfg(not(solid_scaling))]
mod allocations {
    use std::alloc::{GlobalAlloc, Layout, System};

    pub fn count() -> u64 {
        0
    }

    struct Global;

    // SAFETY: every call forwards, with the same arguments, to the system allocator, or (once
    // switched on, for the rest of the process) to the bump allocator, which never frees: so
    // the system allocator never sees a pointer the bump allocator handed out.
    unsafe impl GlobalAlloc for Global {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            if crate::bump::on() {
                return crate::bump::alloc(layout);
            }
            // SAFETY: the caller's contract.
            unsafe { System.alloc(layout) }
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            if crate::bump::on() {
                // Zeroed: the bump allocator's memory is never reused.
                return crate::bump::alloc(layout);
            }
            // SAFETY: the caller's contract.
            unsafe { System.alloc_zeroed(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            if crate::bump::on() {
                return;
            }
            // SAFETY: the caller's contract.
            unsafe { System.dealloc(ptr, layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            if crate::bump::on() {
                // SAFETY: the caller's contract.
                return unsafe { crate::bump::realloc(ptr, layout, new_size) };
            }
            // SAFETY: the caller's contract.
            unsafe { System.realloc(ptr, layout, new_size) }
        }
    }

    #[global_allocator]
    static GLOBAL: Global = Global;
}

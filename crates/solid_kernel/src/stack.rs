//! A stack sized for the module a call works on (issue #54): the parser (oxc's), the semantic
//! builder (oxc's), the facts, the planner and the emitters all recurse on the syntax tree, so
//! the stack a module needs grows with its nesting, and its nesting is at most its length. A
//! module nested deeper than the calling thread's stack allows aborted the process (a stack
//! overflow is not a panic): `solid-check` at about 3.6k nested functions on an 8 MB thread,
//! `transform` on Node's main thread at about 4k nested elements (in the planner) or nested
//! functions (in oxc's parser).
//!
//! [`for_source`] runs a call on the current stack when what is left of it covers the module's
//! worst case ([`needed`]), and otherwise on a stack of that size allocated for the call (on the
//! same thread: `stacker`, an `mmap` reserved and released per call, its pages committed only as
//! used). No thread is spawned; a call that fits runs as before.

/// The stack every call may use besides the module's nesting: the host's own frames, a small
/// module's walks.
pub const BASE: usize = 1 << 20;

/// The stack one byte of source may need, at most. Measured on 37 nesting shapes (every
/// construct that nests: brackets, prefix operators, chains, statements, JSX, types, classes),
/// through the whole check and the whole compile, in a release build: the densest is nested
/// type arguments (`A<A<…>>`), 544 bytes of stack per byte of source, then nested arrays (441)
/// and template literals (384). 1 KiB is about twice that. A debug build's frames are several
/// times larger.
pub const PER_BYTE: usize = if cfg!(debug_assertions) {
    8 << 10
} else {
    1 << 10
};

/// The most stack a call is given: 1 GiB of reserved address space, enough for every module up
/// to 1 MiB of source in a release build whatever it nests (a larger module gets this much: the
/// nesting of a real module that large is far below it). Pages are committed only as touched.
pub const MAX: usize = 1 << 30;

/// The stack a call working on `source` may need: [`BASE`] plus [`PER_BYTE`] per byte, at most
/// [`MAX`].
pub fn needed(source: &str) -> usize {
    BASE.saturating_add(source.len().saturating_mul(PER_BYTE))
        .min(MAX)
}

/// Runs `work` (a call that parses, analyzes, checks or compiles `source`) on a stack of at
/// least [`needed`]`(source)`: the current one when enough of it is left, a new one otherwise.
/// A panic in `work` unwinds to the caller as usual.
#[inline]
pub fn for_source<R>(source: &str, work: impl FnOnce() -> R) -> R {
    with(needed(source), work)
}

/// Runs `work` on a stack with at least `size` bytes left.
#[inline]
pub fn with<R>(size: usize, work: impl FnOnce() -> R) -> R {
    #[cfg(not(target_family = "wasm"))]
    {
        stacker::maybe_grow(size, size, work)
    }
    #[cfg(target_family = "wasm")]
    {
        let _ = size;
        work()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needed_grows_with_the_source_up_to_the_cap() {
        assert_eq!(needed(""), BASE);
        assert_eq!(needed("abc"), BASE + 3 * PER_BYTE);
        assert_eq!(needed(&"x".repeat(MAX / PER_BYTE + 1)), MAX);
    }

    /// A recursion that overflows the thread's stack survives when sized for.
    #[test]
    fn a_recursion_deeper_than_the_thread_survives() {
        #[inline(never)]
        fn deep(n: usize) -> usize {
            let frame = std::hint::black_box([n; 64]);
            if n == 0 {
                0
            } else {
                deep(n - 1) + frame[n % 64] % 2
            }
        }
        // About 512 bytes a level: 64k levels need about 32 MiB, on a 256 KiB thread.
        let levels = 64 << 10;
        let result = std::thread::Builder::new()
            .stack_size(256 << 10)
            .spawn(move || with(levels * 1024, || deep(levels)))
            .unwrap()
            .join()
            .unwrap();
        assert!(result > 0);
    }

    #[test]
    fn a_panic_unwinds_to_the_caller() {
        let caught = std::panic::catch_unwind(|| with(64 << 20, || panic!("inside")));
        assert!(caught.is_err());
    }
}

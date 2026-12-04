//! The instruction meter's allocator: a bump allocator that never frees, switched on by the
//! measuring children (`instructions-run`, `corpus-run`, `run`) before their first measured
//! run, so callgrind counts our code's work and not glibc malloc's state.
//!
//! Under glibc's malloc a case's count holds allocator work that does not grow with n but moves
//! by thousands of instructions with the heap state the work before it left (`malloc_consolidate`
//! and `unlink_chunk` folding free chunks, `_int_malloc` searching the bins): it moved
//! `check siblings/mapped-filter-chain@const` between 2.0 and 2.3 and
//! `check siblings/solid-reexports@nocheck` between 1.9 and 2.2 on unrelated pull requests
//! (#101). Here an allocation is a pointer bump (a few instructions, whatever came before) and a
//! free does nothing, so no step of the allocator depends on the heap's history. What the meter
//! still sees: our code's loops, the standard library's (`slice::contains`), and every byte
//! copied (memcpy, a `realloc` that moves: the copy is ours, not the allocator's). The number of
//! allocations is the allocation meter's.
//!
//! The plain build's global allocator only ([`crate::meter`]): the counter meter's build keeps its
//! counting allocator on the system's, unchanged, since a branch of ours per allocation would add
//! to every case's coverage counters; there, switching on changes nothing.
//!
//! Memory is never reused once it is on: a measuring child allocates what its runs allocate in
//! all (the corpus child, every file of the sample three times, about a gigabyte under the
//! `check` workload). The chunks come from the system allocator, 64 MiB at a time (above glibc's
//! mmap threshold, so each is its own mapping, zeroed, at a cost that does not depend on the
//! heap); an allocation larger than a quarter of a chunk gets a chunk of its own.
//!
//! Off, every call goes to the system allocator: the parent processes and the tests never
//! switch it on. Once on it stays on, so nothing it handed out ever reaches
//! the system allocator's `free`; what the system allocator handed out before is leaked when
//! freed after.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, Ordering};

/// The size of a chunk.
const CHUNK: usize = 64 << 20;

/// The largest allocation served from a shared chunk; larger ones get a chunk of their own.
const LARGEST: usize = CHUNK / 4;

static ON: AtomicBool = AtomicBool::new(false);

/// Switches the bump allocator on, for the rest of the process.
pub fn switch_on() {
    ON.store(true, Ordering::SeqCst);
}

/// Whether the bump allocator is on.
#[inline]
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The current chunk: the next free byte and the chunk's end (0 and 0 before the first).
struct Cursor {
    next: usize,
    end: usize,
}

/// A spin lock around the cursor (a measuring child allocates from its main thread; the lock
/// makes the allocator sound if another thread allocates, at one uncontended exchange a call).
struct Bump {
    locked: AtomicBool,
    cursor: UnsafeCell<Cursor>,
}

// SAFETY: `cursor` is only touched while `locked` is held.
unsafe impl Sync for Bump {}

static BUMP: Bump = Bump {
    locked: AtomicBool::new(false),
    cursor: UnsafeCell::new(Cursor { next: 0, end: 0 }),
};

impl Bump {
    fn with<T>(&self, f: impl FnOnce(&mut Cursor) -> T) -> T {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            std::hint::spin_loop();
        }
        // SAFETY: the lock is held.
        let result = f(unsafe { &mut *self.cursor.get() });
        self.locked.store(false, Ordering::Release);
        result
    }
}

/// A fresh zeroed chunk of at least `size` bytes aligned to `align`, from the system allocator,
/// never freed (null when the system has no more).
fn chunk(size: usize, align: usize) -> *mut u8 {
    match Layout::from_size_align(size.max(CHUNK), align.max(16)) {
        // SAFETY: the layout's size is nonzero.
        Ok(layout) => unsafe { System.alloc_zeroed(layout) },
        Err(_) => std::ptr::null_mut(),
    }
}

/// `layout`'s bytes, zeroed: the bump's memory is never reused, and every chunk comes zeroed.
pub fn alloc(layout: Layout) -> *mut u8 {
    if layout.size() > LARGEST {
        return chunk(layout.size(), layout.align());
    }
    BUMP.with(|cursor| {
        let start = cursor.next.next_multiple_of(layout.align());
        if cursor.end != 0 && start + layout.size() <= cursor.end {
            cursor.next = start + layout.size();
            return start as *mut u8;
        }
        let fresh = chunk(CHUNK, 16);
        if fresh.is_null() {
            return fresh;
        }
        let start = (fresh as usize).next_multiple_of(layout.align());
        cursor.next = start + layout.size();
        cursor.end = fresh as usize + CHUNK;
        start as *mut u8
    })
}

/// `ptr` (`layout`'s) resized to `new_size`: a shrink keeps it where it is; a growth is in place
/// when it is the chunk's last allocation and the chunk has the room, else a new allocation with
/// the old bytes copied (the old one is not freed).
///
/// # Safety
///
/// `GlobalAlloc::realloc`'s contract: `ptr` holds `layout.size()` readable bytes.
pub unsafe fn realloc(ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    if new_size <= layout.size() {
        return ptr;
    }
    let at = ptr as usize;
    let in_place = new_size <= LARGEST
        && BUMP.with(|cursor| {
            let grows =
                cursor.end != 0 && at + layout.size() == cursor.next && at + new_size <= cursor.end;
            if grows {
                cursor.next = at + new_size;
            }
            grows
        });
    if in_place {
        return ptr;
    }
    // SAFETY: `Layout::from_size_align` holds for the caller's `new_size` and `layout.align()`
    // (`GlobalAlloc::realloc`'s contract).
    let fresh = alloc(unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) });
    if !fresh.is_null() {
        // SAFETY: both hold at least the old bytes, and they do not overlap (`fresh` is new).
        unsafe { std::ptr::copy_nonoverlapping(ptr, fresh, layout.size()) };
    }
    fresh
}

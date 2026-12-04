//! The instruction meter's allocator (src/bump.rs): switched on, it serves every allocation of
//! this test binary (its own process, like a measuring child), zeroed, aligned, and keeps the
//! bytes across a reallocation, in place or moved.

use std::alloc::Layout;
use std::collections::HashMap;

#[test]
fn the_bump_allocator_serves_the_process_once_on() {
    // Allocated by the system allocator, freed after the switch: leaked, never handed back.
    let before: Vec<String> = (0..100).map(|item| format!("item {item}")).collect();
    solid_scaling::bump::switch_on();
    assert!(solid_scaling::bump::on());
    drop(before);

    // Zeroed and aligned, at every alignment and size, a chunk's own included.
    for align in [1, 2, 8, 16, 64, 4096] {
        for size in [1, 3, 24, 1000, 20 << 20] {
            let layout = Layout::from_size_align(size, align).unwrap();
            let ptr = solid_scaling::bump::alloc(layout);
            assert!(!ptr.is_null());
            assert_eq!(ptr as usize % align, 0, "{size} bytes aligned to {align}");
            // SAFETY: `alloc` returned `size` bytes.
            let bytes = unsafe { std::slice::from_raw_parts(ptr, size) };
            assert!(bytes.iter().all(|byte| *byte == 0), "{size} bytes zeroed");
        }
    }

    // A reallocation keeps the bytes: in place (the last allocation), moved (not the last), and
    // shrunk.
    let layout = Layout::from_size_align(16, 8).unwrap();
    let first = solid_scaling::bump::alloc(layout);
    // SAFETY: 16 bytes.
    unsafe { std::ptr::write_bytes(first, 7, 16) };
    // SAFETY: `first` holds 16 bytes of `layout`.
    let grown = unsafe { solid_scaling::bump::realloc(first, layout, 64) };
    assert_eq!(grown, first, "the last allocation grows in place");
    let _other = solid_scaling::bump::alloc(layout);
    let wider = Layout::from_size_align(64, 8).unwrap();
    // SAFETY: `grown` holds 64 bytes.
    let moved = unsafe { solid_scaling::bump::realloc(grown, wider, 256) };
    assert_ne!(moved, grown, "not the last allocation: moved");
    // SAFETY: `moved` holds 256 bytes, the first 64 copied.
    let bytes = unsafe { std::slice::from_raw_parts(moved, 256) };
    assert!(bytes[..16].iter().all(|byte| *byte == 7));
    assert!(bytes[16..].iter().all(|byte| *byte == 0));
    let big = Layout::from_size_align(256, 8).unwrap();
    // SAFETY: `moved` holds 256 bytes.
    assert_eq!(
        unsafe { solid_scaling::bump::realloc(moved, big, 8) },
        moved
    );

    // Through the global allocator: what a workload does.
    let mut table: HashMap<String, Vec<u32>> = HashMap::new();
    for item in 0..10_000u32 {
        table
            .entry(format!("k{}", item % 97))
            .or_default()
            .push(item);
    }
    assert_eq!(table.len(), 97);
    assert_eq!(table.values().map(Vec::len).sum::<usize>(), 10_000);
    let text: String = (0..100_000)
        .map(|item| char::from(b'a' + (item % 26) as u8))
        .collect();
    assert_eq!(text.len(), 100_000);
    assert!(text.starts_with("abc"));
    let zeroed = vec![0u64; 1 << 22];
    assert!(zeroed.iter().all(|word| *word == 0));
}

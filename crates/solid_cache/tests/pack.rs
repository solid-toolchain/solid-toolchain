//! The pack: entries survive a flush and a reopen; corrupt, truncated and other-version packs
//! read as empty and are replaced; a flush merges what another writer flushed meanwhile; the
//! size bound evicts the least recently used; concurrent writers never leave a pack that does
//! not read, and every entry read is one that was written under its key; a cache directory it
//! creates is tagged a cache.

use std::path::PathBuf;
use std::sync::Arc;

use solid_cache::{DiskCache, pack_path};
use solid_project::cache::Store;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("solid-cache-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn value(key: u128, size: usize) -> Vec<u8> {
    (0..size)
        .map(|i| (key as usize).wrapping_mul(31).wrapping_add(i) as u8)
        .collect()
}

#[test]
fn entries_survive_a_flush_and_a_reopen() {
    let dir = scratch("reopen");
    let path = dir.join("p.pack");
    let cache = DiskCache::open(&path, 1 << 20);
    assert!(cache.is_empty());
    for key in 0..100u128 {
        cache.put(key, value(key, 50));
    }
    // Added entries answer before the flush too.
    assert_eq!(cache.get(7), Some(value(7, 50)));
    let flushed = cache.flush().unwrap();
    assert!(flushed.written);
    assert_eq!(flushed.entries, 100);
    let again = DiskCache::open(&path, 1 << 20);
    assert_eq!(again.len(), 100);
    for key in 0..100u128 {
        assert_eq!(again.get(key), Some(value(key, 50)));
    }
    assert_eq!(again.get(1000), None);
    // Nothing added, every read recent: not written again.
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    assert!(!again.flush().unwrap().written);
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        modified
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_truncated_and_other_packs_read_as_empty() {
    let dir = scratch("corrupt");
    let path = dir.join("p.pack");
    let cache = DiskCache::open(&path, 1 << 20);
    for key in 0..20u128 {
        cache.put(key, value(key, 30));
    }
    cache.flush().unwrap();
    let good = std::fs::read(&path).unwrap();
    let mut damaged: Vec<Vec<u8>> = vec![
        Vec::new(),
        b"not a pack".to_vec(),
        good[..good.len() / 2].to_vec(),
        good[..good.len() - 1].to_vec(),
        [good.clone(), vec![0]].concat(),
    ];
    for at in [0, 17, 20, 30, good.len() / 2, good.len() - 1] {
        let mut flipped = good.clone();
        flipped[at] ^= 0x10;
        damaged.push(flipped);
    }
    // Another layout version, with a valid checksum.
    let mut other = good[..good.len() - 8].to_vec();
    other[16] = 99;
    let checksum = xxhash_rust_free_checksum(&other);
    other.extend_from_slice(&checksum.to_le_bytes());
    damaged.push(other);
    for bytes in damaged {
        std::fs::write(&path, &bytes).unwrap();
        let cache = DiskCache::open(&path, 1 << 20);
        assert!(cache.is_empty());
        assert_eq!(cache.get(3), None);
        // The next flush replaces it with a pack that reads.
        cache.put(5, value(5, 10));
        cache.flush().unwrap();
        let reopened = DiskCache::open(&path, 1 << 20);
        assert_eq!(reopened.len(), 1);
        assert_eq!(reopened.get(5), Some(value(5, 10)));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The pack's checksum (xxh3-64 of everything before it), computed the way the crate does.
fn xxhash_rust_free_checksum(bytes: &[u8]) -> u64 {
    xxhash_rust::xxh3::xxh3_64(bytes)
}

#[test]
fn a_flush_merges_another_writers_entries() {
    let dir = scratch("merge");
    let path = dir.join("p.pack");
    let first = DiskCache::open(&path, 1 << 20);
    let second = DiskCache::open(&path, 1 << 20);
    first.put(1, value(1, 10));
    first.flush().unwrap();
    // The second read the pack before the first wrote it.
    second.put(2, value(2, 10));
    second.flush().unwrap();
    let merged = DiskCache::open(&path, 1 << 20);
    assert_eq!(merged.get(1), Some(value(1, 10)));
    assert_eq!(merged.get(2), Some(value(2, 10)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_bound_evicts_the_least_recently_used() {
    let dir = scratch("evict");
    let path = dir.join("p.pack");
    let cache = DiskCache::open(&path, 10_000);
    for key in 0..50u128 {
        cache.put(key, value(key, 100));
    }
    let flushed = cache.flush().unwrap();
    assert_eq!(flushed.entries, 50);
    // 100 more of 100 bytes: over the bound of 10,000; the newest are kept.
    let cache = DiskCache::open(&path, 10_000);
    for key in 100..200u128 {
        cache.put(key, value(key, 100));
    }
    let flushed = cache.flush().unwrap();
    assert!(flushed.bytes <= 10_000, "{flushed:?}");
    assert!(flushed.evicted >= 50, "{flushed:?}");
    let reopened = DiskCache::open(&path, 10_000);
    assert!(reopened.len() <= 100);
    for key in 100..200u128 {
        if let Some(bytes) = reopened.get(key) {
            assert_eq!(bytes, value(key, 100));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_writers_never_leave_a_pack_that_does_not_read() {
    let dir = scratch("concurrent");
    let path = dir.join("p.pack");
    let writers: Vec<_> = (0..8u128)
        .map(|writer| {
            let path = path.clone();
            std::thread::spawn(move || {
                for round in 0..20u128 {
                    // A fresh cache each round, as a new process would open it.
                    let cache = DiskCache::open(&path, 1 << 24);
                    for key in cache_keys(writer, round) {
                        // Whatever is read under a key is what some writer put there.
                        if let Some(bytes) = cache.get(key) {
                            assert_eq!(bytes, value(key, 200));
                        }
                        cache.put(key, value(key, 200));
                    }
                    cache.flush().unwrap();
                }
            })
        })
        .collect();
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || {
                for _ in 0..200 {
                    if let Ok(bytes) = std::fs::read(&path) {
                        // Never a partial pack: it reads, or it is empty only if absent.
                        let reopened = DiskCache::open(&path, 1 << 24);
                        assert!(bytes.is_empty() || !reopened.is_empty());
                    }
                }
            })
        })
        .collect();
    for thread in writers.into_iter().chain(readers) {
        thread.join().unwrap();
    }
    let last = DiskCache::open(&path, 1 << 24);
    assert!(!last.is_empty());
    // No temporary file left behind.
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

fn cache_keys(writer: u128, round: u128) -> Vec<u128> {
    // Overlapping between writers: keys shared by several, and keys of their own.
    (0..30u128)
        .map(|i| {
            if i % 3 == 0 {
                i
            } else {
                writer * 10_000 + round * 100 + i
            }
        })
        .collect()
}

#[test]
fn projects_get_their_own_pack() {
    let dir = scratch("paths");
    let a = pack_path(&dir, &dir.join("a"));
    let b = pack_path(&dir, &dir.join("b"));
    assert_ne!(a, b);
    assert_eq!(a, pack_path(&dir, &dir.join("a")));
    assert!(a.to_string_lossy().ends_with(".pack"));
    // A store usable from many threads at once.
    let cache = Arc::new(DiskCache::open(dir.join("x.pack"), 1 << 20));
    let threads: Vec<_> = (0..8u128)
        .map(|t| {
            let cache = Arc::clone(&cache);
            std::thread::spawn(move || {
                for key in 0..100u128 {
                    cache.put(t * 1000 + key, value(key, 8));
                    assert_eq!(cache.get(t * 1000 + key), Some(value(key, 8)));
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(cache.len(), 800);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A cache directory the cache creates is tagged a cache (`CACHEDIR.TAG`, with the
/// specification's signature), so the type layer's program search skips it: in a project, the
/// pack would otherwise change the key of the answers kept in it. One that already exists is
/// left as it is (it may hold the user's other files).
#[test]
fn a_cache_directory_it_creates_is_tagged() {
    const SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";
    let dir = scratch("tag");
    let created = dir.join("project").join(".cache");
    let cache = DiskCache::open(created.join("p.pack"), 1 << 20);
    cache.put(1, value(1, 8));
    assert!(cache.flush().unwrap().written);
    let tag = std::fs::read(created.join("CACHEDIR.TAG")).unwrap();
    assert!(
        tag.starts_with(SIGNATURE),
        "{}",
        String::from_utf8_lossy(&tag)
    );
    // Only the cache's own directory, not the parents created with it.
    assert!(!dir.join("project").join("CACHEDIR.TAG").exists());

    let existing = dir.join("existing");
    std::fs::create_dir_all(&existing).unwrap();
    let cache = DiskCache::open(existing.join("p.pack"), 1 << 20);
    cache.put(1, value(1, 8));
    assert!(cache.flush().unwrap().written);
    assert!(!existing.join("CACHEDIR.TAG").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

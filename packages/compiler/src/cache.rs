//! The process-wide analysis cache (ARCHITECTURE.md D3): when it is on, every `transform` of a
//! process (the napi exports, sync and on the thread pool, and the Rust `compile`) reads and
//! fills one bounded LRU of JSX analyses (`solid_compile::CachedAnalysis`), so the client and SSR
//! compiles of a module, or two compiles of the same text, analyze it once. Output is the same
//! hit or miss.
//!
//! It is **off by default**: a hit saves about a third of a compile, but a miss costs about 5%
//! more (the key, the source copy and the id record), and in the Vite plugin's benchmark the
//! only process that hits (an app build, client then SSR: half the compiles hit) gains under
//! 1% of wall time, within noise (ARCHITECTURE.md D3). Configuration, read from the environment
//! on the first compile of the process:
//!
//! - `SOLID_COMPILER_CACHE=1` (or `on`, `true`, `yes`) turns the cache on;
//! - `SOLID_COMPILER_CACHE_MB=<n>` bounds its estimated size (default [`DEFAULT_MAX_MB`] MiB);
//!   it also holds at most [`DEFAULT_MAX_ENTRIES`] analyses.
//!
//! The least recently used analysis is evicted first. An entry is the latest analysis of a file
//! under given options: a new version of the file replaces it.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use solid_compile::{AnalysisCache, AnalysisKey, CachedAnalysis};

/// The default size bound, in MiB of estimated analysis.
pub const DEFAULT_MAX_MB: usize = 64;
/// The default entry bound.
pub const DEFAULT_MAX_ENTRIES: usize = 8192;

/// A bounded, thread-safe LRU of analyses.
pub struct AnalysisLru {
    max_entries: usize,
    max_bytes: usize,
    inner: Mutex<Inner>,
    hits: AtomicU64,
    misses: AtomicU64,
    evictions: AtomicU64,
}

#[derive(Default)]
struct Inner {
    slots: HashMap<u64, Slot>,
    /// Use tick to key, oldest first.
    order: BTreeMap<u64, u64>,
    tick: u64,
    bytes: usize,
}

struct Slot {
    analysis: Arc<CachedAnalysis>,
    tick: u64,
    bytes: usize,
}

/// What a cache has done since it was made or cleared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub entries: usize,
    /// The estimated size of what it holds.
    pub bytes: usize,
}

impl AnalysisLru {
    /// A cache holding at most `max_entries` analyses and `max_bytes` of estimated analysis
    /// (`CachedAnalysis::bytes`). An analysis larger than `max_bytes` is not kept.
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries,
            max_bytes,
            inner: Mutex::default(),
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
            evictions: AtomicU64::new(0),
        }
    }

    pub fn stats(&self) -> CacheStats {
        let inner = self.lock();
        CacheStats {
            hits: self.hits.load(Ordering::Relaxed),
            misses: self.misses.load(Ordering::Relaxed),
            evictions: self.evictions.load(Ordering::Relaxed),
            entries: inner.slots.len(),
            bytes: inner.bytes,
        }
    }

    /// Drops every analysis and zeroes the counters.
    pub fn clear(&self) {
        *self.lock() = Inner::default();
        self.hits.store(0, Ordering::Relaxed);
        self.misses.store(0, Ordering::Relaxed);
        self.evictions.store(0, Ordering::Relaxed);
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock leaves the maps consistent (each update is a few
        // infallible map operations): keep using them.
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Inner {
    fn remove(&mut self, hash: u64) -> Option<Slot> {
        let slot = self.slots.remove(&hash)?;
        self.order.remove(&slot.tick);
        self.bytes -= slot.bytes;
        Some(slot)
    }
}

impl AnalysisCache for AnalysisLru {
    fn get(&self, key: &AnalysisKey<'_>) -> Option<Arc<CachedAnalysis>> {
        let mut inner = self.lock();
        let inner = &mut *inner;
        let hit = inner
            .slots
            .get_mut(&key.hash())
            .filter(|slot| key.matches(&slot.analysis))
            .map(|slot| {
                inner.order.remove(&slot.tick);
                inner.tick += 1;
                slot.tick = inner.tick;
                inner.order.insert(slot.tick, key.hash());
                slot.analysis.clone()
            });
        let counter = if hit.is_some() {
            &self.hits
        } else {
            &self.misses
        };
        counter.fetch_add(1, Ordering::Relaxed);
        hit
    }

    fn insert(&self, analysis: Arc<CachedAnalysis>) {
        let bytes = analysis.bytes();
        let hash = analysis.hash();
        let mut inner = self.lock();
        // The file's previous version (or a concurrent compile's equal analysis) goes.
        inner.remove(hash);
        if bytes > self.max_bytes || self.max_entries == 0 {
            return;
        }
        while inner.slots.len() >= self.max_entries || inner.bytes + bytes > self.max_bytes {
            let Some((_, oldest)) = inner.order.pop_first() else {
                break;
            };
            if let Some(slot) = inner.slots.remove(&oldest) {
                inner.bytes -= slot.bytes;
                self.evictions.fetch_add(1, Ordering::Relaxed);
            }
        }
        inner.tick += 1;
        let tick = inner.tick;
        inner.order.insert(tick, hash);
        inner.bytes += bytes;
        inner.slots.insert(
            hash,
            Slot {
                analysis,
                tick,
                bytes,
            },
        );
    }
}

/// The process's cache, as the environment configures it; `None` when it is off (the default).
pub fn shared() -> Option<&'static AnalysisLru> {
    static SHARED: OnceLock<Option<AnalysisLru>> = OnceLock::new();
    SHARED
        .get_or_init(|| {
            let on = std::env::var("SOLID_COMPILER_CACHE").is_ok_and(|value| {
                matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "1" | "on" | "true" | "yes"
                )
            });
            let max_mb = std::env::var("SOLID_COMPILER_CACHE_MB")
                .ok()
                .and_then(|value| value.trim().parse::<usize>().ok())
                .unwrap_or(DEFAULT_MAX_MB);
            (on && max_mb > 0)
                .then(|| AnalysisLru::new(DEFAULT_MAX_ENTRIES, max_mb.saturating_mul(1 << 20)))
        })
        .as_ref()
}

/// The process cache's counters; `None` when it is off.
pub fn stats() -> Option<CacheStats> {
    shared().map(AnalysisLru::stats)
}

/// Empties the process cache and zeroes its counters.
pub fn clear() {
    if let Some(cache) = shared() {
        cache.clear();
    }
}

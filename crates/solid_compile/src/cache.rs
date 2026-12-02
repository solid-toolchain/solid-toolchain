//! What a host's analysis cache keeps (ARCHITECTURE.md D3): the JSX transform's facts and plans
//! of one module, with the ids analysis wrote into the tree, keyed by everything the tree and
//! the analysis depend on. The cache itself (bounds, eviction, sharing between threads) is the
//! host's: [`AnalysisCache`].
//!
//! # The key
//!
//! The JSX transform analyzes the tree [`crate::transform`] has when the passes before it ran
//! and attribute values were normalized: a function of the source, the file name (dialect,
//! `lazy()`'s and refresh's locations), the passes and their settings, `requireImportSource`, the
//! [`AnalysisOptions`](crate::AnalysisOptions) and what the JSX pass needs (`lazy` beside it). [`AnalysisKey`] holds all
//! of them, and nothing the output mode only prints with: the client and SSR compiles of a
//! module share an entry whenever their `AnalysisOptions` are equal (batch 7: the defaults of
//! both). A hit compares the whole key, source included, so two inputs never share an entry
//! through a hash collision.
//!
//! # Lining up with a fresh parse
//!
//! A hit still parses (the emit changes the tree, which lives in the call's arena) but skips
//! scoping, facts and plans. Semantic analysis also numbers the tree: the entry keeps those ids
//! ([`Stamps`]) and writes them into the fresh parse, which then reads exactly as the analyzed
//! one did. Output is the same hit or miss (`solid-diff --repeat`, `tests/cache.rs`).

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use solid_plan::Plans;
use solid_semantic::{Facts, Needs, Stamps};

use crate::TransformOptions;

/// A host's store of analyses, shared by every call of a process (thread-safe).
pub trait AnalysisCache: Sync {
    /// The analysis stored under `key`, when one is: the caller has checked nothing yet, so an
    /// implementation returns what it holds under `key.hash()` only when
    /// [`AnalysisKey::matches`] it.
    fn get(&self, key: &AnalysisKey<'_>) -> Option<Arc<CachedAnalysis>>;
    /// Stores a fresh analysis (`analysis.hash()` is its key's hash).
    fn insert(&self, analysis: Arc<CachedAnalysis>);
}

/// What the analysis of a module depends on (see the module documentation).
pub struct AnalysisKey<'k> {
    hash: u64,
    source: &'k str,
    /// Everything but the source, as text.
    inputs: String,
}

impl<'k> AnalysisKey<'k> {
    pub(crate) fn new(source: &'k str, options: &TransformOptions<'_>, needs: Needs) -> Self {
        let inputs = format!(
            "{:?}\0{:?}\0{:?}\0{:?}\0{:?}",
            options.filename,
            options.require_import_source,
            options.passes,
            options.analysis().facts_key(),
            needs,
        );
        // The source is compared, not hashed: an entry is the latest analysis of a file under
        // given inputs, and a new version of the file takes its place.
        let mut hasher = rustc_hash::FxHasher::default();
        inputs.hash(&mut hasher);
        Self {
            hash: hasher.finish(),
            source,
            inputs,
        }
    }

    /// The key's hash, for a map: the hash of everything but the source, so the versions of a
    /// file under the same inputs share it (and a cache keeps the latest).
    pub fn hash(&self) -> u64 {
        self.hash
    }

    /// Whether `analysis` was computed under this key.
    pub fn matches(&self, analysis: &CachedAnalysis) -> bool {
        self.hash == analysis.hash
            && *self.source == *analysis.source
            && self.inputs == analysis.inputs
    }
}

/// One module's JSX analysis, as a cache keeps it.
pub struct CachedAnalysis {
    hash: u64,
    source: Box<str>,
    inputs: String,
    pub(crate) facts: Facts,
    pub(crate) plans: Plans,
    pub(crate) stamps: Stamps,
}

impl CachedAnalysis {
    pub(crate) fn new(key: AnalysisKey<'_>, facts: Facts, plans: Plans, stamps: Stamps) -> Self {
        Self {
            hash: key.hash,
            source: key.source.into(),
            inputs: key.inputs,
            facts,
            plans,
            stamps,
        }
    }

    /// Its key's hash ([`AnalysisKey::hash`]).
    pub fn hash(&self) -> u64 {
        self.hash
    }

    /// An estimate of the memory the entry holds, for a cache's size bound: the source and key
    /// text, the id record, and facts and plans at [`ANALYSIS_BYTES_PER_SOURCE_BYTE`].
    pub fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.source.len() * (1 + ANALYSIS_BYTES_PER_SOURCE_BYTE)
            + self.inputs.len()
            + self.stamps.heap_bytes()
    }
}

/// What facts and plans hold per byte of source, measured on the corpus (ARCHITECTURE.md D3).
pub const ANALYSIS_BYTES_PER_SOURCE_BYTE: usize = 16;

/// A cached analysis crosses threads: hosts share one cache between their worker threads.
const _: () = {
    const fn send_sync<T: Send + Sync>() {}
    send_sync::<CachedAnalysis>();
};

//! The project host's persistent cache (ARCHITECTURE.md D10, *Disk cache*): a
//! [`solid_project::cache::Store`] kept in one file per project, the *pack*.
//!
//! The host computes the keys and the entries (`solid_project::cache`: each file's results by
//! its path, text, the checks and the toolchain's build; `solid_resolve::Packages`: package
//! modules' summaries by path, version and content). This crate only keeps bytes by key:
//!
//! - **Read once.** [`DiskCache::open`] reads the whole pack (one file: on codeimage's 1,222
//!   files about half a megabyte) and checks its checksum; every [`Store::get`] after that is a
//!   lookup in memory, from any thread.
//! - **Written atomically.** [`DiskCache::flush`] writes what this process added (and the
//!   last-use time of what it read) to a temporary file in the same directory and renames it
//!   over the pack: a reader sees the old pack or the new one, never a partial one.
//! - **Shared by concurrent processes** (`solid-check` and `solid-lsp` at once, two CI jobs):
//!   a flush first merges the pack on disk if another process replaced it since this one read
//!   it, so neither drops the other's entries except in the instant between that read and the
//!   rename (an entry lost that way is computed again next time; a cache entry is never
//!   required).
//! - **Bounded.** Entries carry the time they were last used; a flush drops those unused for
//!   [`MAX_AGE`] and then the least recently used beyond the size bound
//!   ([`DEFAULT_MAX_BYTES`], `SOLID_CHECK_CACHE_MB`). Packs of other projects in the same
//!   directory unused for [`MAX_AGE`] are deleted, and so are temporary files left by a
//!   process that died.
//! - **Corrupt or old packs are ignored**: a wrong magic, version or checksum reads as empty,
//!   and the next flush replaces the file. Each entry also checks itself
//!   (`solid_project::cache`), so a damaged entry is a miss, never another result.
//!
//! - **Files by metadata.** [`DiskCache::contents`] gives a batch load a file's digest without
//!   reading it while the file's metadata is what it was when its text was last read (the
//!   `files` module: the stamp, and when one is trusted).
//!
//! Where: [`cache_dir`] (`node_modules/.cache/solid-check` under the project root when it has
//! `node_modules`, the platform's cache directory otherwise, `SOLID_CHECK_CACHE_DIR` over
//! both), one pack per project root ([`pack_path`]). A directory the cache creates is tagged a
//! cache (`CACHEDIR.TAG`), which the type layer's program search skips.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rustc_hash::{FxHashMap, FxHashSet};
use solid_project::cache::Store;
use xxhash_rust::xxh3::xxh3_64;

mod files;

pub use files::RACY_MARGIN;

/// The pack's first bytes.
const MAGIC: &[u8; 16] = b"solid-cache-pack";
/// The pack layout's version: a pack of another version reads as empty.
pub const PACK_VERSION: u32 = 1;
/// The default bound on a pack's entries, in bytes.
pub const DEFAULT_MAX_BYTES: u64 = 128 * 1024 * 1024;
/// Entries (and other projects' packs) unused this long are dropped.
pub const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// A read entry's last-use time is written back once it is older than this (so a warm run
/// with nothing new does not rewrite the pack every time).
const TOUCH_AFTER: u64 = 24 * 60 * 60;

/// Where packs live for a project at `root`: `SOLID_CHECK_CACHE_DIR` when set; else
/// `<root>/node_modules/.cache/solid-check` when `<root>/node_modules` is a directory (where
/// JavaScript tools keep per-project caches: ignored by version control, removed with the
/// dependencies); else the platform's cache directory (`~/Library/Caches/solid-check`,
/// `$XDG_CACHE_HOME/solid-check` or `~/.cache/solid-check`, `%LOCALAPPDATA%\solid-check`).
/// `None` when there is no such directory.
pub fn cache_dir(root: &Path) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("SOLID_CHECK_CACHE_DIR").filter(|dir| !dir.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let modules = root.join("node_modules");
    if modules.is_dir() {
        return Some(modules.join(".cache").join("solid-check"));
    }
    platform_cache_dir().map(|dir| dir.join("solid-check"))
}

fn platform_cache_dir() -> Option<PathBuf> {
    let home = || {
        std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(target_os = "macos") {
        return home().map(|home| home.join("Library").join("Caches"));
    }
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    }
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| home().map(|home| home.join(".cache")))
}

/// The pack of the project at `root` in `dir`: named by a hash of the root's path, so projects
/// sharing a cache directory keep separate packs.
pub fn pack_path(dir: &Path, root: &Path) -> PathBuf {
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_owned());
    let hash = xxh3_64(root.to_string_lossy().as_bytes());
    dir.join(format!("{hash:016x}.pack"))
}

/// The bound in bytes `SOLID_CHECK_CACHE_MB` sets, or [`DEFAULT_MAX_BYTES`].
pub fn max_bytes_from_env() -> u64 {
    std::env::var("SOLID_CHECK_CACHE_MB")
        .ok()
        .and_then(|mb| mb.trim().parse::<u64>().ok())
        .map_or(DEFAULT_MAX_BYTES, |mb| mb * 1024 * 1024)
}

/// One entry in a pack.
#[derive(Clone)]
struct Entry {
    last_used: u64,
    bytes: Vec<u8>,
}

/// The pack as read: its entries and what identified the file then.
#[derive(Default)]
struct Pack {
    entries: FxHashMap<u128, Entry>,
    /// The file's length and modification time when read (`None`: no file, or unreadable).
    stamp: Option<(u64, SystemTime)>,
}

/// A pack file as a [`Store`]: see the crate documentation.
pub struct DiskCache {
    path: PathBuf,
    max_bytes: u64,
    pack: RwLock<Pack>,
    /// Keys read this session (their last use is now).
    used: Mutex<FxHashSet<u128>>,
    /// Entries added this session, not flushed yet.
    added: Mutex<FxHashMap<u128, Vec<u8>>>,
    hits: std::sync::atomic::AtomicUsize,
    misses: std::sync::atomic::AtomicUsize,
    /// How settled a file must be for [`DiskCache::contents`] to record its stamp.
    racy_margin: Duration,
    /// Per device: whether its file system's stamps are trusted (`files`, `statfs` once).
    devices: Mutex<FxHashMap<u64, bool>>,
}

/// The racy margin `SOLID_CHECK_CACHE_RACY_MS` asks for (`set`), a test's knob: honoured as it
/// is only in a debug build (the tests'); a release build takes it only above [`RACY_MARGIN`],
/// so no setting weakens what a stamp is trusted on, nor which type answers are kept.
fn racy_margin(set: Option<Duration>) -> Duration {
    match set {
        Some(set) if cfg!(debug_assertions) => set,
        Some(set) => set.max(RACY_MARGIN),
        None => RACY_MARGIN,
    }
}

/// What a [`DiskCache::flush`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flushed {
    /// Whether the pack was written (nothing new and nothing to touch: not written).
    pub written: bool,
    pub entries: usize,
    pub bytes: u64,
    /// Entries dropped by age or the size bound.
    pub evicted: usize,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl DiskCache {
    /// The cache in the pack at `path` (created on the first flush), bounded to `max_bytes`.
    /// A missing, unreadable, corrupt or other-version pack reads as empty.
    pub fn open(path: impl Into<PathBuf>, max_bytes: u64) -> DiskCache {
        let path = path.into();
        let pack = read_pack(&path);
        DiskCache {
            path,
            max_bytes,
            pack: RwLock::new(pack),
            used: Mutex::default(),
            added: Mutex::default(),
            hits: std::sync::atomic::AtomicUsize::new(0),
            misses: std::sync::atomic::AtomicUsize::new(0),
            racy_margin: racy_margin(
                std::env::var("SOLID_CHECK_CACHE_RACY_MS")
                    .ok()
                    .and_then(|ms| ms.trim().parse::<u64>().ok())
                    .map(Duration::from_millis),
            ),
            devices: Mutex::default(),
        }
    }

    /// How much older than the clock a file's last change must be for
    /// [`DiskCache::contents`] to record its stamp ([`RACY_MARGIN`] by default).
    pub fn with_racy_margin(mut self, margin: Duration) -> DiskCache {
        self.racy_margin = margin;
        self
    }

    /// What `decode` makes of the entry under `key` (read or added), without counting a hit or
    /// a miss (a stamp lookup is not a result's); a found entry counts as used.
    pub(crate) fn peek<T>(&self, key: u128, decode: impl FnOnce(&[u8]) -> Option<T>) -> Option<T> {
        let pack = read(&self.pack);
        if let Some(entry) = pack.entries.get(&key) {
            let found = decode(&entry.bytes);
            drop(pack);
            if found.is_some() {
                lock(&self.used).insert(key);
            }
            return found;
        }
        drop(pack);
        lock(&self.added).get(&key).and_then(|bytes| decode(bytes))
    }

    /// The pack of the project at `root` in its [`cache_dir`], bounded by
    /// `SOLID_CHECK_CACHE_MB`; `None` when there is no cache directory.
    pub fn for_root(root: &Path) -> Option<DiskCache> {
        let dir = cache_dir(root)?;
        Some(DiskCache::open(pack_path(&dir, root), max_bytes_from_env()))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// How many entries the pack held when read, and how many were added since.
    pub fn len(&self) -> usize {
        read(&self.pack).entries.len() + lock(&self.added).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many [`Store::get`]s found an entry, and how many did not, since opened.
    pub fn hits_and_misses(&self) -> (usize, usize) {
        (
            self.hits.load(std::sync::atomic::Ordering::Relaxed),
            self.misses.load(std::sync::atomic::Ordering::Relaxed),
        )
    }

    /// Writes what this session added and read to the pack (merged with a newer pack another
    /// process wrote), dropping old and least recently used entries beyond the bound, then
    /// deletes other projects' packs unused for [`MAX_AGE`] and stale temporary files. Not
    /// written when nothing was added and no entry read needs its last-use time renewed.
    pub fn flush(&self) -> std::io::Result<Flushed> {
        let now = now();
        let added: FxHashMap<u128, Vec<u8>> = std::mem::take(&mut *lock(&self.added));
        let used: FxHashSet<u128> = std::mem::take(&mut *lock(&self.used));
        let mut pack = write(&self.pack);
        let stale_touch = used.iter().any(|key| {
            pack.entries
                .get(key)
                .is_some_and(|entry| entry.last_used + TOUCH_AFTER < now)
        });
        if added.is_empty() && !stale_touch {
            return Ok(Flushed {
                written: false,
                entries: pack.entries.len(),
                bytes: pack
                    .entries
                    .values()
                    .map(|entry| entry.bytes.len() as u64)
                    .sum(),
                evicted: 0,
            });
        }
        // Another process replaced the pack since it was read: take its entries too.
        let current = stamp(&self.path);
        if current.is_some() && current != pack.stamp {
            for (key, entry) in read_pack(&self.path).entries {
                match pack.entries.get_mut(&key) {
                    Some(mine) => mine.last_used = mine.last_used.max(entry.last_used),
                    None => {
                        pack.entries.insert(key, entry);
                    }
                }
            }
        }
        for key in &used {
            if let Some(entry) = pack.entries.get_mut(key) {
                entry.last_used = now;
            }
        }
        for (key, bytes) in added {
            pack.entries.insert(
                key,
                Entry {
                    last_used: now,
                    bytes,
                },
            );
        }
        let evicted = evict(&mut pack.entries, now, self.max_bytes);
        if let Some(dir) = self.path.parent() {
            create_cache_dir(dir)?;
        }
        let bytes = encode_pack(&pack.entries);
        write_atomically(&self.path, &bytes)?;
        pack.stamp = stamp(&self.path);
        let flushed = Flushed {
            written: true,
            entries: pack.entries.len(),
            bytes: pack
                .entries
                .values()
                .map(|entry| entry.bytes.len() as u64)
                .sum(),
            evicted,
        };
        drop(pack);
        if let Some(dir) = self.path.parent() {
            clean_dir(dir, &self.path);
        }
        Ok(flushed)
    }
}

impl Store for DiskCache {
    fn get(&self, key: u128) -> Option<Vec<u8>> {
        let found = read(&self.pack)
            .entries
            .get(&key)
            .map(|entry| entry.bytes.clone());
        let found = match found {
            Some(bytes) => {
                lock(&self.used).insert(key);
                Some(bytes)
            }
            None => lock(&self.added).get(&key).cloned(),
        };
        let counter = if found.is_some() {
            &self.hits
        } else {
            &self.misses
        };
        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        found
    }

    fn put(&self, key: u128, value: Vec<u8>) {
        lock(&self.added).insert(key, value);
    }

    /// By metadata where it can (`DiskCache::disk_at`).
    fn disk(&self, path: &str, since: Option<SystemTime>) -> Option<solid_project::cache::OnDisk> {
        self.disk_at(path, since, SystemTime::now())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.len(), metadata.modified().ok()?))
}

/// Drops entries unused for [`MAX_AGE`], then the least recently used until the entries fit
/// in `max_bytes`; how many were dropped.
fn evict(entries: &mut FxHashMap<u128, Entry>, now: u64, max_bytes: u64) -> usize {
    let before = entries.len();
    let oldest = now.saturating_sub(MAX_AGE.as_secs());
    entries.retain(|_, entry| entry.last_used >= oldest);
    let total: u64 = entries.values().map(|entry| entry.bytes.len() as u64).sum();
    if total > max_bytes {
        let mut order: Vec<(u64, u128, u64)> = entries
            .iter()
            .map(|(key, entry)| (entry.last_used, *key, entry.bytes.len() as u64))
            .collect();
        // Most recent first; the key breaks ties so every process evicts alike.
        order.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut kept = 0u64;
        let mut keep: FxHashSet<u128> = FxHashSet::default();
        for (_, key, size) in order {
            if kept + size <= max_bytes {
                kept += size;
                keep.insert(key);
            }
        }
        entries.retain(|key, _| keep.contains(key));
    }
    before - entries.len()
}

/// The pack's bytes: the magic, the version, the count, each entry (key, last use, length,
/// bytes) by key, and a checksum of everything before it.
fn encode_pack(entries: &FxHashMap<u128, Entry>) -> Vec<u8> {
    let size: usize = entries.values().map(|entry| entry.bytes.len() + 28).sum();
    let mut out = Vec::with_capacity(size + 32);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&PACK_VERSION.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    let mut keys: Vec<&u128> = entries.keys().collect();
    keys.sort_unstable();
    for key in keys {
        let entry = &entries[key];
        out.extend_from_slice(&key.to_le_bytes());
        out.extend_from_slice(&entry.last_used.to_le_bytes());
        out.extend_from_slice(&(entry.bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&entry.bytes);
    }
    let checksum = xxh3_64(&out);
    out.extend_from_slice(&checksum.to_le_bytes());
    out
}

/// The pack at `path`; empty when missing, unreadable, corrupt or of another version.
fn read_pack(path: &Path) -> Pack {
    let stamp = stamp(path);
    let Ok(bytes) = std::fs::read(path) else {
        return Pack::default();
    };
    match decode_pack(&bytes) {
        Some(entries) => Pack { entries, stamp },
        // Replaced on the next flush.
        None => Pack {
            entries: FxHashMap::default(),
            stamp,
        },
    }
}

fn decode_pack(bytes: &[u8]) -> Option<FxHashMap<u128, Entry>> {
    let (body, checksum) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
    if u64::from_le_bytes(checksum.try_into().ok()?) != xxh3_64(body) {
        return None;
    }
    let rest = body.strip_prefix(MAGIC.as_slice())?;
    let take = |rest: &mut &[u8], count: usize| -> Option<Vec<u8>> {
        let (head, tail) = rest.split_at_checked(count)?;
        *rest = tail;
        Some(head.to_vec())
    };
    let mut rest = rest;
    let version = u32::from_le_bytes(take(&mut rest, 4)?.try_into().ok()?);
    if version != PACK_VERSION {
        return None;
    }
    let count = u32::from_le_bytes(take(&mut rest, 4)?.try_into().ok()?) as usize;
    let mut entries = FxHashMap::default();
    entries.reserve(count.min(rest.len() / 28));
    for _ in 0..count {
        let key = u128::from_le_bytes(take(&mut rest, 16)?.try_into().ok()?);
        let last_used = u64::from_le_bytes(take(&mut rest, 8)?.try_into().ok()?);
        let len = u32::from_le_bytes(take(&mut rest, 4)?.try_into().ok()?) as usize;
        let bytes = take(&mut rest, len)?;
        entries.insert(key, Entry { last_used, bytes });
    }
    rest.is_empty().then_some(entries)
}

/// Writes `bytes` to a temporary file next to `path`, then renames it over `path`.
fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let unique = format!(
        "{}.{}-{}-{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("pack"),
        std::process::id(),
        now(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let temporary = path.with_file_name(unique);
    let result = (|| {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.flush()?;
        drop(file);
        std::fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

/// The signature a `CACHEDIR.TAG` file starts with (<https://bford.info/cachedir/>).
const CACHEDIR_TAG: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55\n\
# This file is a cache directory tag created by solid-check.\n\
# For information about cache directory tags see https://bford.info/cachedir/\n";

/// Creates the cache directory `dir` when it is missing, tagged as a cache (`CACHEDIR.TAG`).
/// The tag keeps the packs out of what the type layer's program search reads
/// (`solid_resolve::programs::is_cache_directory`): a cache directory inside the project (a
/// `SOLID_CHECK_CACHE_DIR` there) would otherwise change, by its own pack, the membership key
/// the answers it keeps were written under, and the next run would miss them. A directory
/// that already exists is not tagged: it may be one the user keeps other files in.
fn create_cache_dir(dir: &Path) -> std::io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    // Best effort: an untagged cache only costs a miss.
    let _ = write_atomically(&dir.join("CACHEDIR.TAG"), CACHEDIR_TAG);
    Ok(())
}

/// Deletes other packs in `dir` unused for [`MAX_AGE`] and temporary files over an hour old
/// (left by a process that died between writing and renaming).
fn clean_dir(dir: &Path, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let limit = if name.ends_with(".tmp") {
            Duration::from_secs(60 * 60)
        } else if name.ends_with(".pack") {
            MAX_AGE
        } else {
            continue;
        };
        let old = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > limit);
        if old {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(test)]
mod margin_tests {
    use super::*;

    /// `SOLID_CHECK_CACHE_RACY_MS` lowers the margin in a debug build (the tests') only.
    #[test]
    fn a_release_build_never_lowers_the_margin() {
        let low = Some(Duration::ZERO);
        let expected = if cfg!(debug_assertions) {
            Duration::ZERO
        } else {
            RACY_MARGIN
        };
        assert_eq!(racy_margin(low), expected);
        assert_eq!(racy_margin(None), RACY_MARGIN);
        let high = RACY_MARGIN * 2;
        assert_eq!(racy_margin(Some(high)), high);
    }
}

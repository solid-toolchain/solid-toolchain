//! The type answers' inputs outside the project (`crate::types`, *Outside inputs*): what the
//! programs that answered read that the project does not hold (#164: a `node_modules`
//! declaration file, a package's `package.json`, a JSON file a package ships, a gitignored
//! module), recorded in the disk cache as a *manifest* of what each was on disk, and checked
//! again before any answer is taken from the cache.
//!
//! - [`OnDisk`] is what a path holds: a file's text digest, a directory's listing digest, or
//!   nothing. A host's [`crate::cache::Store::disk`] tells it, by the file's metadata when it
//!   is unchanged since it last read it (`solid_cache`), else by reading it ([`read_disk`]).
//! - [`outside_paths`] is what a batch's answers depend on, from the files its programs read.
//! - The manifest ([`encode_manifest`]) is keyed by the environment; its *generation*, part of
//!   every type answer's key, is a hash of its entries: the same inputs in the same states give
//!   the same generation, and any other state another one.

use std::path::Path;
use std::time::{Duration, SystemTime};

use rustc_hash::FxHashSet;
use xxhash_rust::xxh3::{Xxh3, xxh3_64, xxh3_128};

use crate::cache::Digest;

/// What a path holds on disk ([`crate::cache::Store::disk`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OnDisk {
    /// Nothing (or something that is neither a file nor a directory).
    Absent,
    /// A file (a symbolic link followed): its bytes' length and hash.
    File(Digest),
    /// A directory (a symbolic link followed): a hash of its entries' names, kinds and link
    /// targets; for a `node_modules` directory, of every package in it too ([`listing`]).
    Directory(u128),
}

impl OnDisk {
    fn encode(&self, out: &mut Vec<u8>) {
        match *self {
            OnDisk::Absent => out.push(0),
            OnDisk::File(digest) => {
                out.push(1);
                out.extend_from_slice(&digest.len.to_le_bytes());
                out.extend_from_slice(&digest.hash.to_le_bytes());
            }
            OnDisk::Directory(hash) => {
                out.push(2);
                out.extend_from_slice(&hash.to_le_bytes());
            }
        }
    }

    fn decode(bytes: &mut &[u8]) -> Option<OnDisk> {
        let (&kind, rest) = bytes.split_first()?;
        *bytes = rest;
        let mut take = |n: usize| -> Option<&[u8]> {
            let (head, rest) = bytes.split_at_checked(n)?;
            *bytes = rest;
            Some(head)
        };
        match kind {
            0 => Some(OnDisk::Absent),
            1 => Some(OnDisk::File(Digest {
                len: u64::from_le_bytes(take(8)?.try_into().ok()?),
                hash: u128::from_le_bytes(take(16)?.try_into().ok()?),
            })),
            2 => Some(OnDisk::Directory(u128::from_le_bytes(
                take(16)?.try_into().ok()?,
            ))),
            _ => None,
        }
    }
}

/// Whether a file of this name is a declaration file, as TypeScript tells (`.d.ts`, `.d.mts`,
/// `.d.cts`, or an arbitrary extension's `.d.<ext>.ts`), whatever its case (a program on a
/// file system that folds case may hold it under either). The one rule of every place that
/// treats a declaration file apart: what a program reads of one is its whole text, so the
/// type layer's keys hold its text, not just its path.
pub fn is_declaration_name(name: &str) -> bool {
    let name = name.as_bytes();
    let ends = |suffix: &[u8]| {
        name.len() > suffix.len() && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
    };
    ends(b".d.mts")
        || ends(b".d.cts")
        || (ends(b".ts")
            && name
                .windows(3)
                .any(|window| window.eq_ignore_ascii_case(b".d.")))
}

/// The paths whose state on disk answers read through programs holding `inputs` (their source
/// files, as the programs name them) depend on, beyond what the project holds (`held`: its own
/// files, whose texts its keys hold):
///
/// - each input the project does not hold (a `node_modules` file, a package's JSON, a
///   gitignored module or declaration file);
/// - the directory holding such an input, and in a package every directory between the
///   package's root and the input (`.../tp/dist/types`): a file added beside what was read
///   (`tp/extra.d.ts`, where `import('tp/extra')` failed) changes its listing;
/// - the `node_modules` directory beside every directory above an input, where TypeScript
///   looks a bare specifier up. Its state covers every package in it ([`covered`]): the names
///   and link targets (a package added, removed or relinked), each package root's listing and
///   `package.json` (an untyped package that gains `index.d.ts` or a `types`, `exports` or
///   `typesVersions` edit), whether or not a program read a file of it, whatever the lockfile
///   says. TypeScript's API does not tell where resolution looked and found nothing, so every
///   package such a lookup may have reached is covered.
///
/// Sorted, without duplicates. Linear: each directory is visited once, however many inputs
/// lie under it.
pub fn outside_paths(inputs: &[String], held: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out: FxHashSet<String> = FxHashSet::default();
    let mut seen: FxHashSet<&str> = FxHashSet::default();
    let mut holding: FxHashSet<&str> = FxHashSet::default();
    for input in inputs {
        solid_kernel::work::tick();
        if input.starts_with("bundled:") {
            continue;
        }
        if !held(input) {
            out.insert(input.clone());
            // The directories holding it, down from its package's root (a package's root is
            // its `node_modules` directory's), or its own directory.
            let root = package_root(input);
            let mut directory = input.as_str();
            while let Some(slash) = directory.rfind('/') {
                solid_kernel::work::tick();
                directory = &directory[..slash];
                if root.is_some_and(|root| directory.len() <= root) || !holding.insert(directory) {
                    break;
                }
                out.insert(directory.to_owned());
                if root.is_none() {
                    break;
                }
            }
        }
        // Every directory above it, up to the first one already seen.
        let mut directory = input.as_str();
        while let Some(slash) = directory.rfind('/') {
            solid_kernel::work::tick();
            directory = &directory[..slash];
            if !seen.insert(directory) {
                break;
            }
            // `node_modules/node_modules` is never looked in.
            if directory.rsplit('/').next() != Some("node_modules") {
                out.insert(format!("{directory}/node_modules"));
            }
        }
    }
    let mut out: Vec<String> = out.into_iter().collect();
    out.sort_unstable();
    out
}

/// The length of the root of the package `path` lies in under its last `node_modules`
/// segment (`.../node_modules/@scope/name`), if it lies in one.
fn package_root(path: &str) -> Option<usize> {
    let at = path.rfind("/node_modules/")?;
    let start = at + "/node_modules/".len();
    let rest = &path[start..];
    let mut segments = rest.split('/');
    let first = segments.next()?;
    let len = if first.starts_with('@') {
        first.len() + 1 + segments.next()?.len()
    } else {
        first.len()
    };
    Some(start + len)
}

/// The generation of a manifest that holds `entries` (sorted by path), grown from `from` (the
/// generation whose entries it extends; `None`: new, under the environment `env`). A hash of
/// what each entry was: the same inputs in the same states give the same generation.
pub(crate) fn generation(env: u128, from: Option<u128>, added: &[(String, OnDisk)]) -> u128 {
    let mut hasher = Xxh3::new();
    hasher.update(b"solid-project outside");
    match from {
        Some(from) => {
            hasher.update(&[1]);
            hasher.update(&from.to_le_bytes());
        }
        None => {
            hasher.update(&[0]);
            hasher.update(&env.to_le_bytes());
        }
    }
    let mut bytes = Vec::new();
    for (path, state) in added {
        solid_kernel::work::tick();
        bytes.clear();
        bytes.extend_from_slice(&(path.len() as u64).to_le_bytes());
        bytes.extend_from_slice(path.as_bytes());
        state.encode(&mut bytes);
        hasher.update(&bytes);
    }
    // Never 0.
    hasher.digest128() | 1
}

/// How many generations a manifest keeps: answers kept under an earlier one are taken while
/// it is kept (each read a part of the entries).
pub(crate) const GENERATIONS: usize = 8;

/// The disk cache key of the environment `env`'s manifest.
pub(crate) fn manifest_key(env: u128) -> u128 {
    let mut hasher = Xxh3::new();
    hasher.update(b"solid-project outside manifest");
    hasher.update(&crate::cache::FORMAT.to_le_bytes());
    hasher.update(crate::cache::BUILD_ID.as_bytes());
    hasher.update(&env.to_le_bytes());
    hasher.digest128()
}

/// A manifest: its generations (the latest last) and entries, then a checksum.
pub(crate) fn encode_manifest(generations: &[u128], entries: &[(String, OnDisk)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(32 + generations.len() * 16 + entries.len() * 64);
    out.extend_from_slice(&(generations.len() as u64).to_le_bytes());
    for generation in generations {
        out.extend_from_slice(&generation.to_le_bytes());
    }
    out.extend_from_slice(&(entries.len() as u64).to_le_bytes());
    for (path, state) in entries {
        out.extend_from_slice(&(path.len() as u64).to_le_bytes());
        out.extend_from_slice(path.as_bytes());
        state.encode(&mut out);
    }
    let sum = xxh3_64(&out);
    out.extend_from_slice(&sum.to_le_bytes());
    out
}

/// What [`encode_manifest`] wrote; `None` when it does not check.
#[allow(clippy::type_complexity)]
pub(crate) fn decode_manifest(bytes: &[u8]) -> Option<(Vec<u128>, Vec<(String, OnDisk)>)> {
    let (body, sum) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
    if u64::from_le_bytes(sum.try_into().ok()?) != xxh3_64(body) {
        return None;
    }
    let mut rest = body;
    let take = |rest: &mut &[u8], n: usize| -> Option<Vec<u8>> {
        let (head, tail) = rest.split_at_checked(n)?;
        *rest = tail;
        Some(head.to_vec())
    };
    let kept = u64::from_le_bytes(take(&mut rest, 8)?.try_into().ok()?);
    if kept == 0 || kept > GENERATIONS as u64 {
        return None;
    }
    let generations = (0..kept)
        .map(|_| Some(u128::from_le_bytes(take(&mut rest, 16)?.try_into().ok()?)))
        .collect::<Option<Vec<u128>>>()?;
    let count = u64::from_le_bytes(take(&mut rest, 8)?.try_into().ok()?);
    let mut entries = Vec::with_capacity(count.min(1 << 20) as usize);
    for _ in 0..count {
        let len = u64::from_le_bytes(take(&mut rest, 8)?.try_into().ok()?);
        let path = String::from_utf8(take(&mut rest, usize::try_from(len).ok()?)?).ok()?;
        let state = OnDisk::decode(&mut rest)?;
        entries.push((path, state));
    }
    rest.is_empty().then_some((generations, entries))
}

/// What `path` holds on disk, read now ([`OnDisk`]), for a host's
/// [`crate::cache::Store::disk`] (a host that knows a file unchanged since it last read it
/// answers without reading). With `since`: `None` unless what it holds was there before
/// `since` by more than `margin` (see [`settled`]), so a reader that started at `since` read
/// the same. Nothing there has no time of its own (a removal moves its directory's, which
/// other entries share): [`OnDisk::Absent`] is returned as it is, for the caller to judge.
/// `None` when it cannot be read.
pub fn read_disk(path: &str, since: Option<SystemTime>, margin: Duration) -> Option<OnDisk> {
    let at = Path::new(path);
    let state = match std::fs::metadata(at) {
        Ok(metadata) if metadata.is_dir() => OnDisk::Directory(listing(at)?),
        Ok(metadata) if metadata.is_file() => {
            let bytes = std::fs::read(at).ok()?;
            OnDisk::File(Digest {
                len: bytes.len() as u64,
                hash: xxh3_128(&bytes),
            })
        }
        Ok(_) => OnDisk::Absent,
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            OnDisk::Absent
        }
        Err(_) => return None,
    };
    // After the read: a change during it moved the times.
    if let Some(since) = since
        && !settled_path(at, &state, since, margin)
    {
        return None;
    }
    Some(state)
}

/// Whether what `at` holds (`state`, just read) was there before `since` by more than
/// `margin`: its own times (the link's and the target's), and for a `node_modules` directory
/// those of what its state covers that exists ([`covered`]). Nothing there: see
/// [`read_disk`].
pub fn settled_path(at: &Path, state: &OnDisk, since: SystemTime, margin: Duration) -> bool {
    let times = |path: &Path| {
        let link = std::fs::symlink_metadata(path).ok()?;
        let target = std::fs::metadata(path).ok();
        Some(settled(&link, since, margin) && target.is_none_or(|t| settled(&t, since, margin)))
    };
    match state {
        OnDisk::Absent => true,
        OnDisk::File(_) => times(at).unwrap_or(false),
        OnDisk::Directory(_) => {
            times(at).unwrap_or(false)
                && covered(at)
                    .iter()
                    .all(|path| times(path).unwrap_or(!path.exists()))
        }
    }
}

/// The least margin a file's times are compared with the clock by ([`least_margin`]). A file
/// system stamps them from the kernel's coarse clock (Linux: the time of the last timer tick,
/// up to one tick behind the clock `SystemTime::now` reads, 10 ms at the lowest `HZ`), so a
/// write made after a time read from the clock can carry an earlier time: under a tick's
/// margin, a change after `since` passes for settled, and a stamp recorded just before a write
/// can equal the stat after it.
pub const CLOCK_TICK: Duration = Duration::from_millis(20);

/// The least margin for times with no fraction of a second: a file system that keeps whole
/// seconds (ext3, HFS+) or two (FAT) truncates a later write's time to one that may lie before
/// the clock's reading.
pub const WHOLE_SECONDS: Duration = Duration::from_secs(2);

/// The margin a file's times are compared with the clock by: `margin` (a host's racy margin),
/// at least a clock tick ([`CLOCK_TICK`]), at least two seconds for times kept in whole seconds
/// (`whole`: no fraction in either time, [`WHOLE_SECONDS`]).
pub fn least_margin(margin: Duration, whole: bool) -> Duration {
    margin.max(if whole { WHOLE_SECONDS } else { CLOCK_TICK })
}

/// Whether a path's last change (its status-change time, which every write, rename, link or
/// `utimes` moves to the clock's time; the modification time where there is none) lies before
/// `since` by more than `margin`, never less than [`least_margin`]. A time in the future or at
/// zero never is; a modification time set into the future does not keep a file unsettled.
pub fn settled(metadata: &std::fs::Metadata, since: SystemTime, margin: Duration) -> bool {
    let Ok(modified) = metadata.modified() else {
        return false;
    };
    let status = changed_time(metadata);
    let fraction = |time: SystemTime| {
        time.duration_since(SystemTime::UNIX_EPOCH)
            .is_ok_and(|since| since.subsec_nanos() != 0)
    };
    let whole = !fraction(modified) && !status.is_some_and(fraction);
    let Some(limit) = since.checked_sub(least_margin(margin, whole)) else {
        return false;
    };
    // The status-change time where there is one: the kernel sets it on every change, while a
    // modification time is set at will (`touch -d 2030`: a future one would never settle).
    let changed = status.unwrap_or(modified);
    changed > SystemTime::UNIX_EPOCH && changed < limit
}

#[cfg(unix)]
fn changed_time(metadata: &std::fs::Metadata) -> Option<SystemTime> {
    use std::os::unix::fs::MetadataExt;
    let seconds = u64::try_from(metadata.ctime()).ok()?;
    let nanos = u32::try_from(metadata.ctime_nsec()).ok()?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::new(seconds, nanos))
}

#[cfg(not(unix))]
fn changed_time(_: &std::fs::Metadata) -> Option<SystemTime> {
    None
}

/// What a `node_modules` directory's state covers besides its own entries ([`listing`]): its
/// scopes (`@types`), and each package's root directory (a scope's too) and `package.json`,
/// sorted; the names starting with `.` (`.pnpm`, `.cache`) are no package. None for another
/// directory.
pub fn covered(directory: &Path) -> Vec<std::path::PathBuf> {
    if directory
        .file_name()
        .is_none_or(|name| name != "node_modules")
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    let packages = |directory: &Path, out: &mut Vec<std::path::PathBuf>, scoped: bool| {
        let Ok(entries) = std::fs::read_dir(directory) else {
            return Vec::new();
        };
        let mut scopes = Vec::new();
        for entry in entries.filter_map(Result::ok) {
            solid_kernel::work::tick();
            let name = entry.file_name();
            let bytes = name.as_encoded_bytes();
            let path = entry.path();
            if bytes.starts_with(b".") || !path.is_dir() {
                continue;
            }
            if !scoped && bytes.starts_with(b"@") {
                out.push(path.clone());
                scopes.push(path);
            } else {
                out.push(path.join("package.json"));
                out.push(path);
            }
        }
        scopes
    };
    for scope in packages(directory, &mut out, false) {
        packages(&scope, &mut out, true);
    }
    out.sort();
    out
}

/// The hash of a directory's entries: each name, kind and (a symbolic link's) target, sorted;
/// for a `node_modules` directory, of what it covers ([`covered`]) too: each scope's and
/// package root's entries the same way, each `package.json`'s bytes. `None` when it cannot be
/// read.
pub fn listing(directory: &Path) -> Option<u128> {
    let mut hasher = Xxh3::new();
    hash_entries(&mut hasher, directory)?;
    for path in covered(directory) {
        solid_kernel::work::tick();
        hasher.update(&[0xff]);
        hasher.update(path.as_os_str().as_encoded_bytes());
        if path.is_dir() {
            hasher.update(&[1]);
            hash_entries(&mut hasher, &path)?;
        } else if let Ok(bytes) = std::fs::read(&path) {
            hasher.update(&[2]);
            hasher.update(&xxh3_128(&bytes).to_le_bytes());
        } else {
            hasher.update(&[0]);
        }
    }
    Some(hasher.digest128())
}

fn hash_entries(hasher: &mut Xxh3, directory: &Path) -> Option<()> {
    let mut entries: Vec<(Vec<u8>, u8, Vec<u8>)> = std::fs::read_dir(directory)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| {
            solid_kernel::work::tick();
            let kind = entry.file_type().ok();
            let link = kind.is_some_and(|kind| kind.is_symlink());
            let target = if link {
                std::fs::read_link(entry.path())
                    .map(|target| target.into_os_string().into_encoded_bytes())
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let kind = match kind {
                Some(kind) if kind.is_dir() => 1,
                Some(kind) if kind.is_file() => 2,
                Some(_) if link => 3,
                _ => 0,
            };
            (entry.file_name().into_encoded_bytes(), kind, target)
        })
        .collect();
    entries.sort_unstable();
    for (name, kind, target) in entries {
        hasher.update(&(name.len() as u64).to_le_bytes());
        hasher.update(&name);
        hasher.update(&[kind]);
        hasher.update(&(target.len() as u64).to_le_bytes());
        hasher.update(&target);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declaration_names() {
        for name in [
            "a.d.ts",
            "a.d.mts",
            "a.d.cts",
            "a.d.css.ts",
            "A.D.TS",
            "a.D.Mts",
            "x.d.CTS",
            // TypeScript's own rule: a `.ts` name holding `.d.`.
            ".d.ts",
        ] {
            assert!(is_declaration_name(name), "{name}");
        }
        for name in [
            "a.ts", "a.mts", "a.cts", "d.ts", "a.d.js", "a.d.mjs", "a.dts", "a.tsx", "a.d.tsx",
        ] {
            assert!(!is_declaration_name(name), "{name}");
        }
    }

    #[test]
    fn outside_paths_of_inputs() {
        let inputs = [
            "/r/src/a.ts",
            "/r/src/sub/b.ts",
            "/r/node_modules/@types/tp/index.d.ts",
            "/r/node_modules/.pnpm/x@1/node_modules/x/dist/x.d.ts",
            "/r/src/node_modules/h/index.d.ts",
            "/r/gen/g.d.ts",
            "bundled:///libs/lib.d.ts",
        ]
        .map(str::to_owned);
        let held = |path: &str| path.starts_with("/r/src/") && !path.contains("node_modules");
        let paths = outside_paths(&inputs, held);
        // Each input not held, the directories holding it below its package's root (the root
        // is in its `node_modules` directory's state) or its own directory, and the
        // `node_modules` directory beside every directory above an input.
        let expected = [
            "/node_modules",
            "/r/gen",
            "/r/gen/g.d.ts",
            "/r/gen/node_modules",
            "/r/node_modules",
            "/r/node_modules/.pnpm/node_modules",
            "/r/node_modules/.pnpm/x@1/node_modules",
            "/r/node_modules/.pnpm/x@1/node_modules/x/dist",
            "/r/node_modules/.pnpm/x@1/node_modules/x/dist/node_modules",
            "/r/node_modules/.pnpm/x@1/node_modules/x/dist/x.d.ts",
            "/r/node_modules/.pnpm/x@1/node_modules/x/node_modules",
            "/r/node_modules/@types/node_modules",
            "/r/node_modules/@types/tp/index.d.ts",
            "/r/node_modules/@types/tp/node_modules",
            "/r/src/node_modules",
            "/r/src/node_modules/h/index.d.ts",
            "/r/src/node_modules/h/node_modules",
            "/r/src/sub/node_modules",
        ];
        assert_eq!(paths, expected);
    }

    #[test]
    fn manifests_check_themselves() {
        let entries = vec![
            ("/a".to_owned(), OnDisk::Absent),
            (
                "/b".to_owned(),
                OnDisk::File(Digest {
                    len: 3,
                    hash: 0xabc,
                }),
            ),
            ("/c".to_owned(), OnDisk::Directory(7)),
        ];
        let bytes = encode_manifest(&[41, 42], &entries);
        assert_eq!(
            decode_manifest(&bytes),
            Some((vec![41, 42], entries.clone()))
        );
        for at in 0..bytes.len() {
            let mut bad = bytes.clone();
            bad[at] ^= 1;
            assert_eq!(decode_manifest(&bad), None, "{at}");
        }
        assert_eq!(decode_manifest(&bytes[..bytes.len() - 1]), None);
        // The same entries give the same generation; another state another one.
        let one = generation(1, None, &entries);
        assert_eq!(one, generation(1, None, &entries));
        assert_ne!(one, generation(2, None, &entries));
        let mut other = entries.clone();
        other[2].1 = OnDisk::Directory(8);
        assert_ne!(one, generation(1, None, &other));
        assert_ne!(one, generation(1, Some(one), &entries));
    }

    #[test]
    fn read_disk_tells_files_directories_and_nothing() {
        let dir = std::env::temp_dir().join(format!("solid-outside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("node_modules/@types/x")).unwrap();
        std::fs::write(dir.join("f.d.ts"), "abc").unwrap();
        let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let file = read_disk(&path("f.d.ts"), None, Duration::ZERO);
        assert_eq!(
            file,
            Some(OnDisk::File(Digest {
                len: 3,
                hash: xxh3_128(b"abc")
            }))
        );
        assert_eq!(
            read_disk(&path("missing/x"), None, Duration::ZERO),
            Some(OnDisk::Absent)
        );
        assert_eq!(
            read_disk(&path("f.d.ts/x"), None, Duration::ZERO),
            Some(OnDisk::Absent)
        );
        // A scope's new package changes the `node_modules` listing.
        let before = read_disk(&path("node_modules"), None, Duration::ZERO);
        assert!(matches!(before, Some(OnDisk::Directory(_))));
        std::fs::create_dir_all(dir.join("node_modules/@types/y")).unwrap();
        let after = read_disk(&path("node_modules"), None, Duration::ZERO);
        assert_ne!(before, after);
        // Just written: not settled before now, settled before a later time.
        let now = SystemTime::now();
        assert_eq!(
            read_disk(
                &path("f.d.ts"),
                Some(now - Duration::from_secs(60)),
                Duration::ZERO
            ),
            None
        );
        assert_eq!(
            read_disk(
                &path("missing"),
                Some(now - Duration::from_secs(60)),
                Duration::ZERO
            ),
            Some(OnDisk::Absent)
        );
        let later = now + Duration::from_secs(60);
        assert_eq!(
            read_disk(&path("f.d.ts"), Some(later), Duration::ZERO),
            file
        );
        assert_eq!(
            read_disk(&path("f.d.ts"), Some(later), Duration::from_secs(120)),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

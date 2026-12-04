//! A file's contents without reading it: the digest of the text last read at a path, trusted
//! while the file's metadata is what it was then ([`DiskCache::contents`]).
//!
//! A warm load used to read and hash every file to find its results in the pack. Now each read
//! records, under the file's path, its *stamp* (device, inode, mode, size, modification and
//! status-change times, to the nanosecond) with the text's [`Digest`]; the next load stats the
//! file, and an identical stamp gives the digest without the read (`Contents::Unread`: the
//! project reads the text later only if something needs it).
//!
//! # When a stamp is trusted
//!
//! An edit, a `git checkout`, an editor's save by rename, a `cp -p` or an extracted archive
//! (old modification times restored) all change the inode or the status-change time, which no
//! tool can set on a file system that keeps one: the kernel stamps it on every write, rename,
//! link or attribute change. FAT and exFAT keep none (their status-change time is the
//! modification time, which `touch -r` or `cp -p` set back), nor do NTFS through FUSE or a
//! network share, whose server sets it: a stamp is never recorded nor trusted there
//! (`statfs`, once per device), and every file is read. What a
//! stamp cannot tell apart is a write in the same clock tick as the read it was recorded with
//! (git's "racily clean" entries): file systems store times to their own granularity (from a
//! nanosecond to two seconds), and a write right after the read can leave both times as they
//! were. So a stamp is recorded only when the file's last change (the later of its two times)
//! is at least [`RACY_MARGIN`] older than the clock just before the stat: any later write then
//! stamps a later time. The margin also absorbs a file system whose clock runs behind this
//! machine's (a network share, a container's mount) by less than it. A margin set lower
//! (`SOLID_CHECK_CACHE_RACY_MS`, tests) is never taken below one clock tick, nor below two
//! seconds for times kept in whole seconds (`solid_project::outside::least_margin`): Linux
//! stamps file times from its coarse clock, up to a tick behind the one read here, so a write
//! after the read can carry an earlier time. A file changed within the
//! margin, or with a time in the future (clock skew, an archive from a machine ahead), or a
//! time of zero, is read every time until it settles. Only Unix stamps are used; elsewhere every
//! file is read as before.
//!
//! The entry checks itself (its path, the stamp's own size against the text's length, a
//! checksum): anything that does not check is a read. A stamp entry never decides results: the
//! digest only finds the file's results in the pack, which are keyed by it.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use solid_project::Contents;
use solid_project::cache::{Digest, OnDisk, Store};
use xxhash_rust::xxh3::{Xxh3, xxh3_64_with_seed};

use crate::DiskCache;

/// How much older than the clock a file's last change must be for its stamp to be recorded
/// (`SOLID_CHECK_CACHE_RACY_MS` overrides it, for tests).
pub const RACY_MARGIN: Duration = Duration::from_secs(5);

/// The stamp entry's layout version.
const VERSION: u8 = 1;

/// A directory's stamp entry's layout version.
const DIRECTORY_VERSION: u8 = 0x81;

/// What the file system says of a file, to the nanosecond.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) struct Stamp {
    dev: u64,
    ino: u64,
    mode: u32,
    size: u64,
    mtime: (i64, i64),
    ctime: (i64, i64),
}

#[cfg_attr(not(unix), allow(dead_code))]
impl Stamp {
    #[cfg(unix)]
    pub(crate) fn of(metadata: &std::fs::Metadata) -> Option<Stamp> {
        use std::os::unix::fs::MetadataExt;
        Some(Stamp {
            dev: metadata.dev(),
            ino: metadata.ino(),
            mode: metadata.mode(),
            size: metadata.size(),
            mtime: (metadata.mtime(), metadata.mtime_nsec()),
            ctime: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }

    #[cfg(not(unix))]
    pub(crate) fn of(_: &std::fs::Metadata) -> Option<Stamp> {
        None
    }

    /// Whether the file's last change is more than `margin` before `now`, never less than a
    /// clock tick, nor two seconds for times kept in whole seconds
    /// (`solid_project::outside::least_margin`; see the module documentation): a write after
    /// `now` would stamp a later time.
    fn settled(&self, now: SystemTime, margin: Duration) -> bool {
        let nanos =
            |(seconds, nanos): (i64, i64)| i128::from(seconds) * 1_000_000_000 + i128::from(nanos);
        if self.mtime.0 <= 0 || self.ctime.0 <= 0 {
            return false;
        }
        let margin =
            solid_project::outside::least_margin(margin, self.mtime.1 == 0 && self.ctime.1 == 0);
        let changed = nanos(self.mtime).max(nanos(self.ctime));
        let Ok(now) = now.duration_since(UNIX_EPOCH) else {
            return false;
        };
        changed + (margin.as_nanos() as i128) < now.as_nanos() as i128
    }

    fn write(&self, out: &mut Vec<u8>) {
        let mut bytes = [0u8; STAMP_BYTES];
        self.write_into(&mut &mut bytes[..]);
        out.extend_from_slice(&bytes);
    }

    fn write_into(&self, out: &mut &mut [u8]) {
        let mut put = |bytes: &[u8]| {
            let (head, tail) = std::mem::take(out).split_at_mut(bytes.len());
            head.copy_from_slice(bytes);
            *out = tail;
        };
        put(&self.dev.to_le_bytes());
        put(&self.ino.to_le_bytes());
        put(&self.mode.to_le_bytes());
        put(&self.size.to_le_bytes());
        for (seconds, nanos) in [self.mtime, self.ctime] {
            put(&seconds.to_le_bytes());
            put(&nanos.to_le_bytes());
        }
    }
}

/// The key of the stamp entry for `path`.
fn key(path: &str) -> u128 {
    let mut hasher = Xxh3::new();
    for field in [
        b"solid-cache file stamp".as_slice(),
        &solid_project::cache::FORMAT.to_le_bytes(),
        path.as_bytes(),
    ] {
        hasher.update(&(field.len() as u64).to_le_bytes());
        hasher.update(field);
    }
    hasher.digest128()
}

fn checksum(bytes: &[u8]) -> u64 {
    xxh3_64_with_seed(bytes, 0x5011_d0c4_c4e5_0003)
}

/// The stamp's bytes in an entry.
const STAMP_BYTES: usize = 8 + 8 + 4 + 8 + 2 * (8 + 8);

/// The stamp entry: the version, the path, the stamp, the digest, a checksum.
fn encode(path: &str, stamp: &Stamp, digest: Digest) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 8 + path.len() + STAMP_BYTES + 8 + 16 + 8);
    out.push(VERSION);
    out.extend_from_slice(&(path.len() as u64).to_le_bytes());
    out.extend_from_slice(path.as_bytes());
    stamp.write(&mut out);
    out.extend_from_slice(&digest.len.to_le_bytes());
    out.extend_from_slice(&digest.hash.to_le_bytes());
    let checksum = checksum(&out);
    out.extend_from_slice(&checksum.to_le_bytes());
    out
}

/// The digest a stamp entry records for `path` at `stamp`; `None` for another path or stamp,
/// or an entry that does not check.
fn decode(bytes: &[u8], path: &str, stamp: &Stamp) -> Option<Digest> {
    let (body, sum) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
    let rest = body.strip_prefix(&[VERSION])?;
    let rest = rest.strip_prefix((path.len() as u64).to_le_bytes().as_slice())?;
    let rest = rest.strip_prefix(path.as_bytes())?;
    let (recorded, rest) = rest.split_at_checked(STAMP_BYTES)?;
    let mut own = [0u8; STAMP_BYTES];
    let mut cursor = &mut own[..];
    stamp.write_into(&mut cursor);
    if recorded != own {
        return None;
    }
    if u64::from_le_bytes(sum.try_into().ok()?) != checksum(body) {
        return None;
    }
    let (len, hash) = rest.split_at_checked(8)?;
    let digest = Digest {
        len: u64::from_le_bytes(len.try_into().ok()?),
        hash: u128::from_le_bytes(hash.try_into().ok()?),
    };
    // The stamp's size is the file's length in bytes, which is the text's.
    (digest.len == stamp.size).then_some(digest)
}

impl DiskCache {
    /// The file at `path` for a batch load: [`Contents::Unread`] with the digest of the text
    /// last read there when its stamp (see the [module documentation](crate::files)) is the one
    /// recorded with that read, else [`Contents::Text`], read now (and its stamp recorded once
    /// the file has settled). An error when the file cannot be read (or is not UTF-8), as
    /// `std::fs::read_to_string`.
    pub fn contents(&self, path: &str) -> std::io::Result<Contents> {
        self.contents_at(path, SystemTime::now())
    }

    /// [`DiskCache::contents`] with the clock read before the stat at `now`.
    pub(crate) fn contents_at(&self, path: &str, now: SystemTime) -> std::io::Result<Contents> {
        let stamp = std::fs::metadata(Path::new(path))
            .ok()
            .and_then(|metadata| Stamp::of(&metadata))
            .filter(|stamp| self.trusts(stamp, Path::new(path)));
        if let Some(stamp) = &stamp
            && let Some(digest) = self.peek(key(path), |bytes| decode(bytes, path, stamp))
        {
            return Ok(Contents::Unread(digest));
        }
        let text = std::fs::read_to_string(path)?;
        if let Some(stamp) = stamp
            && stamp.settled(now, self.racy_margin)
            && stamp.size == text.len() as u64
        {
            self.put(key(path), encode(path, &stamp, Digest::of(&text)));
        }
        Ok(Contents::Text(text))
    }
}

/// Whether the file system holding `path` keeps a status-change time that only the kernel
/// sets, on every write, rename, link or attribute change. FAT and exFAT keep none (their
/// `st_ctime` is the modification time, which `touch -r` or `cp -p` set back), nor do NTFS
/// through FUSE or a network share (NFS, SMB: the server sets it): a stamp there may be the
/// same after an edit of the same size, so none is trusted, and every file is read.
#[cfg(unix)]
fn real_change_times(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `statfs` writes a `libc::statfs` it is given and reads the C string.
    let mut info: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(path.as_ptr(), &mut info) } != 0 {
        return false;
    }
    trusted_file_system(&info)
}

#[cfg(not(unix))]
fn real_change_times(_: &Path) -> bool {
    false
}

#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd"
))]
fn trusted_file_system(info: &libc::statfs) -> bool {
    // SAFETY: `f_fstypename` is a NUL-terminated name the kernel filled.
    let name = unsafe { std::ffi::CStr::from_ptr(info.f_fstypename.as_ptr()) };
    !matches!(
        name.to_bytes(),
        b"msdos"
            | b"exfat"
            | b"ntfs"
            | b"smbfs"
            | b"nfs"
            | b"webdav"
            | b"afpfs"
            | b"cd9660"
            | b"udf"
    ) && !name.to_bytes().starts_with(b"fuse")
        && !name.to_bytes().starts_with(b"macfuse")
}

#[cfg(target_os = "linux")]
fn trusted_file_system(info: &libc::statfs) -> bool {
    // `f_type` magic numbers (linux/magic.h).
    const UNTRUSTED: [i64; 9] = [
        0x4d44,      // MSDOS (vfat, fat)
        0x2011_BAB0, // exFAT
        0x5346_544e, // NTFS (ntfs3)
        0x6573_5546, // FUSE (exfat-fuse, ntfs-3g, sshfs)
        0x6969,      // NFS
        0x517B,      // SMB
        0xFE53_4D42, // SMB2
        0xFF53_4D42, // CIFS
        0x9660,      // ISO 9660
    ];
    #[allow(clippy::unnecessary_cast)]
    let kind = info.f_type as i64;
    !UNTRUSTED.contains(&kind)
}

#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "linux"
    ))
))]
fn trusted_file_system(_: &libc::statfs) -> bool {
    false
}

/// The key of the stamp entry for the directory at `path` ([`DiskCache::disk`]).
fn directory_key(path: &str) -> u128 {
    let mut hasher = Xxh3::new();
    for field in [
        b"solid-cache directory stamp".as_slice(),
        &solid_project::cache::FORMAT.to_le_bytes(),
        path.as_bytes(),
    ] {
        hasher.update(&(field.len() as u64).to_le_bytes());
        hasher.update(field);
    }
    hasher.digest128()
}

/// A directory's stamp entry: the version, the path, the stamps of the directory and of what
/// its listing covers (`solid_project::outside::covered`: a `node_modules` directory's scopes,
/// package roots and `package.json` files, each present or not), the listing's hash, a
/// checksum.
fn encode_directory(path: &str, stamps: &[(String, Option<Stamp>)], listing: u128) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + path.len() + stamps.len() * (STAMP_BYTES + 64));
    out.push(DIRECTORY_VERSION);
    out.extend_from_slice(&(path.len() as u64).to_le_bytes());
    out.extend_from_slice(path.as_bytes());
    out.extend_from_slice(&(stamps.len() as u64).to_le_bytes());
    for (at, stamp) in stamps {
        out.extend_from_slice(&(at.len() as u64).to_le_bytes());
        out.extend_from_slice(at.as_bytes());
        match stamp {
            Some(stamp) => {
                out.push(1);
                stamp.write(&mut out);
            }
            None => out.push(0),
        }
    }
    out.extend_from_slice(&listing.to_le_bytes());
    let checksum = checksum(&out);
    out.extend_from_slice(&checksum.to_le_bytes());
    out
}

/// The listing a directory's stamp entry records for `path` when the directory (`stamp`) and
/// everything else it recorded still have the stamps it recorded (or are still absent), each on
/// a file system whose stamps are trusted (`trusts`); `None` otherwise, or for an entry that
/// does not check.
fn decode_directory(
    bytes: &[u8],
    path: &str,
    stamp: &Stamp,
    trusts: impl Fn(&Stamp, &Path) -> bool,
) -> Option<u128> {
    let (body, sum) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
    if u64::from_le_bytes(sum.try_into().ok()?) != checksum(body) {
        return None;
    }
    let mut rest = body.strip_prefix(&[DIRECTORY_VERSION])?;
    let mut take = |n: usize| -> Option<&[u8]> {
        let (head, tail) = rest.split_at_checked(n)?;
        rest = tail;
        Some(head)
    };
    let len = u64::from_le_bytes(take(8)?.try_into().ok()?);
    if take(usize::try_from(len).ok()?)? != path.as_bytes() {
        return None;
    }
    let count = u64::from_le_bytes(take(8)?.try_into().ok()?);
    for index in 0..count {
        let len = u64::from_le_bytes(take(8)?.try_into().ok()?);
        let at = std::str::from_utf8(take(usize::try_from(len).ok()?)?).ok()?;
        let present = take(1)?[0] == 1;
        // The directory's own stamp first, then each covered path's, stat now.
        let now = if index == 0 {
            (at == path).then_some(*stamp)
        } else {
            match std::fs::metadata(at) {
                Ok(metadata) => Some(Stamp::of(&metadata)?),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(_) => return None,
            }
        };
        match (present, now) {
            (false, None) => {}
            (true, Some(now)) => {
                if !trusts(&now, Path::new(at)) {
                    return None;
                }
                let recorded = take(STAMP_BYTES)?;
                let mut own = [0u8; STAMP_BYTES];
                now.write_into(&mut &mut own[..]);
                if recorded != own {
                    return None;
                }
            }
            _ => return None,
        }
    }
    let listing = u128::from_le_bytes(take(16)?.try_into().ok()?);
    rest.is_empty().then_some(listing)
}

impl DiskCache {
    /// Whether a stamp of the file system holding `at` (device `stamp.dev`, asked once per
    /// device) can be trusted: one whose status-change time no tool can set
    /// ([`real_change_times`]).
    pub(crate) fn trusts(&self, stamp: &Stamp, at: &Path) -> bool {
        let mut devices = crate::lock(&self.devices);
        *devices
            .entry(stamp.dev)
            .or_insert_with(|| real_change_times(at))
    }

    /// [`Store::disk`] with the clock read before the stat at `now`. Without `since` (a
    /// manifest checked, a declaration file of the type layer's universe), a file whose stamp
    /// is the one recorded with its last read (the stamp entry [`DiskCache::contents`] keeps
    /// too) gives its digest unread, and a directory whose stamp, and its scopes', are the ones
    /// recorded with its last listing gives that listing unread; anything else is read (and
    /// its stamp recorded once settled). With `since` (an input recorded, or checked before an
    /// answer is kept), the same, then `None` unless its times, stat after, are settled before
    /// `since` by the racy margin (`solid_project::outside::settled_path`): what it held at
    /// `since` is what was found.
    pub(crate) fn disk_at(
        &self,
        path: &str,
        since: Option<SystemTime>,
        now: SystemTime,
    ) -> Option<OnDisk> {
        if let Some(since) = since {
            let state = self.disk_at(path, None, now)?;
            return solid_project::outside::settled_path(
                Path::new(path),
                &state,
                since,
                self.racy_margin,
            )
            .then_some(state);
        }
        let at = Path::new(path);
        let metadata = match std::fs::metadata(at) {
            Ok(metadata) => metadata,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                return Some(OnDisk::Absent);
            }
            Err(_) => return None,
        };
        // A stamp on a file system that keeps no real status-change time is never taken.
        let stamp = Stamp::of(&metadata).filter(|stamp| self.trusts(stamp, at));
        if metadata.is_file() {
            if let Some(stamp) = &stamp
                && let Some(digest) = self.peek(key(path), |bytes| decode(bytes, path, stamp))
            {
                return Some(OnDisk::File(digest));
            }
            let bytes = std::fs::read(at).ok()?;
            let digest = Digest {
                len: bytes.len() as u64,
                hash: xxhash_rust::xxh3::xxh3_128(&bytes),
            };
            if let Some(stamp) = stamp
                && stamp.settled(now, self.racy_margin)
                && stamp.size == digest.len
            {
                self.put(key(path), encode(path, &stamp, digest));
            }
            return Some(OnDisk::File(digest));
        }
        if !metadata.is_dir() {
            return Some(OnDisk::Absent);
        }
        if let Some(stamp) = &stamp
            && let Some(listing) = self.peek(directory_key(path), |bytes| {
                decode_directory(bytes, path, stamp, |stamp, at| self.trusts(stamp, at))
            })
        {
            return Some(OnDisk::Directory(listing));
        }
        // The stamps before the listing: a change while it is read moves them.
        let mut stamps: Option<Vec<(String, Option<Stamp>)>> =
            stamp.map(|stamp| vec![(path.to_owned(), Some(stamp))]);
        for covered in solid_project::outside::covered(at) {
            let Some(list) = stamps.as_mut() else {
                break;
            };
            let covered_stamp = match std::fs::metadata(&covered) {
                Ok(metadata) => match Stamp::of(&metadata) {
                    Some(stamp) if self.trusts(&stamp, &covered) => Some(Some(stamp)),
                    _ => None,
                },
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(None),
                Err(_) => None,
            };
            match (covered.to_str(), covered_stamp) {
                (Some(covered), Some(stamp)) => list.push((covered.to_owned(), stamp)),
                _ => stamps = None,
            }
        }
        let listing = solid_project::outside::listing(at)?;
        if let Some(stamps) = stamps
            && stamps.iter().all(|(_, stamp)| {
                stamp
                    .as_ref()
                    .is_none_or(|stamp| stamp.settled(now, self.racy_margin))
            })
        {
            self.put(
                directory_key(path),
                encode_directory(path, &stamps, listing),
            );
        }
        Some(OnDisk::Directory(listing))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(mtime: (i64, i64), ctime: (i64, i64)) -> Stamp {
        Stamp {
            dev: 1,
            ino: 2,
            mode: 0o100644,
            size: 3,
            mtime,
            ctime,
        }
    }

    /// The temporary directory's file system keeps real status-change times (APFS, ext4,
    /// tmpfs): its stamps are trusted.
    #[cfg(unix)]
    #[test]
    fn a_local_file_system_is_trusted() {
        assert!(real_change_times(&std::env::temp_dir()));
    }

    #[test]
    fn settled_only_past_the_margin() {
        let at = |seconds: u64, nanos: u32| UNIX_EPOCH + Duration::new(seconds, nanos);
        let margin = Duration::from_secs(5);
        let old = stamp((100, 0), (100, 0));
        assert!(old.settled(at(105, 1), margin));
        assert!(!old.settled(at(105, 0), margin));
        // The later of the two times counts: a status change (a `cp -p`, a rename) is a change.
        assert!(!stamp((10, 0), (101, 0)).settled(at(105, 1), margin));
        assert!(!stamp((101, 0), (10, 0)).settled(at(105, 1), margin));
        // No margin is never less than a clock tick: the kernel stamps times from a clock up to
        // a tick behind the one read (Linux), so a later write may carry an earlier time.
        let fine = stamp((100, 5), (100, 5));
        assert!(!fine.settled(at(100, 20_000_005), Duration::ZERO));
        assert!(fine.settled(at(100, 20_000_006), Duration::ZERO));
        // Times in whole seconds (ext3, HFS+, FAT): two seconds at least.
        assert!(!old.settled(at(102, 0), Duration::ZERO));
        assert!(old.settled(at(102, 1), Duration::ZERO));
        assert!(!stamp((100, 0), (100, 1)).settled(at(100, 20_000_000), Duration::ZERO));
        assert!(stamp((100, 0), (100, 1)).settled(at(100, 20_000_002), Duration::ZERO));
        // In the future, at zero, before the epoch: never.
        assert!(!stamp((200, 0), (200, 0)).settled(at(105, 0), margin));
        assert!(!stamp((0, 0), (100, 0)).settled(at(1000, 0), margin));
        assert!(!stamp((-5, 0), (100, 0)).settled(at(1000, 0), margin));
    }

    #[test]
    fn entries_check_themselves() {
        let one = stamp((100, 5), (100, 6));
        let digest = Digest::of("abc");
        let bytes = encode("/p/a.ts", &one, digest);
        assert_eq!(decode(&bytes, "/p/a.ts", &one), Some(digest));
        assert_eq!(decode(&bytes, "/p/b.ts", &one), None);
        for other in [
            Stamp { ino: 3, ..one },
            Stamp { dev: 9, ..one },
            Stamp {
                mode: 0o100755,
                ..one
            },
            Stamp { size: 4, ..one },
            Stamp {
                mtime: (100, 4),
                ..one
            },
            Stamp {
                ctime: (101, 6),
                ..one
            },
        ] {
            assert_eq!(decode(&bytes, "/p/a.ts", &other), None, "{other:?}");
        }
        for at in 0..bytes.len() {
            let mut flipped = bytes.clone();
            flipped[at] ^= 0x20;
            assert_eq!(decode(&flipped, "/p/a.ts", &one), None, "byte {at}");
        }
        assert_eq!(decode(&bytes[..bytes.len() - 1], "/p/a.ts", &one), None);
        assert_eq!(decode(&[], "/p/a.ts", &one), None);
        // A digest whose length is not the file's size is not taken.
        let wrong = encode("/p/a.ts", &one, Digest::of("abcd"));
        assert_eq!(decode(&wrong, "/p/a.ts", &one), None);
    }
}

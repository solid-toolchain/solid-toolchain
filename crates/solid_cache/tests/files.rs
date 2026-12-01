//! `DiskCache::contents` on real files: a file is read until it has settled, then given by its
//! digest while its metadata is unchanged, and read again after anything that changes its
//! content: an edit of the same size with its modification time put back, a replacement by
//! rename, a `chmod`, a deletion and re-creation; a file changed within the racy margin is
//! never trusted; stamps survive a flush and a reopen.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use solid_cache::DiskCache;
use solid_project::Contents;
use solid_project::cache::Digest;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("solid-cache-files-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Long enough for any file system's clock tick between a write and a later one (Linux stamps
/// times from a coarse clock, a few milliseconds).
const TICK: Duration = Duration::from_millis(30);

/// Writes `text` and waits a tick: with a margin of zero the file has settled then.
fn write(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::thread::sleep(TICK);
}

fn contents(cache: &DiskCache, path: &Path) -> Contents {
    cache.contents(path.to_str().unwrap()).unwrap()
}

fn unread(text: &str) -> Contents {
    Contents::Unread(Digest::of(text))
}

fn text(text: &str) -> Contents {
    Contents::Text(text.to_owned())
}

#[test]
fn trusted_while_unchanged_read_after_any_change() {
    let dir = dir("changes");
    let cache = DiskCache::open(dir.join("cache.pack"), u64::MAX).with_racy_margin(Duration::ZERO);
    let file = dir.join("a.ts");
    write(&file, "export const a = 1;\n");
    assert_eq!(contents(&cache, &file), text("export const a = 1;\n"));
    assert_eq!(contents(&cache, &file), unread("export const a = 1;\n"));
    assert_eq!(contents(&cache, &file), unread("export const a = 1;\n"));

    // The same size, its modification time put back (`cp -p`, an archive): the status-change
    // time moved.
    let modified = std::fs::metadata(&file).unwrap().modified().unwrap();
    write(&file, "export const b = 2;\n");
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    std::thread::sleep(TICK);
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        modified
    );
    assert_eq!(contents(&cache, &file), text("export const b = 2;\n"));
    assert_eq!(contents(&cache, &file), unread("export const b = 2;\n"));

    // Replaced by rename (an editor's atomic save), same size and time.
    let temporary = dir.join("a.ts.tmp");
    write(&temporary, "export const c = 3;\n");
    std::fs::File::options()
        .write(true)
        .open(&temporary)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    std::fs::rename(&temporary, &file).unwrap();
    std::thread::sleep(TICK);
    assert_eq!(contents(&cache, &file), text("export const c = 3;\n"));
    assert_eq!(contents(&cache, &file), unread("export const c = 3;\n"));

    // A mode change: read again (the same text, trusted again after).
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::thread::sleep(TICK);
    assert_eq!(contents(&cache, &file), text("export const c = 3;\n"));
    assert_eq!(contents(&cache, &file), unread("export const c = 3;\n"));

    // Deleted: an error; re-created with the same text: read.
    std::fs::remove_file(&file).unwrap();
    assert!(cache.contents(file.to_str().unwrap()).is_err());
    write(&file, "export const c = 3;\n");
    assert_eq!(contents(&cache, &file), text("export const c = 3;\n"));

    // Another path with the same text is its own entry.
    let other = dir.join("b.ts");
    write(&other, "export const c = 3;\n");
    assert_eq!(contents(&cache, &other), text("export const c = 3;\n"));
    assert_eq!(contents(&cache, &other), unread("export const c = 3;\n"));

    // Not UTF-8: an error, as reading it is.
    let binary = dir.join("c.ts");
    std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
    std::thread::sleep(TICK);
    assert!(cache.contents(binary.to_str().unwrap()).is_err());
    assert!(cache.contents(binary.to_str().unwrap()).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file changed within the margin (as a file saved right before the run, or one written in
/// the same clock tick as the read) is read every time and its stamp is not recorded.
#[test]
fn a_racy_file_is_never_trusted() {
    let dir = dir("racy");
    let cache = DiskCache::open(dir.join("cache.pack"), u64::MAX)
        .with_racy_margin(Duration::from_secs(3600));
    let file = dir.join("a.ts");
    std::fs::write(&file, "export const a = 1;\n").unwrap();
    for _ in 0..3 {
        assert_eq!(contents(&cache, &file), text("export const a = 1;\n"));
    }
    // Written again in the same instant, same size: still the new text, never the old digest.
    std::fs::write(&file, "export const b = 2;\n").unwrap();
    assert_eq!(contents(&cache, &file), text("export const b = 2;\n"));
    assert!(cache.is_empty(), "no stamp recorded");

    // The default margin: a file just written is not trusted either.
    let cache = DiskCache::open(dir.join("default.pack"), u64::MAX);
    std::fs::write(&file, "export const c = 3;\n").unwrap();
    assert_eq!(contents(&cache, &file), text("export const c = 3;\n"));
    assert_eq!(contents(&cache, &file), text("export const c = 3;\n"));
    assert!(cache.is_empty());

    // A modification time in the future (clock skew): never trusted.
    let cache = DiskCache::open(dir.join("future.pack"), u64::MAX).with_racy_margin(Duration::ZERO);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(std::time::SystemTime::now() + Duration::from_secs(3600))
        .unwrap();
    std::thread::sleep(TICK);
    assert_eq!(contents(&cache, &file), text("export const c = 3;\n"));
    assert_eq!(contents(&cache, &file), text("export const c = 3;\n"));
    assert!(cache.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stamps_survive_a_flush() {
    let dir = dir("flush");
    let pack = dir.join("cache.pack");
    let file = dir.join("a.ts");
    write(&file, "export const a = 1;\n");
    let cache = DiskCache::open(&pack, u64::MAX).with_racy_margin(Duration::ZERO);
    assert_eq!(contents(&cache, &file), text("export const a = 1;\n"));
    assert!(cache.flush().unwrap().written);
    let cache = DiskCache::open(&pack, u64::MAX).with_racy_margin(Duration::ZERO);
    assert_eq!(contents(&cache, &file), unread("export const a = 1;\n"));
    // A stamp lookup is not a result's hit or miss.
    assert_eq!(cache.hits_and_misses(), (0, 0));
    assert!(!cache.flush().unwrap().written, "nothing new");
    // Edited between the runs.
    write(&file, "export const b = 22;\n");
    let cache = DiskCache::open(&pack, u64::MAX).with_racy_margin(Duration::ZERO);
    assert_eq!(contents(&cache, &file), text("export const b = 22;\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

//! `DiskCache::contents` on real files: a file is read until it has settled, then given by its
//! digest while its metadata is unchanged, and read again after anything that changes its
//! content: an edit of the same size with its modification time put back, a replacement by
//! rename, a `chmod`, a deletion and re-creation; a file changed within the racy margin is
//! never trusted; stamps survive a flush and a reopen. `Store::disk` the same way, for files
//! and directory listings.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use solid_cache::DiskCache;
use solid_project::Contents;
use solid_project::cache::{Digest, OnDisk, Store};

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

fn disk(cache: &DiskCache, path: &Path) -> Option<OnDisk> {
    cache.disk(path.to_str().unwrap(), None)
}

/// `Store::disk` (#164): a file by its text's digest (from the stamp `contents` keeps too, once
/// settled), a directory by its listing (a `node_modules` directory's scopes' entries too),
/// nothing as absent; each changes with what it holds, whether or not the stamp was recorded.
#[test]
fn disk_states_follow_files_and_listings() {
    let dir = dir("disk");
    let cache = DiskCache::open(dir.join("cache.pack"), u64::MAX).with_racy_margin(Duration::ZERO);
    let file = dir.join("a.d.ts");
    write(&file, "export type H = string;\n");
    let state = Some(OnDisk::File(Digest::of("export type H = string;\n")));
    assert_eq!(disk(&cache, &file), state);
    // The stamp recorded is the one `contents` reads: the file is now known unread.
    assert_eq!(contents(&cache, &file), unread("export type H = string;\n"));
    assert_eq!(disk(&cache, &file), state);
    // The same size, its modification time put back: the status-change time moved.
    let modified = std::fs::metadata(&file).unwrap().modified().unwrap();
    write(&file, "export type H = number;\n");
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    std::thread::sleep(TICK);
    assert_eq!(
        disk(&cache, &file),
        Some(OnDisk::File(Digest::of("export type H = number;\n")))
    );
    assert_eq!(
        disk(&cache, &dir.join("missing.d.ts")),
        Some(OnDisk::Absent)
    );
    assert_eq!(disk(&cache, &file.join("x")), Some(OnDisk::Absent));

    // A `node_modules` directory: a package added, a scope's package added, a link moved.
    let modules = dir.join("node_modules");
    std::fs::create_dir_all(modules.join("@types/a")).unwrap();
    std::fs::create_dir_all(dir.join("store/x@1")).unwrap();
    std::fs::create_dir_all(dir.join("store/x@2")).unwrap();
    std::os::unix::fs::symlink("../store/x@1", modules.join("x")).unwrap();
    std::thread::sleep(TICK);
    let mut seen = vec![disk(&cache, &modules)];
    assert!(matches!(seen[0], Some(OnDisk::Directory(_))));
    assert_eq!(
        disk(&cache, &modules),
        seen[0],
        "unchanged, from the stamps"
    );
    // What a package's lookup may find, whether or not a program read a file of it (#165
    // B1): its root's entries, its `package.json`.
    let changes = 7;
    for change in 0..changes {
        match change {
            0 => std::fs::create_dir(modules.join("tp")).unwrap(),
            1 => std::fs::create_dir(modules.join("@types/tp")).unwrap(),
            2 => {
                std::fs::remove_file(modules.join("x")).unwrap();
                std::os::unix::fs::symlink("../store/x@2", modules.join("x")).unwrap();
            }
            // An untyped package gains its types; then a `package.json`, edited in place at
            // the same size; and a scoped package's.
            3 => std::fs::write(modules.join("tp/index.d.ts"), "export {};\n").unwrap(),
            4 => std::fs::write(modules.join("tp/package.json"), r#"{"types":"a"}"#).unwrap(),
            5 => std::fs::write(modules.join("tp/package.json"), r#"{"types":"b"}"#).unwrap(),
            _ => std::fs::write(modules.join("@types/tp/package.json"), "{}").unwrap(),
        }
        std::thread::sleep(TICK);
        let state = disk(&cache, &modules);
        assert!(!seen.contains(&state), "change {change}: {state:?}");
        assert_eq!(disk(&cache, &modules), state, "change {change}: again");
        seen.push(state);
    }
    // Through a flush and a reopen.
    cache.flush().unwrap();
    let reopened =
        DiskCache::open(dir.join("cache.pack"), u64::MAX).with_racy_margin(Duration::ZERO);
    assert_eq!(disk(&reopened, &modules), seen[changes]);

    // Recorded for an answer whose reader started at `since`: only what was there before.
    let since = std::time::SystemTime::now();
    let path = file.to_str().unwrap();
    assert!(cache.disk(path, Some(since)).is_some());
    std::fs::write(&file, "export type H = boolean;\n").unwrap();
    assert_eq!(cache.disk(path, Some(since)), None);
    std::thread::sleep(TICK);
    assert!(
        cache
            .disk(path, Some(std::time::SystemTime::now()))
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

# solid_cache

## Purpose

The project host's persistent cache (ARCHITECTURE.md D10, *Disk cache*): `DiskCache`, a
`solid_project::cache::Store` kept in one *pack* file per project, so a cold `solid-check` or
`solid-lsp` start over an unchanged project takes each file's results (its import records,
summary, single-file diagnostics and uses), the packages' summaries and the type layer's
answers (ARCHITECTURE.md D12: a warm run never starts the type checker) from disk instead of
parsing, analyzing and typing them again. The keys and the entries are the host's
(`solid_project::cache`, `solid_resolve::Packages`; a key includes the build's front ends, so a
`.tsrx` file's entries are invalidated by a build without TSRX or on another TSRX engine
revision); this crate keeps bytes by key.

## Layer

Project host, beside `solid_resolve`: it does I/O (`solid_project` stays I/O-free) and knows
nothing of what an entry holds. Used by the hosts: `solid-check` (`crates/solid_check_cli`)
and `solid-lsp` (`crates/solid_lsp`).

## Depends on / Used by

- **Depends on:** `solid_project` (the `Store` trait), `xxhash-rust` (xxh3), `rustc-hash`.
- **Used by:** `solid_check_cli`, `solid_lsp`.

## Key types and entry points

- `DiskCache::open(path, max_bytes)` reads the pack at `path` (missing, unreadable, corrupt
  or another version: empty); `DiskCache::for_root(root)` opens the project's pack in its
  cache directory; `get`/`put` (`Store`), from any thread; `flush()` writes it (`Flushed`:
  whether written, entries, bytes, evicted); `hits_and_misses()`.
- `cache_dir(root)`, `pack_path(dir, root)`, `max_bytes_from_env()`, `DEFAULT_MAX_BYTES`,
  `MAX_AGE`, `PACK_VERSION`.

## Files by metadata

`DiskCache::contents(path)` gives a batch load a file (`solid_project::Contents`) without
reading it when it can: each read records, under the path, the file's *stamp* (device, inode,
mode, size, modification and status-change times to the nanosecond) with the text's
`solid_project::cache::Digest`, and a later stat with the same stamp returns
`Contents::Unread(digest)`, which finds the file's results in the pack; anything else reads the
file (`Contents::Text`). An edit, a checkout, an editor's save by rename, a `cp -p` or an
archive that puts old modification times back all change the inode or the status-change time,
which the kernel sets on every change. Not on FAT, exFAT, FUSE or network file systems, whose
status-change time is set from outside: no stamp is recorded or trusted there (`statfs`, once
per device), and every file is read. What a stamp cannot see is a write in the same clock
tick as the read it was recorded with (git's "racily clean" case), so a stamp is recorded only
when the file's last change is more than `RACY_MARGIN` (5 s; `SOLID_CHECK_CACHE_RACY_MS`, for
tests, lowers it in a debug build only, never below a clock tick) older than the clock before
the stat: a later write then stamps a later time, and the
margin absorbs a file system clock behind this machine's by less than it. A file changed within
the margin, with a time in the future or at zero is read every time until it settles. Unix
only (elsewhere every file is read). A stamp lookup is not counted as a hit or a miss.
Warm, codeimage's walk takes 7.8 ms against 14.5 when it read every file (ARCHITECTURE.md D10,
*Warm runs without reading every file*). Entries
check their path, the stamp's size against the digest's length, and a checksum.

## Where

`cache_dir(root)`: `SOLID_CHECK_CACHE_DIR` when set; else `<root>/node_modules/.cache/solid-check`
when the project root has `node_modules` (the convention of JavaScript tools' per-project caches:
ignored by version control, removed with the dependencies, shared by every tool run on that
checkout); else the platform's cache directory (`~/Library/Caches/solid-check`,
`$XDG_CACHE_HOME/solid-check` or `~/.cache/solid-check`, `%LOCALAPPDATA%\solid-check`). In
it, one pack per project root, named by a hash of the root's real path (`pack_path`), so
projects sharing the platform directory keep separate packs.

## The pack

`solid-cache-pack`, the layout version (`PACK_VERSION`), the entry count, each entry (128-bit
key, last use in seconds since the epoch, length, bytes) sorted by key, and an xxh3-64
checksum of all of it. Read whole at open (codeimage's 1,222 files: 0.6 MB, read and checked in
about a millisecond); every `get` is then a lookup in memory.

## Invariants

- **Atomic.** A flush writes a temporary file in the pack's directory and renames it over the
  pack: a reader sees the old pack or the new one, never part of one.
- **Concurrent processes** (the CLI and the language server at once, CI jobs): a flush merges
  the pack on disk when another process replaced it since this one read it (by length and
  modification time), so neither drops the other's entries except in the instant between that
  read and the rename. An entry lost that way is computed again next time; no result depends
  on an entry being there.
- **Corrupt or old is empty.** A wrong magic, version, length or checksum reads as an empty
  pack, replaced by the next flush. Each entry also carries its own checksum and the path and
  text it is for (`solid_project::cache`), so a damaged or colliding entry is a miss.
- **Bounded.** A flush drops entries unused for `MAX_AGE` (30 days), then the least recently
  used until the entries fit in the bound (`DEFAULT_MAX_BYTES`, 128 MiB, or
  `SOLID_CHECK_CACHE_MB`), and deletes other projects' packs unused for `MAX_AGE` and
  temporary files over an hour old. A read entry's last use is written back once it is a day
  old, so a warm run with nothing new does not rewrite the pack.
- **Invisible.** Results with a warm cache equal a cold run (`solid_project/tests/cache.rs`
  over every repository and corpus input; the CLI's and the language server's tests across
  edits between runs).

## Tests

`tests/files.rs` (Unix): a file read until settled, then given by digest; read again after an
edit of the same size with its modification time put back, a replacement by rename, a mode
change, a deletion and re-creation; another path with the same text its own entry; a non-UTF-8
file an error; a file changed within the margin (written twice at once, the default margin, a
future time) never trusted and its stamp not recorded; stamps across a flush and a reopen.
`src/files.rs` unit tests: the margin's bounds (strict, the later of the two times, the
future, zero) and every one-bit flip, other stamp field or other path refused.

`tests/pack.rs`: entries across a flush and a reopen, no write when nothing changed; empty,
foreign, truncated, extended, bit-flipped and other-version packs read as empty and are
replaced; a flush merging another writer's entries; the size bound evicting the least
recently used; eight writers and four readers on one pack at once (every pack read decodes,
every entry read is what was written under its key, no temporary file left); separate packs
per root; a store shared by threads.

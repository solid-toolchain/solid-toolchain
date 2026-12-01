# solid_cache

## Purpose

The project host's persistent cache (ARCHITECTURE.md D10, *Disk cache*): `DiskCache`, a
`solid_project::cache::Store` kept in one *pack* file per project, so a cold `solid-check` or
`solid-lsp` start over an unchanged project takes each file's results (its import records,
summary, single-file diagnostics and uses) and the packages' summaries from disk instead of
parsing and analyzing them again. The keys and the entries are the host's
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

`tests/pack.rs`: entries across a flush and a reopen, no write when nothing changed; empty,
foreign, truncated, extended, bit-flipped and other-version packs read as empty and are
replaced; a flush merging another writer's entries; the size bound evicting the least
recently used; eight writers and four readers on one pack at once (every pack read decodes,
every entry read is what was written under its key, no temporary file left); separate packs
per root; a store shared by threads.

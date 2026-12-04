# solid_types

## Purpose

The type layer of `solid-check` and `solid-lsp` (ARCHITECTURE.md D12). Where the compiler's
facts and the module summaries cannot decide a case, a rule asks one narrow question at an
identifier's token (`solid_check::types`): is this one of Solid's accessors, is this `.map` an
array's. This crate answers a batch of them through TypeScript 7's API (the documented methods
of `tsrs --api`), served by the backend the binary links: tsrs in process
(`solid_types_tsrs`, in the types workspace `tools/types`). This crate never depends on tsrs.

It serves only the Solid rules. Generic type-aware TypeScript rules (typescript-eslint's
`no-floating-promises` and the rest) are `oxlint --type-aware`'s, whose backend is tsrs's own
`tsrs-lint` (tsrs ≥ 0.23): run it beside `solid-check`.

## Layer

Tools, above the project host: it implements `solid_project::TypeOracle` (the host stays
I/O-free and holds which files ask, the staleness and the disk cache). The binaries
(`solid_check_cli`, `solid_lsp`) depend on it; the compiler, the napi host and the Vite plugin
do not.

## Depends on / Used by

- **Depends on:** `solid_check` (the questions and answers), `solid_project` (the oracle trait,
  the batch), `solid_kernel`; with feature `tsrx` (on with `solid_check_cli`'s and
  `solid_lsp`'s), `solid_tsrx_mapper` (`.tsrx` positions mapped into the mapper's virtual TSX). Not on tsrs: tsrs pins exact versions of crates the compiler
  shares (`unicode-id-start = "=1.1.2"`), so it lives in the types workspace
  (`tools/types/solid_types_tsrs`, its own `Cargo.lock`, ARCHITECTURE.md D12), which links it
  into the binaries with `link`.
- **Used by:** `solid_check_cli` and `solid_lsp` (the oracle; their main-workspace binaries link
  no backend and answer from the facts), `solid_types_tsrs` (the backend).

## Key types and entry points

- `ApiClient`: one API request, a method name and its JSON parameters in, the JSON result out.
  The only boundary: `solid_types_tsrs::InProcess` calls `tsrs_api::Session::handle_request`,
  the handler `tsrs --api` serves, over tsrs's bundled libraries and the real file system. A
  sidecar (`tsrs --api` over stdio) would be another `ApiClient`.
- `Backend` (an identity, part of every cached answer's key, and a `connect` function),
  `link(backend)` (a binary's `main`, before anything asks), `linked()`.
- `TsrsOracle`: the oracle. `TsrsOracle::linked(cwd)` (`None` in a binary without a backend) creates
  its client on the first batch that asks something, keeps one snapshot updated per batch
  (`openFiles` for the asked files, `fileNotifications` for the changed ones, a `fileSystem`
  layer for an editor's unsaved texts, opened in the same update so the layer is read),
  compares the edited files' declaration emit before and after the update (the project's
  staleness cutoff), and answers each file's questions (`getTypesAtPositions` /
  `getSymbolsAtPositions` at UTF-16 offsets, then `getAliasSymbolOfType` /
  `getParentOfSymbol`). `stats`: whether the session started, its start time, questions,
  answers by outcome, skipped requests, time in the API. `SOLID_TYPES_DEBUG=1` prints each
  question and its answer.
- `environment(identity, paths, files)`: the hash of what answers depend on besides the source
  texts (the configurations, the lockfile, the `.d.ts` files, the set of source paths);
  `is_environment_file(name)`.
- (`TSRS_VERSION` is `solid_types_tsrs`'s.)

## The answers

- `Ask::Accessor`: yes when the type's alias is `Accessor`, `SourceAccessor`, `Resource` or
  `InitializedResource` declared in `solid-js` or `@solidjs/signals` (by the declaring file's
  path under `node_modules`, any package manager's layout); no for anything else (a structural
  `() => T`, another alias, no type); unknown for `any`.
- `Ask::ArrayMap`: yes when the symbol at the `map` token is declared in tsrs's bundled
  `lib.*.d.ts` and its parent is `Array` or `ReadonlyArray` (unions of arrays, `readonly`
  arrays, tuples, optional chains included); no for another `map` (a custom collection, a typed
  array); unknown when there is no symbol (`any`, an import of a package that is not installed).
- `Ask::Unnarrowed` and `Ask::ArrayOrTuple(n)` (no-destructure's array-pattern fix, #154): the
  type at the token (`getTypesAtPositions`, the read's narrowed type) against the type of the
  symbol there (`getSymbolsAtPositions`, `getTypeOfSymbol`: its declared type). Another type:
  no (the read is narrowed; a later read, where nothing narrows, has the declared one). The
  same: `Unnarrowed` yes; `ArrayOrTuple(n)` yes when every member of the type (a union's, or
  itself) is an array (`isArrayType`: the standard library's `Array` or `ReadonlyArray`) or a
  tuple (`isTupleType`) whose target's `fixedLength` is at least `n`; no when a tuple is too
  short (or has a rest element) for `n`; unknown for any other member (`any`, `unknown`, a type
  parameter, an intersection, a subclass, `Iterable`, `ArrayLike`, a `Set`, a string). Asked
  through the file's default project, like the questions above, so an answer is cached under
  the same key (the closure, the environment, the outside inputs' generation: the project is
  among `TypeReply::inputs`'s), never the membership one.
- A file no program can type answers unknown throughout; one no project holds at all (a
  `.tsrx` file no `tsconfig` maps: tsrs refuses the whole snapshot for it) is left out of the
  snapshot, and the rest is opened. An error (a failed request, a session that cannot be
  created) fails the batch: the host falls back to the facts.
- `.tsrx` (feature `tsrx`): the program holds the content mapper's virtual TSX (the backend
  serves `solid_tsrx_mapper` in process for a `tsconfig` whose `contentMappers` names it), so
  each question's span is mapped into that text through the mapper's verbatim runs
  (`solid_tsrx_mapper::virtual_starts`, the same `transform_tsrx` the mapper answers with); a
  token no run copies whole (generated code) is unknown, not asked.

## Invariants

- Only the documented API methods; no internal checker API of tsrs.
- No session for a run that asks nothing.
- Unknown is never reported as no: an untyped value leaves the rule's fast-facts result.

## Tests

`src/lib.rs` (UTF-16 offsets, Solid's declaration paths); in the types workspace,
`solid_types_tsrs` (the pinned version held to `tools/types/Cargo.lock`) and its
`tests/tsrs.rs` (the real tsrs in process, on a scratch project
with a minimal `solid-js` type package): a custom primitive's accessor proven and fixed, a
`() => T` and a custom collection's `.map` disproven, a dependency's body edit skipped by the
declaration signature and its type change asking again, an unsaved text typed from its
overlay, a `.tsrx` component typed through the content mapper as its `.tsx` equivalent is (and
the fast facts kept where no `tsconfig` maps `.tsrx`). `solid_project/tests/types.rs` covers the store's side with a fake oracle, the CLI's
and the server's tests the hosts.

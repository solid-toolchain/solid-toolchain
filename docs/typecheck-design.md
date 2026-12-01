# Type checking `.tsrx` (and `.rx`) with tsrs content mappers

Status: steps 1–6 of §6.1 built and measured, 2026-12-01 (see §7, "What was built"; step 6 in
§7.5); steps 7–8 are open. The design text below is unchanged from 2026-11-30 except where §7
notes a deviation.
The goal is the fastest
`.tsrx` type check we can ship: **tsrs** (oxc's Rust port of TypeScript 7) reads `.tsrx` files
through a **content mapper**, a separate process that hands it TSX plus a span map back to the
`.tsrx`. The same mapper design should later serve ReactiveScript's `.rx`.

Sources read, all read-only:

| Source | Revision | Short name used below |
| --- | --- | --- |
| tsrs, `~/.cargo/git/checkouts/tsrs-f42d5ac8becb56bd/db57178` (Apache-2.0) | `db57178`, v0.19.0 | `tsrs:` |
| this repo | `origin/main` `3795abc` | (no prefix) |
| ReactiveScript, `/Users/thomas/dev/reactivescript` | `034c027d` (CP-8g), branch `rx-reviewL` `4448e43f` | `rx:` |
| rsvelte, `/Users/thomas/dev/rx-arch.noindex/rsvelte` | `adf2fafdd5` | `rsvelte:` |

**[verified]** means I read it in the code or docs at those revisions, cited as `file:line`.
**[inferred]** means I reasoned it out and have not run it. Nothing in this document was run.

---

## 1. The content mapper protocol in tsrs today

### 1.1 Declaration and spawning [verified]

- **tsconfig.** A top-level `contentMappers` entry: `{ "package", "extensions", "outputExtensions"?,
  "options"? }` (`tsrs:crates/tsrs_tsoptions/src/contentmappers.rs:24` `Definition`; example
  `tsrs:testdata/contentmapper/types/tsconfig.json`). `options` is raw JSON, passed through to the mapper.
- **Package manifest.** The mapper's npm `package.json` declares `typescript.contentMapper`:
  `exec` (a non-empty argv, required), `compilerOptions` (names of the options the mapper depends on),
  `dynamicConfig`, `outputExtensions` (`contentmappers.rs:39` `Manifest`, parsed at `:285`). Its
  identity is `name@version` (`contentmappers.rs`, `Mapper::identity`). The transform identity
  hashes that identity, the declared options and the output contract, and it invalidates tsrs's
  transformed-file and incremental caches (`Mapper::transform_identity`). **Changing the mapper's
  output therefore requires changing its version.**
- **Spawn.** `--runExternalCode` is required. Without it you get `TS18068` and no host is created at
  all (`tsrs:notes/contentmappers.md:86-94`). The command is `exec`, run with the package
  directory as its working directory. A bare name is looked up in `PATH`. A relative path is
  joined to the package directory (`tsrs:crates/tsrs_contentmapper/src/process.rs:55,68`).
  Mappers with the same identity share one process for the whole run, across projects
  (`tsrs:crates/tsrs_contentmapper/src/hostimpl.rs:1706-1707`).
- **Virtual file names.** The virtual file is `<file><ext>`, for example `App.tsrx.tsx`
  (`tsrs:crates/tsrs_contentmapper/src/transform.rs:62`). Supplemental outputs are named
  `<file>.<n><ext>` (`transform.rs:100`). The allowed extensions are `.js .jsx .mjs .cjs .ts .tsx
  .mts .cts .json` (`contentmappers.rs:63`).

### 1.2 Wire format and messages [verified]

Messages are JSON-RPC 2.0 over the child's stdin and stdout with `Content-Length` frames. Stderr is
discarded unless the `TS_CONTENT_MAPPER_DEBUG` logger is on
(`tsrs:crates/tsrs_execute/src/tsc/compile.rs:70`). The method names are at `hostimpl.rs:42-45`.
The best spec of the message shapes is the hand-written (de)serializers in `hostimpl.rs` together
with the test mappers in `tsrs:crates/tsrs_contentmappertest/src/*`.

| Method | Params (host → mapper) | Result (mapper → host) |
| --- | --- | --- |
| `initialize` | `{ locale?, positionEncodings: ["utf-8","utf-16"] }` (`hostimpl.rs:71-89`, sent at `:2082`) | `{ positionEncoding: "utf-8"\|"utf-16", diagnosticSource }` (`:122-152`). The source must be non-empty and must not be `typescript`, `tsc` or a TS extension (`:2102-2133`). There is a 5 s timeout (`:35-38`, `:1269`) |
| `openProject` | `{ configFileName, projectHandle, options?, compilerOptions }` (`:163-197`). `compilerOptions` carries only the options the manifest declares | `{ configIdentity, watchedFiles?, optionDiagnostics? }` (`:209-247`). `{}` is accepted (`tsrs:testdata/contentmapper/header-mapper/mapper.mjs:42`) |
| `transform` | `{ fileName, content, projectHandle }` (`:350-377`) | `TransformResult` (`:672`): `{ text, extension, mappings?, diagnosticDirectives?, diagnostics?, supplemental? }`. `supplemental[]` holds objects of the same `MappedOutput` shape (`:388-426`, `:647`) |
| `closeProject` | `{ projectHandle }` (`:305-312`) | `null` |

- **`diagnostics[]`** are errors the mapper authors itself: `{ messageText, start, length, code }`
  in **original** coordinates (`hostimpl.rs:735-764`). They are reported as errors under
  `diagnosticSource` (`:2176-2198`).
- **`diagnosticDirectives`** hold `[originalStart, originalLength, virtualStart, virtualEnd,
  policy, unusedIndex?]`, where the policy is Ignore or Expect. They suppress TS diagnostics in
  virtual ranges, which is how a framework implements `@ts-expect-error`-like comments
  (`hostimpl.rs:564-640`).
- **The reference mapper** is a 71-line Node mapper used by tsrs's e2e test
  (`tsrs:testdata/contentmapper/header-mapper/mapper.mjs`). It is the smallest complete
  implementation.

### 1.3 Span maps [verified]

`mappings` is an array of tuples `[virtualStart, virtualLength, originalStart, originalLength,
kind, features?]` (`tsrs:crates/tsrs_spanmap/src/spanmap.rs:1125-1129` unmarshal, `:1210-1226`
marshal). A tuple with 5 elements means all features.

- **Kinds** (`spanmap.rs:24-37`):
  - `0 VERBATIM`: equal length and equal bytes, mapped 1:1.
  - `1 ATOM`: the whole virtual span maps to the whole original span, and interior positions clamp
    to its ends. Use it for renamed or reshaped code.
  - `2 ALIAS`: atom geometry, but the two texts name the same entity, so diagnostic messages may
    show the original name.
- **Features** (`spanmap.rs:46-68`) is a bitmask of 20 language-service features: hover,
  completion, rename and so on. **Diagnostics cannot opt out**, and text edits additionally need
  verbatim geometry.
- **Validation** runs on every result (`spanmap.rs:243-296`, called at
  `tsrs:crates/tsrs_contentmapper/src/transform.rs:54`). Segments must be ordered and disjoint
  **in virtual space**. Original ranges may overlap or run out of order, so one authored range can
  be projected twice. Lookups return several matches (`original_to_virtual_positions`,
  `spanmap.rs:641`). Ranges must be in bounds, the kind and features must be known, and verbatim
  bytes must match exactly, otherwise `TS18073`. Positions are also rejected if they split a code
  point (`hostimpl.rs:2433-2440`). Gaps are allowed and mean synthesized text. An absent or empty
  map means a fully synthesized file (`hostimpl.rs:2218-2224`).
- **Fidelity** of a mapped span (`spanmap.rs:83`) is one of:
  - `Exact`: inside one verbatim segment.
  - `Atom`: inside one atom segment.
  - `Approximate`: crosses segments, so its ends are clamped.
  - `None`: synthesized.
- **Where diagnostics land.**
  - A compiler diagnostic in a mapped file is remapped to the original text.
  - If its fidelity is `None`, it is shown against the **virtual** text with the note "This location
    is in virtual code produced by the content mapper …"
    (`tsrs:crates/tsrs_compiler/src/diagnosticwriter.rs:98-124`, `:147-150`).
  - **Consequence for us:** every error that can occur in generated code (helper imports,
    scaffolding) needs an atom back to the authored construct, or users will see virtual TSX.
- **Position encoding.** The mapper chooses UTF-8 or UTF-16 in `initialize`. tsrs converts UTF-16
  to its own UTF-8 byte offsets (`hostimpl.rs:2381-2440`). UTF-8 needs no conversion on either
  side.

### 1.4 Lifecycle, concurrency, failure [verified unless marked]

- **Lifecycle.** The process is spawned lazily on the first `transform` that needs it, then
  `initialize` runs (`hostimpl.rs:1193-1316`). `openProject` runs once per project lease, then
  `transform` once per mapped file per program build, then `closeProject`. The host is closed
  explicitly, which closes stdin, kills the process and waits at most 1 s
  (`tsrs:notes/contentmappers.md:153-155`, `:218-222`).
- **Concurrency.**
  - **Mapped files are transformed on the file loader's worker pool.** `transform` is called
    concurrently from several threads over one async connection
    (`tsrs:notes/contentmappers.md:53-56`; `tsrs:crates/tsrs_compiler/src/fileloader.rs:84`).
  - Calls are matched to responses by id through a pending map
    (`tsrs:crates/tsrs_ipc/src/conn_async.rs:37-44`), so **a mapper may answer out of order**.
    [inferred from the pending map; tsrs's in-process test mappers handle each request on its own
    thread, `conn_async.rs:26`.]
  - A mapper that answers serially, like rsvelte's and ReactiveScript's, works, but it serializes
    the parse phase.
- **Failure budget.** A failed transform (an RPC error or an invalid result) produces a diagnostic
  for that file and counts toward a budget of **5**. After that, the mapper is unavailable and
  further files are added empty (`fileloader.rs:40`, `:607-618`, `:994-1028`). An `initialize`
  failure disables the mapper at once.
- **Timings.** tsrs records spawn, initialize, openProject, transform and request-wait time per
  mapper (`tsrs:notes/contentmappers.md:177-179`). These appear in the statistics table
  (`tsrs:crates/tsrs_execute/src/tsc/statistics.rs:224-250`) [inferred: shown with
  `--extendedDiagnostics`].
- **Not ported (phase 2).**
  - The language server and the API project system do not run mappers. A file with a mapper's
    extension takes `ErrProjectUnavailable` (`tsrs:notes/contentmappers.md:60-68`).
  - `tsrs --api --runExternalCode` accepts the flag and does nothing more
    (`tsrs:crates/tsrs_api/src/session.rs:160-163`).
  - The LSP validates `custom/setContentMapperContributions` but does not execute mappers
    (`tsrs:docs/COMPATIBILITY.md:61`).
- **[inferred, from rsvelte's README, not checked in tsrs]** tsrs strips a leading BOM before
  sending `content` (`rsvelte:crates/languages/typescript/content_mapper/README.md`).

### 1.5 Prior art [verified]

- **rsvelte** has a Rust mapper (`rsvelte:crates/languages/typescript/content_mapper/src/lib.rs`)
  that answers serially, uses UTF-8, and writes copies as VERBATIM and atoms as ATOM
  (`…/mappings.rs`). It serves a **precomputed store** named by `contentMappers[].options.projections`
  (`…/precomputed.rs`), because its projections are made by a host that ran first.
- **ReactiveScript CP-8g** (`rx:034c027d`) has the same shape: `rxc project --store` writes the
  store and `rxc mapper` serves it (`rx:compiler/src/mapper.rs`). Its segments flatten nested
  ranges to satisfy the disjointness rule (`mapper.rs:7-86`).
  - It is measured on 121 units: 97 errors, identical to rx-tsc's place for place.
  - Times: store 0.78 s + tsrs 3.38 s wall, against rx-tsc 21.3 s (`rx:spec/11-compiler.md`
    CP-8g). rx-tsc itself drives tsrs through `tsrs/sync`'s API with in-memory files
    (`rx:tooling/rx-language-server/src/checker.js`).
  - The ~5x therefore compares "Node rx-tsc + API + its own checks" against "store + tsrs CLI",
    **not** tsrs against tsc.

---

## 2. A mapper for `.tsrx`

### 2.1 Shape

**Recommended: a new crate `crates/solid_tsrx_mapper`** with two parts:

- a **library**: the protocol, framing and segment building;
- a **binary**, `solid-tsrx-mapper`.

It depends on `solid_tsrx_typecheck` directly, with no Node and no N-API.

**No store is needed.** `project_tsrx_for_typecheck(source, { filename })` is a function of one
file's text (`crates/solid_tsrx_typecheck/src/lib.rs:118-165`). Unlike `.rx`, a `.tsrx`
projection does not read its imports, so `transform` can project on demand from `content`. This
is the main simplification over rsvelte and ReactiveScript.

The protocol layer should be **our own code over `serde_json`**. It is about 300 lines, following
rsvelte's `lib.rs`. **Do not depend on tsrs crates** (see §6.2).

### 2.2 `transform` → our API

```
transform{fileName, content, projectHandle}
  → project_tsrx_for_typecheck(content, {filename: fileName})     // UTF-8 byte offsets already
  → Ok(p):  { text: p.code, extension: ".tsx",
              mappings: segments(p), diagnostics: [] }               // p.error == None
  → Ok(p):  { text: p.code, extension: ".tsx",                      // the editor recovery,
              mappings: segments(p), diagnostics: [p.error] }        // the compile's error (§7.5)
  → Err(e): { text: <stub module>, extension: ".tsx", mappings: [],
              diagnostics: [{messageText, start, length, code}] }   // original coordinates
```

- **Encoding.** Answer `initialize` with `positionEncoding: "utf-8"` and
  `diagnosticSource: "solid-tsrx"`. The crate is UTF-8 natively, so
  `solid_tsrx_typecheck::utf16` (`crates/solid_tsrx_typecheck/src/utf16.rs`) is **not** used.
  Fewer conversions, and tsrs needs none either (§1.3).
- **Segments, step 1 (no crate changes).**
  - Each `TsrxTypecheckMapping { source_start, generated_start, length }` becomes
    `[generated_start, length, source_start, length, 0]`. These are equal-text runs, so they pass
    the verbatim check by construction (`crates/solid_tsrx_typecheck/src/source_map.rs:84-90`).
  - Sort by `generated_start`. Assert that the runs are disjoint, and drop overlaps with a counter,
    as `rx:mapper.rs` does. [inferred: `exact_mappings` should already be disjoint; it does not
    say so, so the mapper checks it.]
- **Segments, step 2 (fast path and atoms; §3.3).** Teach `ProjectionMap` to record **atoms**:
  - every generated construct (`<__tsrx_For each={…}>` for `@for (…)`, `<__tsrx_Show>` for `@if`,
    the hoisted `@default` fallback, …) maps to its authored construct head;
  - the helper `import` statement maps as an atom to the first use.

  Then errors in scaffolding land on authored syntax instead of virtual code (§1.3). The verbatim
  runs nest inside atoms, so flatten them the way `rx:mapper.rs:55-81` does: an atom keeps only the
  gaps that no verbatim run covers.
- **Features.** Verbatim runs get `All`. Atoms get diagnostics only (features `None`), plus
  `Hover|Definition` where the atom is a construct head. A rename must never go through an atom
  (§1.3 already forbids edits through non-verbatim segments). Generated helpers get **no
  segment**.
- **Embedded CSS and raw scripts** (`embedded_regions`) are not part of the TS file. Leave them
  unmapped. CSS checking is a separate tool.
- **Supplemental outputs: none at first.**
  - Helpers come from real packages (`solid-js`, `@solidjs/web`) through the injected import
    (`lib.rs:35-43`), so declarations are not duplicated per file.
  - A supplemental output is per source file (`<file>.<n>.ts`). A shared helper declaration
    emitted that way would collide across files as globals (compare
    `tsrs:crates/tsrs_contentmappertest/src/supplemental_globals.rs`).
  - If Solid ever needs typecheck-only helpers that no package exports, ship them as a `.d.ts` in
    the mapper's npm package and import them, not as supplementals.
  - Exception (§8.3): the dynamic tag's helper is one `declare function` in the virtual file,
    after the imports, built from `@solidjs/web` types. It is module-scoped, so it cannot collide
    across files, and it resolves `@solidjs/web` from the user's file as the imports do; a `.d.ts`
    in the mapper's package would have to resolve `@solidjs/web` from the mapper's own location.
- **Errors.**
  - A frontend error (the compile's error, §7.5) becomes a mapper diagnostic at its span, over
    the projection of the parser's editor recovery when it has one (the protocol takes
    diagnostics next to a result: tsrs and tsgo report them at their positions and type-check
    the text, §7.5), else over a stub `export {};` module and an empty map. Do **not** answer
    with an RPC error, because that spends the 5-failure budget and disables the mapper for the
    rest of the run (§1.4).
  - Codes: a stable small range, for example 1–99, one per `FrontendError` kind.
  - Importers of a stubbed file see "no exported member" cascades (`TS2305` in the language
    server). That is acceptable for files that do not parse at all, and the same as Volar; a
    recovered file keeps its exports.
- **Unknown methods** get a JSON-RPC error. Notifications are ignored. EOF on stdin exits 0.

### 2.3 Concurrency and caching

- **Threading.**
  - One reader thread parses frames.
  - `transform` jobs go to a fixed pool sized to the available parallelism, made with
    `std::thread` plus a channel (no new dependency is needed).
  - One writer behind a mutex writes whole frames.
  - Responses go out of order, matched by id (§1.4).
  - Projection uses a per-job `oxc_allocator::Allocator`. Keep one allocator per worker thread and
    `reset()` it between files.
- **Cache.** Use an in-process `HashMap<(fileName, xxhash(content)), Arc<Result>>`, bounded by an
  LRU. It pays off in `-b` (projects share the process, §1.1), in `--watch`, and later in the LSP.
  For a single `tsrs -p` run each file is transformed once, so the cache is almost unused.
  [inferred]
- **Serialization.** Write the result JSON straight into the frame buffer: compute
  `Content-Length` after serializing into a `Vec<u8>`, with no `Value` tree. That is the only copy
  of `text`.

### 2.4 Packaging

- **Package and platform binaries.** One package, `@solidjs/tsrx-mapper` (name to be decided), plus
  platform packages `@solidjs/tsrx-mapper-<os>-<arch>` as `optionalDependencies`, built for the
  same targets as the compiler (`packages/compiler/package.json` `napi.targets`, minus wasm).
- **`exec`.** It is a fixed argv, resolved relative to the package directory (§1.1), so it cannot
  name a per-platform binary directly. Options:
  1. **`exec: ["node", "./launcher.mjs"]` (recommended to start).** The launcher resolves the
     platform package and `spawn`s the binary with `stdio: "inherit"`, so frames go straight to the
     binary with no copying. It costs one Node start, about 40 ms, **once per tsrs run** [inferred,
     to be measured]. It works with npm, pnpm and yarn and on Windows.
  2. An esbuild-style `postinstall` that hard-links the binary over `./bin/solid-tsrx-mapper` with
     `exec: ["./bin/solid-tsrx-mapper"]`. This saves the Node start but breaks under
     `--ignore-scripts` and on Windows (`.exe`). Do this only if the measurement says the 40 ms
     matters.
  **Superseded (§8.1):** the package now declares `exec: ["./bin/solid-tsrx-mapper"]`, a `sh`
  script that `exec`s the platform binary on macOS and Linux and a native `.exe` shim on
  Windows, with the launcher as the fallback. Option 2's install script was tried and dropped:
  pnpm 11 fails the install over it.
  3. Fallback for unsupported platforms: the launcher runs the existing N-API package
     (`@yumemi-thomas/solid-toolchain-compiler`, which has a `wasm32-wasip1-threads` build) in
     process and speaks the protocol in JS. This is slower but always works.
- **Version.** `version` must change whenever projection output changes (§1.1). Tie it to the
  compiler package version. In dev builds, append a build id, as ReactiveScript's
  `rx-build-id` does.

### 2.5 User setup

```jsonc
// tsconfig.json
{
  "compilerOptions": { "strict": true, "noEmit": true, "jsx": "preserve",
                       "jsxImportSource": "@solidjs/web", "moduleResolution": "bundler" },
  "contentMappers": [{ "package": "@solidjs/tsrx-mapper", "extensions": [".tsrx"] }],
  "include": ["src"]
}
```

```sh
npm i -D tsrs @solidjs/tsrx-mapper
npx tsrs -p . --runExternalCode        # CI / CLI type check
```

- Imports such as `import { App } from "./App.tsrx"` from `.ts` resolve to the mapped file. tsrs's
  e2e test covers a `.ts` importing a mapped `.vue` (`tsrs:testdata/contentmapper/types/src/index.ts`,
  `expected.txt`).
- [inferred] `include` picks up `.tsrx` once the extension is registered. To be confirmed in the
  first e2e test.
- Emit and declarations through `outputExtensions` (`tsrs:docs/COMPATIBILITY.md:61`) are out of
  scope. Type checking is `noEmit`.

---

## 3. Performance

### 3.1 Where the time goes [inferred; to be measured in §3.4]

| Stage | Cost | How to keep it small |
| --- | --- | --- |
| Spawn + `initialize` | Once per run: a Rust binary starts in about 1–5 ms, or about 40 ms through the Node launcher | Long-lived process. tsrs already shares it across projects |
| JSON-RPC | Two copies of each file (the `content` in, the `text` out) plus escaping. Roughly linear in bytes, likely ≪ parse | Streaming writer, no `Value` tree, UTF-8 encoding (no position tables) |
| Projection, today | tape parse → semantic → text projection → **oxc re-parse + semantic + codegen + source-map compose** (`typecheck_tsx`, `lib.rs:167-219`) | The fast path (§3.3) drops the second half |
| tsrs parse + check | The same as for hand-written TSX of the same size. This dominates on real projects | Out of our hands. Keep the projection small and free of extra generics, so the check stays cheap |
| Mapping back | tsrs validates each segment, which is linear, and remaps only reported diagnostics | Few, coalesced segments (`ProjectionMap::record_verbatim` already merges adjacent runs, `source_map.rs:40-63`) |

### 3.2 Expected gains [inferred, from published numbers]

- **tsrs against tsgo.** tsrs's README snapshot reports tsrs 4–17x faster than tsgo 7.0.2 on 17
  projects (`tsrs:bench/RESULTS.md:22-56`). That is historical, with different default thread
  counts (tsgo 4, tsrs up to 16).
- **tsgo against `tsc` (JS).** It is commonly cited as about 10x [external, not verified here].
- **Our expectation.** tsrs plus a native mapper should beat `tsc` plus a Volar-style JS projection
  by an order of magnitude or more, and beat tsgo plus the same mapper by tsrs's margin. The
  mapper's share should be a few percent of wall time.
- **Determinism.** tsrs's default threading can change checker order (issue #725,
  `tsrs:README.md:25-38`). Benchmarks and golden tests must run with `--singleThreaded` or
  `--checkerAssignment go`, as tsrs's own e2e does.

### 3.3 Fast path: drop the reprint (after measuring)

`typecheck_tsx` re-parses the projected TSX only to rename the helpers (`For`→`__tsrx_For`, …) and
prepend imports (`lib.rs:222-330`, `docs/research/rx-tooling-architecture.md:396-401`). The text
projector could do both itself:

- **Names.** Allocate collision-free `__tsrx_*` names before projecting. The tape or semantic pass
  can list the bound identifiers; the current code uses `Names::from_semantic`
  (`crates/solid_tsrx_typecheck/src/names.rs:12`).
- **Header.** Write `import { For as __tsrx_For, … } from "solid-js";` as a header and offset the
  `ProjectionMap` segments by its length.

`ProjectionMap` is then the span map directly: verbatim runs, plus the atoms from §2.2. That
removes one parse, one semantic build, one codegen and the source-map composition per file.

**Gate:** projection output equivalence to `typecheck_tsx` on the whole TSRX fixture corpus, as
the same diagnostics at the same original positions (not identical text). Do this only after §3.4
shows the projection matters relative to tsrs's own time.

### 3.4 How to benchmark (later)

- **Fixture project.** A generated app of N ∈ {100, 1 000, 5 000} `.tsrx` components drawn from
  the TSRX test corpus, with cross-file imports and props. Add a mirror tree of the same
  components as plain `.tsx`, the projected text written to disk, to get a lower bound.
- **Arms.** Each runs `-p . --noEmit`, with hyperfine, 10 runs, warm, exclusive machine:
  1. `tsrs --runExternalCode` + `solid-tsrx-mapper`, run twice: `--singleThreaded` and default
     threads;
  2. `tsgo` 7.1 dev + the same mapper, if its build has mappers;
  3. `tsc` 5/6 + a Volar-style runner over `projectTsrxForTypecheck` (what editors use today);
  4. `tsrs` on the pre-projected `.tsx` mirror (no mapper), which isolates the mapper's overhead.
- **Measures.**
  - Wall time, CPU and peak RSS (`/usr/bin/time -l`).
  - tsrs's per-mapper transform and request-wait times (§1.4).
  - The mapper's own `--stats` to stderr: projection ns per file, bytes in and out.
- **Repeat the RX method.** `rx:bench/mapper.mjs` diffs every diagnostic by file, line, column,
  code and message between two arms and fails on any difference. Run it between arms 1 and 3 so
  "faster" never hides "different". [Do not run any of this until the machine is free.]

---

## 4. Editor / LSP

**Update (tsrs `7.1.0-beta.tsrs6`):** tsrs's own language server now runs content mappers.
`test/lsp.mjs` with `LSP_SERVER=tsrs` passes every check it runs against tsgo (diagnostics
against the goldens, hover, definition, completion, references, rename, the re-check after an
edit, the recovery cases), with no change to the mapper; CI runs both servers. The analysis
below predates it (written against tsrs 0.19, when the server did not run mappers; §1.4).

tsrs's language server did not run mappers then (§1.4). Options:

| Option | Work | Risk | Verdict |
| --- | --- | --- | --- |
| A. Contribute tsrs **phase 2** upstream: port Go's `project/`, `lsp/server.go`, `ls` span-map features | Large, but a mechanical port from a Go reference. The 57 skipped fourslash groups are the tests (`tsrs:notes/contentmappers.md:27-30, 62-68`) | Upstream review pace; pre-1.0 churn | **The end state.** Our mapper needs no change |
| B. Our own LSP on `tsrs --api`: project `.tsrx` ourselves and pass virtual `.tsrx.tsx` through `createSnapshot` file overlays, as rx-tsc does (`rx:tooling/rx-language-server/src/checker.js`) | Large. The API has diagnostics, completions and checker queries, but not the full language service (hover, rename, code actions) (`tsrs:crates/tsrs_api/src/paramfields.rs`) | We would rebuild an LS | No |
| C. An LSP proxy in front of `tsrs --lsp`: open every `.tsrx` as a virtual `X.tsrx.tsx` document (TS resolves `./X.tsrx` to `X.tsrx.tsx` by extension probing [inferred]) and map positions with our span map | Medium, about 2–3k lines. Same model as Volar, without TS plugins | Closed files must all be opened as virtual docs; memory; we own every LSP method's position mapping | Interim fallback only |
| D. **tsgo 7.1 LSP + the same mapper**. Microsoft's Go code is the reference tsrs ports, and phase 2 is the part tsrs has not yet ported from it | Small if it works: an editor setting plus `custom/setContentMapperContributions` from a VS Code extension | [inferred] Depends on the shipped 7.1 dev build exposing it. ReactiveScript chose tsrs over Microsoft's builds for the CLI (`rx:spec/11` CP-8g) | **Chosen: works unchanged** (§8.3). The TSRX extension (`TSRX.tsrx-vscode-plugin`) wires it into VS Code (§8.4) |
| E. Keep Volar on TS 5/6 with `projectTsrxForTypecheck` (today's path, `packages/compiler/README.md:108`) | None | Slow, a different checker from CI | Stays until D or A works |

**Recommendation (as first written).** Use tsrs + mapper for CLI and CI now. For editors, keep E
until something better works. Spike D in about a day, because it reuses the mapper unchanged. In
parallel, open the phase-2 discussion upstream (A) and offer to help, since it is a port with
tests already written. Build C only if both D and A stall. Never build B.

**Decision after the spike (2026-12-01, §8).** D works: TypeScript 7.1.0-beta's language server
runs the mapper unchanged, with diagnostics equal to the CLI goldens and hover, definition,
completion, references and rename at `.tsrx` positions. Editors use D (TypeScript 7 VS Code
extension + the TSRX extension, §8.4); CLI and CI stay on tsrs, and the e2e checks that tsgo
agrees with it. E stays only for editors without a TypeScript 7 client. A remains the end state
for a single checker (§8.4 has what it lacks); C and B are not needed.

---

## 5. ReactiveScript `.rx`

- **What exists [verified].**
  - `rxc mapper` speaks the protocol and serves a store written by `rxc project --store`
    (`rx:compiler/src/mapper.rs`). It is a cross-check; rx-tsc (tsrs API, in-memory projections)
    stays the checker of record (`rx:spec/11-compiler.md` CP-8g; `rx:spec/13-types.md` TY-1a).
  - It pins tsrs `7.1.0-beta.tsrs5` from npm (`rx:tooling/rx-language-server/package.json`) and
    locates `@tsrs/<os>-<arch>[-gnu]/tsrs` through `require.resolve` (`rx:bench/mapper.mjs:33-39`).
- **Why it needs a store.** An `.rx` projection depends on the loaded module set and the prelude
  (`project_module_with(&set, prelude, file)`, `rx:mapper.rs:99`), so one file's text is not
  enough. The store is the simplest way to give the mapper that context.
- **Same architecture, two changes [inferred].**
  1. **On-demand projection with a module cache.** The mapper keeps a `ModuleSet` per
     `projectHandle`, loads imports from disk on demand (the mapper's cwd is the package directory
     and `fileName` is absolute), and projects in `transform`. The store remains a fast path for
     rx-tsc runs that already have the projections.
     - Invalidation: in a CLI run, files do not change. In watch mode and the LSP, `content`
       differing from the cached source invalidates that module and its dependents.
     - `openProject`'s `watchedFiles` can name the prelude (§1.2).
  2. **Shared protocol code.** Extract framing, the method dispatch and the segment flattener
     (`rx:mapper.rs:33-86`, which already handles nested ranges) into a tiny crate with no oxc
     dependency (`serde_json` only, MIT). Both mappers use it. ReactiveScript pins oxc 0.144 and
     Solid at a git rev (`rx:compiler/Cargo.toml`) while we use oxc 0.160, so **only an oxc-free
     crate can be shared**.
- **What `.rx` needs from our crates:** only that shared protocol crate. The `.rx` projection is
  ReactiveScript's own and does not go through `solid_tsrx_typecheck`.
- **Concurrency.** `rxc mapper` answers serially (`mapper.rs:123-181`). The shared crate's pool
  fixes that for both.

---

## 6. Plan, risks, tests

### 6.1 Steps (effort in focused days; [inferred])

1. **Protocol crate** (`crates/ts_content_mapper`, oxc-free; 1.5 d):
   - framing, the request and response types, out-of-order responses with a worker pool;
   - a `Mapper` trait (`initialize`, `open_project`, `transform`, `close_project`);
   - a segment writer and validator that mirrors tsrs's rules (§1.3), so we fail in our own tests
     and never spend tsrs's failure budget;
   - unit tests: frames split across reads, bad JSON, unknown method, out-of-order ids.
2. **`solid_tsrx_mapper` + binary** (1.5 d): `transform` over `project_tsrx_for_typecheck` with
   step-1 segments (§2.2) and a stub module plus diagnostics on error. **← first implementation
   step**, together with step 1.
3. **E2E with the real tsrs binary** (1.5 d):
   - `tests/typecheck/<case>/{tsconfig.json, src/*.tsrx, src/*.ts, expected.txt}`;
   - a script like `tsrs:tools/contentmapper-e2e.sh` that installs the mapper package into the
     case's `node_modules` and runs `tsrs -p . --runExternalCode --pretty false
     --singleThreaded`;
   - golden diagnostics are checked at **original** `.tsrx` positions;
   - tsrs is pinned by exact npm version, plus the commit it reports.
4. **Packaging** (1.5 d): the launcher, platform packages, a release workflow beside the
   compiler's, a version tied to the compiler.
5. **Benchmark** (2 d): §3.4, comparing arms 1, 3 and 4 first, then 2.
6. **Atoms + fast path** (3–5 d): `ProjectionMap::record_atom`, atoms for constructs and helper
   imports, then (gated on step 5's numbers) the no-reprint projection (§3.3).
7. **Editor spike D** (1 d), then the decision in §4.
8. **ReactiveScript adoption** (in that repo, 2–3 d): switch `rxc mapper` to the shared crate, then
   on-demand projection (§5).

### 6.2 Risks

- **tsrs is pre-1.0 (v0.19.0) and the protocol is TypeScript 7.1 beta**, which may still churn.
  - Pin an exact tsrs version in tests and docs. Keep the protocol layer small and in one crate.
  - Run the e2e on every tsrs bump. Our tolerant decoding (ignore unknown fields) absorbs additive
    changes.
- **Determinism (#725).** Golden tests use `--singleThreaded` (§3.2). The README offers
  `--checkerAssignment go` for closer tsgo parity.
- **License.**
  - tsrs is Apache-2.0 (`tsrs:Cargo.toml:9`) and this repo is MIT.
  - **Speaking the protocol only** keeps us free of Apache-2.0 obligations: we spawn nothing of
    theirs and link nothing of theirs. Users install tsrs separately.
  - Depending on `tsrs_contentmapper` or `tsrs_spanmap` would be license-compatible (Apache-2.0
    code inside MIT-licensed distributions is fine with NOTICE handling). But it would tie us to a
    git rev of a fast-moving workspace (tsrs has no serde, its own JSON and arena types, edition
    and MSRV churn), and our binaries would grow.
  - **Recommendation: speak the protocol only.** Use tsrs crates in dev-dependencies at most, for
    example to cross-validate our segment validator against `tsrs_spanmap::validate` in a test,
    and even that is optional.
- **Failure budget.** Any RPC error or invalid map counts toward 5 per run (§1.4). We must never
  return RPC errors for user input. The validator in step 1 catches our own bugs in CI.
- **Synthesized-code diagnostics** show virtual TSX to users (§1.3). Atoms (step 6) are the fix.
  Until then, collect a corpus of such diagnostics in the e2e as known issues.
- **Microsoft TS 7.1 parity.** The protocol is upstream TypeScript's, so the same mapper should
  work with tsgo 7.1. That is valuable for editor option D, but unverified.

### 6.3 Test strategy

- **Protocol conformance.** Port the scenarios of `tsrs:crates/tsrs_contentmappertest/src/*` that
  apply to a mapper (verbatim, transforming, failing, supplemental, dynamic config,
  diagnostic collisions) as black-box tests that drive our binary over a pipe with the exact JSON
  tsrs sends (`hostimpl.rs` marshalers are the reference).
- **Projection fixtures.** Reuse `packages/compiler/__tests__/tsrx-typecheck-projection.test.js`
  cases and the TSRX corpus. For each one, every emitted segment must validate (verbatim bytes
  equal, disjoint, in bounds, on code-point boundaries). Add a fuzz target in `solid_fuzz`: any
  authored text → mapper result validates or yields a mapper diagnostic, never an RPC error.
- **Golden diagnostics.** The step-3 e2e cases: type errors inside `@for`, `@if`, attributes and
  props; an error in a `.ts` importer of a `.tsrx`; a `.tsrx` parse error (mapper diagnostic); a
  helper-import failure (missing `solid-js`), which shows the synthesized note until atoms land;
  non-ASCII identifiers and strings (UTF-8 boundaries); CRLF; BOM.
- **Planted controls**, as in `rx:bench/mapper.mjs`: shift every segment's original start by one
  byte and expect `TS18073` failures; drop all segments and expect synthesized-location notes.
  This proves the goldens actually test the mapping.
- **Equivalence** (step 6): the fast path against `typecheck_tsx` gives the same diagnostics at
  the same original positions over the corpus.

---

## 7. What was built (2026-12-01)

Everything here was run. Commits on `main` after `622b4bd`.

### 7.1 Crates and package

- **`crates/ts_content_mapper`** (step 1, the §6.1 name; §2.1 had put the protocol inside the
  mapper crate, §5 and §6.1 split it out, which is what was built). `serde`/`serde_json` only.
  - `framing`: `Content-Length` frames; other headers ignored, header names case-insensitive,
    bare `\n` accepted; a missing or bad length is `InvalidData` and ends the loop.
  - `protocol`: the four methods' params and results; decoding ignores unknown members and reads
    `null` as empty (Go's decoder, §6.2); `openProject` answers `{}` (a static mapper may not
    return `configIdentity`, `hostimpl.rs:205`).
  - `serve` + the `Mapper` trait: lifecycle requests are answered on the reader thread in order;
    `transform` goes to `std::thread` workers over a channel and is answered as it finishes,
    out of order; one mutex-guarded writer writes whole frames; responses are serialized
    straight to bytes (no `Value` tree). Panics become `-32603`, unknown methods `-32601`, bad
    JSON `-32700`; notifications are ignored; EOF waits for in-flight transforms and returns.
  - `segments`: `Segment` (5-tuple, or 6 with features), `validate` (tsrs's
    `SpanMap::validate` plus the host's code-point check, on both texts), `validate_result`
    (also the extension and mapper-diagnostic ranges), and `verbatim_segments` (equal-text runs
    → sorted, overlaps dropped and counted, runs adjacent on both sides merged).
- **`crates/solid_tsrx_mapper`**, binary `solid-tsrx-mapper` (step 2), as §2.2–2.3 with these
  specifics:
  - Exact mappings become verbatim segments through `verbatim_segments`. Over every `.tsrx` in
    the repository (66 that project, 746 segments) nothing is dropped: the exact mappings are
    already equal-text and disjoint, which §2.2 had only inferred.
  - `FrontendError` has no span, only a `(line:column)` suffix (1-based line, UTF-16 column); the
    mapper parses it back to a UTF-8 offset and spans the character there. Codes: `1` parse,
    `2` transform, `3` internal (a caught panic).
  - The cache is per project, keyed by (file name, length, FxHash of the content), bounded at
    8192 entries per project, evicting the oldest (FIFO, not LRU). The per-worker allocator of
    §2.3 does not apply: `project_tsrx_for_typecheck` owns its allocators.
  - Flags: `--threads`, `--stats` (or `SOLID_TSRX_MAPPER_STATS=1`), `--version`.
- **`packages/tsrx-mapper`** (`@yumemi-thomas/solid-toolchain-tsrx-mapper`, private; step 4 in
  part): option 1 of §2.4, `exec: ["node", "./launcher.mjs"]` (since §8.1, the launcher is the
  fallback behind `exec: ["./bin/solid-tsrx-mapper"]`). The launcher takes
  `SOLID_TSRX_MAPPER_BINARY`, then a platform package
  `@yumemi-thomas/solid-toolchain-tsrx-mapper-<platform>`, then the newer in-repo
  `target/{release,debug}` build. The platform packages and their CI build are §7.6. **Not
  built:** publishing, the version tie to the compiler (the mapper has its own version, checked
  against its projection instead), the WASI fallback (option 3).

### 7.2 End to end with the real tsrs (step 3)

- **Pin.** npm has no 0.19.0: it went from `0.18.0-ts7.1.0-dev.20260929` to
  `0.20.0-ts7.1.0-beta` (2026-10-26), then `7.1.0-beta.tsrs2…6`. The e2e first pinned
  `tsrs@0.20.0-ts7.1.0-beta`, the first published release after the source read here
  (`tsrs --version`: `7.1.0-beta (tsrs 0.20.0-ts7.1.0-beta, microsoft/TypeScript@3e9236361fa9)`);
  since 2026-12-01 it pins `tsrs@7.1.0-beta.tsrs6` (`7.1.0-beta (tsrs 7.1.0-beta.tsrs6,
  microsoft/TypeScript@3e9236361fa9)`), on which every golden, `lsp.mjs` and `version.mjs` pass
  unchanged and whose own language server runs the mapper (§4).
  It runs mappers exactly as §1 describes; no protocol difference was needed.
- `packages/tsrx-mapper/test/e2e.mjs` copies each `test/fixtures/<case>` to a temporary
  directory, links the package, `solid-js` and `@solidjs/web` into its `node_modules`, runs
  `tsrs -p . --noEmit --runExternalCode --pretty false --singleThreaded`, and compares with
  `expected.txt`. CI runs it on Linux (`tsrx-mapper` job). The `app` golden as first recorded
  (before step 6; §7.5 has it now):

  ```text
  src/Badge.tsrx(3,31): error TS2322: Type 'string' is not assignable to type 'number'.
  src/Loop.tsrx(8,18): error TS2769: No overload matches this call.
    The last overload gave the following error.
      Type 'number' is not assignable to type 'false | readonly any[] | null | undefined'.
        This location is in virtual code produced by the content mapper '@yumemi-thomas/solid-toolchain-tsrx-mapper@0.0.0' and has no corresponding location in the original file.
      …
  src/Loop.tsrx(6,11): error TS2322: Type 'Accessor<any>' is not assignable to type 'Element'.
  src/Loop.tsrx(9,23): error TS2339: Property 'toUpperCase' does not exist on type 'number'.
  src/Rows.tsrx(5,16): error TS2551: Property 'toFixed' does not exist on type 'string'. Did you mean 'fixed'?
  src/index.ts(5,42): error TS2322: Type 'string' is not assignable to type 'number'.
  ```

  and `parse-error`: `src/Broken.tsrx(2,12): error solid-tsrx1: Unexpected token`.
- **Confirmed** (inferred in §2.5): `include` picks up `.tsrx` once the extension is declared,
  and a `.ts` file imports `./Rows.tsrx`. Columns after `🚀` count UTF-16 units (`Badge.tsrx`).
- **New findings.**
  - A mapper diagnostic suppresses the project's semantic diagnostics, as a syntax error does in
    tsc, so the parse-error case is its own project.
  - The generated-code case (§1.3): `@for` over a number fails on the generated
    `<__tsrx_For0 each=…>` tag, which has no segment. tsrs prints it at a nearby authored
    position (the next mapped run, `Loop.tsrx(8,18)`, inside the following `@if`) with the
    virtual-code note. That position is misleading; atoms on construct heads (step 6) are the
    fix. It is recorded in the golden as the known issue §6.2 asked for.

### 7.3 Benchmark (step 5, first pass)

`packages/tsrx-mapper/test/bench.mjs`: N generated components (props, `@if`/`@else`, `@for`, a
child imported from the previous file), best of 5, macOS, 14 CPUs, load ≈ 3. Arm 2 (tsgo + the
mapper) was not run: no tsgo build with content mappers was installed (§8.2 has it now). Arm 3 is `tsc` 6.0.3 on
the pre-projected mirror (the mapper's output written to `C<i>.tsrx.tsx`), which leaves out the
projection a Volar-style host also pays. Every arm reports the same planted error
(`BENCH_ERROR=1`) and zero errors without it.

| Arm (ms) | N = 100 | N = 1000 |
| --- | ---: | ---: |
| tsrs + mapper, default threads | 80 | 131 |
| tsrs + mapper, `--singleThreaded` | 104 | 355 |
| tsrs on the mirror, default threads | — | 85 |
| tsrs on the mirror, `--singleThreaded` | 57 | 168 |
| tsc 6.0.3 on the mirror | 462 | 1852 |
| the mapper alone: launcher + N transforms over the protocol | 30 | 65 |

- tsrs + mapper is **14x** faster than tsc on the same TSX at N = 1000, before counting tsc's
  missing projection cost.
- The mapper adds 46 ms with threads (131 vs 85) and 187 ms single-threaded (355 vs 168), where
  tsrs serializes the transforms. The fast path (§3.3) and the postinstall binary (§2.4 option 2,
  saving the Node launcher) are the levers; the gate in §3.3 stands.

### 7.4 Open

The rest of step 4 (publishing; the platform packages and version policy are §7.6), step 8
(`.rx` on `ts_content_mapper`), the planted-control e2e of §6.3 (shifted segments → `TS18073`),
and a TSRX source generator in `solid_fuzz` (the mapper's mutation test of §7.5 stands in for
the fuzz target).

The lint layer's type questions on `.tsrx` (ARCHITECTURE.md D12) use the same mapper in
process: `solid_types_tsrs` gives tsrs's API session a spawner that serves `TsrxMapper` on a
thread over `tsrs_ipc::pipe()` for the `contentMappers` entry, and the oracle maps each
question's `.tsrx` span into the virtual TSX through the verbatim segments of the same
`transform_tsrx` result (`solid_tsrx_mapper::virtual_starts`); atoms are not asked.

### 7.5 Step 6: atoms and the no-reprint projection (2026-12-01)

**One change, not two.** §2.2 put atoms after the reprint and §3.3 made dropping the reprint a
later, measured step. Atoms are much simpler without the reprint: the projector knows what each
generated piece of text stands for as it writes it, while after a reprint every atom would have
to be carried through oxc codegen's source map. So both landed together:

- **The projector writes the virtual TSX itself** (`crates/solid_tsrx_typecheck/src/helpers.rs`).
  The generated components are written under `__tsrx_<Name><n>` aliases, with the smallest `n`
  whose name occurs nowhere in the authored text as a whole word. That is a superset of
  §3.3's bound identifiers and needs no semantic pass. When the projection ends, the
  `import { For as __tsrx_For0, … } from "solid-js";` header (then `@solidjs/web`'s, then the
  dynamic tag helper's declaration, §8.3) is spliced in, and `ProjectionMap::insert` shifts the
  segments after it.
- **Where the header goes.** It goes at the first statement that is not a directive. The old
  reprint put it after the directives but before most leading comments. Now a hashbang, a BOM,
  the directive prologue and **all leading comments** stay first, so TypeScript still reads a
  file's `/** @jsxImportSource */`-style pragmas.
- **`ProjectionMap` records atoms** (`record_atom`) next to the verbatim runs. Atoms cover only
  generated text, so the two never overlap and the flattening of §2.2 is not needed.
  `span_segments()` is the span map. What each piece stands for:

  | Generated | Atom target | Features |
  | --- | --- | --- |
  | `<__tsrx_For0`, `<__tsrx_Show0`, `<__tsrx_Switch0`, `<__tsrx_Match0`, `<__tsrx_Errored0`, `<__tsrx_Loading0`, `<__tsrx_Dynamic0` | `@for`, `@if` / `@else if`, `@if` / `@switch`, `@if` / `@else if` / `@case`, `@try`, `@pending`, the `<{expr}` tag name | hover, definition |
  | ` each={` … `}`, ` when={` … `}`, ` component={` … `}` | the iterable, the test, the tag expression | none |
  | ` keyed={(` … `) => (` … `)}`, ` keyed={false}` | the `key` expression, the `index` binding (else `@for`) | none |
  | ` fallback={` … `}` | `@empty`, `@else`, `@default`, `@pending`, `@catch` | none |
  | ` when={(` … `) === (` … `)}>` of a `@case` | `@case <test>:` | none |
  | closing tags | the construct's (or the branch's) closing `}` | none |
  | the `For` callback `(` / `, ` / `) => (` | the item binding, the index, the body's `{` | none |
  | code-block `{\n` / `(() => {\n`, `return `, `null`, `;\n}` / `;\n})()` | `@{`, the returned node, `@{`, the closing `}` | none |
  | an import specifier `For as __tsrx_For0`; the rest of its import | the helper's first use; the first specifier's | none |
  | scoped-class values, class maps, ref setups, ` class="…"` | the class value, the `<style>`, the ref target, the tag name | none |
  | JSX text re-quoted as a string, a raw-text script body | the text node, the script body | none |

  Two authored names that were pushed as generated text are now copied verbatim: the `@catch`
  binding (and `reset`), and a shorthand prop `{name}`. A shorthand becomes `name={name}`: the
  first `name` and the `{name}` are verbatim, and the `=` is an atom for the whole `{name}`.
  Whitespace and inserted `;` stay unmapped.
- **The mapper** (`project_tsrx_for_mapper`) serves that text and map as they are. Verbatim
  segments get all features. Atoms get diagnostics only, except construct heads, which get
  `Hover|Definition` (§2.2). Renames and edits never go through an atom.
- **The source-map path is kept.** `project_tsrx_for_typecheck` and `typecheck_tsx`, used by
  the napi `projectTsrxForTypecheck`, Volar and `solid_diff`, still parse that text and print it
  once. The helper rename, the semantic pass (`names.rs`) and the AST-built imports are gone.
  Against `crates/solid_diff/snapshot.tsv`, 48 `tsrx-projection` outcomes move, and they were
  re-recorded in a commit of their own (corpus: 0 moved). All 48 source maps gain source-less
  tokens on the import line. 20 have different code, only because the header now comes after
  the leading comments. 7 have new exact mappings, the `@catch` and shorthand runs.
- **Broken input.** *Corrected 2026-12-01 (after this step):* this said that both paths
  "accept and reject exactly the same inputs" as the compiler. They agreed with each other, not
  with the compile: the projection used the engine's editor recovery, so an unclosed `@if`
  (probe `tsrx-error-unclosed-if`) projected and the mapper reported only a TS7031, and
  `@if (é {` (probe `tsrx-error-unicode`) projected its function body as `return null`, with no
  diagnostic. A module the engine accepts but the compile's scaffold parse rejects (a type
  union missing its `|`) was served as invalid TSX. Now the projection runs the compile's
  frontend up to its verdict (`solid_tsrx::lower::check`: strict parse, IR, style plan, the
  whole lowering into a scratch arena) before it projects. Both paths reject exactly what the
  compile's frontend rejects, with its message and `(line:column)`, and the mapper no longer
  reparses. Incomplete editor snapshots are rejected too (a stub module and the compile's
  error), where they used to project. Solid's JSX back-end errors (a removed `classList`, table
  markup the browser would rewrite) are not the frontend's: the projection accepts those, as
  `.tsx` type checking does. Checked by `packages/compiler/tests/tsrx_typecheck_projection.rs`
  (`transform` in three modes against the projection over every `.tsrx` input, the two back-end
  probes listed) and by the mapper's repository and mutation tests against
  `solid_tsrx::lower_module`. The compile's own message for a block with setup statements but
  no rendered output was an internal invariant ("semantic control-flow validation admitted an
  unsupported block"), without a position; it is now the projection's old message at the block.
  Cost: the lowering adds about 12 µs per repository file to `project_tsrx_for_mapper` (53 to
  65 µs, release, in process, interleaved runs).
- **Recovery with the compile's error (2026-12-01, after the correction above; mapper 0.0.5).**
  Serving the stub module for every module the compile rejects took the file's types away in
  the editor for as long as an edit was incomplete (an unclosed `@if`): no hover or completion
  in the file, `TS2305` in its importers. The projection keeps the compile's verdict and its
  error, and adds the editor recovery back, on rejection only:
  - `project_source` (strict, unchanged) runs first; a module the compile accepts projects
    byte-identically to 0.0.4 and pays nothing more (69.1–70.1 µs before and 69.2–69.7 µs after
    per accepted repository file, `project_tsrx_for_mapper`, release, in process, best of 5,
    three alternating runs).
  - When it fails, `project_recovered` runs the engine's editor recovery
    (`solid_tsrx::parse_recovering_tape`), the IR with a code block's missing render allowed
    (`lower_recovered_semantic`), the style plan, and the projection in recovery mode, where a
    block whose setup statements end without rendered output (`@if`, `@case`, `@for`, `@empty`,
    `@try`, `@catch`, …) renders `null` after them instead of failing. Both entry points return
    that projection with the compile's error (`TsrxMapperProjection::error`,
    `TsrxTypecheckProjection::error`; napi `projectTsrxForTypecheck` returns it as `error`, the
    message `transform` throws, `null` otherwise). When the recovery fails too (the engine
    cannot recover from an incomplete expression such as `{1 +}`, or the IR or projection
    rejects the module: a destructured `@for` item with `index`), the result is the compile's
    error alone, as before: the stub module, a thrown error for napi. A rejected repository file
    costs 36 µs instead of 14.5 µs.
  - Text validity. A recovery for which the engine made up nodes must parse as TSX (oxc, on
    rejected modules only; the guard 97f9d46 removed), since the generated code around those
    nodes could otherwise be invalid and draw syntax errors of its own. When the engine parsed
    the module completely, a later stage rejected it, and the projection is the ordinary one:
    the mapper serves it as it is, even when it holds an authored TypeScript syntax error the
    compile's scaffold parse rejects (a union missing its `|`). The checker then reports its
    own syntax error there too, as in a `.tsx` file: `Union.tsrx(1,1): solid-tsrx1: Expected a
    semicolon…` (the compile's message for a scaffold parse error has no position) and
    `Union.tsrx(2,18): TS1005: ';' expected.`, and in the language server also `TS7008` (its
    recovery reads `"member"` as a member without a type). This is the one case where the
    problem is reported twice; it is kept, because the alternative, the stub, takes the file's
    types away while a type is being typed. napi `projectTsrxForTypecheck` prints its projection
    with oxc, so for such a module it throws the compile's error instead (the two entry points
    differ only there; the mapper's tests check it).
  - What the checkers do with a result that has diagnostics (tsrs 0.20.0-ts7.1.0-beta and
    TypeScript 7.1.0-beta, fixture `recovery`): the CLI reports the mapper diagnostic as a
    syntactic one, so, as after any syntax error, it prints no semantic error in the whole
    program; the language server reports the mapper diagnostic and the file's semantic errors
    per file, and hover, completion and definition work in the recovered file and from a `.ts`
    importer (`test/lsp.mjs`; `index.ts` gets `TS2322` against the recovered `Card`'s props).
  - Recovered, of the repository's 100 `.tsrx` inputs: the three error probes
    (`tsrx-error-unclosed-if`, `tsrx-error-unicode`, `tsrx-error-missing-render`) and the four
    files of the mapper's `recovery` fixture; 14 stay stubs. Of the 3,400 mutations the mapper's
    test makes, 1,041 are accepted (as before), 407 recovered (stubs before), 1,952 stubs. The
    `solid_diff` snapshot moves exactly those three `tsrx-projection` outcomes (code and map
    added, error unchanged); compile outcomes: 0 moved.

**The golden diagnostics.** The `app` case, before and after:

```text
before: src/Loop.tsrx(8,18): error TS2769: No overload matches this call.
          The last overload gave the following error.
            Type 'number' is not assignable to type 'false | readonly any[] | null | undefined'.
              This location is in virtual code produced by the content mapper '…@0.0.0' and has no corresponding location in the original file.
            This location is in virtual code produced by the content mapper '…' …
          This location is in virtual code produced by the content mapper '…' …
after:  src/Loop.tsrx(6,25): error TS2769: No overload matches this call.
          The last overload gave the following error.
            Type 'number' is not assignable to type 'false | readonly any[] | null | undefined'.
```

`(6,25)` is `props.total`, the authored `@for` iterable. The fixture gained a comment line, so
the line moved from 5 to 6. TypeScript reports TS2769 for JSX on the attribute that failed,
which is the generated ` each={`. That atom stands for the iterable, so the span has `Atom`
fidelity and tsrs adds no note (`diagnosticwriter.rs` adds it only for `Fidelity::None`). The
other lines are unchanged.

New e2e projects, all at authored positions and with no virtual-code note
(`packages/tsrx-mapper/test/fixtures/*/expected.txt`):

- **`control-flow`: 26 planted errors.** Errors in each test and branch of `@if`/`@else if`/
  `@else`. A key reading a missing member and a `@for` over a number with `index`, which lands
  on the iterable and, for the `keyed={false}` overload, on the `index` binding. A `@case "c"`
  that cannot match, at `@case "c":`. A `reset(1)` and an `err.message` on the `ErrorAccessor`
  in `@catch`. A declared return type and setup in an expression-position `@{`. A scoped
  `<style>` class value and `ref`. Event handlers, a ref of the wrong element type, a dynamic
  tag over a number, and a shorthand prop.
- **`encodings`.** `Crlf.tsrx` (CRLF; `.gitattributes` keeps it byte-exact) and `Bom.tsrx` (a
  BOM). Their columns are right after the BOM and after each `\r\n`.
- **`missing-solid`.** `solid-js` is not linked (`stage.json`). `TS2307 Cannot find module
  'solid-js'` lands on the `@for` that needs `For`.

**Smaller gaps closed.**

- CRLF and BOM run end to end, plus a Rust test that their segments shift exactly.
- `solid_tsrx_mapper/tests/fixtures.rs` runs every `.tsrx` in the repository (79 projected,
  896 verbatim segments, 1405 atoms, 15 rejected) and 3196 deterministic mutations of them:
  CRLF, BOM, 16 truncations and 16 deletions each. Every result validates, nothing is dropped,
  nothing panics, every served text parses, and the mapper projects exactly what
  `project_tsrx_for_typecheck` accepts.
- `packages/compiler/__tests__/tsrx-mapper-virtual-text.test.js` compares the napi output with
  the mapper's text over the same files. It checks the same accept/reject, the same TypeScript
  AST up to parentheses and formatting, and the same TypeScript 6 diagnostics on both texts in
  one program. CI's `node` job builds the mapper for it.
- `crates/solid_tsrx_typecheck/tests/atoms.rs` pins each construct's atom targets.

**Benchmark** (§7.3's harness, 1000 components, best of 5, macOS 14 CPUs, load ≈ 7 from other
work). Before and after are two binaries run interleaved, twice each; the range is shown:

| ms | before | after |
| --- | ---: | ---: |
| tsrs + mapper, `--singleThreaded` | 342–343 | 324–325 |
| tsrs on the mirror, `--singleThreaded` | 162–169 | 168–177 |
| **mapper overhead, single-threaded** | **≈ 175** | **≈ 150** |
| tsrs + mapper, default threads | 127–129 | 127–128 |
| tsrs on the mirror, default threads | 85–86 | 87–88 |
| mapper overhead, default threads | ≈ 42 | ≈ 40 |
| projection, summed over the mapper's threads (`--stats`) | 213–225 | 167–175 |

A first, unloaded-machine run of the old binary gave 415 / 180 ms single-threaded and 140 / 91
ms threaded. Load moves these numbers more than the change does, which is why the comparison is
interleaved.

- **In process, single-threaded**, one bench component ×1000: the old mapper path (projection,
  reparse, semantic, rename, print) costs more than `project_tsrx_for_typecheck` does now (113
  µs per file: projection, parse, print). `project_tsrx_for_mapper` costs **95 µs**.
- **Where the 95 µs go:** the engine's tape parse 51 µs, semantic lowering 13 µs, style plan and
  projection about 31 µs.
- **What that means.** The reprint was the smaller half of §3.3's estimate. The mapper's
  remaining cost is mostly the TSRX engine. In the threaded run it overlaps with tsrs's own work
  and is invisible. The Node launcher (about 40 ms, §2.4 option 2) is the bigger remaining lever
  on wall time (removed in §8.1).

---

### 7.6 Platform packages and the binaries workflow (step 4, 2026-12-01)

Installable like the compiler: built in CI, nothing published.

- **Layout.** `packages/tsrx-mapper/npm/<platform>/package.json` (private, `os`/`cpu`, and
  `libc` on Linux) for `darwin-arm64`, `darwin-x64`, `linux-{x64,arm64}-{gnu,musl}` and
  `win32-x64-msvc`; the binary sits at the package root (`solid-tsrx-mapper[.exe]`), where the
  `sh` entry and the shim look. They are the main package's `optionalDependencies`, at its
  version. The main package carries the Windows shim as `bin/solid-tsrx-mapper.exe` (one
  tarball for every OS; 470 KB unused off Windows), as §8.1 planned. In the repository,
  `pnpm-workspace.yaml` links the stubs (no binary) like the compiler's, so the lookups fall
  through to `launcher.mjs` and the local build.
- **Lookup.** `win32` packages carry `-msvc` (the shim and the launcher looked for
  `win32-x64` before). On Linux the `sh` script, the shim and the launcher try `-gnu`, then
  `-musl`: the package manager installs the one matching the C library, and the static musl
  binary also runs on glibc.
- **musl** was cheap: the mapper has no C dependencies, and `cargo zigbuild` (zig 0.13) builds
  the glibc 2.17 and the static musl targets on the x64 runner, x64 and arm64 alike.
- **`binaries.yml`.** The build matrix also builds the mapper (release, stripped) per target,
  the shim on Windows, and uploads `mapper-<target>`; two musl rows build only the mapper.
  `packages` packs the main package (with the shim) and every platform package into the
  `packages` artifact, checks each tarball has its executable binary, and runs
  `test/version.mjs` on the release linux-x64 binary. `mapper install` installs the tarballs
  with npm into an empty project with the pinned tsrs (`test/install.mjs`) and
  expects the planted error at its `.tsrx` position, on ubuntu (glibc, and musl in an Alpine
  container), macOS arm64 and Windows. linux-arm64 and darwin-x64 are built and packed, not
  install-tested.
- **Version = cache key.** The mapper keeps its own version (0.0.3), not the compiler's (§2.4
  had suggested tying them): `test/version.mjs` hashes `solid-tsrx-mapper --transform` over the
  fixtures and fails when the hash differs from `test/projection.json`'s under the same version;
  re-recording (`UPDATE=1`) refuses until the version is bumped. Debug and release builds, and
  the x86_64 build, hash the same.
- **Verified locally (macOS arm64):** the darwin-arm64 tarballs from `npm pack` install with
  npm and report the planted diagnostic at `src/Rows.tsrx(4,16)` (and fail without the binary
  in the platform package); the pack step's script on stand-in artifacts for all seven targets;
  the e2e, `lsp.mjs`, the crates' tests; an `x86_64-apple-darwin` build (not run: no Rosetta).
  The workflow itself (zigbuild, the Windows and Alpine installs) had not run when this was
  written: GitHub Actions was refusing jobs on the account (billing).

## 8. Editor spike and the mapper's entry point (2026-12-01)

Two pieces of work: the cost of starting the mapper (§2.4's Node launcher, the largest remaining
cost on wall time after §7.5), and option D of §4. Everything here was run on macOS (14 CPUs,
load 4–9 from other work) unless marked, against `tsrs@0.20.0-ts7.1.0-beta` and
`typescript@7.1.0-beta`.

### 8.1 Starting the mapper without Node

**What `exec` can be.** tsrs reads `typescript.contentMapper.exec` as a fixed argv
(`tsrs:crates/tsrs_tsoptions/src/contentmappers.rs:297`). `exec[0]` without a `/` is looked up
in `PATH`; any other relative path is joined to the package directory, which is also the
working directory (`tsrs:crates/tsrs_contentmapper/src/process.rs:52-69`). There is no
per-platform form, and `exec` is not part of the mapper's identity, so changing it does not
invalidate caches. On Windows, Rust's `Command` tries `<path>.exe` before `<path>` for a path
with a directory part, and tsgo's Go `exec.LookPath` tries the `PATHEXT` extensions. Both
therefore start `bin/solid-tsrx-mapper.exe` for `"./bin/solid-tsrx-mapper"`.

**Tried and dropped: an install script.** A `postinstall` linked the platform binary to
`bin/solid-tsrx-mapper` and rewrote `exec` to it (both by rename, which keeps pnpm's store
intact), with the launcher as the fallback. It worked with npm 11.20, which ran the script but
warned that it is "not yet covered by allowScripts". **pnpm 11.1 failed the install** with
`ERR_PNPM_IGNORED_BUILDS` until the user approves the package's build. A type-checker
dependency that breaks `pnpm add` is not acceptable.

**Chosen: an entry file per OS family, no install step.** `exec` is
`["./bin/solid-tsrx-mapper"]`:

- **macOS and Linux:** `bin/solid-tsrx-mapper` is a `sh` script. It `exec`s, in order,
  `SOLID_TSRX_MAPPER_BINARY`, then the platform package's binary (the package is found next to
  this one in its scope directory, which covers npm, pnpm, yarn and bun, or in this package's
  own `node_modules` when npm nests it; the platform comes from `uname -sm`), then
  `node launcher.mjs`. The launcher is unchanged and still finds the in-repository build. After
  the `exec`, tsrs talks to the binary directly.
- **Windows:** `bin/solid-tsrx-mapper.exe` is a native shim, the new crate
  `crates/solid_tsrx_mapper_shim` (no dependencies, 470 KB release build on macOS). It follows
  the same order. It resolves the package directory from its own canonical path and joins
  without `..`, because a canonical Windows path is verbatim (`\\?\`) and `..` is not
  interpreted there. Windows has no `exec`, so the binary runs as a child that inherits the stdio
  handles: no copying, and the exit code is passed on. The shim builds and runs on every OS. The
  e2e runs it in place of the `sh` script on macOS and Linux (`installed-shim`), and CI's new
  Windows job runs it for every fixture. The release has to put it into the package. That is
  step 4, built in §7.6: `binaries.yml` packs it into the main package.
- **In this repository** (the package is linked, there is no platform package), the `sh` script
  falls through to `node launcher.mjs`, which takes `SOLID_TSRX_MAPPER_BINARY` or the newer of
  `target/{release,debug}`. On Windows, copy the shim to `bin/solid-tsrx-mapper.exe` (ignored
  by git).

**Start cost** (one `--version`, best of 30):

| Entry | ms |
| --- | ---: |
| the binary itself | 1.9 |
| native shim → binary | 2.7 |
| `sh` script (`uname`) → binary | 5.3 |
| `node launcher.mjs` → binary | 31.7 |

**Benchmark** (§7.3's harness, 1000 components, best of 5). Before is `origin/main` (the
launcher). After are two runs of the new harness, which measures both entries in the same run:

| ms | before | after: installed (`sh` → binary) | after: through `node launcher.mjs` |
| --- | ---: | ---: | ---: |
| tsrs + mapper, default threads | 120 | 104–109 | 129–140 |
| tsrs + mapper, `--singleThreaded` | 311 | 306–337 | 331–359 |
| tsrs on the mirror, default threads | 88 | 89–93 | |
| mapper overhead, default threads | ≈ 32 | **≈ 15** | ≈ 40–47 |

In the same run, the direct entry is 24–31 ms faster threaded and 22–25 ms faster
single-threaded than the launcher. With threads, the mapper's whole cost over the pre-projected
mirror is now about 15 ms on 1000 files. (Both arms still pay tsrs's own Node launcher, `tsrs`
from npm; an editor does not.)

The e2e (`test/e2e.mjs`) stages the package as an install lays it out (packed files copied, a
platform package beside it) for every fixture. It also runs `app` through the native shim, from
the repository (launcher), and with `SOLID_TSRX_MAPPER_BINARY` set to a missing file. The
override must win over the platform package, so the mapper fails to start (`TS18099`).

### 8.2 TypeScript 7.1 (tsgo) on the command line

**Which build.** Microsoft's native TypeScript 7 is published as `typescript` itself now
(`latest` 7.0.2, `beta` 7.1.0-beta, `next` 7.1.0-dev.2026112x). `@typescript/native-preview`
stopped at 7.0.0-dev.20260707.2, before content mappers. `typescript@7.1.0-beta` has `gitHead`
`3e9236361fa97a9e6c685f4833ac457ae2d8c50a`, the exact commit `tsrs --version` names, so its
protocol is the one tsrs 0.20 ports. It is a devDependency of `packages/tsrx-mapper` under the
alias `tsgo` (`npm:typescript@7.1.0-beta`), next to TypeScript 6 for the bench's tsc arm.

**Result: identical.** `tsc -p . --noEmit --runExternalCode --pretty false --singleThreaded`
prints exactly the tsrs golden (`expected.txt`) for all five fixtures (`app`, `control-flow`,
`encodings`, `missing-solid`, `parse-error`). That includes the mapper's `solid-tsrx1`
diagnostic, CRLF and BOM columns and the atom positions. The e2e now runs
every fixture with both checkers against one golden.

**Speed** (same harness and runs as §8.1):

| ms | tsrs | tsgo |
| --- | ---: | ---: |
| + mapper, default threads | 104–109 | 175–205 |
| + mapper, `--singleThreaded` | 306–337 | 603–611 |
| mirror, default threads | 89–93 | 162–171 |
| mirror, `--singleThreaded` | 163–179 | 397–412 |

tsrs stays the CLI and CI checker (about 2x faster here). tsgo matters for the editor.

### 8.3 TypeScript 7.1's language server

**How it is enabled** (read from `microsoft/TypeScript@3e9236361fa9`,
`packages/vscode-typescript` and tsrs's port of `lsp/server.go`):

- `initialize` `initializationOptions.runExternalCode: true` (`tsrs:crates/tsrs_lsp/src/server.rs:1995`).
  The VS Code extension sends it from the setting `js/ts.contentMappers.enabled` (default
  true; the extension does not run in untrusted workspaces).
- A project whose tsconfig declares the mapper starts it, as the CLI does. Once the project is
  loaded, the server dynamically registers `didOpen`/`didChange`/`didClose` (and, when the client
  allows it, the feature requests) for `{ pattern: "**/*.tsrx" }`
  (`RegisterContentMapperExtensions`). It needs the client capability
  `textDocument.synchronization.dynamicRegistration`.
- `custom/setContentMapperContributions` `{ contributions: [{ contributorId, extensions }],
  openDocuments }` declares extensions before any project exists. VS Code extensions call it
  through the TypeScript 7 extension's API `registerContentMappers(contributorId,
  contributions)`. An `inferredProjectContribution` (inline manifest) would also cover files
  outside any tsconfig; we do not need it.

**The probe.** `packages/tsrx-mapper/test/lsp.mjs` runs `tsc --lsp --stdio` on staged fixtures
over stdio. It sends `initialize` (pull diagnostics, dynamic sync registration, `runExternalCode`),
`initialized`, `custom/setContentMapperContributions` for `.tsrx`, and `didOpen` with
`languageId: "tsrx"`. Then it sends these requests:

| Request (on `app`, unless noted) | Result |
| --- | --- |
| `textDocument/diagnostic` on every file of every fixture | **Equal to the CLI goldens** (errors: position, code, first message line), except the one difference below |
| dynamic registration | `content-mapper-did-open` etc. for `**/*.tsrx` |
| hover `props.total` in `Loop.tsrx` | `(property) total: number` |
| hover on each character of `@for` (an atom) | `function For<…>` from `solid-js` (after the fix below) |
| definition of `props` | the parameter in `Loop.tsrx` |
| definition of `@for` | `For` in `solid-js/types/client/flow.d.ts` |
| definition of `Rows(…)` in `index.ts` | `export function Rows` in `Rows.tsrx` |
| completion after `props.` | `total` |
| references of `total` | the declaration and its 3 uses, all in `Loop.tsrx` |
| rename `@for` item `item` → `entry` | 2 edits at the authored binding and use |
| `didChange` fixing `toUpperCase` → `toFixed`, then diagnostics | `TS2339` gone, the others unchanged |
| documentSymbol (probe only) | `Loop` |

The mapper starts once per server session: 8.8 ms to `initialize`, 3 transforms in 3.3 ms for
the first project, and 0.3 ms to re-transform one file after an edit (the server's own timing
log).

**Fixed on the way: hover and definition on construct keywords.** At first only the last
column of `@for` hovered. An original position inside an atom maps to the atom's *virtual
start* (`tsrs:crates/tsrs_spanmap/src/spanmap.rs:641`, Go's `OriginalToVirtualPositions`: an
atom's interior is not interpolated; its end maps to the virtual end). Our head atom covered
`<__tsrx_For0`, so its start was the `<`, where there is nothing to hover. Now
`push_head` (`crates/solid_tsrx_typecheck/src/project.rs`) records the `<` as a plain atom and
the alias alone as the head atom (`Hover|Definition`). Every column of the keyword then lands on
the identifier. The virtual text is unchanged. The span map changed, so the package version went
to 0.0.2 (§1.1). `crates/solid_diff/snapshot.tsv` and the corpus snapshot: 0 outcomes moved.
`tests/atoms.rs` pins the split.

**Differences from the CLI** (in the test's `LSP_EXTRA`, or filtered by severity):

- After a mapper diagnostic, the CLI reports no semantic error anywhere, like tsc after a syntax
  error (§7.2). The server checks per file, so `index.ts` in `parse-error` shows `TS2305: Module
  './Broken.tsrx' has no exported member 'Broken'`. That is accurate: the broken file reads as
  `export {};`.
- The server also returns suggestion diagnostics (severity hint) that the CLI never prints:
  unused names (`TS6133`). Until mapper 0.0.3 they also included `TS6385`/`TS6387` "`Dynamic`
  is deprecated" on a dynamic tag `<{expr}>`: `Dynamic` is deprecated in `@solidjs/web` 2.0.4
  in favor of `dynamic()`, so an editor struck the tag through. [done, 0.0.3] The projection no
  longer imports `Dynamic`. It imports `dynamic` and the types `ComponentProps` and
  `ValidComponent`, and declares the helper the tag is written with:

  ```ts
  declare function __tsrx_Dynamic0<T extends ValidComponent>(props:
    { [K in keyof ComponentProps<T>]: ComponentProps<T>[K] } & { component: T | null | undefined | false }
  ): ReturnType<ReturnType<typeof dynamic>>;
  ```

  The props are `DynamicProps` written out. `dynamic(() => tag)` cannot be the JSX tag itself,
  because the tag must be a name and the expression can read local bindings, so it cannot be
  hoisted. The mapped type is needed. With `ComponentProps<T> & { component }`, or with the props
  of `dynamic<T>()`'s component, `T` is not inferred from `component` alone, and a bad tag
  (`component={42}`) or a bad prop on an intrinsic tag goes unreported. With the mapped type, the
  errors are the same as `Dynamic`'s, at the same positions, for every e2e golden (tsrs and tsgo)
  and for a scratch check of bad tags, bad props, missing props and conditional tags. Only
  messages that printed the alias `DynamicProps<…>` now print the type expanded. The declaration
  and the new import specifiers are atoms on the file's first dynamic tag, like the imports, so
  an unresolved `@solidjs/web` is reported there. In the editor (tsgo, `control-flow`'s
  `Events.tsrx`), hover on the tag's `{` shows the declared helper (with its `__tsrx_` aliases)
  where it showed `Dynamic`. Go-to-definition there now finds nothing; it used to go to `Dynamic`
  in `@solidjs/web`. The tag expression keeps its own mapping (definition of `props` in
  `<{props.as}>` goes to the parameter). `test/lsp.mjs` checks that no fixture has a
  deprecation hint (`TS6385` to `TS6387`). `crates/solid_diff/snapshot.tsv`: 5 `tsrx-projection`
  outcomes moved (the inputs with dynamic tags), nothing else.

**Not covered** [open]: signature help, code actions, formatting, semantic tokens, inlay hints
and folding in `.tsrx`. Edits go only through verbatim segments, which keep all features
(§7.5), so formatting would rewrite authored runs only. That is untested. A real VS Code session
runs the same feature checks (§8.5).

### 8.4 The editor path

**Chosen: D, through the TSRX team's extension.** The TypeScript 7 VS Code extension
(`TypeScriptTeam.native-preview`) runs `typescript@7.1` from the workspace (`js/ts.tsdk.path`)
once `js/ts.experimental.useTsgo` is on. The TSRX extension from the marketplace
(`TSRX.tsrx-vscode-plugin`, 2.2.4 tested) declares the `tsrx` language, activates the TypeScript
7 extension when a `.tsrx` file opens, and calls its `registerContentMappers` with `.tsrx`. The
mapper is whatever each project's tsconfig `contentMappers` names, so it runs ours unchanged. It
adds a TextMate grammar that knows `@for (…; index i; key k)`, `@empty`, `@switch`/`@case`,
`@try`/`@pending`/`@catch`, CSS in `<style>`, snippets, closing tags and its own language
server. Setup: [`packages/tsrx-mapper/README.md`](../packages/tsrx-mapper/README.md#editors).

We had our own extension for this (`packages/vscode-tsrx`: the language, a grammar and the one
`registerContentMappers` call). It was removed once the TSRX extension passed the same checks in
a real VS Code (§8.5).

**One requirement the TSRX extension adds: a tsrx target compiler in the project.** Its language
server (its own, beside TypeScript 7) builds its virtual code with a tsrx compiler package
(`@tsrx/solid`, `@tsrx/react`, …) found in `node_modules` or named by tsconfig
`"tsrx": { "compiler": … }`. With none, every request to it fails, and `textDocument/completion`
never answers: VS Code waits for every completion provider, so **`.tsrx` gets no completion at
all**, not even TypeScript's (checked over raw LSP against its `server.js` and in VS Code). With
`@tsrx/solid` (0.4.18) as a devDependency, everything passes. That compiler feeds only the TSRX
server's own features; types still come from our mapper.

**Verification status.** The server side is tested in CI (`packages/tsrx-mapper/test/lsp.mjs`).
The VS Code path was checked by hand with a real VS Code (§8.5); there is no CI job for it any
more, since it would only test a marketplace extension we do not own.

**tsrs's own server (option A, later).** tsrs has already ported the LSP surface:
`setContentMapperContributions` parsing, `runExternalCode`, and the dynamic registrations
(`tsrs:crates/tsrs_lsp/src/server.rs:619-700`, `:3337-3470`). What it lacks is a mapper host in
the project system's compiler host (`tsrs_project/src/compilerhost.rs` returns
`ErrProjectUnavailable` for mapped files) and the span-map features in `ls`, with the 57
skipped fourslash groups as their tests (`tsrs:notes/contentmappers.md`, phase 2). When it lands,
the same mapper works against it unchanged, because the protocol is identical (it has, §4
update). Estimate for contributing it [inferred]: 2–3 weeks for someone who knows the tsrs port
conventions, mostly mechanical against the Go reference. Not needed for us now. Our own
LSP over `tsrs --api` (B) or a position-mapping proxy (C) are not needed at all.

**Commands to reproduce**

```sh
pnpm install && pnpm --dir packages/tsrx-mapper run build
cd packages/tsrx-mapper
node test/e2e.mjs                  # tsrs and tsgo, every fixture; shim, repository, override on app
node test/lsp.mjs                  # tsgo --lsp on every fixture, plus the feature checks
pnpm run bench -- 1000 5           # §8.1 / §8.2 tables
```

### 8.5 The editor path in a real VS Code

Checked 2026-12-01 with VS Code 1.148.0 stable, `TypeScriptTeam.native-preview` 1.0.1 and 1.0.2
and `TSRX.tsrx-vscode-plugin` 2.2.4 (all from the marketplace), `typescript@7.1.0-beta` as a user
`js/ts.tsdk.path`, tsrx-mapper's fixtures staged in the installed layout, through the VS Code API
(`@vscode/test-electron` 3.1.0, a fresh profile per run). The same harness first ran our former
`vscode-tsrx` extension, for the comparison column. The `.tsrx` files are opened *before* any
`.ts` file, so the project loads only through `registerContentMappers`.

| Check | Ours (`vscode-tsrx`, removed) | TSRX extension + our mapper |
| --- | --- | --- |
| `.tsrx` opens as `tsrx`; TypeScript 7 extension active with `registerContentMappers` | yes | yes |
| errors of the `app`, `control-flow` `.tsrx` files and `index.ts` | equal to `expected.txt` | equal to `expected.txt` |
| hover `props.total` / every column of `@for` | `(property) total: number` / `function For<…>` | same |
| definition `props` / `@for` / `Rows(…)` in `index.ts` | parameter / `For` in `solid-js` / `Rows.tsrx` | same |
| completion after `props.` | `total` | `total` plus TSRX snippets (`@for-index`, `@empty`, …) with `@tsrx/solid` installed; **hangs** without it (§8.4) |
| references of `total`; rename of the `@for` item | 4 locations; 2 edits | same |
| `applyEdit` + `save()` fixing `toUpperCase` | `TS2339` gone, the rest unchanged | same |
| closing tag on typing `>` | no | yes (with `@tsrx/solid`) |
| document symbols | from TypeScript 7 | the same list |
| folding ranges | none | none |
| grammar | TSX + the `@` keywords | full TSRX grammar (`@for` headers, `@empty`, `<style>` as CSS) |
| parse error in `Broken.tsrx` | `solid-tsrx1` once | `solid-tsrx1`, plus the TSRX server's own `TSRX` copy when `@tsrx/solid` is installed |
| beside `packages/vscode-solid` | both active | both active; diagnostics and hovers merge, nothing conflicts |

Notes:

- The parse error shows twice because the TSRX extension hides its own compile errors only once
  it sees the *TSRX mapper's* (source `TSRX`, numeric code); ours use the source `solid-tsrx`.
  With vscode-solid running, solid-lsp reports it a third time (`solid/parse`), as before.
- On syntax only our compiler accepts: tsrx's parser (`@tsrx/core` 0.5.5, the one in the
  extension) parses every fixture except the deliberate parse error, and with `@tsrx/solid` the
  TSRX server reports nothing on `control-flow` (every control-flow form, dynamic tags, scoped
  styles). So no false errors there.
- In both setups, an importer of a file with a parse error shows `TS2305` (the server checks per
  file, §8.3), where the CLI stops at the parse error.
- *`js/ts.tsdk.path` only as a workspace setting* is ignored until the user picks "Use Workspace
  Version" (the TypeScript 7 extension's prompt, kept in its workspace state); before that
  `.tsrx` gets no TypeScript features. This is the TypeScript 7 extension's behavior, so it is
  the same with either extension; the TSRX extension also shows a notice with a **Use Project
  TypeScript** button when TypeScript 7 is on without `js/ts.tsdk.path`.

**Gotcha:** VS Code's IPC socket lives in `--user-data-dir`, and a Unix socket path must stay under
104 bytes, so the harness's profile goes in the system temporary directory.

Not covered in VS Code either: signature help, code actions, formatting, semantic tokens, inlay
hints (§8.3). Folding returns no ranges.

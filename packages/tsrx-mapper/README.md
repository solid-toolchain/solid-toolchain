# @yumemi-thomas/solid-toolchain-tsrx-mapper

> **Experimental, private, not published.** Part of [solid-toolchain](../../README.md). Design:
> [`docs/typecheck-design.md`](../../docs/typecheck-design.md).

Type-check Solid `.tsrx` files with [tsrs](https://github.com/oxc-project/tsrs) (oxc's Rust
port of TypeScript 7) on the command line, and in editors with TypeScript 7.1's own language
server (see [Editors](#editors)). Both run this package as a **content mapper**: it hands each `.tsrx`
file to the native `solid-tsrx-mapper` (crate `crates/solid_tsrx_mapper`), which answers with
the virtual TSX of the TSRX typecheck projection (the program `projectTsrxForTypecheck` prints)
and a span map, and tsrs reports every diagnostic at its `.tsrx` file(line,col).

```text
src/Rows.tsrx(5,16): error TS2551: Property 'toFixed' does not exist on type 'string'. Did you mean 'fixed'?
src/Loop.tsrx(6,25): error TS2769: No overload matches this call.
  The last overload gave the following error.
    Type 'number' is not assignable to type 'false | readonly any[] | null | undefined'.
src/Switch.tsrx(8,7): error TS2367: This comparison appears to be unintentional because the types '"a" | "b"' and '"c"' have no overlap.
src/Broken.tsrx(2,12): error solid-tsrx1: Unexpected token
```

## Setup

Nothing is on npm. `.github/workflows/binaries.yml` builds `solid-tsrx-mapper` for every
platform package and uploads the tarballs in its `packages` artifact (with the compiler's):

| Platform package (`@yumemi-thomas/solid-toolchain-tsrx-mapper-…`) | Target | Install-tested in CI |
| --- | --- | --- |
| `darwin-arm64` | `aarch64-apple-darwin` | yes |
| `darwin-x64` | `x86_64-apple-darwin` | no (built and packed) |
| `linux-x64-gnu` | `x86_64-unknown-linux-gnu`, glibc 2.17+ | yes |
| `linux-arm64-gnu` | `aarch64-unknown-linux-gnu`, glibc 2.17+ | no (built and packed) |
| `linux-x64-musl` | `x86_64-unknown-linux-musl`, static | yes (Alpine) |
| `linux-arm64-musl` | `aarch64-unknown-linux-musl`, static | no (built and packed) |
| `win32-x64-msvc` | `x86_64-pc-windows-msvc` | yes |

The main package lists them all as `optionalDependencies` (`os`, `cpu` and `libc` pick one),
at its own version, and carries the Windows shim as `bin/solid-tsrx-mapper.exe`. Install the
main tarball and your platform's with npm:

```sh
gh run download -R yumemi-thomas/solid-toolchain \
  $(gh run list -R yumemi-thomas/solid-toolchain -w binaries.yml -b main -s success -L 1 --json databaseId --jq '.[0].databaseId') \
  -n packages -D solid-toolchain-packages
npm install -D tsrs@7.1.0-beta.tsrs9 solid-js @solidjs/web \
  ./solid-toolchain-packages/yumemi-thomas-solid-toolchain-tsrx-mapper-0.0.5.tgz \
  ./solid-toolchain-packages/yumemi-thomas-solid-toolchain-tsrx-mapper-darwin-arm64-0.0.5.tgz
```

npm skips the other platform packages (they are not on the registry). `test/install.mjs` is
this install, checked: `node test/install.mjs <dir with the tarballs> [platform]` installs them
into an empty project, type-checks a `.tsrx` file with tsrs and expects the planted error at
its `.tsrx` position. Other package managers lay the platform package out next to the main one
only when it is a dependency of it, which an install from two tarballs does not do with pnpm;
use npm for the artifacts, or set `SOLID_TSRX_MAPPER_BINARY` to the binary.

```jsonc
// tsconfig.json
{
  "compilerOptions": {
    "strict": true,
    "noEmit": true,
    "jsx": "preserve",
    "jsxImportSource": "@solidjs/web",
    "module": "esnext",
    "moduleResolution": "bundler"
  },
  "contentMappers": [
    { "package": "@yumemi-thomas/solid-toolchain-tsrx-mapper", "extensions": [".tsrx"] }
  ],
  "include": ["src"]
}
```

```sh
npx tsrs -p . --noEmit --runExternalCode
```

- `--runExternalCode` is required: without it tsrs refuses to start mappers (`TS18068`).
- `include` picks up `.tsrx` files once the extension is declared, and `.ts` files can
  `import { App } from "./App.tsrx"`.
- `solid-js` and `@solidjs/web` must be installed: the virtual TSX imports Solid's control-flow
  components (`For`, `Show`, …) from them.
- Use `--singleThreaded` when you need a stable diagnostic order (tsrs#725).
- TypeScript 7.1 itself (`typescript@7.1.0-beta`, the release tsrs 0.20 ports) runs the
  same mapper and prints the same diagnostics: `npx tsc -p . --noEmit --runExternalCode`.

## Diagnostics

- Type errors in authored code are at their `.tsrx` position (columns in UTF-16 units, as tsc
  prints them), with CRLF line endings and a byte-order mark too.
- Type errors on code the projection generates are at the authored syntax it stands for: `@for`
  over a non-iterable at the iterable (the generated `each=`), a `@case` that can never match
  at `@case <test>:`, an unresolvable `solid-js` at the first `@for`/`@if`/… that needs it, the
  scaffolding of a code block at `@{` (atom segments; design §2.2).
- A file the compiler's TSRX frontend rejects is reported as `error solid-tsrx1: <message>`
  (parse) or `solid-tsrx2` (transform), the compiler's error at its position, once. The file is
  read as the parser's editor recovery of it, so it keeps its types (an incomplete edit, such as
  an unclosed `@if`, does not take the file's types away), or as `export {};` when even the
  recovery fails (an incomplete expression, `{1 +}`). `solid-tsrx3` is an internal error, over
  `export {};`. tsrs, like tsc, then reports no semantic errors in the whole program; the
  language server still does, per file.
- An authored TypeScript syntax error the engine accepts but the compiler's TypeScript parse
  rejects (a type union missing its `|`) is the compiler's error, and the checker reports its own
  syntax error at the spot too (`TS1005: ';' expected.`; the compiler's message for those has
  no position, so it is at the file start), as it would in a `.tsx` file.
- tsrs's note "This location is in virtual code produced by the content mapper" means a
  diagnostic fell entirely on generated whitespace or an inserted `;`, which no atom covers; no
  test case produces one.

## How it runs

`package.json` declares `"typescript": { "contentMapper": { "exec": ["./bin/solid-tsrx-mapper"] } }`.
The checker starts that file once per run (once per session in an editor), in this package's
directory, and talks to it over stdio:

- **macOS and Linux:** `bin/solid-tsrx-mapper` is a `sh` script that `exec`s the native binary
  `solid-tsrx-mapper` at the root of the platform package (`darwin-arm64`, `darwin-x64`,
  `linux-<arch>-gnu`, then `linux-<arch>-musl`: either runs on Linux, and the package manager
  installed the one matching the C library), next to this package or in its own
  `node_modules`. The checker then talks to the binary itself; the script costs about 3 ms (one
  `uname`).
- **Windows:** tsrs (Rust's `Command`) and tsc (Go's `exec.LookPath`) start
  `bin/solid-tsrx-mapper.exe` first. That is the native shim (`crates/solid_tsrx_mapper_shim`),
  which runs `solid-tsrx-mapper.exe` from `win32-x64-msvc` with inherited stdio and passes its
  exit code on. `binaries.yml` builds it on Windows and packs it into the main package.
- **Fallbacks, in order:** `SOLID_TSRX_MAPPER_BINARY` when set (always first); the platform
  package; else `node launcher.mjs`, which finds the binary as before (the override, the
  platform package, or this repository's newer `target/{release,debug}` build: `pnpm run
  build`). An unknown platform, or this package used from the repository, goes through Node
  (about 30 ms more per run).
- **Windows development in this repository:** copy `target/release/solid-tsrx-mapper-shim.exe`
  to `bin/solid-tsrx-mapper.exe` (ignored by git); it falls back to the launcher like the
  `sh` script.

No install script is involved: a `postinstall` that linked the binary into place was tried and
dropped, because pnpm 11 fails the install (`ERR_PNPM_IGNORED_BUILDS`) for a dependency with an
unapproved build script, and npm 11.20 warns about one.

The binary answers transforms on a thread pool (tsrs sends them concurrently) and caches
results per project by file name and content hash.

`solid-check` and `solid-lsp` (the builds with the type layer, `tools/types`) read the same
`contentMappers` entry for their Solid rules' type questions, but never start this binary: tsrs
runs in their process, and they serve their own build's mapper to it on a thread (ARCHITECTURE.md
D12). The package only has to be installed, so tsrs resolves it; its version does not matter to
them.

## Version

**The package version is part of tsrs's cache key** (`name@version`): bump it whenever the
projection output (text, span map or diagnostics) changes. `test/version.mjs` (CI, and
binaries.yml on the release build) enforces it: the SHA-256 of `solid-tsrx-mapper --transform`
over every `test/fixtures` `.tsrx` must equal `test/projection.json`'s, which is recorded for
one version, and the platform packages (`npm/<platform>`) and `optionalDependencies` must have
the main package's version. After a projection change: bump `version` in `package.json`, then
`UPDATE=1 node test/version.mjs` (it rewrites the platform versions and re-records the hash,
and refuses while the version is unchanged).

## Editors

TypeScript 7.1's language server (`tsc --lsp --stdio` from `typescript@7.1.0-beta`) runs this
mapper unchanged: diagnostics, hover, go to definition (also from `.ts` into `.tsrx`, and from
`@for` to Solid's `For`), completion, references and rename work in `.tsrx` files, a dynamic
tag's closing `</{expr}>` included (projected a second time). One rename is declined: a binding
a shorthand attribute `{title}` reads, which TypeScript would write `{label}`, renaming the
attribute too; [`solid-lsp`](../../crates/solid_lsp/README.md#rename) answers it
(`title={label}`). tsrs's own
language server (`tsrs --lsp --stdio`, `tsrs@7.1.0-beta.tsrs9`) runs it too and passes the same
checks (`LSP_SERVER=tsrs node test/lsp.mjs`). `test/lsp.mjs` checks the server side, and the
design doc's §8 has the full spike and the VS Code check (§8.5).

### VS Code

Use the TSRX team's extension with the TypeScript 7 extension; the TSRX extension hands `.tsrx`
to TypeScript 7, which runs the mapper this project's tsconfig names.

1. Extensions: [`TypeScriptTeam.native-preview`](https://marketplace.visualstudio.com/items?itemName=TypeScriptTeam.native-preview)
   (1.0.1 and 1.0.2 tested) and
   [`TSRX.tsrx-vscode-plugin`](https://marketplace.visualstudio.com/items?itemName=TSRX.tsrx-vscode-plugin)
   (2.2.4 tested).
2. In the project:

   ```sh
   pnpm add -D typescript@7.1.0-beta @yumemi-thomas/solid-toolchain-tsrx-mapper @tsrx/solid
   ```

   `@tsrx/solid` is required by the TSRX extension, not by the mapper: its own language server
   (snippets, closing tags, CSS in `<style>`) needs a tsrx target compiler in the project, and
   without one `.tsrx` gets **no completion at all** (its completion request never answers,
   and VS Code waits for it). Types and errors still come from this mapper.

   ```jsonc
   // tsconfig.json (every tsconfig that contains .tsrx files)
   {
     "compilerOptions": { "jsx": "preserve", "jsxImportSource": "@solidjs/web", "moduleResolution": "bundler", "strict": true },
     "contentMappers": [{ "package": "@yumemi-thomas/solid-toolchain-tsrx-mapper", "extensions": [".tsrx"] }],
     "include": ["src"]
   }
   ```

   Not `@tsrx/content-mapper`, which the TSRX extension's README names: that is the tsrx
   team's mapper; this entry makes TypeScript 7 run ours.
3. Settings (user settings, or `.vscode/settings.json`):

   ```jsonc
   {
     "js/ts.experimental.useTsgo": true,
     "js/ts.tsdk.path": "node_modules/typescript"   // the project's TypeScript 7.1
   }
   ```

   A *workspace* `js/ts.tsdk.path` is used only after you allow it: the TypeScript 7 extension
   asks once ("Use Workspace Version"; also the command "TypeScript: Select TypeScript
   Version"). Until then `.tsrx` gets no TypeScript features. A user setting is used as is. The
   TypeScript 7 extension's built-in 7.0.2 cannot run content mappers.
4. Trust the workspace: the mapper is a program the TypeScript server starts.

Open a `.tsrx` file: errors appear at their `.tsrx` positions, and hover, go to definition,
completion, references and rename work, also before any `.ts` file is open.
[`packages/vscode-solid`](../vscode-solid/README.md) runs beside it for the Solid compiler's
diagnostics and hovers.

Known differences:

- A parse error shows twice, as `solid-tsrx1` (this mapper) and as `TSRX` (the TSRX extension's
  server, which hides its copy only for the tsrx team's own mapper); with vscode-solid, a third
  time as `solid/parse`.
- The TSRX extension warns that its TypeScript server plugin "will not be loaded because
  TypeScript 7 is enabled": harmless (that plugin is for TypeScript 5.9 and 6).
- No folding ranges in `.tsrx`.

### Other notes

- The server reports errors per file: after a parse error in `Broken.tsrx`, an importer of it
  shows `TS2305` in the editor, where the CLI stops at the parse error.
- Suggestions the CLI does not print show too, such as unused names (`TS6133`). A dynamic tag
  `<{expr}>` is not struck through: since 0.0.3 its helper is declared from `dynamic()` instead
  of importing `Dynamic`, which is deprecated in `@solidjs/web` 2.0.4.
- A file the compiler rejects keeps its types: since 0.0.5 it is the parser's editor recovery
  with the compiler's error (0.0.4 served the stub module with the error, 0.0.3 the recovery
  without it). Hover, completion and definition work in it and from its importers
  (`test/lsp.mjs`, fixture `recovery`).

## Tests and benchmark

```sh
pnpm run build                # cargo build --release -p solid_tsrx_mapper -p solid_tsrx_mapper_shim
pnpm test                     # test/e2e.mjs: tsrs and tsgo on test/fixtures/*, output == expected.txt
node test/lsp.mjs             # tsgo's language server on the fixtures (diagnostics == the goldens) and app
                              # (app/src/Names.tsrx: a dynamic tag's closing tag renamed and found,
                              # the shorthand-bound rename declined, a prop rename not writing into it)
node test/version.mjs         # projection hash == test/projection.json for this version; lockstep
UPDATE=1 node test/e2e.mjs    # re-record the goldens (from tsrs)
pnpm run bench -- 1000 5      # test/bench.mjs: N generated components, best of R
```

The fixtures (`test/fixtures/<project>/`): `app` (a `.ts` importer, non-ASCII columns, `@for`
over a number), `control-flow` (planted errors in every form: `@if`/`@else if`/`@else`, `@for`
with `index`/`key`/`@empty`, `@switch`/`@case`/`@default`, `@try`/`@pending`/`@catch`, code
blocks, a scoped `<style>`, event handlers, refs, a dynamic tag, a shorthand prop), `encodings`
(CRLF, BOM), `missing-solid` (`solid-js` not installed; `stage.json` omits its link),
`parse-error` (unrecoverable: the stub module) and `recovery` (files the compiler rejects, served
as the editor recovery with the compiler's error).

Benchmark (macOS, 14 CPUs, load 4–7 from other work, 1000 generated components, best of 5,
tsrs 0.20.0-ts7.1.0-beta and TypeScript 7.1.0-beta; two runs, the range shown). Every arm
starts through its Node launcher (`tsrs`, `tsc`), which the editor does not pay:

| Arm | ms |
| --- | ---: |
| tsrs + mapper, default threads | 104–109 |
| tsrs + mapper, `--singleThreaded` | 306–337 |
| tsrs + mapper through `node launcher.mjs`, default threads | 129–140 |
| tsrs + mapper through `node launcher.mjs`, `--singleThreaded` | 331–359 |
| tsrs on the pre-projected `.tsx` mirror, default threads | 89–93 |
| tsrs on the mirror, `--singleThreaded` | 163–179 |
| TypeScript 7.1 (tsgo) + mapper, default threads | 175–205 |
| tsgo + mapper, `--singleThreaded` | 603–611 |
| tsgo on the mirror, default threads | 162–171 |
| tsgo on the mirror, `--singleThreaded` | 397–412 |
| tsc 6.0.3 on the mirror (projection cost excluded) | 1841–2008 |
| the mapper alone: launcher + 1000 transforms over the protocol | 66–73 |
| of which projection, summed over the mapper's threads (`--stats`) | 173–176 |

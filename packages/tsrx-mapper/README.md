# @yumemi-thomas/solid-toolchain-tsrx-mapper

> **Experimental, private, not published.** Part of [solid-toolchain](../../README.md). Design:
> [`docs/typecheck-design.md`](../../docs/typecheck-design.md).

Type-check Solid `.tsrx` files with [tsrs](https://github.com/oxc-project/tsrs) (oxc's Rust
port of TypeScript 7). tsrs runs this package as a **content mapper**: it hands each `.tsrx`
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

```sh
pnpm add -D tsrs@0.20.0-ts7.1.0-beta @yumemi-thomas/solid-toolchain-tsrx-mapper
```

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
- Editors: tsrs's language server does not run content mappers yet; keep the Volar-style path
  (`projectTsrxForTypecheck`) there for now (design §4).

## Diagnostics

- Type errors in authored code are at their `.tsrx` position (columns in UTF-16 units, as tsc
  prints them), with CRLF line endings and a byte-order mark too.
- Type errors on code the projection generates are at the authored syntax it stands for: `@for`
  over a non-iterable at the iterable (the generated `each=`), a `@case` that can never match
  at `@case <test>:`, an unresolvable `solid-js` at the first `@for`/`@if`/… that needs it, the
  scaffolding of a code block at `@{` (atom segments; design §2.2).
- A file the TSRX frontend rejects is read as `export {};` and reported as
  `error solid-tsrx1: <message>` (parse) or `solid-tsrx2` (transform) at the frontend's
  position; `solid-tsrx3` is an internal error. tsrs, like tsc, then reports no semantic errors.
- tsrs's note "This location is in virtual code produced by the content mapper" means a
  diagnostic fell entirely on generated whitespace or an inserted `;`, which no atom covers; no
  test case produces one.

## How it runs

`package.json` declares `"typescript": { "contentMapper": { "exec": ["node", "./launcher.mjs"] } }`.
tsrs starts the launcher once per run (in this package's directory); the launcher hands stdio
to the native binary, found in this order:

1. `SOLID_TSRX_MAPPER_BINARY`;
2. the platform package `@yumemi-thomas/solid-toolchain-tsrx-mapper-<platform>-<arch>[-gnu]`
   (not built or published yet);
3. in this repository, the newer of `target/release` and `target/debug` (`pnpm run build`).

The binary answers transforms on a thread pool (tsrs sends them concurrently) and caches
results per project by file name and content hash. **The package version is part of tsrs's
cache key**: bump it whenever the projection output changes.

## Tests and benchmark

```sh
pnpm run build                # cargo build --release -p solid_tsrx_mapper
pnpm test                     # test/e2e.mjs: tsrs on test/fixtures/*, output == expected.txt
UPDATE=1 node test/e2e.mjs    # re-record the goldens
pnpm run bench -- 1000 5      # test/bench.mjs: N generated components, best of R
```

The fixtures (`test/fixtures/<project>/`): `app` (a `.ts` importer, non-ASCII columns, `@for`
over a number), `control-flow` (planted errors in every form: `@if`/`@else if`/`@else`, `@for`
with `index`/`key`/`@empty`, `@switch`/`@case`/`@default`, `@try`/`@pending`/`@catch`, code
blocks, a scoped `<style>`, event handlers, refs, a dynamic tag, a shorthand prop), `encodings`
(CRLF, BOM), `missing-solid` (`solid-js` not installed; `stage.json` omits its link) and
`parse-error`.

Benchmark (macOS, 14 CPUs, load ≈ 7 from other work, 1000 generated components, best of 5,
tsrs 0.20.0-ts7.1.0-beta; two interleaved runs each, the range shown):

| Arm | ms |
| --- | ---: |
| tsrs + mapper, default threads | 127–128 |
| tsrs + mapper, `--singleThreaded` | 324–325 |
| tsrs on the pre-projected `.tsx` mirror, default threads | 87–88 |
| tsrs on the mirror, `--singleThreaded` | 168–177 |
| tsc 6.0.3 on the mirror (projection cost excluded) | 1792–1807 |
| the mapper alone: launcher + 1000 transforms over the protocol | 62–68 |
| of which projection, summed over the mapper's threads (`--stats`) | 167–175 |

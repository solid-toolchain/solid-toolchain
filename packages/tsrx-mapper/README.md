# @yumemi-thomas/solid-toolchain-tsrx-mapper

> **Experimental, private, not published.** Part of [solid-toolchain](../../README.md). Design:
> [`docs/typecheck-design.md`](../../docs/typecheck-design.md).

Type-check Solid `.tsrx` files with [tsrs](https://github.com/oxc-project/tsrs) (oxc's Rust
port of TypeScript 7). tsrs runs this package as a **content mapper**: it hands each `.tsrx`
file to the native `solid-tsrx-mapper` (crate `crates/solid_tsrx_mapper`), which answers with
the virtual TSX of `projectTsrxForTypecheck` and a span map, and tsrs reports every diagnostic
at its `.tsrx` file(line,col).

```text
src/Rows.tsrx(5,16): error TS2551: Property 'toFixed' does not exist on type 'string'. Did you mean 'fixed'?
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
  prints them).
- A file the TSRX frontend rejects is read as `export {};` and reported as
  `error solid-tsrx1: <message>` (parse) or `solid-tsrx2` (transform) at the frontend's
  position; `solid-tsrx3` is an internal error. tsrs, like tsc, then reports no semantic errors.
- **Known limit:** an error whose span is only generated code (for example `@for` over a
  non-iterable, reported on the generated `<For>` tag) has no authored location yet: tsrs prints
  it at a nearby authored position with the note "This location is in virtual code produced by
  the content mapper". Atom segments (design step 6) will put it on the construct head.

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

Benchmark (macOS, 14 CPUs, 1000 generated components, best of 5, tsrs 0.20.0-ts7.1.0-beta):

| Arm | ms |
| --- | ---: |
| tsrs + mapper, default threads | 131 |
| tsrs + mapper, `--singleThreaded` | 355 |
| tsrs on the pre-projected `.tsx` mirror, default threads | 85 |
| tsrs on the mirror, `--singleThreaded` | 168 |
| tsc 6.0.3 on the mirror (projection cost excluded) | 1852 |
| the mapper alone: launcher + 1000 transforms over the protocol | 65 |

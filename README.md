# solid-toolchain

[![CI](https://github.com/solid-toolchain/solid-toolchain/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/solid-toolchain/solid-toolchain/actions/workflows/ci.yml)
[![Binaries](https://github.com/solid-toolchain/solid-toolchain/actions/workflows/binaries.yml/badge.svg?branch=main)](https://github.com/solid-toolchain/solid-toolchain/actions/workflows/binaries.yml)

An **experimental, independent** toolchain for [Solid](https://github.com/solidjs/solid), built
around a rebuilt native JSX compiler (Rust, [Oxc](https://oxc.rs), Node-API and WASI bindings).

> **Not affiliated with or endorsed by the Solid project or its maintainers.** This repository
> is derived from Solid's compiler (`packages/compiler` of the Solid monorepo, MIT), with its
> history. Nothing here is published: every `package.json` is `"private": true`, and the package
> names (`@yumemi-thomas/solid-toolchain-compiler*`) are placeholders. For production use, use
> the official [`@solidjs/compiler`](https://www.npmjs.com/package/@solidjs/compiler).

## Status

- **Compiler**: the layered rebuild of Solid's native compiler (see [`DESIGN.md`](DESIGN.md)).
  Its output is byte-identical to the rebuild branch it was split from: 0 of 98,234 in-repo
  outcomes and 0 of 263,735 corpus outcomes move, and the corpus ledger holds.
- **Vite plugin**: a fork of `@solidjs/vite-plugin` 3.0.1 on this compiler
  (`packages/vite-plugin/`, with upstream's history): one compiler call per JSX module, hook
  filters that keep plain scripts out of JavaScript, parallel compiles. Upstream's suites pass
  unchanged; 27–33% faster builds and client dev transforms than the official plugin on the
  benchmark app. See [`packages/vite-plugin/README.md`](packages/vite-plugin/README.md) and
  [`ARCHITECTURE.md`](ARCHITECTURE.md) §3.1.
- **Target architecture** (analysis session, caches, facts API, diagnostics with fixes, lint
  checks, lossless tokens, module summaries): [`ARCHITECTURE.md`](ARCHITECTURE.md).

## Layout

```
Cargo.toml                 Cargo workspace (virtual): crates/* + packages/compiler
crates/
  solid_kernel … solid_compile   the compiler's layers (DESIGN.md, "Crates")
  solid_style, solid_tsrx*        scoped CSS, TSRX frontend and typecheck projection
  solid_diff                      snapshot harness (solid-diff) + crates/solid_diff/snapshot.tsv
  solid_fuzz                      property fuzzer (solid-fuzz) and its gate
  solid_equiv                     runtime-equivalence harness (solid-equiv): outputs run in Node + jsdom
  solid_check_cli, solid_lsp      solid-check and solid-lsp, built here without the type layer
tools/types/               the types workspace: its own Cargo.lock, tsrs (solid_types_tsrs) and
                           solid-check/solid-lsp with the type layer linked (ARCHITECTURE.md D12)
packages/
  compiler/                napi host crate (`solidjs-compiler`) + the npm package
    src/ build.rs tests/ benches/    Rust host, Rust API (compile_program, style)
    index.js types.d.ts npm/         JS entry, types, platform package stubs
    __tests__/                       vitest suites (fixtures, Babel parity, passes, runtime)
    corpus/ scripts/                 real-world corpus ledger and its CLI, benchmarks
  vite-plugin/             fork of @solidjs/vite-plugin 3.0.1 on this compiler (private)
    src/ examples/ e2e/              upstream's plugin, example apps and Playwright spec
    src/fork-*.test.ts test/         the fork's own tests
    bench/                           build/dev time against the official plugin
conformance/solid/         upstream Solid compile inputs, vendored (see "Upstream sync")
docs/                      compiler design notes from the rebuild (historical: monorepo paths)
docs/research/             background research (rsvelte / ReactiveScript tooling study)
scripts/sync-conformance.mjs
```

The Rust workspace sits at the root so future tooling crates (lint, analysis, formatter, LSP)
live beside the compiler's under `crates/`; JS packages (the compiler's npm package, the Vite
plugin) live under `packages/`. The napi host is a workspace member at
`packages/compiler`, next to the `package.json` that `napi build` reads. tsrs (the lint rules'
type layer) is the exception: it pins exact versions of crates the compiler shares
(`unicode-id-start`), so it lives in a second workspace, `tools/types`, whose lockfile alone
holds those pins; the main workspace never depends on it (CI's `lockfiles` job checks).

## Build and test

Requirements: Rust (the toolchain in `rust-toolchain.toml` installs itself through rustup),
Node 24+ and pnpm 11.

```sh
pnpm install
pnpm run build:debug                 # the napi binding (packages/compiler/compiler.node)

# Rust: every crate, three feature variants
cargo test --workspace
cargo test --workspace --exclude solid_diff --no-default-features
cargo test --workspace --exclude solid_diff --no-default-features --features solidjs-compiler/tsrx
cargo clippy --workspace --all-targets -- -D warnings

# the types workspace: tsrs in process, solid-check and solid-lsp with the type layer
# (tools/types/target/{debug,release}/solid-{check,lsp}; its own Cargo.lock)
cargo test --manifest-path tools/types/Cargo.toml --workspace
cargo clippy --manifest-path tools/types/Cargo.toml --workspace --all-targets -- -D warnings
cargo build --release --manifest-path tools/types/Cargo.toml

# the output contract
node packages/compiler/scripts/corpus.mjs fetch   # third-party corpus at pinned commits (ignored)
cargo run -p solid_diff --release                 # 0 moved against crates/solid_diff/snapshot.tsv
cargo test -p solid_fuzz --release --test short   # fuzz gate

# behaviour (needs pnpm install): two compilers' outputs executed and compared
cargo test -p solid_equiv --release -- --include-ignored   # pairs, A/A on the DOM probes
cargo run -p solid_equiv --release                          # A/A: conformance + probes, 0 different
cargo run -p solid_equiv --release -- --official /tmp/official \
  --expected crates/solid_equiv/official-expected.tsv       # against official 2.0.3, as recorded

# JS
cd packages/compiler
pnpm exec vitest run                 # native binding
pnpm run build && node scripts/corpus.mjs run     # corpus ledger, with Babel verdicts

# Vite plugin (needs the binding above)
cd packages/vite-plugin
pnpm exec vitest run                 # upstream's unit suite + the fork's tests
pnpm run build && pnpm run test      # dist/, then examples/vite-8 + the Playwright spec
pnpm run bench                       # fork vs official plugin
```

`solid_diff`'s control tests assert on real-world inputs, so run `corpus.mjs fetch` before
`cargo test --workspace`. CI (`.github/workflows/ci.yml`) runs all of the above.

## Dependencies on Solid

The compiler is standalone; it does not need a Solid checkout.

- **Reference compiler**: Babel parity suites and the corpus's Babel verdicts use the published
  `@solidjs/babel-plugin` 2.0.3 (Babel itself pinned to the versions the expectations were
  recorded with, `pnpm-workspace.yaml`).
- **Runtime**: suites that execute compiled output bundle the published `solid-js`,
  `@solidjs/web`, `@solidjs/signals` and `@solidjs/universal` 2.0.4 production builds
  (`packages/compiler/__tests__/runtime/`).
- **Compile inputs**: `conformance/solid/` vendors Solid's compiler fixtures
  (`packages/babel-plugin/test/__*_fixtures__`, sources and expected outputs) and the JSX/TSX
  sources of Solid's runtime tests and examples, as compile inputs only.

### Verified in the Solid monorepo

These suites run Solid's own runtime tests against a compiler and live in the Solid monorepo;
they are not copied here. To run them against this compiler, build it here and point the
monorepo's `@solidjs/compiler` at it (the monorepo resolves the compiler from its workspace,
`pnpm-workspace.yaml` overrides), then from the Solid repository root:

```sh
pnpm install && pnpm build
pnpm --filter @solidjs/web test            # client, server and hydration configs
pnpm --filter solid-js test
pnpm --filter @solidjs/element test
LOWER_SHOW=1 JSX_COMPILER=native pnpm --filter @solidjs/web test   # <Show> lowered
node packages/compiler/scripts/examples.mjs                        # build every example
```

## Binaries

Nothing is published to npm. `.github/workflows/binaries.yml` (every push to `main` that touches
the compiler or the `.tsrx` mapper, and on demand: `gh workflow run binaries.yml`) builds the
binding for linux-x64-gnu, linux-arm64-gnu (glibc 2.17 and later), darwin-arm64, darwin-x64,
win32-x64-msvc and wasm32-wasi, runs the vitest suites on the linux-x64, darwin-arm64 and WASI
builds, builds the `.tsrx` content mapper (`solid-tsrx-mapper`) for the same native targets
plus linux-x64-musl and linux-arm64-musl, install-tests its tarballs with tsrs on linux-x64
(glibc and musl), darwin-arm64 and win32-x64, and uploads:

- `packages`: installable tarballs, the compiler's main package
  (`yumemi-thomas-solid-toolchain-compiler-0.0.0.tgz`) and one per platform
  (`yumemi-thomas-solid-toolchain-compiler-<platform>-0.0.0.tgz`), and the same for the mapper
  (`yumemi-thomas-solid-toolchain-tsrx-mapper[-<platform>]-<version>.tgz`; install and
  tsconfig in [`packages/tsrx-mapper`](packages/tsrx-mapper/README.md#setup));
- `bindings-<target>`, `mapper-<target>`: the raw build output of each target.

To install into a project, download the tarballs of the latest successful run and install the
main package with the platform package for your machine, or the WASI one (any platform with
Node; slower):

```sh
gh run download -R solid-toolchain/solid-toolchain \
  $(gh run list -R solid-toolchain/solid-toolchain -w binaries.yml -b main -s success -L 1 --json databaseId --jq '.[0].databaseId') \
  -n packages -D solid-toolchain-packages
npm install ./solid-toolchain-packages/yumemi-thomas-solid-toolchain-compiler-0.0.0.tgz \
  ./solid-toolchain-packages/yumemi-thomas-solid-toolchain-compiler-darwin-arm64-0.0.0.tgz
# or, on any platform: …-compiler-wasm32-wasi-0.0.0.tgz in place of the platform tarball
```

```js
const { transform } = require("@yumemi-thomas/solid-toolchain-compiler");
transform(code, { filename: "App.tsx", generate: "dom" });
```

The main package lists every platform package as an optional dependency; they are not on the
registry, and npm and pnpm skip them. `NAPI_RS_FORCE_WASI=true` makes the loader prefer the WASI
binding. To test a raw binding inside this repository instead, put the `bindings-<target>`
files into `packages/compiler/npm/<platform>/` (linked into `node_modules` by
`pnpm-workspace.yaml`) and run `pnpm exec vitest run` in `packages/compiler`, with
`SOLID_COMPILER_TEST_WASI=1` for WASI.

Building locally: `pnpm run build` (native, this machine). WASI needs the
`wasm32-wasip1-threads` target, which `rust-toolchain.toml` installs:

```sh
cd packages/compiler
RUSTC="$(rustup which rustc)" pnpm exec napi build --platform --release --strip \
  --target wasm32-wasip1-threads --manifest-path ./Cargo.toml
git checkout -- index.js    # the WASI build regenerates the hand-written entry
```

## Upstream sync

The weekly `upstream-sync` workflow compares this compiler with the latest official
`@solidjs/compiler` from npm on every in-repo and corpus input, in canonical form, and re-fetches
Solid's compile inputs from the latest release; new divergence (anything
`crates/solid_diff/official-allowlist.tsv` does not list as intended) and changed inputs go to
the "Upstream sync report" issue. `docs/upstream-sync.md` describes it, how to act on a report,
and the last recorded result (against 2.0.3: 0 new divergence).

`conformance/solid/UPSTREAM` records the Solid commit the vendored inputs come from. To move to
a newer Solid:

```sh
node scripts/sync-conformance.mjs --github [<ref>]                  # default: the latest @solidjs/compiler release
node scripts/sync-conformance.mjs <path-to-solid-checkout> [<ref>]  # or from a checkout
cargo run -p solid_diff --release     # new or changed inputs show up as moved/new outcomes
cd packages/compiler && pnpm exec vitest run
```

To compare with the official compiler locally:

```sh
mkdir -p /tmp/official && (cd /tmp/official && npm init -y && npm install @solidjs/compiler@latest)
cargo run -p solid_diff --release -- --official /tmp/official --compare
```

Port upstream compiler fixes one per commit, with their fixtures and the snapshot change they
make.

## License

MIT, see [`LICENSE`](LICENSE): the original copyright (Ryan Carniato) is kept, with the
modifications in this repository added. `conformance/solid/` is copied from Solid (MIT,
`conformance/solid/LICENSE`).

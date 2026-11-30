# solid-toolchain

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
- **Vite plugin**: planned (`packages/vite-plugin/`), see [`ARCHITECTURE.md`](ARCHITECTURE.md) §3.1.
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
packages/
  compiler/                napi host crate (`solidjs-compiler`) + the npm package
    src/ build.rs tests/ benches/    Rust host, Rust API (compile_program, style)
    index.js types.d.ts npm/         JS entry, types, platform package stubs
    __tests__/                       vitest suites (fixtures, Babel parity, passes, runtime)
    corpus/ scripts/                 real-world corpus ledger and its CLI, benchmarks
conformance/solid/         upstream Solid compile inputs, vendored (see "Upstream sync")
docs/                      compiler design notes from the rebuild (historical: monorepo paths)
docs/research/             background research (rsvelte / ReactiveScript tooling study)
scripts/sync-conformance.mjs
```

The Rust workspace sits at the root so future tooling crates (lint, analysis, formatter, LSP)
live beside the compiler's under `crates/`; JS packages (the compiler's npm package, the future
Vite plugin) live under `packages/`. The napi host is a workspace member at
`packages/compiler`, next to the `package.json` that `napi build` reads.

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

# the output contract
node packages/compiler/scripts/corpus.mjs fetch   # third-party corpus at pinned commits (ignored)
cargo run -p solid_diff --release                 # 0 moved against crates/solid_diff/snapshot.tsv
cargo test -p solid_fuzz --release --test short   # fuzz gate

# JS
cd packages/compiler
pnpm exec vitest run                 # native binding
pnpm run build && node scripts/corpus.mjs run     # corpus ledger, with Babel verdicts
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

## Upstream sync

`conformance/solid/UPSTREAM` records the Solid commit the vendored inputs come from. To move to
a newer Solid:

```sh
node scripts/sync-conformance.mjs <path-to-solid-checkout> [<ref>]
cargo run -p solid_diff --release     # new or changed inputs show up as moved/new outcomes
cd packages/compiler && pnpm exec vitest run
```

Port upstream compiler fixes one per commit, with their fixtures and the snapshot change they
make. The scheduled comparison against the latest official `@solidjs/compiler` is planned
(`ARCHITECTURE.md` §3.2).

## License

MIT, see [`LICENSE`](LICENSE): the original copyright (Ryan Carniato) is kept, with the
modifications in this repository added. `conformance/solid/` is copied from Solid (MIT,
`conformance/solid/LICENSE`).

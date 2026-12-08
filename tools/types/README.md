# tools/types: the types workspace

A Cargo workspace of its own (ARCHITECTURE.md D12), with its own `Cargo.lock`: tsrs, the lint
rules' type layer, and the `solid-check` and `solid-lsp` binaries that link it.

## Why a second workspace

tsrs pins exact versions of crates the compiler also uses (`unicode-id-start = "=1.1.2"`,
older Unicode identifier tables in oxc's lexer). Cargo resolves one version per semver range
for a whole workspace and writes optional dependencies into the lockfile whatever the features,
so in the main workspace tsrs, even behind a feature, moved the compiler, the napi binding and
the harness to its pins. Here only the type-enabled tool builds resolve them; the main
workspace never depends on tsrs (CI's `lockfiles` job fails if its `Cargo.lock` holds a tsrs
crate or a `unicode-id-start` older than 1.4).

## Crates

- `solid_types_tsrs`: the backend. `InProcess` is `solid_types`' `ApiClient` over
  `tsrs_api::Session::handle_request` (the handler `tsrs --api` serves), over the bundled
  libraries and the real file system; `TSRS_VERSION`, `BACKEND`, `link()` (a binary's `main`
  calls it first), `oracle(cwd)`. Its session runs content mappers through one spawner: a
  `tsconfig` whose `contentMappers` names `TSRX_MAPPER_PACKAGE`
  (`@yumemi-thomas/solid-toolchain-tsrx-mapper`, identified by the resolved package's
  `package.json` name) gets this build's `solid_tsrx_mapper::TsrxMapper`, served on a thread
  over `tsrs_ipc::pipe()` (the package's binary never starts); any other mapper is refused. tsrs `v7.1.0-beta.tsrs9` from git
  (`982472047384ee68363d543cdfdb4a3b9c407f95`, the release `packages/tsrx-mapper` pins on npm);
  tsrs uses no oxc crate. Tests: the pinned version held to this lockfile; `tests/tsrs.rs`, the
  real tsrs on a scratch project (a custom primitive's accessor proven, a `() => T` and a custom
  collection's `.map` disproven, a dependency's body edit skipped by the declaration signature
  and its type change asking again, an unsaved text typed from its overlay, a snapshot opened
  ahead with an editor's document answering as a cold batch and still seeing a dependency's
  edit, a `.tsrx` component typed through the content mapper with its `.tsx` equivalent's
  results, a `.tsrx` file no `tsconfig` maps keeping its fast facts). `tests/coverage.rs`: the
  coverage questions (`Ask::Checked`, `Ask::Rejected`) against `typescript@7.0.2`'s verdicts on
  the gate's layouts (a sibling directory's program, a solution's references, `tsconfig.app.json`,
  a package base turned off, local and monorepo bases, `project.json`, `checkJs` alone, `noCheck`,
  a JSDoc `@import`, pragmas), an import added and removed elsewhere, an incomplete universe
  (no repository, a script's `--checkJs`, `--no-resolve`), and diagnostic codes on spans.
  `tests/jsx_no_script_url.rs`: the typed probe (#80), every report of
  `solid/jsx-no-script-url` beside `tsc`'s verdict on the row (none where TypeScript reports
  TS2322 or TS17001), the messages included.
  `tests/components_return_once.rs`: the `<Show>` fix a type grant offers (the T-gates,
  `Ask::NeverBlank`): `props.open: boolean`, a `createSignal<boolean>` written honest booleans
  and a type parameter constrained to `boolean` granted; `any`, `unknown`, `number`, `{}`,
  `Object`, a numeric enum, a blank literal, an unconstrained type parameter, a cast, a guard,
  a `.d.ts` props type, an unchecked or `@ts-nocheck` file never; nor (review rows `atk_*`) a
  producer's default or later parameter, an import (a reassigned `let`, a `@ts-ignore`,
  covariance in its module), an exported signal, or a prop narrowed where read (declared
  `boolean | number`, `0 | true`, a discriminated union), each beside a granting twin.
  `tests/components_return_once_round2.rs`: the second review round, under `strict: true` and
  `strict: false` (`strictFunctionTypes` off): a component exported through a cast, an alias,
  an annotation, a wrapper or an overload, and an annotated handler, `ref` or updater parameter,
  never granted; exported as itself, or a parameter typed by its context, granted.
  `tests/prefer_for_grant.rs`: prefer-for's `<For>` fix over `Array.from(props.items)` granted
  by the type layer (`Ask::PrimitiveItemsMember`, #232 (b)): arrays of `string`, `number`,
  `bigint`, `boolean`, literals and nullish members granted; `any`, `unknown`, a type
  parameter, `object`, `{}`, `String`, a branded intersection, an enum, `symbol`, a template
  literal, a tuple, a `Set`, an optional member, a cast, a type error, a `.d.ts` props type, an
  unchecked or `@ts-nocheck` file, and a component the module renders never.
  `tests/no_react_specific_props.rs` and `tests/prefer_for.rs`: those rules against
  `typescript@7.0.2`'s verdicts (TS2322 on `className`/`htmlFor`/`key`, the first undeclared
  attribute only; a custom collection's `.map` never reported, a typed signal's array only
  with the type layer).
- `solid_typed`: the binaries `solid-check` and `solid-lsp` (`link()`, then
  `solid_check_cli::main` / `solid_lsp::main`), the builds to use. It runs those crates' test
  files (`crates/solid_check_cli/tests/cli.rs`, `crates/solid_lsp/tests/{protocol,measure}.rs`)
  against its binaries with its `types` feature, which turns their type-layer tests on.
  Feature `tsrx` (default) as in the main workspace.

Everything else comes by path from `crates/` (their `workspace = true` keys from the root
`Cargo.toml`). The lock was seeded from the main workspace's, so shared crates are at the same
versions apart from tsrs's pins (`unicode-id-start` 1.1.2, `smallvec` 1.16).

## Commands

```sh
cargo test --manifest-path tools/types/Cargo.toml --workspace
cargo clippy --manifest-path tools/types/Cargo.toml --workspace --all-targets -- -D warnings
cargo fmt --all --manifest-path tools/types/Cargo.toml
cargo build --release --manifest-path tools/types/Cargo.toml   # tools/types/target/release/solid-{check,lsp}
cargo tree --manifest-path tools/types/Cargo.toml -i unicode-id-start
```

The target directory is `tools/types/target` (the binaries share their names with the main
workspace's builds, which have no type layer).

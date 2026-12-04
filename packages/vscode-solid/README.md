# vscode-solid (Solid diagnostics, fixes and hovers through solid-lsp)

> **Experimental, private, not published.** Part of [solid-toolchain](../../README.md). The
> server: [`crates/solid_lsp`](../../crates/solid_lsp/README.md) (ARCHITECTURE.md D10).

A small VS Code extension that starts [`solid-lsp`](../../crates/solid_lsp/README.md) as a
language client for `.jsx`, `.tsx`, `.js`, `.ts` and `.tsrx` files. It runs **beside** the
TypeScript extension (built-in tsserver, or TypeScript 7): it does no type checking, so the two
never compete. VS Code shows both servers' diagnostics (source `solid` and `ts`), merges their
hovers and lists both servers' quick fixes.

What you get:

- the Solid compiler's rules, the cross-module rule `solid/no-accessor-as-prop` (with the
  signal's declaration as related information) and compile errors, as you type. The compiler's
  rules:
  <!-- rule-list:compiler-rule-ids begin: generated from the registry by `SOLID_UPDATE_RULE_LISTS=1 cargo test -p solid_project --test rule_lists` -->
  - `solid/components-return-once`
  - `solid/event-handlers`
  - `solid/imports`
  - `solid/jsx-no-script-url`
  - `solid/no-boolean-enumerated-attribute`
  - `solid/no-browser-globals-in-server-function`
  - `solid/no-destructure`
  - `solid/no-innerhtml`
  - `solid/no-invalid-server-capture`
  - `solid/no-module-scope-reactive-primitive`
  - `solid/no-react-specific-props`
  - `solid/no-restated-default-options`
  - `solid/no-single-arg-create-effect`
  - `solid/no-store-mutation-outside-setter`
  - `solid/no-unassigned-vars`
  - `solid/no-unused-signal`
  - `solid/no-write-in-pure-computation`
  - `solid/prefer-for`
  - `solid/prefer-structured-class`
  - `solid/reactivity`
  - `solid/removed-api`
  - `solid/require-async-server-function`
  - `solid/self-closing-comp`
  - `solid/style-prop`
  - `solid/valid-use-server`
  - `solid/validate-jsx-nesting`
  <!-- rule-list:compiler-rule-ids end -->
- their fixes as quick fixes, "Fix all `<rule>` problems in this file", and
  `source.fixAll.solid` for `"editor.codeActionsOnSave": { "source.fixAll.solid": "explicit" }`;
- hovers on JSX saying what the compiler decided: reactive or not and the reads that make it
  so, how it is evaluated (`Static`, `Once`, `Effect`, `Getter`, `Memo`, `Handler`, `Ref`), the
  folded value; on an imported binding, what it is (component, signal, store, server function,
  ...) at the end of its re-export chain;
- optionally, inlay hints after reactive expressions (`solid.inlayHints.reactivity`);
- in `.tsrx` files, the rename of a binding a shorthand attribute reads (`{title}` written out
  as `title={label}`), the one rename TypeScript cannot spell. Every other rename and every
  reference search is TypeScript's: the client asks solid-lsp to rename in `.tsrx` documents
  only (`middleware`), and the content mapper declines exactly the renames solid-lsp answers
  ([solid-lsp's README, *Rename*](../../crates/solid_lsp/README.md#rename)).

## Why a separate extension

Types in `.tsrx` come from TypeScript 7 through the TSRX team's extension
(`TSRX.tsrx-vscode-plugin`) and our content mapper
([setup](../tsrx-mapper/README.md#vs-code)). A Solid lint and hover server must work with any
TypeScript setup (and none), so it lives in its own extension with no extension dependency. The
two work together (checked in a real VS Code, design §8.5): `.tsrx` files get types from
TypeScript 7 and compile errors and hovers from solid-lsp (the selector matches `**/*.tsrx` by
pattern, so solid-lsp takes `.tsrx` whichever extension declares the language).

## Setup

1. Build the server with the type layer (ARCHITECTURE.md D12, the types workspace):
   `cargo build --release --manifest-path tools/types/Cargo.toml --bin solid-lsp`
   (`tools/types/target/release/solid-lsp`). `cargo build --release -p solid_lsp` builds it
   without the type layer (`target/release/solid-lsp`).
2. Run the extension: open this folder in VS Code and start it as an Extension Development
   Host (F5). It finds `bin/solid-lsp` inside the extension, else this repository's build
   (`tools/types/target/release`, `target/release`, `tools/types/target/debug`,
   `target/debug`, in that order), else `solid-lsp` on `PATH`; `solid.server.path` overrides
   all of them.
3. To install it instead: bundle the language client and package it.

   ```sh
   pnpm install
   npx esbuild extension.cjs --bundle --platform=node --format=cjs --external:vscode --outfile=dist/extension.cjs
   # point "main" at ./dist/extension.cjs, copy tools/types/target/release/solid-lsp to bin/, then
   npx @vscode/vsce package --no-dependencies
   code --install-extension vscode-solid-0.0.1.vsix
   ```

Settings:

| Setting | Default | Meaning |
| --- | --- | --- |
| `solid.server.path` | `""` | the solid-lsp binary |
| `solid.extends` | unset | eslint-plugin-solid preset(s) (`solid/recommended`, `solid/typescript`, `solid/v2`, `solid/v2-strict`), replacing the `extends` of the workspace's `solid-check.json`; with neither, `solid/v2-strict` |
| `solid.rules` | `{}` | rule id to `off`, `warn`, `error`, `0`, `1`, `2` or `[level, options]`, over the workspace's `solid-check.json` |
| `solid.diagnostics.workspace` | `false` | report every project file, not only open ones |
| `solid.diagnostics.tsrxCompileErrors` | `false` | also report `.tsrx` compile errors (the `.tsrx` content mapper already reports them through TypeScript) |
| `solid.inlayHints.reactivity` | `false` | `effect`/`getter`/`memo`/`once` after reactive JSX expressions |
| `solid.trace.server` | `off` | protocol trace in the "Solid" output channel |

The workspace's `solid-check.json` (the same file `solid-check` reads) configures rules
(`extends` and `rules`, eslint-plugin-solid's presets and levels),
`builtIns` and `staticMarker`; the server watches it.

## What is tested

`node test/run.mjs` (`pnpm test` runs it after the stub test) runs the extension in a real VS
Code: it downloads VS Code 1.148.0 (`VSCODE_VERSION` overrides; cached in `.vscode-test/`),
writes a scratch project, sets `solid.server.path` to this repository's `solid-lsp` build
(`SOLID_LSP_BINARY` overrides) in a fresh profile, and runs `test/suite.cjs`, with the built-in
TypeScript extension active. Through the VS Code API it checks: the `solid/no-accessor-as-prop`
diagnostic and its related information; the hover of a signal read through a renaming
re-export and of a `class` attribute (beside TypeScript's hover); the `<For>` quick fix and
"Fix all" offered among TypeScript's quick fixes, applied with `applyEdit`, clearing one
diagnostic; `source.fixAll.solid` clearing the rest; an edit of the dependency turning its
export into a value clearing the importer's diagnostic; inlay hints after enabling the
setting; a rule turned off in the settings; a rename in a `.tsx` file answered by TypeScript
alone, and in a `.tsrx` file the shorthand written out by solid-lsp. Result on macOS arm64
(VS Code 1.148.0): all 18 checks pass.

`node test/stub.cjs` runs `extension.cjs` against stub `vscode` and `vscode-languageclient`
modules: the binary it picks, the document selector, the settings it sends, rename asked of the
server for `.tsrx` documents only, the error when the binary does not start.

`node test/schema.cjs` validates settings against the contributed schema with VS Code's JSON
validator (`vscode-json-languageservice`): `solid.extends` as one preset, an ordered array or an
empty array is accepted; an unknown preset is not.

`node test/rename-compare.mjs` (`LSP_SERVER=tsrs` for tsrs) asks TypeScript 7.1's language
server (with this repository's `.tsrx` mapper) and solid-lsp `prepareRename` at every
identifier of `test/fixtures/rename` (`.ts`, `.tsx`, `.tsrx`): it fails if both offer a rename
at one position, if solid-lsp answers `references`, or if solid-lsp's edits are not at
TypeScript's references of the binding; then prints solid-lsp's renames and what TypeScript
writes for the gaps neither closes. With tsgo 7.1.0-beta and tsrs 7.1.0-beta.tsrs6: no position
where both offer one (`.tsrx`: 132 TypeScript's, 15 solid-lsp's).

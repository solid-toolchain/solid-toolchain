# vscode-tsrx (Solid TSRX for TypeScript 7)

> **Experimental, private, not published.** Part of [solid-toolchain](../../README.md). Design:
> [`docs/typecheck-design.md`](../../docs/typecheck-design.md) §4 and §8.

A minimal VS Code extension that gives `.tsrx` files the TypeScript 7 language server: errors,
hover, go to definition, completion, references and rename, through the same content mapper the
CLI uses ([`@yumemi-thomas/solid-toolchain-tsrx-mapper`](../tsrx-mapper/README.md)). It does
three things:

- declares the `tsrx` language for `*.tsrx` (comment and bracket rules, and TSX highlighting
  plus the `@` keywords: highlighting is approximate, types come from the server);
- depends on the TypeScript 7 extension (`TypeScriptTeam.native-preview`, 1.0.1 at the
  TypeScript 7.1 beta) and calls its `registerContentMappers` API with `.tsrx`, which adds
  `.tsrx` to the language client's document selector and sends
  `custom/setContentMapperContributions` to the server;
- runs in trusted workspaces only (the mapper is code the server executes).

The mapper itself comes from the project's `tsconfig.json`, as for the CLI.

## Setup

1. In the project:

   ```sh
   pnpm add -D typescript@7.1.0-beta @yumemi-thomas/solid-toolchain-tsrx-mapper
   ```

   ```jsonc
   // tsconfig.json
   {
     "compilerOptions": { "jsx": "preserve", "jsxImportSource": "@solidjs/web", "moduleResolution": "bundler", "strict": true },
     "contentMappers": [{ "package": "@yumemi-thomas/solid-toolchain-tsrx-mapper", "extensions": [".tsrx"] }],
     "include": ["src"]
   }
   ```

2. Settings. `js/ts.experimental.useTsgo` turns on the TypeScript 7 language server;
   `js/ts.tsdk.path` points it at this project's TypeScript 7.1 (the content mapper protocol is
   not in the 7.0.2 build the TypeScript 7 extension 1.0.2 bundles; 1.0.1 bundles no `typescript`
   package):

   ```jsonc
   // .vscode/settings.json
   {
     "js/ts.experimental.useTsgo": true,
     "js/ts.tsdk.path": "node_modules/typescript",
     "js/ts.contentMappers.enabled": true          // the default; sends runExternalCode
   }
   ```

   A *workspace* `js/ts.tsdk.path` is only used after you allow it: the TypeScript 7 extension
   asks ("Use Workspace Version") once per workspace and keeps the answer in its workspace state
   (also the command "TypeScript: Select TypeScript Version"). Until then it ignores the setting
   and the server cannot run the mapper: `.tsrx` files get no errors and no features. A
   *user* setting (an absolute path) is used without asking; the integration test does that.
3. Install the TypeScript 7 extension (`TypeScriptTeam.native-preview`, 1.0.1 or 1.0.2; both
   tested), then this one from source: `npx @vscode/vsce package --no-dependencies` in this
   directory and `code --install-extension vscode-tsrx-0.0.1.vsix`, or open this folder and run
   it as an Extension Development Host (F5).
4. Trust the workspace (the mapper is a program the server starts). Open a `.tsrx` file: the
   status bar shows TypeScript 7, and errors appear at their `.tsrx` positions. The
   "TypeScript 7" output channel logs the mapper
   (`Content mapper timings … @yumemi-thomas/solid-toolchain-tsrx-mapper@…`).

Without this extension the server still runs the mapper for a project whose tsconfig declares
it, and asks VS Code (dynamic registration, `**/*.tsrx`) to send it `.tsrx` documents; but only
once a `.ts`/`.tsx` file has started the TypeScript 7 extension and loaded the project, and
`.tsrx` stays plain text (no highlighting). Checked in VS Code: with only `.tsrx` files open,
nothing happens; once `index.ts` is opened, every feature below works in the plain-text `.tsrx`
documents too.

## What is tested

`node test/run.mjs` (`pnpm test` runs it after the stub test) runs this extension in a real VS
Code: it downloads VS Code 1.148.0 (stable) and `TypeScriptTeam.native-preview` 1.0.1 from the
marketplace (`VSCODE_VERSION` and `NATIVE_PREVIEW_VERSION` override; cached in
`.vscode-test/`), stages `packages/tsrx-mapper`'s `app` fixture as an installed project, sets
`js/ts.experimental.useTsgo` and a user `js/ts.tsdk.path` (the `typescript@7.1.0-beta` that
tsrx-mapper pins) in a fresh profile, and runs `test/suite.cjs` in VS Code with this directory as
the extension under development. It needs the mapper binary (`pnpm --dir ../tsrx-mapper run
build`, or `SOLID_TSRX_MAPPER_BINARY`). Headless Linux: `xvfb-run -a node test/run.mjs`. CI runs
it on Linux and Windows (`vscode-tsrx` job).

Results (VS Code 1.148.0; native-preview 1.0.1 and 1.0.2 both pass all of it; macOS arm64
locally, Linux and Windows in CI):

| Check (through the VS Code API) | Result |
| --- | --- |
| `.tsrx` opens as language `tsrx`; this extension activates and starts the TypeScript 7 extension; `registerContentMappers` exists | works |
| diagnostics of `Badge.tsrx`, `Loop.tsrx`, `Rows.tsrx`, opened **before any `.ts` file**, then `index.ts` | equal to the CLI golden (line, column, code, first message line) |
| hover `props.total`; hover on every column of `@for` | `(property) total: number`; `function For<…>` |
| definition of `props`; of `@for`; of `Rows(…)` in `index.ts` | the parameter in `Loop.tsrx`; `For` in `solid-js`; `export function Rows` in `Rows.tsrx` |
| completion after `props.` | includes `total` |
| references of `total` | the declaration and its 3 uses in `Loop.tsrx` |
| rename `@for` item `item` → `entry` | 2 edits at the authored `.tsrx` positions |
| `applyEdit` + save fixing `toUpperCase` → `toFixed` | `TS2339` gone, the other diagnostics unchanged |

Nothing needed fixing in the extension for this. Two setup facts came out of it (both above): a
workspace `js/ts.tsdk.path` waits for "Use Workspace Version", and without this extension `.tsrx`
only works once a `.ts` file has been opened.

`node test/stub.cjs` runs `extension.cjs` against a stub `vscode` module (registration with
`.tsrx` under this extension's id, the warning when the TypeScript 7 extension's API is absent).

`packages/tsrx-mapper/test/lsp.mjs` drives the same server over raw LSP the way this extension
makes VS Code drive it, on every fixture.

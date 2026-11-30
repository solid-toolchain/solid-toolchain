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

2. Workspace settings (`.vscode/settings.json`):

   ```jsonc
   {
     "js/ts.experimental.useTsgo": true,           // the TypeScript 7 language server
     "js/ts.tsdk.path": "node_modules/typescript", // this project's 7.1 (VS Code asks to allow it)
     "js/ts.contentMappers.enabled": true          // the default; sends runExternalCode
   }
   ```

3. Install the TypeScript 7 extension (`TypeScriptTeam.native-preview`), then this one from
   source: `npx @vscode/vsce package --no-dependencies` in this directory and
   `code --install-extension vscode-tsrx-0.0.1.vsix`, or open this folder and run it as an
   Extension Development Host (F5).
4. Trust the workspace. Open a `.tsrx` file: the status bar shows TypeScript 7, and errors
   appear at their `.tsrx` positions. The "TypeScript 7" output channel logs the mapper
   (`Content mapper timings … @yumemi-thomas/solid-toolchain-tsrx-mapper@…`).

Without this extension the server still runs the mapper for a project whose tsconfig declares
it, and asks VS Code (dynamic registration, `**/*.tsrx`) to send it `.tsrx` documents; but only
once a `.ts`/`.tsx` file has started the TypeScript 7 extension and loaded the project, and
`.tsrx` stays plain text.

## What is tested

- `packages/tsrx-mapper/test/lsp.mjs` (CI, Linux and Windows) drives the same server the way
  this extension makes VS Code drive it: `initializationOptions.runExternalCode`,
  `custom/setContentMapperContributions` for `.tsrx`, `languageId: "tsrx"` documents, pull
  diagnostics; it checks every fixture's diagnostics against the CLI goldens and the editor
  features at known positions.
- `extension.cjs` was run against a stub `vscode` module (registration with `.tsrx`, the
  warning when the TypeScript 7 extension is absent). **It has not been run in VS Code itself**
  in this repository: no VS Code test harness is set up.

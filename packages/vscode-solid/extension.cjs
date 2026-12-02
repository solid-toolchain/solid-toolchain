// Starts solid-lsp (crates/solid_lsp) as a language client beside the TypeScript server: it
// reports the Solid compiler's diagnostics (rules, cross-module rules, compile errors) with their
// fixes, hovers with what the compiler decided about JSX expressions and imported bindings, and
// the `.tsrx` renames TypeScript cannot spell (a binding a shorthand attribute reads).
// It does no type checking, so it never conflicts with the TypeScript extension: VS Code shows
// both servers' diagnostics (source "solid" and "ts") and merges their hovers.
const { existsSync } = require("node:fs");
const path = require("node:path");
const vscode = require("vscode");

/** The documents the server takes. By pattern, so `.tsrx` works whichever extension declares the language. */
const DOCUMENTS = ["jsx", "tsx", "js", "ts", "tsrx"].map(extension => ({
  scheme: "file",
  pattern: `**/*.${extension}`,
}));

/** The binary: the setting, the bundled one, this repository's build (the types workspace's,
 * with the type layer, before the main workspace's), then PATH. */
function serverPath(context) {
  const configured = vscode.workspace.getConfiguration("solid").get("server.path");
  if (configured) return configured;
  const name = process.platform === "win32" ? "solid-lsp.exe" : "solid-lsp";
  const repository = path.join(context.extensionPath, "..", "..");
  const candidates = [
    path.join(context.extensionPath, "bin", name),
    path.join(repository, "tools", "types", "target", "release", name),
    path.join(repository, "target", "release", name),
    path.join(repository, "tools", "types", "target", "debug", name),
    path.join(repository, "target", "debug", name),
  ];
  return candidates.find(candidate => existsSync(candidate)) ?? name;
}

/** What the server reads as its settings (`initializationOptions` and every change). */
function settings() {
  const solid = vscode.workspace.getConfiguration("solid");
  const presets = solid.get("extends");
  return {
    ...(presets == null || presets === "" ? {} : { extends: presets }),
    rules: solid.get("rules") ?? {},
    diagnostics: { workspace: solid.get("diagnostics.workspace") ?? false },
    inlayHints: { reactivity: solid.get("inlayHints.reactivity") ?? false },
  };
}

/** Rename is TypeScript's except for the `.tsrx` bindings whose rename TypeScript cannot spell
 * (a shorthand attribute's: the content mapper declines those and solid-lsp answers them;
 * crates/solid_lsp/README.md, *Rename*). VS Code asks rename providers in turn and takes the first
 * that accepts, so for any other file the server is not asked at all: no round trip, and no
 * refusal message beside TypeScript's when TypeScript declines too. */
const middleware = {
  prepareRename: (document, position, token, next) =>
    document.uri.path.endsWith(".tsrx") ? next(document, position, token) : undefined,
  provideRenameEdits: (document, position, newName, token, next) =>
    document.uri.path.endsWith(".tsrx") ? next(document, position, newName, token) : undefined,
};

let client;

/** @param {import("vscode").ExtensionContext} context */
exports.activate = async function activate(context) {
  const { LanguageClient } = require("vscode-languageclient/node");
  const command = serverPath(context);
  const output = vscode.window.createOutputChannel("Solid", { log: true });
  client = new LanguageClient(
    "solid",
    "Solid",
    { run: { command }, debug: { command } },
    {
      documentSelector: DOCUMENTS,
      outputChannel: output,
      initializationOptions: settings(),
      // The server registers its own file watchers (didChangeWatchedFiles) and reads
      // solid-check.json itself. `synchronize.configurationSection` pushes the `solid` section
      // whole on every change, the shape `initializationOptions` has.
      synchronize: { configurationSection: "solid" },
      middleware,
    }
  );
  context.subscriptions.push(output, {
    dispose: () => client && client.stop(),
  });
  try {
    await client.start();
  } catch (error) {
    vscode.window.showErrorMessage(
      `Solid: could not start ${command} (${error && error.message ? error.message : error}). Set \`solid.server.path\` to a solid-lsp binary (cargo build --release -p solid_lsp).`
    );
  }
  return { client, serverPath: command };
};

exports.deactivate = function deactivate() {
  return client ? client.stop() : undefined;
};

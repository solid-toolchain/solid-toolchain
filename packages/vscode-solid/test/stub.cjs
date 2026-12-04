// extension.cjs against stub `vscode` and `vscode-languageclient/node` modules, without VS Code
// (fast; run.mjs is the real test): which binary it starts, the documents it hands the server,
// the settings it sends, the documents it asks to rename, and the error it shows when the binary
// does not start.
//
//   node test/stub.cjs
const assert = require("node:assert/strict");
const Module = require("node:module");
const path = require("node:path");

const config = {};
// The editor's own sections the extension reads (`implicitProjectConfig.checkJs`).
const editor = { "js/ts": {}, javascript: {} };
const stub = {
  workspace: {
    getConfiguration: section => {
      if (section in editor) return { get: key => editor[section][key] };
      assert.equal(section, "solid");
      return { get: key => config[key] };
    },
  },
  window: { createOutputChannel: () => ({ dispose() {} }), showErrorMessage: message => errors.push(message) },
};
let errors = [];
let clients = [];
let startFails = false;
class LanguageClient {
  constructor(id, name, server, options) {
    Object.assign(this, { id, name, server, options });
    clients.push(this);
  }
  async start() {
    if (startFails) throw new Error("ENOENT");
  }
  stop() {}
}
const load = Module._load;
Module._load = function (request, ...rest) {
  if (request === "vscode") return stub;
  if (request === "vscode-languageclient/node") return { LanguageClient };
  return load.call(this, request, ...rest);
};
const extension = require(path.join(__dirname, "..", "extension.cjs"));

(async () => {
  const context = { subscriptions: [], extensionPath: path.join(__dirname, "..") };

  config["server.path"] = "/opt/solid-lsp";
  config["rules"] = { "solid/prefer-for": "off" };
  config["inlayHints.reactivity"] = true;
  const api = await extension.activate(context);
  const [client] = clients;
  assert.equal(api.serverPath, "/opt/solid-lsp");
  assert.equal(client.server.run.command, "/opt/solid-lsp");
  assert.deepEqual(
    client.options.documentSelector.map(selector => selector.pattern),
    ["**/*.jsx", "**/*.tsx", "**/*.js", "**/*.ts", "**/*.tsrx"]
  );
  assert.deepEqual(client.options.initializationOptions, {
    rules: { "solid/prefer-for": "off" },
    diagnostics: { workspace: false },
    inlayHints: { reactivity: true },
    // The editor's inferred project: unset in both sections is VS Code's default, off.
    typescript: { inferredCheckJs: false },
  });
  assert.deepEqual(client.options.synchronize.configurationSection, ["solid", "js/ts", "javascript"]);
  // Either of VS Code's names turns the inferred project's checkJs on (sol-pr32 3).
  for (const section of ["js/ts", "javascript"]) {
    editor[section]["implicitProjectConfig.checkJs"] = true;
    clients = [];
    await extension.activate({ subscriptions: [], extensionPath: path.join(__dirname, "..") });
    assert.deepEqual(clients[0].options.initializationOptions.typescript, { inferredCheckJs: true });
    delete editor[section]["implicitProjectConfig.checkJs"];
  }
  clients = [client];
  assert.equal(errors.length, 0);
  // Rename: the server is asked for `.tsrx` documents only (TypeScript renames the rest).
  const { prepareRename, provideRenameEdits } = client.options.middleware;
  const asked = [];
  const next = (...args) => (asked.push(args[0].uri.path), "answer");
  const tsrx = { uri: { path: "/p/src/View.tsrx" } };
  const tsx = { uri: { path: "/p/src/App.tsx" } };
  assert.equal(prepareRename(tsrx, {}, {}, next), "answer");
  assert.equal(provideRenameEdits(tsrx, {}, "n", {}, next), "answer");
  assert.equal(prepareRename(tsx, {}, {}, next), undefined);
  assert.equal(provideRenameEdits(tsx, {}, "n", {}, next), undefined);
  assert.deepEqual(asked, ["/p/src/View.tsrx", "/p/src/View.tsrx"]);

  // A preset and the plugin's level forms go to the server as written.
  config["extends"] = ["solid/recommended", "solid/v2"];
  config["rules"] = { "solid/prefer-for": 0, "solid/reactivity": ["warn", {}] };
  clients = [];
  await extension.activate(context);
  assert.deepEqual(clients[0].options.initializationOptions, {
    extends: ["solid/recommended", "solid/v2"],
    rules: { "solid/prefer-for": 0, "solid/reactivity": ["warn", {}] },
    diagnostics: { workspace: false },
    inlayHints: { reactivity: true },
    typescript: { inferredCheckJs: false },
  });
  delete config["extends"];

  // No setting: the extension's bin/, then this repository's build, then PATH.
  config["server.path"] = "";
  clients = [];
  const fallback = await extension.activate(context);
  const name = process.platform === "win32" ? "solid-lsp.exe" : "solid-lsp";
  assert.ok(fallback.serverPath === name || fallback.serverPath.endsWith(path.join("target", "release", name)) || fallback.serverPath.endsWith(path.join("target", "debug", name)), fallback.serverPath);

  // A binary that does not start: an error naming the setting.
  startFails = true;
  await extension.activate(context);
  assert.equal(errors.length, 1);
  assert.match(errors[0], /solid\.server\.path/);
  console.log("vscode-solid stub tests passed");
})().catch(error => {
  console.error(error);
  process.exit(1);
});

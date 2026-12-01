// extension.cjs against stub `vscode` and `vscode-languageclient/node` modules, without VS Code
// (fast; run.mjs is the real test): which binary it starts, the documents it hands the server,
// the settings it sends, and the error it shows when the binary does not start.
//
//   node test/stub.cjs
const assert = require("node:assert/strict");
const Module = require("node:module");
const path = require("node:path");

const config = {};
const stub = {
  workspace: {
    getConfiguration: section => {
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
  });
  assert.equal(client.options.synchronize.configurationSection, "solid");
  assert.equal(errors.length, 0);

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

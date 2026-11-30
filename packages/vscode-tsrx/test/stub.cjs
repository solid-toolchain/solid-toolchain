// extension.cjs against a stub `vscode` module, without VS Code (fast; run.mjs is the real test):
// with the TypeScript 7 extension's API present it registers `.tsrx` under this extension's id and
// keeps the disposable; without it, it warns and registers nothing.
//
//   node test/stub.cjs
const assert = require("node:assert/strict");
const Module = require("node:module");
const path = require("node:path");

const stub = {};
const load = Module._load;
Module._load = function (request, ...rest) {
  return request === "vscode" ? stub : load.call(this, request, ...rest);
};
const extension = require(path.join(__dirname, "..", "extension.cjs"));

async function activateWith(typescript7) {
  const warnings = [];
  Object.assign(stub, {
    extensions: { getExtension: id => (id === "TypeScriptTeam.native-preview" ? typescript7 : undefined) },
    window: { showWarningMessage: message => warnings.push(message) },
  });
  const context = { subscriptions: [], extension: { id: "yumemi-thomas.vscode-tsrx" } };
  await extension.activate(context);
  return { context, warnings };
}

(async () => {
  const calls = [];
  const disposable = { dispose() {} };
  const api = { registerContentMappers: (...args) => (calls.push(args), disposable) };

  for (const typescript7 of [
    { isActive: true, exports: api },
    { isActive: false, activate: async () => api },
  ]) {
    calls.length = 0;
    const { context, warnings } = await activateWith(typescript7);
    assert.deepEqual(calls, [["yumemi-thomas.vscode-tsrx", [{ extensions: [".tsrx"] }]]]);
    assert.deepEqual(context.subscriptions, [disposable]);
    assert.deepEqual(warnings, []);
  }

  for (const typescript7 of [undefined, { isActive: true, exports: {} }]) {
    const { context, warnings } = await activateWith(typescript7);
    assert.deepEqual(context.subscriptions, []);
    assert.equal(warnings.length, 1);
    assert.match(warnings[0], /TypeScript 7 extension is not running/);
  }
  console.log("pass extension.cjs against a stub vscode module");
})().catch(error => {
  console.error(error);
  process.exit(1);
});

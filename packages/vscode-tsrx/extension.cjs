// Hands `.tsrx` to the TypeScript 7 extension (TypeScriptTeam.native-preview): its
// `registerContentMappers` API adds the extension to the language client's document selector and
// sends `custom/setContentMapperContributions` to the server, so `.tsrx` documents are opened in
// the server even before a project has been loaded. The mapper itself comes from the project's
// tsconfig.json `contentMappers` entry (@yumemi-thomas/solid-toolchain-tsrx-mapper), and the
// server only starts it when `js/ts.contentMappers.enabled` is on (the default) in a trusted
// workspace.
const vscode = require("vscode");

const TYPESCRIPT_7 = "TypeScriptTeam.native-preview";

/** @param {import("vscode").ExtensionContext} context */
exports.activate = async function activate(context) {
  const extension = vscode.extensions.getExtension(TYPESCRIPT_7);
  const api = extension && (extension.isActive ? extension.exports : await extension.activate());
  if (!api || typeof api.registerContentMappers !== "function") {
    vscode.window.showWarningMessage(
      "Solid TSRX: the TypeScript 7 extension is not running. Set `js/ts.experimental.useTsgo` to true and point `js/ts.tsdk.path` at typescript@7.1."
    );
    return;
  }
  context.subscriptions.push(
    api.registerContentMappers(context.extension.id, [{ extensions: [".tsrx"] }])
  );
};

exports.deactivate = function deactivate() {};

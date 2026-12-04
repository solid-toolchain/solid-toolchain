// The extension in a real VS Code: downloads a pinned VS Code (stable), writes a scratch Solid
// project, points `solid.server.path` at the solid-lsp build, and runs test/suite.cjs inside VS
// Code with this directory as the extension under development. The suite checks, through the
// VS Code API, what crates/solid_lsp/tests/protocol.rs checks over raw LSP.
//
//   cargo build --manifest-path tools/types/Cargo.toml --bin solid-lsp   # with the type layer
//   cargo build -p solid_lsp                # without; or SOLID_LSP_BINARY=/path/to/solid-lsp
//   pnpm install && node test/run.mjs      # Linux without a display: xvfb-run -a node test/run.mjs
//
// Downloads are cached in .vscode-test/ (ignored by git). VSCODE_VERSION overrides the pin.
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { downloadAndUnzipVSCode, runTests } from "@vscode/test-electron";

const VSCODE_VERSION = process.env.VSCODE_VERSION || "1.148.0";
const extensionDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const repository = path.resolve(extensionDir, "..", "..");
const cache = path.join(extensionDir, ".vscode-test");

const name = process.platform === "win32" ? "solid-lsp.exe" : "solid-lsp";
const binary =
  process.env.SOLID_LSP_BINARY ||
  [
    path.join(repository, "tools", "types", "target", "debug", name),
    path.join(repository, "target", "debug", name),
    path.join(repository, "tools", "types", "target", "release", name),
    path.join(repository, "target", "release", name),
  ].find(existsSync);
if (!binary) {
  throw new Error(
    "no solid-lsp build: run `cargo build --manifest-path tools/types/Cargo.toml --bin solid-lsp` (or set SOLID_LSP_BINARY)",
  );
}

const vscodeExecutablePath = await downloadAndUnzipVSCode({ version: VSCODE_VERSION, cachePath: cache });

// A fresh profile per run, in the temporary directory (a Unix socket path must stay short).
const profile = mkdtempSync(path.join(os.tmpdir(), "vscode-solid-"));
const userDataDir = path.join(profile, "user-data");
const extensionsDir = path.join(profile, "extensions");
mkdirSync(path.join(userDataDir, "User"), { recursive: true });
writeFileSync(
  path.join(userDataDir, "User", "settings.json"),
  JSON.stringify(
    {
      "solid.server.path": binary,
      "security.workspace.trust.enabled": false,
      "extensions.autoUpdate": false,
      "extensions.autoCheckUpdates": false,
      "update.mode": "none",
      "telemetry.telemetryLevel": "off",
      "workbench.startupEditor": "none",
      "files.autoSave": "off",
      "chat.disableAIFeatures": true,
    },
    null,
    2
  )
);

const workspace = path.join(profile, "app");
const files = {
  "src/state.ts": 'import { createSignal } from "solid-js";\nexport const [count, setCount] = createSignal(0);\n',
  "src/index.ts": 'export { count as total } from "./state";\n',
  "src/App.tsx":
    'import { total } from "./index";\nexport function App(props) {\n  return <div class={props.kind} data-title={total}>{total()}</div>;\n}\n',
  "src/List.tsx":
    "export function List(props) {\n  return (\n    <div>\n      <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>\n      <ol>{Array.from(props.rows).map((row) => <li>{row}</li>)}</ol>\n    </div>\n  );\n}\n",
  "src/View.tsrx": 'export function View() @{\n  const title = "t";\n  <input {title} />\n}\n',
};
for (const [file, text] of Object.entries(files)) {
  mkdirSync(path.dirname(path.join(workspace, file)), { recursive: true });
  writeFileSync(path.join(workspace, file), text);
}

let code = 1;
try {
  console.log(`VS Code ${VSCODE_VERSION}, solid-lsp ${binary}`);
  code = await runTests({
    vscodeExecutablePath,
    extensionDevelopmentPath: extensionDir,
    extensionTestsPath: path.join(extensionDir, "test", "suite.cjs"),
    launchArgs: [
      realpathSync(workspace),
      `--extensions-dir=${extensionsDir}`,
      `--user-data-dir=${userDataDir}`,
      "--disable-workspace-trust",
      "--skip-welcome",
      "--skip-release-notes",
      "--disable-gpu",
    ],
  }).then(
    () => 0,
    error => {
      console.error(String(error));
      return 1;
    }
  );
} finally {
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
}
process.exit(code);

// The extension in a real VS Code: downloads a pinned VS Code (stable) and the pinned TypeScript 7
// extension (TypeScriptTeam.native-preview, from the marketplace), stages the tsrx-mapper `app`
// fixture as an installed project (test/fixtures/app in packages/tsrx-mapper, the mapper package
// and its platform binary in node_modules), and runs test/suite.cjs inside VS Code with this
// directory as the extension under development. The suite checks, through the VS Code API, what
// packages/tsrx-mapper/test/lsp.mjs checks over raw LSP.
//
//   pnpm --dir ../tsrx-mapper run build   # the mapper binary (or SOLID_TSRX_MAPPER_BINARY)
//   pnpm install && node test/run.mjs     # Linux without a display: xvfb-run -a node test/run.mjs
//
// Downloads are cached in .vscode-test/ (ignored by git). VSCODE_VERSION and NATIVE_PREVIEW_VERSION
// override the pins.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  downloadAndUnzipVSCode,
  resolveCliArgsFromVSCodeExecutablePath,
  runTests,
} from "@vscode/test-electron";
import { packageDir as mapperDir, stage } from "../../tsrx-mapper/test/tsrs.mjs";

const VSCODE_VERSION = process.env.VSCODE_VERSION || "1.148.0";
const NATIVE_PREVIEW_VERSION = process.env.NATIVE_PREVIEW_VERSION || "1.0.1";
const NATIVE_PREVIEW = "TypeScriptTeam.native-preview";

const extensionDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const cache = path.join(extensionDir, ".vscode-test");

/** The marketplace's target platform for this machine (native-preview ships one .vsix each). */
function targetPlatform() {
  const arch = { arm64: "arm64", x64: "x64" }[process.arch];
  const os = { darwin: "darwin", linux: "linux", win32: "win32" }[process.platform];
  if (!arch || !os) throw new Error(`no ${NATIVE_PREVIEW} build for ${process.platform}-${process.arch}`);
  return `${os}-${arch}`;
}

async function nativePreviewVsix() {
  const platform = targetPlatform();
  const file = path.join(cache, `native-preview-${NATIVE_PREVIEW_VERSION}-${platform}.vsix`);
  if (existsSync(file)) return file;
  const [publisher, name] = NATIVE_PREVIEW.split(".");
  const url =
    `https://marketplace.visualstudio.com/_apis/public/gallery/publishers/${publisher}/vsextensions/` +
    `${name}/${NATIVE_PREVIEW_VERSION}/vspackage?targetPlatform=${platform}`;
  for (let attempt = 1; ; attempt++) {
    const response = await fetch(url);
    if (response.ok) {
      mkdirSync(cache, { recursive: true });
      writeFileSync(file, Buffer.from(await response.arrayBuffer()));
      return file;
    }
    if (attempt === 3) throw new Error(`${url}: ${response.status} ${response.statusText}`);
    await new Promise(resolve => setTimeout(resolve, 5000 * attempt));
  }
}

const vscodeExecutablePath = await downloadAndUnzipVSCode({ version: VSCODE_VERSION, cachePath: cache });

// A fresh profile per run: extensions, user settings, workspace state. In the temporary directory,
// not .vscode-test/: VS Code's IPC socket lives in the user data directory, and a Unix socket path
// must stay under 104 bytes.
const profile = mkdtempSync(path.join(os.tmpdir(), "vscode-tsrx-"));
const extensionsDir = path.join(profile, "extensions");
const userDataDir = path.join(profile, "user-data");

const [cli, ...cliArgs] = resolveCliArgsFromVSCodeExecutablePath(vscodeExecutablePath);
const install = spawnSync(
  cli,
  [
    ...cliArgs.filter(arg => !arg.startsWith("--extensions-dir") && !arg.startsWith("--user-data-dir")),
    `--extensions-dir=${extensionsDir}`,
    `--user-data-dir=${userDataDir}`,
    "--install-extension",
    await nativePreviewVsix(),
  ],
  { encoding: "utf8", shell: process.platform === "win32" }
);
if (install.status !== 0) {
  throw new Error(`installing ${NATIVE_PREVIEW} failed:\n${install.stdout}${install.stderr}`);
}

// TypeScript 7.1 for the server. The TypeScript 7 extension only takes a *workspace*
// `js/ts.tsdk.path` after the user picked "Use Workspace Version" (stored in its workspace state),
// so the test sets it in the user settings, which it takes as is.
const tsdk = realpathSync(path.join(mapperDir, "node_modules", "tsgo"));
mkdirSync(path.join(userDataDir, "User"), { recursive: true });
writeFileSync(
  path.join(userDataDir, "User", "settings.json"),
  JSON.stringify(
    {
      "js/ts.experimental.useTsgo": true,
      "js/ts.tsdk.path": tsdk,
      "js/ts.contentMappers.enabled": true,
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

const fixture = path.join(mapperDir, "test", "fixtures", "app");
const [staged, cleanup] = stage(fixture, undefined, "installed");
const workspace = realpathSync(staged);
let code = 1;
try {
  console.log(`VS Code ${VSCODE_VERSION}, ${NATIVE_PREVIEW} ${NATIVE_PREVIEW_VERSION}, tsdk ${tsdk}`);
  code = await runTests({
    vscodeExecutablePath,
    extensionDevelopmentPath: extensionDir,
    extensionTestsPath: path.join(extensionDir, "test", "suite.cjs"),
    extensionTestsEnv: { TSRX_FIXTURE: fixture },
    launchArgs: [
      workspace,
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
  cleanup();
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
}
process.exit(code);

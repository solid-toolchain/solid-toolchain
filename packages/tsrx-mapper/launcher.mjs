#!/usr/bin/env node
// The `typescript.contentMapper.exec` entry: tsrs starts `node ./launcher.mjs` in this package's
// directory, and this hands stdio straight to the native `solid-tsrx-mapper` (no copying), then
// exits with its code. The binary is, in order:
//   1. SOLID_TSRX_MAPPER_BINARY, when set;
//   2. the platform package @yumemi-thomas/solid-toolchain-tsrx-mapper-<platform>
//      (darwin-arm64, darwin-x64, linux-{x64,arm64}-{gnu,musl}, win32-x64-msvc; built by
//      binaries.yml, not published: see README);
//   3. a build in this repository: the newer of target/release and target/debug
//      (`pnpm run build`).
import { spawn } from "node:child_process";
import { existsSync, statSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const exe = process.platform === "win32" ? "solid-tsrx-mapper.exe" : "solid-tsrx-mapper";

/** The platform package names for this machine; on Linux the gnu one, then the musl one (the
 * package manager installs the one matching the C library, and either runs). */
function platformNames() {
  const suffixes = { linux: ["-gnu", "-musl"], win32: ["-msvc"] }[process.platform] ?? [""];
  return suffixes.map(
    suffix => `@yumemi-thomas/solid-toolchain-tsrx-mapper-${process.platform}-${process.arch}${suffix}`
  );
}

function platformPackage() {
  const require = createRequire(import.meta.url);
  for (const name of platformNames()) {
    try {
      const manifest = require.resolve(`${name}/package.json`);
      const binary = path.join(path.dirname(manifest), exe);
      if (existsSync(binary)) return binary;
    } catch {}
  }
  return undefined;
}

function findBinary() {
  if (process.env.SOLID_TSRX_MAPPER_BINARY) return process.env.SOLID_TSRX_MAPPER_BINARY;
  const packaged = platformPackage();
  if (packaged) return packaged;
  const built = ["release", "debug"]
    .map(profile => path.join(here, "..", "..", "target", profile, exe))
    .filter(candidate => existsSync(candidate))
    .sort((left, right) => statSync(right).mtimeMs - statSync(left).mtimeMs);
  return built[0];
}

const binary = findBinary();
if (!binary) {
  process.stderr.write(
    "solid-tsrx-mapper: no binary for this platform; set SOLID_TSRX_MAPPER_BINARY or run `pnpm run build`\n"
  );
  process.exit(1);
}
const child = spawn(binary, process.argv.slice(2), { stdio: "inherit" });
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) {
  process.on(signal, () => child.kill(signal));
}
child.on("error", error => {
  process.stderr.write(`solid-tsrx-mapper: cannot start ${binary}: ${error.message}\n`);
  process.exit(1);
});
child.on("exit", (code, signal) => {
  if (signal) process.kill(process.pid, signal);
  else process.exit(code ?? 1);
});

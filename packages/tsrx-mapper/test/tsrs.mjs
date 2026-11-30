// Shared by e2e.mjs and bench.mjs: stage a fixture project where tsrs can resolve the mapper
// package (tsrs looks `contentMappers[].package` up in node_modules from the tsconfig), and run
// the pinned tsrs from this package's devDependencies.
import { execFileSync, spawnSync } from "node:child_process";
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  symlinkSync,
} from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const packageDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(path.join(packageDir, "package.json"));

/** The tsrs launcher script of the pinned devDependency. */
export function tsrsBin() {
  const manifestPath = require.resolve("tsrs/package.json");
  const manifest = require(manifestPath);
  const bin = typeof manifest.bin === "string" ? manifest.bin : manifest.bin.tsrs;
  return path.join(path.dirname(manifestPath), bin);
}

export function tsrsVersion() {
  return execFileSync(process.execPath, [tsrsBin(), "--version"], { encoding: "utf8" }).trim();
}

function link(target, at) {
  mkdirSync(path.dirname(at), { recursive: true });
  symlinkSync(target, at, process.platform === "win32" ? "junction" : "dir");
}

/** Copies `source` (a project directory) to a fresh temporary directory with node_modules
 * links to this package, solid-js and @solidjs/web (minus the names in the project's optional
 * `stage.json` `{ "omit": [...] }`). Returns [dir, cleanup]. */
export function stage(source, root = os.tmpdir()) {
  const dir = mkdtempSync(path.join(root, "tsrx-mapper-"));
  cpSync(source, dir, { recursive: true });
  const options = path.join(dir, "stage.json");
  const omit = existsSync(options) ? JSON.parse(readFileSync(options, "utf8")).omit ?? [] : [];
  const modules = path.join(dir, "node_modules");
  link(packageDir, path.join(modules, "@yumemi-thomas", "solid-toolchain-tsrx-mapper"));
  for (const name of ["solid-js", "@solidjs/web"].filter((name) => !omit.includes(name))) {
    // Not require.resolve: @solidjs/web does not export ./package.json.
    link(realpathSync(path.join(packageDir, "node_modules", name)), path.join(modules, name));
  }
  return [dir, () => rmSync(dir, { recursive: true, force: true })];
}

/** Runs tsrs on the project in `dir`; returns { status, output }. */
export function runTsrs(dir, extra = []) {
  const result = spawnSync(
    process.execPath,
    [tsrsBin(), "-p", ".", "--noEmit", "--runExternalCode", "--pretty", "false", ...extra],
    { cwd: dir, encoding: "utf8" }
  );
  if (result.error) throw result.error;
  return { status: result.status, output: (result.stdout + result.stderr).trimEnd() };
}

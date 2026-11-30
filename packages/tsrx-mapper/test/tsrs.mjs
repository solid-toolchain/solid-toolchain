// Shared by e2e.mjs, lsp.mjs and bench.mjs: stage a fixture project where the checker can
// resolve the mapper package (it looks `contentMappers[].package` up in node_modules from the
// tsconfig), and run the pinned checkers from this package's devDependencies: tsrs, and
// Microsoft's TypeScript 7.1 (native, "tsgo": `tsgo` is `npm:typescript@7.1.0-beta`, the release
// tsrs 0.20 ports).
import { execFileSync, spawnSync } from "node:child_process";
import {
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const packageDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(path.join(packageDir, "package.json"));

function binOf(name, command) {
  const manifestPath = require.resolve(`${name}/package.json`);
  const manifest = require(manifestPath);
  const bin = typeof manifest.bin === "string" ? manifest.bin : manifest.bin[command];
  return path.join(path.dirname(manifestPath), bin);
}

/** The tsrs launcher script of the pinned devDependency. */
export const tsrsBin = () => binOf("tsrs", "tsrs");

/** TypeScript 7.1's `tsc` launcher (it execs the native binary). */
export const tsgoBin = () => binOf("tsgo", "tsc");

export function tsrsVersion() {
  return execFileSync(process.execPath, [tsrsBin(), "--version"], { encoding: "utf8" }).trim();
}

export function tsgoVersion() {
  return execFileSync(process.execPath, [tsgoBin(), "--version"], { encoding: "utf8" }).trim();
}

function link(target, at) {
  mkdirSync(path.dirname(at), { recursive: true });
  symlinkSync(target, at, process.platform === "win32" ? "junction" : "dir");
}

/** A build of `name` in this repository's target/, the newer of release and debug. */
export function built(name) {
  return ["release", "debug"]
    .map(profile => path.join(packageDir, "..", "..", "target", profile, name))
    .filter(candidate => existsSync(candidate))
    .sort((left, right) => statSync(right).mtimeMs - statSync(left).mtimeMs)[0];
}

const exe = name => (process.platform === "win32" ? `${name}.exe` : name);

/** The package as an install lays it out: the packed files (package.json and `files`) copied to
 * `at`, and the platform package next to it, holding `binary`. With `shim`, the native shim
 * stands in for bin/solid-tsrx-mapper (the sh script), to test it off Windows. On Windows the
 * shim is always there, as bin/solid-tsrx-mapper.exe (what the release puts in the package). */
function install(at, binary, shim) {
  const manifest = JSON.parse(readFileSync(path.join(packageDir, "package.json"), "utf8"));
  for (const file of ["package.json", ...manifest.files]) {
    cpSync(path.join(packageDir, file), path.join(at, file), { recursive: true });
  }
  if (shim) copyFileSync(shim, path.join(at, "bin", exe("solid-tsrx-mapper")));
  const suffix = { linux: "-gnu", win32: "-msvc" }[process.platform] ?? "";
  const name = `solid-toolchain-tsrx-mapper-${process.platform}-${process.arch}${suffix}`;
  const platformDir = path.join(path.dirname(at), name);
  mkdirSync(platformDir, { recursive: true });
  writeFileSync(path.join(platformDir, "package.json"), JSON.stringify({ name: `@yumemi-thomas/${name}` }));
  copyFileSync(binary, path.join(platformDir, exe("solid-tsrx-mapper")));
}

/** Copies `source` (a project directory) to a fresh temporary directory with node_modules
 * links to this package, solid-js and @solidjs/web (minus the names in the project's optional
 * `stage.json` `{ "omit": [...] }`). Returns [dir, cleanup].
 *
 * `mode` is how the package reaches the binary. "repository": this package linked, as in
 * development; bin/solid-tsrx-mapper finds no platform package and runs `node launcher.mjs`,
 * which takes SOLID_TSRX_MAPPER_BINARY or the repository's build. "installed": the package and
 * a platform package as an install leaves them; bin/solid-tsrx-mapper runs the binary directly.
 * "installed-shim": the same, through the native shim (solid_tsrx_mapper_shim) instead. */
export function stage(source, root = os.tmpdir(), mode = "repository") {
  const dir = mkdtempSync(path.join(root, "tsrx-mapper-"));
  cpSync(source, dir, { recursive: true });
  const options = path.join(dir, "stage.json");
  const omit = existsSync(options) ? JSON.parse(readFileSync(options, "utf8")).omit ?? [] : [];
  const modules = path.join(dir, "node_modules");
  const mapper = path.join(modules, "@yumemi-thomas", "solid-toolchain-tsrx-mapper");
  if (mode === "repository") {
    link(packageDir, mapper);
  } else {
    const binary = process.env.SOLID_TSRX_MAPPER_BINARY || built(exe("solid-tsrx-mapper"));
    const needsShim = mode === "installed-shim" || process.platform === "win32";
    const shim = needsShim ? built(exe("solid-tsrx-mapper-shim")) : undefined;
    if (!binary || (needsShim && !shim)) {
      throw new Error("no build of solid-tsrx-mapper(-shim): run `pnpm run build`");
    }
    install(mapper, binary, shim);
  }
  for (const name of ["solid-js", "@solidjs/web"].filter((name) => !omit.includes(name))) {
    // Not require.resolve: @solidjs/web does not export ./package.json.
    link(realpathSync(path.join(packageDir, "node_modules", name)), path.join(modules, name));
  }
  return [dir, () => rmSync(dir, { recursive: true, force: true })];
}

/** Runs tsrs (or, with `checker` "tsgo", TypeScript 7.1) on the project in `dir`; returns
 * { status, output }. */
export function runTsrs(dir, extra = [], env = process.env, checker = "tsrs") {
  const result = spawnSync(
    process.execPath,
    [
      checker === "tsgo" ? tsgoBin() : tsrsBin(),
      ...["-p", ".", "--noEmit", "--runExternalCode", "--pretty", "false", ...extra],
    ],
    { cwd: dir, encoding: "utf8", env }
  );
  if (result.error) throw result.error;
  return { status: result.status, output: (result.stdout + result.stderr).trimEnd() };
}

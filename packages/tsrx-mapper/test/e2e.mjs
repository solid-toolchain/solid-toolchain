// End to end with the real checkers (pinned devDependencies): each test/fixtures/<case> is a
// project whose tsconfig declares this package as the `.tsrx` content mapper. The checker runs
// single-threaded (deterministic order, tsrs#725) and its output must equal the case's
// expected.txt: diagnostics at their `.tsrx` file(line,col). `UPDATE=1` rewrites the goldens
// (from tsrs).
//
// Every case runs with tsrs and with TypeScript 7.1 (tsgo, the Go original tsrs ports): one
// golden for both. The package is staged as installed (bin/solid-tsrx-mapper, the sh script →
// the platform package's binary). `app` also runs through the native shim (what Windows runs,
// bin/solid-tsrx-mapper.exe), from this repository (→ node launcher.mjs → the build), and with
// SOLID_TSRX_MAPPER_BINARY set to a missing file, which must stop the mapper.
//
//   pnpm run build && pnpm test        (or SOLID_TSRX_MAPPER_BINARY=/path/to/solid-tsrx-mapper)
//   E2E_MODES=installed node test/e2e.mjs   (only the installed layout: what CI runs on Windows)
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { packageDir, runTsrs, stage, tsgoVersion, tsrsVersion } from "./tsrs.mjs";

const fixtures = path.join(packageDir, "test", "fixtures");
console.log(`${tsrsVersion()}; tsgo ${tsgoVersion()}`);
const modes = (process.env.E2E_MODES || "installed,installed-shim,repository,override").split(",");
const missing = path.join(packageDir, "test", "no-such-binary");
/** [fixture, staging mode, checker, extra env] */
const cases = [];
for (const name of readdirSync(fixtures).sort()) {
  cases.push([name, "installed", "tsrs"]);
  if (!process.env.UPDATE) cases.push([name, "installed", "tsgo"]);
}
if (!process.env.UPDATE) {
  cases.push(["app", "installed-shim", "tsrs"], ["app", "repository", "tsrs"]);
  cases.push(["app", "override", "tsrs", { SOLID_TSRX_MAPPER_BINARY: missing }]);
}
let failed = 0;
for (const [name, mode, checker, env] of cases.filter(([, mode]) => modes.includes(mode))) {
  const label = `${name} (${mode}, ${checker})`;
  const expectedPath = path.join(fixtures, name, "expected.txt");
  const [dir, cleanup] = stage(path.join(fixtures, name), undefined, mode === "override" ? "installed" : mode);
  try {
    const { output } = runTsrs(dir, ["--singleThreaded"], { ...process.env, ...env }, checker);
    if (env) {
      // The override wins over the platform package: the mapper cannot start.
      const stopped = /TS18099: The content mapper '@yumemi-thomas\/solid-toolchain-tsrx-mapper' could not be initialized/.test(output);
      if (stopped) console.log(`pass ${label}`);
      else {
        failed++;
        console.log(`FAIL ${label}: expected TS18099\n${output}`);
      }
      continue;
    }
    if (process.env.UPDATE) {
      writeFileSync(expectedPath, `${output}\n`);
      console.log(`updated ${name}`);
      continue;
    }
    const expected = existsSync(expectedPath) ? readFileSync(expectedPath, "utf8").trimEnd() : "";
    if (output === expected) {
      console.log(`pass ${label}`);
    } else {
      failed++;
      console.log(`FAIL ${label}\n--- expected\n${expected}\n--- actual\n${output}`);
    }
  } finally {
    cleanup();
  }
}
process.exit(failed ? 1 : 0);

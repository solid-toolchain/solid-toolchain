"use strict";
// The runtime's oracle for the build that runs a project's modules and for Solid's identity
// under a project's own resolution (`solid_semantic::host::Build::of_resolution`,
// `solid_project::Resolver::solid_redirects`; `solid/no-single-arg-create-effect`'s premises):
// which file `solid-js` 2.0.4 is loaded from, and whether a one-function `createEffect`
// throws, as real tools resolve the import.
//
// Input (stdin): a JSON array of runs `{ key, entry, how, conditions }`: `entry` is a module on
// disk (its directory's `node_modules`, `tsconfig.json` and `package.json` are the project's)
// that sets `globalThis.__ran = true` after its last statement; `how` is
//
// - `esbuild-browser`, `esbuild-node`, `esbuild-neutral`: bundled by esbuild for that platform
//   with `conditions` (esbuild adds the platform's own: `browser`, or `node`; none for
//   `neutral`, where the listed ones and `default` are all there is; it reads `tsconfig.json`
//   and the `browser` field as a bundler does), then run in a fresh context;
// - `node`, `bun`: run by that runtime with `--conditions=<each>` (`bun` only when it is on
//   `PATH`; else the run's `skipped` is true).
//
// Output (stdout): a JSON array of `{ key, how, threw, error, solid, skipped }`: `threw` is
// whether the module's evaluation threw (it did not reach its end), `solid` the `dist` file of
// `solid-js` that was loaded (`solid.js`, `server.js`, `solid.dev.js`, ...; `null` when none
// of the package's own was).

const path = require("path");
const vm = require("vm");
const { spawnSync } = require("child_process");
const { requireFromCompiler } = require("./paths.cjs");

const esbuild = requireFromCompiler("esbuild");

const DIST = /solid-js\/dist\/([\w.]+\.js)$/;

async function bundled(run, platform) {
  const result = await esbuild.build({
    entryPoints: [run.entry],
    absWorkingDir: path.dirname(run.entry),
    bundle: true,
    write: false,
    metafile: true,
    format: "cjs",
    platform,
    // `neutral` has no main fields of its own; Solid's packages are read through `exports`.
    mainFields: platform === "neutral" ? ["module", "main"] : undefined,
    target: "es2022",
    logLevel: "silent",
    conditions: run.conditions,
    loader: { ".jsx": "js" },
  });
  const solid = Object.keys(result.metafile.inputs)
    .map((input) => DIST.exec(input.replace(/\\/g, "/")))
    .filter(Boolean)
    .map((found) => found[1]);
  const context = vm.createContext({ console, setTimeout, queueMicrotask, structuredClone });
  context.globalThis = context;
  context.module = { exports: {} };
  context.exports = context.module.exports;
  let error = null;
  try {
    vm.runInContext(result.outputFiles[0].text, context, { filename: "bundle.cjs" });
  } catch (thrown) {
    error = String((thrown && thrown.message) || thrown);
  }
  return { threw: context.__ran !== true, error, solid: solid[0] || null };
}

function spawned(run, command) {
  const which = spawnSync(command, ["--version"], { encoding: "utf8" });
  if (which.error || which.status !== 0) return { skipped: true };
  const probe = [
    `const loaded = import.meta.resolve("solid-js");`,
    `let error = null;`,
    `try { await import(${JSON.stringify(run.entry)}); } catch (thrown) { error = String((thrown && thrown.message) || thrown); }`,
    `console.log("\\n@@" + JSON.stringify({ threw: globalThis.__ran !== true, error, loaded }));`,
  ].join("\n");
  const at = path.join(path.dirname(run.entry), `.entries-probe-${process.pid}.mjs`);
  require("fs").writeFileSync(at, probe);
  try {
    const flags = run.conditions.map((condition) => `--conditions=${condition}`);
    const out = spawnSync(command, [...flags, at], {
      cwd: path.dirname(run.entry),
      encoding: "utf8",
    });
    const line = (out.stdout || "").split("\n").find((text) => text.startsWith("@@"));
    if (!line) throw new Error(`${run.key} [${command}]: ${out.stderr || out.stdout}`);
    const { threw, error, loaded } = JSON.parse(line.slice(2));
    const found = DIST.exec(loaded.replace(/\\/g, "/"));
    return { threw, error, solid: found ? found[1] : null };
  } finally {
    require("fs").rmSync(at, { force: true });
  }
}

async function main() {
  let text = "";
  for await (const chunk of process.stdin) text += chunk;
  const results = [];
  for (const run of JSON.parse(text)) {
    let result;
    if (run.how.startsWith("esbuild-")) {
      result = await bundled(run, run.how.slice("esbuild-".length));
    } else {
      result = spawned(run, run.how);
    }
    results.push({ key: run.key, how: run.how, skipped: false, error: null, ...result });
  }
  process.stdout.write(JSON.stringify(results));
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});

"use strict";
// The runtime's oracle for the server-function capture check's dead-code proof
// (`solid_semantic::server::captures`, which reads the mode facts): a server function the
// check accepts although its text names a variable of an enclosing function must never read it
// where it runs, extracted to module level.
//
// Input (stdin): a JSON array of `{ key, env, code }`, `code` the module compiled by
// `transformDirectives` in server mode. Each is bundled for Node under `env` (`production` or
// `development`: the package condition and `NODE_ENV`), its registered function looked up in
// Solid 2.0.4's registry (`@solidjs/web/server-functions`) and called twice: as is, and with
// the built-ins the constants fold through replaced (a proof may not rest on them).
// Output (stdout): a JSON array of `{ key, env, results }`, each result `ok` or the error.

const { requireFromCompiler, compilerDir } = require("./paths.cjs");

const esbuild = requireFromCompiler("esbuild");

const REPLACED = [
  [globalThis, "String", () => "truthy"],
  [globalThis, "Boolean", () => true],
  [String.prototype, "trim", () => "truthy"],
  [Array.prototype, "join", () => "truthy"],
  [Array.prototype, "filter", () => [1]],
  [Array.prototype, "toString", () => "truthy"]
];

async function call(registered, id, replace) {
  const saved = REPLACED.map(([object, name]) => Object.getOwnPropertyDescriptor(object, name));
  const restore = () => REPLACED.forEach(([object, name], index) => Object.defineProperty(object, name, saved[index]));
  let pending;
  try {
    const serverFunction = registered(id);
    if (replace) for (const [object, name, value] of REPLACED) object[name] = value;
    // The function's own synchronous part runs with the replacements in place.
    pending = serverFunction();
  } catch (error) {
    restore();
    return String(error);
  }
  restore();
  try {
    await pending;
    return "ok";
  } catch (error) {
    return String(error);
  }
}

async function run(testCase) {
  const out = { key: testCase.key, env: testCase.env, results: [] };
  // A probe may install `document` on the global (a shim): never seen by the next one.
  delete globalThis.document;
  try {
    const built = await esbuild.build({
      stdin: {
        contents: testCase.code + '\nexport { getServerFunction as registered } from "@solidjs/web/server-functions";',
        resolveDir: compilerDir,
        sourcefile: "probe.ts",
        loader: "ts"
      },
      bundle: true,
      write: false,
      format: "cjs",
      platform: "node",
      target: "es2022",
      logLevel: "silent",
      conditions: testCase.env === "development" ? ["development"] : [],
      define: { "process.env.NODE_ENV": JSON.stringify(testCase.env) }
    });
    const module = { exports: {} };
    new Function("require", "module", "exports", built.outputFiles[0].text)(require, module, module.exports);
    const id = /registerServerReference_1\("([^"]+)/.exec(testCase.code)[1];
    out.results.push(await call(module.exports.registered, id, false));
    out.results.push(await call(module.exports.registered, id, true));
  } catch (error) {
    out.results.push("load: " + (error && error.message || String(error)));
  }
  return out;
}

async function main() {
  let input = "";
  for await (const chunk of process.stdin) input += chunk;
  const results = [];
  for (const testCase of JSON.parse(input)) results.push(await run(testCase));
  process.stdout.write(JSON.stringify(results));
}

main().catch((error) => {
  process.stderr.write(String(error && error.stack || error));
  process.exit(1);
});

"use strict";
// The runtime's oracle for `solid/valid-use-server`: what a module compiled by
// `transformDirectives` (server mode) does when Solid 2.0.4's server build loads it, and what
// its exported functions return when called.
//
// Input (stdin): a JSON array of `{ key, env, code }`. Each is bundled for Node under `env`
// (`production` or `development`: the package condition and `NODE_ENV`) and loaded.
// Output (stdout): a JSON array of `{ key, env, load, calls }`: `load` is `ok` or the error's
// message, `calls` each exported function's name and outcome (`ok <json>` or the error).

const { requireFromCompiler, compilerDir } = require("./paths.cjs");

const esbuild = requireFromCompiler("esbuild");

async function run(testCase) {
  const out = { key: testCase.key, env: testCase.env, load: "ok", calls: [] };
  let exports;
  try {
    const built = await esbuild.build({
      stdin: { contents: testCase.code, resolveDir: compilerDir, sourcefile: "probe.ts", loader: "ts" },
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
    exports = module.exports;
  } catch (error) {
    out.load = String(error && error.message || error);
    return out;
  }
  for (const name of Object.keys(exports).sort()) {
    if (typeof exports[name] !== "function") continue;
    try {
      out.calls.push(`${name}: ok ${JSON.stringify(await exports[name]())}`);
    } catch (error) {
      out.calls.push(`${name}: ${String(error && error.message || error)}`);
    }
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

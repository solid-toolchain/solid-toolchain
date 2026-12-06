"use strict";
// Two server requests on one module evaluation, against Solid 2.0.4's server build
// (`solid/no-module-scope-reactive-primitive`, `tests/no_module_scope_reactive_primitive.rs`).
//
// Input (stdin): a JSON array of cases `{ key, env, server }`, `server` the probe compiled by
// this compiler in SSR mode; the probe exports `App`. Output (stdout): a JSON array of
// `{ key, env, shared: [a, b], fresh, leaked, errors }`:
//
// - `shared`: the module bundled for Node (its `node` entries: `isServer` true) and evaluated
//   once, then request A (`App({ v: "alice" })`) and request B (`App({ v: "bob" })`) rendered
//   with `renderToString`, one after the other, as one server process serves them; where the
//   probe exports a `Reader` too, each request renders it first, then `App`;
// - `fresh`: a fresh evaluation of the module rendering request B alone;
// - `leaked`: request B's HTML differs from the fresh one's: B saw what A left behind.

const { requireFromCompiler, compilerDir } = require("./paths.cjs");

const esbuild = requireFromCompiler("esbuild");

const FOOTER = '\nexport { renderToString as __render } from "@solidjs/web";\n';

async function bundle(code, env) {
  const result = await esbuild.build({
    stdin: { contents: code + FOOTER, resolveDir: compilerDir, sourcefile: "probe.js", loader: "js" },
    bundle: true,
    write: false,
    format: "cjs",
    platform: "node",
    target: "es2022",
    logLevel: "silent",
    conditions: env === "development" ? ["development"] : [],
    define: { "process.env.NODE_ENV": JSON.stringify(env) }
  });
  return result.outputFiles[0].text;
}

// One evaluation of the module: a fresh copy of Solid's server runtime with it.
function evaluate(code) {
  const module = { exports: {} };
  new Function("require", "module", "exports", code)(require, module, module.exports);
  return module.exports;
}

function request(exports, v) {
  if (exports.Reader) return exports.__render(() => [exports.Reader({}), exports.App({ v })]);
  return exports.__render(() => exports.App({ v }));
}

async function run(testCase) {
  const env = testCase.env || "production";
  const out = { key: testCase.key, env, shared: [], fresh: "", leaked: false, errors: [] };
  try {
    const code = await bundle(testCase.server, env);
    const shared = evaluate(code);
    out.shared = [request(shared, "alice"), request(shared, "bob")];
    out.fresh = request(evaluate(code), "bob");
    out.leaked = out.shared[1] !== out.fresh;
  } catch (error) {
    out.errors.push(String(error && error.stack || error));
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

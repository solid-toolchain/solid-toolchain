"use strict";
// The engine's oracle for the server-function pass's output (`tests/server_bubbling.rs`):
// modules loaded by Node itself, as ES modules, with no bundler in between (esbuild rewrites a
// function declared in a `switch` case into a `let` of that case, the very shape under test).
// The runtime import is Solid 2.0.4's own build: the server's (`registerServerReference`,
// references that call the function in process, here inside one request event) or the
// browser's (references that fetch).
//
// Input (stdin): a JSON array of `{ key, code, build, typescript, script, probe }`: `build` is
// `server` or `client`, `typescript` strips the module's types first (esbuild's `transform`,
// one file, which erases a local type's export as TypeScript does), `script` runs the code as
// a classic (sloppy) script in a context of its own instead, its global object standing for the
// namespace, `probe` the source of an async function of the module's namespace whose result
// is serialized. `siblings` (optional, modules only) maps file names to the code of untouched
// modules written beside it, the module itself as `main.mjs`, so they can import each other
// (an import cycle) by relative path; the module is loaded first.
// Output (stdout): a JSON array of `{ key, result }`, `result` `ok <json>`, or the load or
// probe error.

const { AsyncLocalStorage } = require("async_hooks");
const fs = require("fs");
const os = require("os");
const path = require("path");
const { pathToFileURL } = require("url");
const vm = require("vm");
const { requireFromCompiler } = require("./paths.cjs");

const esbuild = requireFromCompiler("esbuild");
// Node's own resolution of the specifier (the `node` condition): the server build.
const serverEntry = requireFromCompiler.resolve("@solidjs/web/server-functions");
const clientEntry = path.join(path.dirname(serverEntry), "client.js");
const RUNTIME = /(["'])@solidjs\/web\/server-functions\1/g;

// The request store the server build reads (`getRequestEvent`), as a server integration
// installs it; each probe runs in a request of its own.
const requests = new AsyncLocalStorage();
globalThis[Symbol.for("solid.RequestContext")] = requests;
function request() {
  return {
    request: new Request("http://localhost/_server"),
    locals: {},
    response: { status: 200, headers: new Headers() }
  };
}

function message(error) {
  return String((error && error.message) || error);
}

async function run(dir, index, testCase) {
  const out = { key: testCase.key, result: "" };
  let code = testCase.code;
  if (testCase.typescript) {
    code = (await esbuild.transform(code, { loader: "ts", format: "esm", target: "es2022" })).code;
  }
  if (testCase.script) {
    const context = vm.createContext({});
    try {
      vm.runInContext(code, context, { filename: `script${index}.js` });
    } catch (error) {
      out.result = "load: " + message(error);
      return out;
    }
    return probe(out, testCase, context);
  }
  const entry = testCase.build === "client" ? clientEntry : serverEntry;
  code = code.replace(RUNTIME, JSON.stringify(pathToFileURL(entry).href));
  let file = path.join(dir, `module${index}.mjs`);
  if (testCase.siblings) {
    const own = path.join(dir, `module${index}`);
    fs.mkdirSync(own);
    for (const [name, sibling] of Object.entries(testCase.siblings)) {
      fs.writeFileSync(path.join(own, name), sibling);
    }
    file = path.join(own, "main.mjs");
  }
  fs.writeFileSync(file, code);
  let namespace;
  try {
    namespace = await import(pathToFileURL(file).href);
  } catch (error) {
    out.result = "load: " + message(error);
    return out;
  }
  return probe(out, testCase, namespace);
}

async function probe(out, testCase, namespace) {
  try {
    const run = (0, eval)(`(${testCase.probe})`);
    out.result = "ok " + JSON.stringify(await requests.run(request(), () => run(namespace)));
  } catch (error) {
    out.result = "probe: " + message(error);
  }
  return out;
}

async function main() {
  let input = "";
  for await (const chunk of process.stdin) input += chunk;
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "solid-server-modules-"));
  const results = [];
  try {
    let index = 0;
    for (const testCase of JSON.parse(input)) results.push(await run(dir, index++, testCase));
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
  process.stdout.write(JSON.stringify(results));
}

main().catch((error) => {
  process.stderr.write(String((error && error.stack) || error));
  process.exit(1);
});

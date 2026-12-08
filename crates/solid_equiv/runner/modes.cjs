"use strict";
// The runtime's oracle for the mode facts (`solid_semantic::modes`, FACTS.md M): which marked
// nodes run in the client build and in the server build of Solid 2.0.4.
//
// Input (stdin): a JSON array of cases `{ key, env, client, hydrate, server }`, each the probe
// compiled by this compiler: `client` in DOM mode, `hydrate` in DOM mode with `hydratable`,
// `server` in SSR mode; optionally `ssr` (SSR mode with `hydratable`, marking `html:` and the
// markup it renders) and `rehydrate` (DOM mode with `hydratable`, run on that markup); `env`
// is `production` or `development`, the package condition and `NODE_ENV` the builds are bundled
// under (Solid's `dev.js` entries and its development checks in the latter); with
// `vite: true`, `import.meta.env.SSR`, `DEV` and `PROD` are replaced as Vite replaces them
// (`SSR` true in the server build only, `DEV` in development); with `esm: true`, each build is
// bundled as an ES module (top-level `await` allowed, as Vite's output is) and run as the body of
// an `async` function, its `done` the probe's once that body completes. Output (stdout): a JSON array
// of `{ key, env, client, hydrate, server, ssr, rehydrate, errors }`, each build's list the
// names `m(name)` logged, in order.
//
// A probe that goes on after its module's evaluation (an `await`, a timer) sets
// `globalThis.done` to a promise: the marks are read once it settles and one more task has run.
// The built-ins a probe may replace (the facts fold through them) are put back after each run
// of the server build, which shares this process's realm.
//
// The client builds are bundled for the browser (`@solidjs/web`'s `browser` entry: `isServer`
// false) and run in a fresh jsdom window (`window` and `document` defined); the server build is
// bundled for Node (its `node` entry, `server.js`: `isServer` true) and run in this process, where
// neither `window` nor `document` exists. A probe flushes its own effects (it imports `flush`
// from `solid-js`) so a native element's holes run before the marks are read.

const { requireFromCompiler, compilerDir } = require("./paths.cjs");

const { build } = require("./bundle.cjs");
const { JSDOM } = requireFromCompiler("jsdom");

async function bundle(code, platform, env, vite, esm) {
  // With `vite`, the probe tests the define reaching the runtime: bundled in full.
  const output = await build({
    stdin: { contents: code, resolveDir: compilerDir, sourcefile: "probe.ts", loader: "ts" },
    bundle: true,
    format: esm ? "esm" : platform === "node" ? "cjs" : "iife",
    platform,
    target: "es2022",
    logLevel: "silent",
    // A probe may import a module outside the package (the review matrix's helpers).
    nodePaths: [require("path").join(compilerDir, "node_modules")],
    conditions: env === "development" ? ["development"] : [],
    define: {
      "process.env.NODE_ENV": JSON.stringify(env),
      ...(vite
        ? {
            "import.meta.env.SSR": String(platform === "node"),
            "import.meta.env.DEV": String(env === "development"),
            "import.meta.env.PROD": String(env !== "development")
          }
        : {})
    }
  }, { shared: !vite });
  // An ES module's own exports (`export { App };`) leave with the module syntax.
  const text = esm ? output.replace(/^export\s*\{[^}]*\};?\s*$/gm, "") : output;
  // The module's body as an `async` function's: a top-level `await` waits there, and the
  // probe's own `done` (set by its footer once the body reaches it) is awaited after it.
  return esm
    ? `globalThis.done = (async () => {\n${text}\n})().then(() => globalThis.done);`
    : text;
}

// With `html`, the server's markup is in `#root` and the hydration bootstrap's state is set,
// as a page that hydrates has them before the client's bundle runs.
async function runClient(code, errors, label, html) {
  const marks = [];
  const body = html === undefined ? "" : `<div id="root">${html}</div>`;
  const page = `<!doctype html><html><body>${body}</body></html>`;
  const dom = new JSDOM(page, { runScripts: "outside-only" });
  const { window } = dom;
  if (html !== undefined) window._$HY = { events: [], completed: new WeakSet(), r: {}, fe() {} };
  window.m = (name) => marks.push(name);
  window.console.error = (...args) => errors.push(label + " console.error: " + args.map(String).join(" "));
  window.addEventListener("error", (event) => errors.push(label + " uncaught: " + (event.message || event.error)));
  try {
    window.eval(code);
  } catch (error) {
    errors.push(label + " eval: " + (error && error.message || String(error)));
  }
  await settled(window, errors, label);
  window.close();
  return marks;
}

// Waits for the probe's own completion (`done`, when it set one) and one more task.
async function settled(scope, errors, label) {
  try {
    await scope.done;
  } catch (error) {
    errors.push(label + " done: " + (error && error.message || String(error)));
  }
  await new Promise((resolve) => setTimeout(resolve, 0));
}

// The built-ins the constants fold through (`solid_semantic::values`).
const BUILTINS = [
  [globalThis, "String"],
  [globalThis, "Boolean"],
  [String.prototype, "trim"],
  [Array.prototype, "join"],
  [Array.prototype, "filter"],
  [Array.prototype, "toString"]
];

async function runServer(code, errors) {
  const marks = [];
  const saved = BUILTINS.map(([object, name]) => Object.getOwnPropertyDescriptor(object, name));
  const restore = () => BUILTINS.forEach(([object, name], index) => Object.defineProperty(object, name, saved[index]));
  globalThis.m = (name) => marks.push(name);
  // A probe may install `document` (a shim): never seen by the next one.
  const hadDocument = Object.prototype.hasOwnProperty.call(globalThis, "document");
  try {
    const module = { exports: {} };
    new Function("require", "module", "exports", code)(require, module, module.exports);
  } catch (error) {
    restore();
    errors.push("server eval: " + (error && error.message || String(error)));
  }
  restore();
  await settled(globalThis, errors, "server");
  restore();
  delete globalThis.done;
  delete globalThis.m;
  if (!hadDocument) delete globalThis.document;
  return marks;
}

// An error no probe code catches (a microtask's or a timer's, in any build) is recorded
// against the case being run, never the runner's crash.
let current = null;
const stray = (kind) => (error) => {
  const message = kind + ": " + ((error && error.message) || String(error));
  if (current) current.push(message);
  else {
    process.stderr.write(message + "\n");
    process.exit(1);
  }
};
process.on("uncaughtException", stray("uncaught"));
process.on("unhandledRejection", stray("unhandled rejection"));

async function run(testCase) {
  const env = testCase.env || "production";
  const out = { key: testCase.key, env, client: [], hydrate: [], server: [], errors: [] };
  current = out.errors;
  Object.assign(out, { ssr: [], rehydrate: [] });
  try {
    const vite = Boolean(testCase.vite);
    const esm = Boolean(testCase.esm);
    out.client = await runClient(await bundle(testCase.client, "browser", env, vite, esm), out.errors, "client");
    out.hydrate = await runClient(await bundle(testCase.hydrate, "browser", env, vite, esm), out.errors, "hydrate");
    out.server = await runServer(await bundle(testCase.server, "node", env, vite, esm), out.errors);
    // A real hydration: the SSR hydratable build renders (it marks `html:` and the markup), and
    // the DOM hydratable build hydrates that markup.
    if (testCase.ssr) {
      out.ssr = await runServer(await bundle(testCase.ssr, "node", env, vite, esm), out.errors);
      const html = out.ssr.find((mark) => mark.startsWith("html:"));
      if (html === undefined) out.errors.push("ssr: no html");
      else {
        const client = await bundle(testCase.rehydrate, "browser", env, vite, esm);
        out.rehydrate = await runClient(client, out.errors, "rehydrate", html.slice(5));
      }
    }
  } catch (error) {
    out.errors.push("bundle: " + (error && error.message || String(error)));
  }
  return out;
}

async function main() {
  let input = "";
  for await (const chunk of process.stdin) input += chunk;
  const cases = JSON.parse(input);
  const results = [];
  for (const testCase of cases) results.push(await run(testCase));
  // Exit once the results are flushed: a probe's server run may leave a timer pending in this
  // process (an interval it registers), which would keep it alive.
  process.stdout.write(JSON.stringify(results), () => process.exit(0));
}

main().catch((error) => {
  process.stderr.write(String(error && error.stack || error));
  process.exit(1);
});

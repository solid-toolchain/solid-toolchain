"use strict";
// The development build's oracle for `solid/no-write-in-pure-computation` and the Solid
// component prop table (`solid_semantic::calls::SolidComponent::reads`), FACTS2 S: runs each
// case against `solid-js` / `@solidjs/web` 2.0.4's development builds (the `browser` and
// `development` conditions), whose `setSignal` and `storeSetter` throw
// `REACTIVE_WRITE_IN_OWNED_SCOPE` in a pure owned scope; production never throws.
//
// Input (stdin): a JSON array of cases `{ key, probe }`, `probe` the compiled module (DOM,
// `dev: true`), which imports `./lib.js` (below). Output (stdout): a JSON array of
// `{ key, hits, oks, reads, errors }`:
//   hits   the keys `__w(key)` logged (a write about to run),
//   oks    the keys `__ok(key)` logged (the write ran without throwing),
//   reads  the keys `__r(key)` logged (a prop getter the table's probes read),
//   errors what threw or was logged as an error.
//
// Each case: the module renders itself (`createRoot((d) => { dispose = d; return <App />; })`,
// as the merge gates of #10 ran it: `gate-pr10.md` … `gate6-pr10.md`) or exports `App`, which is
// rendered so; then `flush()`, the module's optional `after()` and `flush()`, `dispose()`,
// `flush()`.

const { requireFromCompiler, compilerDir } = require("./paths.cjs");

const esbuild = requireFromCompiler("esbuild");
const { JSDOM } = requireFromCompiler("jsdom");

// The foreign module: reads what it is given in its own cleanups (never in the module under
// test, which references no `onCleanup`).
const LIB = `
import { onCleanup } from "solid-js";
const resolve = (value, depth = 0) => {
  if (depth > 8) return;
  while (typeof value === "function") value = value();
  if (Array.isArray(value)) value.forEach((item) => resolve(item, depth + 1));
  else if (value && typeof value === "object" && !(value instanceof Node)) {
    resolve(value.children, depth + 1);
    resolve(value.fallback, depth + 1);
  }
};
export function Wrapper(props) {
  onCleanup(() => {
    props.before?.();
    resolve(props.children);
    resolve(props.farewell);
  });
  return null;
}
export function register(fn) { onCleanup(fn); }
export function wrap(value) { onCleanup(() => resolve(value)); return value; }
export const box = {};
export function drainBox() { onCleanup(() => resolve(box.m)); }
`;

const ENTRY = `
import { createRoot, createComponent, flush } from "solid-js";
import * as probe from "./probe.js";
const log = window.__log;
const step = (name, fn) => {
  try { fn(); } catch (error) { log.errors.push(name + ": " + (error && error.message || String(error))); }
};
// A write probe renders itself (its \`App\` is a tag of its own module) and exports its
// disposer; a table probe exports \`App\`, rendered here.
let dispose = probe.dispose;
if (!dispose && probe.App) {
  step("render", () => { createRoot((d) => { dispose = d; return createComponent(probe.App, {}); }); });
}
step("flush", () => flush());
if (probe.after) { step("after", () => probe.after()); step("flush", () => flush()); }
step("dispose", () => dispose && dispose());
step("flush", () => flush());
`;

async function bundle(probe) {
  const files = { "./probe.js": probe, "./lib.js": LIB };
  const result = await esbuild.build({
    stdin: { contents: ENTRY, resolveDir: compilerDir, sourcefile: "entry.js", loader: "js" },
    bundle: true,
    write: false,
    format: "iife",
    platform: "browser",
    conditions: ["development"],
    target: "es2022",
    logLevel: "silent",
    define: { "process.env.NODE_ENV": '"development"' },
    plugins: [
      {
        name: "case-files",
        setup(build) {
          build.onResolve({ filter: /^\.\/(probe|lib)\.js$/ }, (args) => ({ path: args.path, namespace: "case" }));
          build.onLoad({ filter: /.*/, namespace: "case" }, (args) => ({
            contents: files[args.path],
            loader: "js",
            resolveDir: compilerDir
          }));
        }
      }
    ]
  });
  return result.outputFiles[0].text;
}

async function run(testCase) {
  const out = { key: testCase.key, hits: [], oks: [], reads: [], errors: [] };
  let code;
  try {
    code = await bundle(testCase.probe);
  } catch (error) {
    out.errors.push("bundle: " + (error && error.message || String(error)));
    return out;
  }
  const dom = new JSDOM("<!doctype html><html><body></body></html>", { runScripts: "outside-only" });
  const { window } = dom;
  window.__log = out;
  window.__w = (key) => out.hits.push(key);
  window.__ok = (key) => out.oks.push(key);
  window.__r = (key) => out.reads.push(key);
  window.console.error = (...args) => out.errors.push("console.error: " + args.map(String).join(" "));
  window.addEventListener("error", (event) => out.errors.push("uncaught: " + (event.message || event.error)));
  try {
    window.eval(code);
  } catch (error) {
    out.errors.push("eval: " + (error && error.message || String(error)));
  }
  // Let queued microtasks settle.
  await new Promise((resolve) => setTimeout(resolve, 0));
  window.close();
  return out;
}

async function main() {
  let input = "";
  for await (const chunk of process.stdin) input += chunk;
  const cases = JSON.parse(input);
  const results = [];
  for (const testCase of cases) results.push(await run(testCase));
  process.stdout.write(JSON.stringify(results));
}

main().catch((error) => {
  process.stderr.write(String(error && error.stack || error));
  process.exit(1);
});

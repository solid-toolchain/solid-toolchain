"use strict";
// The oracle for `solid/no-store-mutation-outside-setter`: runs each probe against Solid 2.0.4's
// browser entries (`solid-js`, `@solidjs/web`, `@solidjs/signals`), in development (the
// `development` condition) or production, and reads back whether its write took effect.
//
// Input (stdin): a JSON array of cases `{ key, probe, dev, calls?, scripts? }`, `probe` the compiled module
// (DOM), which exports `App` and `result()` (the probed value, read after the run); `calls`: the
// exports an importer calls once the module loaded (`name`, `name@setter` inside the probe's
// exported `setState`, or `name@effect` inside an effect's callback); `scripts`: the document
// runs code from strings as a browser does (a timer given a string, an inline handler, a
// `javascript:` URL: jsdom's `runScripts: "dangerously"`). Output (stdout): a
// JSON array of `{ key, value, warnings, errors }`:
//   value     `JSON.stringify(result())` at the end of the run,
//   warnings  the diagnostics Solid reported with `STORE_WRITE_OUTSIDE_SETTER`,
//   errors    what threw or was logged as an error.
// With `STORE_WRITES_STREAM` set, the start of each case's code (once bundled), each warning
// and each case's end are also written to stderr as they happen (`STARTED <key>`, `WARN <key>`,
// `DONE <key>`): a case whose code never ends (an endless loop, a microtask chain) never writes
// stdout, and the harness reads what ran before it killed it (a hang counts only once the
// case's code started, so a slow bundle under load proves nothing).
//
// Each case: `App` is rendered under `createRoot` into the document and flushed (phase
// `render`), and the importer's `calls` run and are flushed; then every element with `data-probe` is clicked (or given the event its value names) from the runner's own stack, as a
// browser's dispatch starts, with nothing of the probe's on it (`click`), and flushed; then
// the host's timers and microtasks run (`timers`) and the probe is flushed again.

const { requireFromCompiler, compilerDir } = require("./paths.cjs");

const esbuild = requireFromCompiler("esbuild");
const { JSDOM } = requireFromCompiler("jsdom");

const ENTRY = `
import { createRoot, createEffect, flush } from "solid-js";
import { render } from "@solidjs/web";
import * as probe from "./probe.js";
const log = window.__log;
const step = (name, fn) => {
  try { fn(); } catch (error) { log.errors.push(name + ": " + (error && error.message || String(error))); }
};
step("render", () => render(() => probe.App({}), document.body));
step("flush", () => flush());
// An importer's calls of the probe's exports, after the module loaded (ruling E): each with a
// \`this\` and an argument whose every trap throws, as foreign code may pass; "name@setter"
// calls it inside the probe's exported \`setState\` callback, "name@effect" inside an effect's
// callback (\`createEffect(() => 1, () => start())\` under a root, run at the flush), where
// Solid's development build throws creating a memo, an effect or a root.
const hostile = new Proxy({}, { get() { throw new Error("hostile get"); }, has() { throw new Error("hostile has"); } });
for (const call of window.__calls || []) {
  const [name, where] = call.split("@");
  const invoke = () => probe[name].call(hostile, hostile);
  step("call " + call, () => {
    if (where === "setter") probe.setState(() => { invoke(); });
    else if (where === "effect") createRoot(() => createEffect(() => 1, () => { invoke(); }));
    else invoke();
  });
}
step("flush", () => flush());
window.__click = () => {
  // A window the probe closed (\`close()\`) has no document left to click.
  if (!document) return;
  // \`data-probe\` alone: a click; \`data-probe="focus"\`: \`focus()\`; any other value: that event,
  // bubbling, dispatched as a plain \`Event\`.
  for (const element of document.querySelectorAll("[data-probe]")) {
    const event = element.getAttribute("data-probe");
    step("click", () => {
      if (!event) element.click();
      else if (event === "focus") element.focus();
      else element.dispatchEvent(new Event(event, { bubbles: true }));
    });
  }
  step("flush", () => flush());
};
window.__done = () => {
  step("flush", () => flush());
  step("result", () => { log.value = JSON.stringify(probe.result()); });
};
`;

async function bundle(probe, dev) {
  const files = { "./probe.js": probe };
  const result = await esbuild.build({
    stdin: { contents: ENTRY, resolveDir: compilerDir, sourcefile: "entry.js", loader: "js" },
    bundle: true,
    write: false,
    format: "iife",
    platform: "browser",
    conditions: dev ? ["development"] : [],
    target: "es2022",
    logLevel: "silent",
    define: { "process.env.NODE_ENV": dev ? '"development"' : '"production"' },
    plugins: [
      {
        name: "case-files",
        setup(build) {
          build.onResolve({ filter: /^\.\/probe\.js$/ }, (args) => ({ path: args.path, namespace: "case" }));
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
  const out = { key: testCase.key, value: null, warnings: [], errors: [] };
  let code;
  try {
    code = await bundle(testCase.probe, testCase.dev);
  } catch (error) {
    out.errors.push("bundle: " + (error && error.message || String(error)));
    return out;
  }
  const dom = new JSDOM("<!doctype html><html><body></body></html>", {
    runScripts: testCase.scripts ? "dangerously" : "outside-only",
    pretendToBeVisual: true
  });
  const stream = process.env.STORE_WRITES_STREAM ? (line) => process.stderr.write(line + " " + testCase.key + "\n") : () => {};
  const { window } = dom;
  window.__log = out;
  window.__calls = testCase.calls || [];
  const text = (args) => args.map((arg) => (arg && arg.message) || String(arg)).join(" ");
  window.console.warn = (...args) => {
    const message = text(args);
    if (message.includes("STORE_WRITE_OUTSIDE_SETTER")) {
      out.warnings.push(message);
      stream("WARN");
    }
  };
  window.console.error = (...args) => out.errors.push("console.error: " + text(args));
  window.addEventListener("error", (event) => out.errors.push("uncaught: " + (event.message || event.error)));
  // Whether the probe's code reached `clearTimeout` (from a string, a `javascript:` URL, a
  // handler attribute or a computed read alike): a write that never ran is the canceller's doing
  // only when the canceller ran.
  out.cancelled = false;
  const clear = window.clearTimeout;
  window.clearTimeout = function clearTimeout(...args) {
    out.cancelled = true;
    return clear.apply(this, args);
  };
  stream("STARTED");
  try {
    window.eval(code);
  } catch (error) {
    out.errors.push("eval: " + (error && error.message || String(error)));
  }
  // The clicks run as a browser's dispatch does: from the event loop, on an empty stack.
  await new Promise((resolve) => setTimeout(resolve, 5));
  if (window.__click) window.__click();
  // The probe's timers, microtasks and animation frames. A document that runs code from strings
  // waits for its canceller: jsdom runs a clicked or assigned `javascript:` URL in two timers of
  // its own, and on a loaded runner those can come after a short timer (CI's arm64 runner, dev
  // build: the timer registered at 60 ms, the render done at 124 ms, the click at 143 ms, the
  // canceller at 153 ms; an 80 ms timer fired first). Those probes give their store write a
  // 500 ms timer; the wait ends 40 ms after the canceller ran, or at 600 ms (a twin, which has
  // none, lets its write land).
  if (testCase.scripts) {
    const start = Date.now();
    while (!out.cancelled && Date.now() - start < 600) await new Promise((resolve) => setTimeout(resolve, 5));
  }
  await new Promise((resolve) => setTimeout(resolve, 40));
  if (window.__done) window.__done();
  window.close();
  stream("DONE");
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

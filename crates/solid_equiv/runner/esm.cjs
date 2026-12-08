"use strict";
// Probes run as real ES modules: what a strict module's `eval` may and may not do (#316), which
// the case runner cannot show (it runs a module as a CommonJS function body, sloppy code, its
// free names given stand-ins: run.cjs).
//
// Input (stdin): a JSON array of `{ key, client, native? }`, each `client` a probe compiled by
// this compiler in DOM mode. Each is bundled for the browser as an ES module (Solid's `browser`
// entries, production), written to a file and imported by Node's own module loader: strict code,
// a free name read from the global object. With `native`, the probe is not bundled: it is
// imported as the compiler wrote it, its imports of `@solidjs/web` pointed at that package
// bundled alone (a file of its own per probe, so a fresh runtime), so its bindings keep the
// language's semantics (esbuild's bundler lowers a top-level `const` to `var`, which a string
// `eval` runs may then assign). A fresh jsdom window's own properties are installed
// on the global object first (`window`, `document`, the DOM's classes), and the probe calls
// `m(text)` to mark what it sees. Output (stdout): a JSON array of `{ key, marks, errors }`.

const fs = require("fs");
const os = require("os");
const path = require("path");
const { pathToFileURL } = require("url");
const { requireFromCompiler, compilerDir } = require("./paths.cjs");
const { build } = require("./bundle.cjs");
const { JSDOM } = requireFromCompiler("jsdom");

// The names a window installed (each probe's window replaces them).
const installed = new Set();

async function run(testCase, dir, index) {
  const out = { key: testCase.key, marks: [], errors: [] };
  try {
    const options = {
      bundle: true,
      format: "esm",
      platform: "browser",
      target: "es2022",
      logLevel: "silent",
      nodePaths: [path.join(compilerDir, "node_modules")],
      define: { "process.env.NODE_ENV": JSON.stringify("production") }
    };
    let code;
    if (testCase.native) {
      const runtime = `web-${index}.mjs`;
      fs.writeFileSync(
        path.join(dir, runtime),
        await build({
          ...options,
          stdin: { contents: 'export * from "@solidjs/web";', resolveDir: compilerDir, sourcefile: "web.js", loader: "js" }
        })
      );
      code = testCase.client.replace(/from "@solidjs\/web"/g, `from "./${runtime}"`);
      if (/from "(?!\.\/)/.test(code)) throw new Error("a native probe imports more than @solidjs/web");
    } else {
      code = await build({
        ...options,
        stdin: { contents: testCase.client, resolveDir: compilerDir, sourcefile: "probe.jsx", loader: "js" }
      });
    }
    // Storage getters throw on the default opaque origin when copying window properties.
    const { window } = new JSDOM("<!doctype html><html><body></body></html>", {
      url: "https://example.test/"
    });
    // The window's own names on the global object, as a browser's global object has them; the
    // names Node already defines are kept.
    for (const name of Object.getOwnPropertyNames(window)) {
      if (installed.has(name) || !(name in globalThis)) {
        installed.add(name);
        Object.defineProperty(globalThis, name, { value: window[name], configurable: true, writable: true });
      }
    }
    globalThis.window = window;
    globalThis.document = window.document;
    globalThis.m = (text) => out.marks.push(String(text));
    const file = path.join(dir, `probe-${index}.mjs`);
    fs.writeFileSync(file, code);
    await import(pathToFileURL(file).href);
  } catch (error) {
    out.errors.push(String((error && error.stack) || error));
  }
  return out;
}

async function main() {
  let input = "";
  for await (const chunk of process.stdin) input += chunk;
  const cases = JSON.parse(input);
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "solid-equiv-esm-"));
  const results = [];
  try {
    for (const [index, testCase] of cases.entries()) results.push(await run(testCase, dir, index));
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
  process.stdout.write(JSON.stringify(results), () => process.exit(0));
}

main().catch((error) => {
  process.stderr.write(String((error && error.stack) || error));
  process.exit(1);
});

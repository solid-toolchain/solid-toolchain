"use strict";
// esbuild for the runners: every bundle a runner makes goes through `build`, which
//
// - memoizes it, in this process and on disk (`target/solid-equiv-bundles`, or the directory
//   `SOLID_EQUIV_BUNDLE_CACHE` names; `off` turns the disk cache off), keyed by everything that
//   decides the output: the options (code, platform, format, conditions, define, nodePaths, ...),
//   the virtual files, esbuild's version, the lockfile and the installed Solid packages, and
//   checked against the contents of every file it read (the installed packages' included: a
//   file edited or patched in place under `node_modules` leaves the lockfile as it was);
// - with `shared: true`, leaves Solid's runtime out of the probe's bundle (#360). Each import of
//   `solid-js`, `@solidjs/web` or `@solidjs/signals` (any of their entries, from the probe or from
//   a package it bundles) is resolved by esbuild as usual, with the probe's own platform,
//   conditions and nodePaths, and bound to that file in a runtime bundled once per set of entries
//   and build options (the same platform, conditions, define and target). The runtime's code is
//   part of the text returned, and evaluated by the first import of Solid each time that text is
//   evaluated: every evaluation of the probe gets a fresh instance of the runtime, as when the
//   runtime was bundled into it, and nothing of one probe's runtime is seen by another.
//
// What `shared` keeps from a full bundle:
// - which runtime files a probe evaluates: the same files esbuild picks for its imports; an entry
//   the probe imports but never uses is dropped (the packages declare `sideEffects: false`),
//   and an entry it uses brings the files that entry imports;
// - live bindings: an import reads the runtime's export when it runs (`createSignal` is
//   reassigned when hydration starts), and `import * as` gives the entry's exports only;
// - build errors: an import of a name the entry does not export fails the build, and then (as on
//   any error) the probe is bundled in full, so the error reads as before;
// - one instance per file: a probe whose bundle would hold a file the runtime holds too (it
//   imports `seroval` itself, or a runtime file by its path) is bundled in full.
// - the runtime's options: a probe with an option the runtime's bundle does not take
//   (`SHAREABLE`) is bundled in full.
// What it does not keep: the runtime's entries are evaluated together, at the first one's place in
// the module order (a full bundle evaluates each where it is first imported), and code of the
// runtime the probe never uses is evaluated too (esbuild keeps only what is used of a module
// with no side effects). Runners that test bundling itself bundle in full (`entries.cjs`;
// `modes.cjs` with `vite`); `SOLID_EQUIV_FULL_BUNDLES=1` bundles every probe in full.

const crypto = require("crypto");
const fs = require("fs");
const path = require("path");
const { requireFromCompiler, repoDir, compilerDir } = require("./paths.cjs");

const esbuild = requireFromCompiler("esbuild");

// Bumped whenever this file changes what a key's bundle is.
const VERSION = 1;

const sha = (text) => crypto.createHash("sha256").update(text).digest("hex");

function packageDir(name) {
  for (const dir of requireFromCompiler.resolve.paths(name) ?? []) {
    const candidate = path.join(dir, name);
    if (fs.existsSync(path.join(candidate, "package.json"))) return fs.realpathSync(candidate);
  }
  return null;
}

// The installed runtime: its files are the ones a shared runtime holds.
const RUNTIME_DIRS = ["solid-js", "@solidjs/web", "@solidjs/signals"].map(packageDir).filter(Boolean);
const RUNTIME_SPECIFIER = /^(?:solid-js|@solidjs\/(?:web|signals))(?:\/.*)?$/;
const inRuntime = (file) => RUNTIME_DIRS.some((dir) => file.startsWith(dir + path.sep));

// What every key includes besides the build's own inputs.
const ENVIRONMENT = sha(
  JSON.stringify({
    VERSION,
    esbuild: esbuild.version,
    lockfile: sha(fs.readFileSync(path.join(repoDir, "pnpm-lock.yaml"))),
    runtime: RUNTIME_DIRS.map((dir) => [dir, fs.readFileSync(path.join(dir, "package.json"), "utf8")])
  })
);

const cacheDir = (() => {
  const chosen = process.env.SOLID_EQUIV_BUNDLE_CACHE;
  if (chosen === "off" || chosen === "0") return null;
  return chosen || path.join(process.env.CARGO_TARGET_DIR || path.join(repoDir, "target"), "solid-equiv-bundles");
})();

const stats = { full: 0, shared: 0, fallback: 0, memory: 0, disk: 0, built: 0 };
if (process.env.SOLID_EQUIV_BUNDLE_STATS) {
  process.on("exit", () => process.stderr.write(`solid-equiv bundles: ${JSON.stringify(stats)}\n`));
}

// A metafile's files (not virtual: those the options cover), absolute: what a bundle on disk is
// checked against.
const realInputs = (metafile, base) =>
  Object.keys(metafile.inputs)
    .filter((input) => input !== "<stdin>" && !/^[a-z-]+:/.test(input))
    .map((input) => path.resolve(base, input));

function fileHash(file) {
  try {
    return sha(fs.readFileSync(file));
  } catch {
    return null;
  }
}

const memory = new Map();

// `make()` resolves to `{ value, metafile, base }` (`base` the directory the metafile's paths are
// relative to); the value (JSON) is memoized under `key`. A failed build is never cached.
async function memoized(kind, key, make) {
  const id = sha(ENVIRONMENT + "\0" + kind + "\0" + key);
  if (memory.has(id)) {
    stats.memory++;
    return memory.get(id);
  }
  const promise = (async () => {
    const file = cacheDir && path.join(cacheDir, id.slice(0, 2), id + ".json");
    if (file) {
      try {
        const saved = JSON.parse(fs.readFileSync(file, "utf8"));
        if (saved.inputs.every(([input, hash]) => fileHash(input) === hash)) {
          stats.disk++;
          return saved.value;
        }
      } catch {}
    }
    const { value, metafile, base } = await make();
    stats.built++;
    if (file) {
      try {
        const inputs = realInputs(metafile, base).map((input) => [input, fileHash(input)]);
        fs.mkdirSync(path.dirname(file), { recursive: true });
        const temporary = `${file}.${process.pid}.${Math.random().toString(36).slice(2)}`;
        fs.writeFileSync(temporary, JSON.stringify({ inputs, value }));
        fs.renameSync(temporary, file);
      } catch {}
    }
    return value;
  })();
  memory.set(id, promise);
  promise.catch(() => memory.delete(id));
  return promise;
}

// The virtual modules a runner's probe imports by exact specifier (`./probe.js`).
function caseFiles(files) {
  return {
    name: "equiv-case-files",
    setup(build) {
      const escape = (text) => text.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&");
      const filter = new RegExp(`^(?:${Object.keys(files).map(escape).join("|")})$`);
      build.onResolve({ filter }, (args) => ({ path: args.path, namespace: "equiv-case" }));
      build.onLoad({ filter: /.*/, namespace: "equiv-case" }, (args) => ({
        contents: files[args.path],
        loader: "js",
        resolveDir: compilerDir
      }));
    }
  };
}

const keyOf = (options, files, extra) => JSON.stringify({ options, files: files ?? null, extra: extra ?? null });

// A bundle's text. `options`: esbuild's (no `write` or `metafile`), with `plugins` only given
// `pluginKey` (what decides their output: the key cannot read code); `files`: virtual modules by
// specifier; `shared`: the runtime left out (above; not with plugins of the runner's own).
async function build(options, { files, pluginKey, shared = false } = {}) {
  const { plugins = [], ...rest } = options;
  if (plugins.length && pluginKey === undefined) throw new Error("bundle.cjs: plugins need a pluginKey");
  if (shared && !process.env.SOLID_EQUIV_FULL_BUNDLES && !plugins.length && Object.keys(rest).every((key) => SHAREABLE.has(key))) {
    const text = await sharedBuild(rest, files);
    if (text !== null) {
      stats.shared++;
      return text;
    }
    stats.fallback++;
  }
  stats.full++;
  return memoized("full", keyOf(rest, files, pluginKey), async () => {
    const result = await esbuild.build({
      ...rest,
      write: false,
      metafile: true,
      plugins: [...(files ? [caseFiles(files)] : []), ...plugins]
    });
    return { value: result.outputFiles[0].text, metafile: result.metafile, base: rest.absWorkingDir || process.cwd() };
  });
}

// The options a probe may have and still share a runtime: the runtime's own (`runtimeOptions`)
// and the probe's alone (its code, its output's shape). Any other (`drop`, `external`, `alias`,
// `inject`, `pure`, `keepNames`, ...) would change the runtime's code in a full bundle and not in
// a shared runtime: such a probe is bundled in full.
const SHAREABLE = new Set([
  "platform", "conditions", "define", "target", "mainFields", "nodePaths", "supported", "jsx", "minifySyntax",
  "stdin", "bundle", "format", "globalName", "logLevel"
]);

// The options a runtime bundle shares with the probe's.
function runtimeOptions(options) {
  const { platform, conditions, define, target, mainFields, nodePaths, supported, jsx, minifySyntax } = options;
  return { platform, conditions, define, target, mainFields, nodePaths, supported, jsx, minifySyntax };
}

// The names `file` exports, under the probe's options (an `export *` resolves with them).
function exportNames(file, options) {
  const runtime = runtimeOptions(options);
  return memoized("exports", keyOf({ file, runtime }), async () => {
    const result = await esbuild.build({
      ...runtime,
      entryPoints: [file],
      bundle: true,
      format: "esm",
      write: false,
      metafile: true,
      logLevel: "silent"
    });
    return { value: Object.values(result.metafile.outputs)[0].exports, metafile: result.metafile, base: process.cwd() };
  });
}

// The runtime holding `entries` (resolved files), as an expression evaluating it to
// `{ e0, e1, ... }` (each the entry's namespace), and the files it holds.
function runtimeBundle(entries, options) {
  const runtime = runtimeOptions(options);
  const iife = options.format === "iife";
  return memoized("runtime", keyOf({ entries, runtime, iife }), async () => {
    const result = await esbuild.build({
      ...runtime,
      stdin: {
        contents: entries.map((file, index) => `export * as e${index} from ${JSON.stringify(file)};`).join("\n"),
        resolveDir: compilerDir,
        sourcefile: "equiv-shared-runtime.js",
        loader: "js"
      },
      bundle: true,
      format: iife ? "iife" : "cjs",
      ...(iife ? { globalName: "__solidEquivSet" } : {}),
      write: false,
      metafile: true,
      logLevel: "silent"
    });
    const text = result.outputFiles[0].text;
    const expression = iife
      ? `(function () {\n${text}\nreturn __solidEquivSet;\n})()`
      : `(function () {\nvar module = { exports: {} }, exports = module.exports;\n${text}\nreturn module.exports;\n})()`;
    const files = realInputs(result.metafile, process.cwd());
    return { value: { expression, files }, metafile: result.metafile, base: process.cwd() };
  });
}

const LIVE = "equiv-live:";

// The probe bundled with the runtime left out, then joined to it; `null` when it must be bundled
// in full.
async function sharedBuild(options, files) {
  let probe;
  try {
    probe = await memoized("probe", keyOf(options, files), async () => {
      const plugin = {
        name: "equiv-shared-runtime",
        setup(build) {
          const skip = {};
          build.onResolve({ filter: RUNTIME_SPECIFIER }, async (args) => {
            if (args.pluginData === skip) return undefined;
            const resolved = await build.resolve(args.path, {
              kind: args.kind,
              importer: args.importer,
              namespace: args.namespace,
              resolveDir: args.resolveDir,
              pluginData: skip
            });
            if (resolved.errors.length || resolved.external || !inRuntime(resolved.path)) return undefined;
            return { path: resolved.path, namespace: "equiv-entry", sideEffects: resolved.sideEffects };
          });
          build.onResolve({ filter: /^equiv-live:/ }, (args) => ({ path: args.path.slice(LIVE.length), namespace: "equiv-live" }));
          // An entry: its names, each read from the runtime's namespace when used.
          build.onLoad({ filter: /.*/, namespace: "equiv-entry" }, async (args) => {
            const names = await exportNames(args.path, options);
            const list = names.map((name) => (/^[A-Za-z_$][\w$]*$/.test(name) ? name : JSON.stringify(name)));
            return {
              contents: list.length ? `export { ${list.join(", ")} } from ${JSON.stringify(LIVE + args.path)};` : "",
              loader: "js"
            };
          });
          build.onLoad({ filter: /.*/, namespace: "equiv-live" }, (args) => ({
            contents: `module.exports = __solidEquivRuntime(${JSON.stringify(args.path)});`,
            loader: "js"
          }));
        }
      };
      const result = await esbuild.build({
        ...options,
        write: false,
        metafile: true,
        plugins: [...(files ? [caseFiles(files)] : []), plugin]
      });
      const inputs = Object.keys(Object.values(result.metafile.outputs)[0].inputs);
      const entries = [...new Set(inputs.filter((input) => input.startsWith(LIVE)).map((input) => input.slice(LIVE.length)))].sort();
      const base = options.absWorkingDir || process.cwd();
      const bundled = realInputs(result.metafile, base);
      return { value: { text: result.outputFiles[0].text, entries, bundled }, metafile: result.metafile, base };
    });
  } catch {
    // A build error: the full bundle's error, as the runner reported it before.
    return null;
  }
  if (probe.entries.length === 0) return wrap(options, probe.text, null);
  const runtime = await runtimeBundle(probe.entries, options);
  const held = new Set(runtime.files);
  if (probe.bundled.some((file) => held.has(file))) return null;
  // Evaluated with the probe's text, before any of its code: the first import of Solid evaluates
  // the runtime (each evaluation of the text its own). It reads no built-in the probe could
  // have replaced by then (`Object.defineProperty` is taken first).
  const factory = `(function (defineProperty) {
  var namespaces, files = ${JSON.stringify(probe.entries)};
  return function (file) {
    if (!namespaces) {
      namespaces = ${runtime.expression};
      for (var i = 0; i < files.length; i++) defineProperty(namespaces["e" + i], "__esModule", { value: true });
    }
    for (var j = 0; j < files.length; j++) if (files[j] === file) return namespaces["e" + j];
  };
})(Object.defineProperty)`;
  return wrap(options, probe.text, factory);
}

// The probe's text with the runtime's factory bound to `__solidEquivRuntime`, in a scope of its
// own: an IIFE or CommonJS text runs in a function (its `this` kept; a `"use strict"` it starts
// with still applies), an ES module's (run as a function's body by its runner, top-level
// `await` and all) declares it first.
function wrap(options, text, factory) {
  if (factory === null) return text;
  if (options.format === "esm") return `var __solidEquivRuntime = ${factory};\n${text}`;
  return `(function (__solidEquivRuntime) {\n${text}\n}).call(this, ${factory});\n`;
}

module.exports = { build, esbuild };

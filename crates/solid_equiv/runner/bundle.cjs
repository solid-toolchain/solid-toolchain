"use strict";
// esbuild for the runners: every bundle a runner makes goes through `build`, which memoizes it,
// in this process and on disk (`target/solid-equiv-bundles`, or the directory
// `SOLID_EQUIV_BUNDLE_CACHE` names; `off` turns the disk cache off), keyed by everything that
// decides the output: the options (code, platform, format, conditions, define, nodePaths, ...),
// the virtual files, esbuild's version, the lockfile and the installed Solid packages, and
// checked against the contents of every file it read outside `node_modules` (#360).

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

// The installed runtime.
const RUNTIME_DIRS = ["solid-js", "@solidjs/web", "@solidjs/signals"].map(packageDir).filter(Boolean);

const nodeModules = path.join(repoDir, "node_modules") + path.sep;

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

const stats = { full: 0, memory: 0, disk: 0, built: 0 };
if (process.env.SOLID_EQUIV_BUNDLE_STATS) {
  process.on("exit", () => process.stderr.write(`solid-equiv bundles: ${JSON.stringify(stats)}\n`));
}

// The files a build read that its key does not cover: outside the installed packages (covered by
// the lockfile), not virtual (covered by the options).
// A metafile's files (not virtual), absolute.
const realInputs = (metafile, base) =>
  Object.keys(metafile.inputs)
    .filter((input) => input !== "<stdin>" && !/^[a-z-]+:/.test(input))
    .map((input) => path.resolve(base, input));

function checkedInputs(metafile, base) {
  return realInputs(metafile, base).filter((file) => !file.startsWith(nodeModules));
}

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
        const inputs = checkedInputs(metafile, base).map((input) => [input, fileHash(input)]);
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
// specifier.
async function build(options, { files, pluginKey } = {}) {
  const { plugins = [], ...rest } = options;
  if (plugins.length && pluginKey === undefined) throw new Error("bundle.cjs: plugins need a pluginKey");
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

module.exports = { build, esbuild };

// The Solid runtime the runtime-executing suites bundle compiled output against: the published
// packages pinned in devDependencies (solid-js, @solidjs/web, @solidjs/signals,
// @solidjs/universal), production builds. In the Solid monorepo these suites bundle the
// workspace sources instead; here the runtime is whatever those versions ship.
//
// `publishedRuntime({ server, universal })` is an esbuild plugin: it maps the runtime's bare
// specifiers to the package's client (`browser`) or server (`node`) production entry, whatever
// platform the build itself targets, and `universal` swaps `@solidjs/web` for the custom
// renderer in `universal-custom.js`.

const fs = require("fs");
const path = require("path");

const compilerDir = path.resolve(__dirname, "../..");
const SPECIFIERS = /^(?:@solidjs\/web|@solidjs\/signals|@solidjs\/universal|solid-js(?:\/internal)?)$/;

// Not `require.resolve(name + "/package.json")`: @solidjs/web's `exports` does not list it.
function packageDir(name) {
  for (const dir of require.resolve.paths(name) ?? []) {
    if (!dir.startsWith(path.dirname(compilerDir))) continue;
    const candidate = path.join(dir, name);
    if (fs.existsSync(path.join(candidate, "package.json"))) return fs.realpathSync(candidate);
  }
  throw new Error(`${name} is not installed (a devDependency of packages/compiler)`);
}

// The production file `exports[subpath]` names for the client or the server.
function entry(specifier, server) {
  const [name, subpath] = specifier.startsWith("@")
    ? [specifier.split("/").slice(0, 2).join("/"), specifier.split("/").slice(2).join("/")]
    : [specifier.split("/")[0], specifier.split("/").slice(1).join("/")];
  const dir = packageDir(name);
  const { exports } = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8"));
  let target = exports[subpath ? `./${subpath}` : "."];
  if (typeof target === "object") {
    const branch = (server ? target.node : target.browser) ?? target;
    target = typeof branch === "object" ? branch.default : branch;
  }
  if (typeof target !== "string") throw new Error(`no production entry for ${specifier}`);
  return path.join(dir, target);
}

function publishedRuntime({ server = false, universal = false } = {}) {
  return {
    name: "published-solid-runtime",
    setup(esbuild) {
      esbuild.onResolve({ filter: SPECIFIERS }, args => {
        if (universal && args.path === "@solidjs/web") {
          return { path: path.join(__dirname, "universal-custom.js") };
        }
        return { path: entry(args.path, server) };
      });
    }
  };
}

module.exports = { publishedRuntime };

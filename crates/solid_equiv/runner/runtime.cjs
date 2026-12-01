"use strict";
// The Solid runtime the equivalence runs execute compiled output against: the published packages
// pinned in packages/compiler's devDependencies (solid-js, @solidjs/web, @solidjs/signals),
// production builds, bundled once per environment (client: the `browser` entries, server: the
// `node` ones) and instantiated afresh for every run, so no run sees another's owner tree,
// hydration counters, delegated events or `createUniqueId` state.
//
// `instantiate(env, host)` evaluates the cached bundle with the run's host globals (fake timers,
// seeded `Math`, fixed `Date`, the run's `document`) and returns the module namespaces by
// specifier, the user-facing ones wrapped so the run's event log sees component bodies, user
// effects and memos, cleanups and refs (`instrument`).

const fs = require("fs");
const path = require("path");
const vm = require("vm");
const { requireFromCompiler, compilerDir } = require("./paths.cjs");

const SPECIFIERS = {
  "solid-js": "solid",
  "solid-js/internal": "internal",
  "@solidjs/web": "web",
  "@solidjs/signals": "signals"
};

// The host globals a bundle (and every compiled module) sees as parameters instead of the real
// ones: what makes a run deterministic.
const HOST_GLOBALS = [
  "setTimeout",
  "clearTimeout",
  "setInterval",
  "clearInterval",
  "setImmediate",
  "clearImmediate",
  "requestAnimationFrame",
  "cancelAnimationFrame",
  "Math",
  "Date",
  "document",
  "performance"
];

function packageDir(name) {
  const manifest = requireFromCompiler.resolve.paths(name) ?? [];
  for (const dir of manifest) {
    const candidate = path.join(dir, name);
    if (fs.existsSync(path.join(candidate, "package.json"))) return fs.realpathSync(candidate);
  }
  throw new Error(`${name} is not installed (a devDependency of packages/compiler: pnpm install)`);
}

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

const bundles = {};

// Bundles both environments, compiled once into functions of the host globals. Call (and await)
// before the first `instantiate`.
async function prepare() {
  for (const env of ["client", "server"]) if (!bundles[env]) bundles[env] = await bundle(env);
}

async function bundle(env) {
  const server = env === "server";
  const { build } = requireFromCompiler("esbuild");
  const contents = Object.entries(SPECIFIERS)
    .map(([specifier, key]) => `export * as ${key} from ${JSON.stringify(specifier)};`)
    .join("\n");
  const result = await build({
    stdin: { contents, resolveDir: compilerDir, sourcefile: `equiv-runtime-${env}.js` },
    bundle: true,
    platform: server ? "node" : "browser",
    format: "iife",
    globalName: "__equivRuntime",
    target: "es2022",
    minifySyntax: true,
    write: false,
    logLevel: "silent",
    define: { __DEV__: "false", __OBSERVE__: "false", __TEST__: "false", "process.env.NODE_ENV": '"production"' },
    plugins: [
      {
        name: "published-solid-runtime",
        setup(esbuild) {
          esbuild.onResolve({ filter: /^(?:@solidjs\/web|@solidjs\/signals|solid-js(?:\/internal)?)$/ }, args => ({
            path: entry(args.path, server)
          }));
        }
      }
    ]
  });
  const text = result.outputFiles[0].text;
  const flags = [...new Set([...text.matchAll(/\b__[A-Z]+__\b/g)].map(m => m[0]))].filter(
    flag => flag !== "__PURE__" && flag !== "__NO_SIDE_EFFECTS__"
  );
  if (flags.length) throw new Error(`runtime bundle keeps build flag(s) ${flags.join(", ")}`);
  const source = `(function (${HOST_GLOBALS.join(", ")}) {\n${text}\nreturn __equivRuntime;\n})`;
  return new vm.Script(source, { filename: `equiv-runtime-${env}.js` }).runInThisContext();
}

function hostArgs(host) {
  return HOST_GLOBALS.map(name => host[name]);
}

function describeName(fn) {
  if (typeof fn !== "function") return typeof fn;
  if (fn.__equivPath) return fn.__equivPath;
  return fn.name || "anonymous";
}

// Wraps the user-facing exports of one instance so the run's log records their side effects:
// component bodies (`createComponent`), the effect phase of user effects and its cleanup,
// `onCleanup` callbacks when they run, and ref callbacks. Pure phases (an effect's compute, a
// memo) are not logged: how often a compiler re-evaluates a pure computation is not behaviour,
// and anything such a computation does that is (a `log()`, a stub call) is logged by itself.
// Only exports a user (or the compiler, for `createComponent` and `ref`) calls by name are
// wrapped: the runtime's internal calls (the effects `insert` and attribute bindings create) are
// not, so two compilers grouping bindings differently are not reported as order differences.
function instrument(runtime, log, isFull) {
  let effects = 0;
  let cleanups = 0;
  const wrapCleanup = (label, result) =>
    typeof result === "function"
      ? function () {
          log(`${label} cleanup`);
          return Reflect.apply(result, this, arguments);
        }
      : result;
  const effect = (kind, original) =>
    function (compute, effectFn, ...rest) {
      const id = `${kind}#${++effects}`;
      let wrappedEffect = effectFn;
      if (typeof effectFn === "function") {
        wrappedEffect = function () {
          log(`${id} run`);
          return wrapCleanup(id, Reflect.apply(effectFn, this, arguments));
        };
      } else if (effectFn && typeof effectFn === "object" && typeof effectFn.effect === "function") {
        const inner = effectFn.effect;
        wrappedEffect = {
          ...effectFn,
          effect() {
            log(`${id} run`);
            return wrapCleanup(id, Reflect.apply(inner, this, arguments));
          }
        };
      }
      return original.call(this, compute, wrappedEffect, ...rest);
    };
  const isObjectStub = value => {
    try {
      return typeof value === "object" && value !== null && value.__equivStub === true;
    } catch {
      return false;
    }
  };
  // A stub component (`<Wrap>` from a stubbed module) renders as the text its result stands for.
  const createComponent = original =>
    function (Comp, props) {
      if (isFull()) throw new Error("solid-equiv: the run's log is full (a loop that never ends?)");
      log(`component ${describeName(Comp)}`);
      const result = Reflect.apply(original, this, arguments);
      return isObjectStub(result) ? String(result) : result;
    };
  const wrapRefTarget = (target, tag) => {
    if (Array.isArray(target)) return target.map(item => wrapRefTarget(item, tag));
    if (typeof target !== "function") return target;
    return function () {
      log(`ref ${tag} -> ${describeName(target)}`);
      return Reflect.apply(target, this, arguments);
    };
  };
  const solid = { ...runtime.solid };
  for (const name of ["createEffect", "createRenderEffect", "createTrackedEffect"]) {
    if (typeof solid[name] === "function") solid[name] = effect(name.replace(/^create/, ""), solid[name]);
  }
  if (typeof solid.onCleanup === "function") {
    const original = solid.onCleanup;
    solid.onCleanup = function (fn) {
      const id = `onCleanup#${++cleanups}`;
      return original.call(this, typeof fn === "function"
        ? function () {
            log(`${id} run`);
            return Reflect.apply(fn, this, arguments);
          }
        : fn);
    };
  }
  if (typeof solid.createComponent === "function") solid.createComponent = createComponent(solid.createComponent);
  const web = { ...runtime.web };
  if (typeof web.createComponent === "function") web.createComponent = createComponent(web.createComponent);
  if (typeof web.ref === "function") {
    const original = web.ref;
    web.ref = function (accessor, element, ...rest) {
      const tag = element && element.nodeName ? `<${element.nodeName.toLowerCase()}>` : "?";
      return original.call(
        this,
        typeof accessor === "function" ? () => wrapRefTarget(accessor(), tag) : accessor,
        element,
        ...rest
      );
    };
  }
  // A stub a child expression produced (`{count()}` with `count` free) inserts (or escapes, on
  // the server) as its text, as a string would: the runtime would take any other object for a
  // node.
  if (typeof web.insert === "function") {
    const original = web.insert;
    const unstub = value => {
      if (value == null) return value;
      if (Array.isArray(value)) return value.map(unstub);
      let stub = false;
      try {
        stub = value.__equivStub === true;
      } catch {}
      if (stub && typeof value === "object") return String(value);
      if (typeof value === "function") {
        // The accessor's own properties go with it: `scope()` tags it (`$s`), which gives the
        // insert's effect an owner, and with it a hydration id, as the server's scope reserves.
        return Object.assign(function () {
          return unstub(Reflect.apply(value, this, arguments));
        }, value);
      }
      return value;
    };
    web.insert = function (parent, accessor, ...rest) {
      return original.call(this, parent, unstub(accessor), ...rest);
    };
    // The server's counterpart: a child value is escaped (and functions resolved) on its way
    // into the HTML.
    if (typeof web.escape === "function") {
      const escape = web.escape;
      web.escape = function (value, ...rest) {
        return escape.call(this, unstub(value), ...rest);
      };
    }
  }
  for (const [name, value] of Object.entries(solid)) {
    // The same objects through `@solidjs/web`'s re-exports.
    if (name in web && web[name] === runtime.solid[name]) web[name] = value;
  }
  return { solid, web, internal: runtime.internal, signals: runtime.signals };
}

function instantiate(env, host, log, isFull = () => false) {
  if (!bundles[env]) throw new Error("runtime bundles not prepared");
  const runtime = bundles[env](...hostArgs(host));
  const wrapped = instrument(runtime, log, isFull);
  return {
    raw: runtime,
    modules: {
      "solid-js": wrapped.solid,
      "solid-js/internal": wrapped.internal,
      "@solidjs/web": wrapped.web,
      "@solidjs/signals": wrapped.signals
    }
  };
}

module.exports = { prepare, instantiate, HOST_GLOBALS, hostArgs };

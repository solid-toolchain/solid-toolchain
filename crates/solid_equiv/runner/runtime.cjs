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

// The published build the runs execute against: production, or (`SOLID_EQUIV_BUILD=development`,
// `solid_equiv::Build::Development`) the packages' `development` entries, whose strict-read
// warnings and pending-read errors a run logs as console output.
const DEVELOPMENT = process.env.SOLID_EQUIV_BUILD === "development";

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
    target =
      typeof branch === "object"
        ? (DEVELOPMENT && (branch.development?.default ?? branch.development)) || branch.default
        : branch;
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
  const { build } = require("./bundle.cjs");
  const contents = Object.entries(SPECIFIERS)
    .map(([specifier, key]) => `export * as ${key} from ${JSON.stringify(specifier)};`)
    .join("\n");
  const text = await build({
    stdin: { contents, resolveDir: compilerDir, sourcefile: `equiv-runtime-${env}.js` },
    bundle: true,
    platform: server ? "node" : "browser",
    format: "iife",
    globalName: "__equivRuntime",
    target: "es2022",
    minifySyntax: true,
    logLevel: "silent",
    define: {
      __DEV__: String(DEVELOPMENT),
      __OBSERVE__: "false",
      __TEST__: "false",
      "process.env.NODE_ENV": JSON.stringify(DEVELOPMENT ? "development" : "production")
    },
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
  }, {
    // What the plugin decides: the file each specifier is bound to.
    pluginKey: Object.keys(SPECIFIERS).map(specifier => entry(specifier, server))
  });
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
//
// `fixCheck` (a lint fix's check): the runtime's own components (`For`, `Show`, ...) are not
// logged, so a fix that renders a list or a branch through one is compared by what it renders;
// a callable stub escaped on its own is its text (a template literal's holes are escaped one by
// one: the whole string reads each stub as its text); and an object stub a `memo` computes is its
// text.
//
// `renames` (a fix check whose rule renames a handler, `FixRename` in src/lib.rs): both sides
// read each named prop as the fix declares it, so a correct fix compares equal and nothing else
// is hidden. `handlers` [name, event]: the prop or attribute `name` written as written, given a
// handler (a function, or Solid's `[handler, data]`), is the listener for `event` (a function the
// compiler writes as an attribute, `onclick={fn}`, or a listener Solid binds to an event no
// browser fires, `onDoubleClick`); `constants` [name, attribute]: the prop `name` given anything
// else is the attribute `attribute` (a constant a spread hands the runtime as a listener).
//
// `onPortalMount` (a fix check): given each element a `<Portal>` reads as its `mount`, so the run
// can show a detached one's content (run.cjs, `snapshot`).
function instrument(runtime, log, isFull, { fixCheck = false, renames = null, onPortalMount = null } = {}) {
  const portal = onPortalMount ? runtime.web?.Portal : undefined;
  // A `<Portal>`'s props, its `mount` reported as read.
  const portalProps = props =>
    props !== null && typeof props === "object"
      ? new Proxy(props, {
          get(target, key, receiver) {
            const value = Reflect.get(target, key, receiver);
            if (key === "mount" && value !== null && typeof value === "object") onPortalMount(value);
            return value;
          }
        })
      : props;
  const builtIns = new Set(
    fixCheck
      ? [runtime.solid, runtime.web].flatMap(module => Object.values(module ?? {}).filter(value => typeof value === "function"))
      : []
  );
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
  const isStub = value => {
    try {
      return value.__equivStub === true;
    } catch {
      return false;
    }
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
      if (!builtIns.has(Comp)) log(`component ${describeName(Comp)}`);
      const result =
        portal !== undefined && Comp === portal
          ? Reflect.apply(original, this, [Comp, portalProps(props), ...[...arguments].slice(2)])
          : Reflect.apply(original, this, arguments);
      // A fix check: a built-in's result read later (`<Switch>` resolving its `<Match>`) is
      // text when it is an object stub, as the result itself is.
      if (fixCheck && typeof result === "function" && !isStub(result)) {
        return Object.assign(function () {
          const value = Reflect.apply(result, this, arguments);
          return isObjectStub(value) ? String(value) : value;
        }, result);
      }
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
        // A fix check: a callable stub escaped on its own (a template literal's hole) is its
        // text, as it is inside the whole string.
        if (fixCheck && typeof value === "function") {
          let stub = false;
          try {
            stub = value.__equivStub === true;
          } catch {}
          if (stub) return escape.call(this, String(value), ...rest);
        }
        return escape.call(this, unstub(value), ...rest);
      };
    }
  }
  // A fix check: what the compiler's `memo` computes renders as text when it is an object stub
  // (a component stub called directly, as SSR calls components), as it does when returned
  // without the memo (a root) or inserted (`insert`, `escape`).
  if (fixCheck && typeof web.memo === "function") {
    const original = web.memo;
    web.memo = function (fn, ...rest) {
      const compute =
        typeof fn === "function"
          ? function () {
              const value = Reflect.apply(fn, this, arguments);
              return isObjectStub(value) ? String(value) : value;
            }
          : fn;
      return original.call(this, compute, ...rest);
    };
  }
  if (renames) renameProps(runtime.web, web, renames);
  for (const [name, value] of Object.entries(solid)) {
    // The same objects through `@solidjs/web`'s re-exports.
    if (name in web && web[name] === runtime.solid[name]) web[name] = value;
  }
  return { solid, web, internal: runtime.internal, signals: runtime.signals };
}

const isHandler = value => typeof value === "function" || (Array.isArray(value) && typeof value[0] === "function");

// The listener prop the runtime binds to `event` (`onClick` for `click`: it lower-cases the
// name after `on`).
const listenerProp = event => `on${event[0].toUpperCase()}${event.slice(1)}`;

// A fix check's declared renames (`instrument`) on the runtime's entry points the compiled code
// calls, for the elements a fix's edit touches only (those carrying `MARKER`, written in both
// sources: on the node, or among a spread's sources): a dynamic attribute (`setAttribute`), a
// spread's sources (`spread`, `assign`, `ssrElement`: plain objects, their keys renamed in place,
// getters kept lazy). A listener bound by name on the element itself (`el.addEventListener(
// "doubleclick", …)`) is renamed by the run's event hook (run.cjs); a handler attribute the server
// writes is left out of what is compared (serialize.cjs). Each call costs one pass over its
// sources' keys.
const MARKER = "data-equiv-fix";

// The prop names (lower-cased) `MARKER` gives an element: on the node, or among a spread's
// sources; `null` when unmarked.
const names = value => (typeof value === "string" ? new Set(value.toLowerCase().split(" ").filter(Boolean)) : null);

const nodeNames = node => {
  try {
    return typeof node?.getAttribute === "function" ? names(node.getAttribute(MARKER)) : null;
  } catch {
    return null;
  }
};

const sourceNames = props => {
  for (const source of Array.isArray(props) ? props : [props]) {
    if (source !== null && typeof source === "object" && Object.prototype.hasOwnProperty.call(source, MARKER)) {
      return names(source[MARKER]);
    }
  }
  return null;
};

function renameProps(raw, web, renames) {
  const handlers = new Map(renames.handlers ?? []);
  const constants = new Map(renames.constants ?? []);
  if (handlers.size === 0 && constants.size === 0) return;
  const bind = (node, event, value) => {
    const delegate = !!raw.DelegatedEvents?.has(event);
    raw.addEvent(node, event, value, delegate);
    if (delegate) raw.delegateEvents([event]);
  };
  if (typeof web.setAttribute === "function") {
    const original = web.setAttribute;
    web.setAttribute = function (node, name, value, ...rest) {
      const event = handlers.get(name);
      if (event !== undefined && isHandler(value) && nodeNames(node)?.has(name.toLowerCase())) return bind(node, event, value);
      return original.call(this, node, name, value, ...rest);
    };
  }
  // `scope`: the names the element's marker lists; only those keys are renamed.
  const renameSource = (source, scope) => {
    if (source === null || typeof source !== "object" || Array.isArray(source)) return source;
    const proto = Object.getPrototypeOf(source);
    if (proto !== Object.prototype && proto !== null) return source;
    const keys = Object.keys(source);
    const inScope = key => scope.has(key.toLowerCase()) && (handlers.has(key) || constants.has(key));
    if (!keys.some(inScope)) return source;
    const out = {};
    for (const key of keys) {
      const descriptor = Object.getOwnPropertyDescriptor(source, key);
      const event = inScope(key) ? handlers.get(key) : undefined;
      const attribute = inScope(key) ? constants.get(key) : undefined;
      if (event === undefined && attribute === undefined) {
        Object.defineProperty(out, key, descriptor);
        continue;
      }
      const renamed = value =>
        isHandler(value) ? (event !== undefined ? listenerProp(event) : key) : attribute !== undefined ? attribute : key;
      if ("value" in descriptor) {
        out[renamed(descriptor.value)] = descriptor.value;
        continue;
      }
      // A getter: read when the runtime reads, under the name its value takes then.
      const read = () => descriptor.get?.call(source);
      for (const name of new Set([key, event !== undefined ? listenerProp(event) : key, attribute ?? key])) {
        Object.defineProperty(out, name, {
          enumerable: true,
          configurable: true,
          get() {
            const value = read();
            return renamed(value) === name ? value : undefined;
          }
        });
      }
    }
    return out;
  };
  const renameSources = (props, scope) =>
    scope === null ? props : Array.isArray(props) ? props.map(source => renameSource(source, scope)) : renameSource(props, scope);
  for (const key of ["spread", "assign"]) {
    if (typeof web[key] !== "function") continue;
    const original = web[key];
    web[key] = function (node, props, ...rest) {
      return original.call(this, node, renameSources(props, nodeNames(node) ?? sourceNames(props)), ...rest);
    };
  }
  if (typeof web.ssrElement === "function") {
    const original = web.ssrElement;
    web.ssrElement = function (tag, props, ...rest) {
      return original.call(this, tag, renameSources(props, sourceNames(props)), ...rest);
    };
  }
}

function instantiate(env, host, log, isFull = () => false, options = {}) {
  if (!bundles[env]) throw new Error("runtime bundles not prepared");
  const runtime = bundles[env](...hostArgs(host));
  const wrapped = instrument(runtime, log, isFull, options);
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

module.exports = { listenerProp, isHandler, prepare, instantiate, HOST_GLOBALS, hostArgs };

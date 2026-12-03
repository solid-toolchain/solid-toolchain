"use strict";
// Stand-ins for everything a compile input names but the run cannot provide: free identifiers
// (fixtures read `state`, `createSignal`, `Child` without declaring them), imports of modules
// outside the input set (`./state`, `somewhere`, npm packages), and component props.
//
// A stub is named by its access path (`state.data`, `props.onClick`, `./state#store`). Reading a
// property gives the stub one path further; calling one logs `call <path>(<args>) this=<this>`
// (where `this` is observable, so a receiver change shows) and returns an object stub; converting
// one to a primitive gives `<path>@<tick>`. Every property read also reads the run's `tick`
// signal, so stubs read in tracked scopes are reactive: the harness's update steps write `tick`
// and every binding over a stub re-runs, producing a new value. Stubs iterate as two items
// (`x[0]`, `x[1]`), so lists render.
//
// `arrays` (a fix check): array methods (`map`, `slice`, `filter`, ...) and index reads act on
// the stub's two items as a real array would, without a `calls` entry, so `items.map(f)` and
// `<For each={items}>` (which copies the list) render the same items at the same paths.
//
// `untrack` (a fix check): a call's arguments that are plain data (primitives, plain objects and
// arrays of them, a getter read untracked and unlogged, three levels deep) are described by value,
// so `pick({ id: 1 })` and `pick({ id: 2 })` differ; anything else (a function, a stub, a node) by
// its shape, as outside a fix check.
//
// Keys a runtime probes for capabilities (`then`, `nodeType`, symbols, …) read as `undefined`,
// so stubs are never thenables, DOM nodes or stores.

const ABSENT = new Set([
  "then",
  "catch",
  "finally",
  "nodeType",
  "nodeName",
  "tagName",
  "ownerDocument",
  "parentNode",
  "constructor",
  "prototype",
  "__proto__",
  "toJSON",
  "$$typeof",
  "asymmetricMatch",
  "inspect"
]);

// Accesses one run may make before stubs throw: a loop over a stub (`while (node.next)`, a
// stub-driven recursion) always finds one more, and would otherwise never end.
const BUDGET = 200000;
// Stub data is finite: a read more than this many hops down a path is `undefined`, so recursion
// over stub data (a comment tree rendering its `comments`) ends at the same depth every run
// instead of at a stack overflow, whose depth depends on JIT state.
const MAX_DEPTH = 12;

const ARRAY_METHODS = new Set([
  "map",
  "flatMap",
  "filter",
  "forEach",
  "find",
  "findIndex",
  "findLast",
  "findLastIndex",
  "some",
  "every",
  "reduce",
  "reduceRight",
  "slice",
  "concat",
  "indexOf",
  "lastIndexOf",
  "includes",
  "join",
  "at",
  "entries",
  "keys",
  "values",
  "toReversed",
  "toSorted"
]);

function createStubs({ log, readTick, arrays = false, untrack = null }) {
  const cache = new Map();
  let accesses = 0;
  // Reading an argument's getters (`describe`) logs nothing.
  let quiet = 0;
  const spend = () => {
    if (++accesses > BUDGET) throw new Error("stub access budget exhausted (a loop over a stub)");
  };
  const describe = value => {
    if (!untrack || value === null || typeof value !== "object") return describeValue(value);
    quiet++;
    try {
      const data = untrack(() => plainData(value, 0));
      return data === undefined ? describeValue(value) : data;
    } finally {
      quiet--;
    }
  };

  function make(path, callable, depth = 0) {
    const key = `${callable ? "f" : "o"}:${path}:${readTick ? readTick(false) : 0}`;
    const cached = cache.get(key);
    if (cached) return cached;
    const target = callable ? function () {} : {};
    const proxy = new Proxy(target, {
      get(_, prop) {
        if (prop === "__equivPath") return path;
        if (prop === "__equivStub") return true;
        if (prop === Symbol.toPrimitive) {
          return () => `${path}@${readTick ? readTick(false) : 0}`;
        }
        if (prop === "toString" || prop === "valueOf") {
          return () => `${path}@${readTick ? readTick(false) : 0}`;
        }
        if (prop === Symbol.iterator) {
          return function* () {
            if (depth >= MAX_DEPTH) return;
            yield get(`${path}[0]`, depth + 1);
            yield get(`${path}[1]`, depth + 1);
          };
        }
        if (typeof prop === "symbol" || ABSENT.has(prop)) return undefined;
        spend();
        if (prop === "length") return 2;
        if (depth >= MAX_DEPTH) return undefined;
        if (arrays && /^(0|[1-9][0-9]*)$/.test(prop)) return get(`${path}[${prop}]`, depth + 1);
        if (arrays && ARRAY_METHODS.has(prop)) {
          const items = () => (depth + 1 > MAX_DEPTH ? [] : [get(`${path}[0]`, depth + 1), get(`${path}[1]`, depth + 1)]);
          return (...args) => Array.prototype[prop].apply(items(), args);
        }
        return get(`${path}.${prop}`, depth + 1);
      },
      has(_, prop) {
        return prop === Symbol.iterator || prop === Symbol.toPrimitive;
      },
      set() {
        return true;
      },
      deleteProperty() {
        return true;
      },
      defineProperty() {
        return true;
      },
      ownKeys(target) {
        return Reflect.ownKeys(target).filter(key => {
          const descriptor = Reflect.getOwnPropertyDescriptor(target, key);
          return descriptor && !descriptor.configurable;
        });
      },
      getPrototypeOf() {
        return callable ? Function.prototype : Object.prototype;
      },
      apply(_, thisArg, args) {
        spend();
        if (log && quiet === 0) log(`call ${path}(${args.map(describe).join(", ")}) this=${describe(thisArg)}`);
        return make(`${path}()`, false, depth + 1);
      },
      construct(_, args) {
        spend();
        if (log && quiet === 0) log(`new ${path}(${args.map(describe).join(", ")})`);
        return make(`new ${path}()`, false, depth + 1);
      }
    });
    cache.set(key, proxy);
    return proxy;
  }

  // A property read: reactive (reads `tick`), then the stub at that path.
  function get(path, depth) {
    if (readTick) readTick(true);
    return make(path, true, depth);
  }

  return {
    global: name => make(name, true),
    module: (specifier, name) => make(`${specifier}#${name}`, true),
    props: name => make(`${name}.props`, true)
  };
}

// `value` as plain data (`describe` in a fix check): primitives, and plain objects and arrays of
// them up to three levels, each own string key's value (a getter's included) in key order; `undefined`
// when it holds anything else (a function, a stub, a node, a class instance, a symbol key, a cycle
// or more depth), which is then described by its shape.
function plainData(value, depth) {
  if (value === undefined) return "undefined";
  if (value === null) return "null";
  const type = typeof value;
  if (type === "string") return JSON.stringify(value);
  if (type === "number" || type === "boolean" || type === "bigint") return String(value);
  if (type !== "object" || depth > 3) return undefined;
  let stub = false;
  try {
    stub = value.__equivStub === true;
  } catch {
    return undefined;
  }
  if (stub) return undefined;
  if (Array.isArray(value)) {
    if (Object.getPrototypeOf(value) !== Array.prototype || value.length > 64) return undefined;
    const items = [];
    for (let index = 0; index < value.length; index++) {
      const item = plainData(value[index], depth + 1);
      if (item === undefined) return undefined;
      items.push(item);
    }
    return `[${items.join(",")}]`;
  }
  const proto = Object.getPrototypeOf(value);
  if (proto !== Object.prototype && proto !== null) return undefined;
  const keys = Reflect.ownKeys(value);
  if (keys.length > 64 || keys.some(key => typeof key !== "string")) return undefined;
  const fields = [];
  for (const key of keys) {
    const field = plainData(value[key], depth + 1);
    if (field === undefined) return undefined;
    fields.push(`${JSON.stringify(key)}:${field}`);
  }
  return `{${fields.join(",")}}`;
}

// A value as the log shows it: no getters run, no signals read.
function describeValue(value) {
  if (value === undefined) return "undefined";
  if (value === null) return "null";
  if (value === globalThis) return "globalThis";
  const type = typeof value;
  if (type === "string") return JSON.stringify(value.length > 40 ? value.slice(0, 40) + "…" : value);
  if (type === "number" || type === "boolean" || type === "bigint") return String(value);
  if (type === "symbol") return value.toString();
  try {
    if (value.__equivStub) return `stub:${value.__equivPath}`;
  } catch {}
  if (type === "function") return `fn:${value.name || "anonymous"}`;
  if (typeof value.nodeType === "number") {
    if (value.nodeType === 1) return `<${value.nodeName.toLowerCase()}>`;
    if (value.nodeType === 3) return `#text`;
    if (value.nodeType === 9) return `#document`;
    return `#node${value.nodeType}`;
  }
  if (typeof Event !== "undefined" && value instanceof Event) return `Event:${value.type}`;
  if (Array.isArray(value)) return `array(${value.length})`;
  try {
    const keys = Reflect.ownKeys(value).filter(k => typeof k === "string");
    return `{${keys.slice(0, 8).join(",")}${keys.length > 8 ? ",…" : ""}}`;
  } catch {
    return "object";
  }
}

module.exports = { createStubs, describeValue };

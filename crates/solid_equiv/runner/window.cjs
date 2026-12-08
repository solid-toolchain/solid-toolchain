"use strict";
// The worker reuses its jsdom window and executes compiled modules in Node's realm.
// The shared objects' own descriptors are saved once per window and put back after each run,
// so a run can patch built-ins while it executes without passing those changes to the next
// side or case. What is no property (the window's document, URL, listeners) retires the
// window instead, and a real timer still pending when its run ends is cancelled.

const { requireFromCompiler } = require("./paths.cjs");
const { JSDOM, VirtualConsole } = requireFromCompiler("jsdom");
const { implForWrapper } = requireFromCompiler("jsdom/lib/jsdom/living/generated/utils.js");

// Cleanup must work even when the run replaced these methods.
const globals = globalThis;
const { getOwnPropertyDescriptor, getOwnPropertyDescriptors, getPrototypeOf, hasOwn, is, isExtensible } = Object;
const { apply, defineProperty, deleteProperty, ownKeys, setPrototypeOf } = Reflect;
const has = Function.prototype.call.bind(Set.prototype.has);

const overrides = [
  "Node", "Element", "HTMLElement", "SVGElement", "Event", "MouseEvent", "KeyboardEvent",
  "CustomEvent", "DocumentFragment", "Text", "Comment", "MutationObserver", "navigator",
  "location", "history", "getComputedStyle", "window"
];
// The namespace objects among the globals (constructors and their prototypes are found by
// walking the globals: every interface jsdom installs, every JS built-in).
const namespaces = ["JSON", "Math", "Reflect", "Intl", "Atomics", "Proxy", "Iterator", "console", "CSS", "WebAssembly"];

// The intrinsics no global names: the iterator, generator and typed array prototypes.
function intrinsics() {
  const arrayIterator = getPrototypeOf([][Symbol.iterator]());
  const generator = getPrototypeOf(function* () {});
  const asyncGenerator = getPrototypeOf(async function* () {});
  const typedArray = getPrototypeOf(Uint8Array);
  return [
    arrayIterator, getPrototypeOf(arrayIterator), getPrototypeOf(new Map().entries()),
    getPrototypeOf(new Set().values()), getPrototypeOf(""[Symbol.iterator]()),
    getPrototypeOf("".matchAll(/./g)), generator, generator.prototype, generator.constructor,
    asyncGenerator, asyncGenerator.prototype, getPrototypeOf(asyncGenerator.prototype),
    asyncGenerator.constructor, getPrototypeOf(async function () {}).constructor,
    getPrototypeOf(async function () {}), typedArray, typedArray.prototype
  ];
}

// A new window fires `readystatechange` and `load` on its own after a turn of the event loop
// (`load` after `readyState` is already "complete"): no run may see them, as the run before it,
// on a loaded window, did not. `loading` settles once the window fired `load`.
let loading = null;
let dom = null;
let pristineHtml = null;

function createWindow() {
  dom = new JSDOM("<!doctype html><html><head></head><body></body></html>", {
    url: "http://localhost/",
    pretendToBeVisual: true,
    virtualConsole: new VirtualConsole()
  });
  pristineHtml = dom.serialize();
  const created = dom.window;
  loading = new Promise(resolve => created.addEventListener("load", resolve, { once: true }));
  return created;
}

// What a run can leave in the window that is no property of a shared object: the window's own
// document (modules get a fresh one, `host.cjs`, but `window.document` is the window's), its
// URL and history, cookies, name, focus and selection, and the listeners and observers on the
// window, its document and the nodes it starts with (a node the run added changes the HTML).
// Checked once the shared objects are restored; such a run retires the window.
function touched() {
  const document = window.document;
  if (dom.serialize() !== pristineHtml) return true;
  if (window.location.href !== "http://localhost/" || window.history.length !== 1 || window.history.state !== null) return true;
  if (document.cookie !== "" || window.name !== "") return true;
  if (document.activeElement !== document.body || window.getSelection().rangeCount !== 0) return true;
  for (const node of [window, document, document.documentElement, document.head, document.body]) {
    const impl = implForWrapper(node);
    for (const type in impl._eventListeners) if (impl._eventListeners[type].length > 0) return true;
    if (impl._registeredObserverList?.length > 0) return true;
  }
  return false;
}

let window = createWindow();
// Match the jsdom globals installed by the worker, including the explicit overrides
// for Node's versions. Rebind the same names when we replace the window.
const bindings = new Set([
  ...Object.getOwnPropertyNames(window).filter(key => !(key in globals) && !key.startsWith("_")),
  ...overrides
]);

function installGlobals() {
  for (const key of bindings) {
    try {
      globals[key] = window[key];
    } catch {}
  }
  // Use the current window's storage in place of Node's experimental Web Storage.
  for (const key of ["localStorage", "sessionStorage"]) {
    defineProperty(globals, key, { value: window[key], configurable: true, writable: true });
  }

  // Object.prototype comes first so cleanup can interpret descriptors even if it was patched.
  const targets = new Set([Object.prototype, globals, window, window.document, window.customElements, globals.console, window.console]);
  const add = value => {
    if ((typeof value === "object" && value !== null) || typeof value === "function") targets.add(value);
  };
  for (const host of [globals, window]) {
    for (const name of namespaces) add(host[name]);
    // Every constructor and function the globals hold (data properties only: reading an
    // accessor could run Node's lazy loaders), with its prototype.
    const keys = ownKeys(host);
    for (let k = 0; k < keys.length; k++) {
      const descriptor = getOwnPropertyDescriptor(host, keys[k]);
      const value = descriptor && descriptor.value;
      if (typeof value !== "function") continue;
      targets.add(value);
      const prototype = getOwnPropertyDescriptor(value, "prototype");
      if (prototype) add(prototype.value);
    }
  }
  for (const value of intrinsics()) add(value);
  return [...targets];
}

let targets = installGlobals();
// Reading Node's lazy global descriptors can install permanent internal properties
// (for example undici's dispatcher). Initialize them before the snapshot.
getOwnPropertyDescriptors(globals);

// The shared objects as no run has changed them, taken once per window: every run starts from
// this state (the previous run's restore put it back), so one snapshot serves them all.
function snapshot() {
  return targets.map(target => {
    const keys = ownKeys(target);
    return {
      target,
      keys,
      members: new Set(keys),
      descriptors: keys.map(key => getOwnPropertyDescriptor(target, key)),
      prototype: getPrototypeOf(target),
      extensible: isExtensible(target)
    };
  });
}

function sameDescriptor(before, after) {
  if (!after || before.configurable !== after.configurable || before.enumerable !== after.enumerable) return false;
  const data = hasOwn(before, "value");
  return data === hasOwn(after, "value") && (data
    ? before.writable === after.writable && is(before.value, after.value)
    : before.get === after.get && before.set === after.set);
}

class RestoreError extends Error {}

function restore(snapshots) {
  let failed = false;
  // Use indexed loops here. Array's iterator may itself have been patched.
  for (let i = 0; i < snapshots.length; i++) {
    const { target, keys, members, descriptors, prototype, extensible } = snapshots[i];
    if (getPrototypeOf(target) !== prototype && !setPrototypeOf(target, prototype)) failed = true;
    if (isExtensible(target) !== extensible) failed = true;
    const currentKeys = ownKeys(target);
    let keysChanged = keys.length !== currentKeys.length;
    for (let k = 0; k < keys.length; k++) {
      const key = keys[k];
      if (currentKeys[k] !== key) keysChanged = true;
      const descriptor = descriptors[k];
      if (sameDescriptor(descriptor, getOwnPropertyDescriptor(target, key))) continue;
      if (!defineProperty(target, key, { __proto__: null, ...descriptor })) failed = true;
    }
    // Most objects keep their shape. Check membership only when the keys differ.
    if (keysChanged) {
      for (let k = 0; k < currentKeys.length; k++) {
        const key = currentKeys[k];
        if (!has(members, key) && !deleteProperty(target, key)) failed = true;
      }
    }
  }
  // Freezing a shared object or adding a non-configurable property needs a new Node
  // worker. Report the run as a crash and let the pool replace this worker.
  if (failed) throw new RestoreError("solid-equiv: could not restore shared host objects after a run");
}

let pristine = snapshot();

// The timers a run reaches for real: modules get virtual ones as parameters (host.cjs), but
// `window.setTimeout` and `globalThis.setTimeout` are the window's and Node's. One left pending
// would fire in a later run (on one side only, at a time that depends on scheduling): each
// such timer is cancelled when its run ends. Each original keeps one stand-in (a proxy, so it
// still reads as native code), shared by every global that held it.
const realTimers = [
  ["setTimeout", "clearTimeout"], ["setInterval", "clearInterval"], ["setImmediate", "clearImmediate"],
  ["requestAnimationFrame", "cancelAnimationFrame"]
];

function trackTimers() {
  const pending = { __proto__: null };
  let count = 0;
  const standIns = new Map();
  for (const host of [globals, window]) {
    for (let i = 0; i < realTimers.length; i++) {
      const descriptor = getOwnPropertyDescriptor(host, realTimers[i][0]);
      const cancel = getOwnPropertyDescriptor(host, realTimers[i][1]);
      if (!descriptor || typeof descriptor.value !== "function" || !cancel || typeof cancel.value !== "function") continue;
      const original = descriptor.value;
      let standIn = standIns.get(original);
      if (!standIn) {
        standIn = new Proxy(original, {
          __proto__: null,
          apply(target, self, args) {
            const handle = apply(target, self, args);
            pending[count++] = { __proto__: null, cancel: cancel.value, host, handle };
            return handle;
          }
        });
        standIns.set(original, standIn);
      }
      defineProperty(host, realTimers[i][0], { __proto__: null, ...descriptor, value: standIn });
    }
  }
  return () => {
    for (let i = 0; i < count; i++) {
      try {
        apply(pending[i].cancel, pending[i].host, [pending[i].handle]);
      } catch {}
    }
  };
}

async function withRunWindow(run) {
  await loading;
  const saved = pristine;
  const cancelTimers = trackTimers();
  const registry = window.customElements;
  const proto = window.CustomElementRegistry.prototype;
  const originalDefine = proto.define;
  let registered = false;
  try {
    proto.define = function define(name, constructor) {
      const result = apply(originalDefine, this, arguments);
      if (this === registry) registered = true;
      return result;
    };
    return await run(window);
  } finally {
    cancelTimers();
    restore(saved);
    let retire = registered;
    if (!retire) {
      try {
        retire = touched();
      } catch {
        retire = true;
      }
    }
    if (retire) {
      // Definitions and the window's own state survive descriptor restoration. Retire the
      // window before the next run.
      window.close();
      window = createWindow();
      targets = installGlobals();
      pristine = snapshot();
    }
  }
}

module.exports = { RestoreError, withRunWindow };

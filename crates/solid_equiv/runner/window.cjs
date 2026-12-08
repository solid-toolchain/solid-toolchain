"use strict";
// The worker reuses its jsdom window and executes compiled modules in Node's realm.
// Save the shared objects' own descriptors before each run so it can patch built-ins
// while it executes without passing those changes to the next side or case.

const { requireFromCompiler } = require("./paths.cjs");
const { JSDOM, VirtualConsole } = requireFromCompiler("jsdom");

// Cleanup must work even when the run replaced these methods.
const globals = globalThis;
const { getOwnPropertyDescriptor, getOwnPropertyDescriptors, getPrototypeOf, hasOwn, is, isExtensible } = Object;
const { apply, defineProperty, deleteProperty, ownKeys, setPrototypeOf } = Reflect;
const includes = Function.prototype.call.bind(Array.prototype.includes);

const overrides = [
  "Node", "Element", "HTMLElement", "SVGElement", "Event", "MouseEvent", "KeyboardEvent",
  "CustomEvent", "DocumentFragment", "Text", "Comment", "MutationObserver", "navigator",
  "location", "history", "getComputedStyle", "window"
];
const builtins = [
  "Window", "Element", "HTMLElement", "Node", "Document", "EventTarget", "CharacterData", "Text",
  "SVGElement", "DocumentFragment", "Comment", "Event", "MouseEvent", "KeyboardEvent",
  "CustomEvent", "MutationObserver", "CSSStyleDeclaration", "CustomElementRegistry",
  "Array", "Object", "Function", "Promise", "String", "Number", "Boolean", "Map", "Set",
  "WeakMap", "WeakSet", "Symbol", "Date", "RegExp", "Error", "JSON", "Math", "Reflect"
];

function createWindow() {
  return new JSDOM("<!doctype html><html><head></head><body></body></html>", {
    url: "http://localhost/",
    pretendToBeVisual: true,
    virtualConsole: new VirtualConsole()
  }).window;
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
  for (const host of [globals, window]) {
    for (const name of builtins) {
      const target = host[name];
      if (target === undefined) continue;
      targets.add(target);
      if (target.prototype) targets.add(target.prototype);
    }
  }
  return [...targets];
}

let targets = installGlobals();
// Reading Node's lazy global descriptors can install permanent internal properties
// (for example undici's dispatcher). Initialize them before the first run's snapshot.
getOwnPropertyDescriptors(globals);

function snapshot() {
  return targets.map(target => {
    const keys = ownKeys(target);
    return {
      target,
      keys,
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
    const { target, keys, descriptors, prototype, extensible } = snapshots[i];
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
        if (!includes(keys, key) && !deleteProperty(target, key)) failed = true;
      }
    }
  }
  // Freezing a shared object or adding a non-configurable property needs a new Node
  // worker. Report the run as a crash and let the pool replace this worker.
  if (failed) throw new RestoreError("solid-equiv: could not restore shared host objects after a run");
}

async function withRunWindow(run) {
  const saved = snapshot();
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
    restore(saved);
    if (registered) {
      // Definitions survive descriptor restoration. Retire the window before the next run.
      window.close();
      window = createWindow();
      targets = installGlobals();
    }
  }
}

module.exports = { RestoreError, withRunWindow };

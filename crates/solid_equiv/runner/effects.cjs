// The effects oracle's runtime probes (`tests/effects.rs`, `solid_semantic::effects`): each
// case runs in a fresh realm (`node:vm`) whose built-ins are made hostile, with every hook that
// could see user code recording its name while the probe runs. A case the oracle calls pure
// must record nothing and complete; a case it says runs code shows the kind is real.
//
// Input (stdin): a JSON array of `{ setup, body, script, suspends }`. `body` runs as the body
// of `async function probe(a, b, o, p, f, g, arr, H, k)` called with the realm's values of
// those names, or, with `script`, as a classic script. Output (stdout, last line): one
// `{ fired: [...], threw: string | null, done: bool }` per case.
"use strict";
const vm = require("node:vm");

const PRELUDE = String.raw`
var armed = false;
var TRAPS = ["get", "set", "has", "deleteProperty", "ownKeys", "getOwnPropertyDescriptor",
  "defineProperty", "getPrototypeOf", "setPrototypeOf", "apply", "construct", "isExtensible",
  "preventExtensions"];
function trap(tag, target) {
  var handler = {};
  TRAPS.forEach(function (name) {
    handler[name] = function () { fire(tag + ":" + name); return Reflect[name].apply(null, arguments); };
  });
  return new Proxy(target || function () {}, handler);
}
function hostile(tag) {
  var o = {};
  [Symbol.toPrimitive, "valueOf", "toString", "then", "k", Symbol.iterator, Symbol.hasInstance]
    .forEach(function (key) {
      Object.defineProperty(o, key, {
        get: function () { fire(tag + ":get:" + String(key)); return function () { fire(tag + ":call:" + String(key)); return 1; }; },
        set: function () { fire(tag + ":set:" + String(key)); },
        configurable: true,
      });
    });
  return o;
}
// Every built-in prototype's keys the core's constructs could reach: an accessor that records,
// and keeps the original value.
var KEYS = ["0", "1", "2", "a", "b", "k", "m", "g", "s", "then", "constructor", "lastIndex",
  "prototype", "name", "length", "toString", "valueOf", "__proto__", Symbol.toPrimitive,
  Symbol.iterator];
[Object.prototype, Array.prototype, Function.prototype, Number.prototype, String.prototype,
 Boolean.prototype, BigInt.prototype, Symbol.prototype, Promise.prototype, RegExp.prototype]
  .forEach(function (proto, index) {
    KEYS.forEach(function (key) {
      var own = Object.getOwnPropertyDescriptor(proto, key);
      if (own && !own.configurable) return;
      var value = own ? ("value" in own ? own.value : undefined) : undefined;
      var getter = own && own.get, setter = own && own.set;
      var tag = "proto" + index + ":" + String(key);
      Object.defineProperty(proto, key, {
        get: function () { fire(tag + ":get"); return getter ? getter.call(this) : value; },
        set: function (v) { fire(tag + ":set"); if (setter) setter.call(this, v); else value = v; },
        configurable: true,
      });
    });
  });
// The global's built-ins a pure construct must not use.
var RealPromise = Promise;
globalThis.Promise = function HookedPromise() { fire("global:Promise"); return Reflect.construct(RealPromise, arguments); };
var a = trap("a", {}), b = trap("b", {}), o = hostile("o"), p = trap("p", {});
var f = function () { fire("f"); }, g = function () { fire("g"); return 1; };
var arr = [1, 2], H = hostile("H"), k = hostile("k");
`;

/// Lets the realm's jobs and timers run: a probe that awaits settles within a few turns.
function turns(count) {
  return new Promise((resolve) => {
    const step = (left) => (left === 0 ? resolve() : setImmediate(() => step(left - 1)));
    step(count);
  });
}

/// A script's directive prologue (`'use strict';`), which must stay first to be one: string
/// literal statements, each ended by `;`, a line break (ASI) or the end, with comments and
/// white space around them. (A directive followed on its next line by a token that continues
/// the expression, `'use strict'\n(x)`, is not one; no probe writes that.)
function prologue(body) {
  return /^(?:(?:\s|\/\/[^\n]*|\/\*[\s\S]*?\*\/)*(?:'[^'\\\n]*'|"[^"\\\n]*")(?:[ \t]|\/\*[^\n]*?\*\/)*(?:\/\/[^\n]*)?(?:;|\n|$))*/.exec(body)[0];
}

async function runCase(input) {
  // The log is the main realm's: the realm's own arrays have hooked indices.
  const log = [];
  const context = vm.createContext({});
  context.fire = (tag) => {
    if (context.armed) log.push(String(tag));
  };
  vm.runInContext(PRELUDE, context);
  if (input.setup) vm.runInContext(input.setup, context);
  const params = "a, b, o, p, f, g, arr, H, k";
  // The probe records its own end: nothing outside it touches the realm's promises (their
  // \`then\` and \`constructor\` are hooked). A script's body is the script itself (its
  // functions top-level, not in a block); a throw out of it is caught below.
  const code = input.script
    ? `${prologue(input.body)}\narmed = true; ${input.body.slice(prologue(input.body).length)}\n; armed = false; __done = true;`
    : `(async function probe(${params}) { try { ${input.body}\n } catch (e) { armed = false; __threw = e; return; } armed = false; __done = true; })(${params}); undefined`;
  context.__done = false;
  context.__threw = undefined;
  if (!input.script) context.armed = true;
  try {
    vm.runInContext(code, context, {
      importModuleDynamically: () => {
        throw new Error("no module loads here");
      },
    });
  } catch (error) {
    context.armed = false;
    context.__threw = error;
  }
  await turns(20);
  context.armed = false;
  const threw = context.__threw;
  return {
    fired: log,
    threw: threw === undefined ? null : String(threw && threw.message),
    done: context.__done === true,
  };
}

// A probe's own rejection is its answer, recorded inside it.
process.on("unhandledRejection", () => {});

let input = "";
process.stdin.on("data", (chunk) => { input += chunk; });
process.stdin.on("end", async () => {
  const out = [];
  for (const one of JSON.parse(input)) out.push(await runCase(one));
  process.stdout.write(JSON.stringify(out) + "\n");
});

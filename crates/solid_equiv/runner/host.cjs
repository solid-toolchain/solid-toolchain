"use strict";
// One run's deterministic host: virtual timers, a seeded `Math.random`, a fixed clock and a fresh
// `document`. Compiled modules and the runtime bundle receive these as parameters (shadowing the
// real globals), so nothing a run observes depends on wall-clock time or scheduling.
//
// Timers never fire on their own. `settle()` drains microtasks (real `setImmediate` turns, which
// only the harness uses), then fires the earliest virtual timer (by due time, then creation
// order), and repeats until nothing is pending or a budget is spent: the same sequence for every
// run of the same code.

const realSetImmediate = setImmediate;
const START = Date.UTC(2026, 0, 1);

function seededRandom(seed) {
  let state = seed >>> 0 || 1;
  return () => {
    // xorshift32
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return (state >>> 0) / 4294967296;
  };
}

function createHost(window) {
  let now = 0;
  let sequence = 0;
  const timers = new Map();
  const schedule = (fn, delay, args, repeat) => {
    const id = ++sequence;
    const ms = Math.max(0, Number(delay) || 0);
    timers.set(id, { id, fn, args, due: now + ms, ms, repeat });
    return id;
  };
  const clear = id => {
    timers.delete(id);
  };
  const random = seededRandom(0x5eed);
  const FakeMath = Object.create(Math);
  FakeMath.random = random;
  const RealDate = Date;
  class FakeDate extends RealDate {
    constructor(...args) {
      if (args.length === 0) super(START + now);
      else super(...args);
    }
    static now() {
      return START + now;
    }
  }
  const document = window.document.implementation.createHTMLDocument("equiv");
  const host = {
    setTimeout: (fn, delay, ...args) => schedule(fn, delay, args, false),
    clearTimeout: clear,
    setInterval: (fn, delay, ...args) => schedule(fn, delay, args, true),
    clearInterval: clear,
    setImmediate: (fn, ...args) => schedule(fn, 0, args, false),
    clearImmediate: clear,
    requestAnimationFrame: fn => schedule(() => fn(START + now), 16, [], false),
    cancelAnimationFrame: clear,
    Math: FakeMath,
    Date: FakeDate,
    document,
    performance: { now: () => now, mark() {}, measure() {}, timeOrigin: START },
    pending: () => timers.size
  };

  const turn = () => new Promise(resolve => realSetImmediate(resolve));

  // Fires the earliest timer; false when none is pending.
  const fireNext = () => {
    let next = null;
    for (const timer of timers.values()) {
      if (!next || timer.due < next.due || (timer.due === next.due && timer.id < next.id)) next = timer;
    }
    if (!next) return false;
    now = Math.max(now, next.due);
    if (next.repeat) next.due = now + Math.max(1, next.ms);
    else timers.delete(next.id);
    if (typeof next.fn === "function") next.fn(...next.args);
    return true;
  };

  // Drains microtasks and timers until quiet, or until `until()` holds (a test's promise
  // settled). Returns false when the budget ran out (an interval that never stops, a promise
  // nothing will resolve).
  host.settle = async (until = () => false, budget = 200) => {
    for (let i = 0; i < budget; i++) {
      for (let k = 0; k < 4; k++) await turn();
      if (until()) return true;
      if (!fireNext()) {
        for (let k = 0; k < 4; k++) await turn();
        if (until() || timers.size === 0) return until() || true;
      }
    }
    return until();
  };
  return host;
}

module.exports = { createHost };

"use strict";
// Enough of `vitest` to run Solid's runtime specs (conformance/solid/packages/web/test) as
// scripted scenarios: `describe`/`test`/`it` (with `.each`, `.skip`, `.only`, `.todo`,
// `.concurrent`, `.sequential`), the hooks, `expect` and `vi`.
//
// `expect` does not judge: every matcher call logs what it received (`expect <matcher> <actual>
// <expected>`) and whether it held, so two builds compare by the values their code produced. A
// failed matcher throws, as in vitest, so a test stops where it would. `vi` drives the run's
// virtual timers (they are always fake: `useFakeTimers`/`useRealTimers` change nothing).

const { serializeValue, normalizeMessage } = require("./serialize.cjs");

function vitestShim(run) {
  const log = text => run.log("expect", text);
  const root = { name: "", tests: [], children: [], beforeEach: [], afterEach: [], beforeAll: [], afterAll: [], parent: null };
  let current = root;

  const define = (name, fn, flags = {}) => {
    current.tests.push({ name: String(name), fn, suite: current, ...flags });
  };
  const each = register => table => (name, fn) => {
    table.forEach((row, index) => {
      const args = Array.isArray(row) ? row : [row];
      let title = String(name).replace(/%[sdifjo#%]/g, token =>
        token === "%#" ? String(index) : token === "%%" ? "%" : String(args.shift?.() ?? "")
      );
      if (row && typeof row === "object" && !Array.isArray(row)) {
        title = title.replace(/\$([A-Za-z_]\w*)/g, (_, key) => String(row[key]));
      }
      register(title, () => fn(...(Array.isArray(row) ? row : [row])));
    });
  };
  const testFn = (name, fn) => define(name, fn);
  Object.assign(testFn, {
    skip: (name, fn) => define(name, fn, { skip: true }),
    todo: name => define(name, null, { skip: true }),
    only: (name, fn) => define(name, fn),
    concurrent: (name, fn) => define(name, fn),
    sequential: (name, fn) => define(name, fn),
    fails: (name, fn) => define(name, fn, { fails: true }),
    skipIf: condition => (condition ? (name, fn) => define(name, fn, { skip: true }) : testFn),
    runIf: condition => (condition ? testFn : (name, fn) => define(name, fn, { skip: true })),
    each: each((name, fn) => define(name, fn))
  });
  for (const key of ["skip", "only", "concurrent", "sequential"]) testFn[key].each = testFn.each;

  const describe = (name, fn) => {
    const suite = { name: String(name), tests: [], children: [], beforeEach: [], afterEach: [], beforeAll: [], afterAll: [], parent: current };
    current.children.push(suite);
    current.tests.push({ suite: suite, isSuite: true });
    const saved = current;
    current = suite;
    try {
      const result = fn?.();
      if (result && typeof result.then === "function") run.log("error", `async describe ${name}`);
    } catch (error) {
      run.error(`describe ${name}`, error);
    } finally {
      current = saved;
    }
  };
  Object.assign(describe, {
    skip: (name, fn) => describe(name, fn),
    only: describe,
    concurrent: describe,
    sequential: describe,
    todo: () => {},
    skipIf: () => describe,
    runIf: () => describe,
    each: each(describe)
  });

  // Mock functions.
  const mocks = [];
  const fnMock = implementation => {
    let impl = implementation;
    let once = [];
    const mock = function (...args) {
      mock.mock.calls.push(args);
      mock.mock.contexts.push(this);
      const next = once.length ? once.shift() : impl;
      try {
        const value = next ? next.apply(this, args) : undefined;
        mock.mock.results.push({ type: "return", value });
        return value;
      } catch (error) {
        mock.mock.results.push({ type: "throw", value: error });
        throw error;
      }
    };
    mock.mock = { calls: [], results: [], contexts: [] };
    mock._isMockFunction = true;
    mock.mockImplementation = f => ((impl = f), mock);
    mock.mockImplementationOnce = f => (once.push(f), mock);
    mock.mockReturnValue = v => ((impl = () => v), mock);
    mock.mockReturnValueOnce = v => (once.push(() => v), mock);
    mock.mockResolvedValue = v => ((impl = () => Promise.resolve(v)), mock);
    mock.mockRejectedValue = v => ((impl = () => Promise.reject(v)), mock);
    mock.mockClear = () => ((mock.mock.calls = []), (mock.mock.results = []), (mock.mock.contexts = []), mock);
    mock.mockReset = () => (mock.mockClear(), (impl = undefined), (once = []), mock);
    mock.mockRestore = () => mock.mockReset();
    mock.getMockName = () => "vi.fn()";
    mocks.push(mock);
    return mock;
  };
  const vi = {
    fn: fnMock,
    spyOn(object, key) {
      const original = object[key];
      const spy = fnMock(typeof original === "function" ? original : undefined);
      spy.mockRestore = () => {
        object[key] = original;
        return spy;
      };
      object[key] = spy;
      return spy;
    },
    useFakeTimers: () => vi,
    useRealTimers: () => vi,
    advanceTimersByTime: async () => {
      await run.host.settle();
      return vi;
    },
    advanceTimersByTimeAsync: async () => {
      await run.host.settle();
      return vi;
    },
    runAllTimers: async () => (await run.host.settle(), vi),
    runAllTimersAsync: async () => (await run.host.settle(), vi),
    runOnlyPendingTimers: async () => (await run.host.settle(), vi),
    runAllTicks: () => vi,
    clearAllMocks: () => (mocks.forEach(m => m.mockClear()), vi),
    resetAllMocks: () => (mocks.forEach(m => m.mockReset()), vi),
    restoreAllMocks: () => (mocks.forEach(m => m.mockRestore()), vi),
    stubGlobal: (name, value) => ((globalThis[name] = value), vi),
    unstubAllGlobals: () => vi,
    waitFor: async callback => {
      let lastError;
      for (let i = 0; i < 50; i++) {
        try {
          return await callback();
        } catch (error) {
          lastError = error;
          await run.host.settle(() => false, 5);
        }
      }
      throw lastError;
    },
    mock: () => {},
    doMock: () => {},
    unmock: () => {},
    hoisted: factory => factory(),
    isMockFunction: value => !!value?._isMockFunction
  };

  const expect = (actual, message) => matchers(actual, { not: false, mode: null });
  expect.assertions = () => {};
  expect.hasAssertions = () => {};
  expect.soft = expect;
  expect.any = type => ({ asymmetric: true, test: value => value != null && (Object(value) instanceof type || value.constructor === type), toString: () => `any(${type?.name})` });
  expect.anything = () => ({ asymmetric: true, test: value => value != null, toString: () => "anything" });
  expect.stringContaining = text => ({ asymmetric: true, test: value => typeof value === "string" && value.includes(text), toString: () => `stringContaining(${text})` });
  expect.stringMatching = pattern => ({ asymmetric: true, test: value => typeof value === "string" && new RegExp(pattern).test(value), toString: () => `stringMatching(${pattern})` });
  expect.arrayContaining = items => ({ asymmetric: true, test: value => Array.isArray(value) && items.every(item => value.some(v => equals(v, item))), toString: () => "arrayContaining" });
  expect.objectContaining = shape => ({ asymmetric: true, test: value => value != null && Object.keys(shape).every(key => equals(value[key], shape[key])), toString: () => "objectContaining" });
  expect.extend = () => {};
  expect.poll = (fn) => matchers(fn(), { not: false, mode: null });

  function matchers(actual, state) {
    return new Proxy(
      {},
      {
        get(_, name) {
          if (typeof name === "symbol") return undefined;
          if (name === "not") return matchers(actual, { ...state, not: !state.not });
          if (name === "resolves" || name === "rejects") return matchers(actual, { ...state, mode: name });
          return (...expected) => check(String(name), actual, expected, state);
        }
      }
    );
  }

  function check(name, actual, expected, state) {
    const settle = value => {
      const result = judge(name, value, expected);
      const held = state.not ? !result.pass : result.pass;
      log(`${state.not ? "not." : ""}${state.mode ? state.mode + "." : ""}${name} ${result.shown} ${expected.map(e => show(e)).join(", ")} ${held ? "held" : "FAILED"}`);
      if (!held) throw new Error(`expect ${name} failed`);
    };
    if (state.mode) {
      return Promise.resolve(actual).then(
        value => (state.mode === "resolves" ? settle(value) : (log(`rejects.${name} resolved ${show(value)}`), Promise.reject(new Error("expected a rejection")))),
        error => (state.mode === "rejects" ? settle(error) : (log(`resolves.${name} rejected ${show(error)}`), Promise.reject(error)))
      );
    }
    return settle(actual);
  }

  const show = value => (value && value.asymmetric ? value.toString() : serializeValue(value));

  function judge(name, actual, expected) {
    const [e] = expected;
    switch (name) {
      case "toBe":
        return { pass: Object.is(actual, e), shown: show(actual) };
      case "toEqual":
      case "toStrictEqual":
      case "toMatchObject":
        return { pass: name === "toMatchObject" ? matchesObject(actual, e) : equals(actual, e), shown: show(actual) };
      case "toBeTruthy":
        return { pass: !!actual, shown: show(actual) };
      case "toBeFalsy":
        return { pass: !actual, shown: show(actual) };
      case "toBeNull":
        return { pass: actual === null, shown: show(actual) };
      case "toBeUndefined":
        return { pass: actual === undefined, shown: show(actual) };
      case "toBeDefined":
        return { pass: actual !== undefined, shown: show(actual) };
      case "toBeNaN":
        return { pass: Number.isNaN(actual), shown: show(actual) };
      case "toBeInstanceOf":
        return { pass: actual instanceof e, shown: show(actual) };
      case "toBeTypeOf":
        return { pass: typeof actual === e, shown: typeof actual };
      case "toBeGreaterThan":
        return { pass: actual > e, shown: show(actual) };
      case "toBeGreaterThanOrEqual":
        return { pass: actual >= e, shown: show(actual) };
      case "toBeLessThan":
        return { pass: actual < e, shown: show(actual) };
      case "toBeLessThanOrEqual":
        return { pass: actual <= e, shown: show(actual) };
      case "toBeCloseTo":
        return { pass: Math.abs(actual - e) < Math.pow(10, -(expected[1] ?? 2)) / 2, shown: show(actual) };
      case "toContain":
      case "toContainEqual":
        return {
          pass: typeof actual === "string" ? actual.includes(e) : actual != null && [...actual].some(v => (name === "toContain" ? Object.is(v, e) : equals(v, e))),
          shown: show(actual)
        };
      case "toHaveLength":
        return { pass: actual != null && actual.length === e, shown: String(actual?.length) };
      case "toHaveProperty": {
        const path = Array.isArray(e) ? e : String(e).split(".");
        let value = actual;
        let has = true;
        for (const key of path) {
          if (value == null || !(key in Object(value))) {
            has = false;
            break;
          }
          value = value[key];
        }
        return { pass: has && (expected.length < 2 || equals(value, expected[1])), shown: show(has ? value : undefined) };
      }
      case "toMatch":
        return { pass: typeof actual === "string" && (typeof e === "string" ? actual.includes(e) : e.test(actual)), shown: show(actual) };
      case "toThrow":
      case "toThrowError": {
        let thrown = null;
        let threw = false;
        if (typeof actual === "function") {
          try {
            actual();
          } catch (error) {
            threw = true;
            thrown = error;
          }
        } else {
          threw = actual != null;
          thrown = actual;
        }
        const message = thrown && typeof thrown === "object" ? String(thrown.message) : String(thrown);
        let pass = threw;
        if (threw && e !== undefined) {
          if (typeof e === "string") pass = message.includes(e);
          else if (e instanceof RegExp) pass = e.test(message);
          else if (typeof e === "function") pass = thrown instanceof e;
          else if (e && typeof e === "object" && "message" in e) pass = message === e.message;
        }
        return { pass, shown: threw ? `threw ${JSON.stringify(normalizeMessage(message))}` : "no throw" };
      }
      case "toHaveBeenCalled":
        return { pass: !!actual?.mock?.calls.length, shown: `calls=${actual?.mock?.calls.length}` };
      case "toHaveBeenCalledTimes":
        return { pass: actual?.mock?.calls.length === e, shown: `calls=${actual?.mock?.calls.length}` };
      case "toHaveBeenCalledWith":
      case "toHaveBeenLastCalledWith":
      case "toHaveBeenNthCalledWith": {
        const calls = actual?.mock?.calls ?? [];
        const pick =
          name === "toHaveBeenCalledWith"
            ? calls
            : name === "toHaveBeenLastCalledWith"
              ? calls.slice(-1)
              : [calls[e - 1]].filter(Boolean);
        const args = name === "toHaveBeenNthCalledWith" ? expected.slice(1) : expected;
        return { pass: pick.some(call => equals(call, args)), shown: show(calls) };
      }
      case "toHaveReturnedWith":
        return { pass: (actual?.mock?.results ?? []).some(r => equals(r.value, e)), shown: show(actual?.mock?.results?.map(r => r.value)) };
      case "toMatchSnapshot":
      case "toMatchInlineSnapshot":
      case "toMatchFileSnapshot":
        return { pass: true, shown: show(actual) };
      default:
        return { pass: false, shown: `unsupported matcher ${name}: ${show(actual)}` };
    }
  }

  // Set when a test did not finish: its body may still be running, so nothing after it is
  // deterministic; the spec stops there.
  let abandoned = false;

  async function runSuite(suite, chain) {
    if (abandoned || run.full) return;
    const hooks = [...chain, suite];
    for (const fn of suite.beforeAll) await call(`beforeAll ${suite.name}`, fn);
    for (const test of suite.tests) {
      if (abandoned || run.full) return;
      if (test.isSuite) {
        await runSuite(test.suite, hooks);
        continue;
      }
      const name = [...hooks.map(s => s.name).filter(Boolean), test.name].join(" > ");
      if (test.skip || !test.fn) {
        log(`skip ${name}`);
        continue;
      }
      log(`test ${name}`);
      if (process.env.SOLID_EQUIV_TRACE) process.stderr.write(`solid-equiv trace: ${name}\n`);
      let failed = null;
      for (const scope of hooks) for (const fn of scope.beforeEach) failed ??= await call(`beforeEach ${name}`, fn);
      if (!failed) failed = await call(`test ${name}`, test.fn);
      for (const scope of [...hooks].reverse()) for (const fn of scope.afterEach) await call(`afterEach ${name}`, fn);
      log(`${failed ? "failed" : "passed"} ${name}${failed ? `: ${normalizeMessage(failed)}` : ""}`);
      if (failed === "did not finish") {
        abandoned = true;
        log("abandoned: the rest of the spec is not run");
        return;
      }
    }
    for (const fn of suite.afterAll) await call(`afterAll ${suite.name}`, fn);
  }

  // Runs one function to completion (its promise settled, timers run), or reports it stuck.
  async function call(label, fn) {
    let done = false;
    let failure = null;
    try {
      const result = fn.length > 0 ? new Promise((resolve, reject) => {
        const doneCallback = error => (error ? reject(error) : resolve());
        fn(doneCallback);
      }) : fn();
      if (result && typeof result.then === "function") {
        result.then(
          () => (done = true),
          error => {
            done = true;
            failure = error;
          }
        );
        await run.host.settle(() => done || run.full, 400);
        if (!done) return "did not finish";
      }
    } catch (error) {
      failure = error;
    }
    run.flush();
    if (failure) return failure && typeof failure === "object" && "message" in failure ? String(failure.message) : String(failure);
    return null;
  }

  const hook = key => fn => current[key].push(fn);
  const module = {
    describe,
    suite: describe,
    test: testFn,
    it: testFn,
    expect,
    vi,
    vitest: vi,
    beforeEach: hook("beforeEach"),
    afterEach: hook("afterEach"),
    beforeAll: hook("beforeAll"),
    afterAll: hook("afterAll"),
    onTestFinished: () => {},
    assert: Object.assign((value, message) => {
      if (!value) throw new Error(message ?? "assertion failed");
    }, { equal: (a, b) => expect(a).toBe(b), deepEqual: (a, b) => expect(a).toEqual(b), ok: value => expect(value).toBeTruthy() })
  };
  return { module, runAll: () => runSuite(root, []) };
}

function equals(a, b, seen = new Set()) {
  if (b && b.asymmetric) return b.test(a);
  if (Object.is(a, b)) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return false;
  if (seen.has(a)) return true;
  seen.add(a);
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  if (a instanceof Map && b instanceof Map) return a.size === b.size && [...a].every(([k, v]) => equals(v, b.get(k), seen));
  if (a instanceof Set && b instanceof Set) return a.size === b.size && [...a].every(v => b.has(v));
  const keysA = Object.keys(a).filter(k => a[k] !== undefined);
  const keysB = Object.keys(b).filter(k => b[k] !== undefined);
  if (keysA.length !== keysB.length) return false;
  return keysA.every(key => equals(a[key], b[key], seen));
}

function matchesObject(actual, shape) {
  if (shape && shape.asymmetric) return shape.test(actual);
  if (typeof shape !== "object" || shape === null) return Object.is(actual, shape);
  if (actual == null) return false;
  if (Array.isArray(shape)) return Array.isArray(actual) && actual.length === shape.length && shape.every((v, i) => matchesObject(actual[i], v));
  return Object.keys(shape).every(key => matchesObject(actual[key], shape[key]));
}

module.exports = { vitestShim };

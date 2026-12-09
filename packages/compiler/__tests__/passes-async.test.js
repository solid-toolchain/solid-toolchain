// The standalone passes' async forms (`transformLazyAsync`, `transformRefreshAsync`,
// `transformSourceNamesAsync`, `transformDirectivesAsync`) run on the libuv thread pool (native
// async tasks, as `transformAsync`): their results are the sync passes' (same keys, same order,
// same maps), their errors the sync passes', and they settle only after the event loop turns.

const path = require("path");

const compilerDir = path.resolve(__dirname, "..");
const compiler = require(compilerDir);

const RUNTIME = "@solidjs/web/server-functions";
const DIRECTIVES = {
  filename: "/project/src/actions.ts",
  root: "/project",
  mode: "server",
  env: "production",
  directive: "use server",
  register: { kind: "named", name: "registerServerReference", source: RUNTIME },
  create: { kind: "named", name: "createServerReference", source: RUNTIME }
};

const APP = [
  "import { createSignal, createMemo, lazy } from 'solid-js';",
  "const Page = lazy(() => import('./page'));",
  "export function Counter() {",
  "  const [count, setCount] = createSignal(0);",
  "  const double = createMemo(() => count() * 2);",
  "  return <button onClick={() => setCount(count() + 1)}>{double()}<Page /></button>;",
  "}",
  ""
].join("\n");

const SERVER_MODULE = [
  '"use server";',
  "export async function save(data) { return data; }",
  "export const load = async () => 1;",
  "async function hidden() {}",
  "export { hidden as renamed, hidden as again };",
  ""
].join("\n");

const FUNCTION_LEVEL = [
  "export const handlers = {",
  "  save: async (x) => {",
  '    "use server";',
  "    return x;",
  "  }",
  "};",
  ""
].join("\n");

// [pass, code, options] — with and without maps, and inputs the pass leaves alone.
const CASES = [
  ["Lazy", APP, { filename: "/project/src/app.jsx" }],
  ["Lazy", APP, { filename: "/project/src/app.jsx", sourceMap: true }],
  ["Lazy", "export const x = 1;\n", { filename: "/project/src/x.ts", sourceMap: true }],
  ["Lazy", APP, null],
  ["Refresh", APP, { filename: "/project/src/app.jsx", bundler: "vite", jsx: false }],
  [
    "Refresh",
    APP,
    { filename: "/project/src/app.jsx", bundler: "standard", granular: false, sourceMap: true }
  ],
  ["SourceNames", APP, { filename: "/project/src/app.jsx", root: "/project" }],
  ["SourceNames", APP, { filename: "/project/src/app.jsx", root: "/project", sourceMap: true }],
  ["SourceNames", APP, { filename: "/project/src/app.jsx", locations: false, sourceMap: true }],
  ["Directives", SERVER_MODULE, DIRECTIVES],
  ["Directives", SERVER_MODULE, { ...DIRECTIVES, mode: "client", sourceMap: true }],
  ["Directives", FUNCTION_LEVEL, { ...DIRECTIVES, env: "development", sourceMap: true }],
  ["Directives", "export const x = 1;\n", DIRECTIVES]
];

function outcome(run) {
  try {
    return { result: run() };
  } catch (error) {
    return { error };
  }
}

async function asyncOutcome(run) {
  try {
    return { result: await run() };
  } catch (error) {
    return { error };
  }
}

function errorShape(error) {
  return {
    isError: error instanceof Error,
    name: error.name,
    message: error.message,
    code: error.code
  };
}

describe("the passes' async forms", () => {
  it.each(CASES.map((c, i) => [i, ...c]))(
    "case %i: transform%sAsync returns the sync pass's result",
    async (_i, pass, code, options) => {
      const sync = compiler[`transform${pass}`](code, options);
      const result = await compiler[`transform${pass}Async`](code, options);
      expect(result).toEqual(sync);
      // Byte-identical, key order included.
      expect(JSON.stringify(result)).toBe(JSON.stringify(sync));
    }
  );

  it("the cases exercise maps, functions and untouched modules", () => {
    const lazy = compiler.transformLazy(APP, { filename: "/project/src/app.jsx", sourceMap: true });
    expect(lazy.map).toEqual(expect.any(String));
    const server = compiler.transformDirectives(SERVER_MODULE, DIRECTIVES);
    expect(server.valid).toBe(true);
    expect(server.functions.some((fn) => fn.exports.length > 1)).toBe(true);
    expect(compiler.transformDirectives(FUNCTION_LEVEL, DIRECTIVES).functions[0].exports).toEqual(
      []
    );
    expect(compiler.transformDirectives("export const x = 1;\n", DIRECTIVES).valid).toBe(false);
  });

  it("concurrent calls do not interfere", async () => {
    const jobs = Array.from({ length: 48 }, (_, i) => CASES[i % CASES.length]);
    const results = await Promise.all(
      jobs.map(([pass, code, options]) => compiler[`transform${pass}Async`](code, options))
    );
    jobs.forEach(([pass, code, options], i) => {
      expect(results[i]).toEqual(compiler[`transform${pass}`](code, options));
    });
  });

  const ERRORS = [
    ["Lazy", "const = ;", { filename: "a.ts" }],
    ["Lazy", "", { nope: true }],
    ["Lazy", 1, {}],
    ["Refresh", "const = ;", { filename: "a.ts" }],
    ["Refresh", APP, { filename: "a.jsx", bundler: "rollup" }],
    ["Refresh", APP, { filename: "a.jsx", jsx: true }],
    ["SourceNames", "import { createSignal } from 'solid-js';\nconst = ;", { filename: "a.ts" }],
    ["SourceNames", "", { root: 1 }],
    ["Directives", "const = ;", DIRECTIVES],
    ["Directives", SERVER_MODULE, { ...DIRECTIVES, mode: "both" }],
    [
      "Directives",
      'function make() { const s = 1; return async () => { "use server"; return s; }; }\nexport { make };\n',
      DIRECTIVES
    ]
  ];

  it.each(ERRORS.map((c, i) => [i, ...c]))(
    "error %i: transform%sAsync rejects with the sync pass's error",
    async (_i, pass, code, options) => {
      const sync = outcome(() => compiler[`transform${pass}`](code, options));
      expect(sync.error).toBeDefined();
      const result = await asyncOutcome(() => compiler[`transform${pass}Async`](code, options));
      expect(result.error).toBeDefined();
      expect(errorShape(result.error)).toEqual(errorShape(sync.error));
    }
  );

  // The former async forms ran the sync pass in a microtask, on the JavaScript thread: they
  // settled before the event loop turned. A native task settles from the loop (its completion
  // callback), so no amount of microtasks settles it.
  it.each(["Lazy", "Refresh", "SourceNames", "Directives"])(
    "transform%sAsync runs off the JavaScript thread",
    async (pass) => {
      const [, code, options] = CASES.find(([p]) => p === pass);
      let settled = false;
      const promise = compiler[`transform${pass}Async`](code, options).then(() => {
        settled = true;
      });
      for (let i = 0; i < 100; i++) await Promise.resolve();
      expect(settled).toBe(false);
      await promise;
      expect(settled).toBe(true);
    }
  );
});

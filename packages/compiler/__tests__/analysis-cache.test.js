// The analysis cache (ARCHITECTURE.md D3) is off by default and, turned on with
// `SOLID_COMPILER_CACHE=1`, shares a module's analysis between its client and SSR compiles
// without changing either output. The environment is read on a process's first compile, so
// each configuration runs in a child process.

const { execFileSync } = require("child_process");
const path = require("path");

const compilerDir = path.resolve(__dirname, "..");

// Compiles two modules for the client and the server, in both orders, then the first again,
// with `transform` and `transformAsync`, and prints the outputs and the cache's counters.
const SCRIPT = `
const { transform, transformAsync, analysisCacheStats, clearAnalysisCache } = require(${JSON.stringify(compilerDir)});
const sources = {
  "/src/App.tsx": "import { createSignal, lazy } from 'solid-js';\\nconst Page = lazy(() => import('./page'));\\nexport function App(props) {\\n  const [n, setN] = createSignal(0);\\n  return <div class={props.c} onClick={() => setN(n() + 1)}>{n()}<Show when={n() > 1}><Page {...props} /></Show></div>;\\n}\\n",
  "/src/List.jsx": "export const List = (props) => <ul><For each={props.items}>{(item) => <li title={item.t}>{item.name}</li>}</For></ul>;\\n",
};
const options = (filename, generate) => ({ filename, generate, hydratable: true, sourceMap: true, passes: { lazy: true } });
(async () => {
  const outputs = [];
  const before = analysisCacheStats();
  for (const [filename, source] of Object.entries(sources)) {
    for (const generate of filename.endsWith(".tsx") ? ["dom", "ssr"] : ["ssr", "dom"]) {
      outputs.push(transform(source, options(filename, generate)));
    }
  }
  outputs.push(await transformAsync(sources["/src/App.tsx"], options("/src/App.tsx", "ssr")));
  const after = analysisCacheStats();
  clearAnalysisCache();
  console.log(JSON.stringify({ outputs: outputs.map(({ code, map }) => ({ code, map })), before, after, cleared: analysisCacheStats() }));
})();
`;

function run(env) {
  const output = execFileSync(process.execPath, ["-e", SCRIPT], {
    encoding: "utf8",
    env: { ...process.env, SOLID_COMPILER_CACHE: "", ...env },
  });
  return JSON.parse(output.trim().split("\n").pop());
}

describe("analysis cache", () => {
  it("is off by default", () => {
    const off = run({});
    expect(off.before).toBeNull();
    expect(off.after).toBeNull();
    expect(off.cleared).toBeNull();
  });

  it("shares the client's and the server's analysis without changing the output", () => {
    const off = run({});
    const on = run({ SOLID_COMPILER_CACHE: "1" });
    expect(on.outputs).toEqual(off.outputs);
    // Each module: a miss then a hit; the second SSR compile of App hits too.
    expect(on.before).toEqual({ hits: 0, misses: 0, evictions: 0, entries: 0, bytes: 0 });
    expect(on.after).toMatchObject({ hits: 3, misses: 2, evictions: 0, entries: 2 });
    expect(on.after.bytes).toBeGreaterThan(0);
    expect(on.cleared).toEqual({ hits: 0, misses: 0, evictions: 0, entries: 0, bytes: 0 });
  });

  it("holds to its size bound", () => {
    const tiny = run({ SOLID_COMPILER_CACHE: "1", SOLID_COMPILER_CACHE_MB: "0" });
    // A zero bound keeps nothing: the cache is off.
    expect(tiny.after).toBeNull();
  });
});

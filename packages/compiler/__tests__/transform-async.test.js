// `transformAsync` compiles on the libuv thread pool (a native AsyncTask): the
// result must be `transform`'s, concurrent calls must not interfere, and option
// and compile errors reject with `transform`'s messages.

const path = require("path");

const compilerDir = path.resolve(__dirname, "..");
const { transform, transformAsync } = require(compilerDir);

const REFRESH = { bundler: "vite", fixRender: true, importSource: "solid-js/refresh" };

function module(i) {
  return [
    "import { createSignal, lazy } from 'solid-js';",
    `const Page${i} = lazy(() => import('./page${i}'));`,
    `export function App${i}(props) {`,
    `  const [n, setN] = createSignal(${i});`,
    `  return <div class="c${i}" onClick={() => setN(n() + 1)}>{n()}<Page${i} {...props} /></div>;`,
    "}",
    ""
  ].join("\n");
}

describe("transformAsync", () => {
  it("returns transform's result, for concurrent calls", async () => {
    const jobs = Array.from({ length: 64 }, (_, i) => ({
      code: module(i),
      options: {
        filename: `/project/src/app${i}.jsx`,
        root: "/project",
        generate: i % 2 ? "ssr" : "dom",
        hydratable: true,
        dev: i % 3 === 0,
        sourceMap: true,
        passes: { sourceNames: true, lazy: true, ...(i % 2 ? {} : { refresh: REFRESH }) }
      }
    }));
    const results = await Promise.all(jobs.map(({ code, options }) => transformAsync(code, options)));
    jobs.forEach(({ code, options }, i) => {
      expect(results[i]).toEqual(transform(code, options));
    });
  });

  it("runs checks on the module as written, with passes, as transform does", async () => {
    const code = "export function Greeting({ name }) {\n  return <h1>{name}</h1>;\n}\n";
    const options = {
      filename: "/project/src/greeting.jsx",
      dev: true,
      sourceMap: true,
      passes: { lazy: true, refresh: REFRESH },
      checks: { "solid/no-destructure": "warn" }
    };
    const result = await transformAsync(code, options);
    expect(result).toEqual(transform(code, options));
    expect(result.diagnostics.map((d) => [d.code, code.slice(d.start, d.end)])).toEqual([
      ["solid/no-destructure", "{ name }"]
    ]);
    const { checks: _checks, ...plain } = options;
    expect(result.code).toBe(transform(code, plain).code);
    await expect(
      transformAsync(code, { ...options, checks: { "solid/no-destructure": "error" } })
    ).rejects.toMatchObject({ code: "solid/no-destructure" });
  });

  it("keeps the TSRX result shape", async () => {
    const code = "export function View({ ready }) @{\n  @if (ready) {\n    <p>ready</p>\n  }\n}\n";
    const options = { filename: "src/app.tsrx" };
    expect(await transformAsync(code, options)).toEqual(transform(code, options));
  });

  it("rejects with transform's errors", async () => {
    await expect(transformAsync("<", { filename: "a.jsx" })).rejects.toThrow(
      (() => {
        try {
          transform("<", { filename: "a.jsx" });
        } catch (error) {
          return error.message;
        }
      })()
    );
    await expect(transformAsync("", { nope: true })).rejects.toThrow(/unknown option `nope`/);
    await expect(transformAsync(1)).rejects.toThrow(/expects source code as a string/);
  });
});

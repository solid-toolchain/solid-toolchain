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

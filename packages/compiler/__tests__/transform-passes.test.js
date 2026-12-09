// `transform`'s `passes` option: lazy and refresh run on the parse the JSX
// transform compiles, with one print. The result must be what the three
// exports chained give (`transformLazy` → `transformRefresh` → `transform`),
// as `@solidjs/vite-plugin` calls them. Without `dev` no output holds a
// source position, so the code must be the same bytes; refresh signatures
// differ only where lazy rewrote the module first (the chain then hashes
// lazy's printed code, the one call the source). `solid-diff --passes`
// checks the dev output, the maps and every corpus module.

const fs = require("fs");
const path = require("path");

const compilerDir = path.resolve(__dirname, "..");
const { transform, transformLazy, transformRefresh, transformSourceNames } = require(compilerDir);

const REFRESH = { bundler: "vite", fixRender: true, importSource: "solid-js/refresh" };

function fixtures(dir) {
  const root = path.join(__dirname, dir, "fixtures");
  return fs
    .readdirSync(root, { withFileTypes: true })
    .filter(entry => entry.isDirectory())
    .flatMap(entry => {
      const file = ["code.js", "code.jsx", "code.ts", "code.tsx"]
        .map(name => path.join(root, entry.name, name))
        .find(file => fs.existsSync(file));
      return file ? [{ name: `${dir}/${entry.name}`, file }] : [];
    });
}

function chained(code, options, ssr) {
  const filename = options.filename;
  code = transformLazy(code, { filename }).code;
  if (!ssr) code = transformRefresh(code, { filename, jsx: false, ...REFRESH }).code;
  return transform(code, options).code;
}

const signatures = code => code.replace(/signature: "[0-9a-f]+"/g, "signature: #");

// The code, or the error message (the same compile error from either path).
function outcome(run) {
  try {
    return run();
  } catch (error) {
    return `error: ${error.message}`;
  }
}

describe("transform passes", () => {
  const inputs = [...fixtures("refresh"), ...fixtures("lazy")];

  for (const ssr of [false, true]) {
    for (const { name, file } of inputs) {
      it(`${ssr ? "ssr" : "dom"}: ${name} matches the chained exports`, () => {
        const source = fs.readFileSync(file, "utf8");
        const options = {
          filename: `src/${path.basename(path.dirname(file))}${path.extname(file)}`,
          generate: ssr ? "ssr" : "dom",
          hydratable: true
        };
        const passes = ssr ? { lazy: true } : { lazy: true, refresh: REFRESH };
        const expected = outcome(() => chained(source, options, ssr));
        const actual = outcome(() => transform(source, { ...options, passes }).code);
        const lazied = transformLazy(source, { filename: options.filename }).code !== source;
        if (lazied) {
          expect(signatures(actual)).toBe(signatures(expected));
        } else {
          expect(actual).toBe(expected);
        }
      });
    }
  }

  // `passes.sourceNames`: `transformSourceNames` first, as `@solidjs/vite-plugin` chains it.
  const named = [
    ...inputs.map(({ name, file }) => ({ name, source: fs.readFileSync(file, "utf8"), ext: path.extname(file) })),
    {
      name: "primitives",
      ext: ".jsx",
      source: [
        "import { createSignal, createMemo, lazy } from 'solid-js';",
        "const Page = lazy(() => import('./page'));",
        "function useCounter() {",
        "  const [count, setCount] = createSignal(0);",
        "  return { count, setCount };",
        "}",
        "export function App() {",
        "  const [name] = createSignal('x');",
        "  const upper = createMemo(() => name().toUpperCase());",
        "  return <div title={upper()}><Page /></div>;",
        "}",
        ""
      ].join("\n")
    }
  ];
  for (const ssr of [false, true]) {
    for (const locations of [true, false]) {
      for (const { name, source, ext } of named) {
        it(`${ssr ? "ssr" : "dom"}${locations ? "" : " (no locations)"}: ${name} with sourceNames matches the chain`, () => {
          const filename = path.join(compilerDir, `src/${path.basename(name)}${ext}`);
          const root = compilerDir;
          const options = { filename, root, generate: ssr ? "ssr" : "dom", hydratable: true };
          const expected = outcome(() => {
            const first = transformSourceNames(source, { filename, root, locations }).code;
            return { lazied: first !== source, code: chained(first, options, ssr) };
          });
          const passes = { sourceNames: { locations }, lazy: true, ...(ssr ? {} : { refresh: REFRESH }) };
          const actual = outcome(() => transform(source, { ...options, passes }).code);
          if (typeof expected === "string") {
            expect(actual).toBe(expected);
            return;
          }
          const changed =
            expected.lazied || transformLazy(source, { filename }).code !== source;
          if (changed) {
            // The chain's refresh `location`s are positions in the code the previous pass
            // printed; the one call's are positions in the source (checked below).
            const positions = code => signatures(code).replace(/location: "[^"]+"/g, "location: #");
            expect(positions(actual)).toBe(positions(expected.code));
          } else {
            expect(actual).toBe(expected.code);
          }
        });
      }
    }
  }

  it("gives refresh locations in the source when naming reprinted the module", () => {
    const { source } = named.find(input => input.name === "primitives");
    const { code } = transform(source, {
      filename: path.join(compilerDir, "src/primitives.jsx"),
      root: compilerDir,
      generate: "dom",
      hydratable: true,
      passes: { sourceNames: true, lazy: true, refresh: REFRESH }
    });
    // `export function App()` is line 7 of the source (the path is relative to the working
    // directory, which differs under WASI).
    expect(code).toMatch(/location: "[^"]*src\/primitives\.jsx:7:7"/);
  });

  it("names primitives with locations relative to root", () => {
    const source =
      "import { createSignal } from 'solid-js';\nexport const App = () => { const [a] = createSignal(0); return <div>{a()}</div>; };\n";
    const { code } = transform(source, {
      filename: "/project/src/app.jsx",
      root: "/project",
      passes: { sourceNames: true }
    });
    expect(code).toContain('name: "a"');
    expect(code).toContain('loc: "src/app.jsx:2:');
    const bare = transform(source, {
      filename: "/project/src/app.jsx",
      root: "/project",
      passes: { sourceNames: { locations: false } }
    }).code;
    expect(bare).toContain('name: "a"');
    expect(bare).not.toContain("loc:");
  });

  it("maps the output to the source", () => {
    const source =
      "import { lazy } from 'solid-js';\nconst L = lazy(() => import('./x'));\nexport const App = () => <div>{L}</div>;\n";
    const { map } = transform(source, {
      filename: "src/app.jsx",
      sourceMap: true,
      passes: { lazy: true, refresh: REFRESH }
    });
    const parsed = JSON.parse(map);
    expect(parsed.sources).toEqual(["src/app.jsx"]);
    expect(parsed.sourcesContent).toEqual([source]);
  });

  it("accepts `refresh: true` for transformRefresh's defaults", () => {
    const source = "export const App = () => <div />;\n";
    const options = { filename: "src/app.jsx" };
    const expected = transform(transformRefresh(source, { ...options, jsx: false }).code, options);
    expect(transform(source, { ...options, passes: { refresh: true } }).code).toBe(expected.code);
  });

  it("leaves the output alone without passes", () => {
    const source = "export const App = () => <div />;\n";
    const options = { filename: "src/app.jsx" };
    expect(transform(source, { ...options, passes: {} }).code).toBe(
      transform(source, options).code
    );
  });

  it("validates the option", () => {
    const options = { filename: "src/app.jsx" };
    expect(() => transform("", { ...options, passes: [] })).toThrow(
      /`passes` option must be an object/
    );
    expect(() => transform("", { ...options, passes: { dce: true } })).toThrow(
      /unknown pass `dce`/
    );
    expect(() => transform("", { ...options, passes: { lazy: 1 } })).toThrow(
      /`passes.lazy` must be boolean/
    );
    expect(() => transform("", { ...options, passes: { refresh: { filename: "x" } } })).toThrow(
      /unknown `passes.refresh` option `filename`/
    );
    expect(() => transform("", { ...options, passes: { sourceNames: 1 } })).toThrow(
      /`passes.sourceNames` must be boolean or an object/
    );
    expect(() =>
      transform("", { ...options, passes: { sourceNames: { root: "/" } } })
    ).toThrow(/unknown `passes.sourceNames` option `root`/);
    expect(() =>
      transform("", { ...options, passes: { refresh: { bundler: "webpack" } } })
    ).toThrow(/`bundler` option must be "vite" or "standard"/);
  });
});

// #426: refresh `location`s are relative to the `root` given (`transformRefresh`'s, and
// `transform`'s for `passes.refresh`, as `sourceNames.locations` are), so the output is the same
// from any working directory. Each run is a Node process of its own, started in the directory.
describe("refresh locations and the working directory", () => {
  const { execFileSync } = require("child_process");
  const os = require("os");
  const script = `
    const { transform, transformRefresh } = require(${JSON.stringify(compilerDir)});
    const source = "export function App() {\\n  return <div />;\\n}\\n";
    const filename = "/project/src/App.tsx";
    const refresh = ${JSON.stringify(REFRESH)};
    process.stdout.write(JSON.stringify({
      standalone: transformRefresh(source, { filename, root: "/project", jsx: false, ...refresh }).code,
      passes: transform(source, { filename, root: "/project", dev: true, passes: { refresh } }).code,
      unrooted: transformRefresh(source, { filename, jsx: false, ...refresh }).code,
    }));
  `;
  const runFrom = cwd => JSON.parse(execFileSync(process.execPath, ["-e", script], { cwd, encoding: "utf8" }));
  const locations = code => [...code.matchAll(/location: "([^"]*)"/g)].map(match => match[1]);

  it("follow the root, not the working directory", () => {
    const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "solid-refresh-root-"));
    const deeper = path.join(scratch, "a", "b");
    fs.mkdirSync(deeper, { recursive: true });
    try {
      const [a, b] = [runFrom(scratch), runFrom(deeper)];
      expect(b.standalone).toBe(a.standalone);
      expect(b.passes).toBe(a.passes);
      expect(locations(a.standalone)).toEqual(["src/App.tsx:1:7"]);
      expect(locations(a.passes)).toEqual(["src/App.tsx:1:7"]);
      // Without a root: the working directory, as documented (the Babel plugin's default).
      expect(b.unrooted).not.toBe(a.unrooted);
    } finally {
      fs.rmSync(scratch, { recursive: true, force: true });
    }
  });
});

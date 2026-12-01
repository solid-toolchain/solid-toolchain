// The Vite dev server's project store (`createDevProject`, ARCHITECTURE.md D10) as JavaScript
// reads it: a compile that also records the module (same output as `transformAsync`), the
// resolution protocol (`drain` lists what to resolve and load, `answer` hands Vite's answers
// back), cross-module diagnostics with UTF-16 positions, removal, and the exports facts.

const compiler = require("../index.js");

const DEV = {
  generate: "dom",
  dev: true,
  passes: {
    lazy: true,
    refresh: { bundler: "vite", fixRender: true, importSource: "solid-js/refresh" }
  }
};
const SIGNAL = `import { createSignal } from "solid-js";\nexport const [count, setCount] = createSignal(0);\n`;
// A non-ASCII comment first: positions are UTF-16.
const APP = `// é😀\nimport { count } from "./count";\nexport function App() { return <div data-count={count}>{count()}</div>; }\n`;

/** Answers every import the store asks for from `files` (specifier to path); loads nothing. */
function settle(project, files) {
  for (let round = 0; round < 10; round++) {
    const { resolve, load, changed } = project.drain();
    if (!resolve.length && !load.length) return changed;
    expect(changed).toEqual([]);
    if (load.length) project.unloadable(load);
    project.answer(
      resolve.map(([importer, specifier]) =>
        files[specifier] ? [importer, specifier, "file", files[specifier]] : [importer, specifier, "external", ""]
      )
    );
  }
  throw new Error("the store kept asking");
}

describe("createDevProject", () => {
  it("compiles as transformAsync does and records the module", async () => {
    const project = compiler.createDevProject();
    const options = { ...DEV, filename: "/p/App.tsx" };
    const plain = await compiler.transformAsync(APP, options);
    const recorded = await project.transformAsync(APP, options, "/p/App.tsx");
    expect(recorded.code).toBe(plain.code);
    expect(recorded.map).toBe(plain.map);
    expect(recorded.store).toBe("observed");
    // The same text again: the store holds it already.
    expect((await project.transformAsync(APP, options, "/p/App.tsx")).store).toBe("current");
    expect(project.holds("/p/App.tsx", APP)).toBe(true);
    expect(project.holds("/p/App.tsx", "x")).toBe(false);
  });

  it("asks for Vite's resolution and the modules it needs, then reports", async () => {
    const project = compiler.createDevProject();
    await project.transformAsync(APP, { ...DEV, filename: "/p/App.tsx" }, "/p/App.tsx");
    let drained = project.drain();
    expect(drained.resolve).toEqual([["/p/App.tsx", "./count"]]);
    project.answer([["/p/App.tsx", "./count", "file", "/p/count.ts"]]);
    drained = project.drain();
    expect(drained.load).toEqual(["/p/count.ts"]);
    expect(await project.updateAsync("/p/count.ts", SIGNAL)).toBe(true);
    drained = project.drain();
    expect(drained.changed).toHaveLength(1);
    const [{ path, text, diagnostics }] = drained.changed;
    expect(path).toBe("/p/App.tsx");
    expect(text).toBe(APP);
    expect(diagnostics.map((d) => [d.code, d.line, d.column, APP.slice(d.start, d.end)])).toEqual([
      ["solid/no-accessor-as-prop", 3, 48, "count"]
    ]);
    expect(project.diagnostics("/p/App.tsx")).toEqual(diagnostics);
    // Nothing new to report.
    expect(project.drain()).toEqual({ resolve: [], load: [], changed: [] });

    // The dependency's export is no longer a signal: the importer is rechecked.
    await project.updateAsync("/p/count.ts", "export const count = 1;\n");
    expect(project.drain().changed).toEqual([{ path: "/p/App.tsx", diagnostics: [] }]);
    await project.updateAsync("/p/count.ts", SIGNAL);
    expect(project.drain().changed.map((c) => c.path)).toEqual(["/p/App.tsx"]);

    // Removed: Vite's answer names a module that is gone, which the host cannot load.
    expect(project.remove("/p/count.ts")).toBe(true);
    expect(project.drain()).toEqual({ resolve: [], load: ["/p/count.ts"], changed: [] });
    expect(settle(project, {})).toEqual([{ path: "/p/App.tsx", diagnostics: [] }]);
    // Back: the import resolves to it again.
    await project.updateAsync("/p/count.ts", SIGNAL);
    expect(settle(project, {}).map((c) => c.diagnostics.length)).toEqual([1]);
    const stats = project.stats();
    expect(stats).toMatchObject({ files: 2, observed: 1, loaded: 4 });
  });

  it("forgets Vite's answers on resolveAll and asks again", async () => {
    const project = compiler.createDevProject();
    await project.transformAsync(APP, { ...DEV, filename: "/p/App.tsx" }, "/p/App.tsx");
    await project.updateAsync("/p/count.ts", SIGNAL);
    await project.updateAsync("/p/other.ts", SIGNAL.replace("count, setCount", "count"));
    expect(settle(project, { "./count": "/p/count.ts" })).toHaveLength(1);
    project.resolveAll();
    // The import now resolves elsewhere (a file was added that Vite prefers): the warning
    // names the other declaration, and never went away meanwhile.
    const moved = settle(project, { "./count": "/p/other.ts" });
    expect(moved.map((c) => c.diagnostics.map((d) => d.message.includes("./other.ts")))).toEqual([[true]]);
    project.resolveAll();
    expect(settle(project, { "./count": "/nowhere.ts" })).toEqual([{ path: "/p/App.tsx", diagnostics: [] }]);
  });

  it("knows each module's exports", async () => {
    const project = compiler.createDevProject({});
    await project.transformAsync(APP, { ...DEV, filename: "/p/App.tsx" }, "/p/App.tsx");
    await project.updateAsync("/p/count.ts", SIGNAL);
    await project.updateAsync("/p/barrel.ts", `export * from "./count";\nexport type T = 1;\n`);
    expect(project.exports("/p/App.tsx")).toEqual({ exports: { App: "component" }, components: true });
    expect(project.exports("/p/count.ts")).toEqual({
      exports: { count: "signal", setCount: "function" },
      components: false
    });
    expect(project.exports("/nowhere.ts")).toBeNull();
    // No rule: nothing asked, nothing reported.
    expect(project.drain()).toEqual({ resolve: [], load: [], changed: [] });
  });

  it("rejects an unknown rule or level", () => {
    expect(() => compiler.createDevProject({ "solid/prefer-for": "warn" })).toThrow(/unknown cross-module rule/);
    expect(() => compiler.createDevProject({ "solid/no-accessor-as-prop": "loud" })).toThrow(/level/);
  });
});

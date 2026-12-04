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

  it("says which modules each report's Solid identity rests on", async () => {
    // #122: the importer's own (its JSX output; a signal it declares), and the module that
    // declares an imported signal, through a re-export.
    const project = compiler.createDevProject();
    const BOTH =
      `import { createSignal } from "solid-js";\nimport { count } from "./barrel";\n` +
      `const [n] = createSignal(0);\nexport const App = () => <div data-count={count} data-n={n} />;\n`;
    await project.transformAsync(BOTH, { ...DEV, filename: "/p/App.tsx" }, "/p/App.tsx");
    await project.updateAsync("/p/barrel.ts", `export * from "./count";\n`);
    await project.updateAsync("/p/count.ts", SIGNAL);
    const [changed] = settle(project, { "./barrel": "/p/barrel.ts", "./count": "/p/count.ts" });
    expect(changed.diagnostics.map((d) => BOTH.slice(d.start, d.end))).toEqual(["count", "n"]);
    expect(changed.restsOn).toEqual([["/p/App.tsx", "/p/count.ts"], ["/p/App.tsx"]]);
    expect(project.text("/p/count.ts")).toBe(SIGNAL);
    expect(project.text("/p/missing.ts")).toBeNull();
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

  // The store reports only the fixes the CLI and the language server offer
  // (`Project::fixes_of`): a `.tsrx` file's, checked to load again as TSRX when reported (not
  // on each edit), once per text; a script's, as the rule wrote them. (An imported signal's
  // fix waits for the type layer: these are signals the file declares.)
  it("reports only fixes that load again, checked when reported", async () => {
    const VIEW = `import { createSignal } from "solid-js";
export function View(props) @{
  const [n] = createSignal(0);
  @if (props.on) {
    <h1 data-n={n}>{n()}</h1>
  }
}
`;
    const LOCAL = `import { createSignal } from "solid-js";
export function Local() {
  const [n] = createSignal(0);
  return <b data-n={n} />;
}
`;
    const project = compiler.createDevProject();
    await project.updateAsync("/p/View.tsrx", VIEW);
    await project.transformAsync(LOCAL, { ...DEV, filename: "/p/Local.tsx" }, "/p/Local.tsx");
    // Nothing checked before a fix is reported.
    expect(project.stats().fixLoads).toBe(0);
    const fixes = (changed, path) =>
      changed.find((c) => c.path === path).diagnostics.map((d) => d.suggestions.map((s) => s.message));
    let changed = settle(project, {});
    expect(fixes(changed, "/p/View.tsrx")).toEqual([["Call `n`"]]);
    expect(fixes(changed, "/p/Local.tsx")).toEqual([["Call `n`"]]);
    // The `.tsrx` fix, checked once; a script's fixes need no check.
    expect(project.stats().fixLoads).toBe(1);

    // A fix that breaks the file (the `@` of `@if` removed) and one that does not, as a rule
    // could offer them: only the valid one is reported, by `drain` and by `diagnostics`.
    const at = Buffer.byteLength(VIEW.slice(0, VIEW.indexOf("@if")));
    const on = Buffer.byteLength(VIEW.slice(0, VIEW.indexOf("props.on")));
    project.native.__injectFix("/p/View.tsrx", "broken", at, at + 1, "");
    project.native.__injectFix("/p/View.tsrx", "valid", on, on + "props.on".length, "(props.on)");
    changed = project.drain().changed;
    const expected = [["Call `n`", "valid"]];
    expect(fixes(changed, "/p/View.tsrx")).toEqual(expected);
    expect(project.diagnostics("/p/View.tsrx").map((d) => d.suggestions.map((s) => s.message))).toEqual(expected);
    // Each new fix checked once for the text.
    expect(project.stats().fixLoads).toBe(3);
    project.diagnostics("/p/View.tsrx");
    expect(project.drain().changed).toEqual([]);
    expect(project.stats().fixLoads).toBe(3);

    // An edit: nothing checked until the file is reported again; then the new text's fixes
    // are (the fixes injected above keep their offsets, now elsewhere in the text), and the
    // same breaking edit at its new offsets is left out.
    const prefix = "// edited\n";
    await project.updateAsync("/p/View.tsrx", prefix + VIEW);
    expect(project.stats().fixLoads).toBe(3);
    const shift = Buffer.byteLength(prefix);
    project.native.__injectFix("/p/View.tsrx", "broken again", at + shift, at + shift + 1, "");
    project.native.__injectFix("/p/View.tsrx", "valid again", on + shift, on + shift + 8, "(props.on)");
    changed = settle(project, {});
    const [offered] = fixes(changed, "/p/View.tsrx");
    expect(offered).toContain("Call `n`");
    expect(offered).toContain("valid again");
    expect(offered).not.toContain("broken again");
    expect(project.stats().fixLoads).toBe(3 + 5);

    // The same broken fix on a script is offered, as the CLI offers it (a script's fixes are
    // the rule's own).
    project.native.__injectFix("/p/Local.tsx", "script", 0, 0, "");
    expect(project.diagnostics("/p/Local.tsx")[0].suggestions.map((s) => s.message)).toContain("script");
  });

  it("rejects an unknown rule or level", () => {
    expect(() => compiler.createDevProject({ "solid/prefer-for": "warn" })).toThrow(/unknown cross-module rule/);
    expect(() => compiler.createDevProject({ "solid/no-accessor-as-prop": "loud" })).toThrow(/level/);
  });
});

// The lint rules (ARCHITECTURE.md D6) as JavaScript reads them: `check(code, options)` returns
// diagnostics with UTF-16 offsets and fixes; `transform(code, { checks })` reports the same
// diagnostics beside unchanged output.

const fs = require("fs");
const path = require("path");
const compiler = require("../index.js");

const apply = (source, suggestion) => {
  let out = "";
  let at = 0;
  for (const edit of suggestion.edits) {
    out += source.slice(at, edit.start) + edit.replacement;
    at = edit.end;
  }
  return out + source.slice(at);
};

const RULES = [
  "solid/components-return-once",
  "solid/event-handlers", // rule: event-handlers
  // imports:begin
  "solid/imports",
  // imports:end
  "solid/jsx-no-script-url",
  "solid/no-destructure",
  "solid/no-innerhtml", // rule: no-innerhtml
  // no-invalid-server-capture: begin
  "solid/no-invalid-server-capture",
  // no-invalid-server-capture: end
  "solid/no-react-specific-props",
  "solid/no-restated-default-options", // rule: no-restated-default-options
  "solid/no-single-arg-create-effect", // rule: no-single-arg-create-effect
  // no-unassigned-vars:begin
  "solid/no-unassigned-vars",
  // no-unassigned-vars:end
  "solid/no-unused-signal",
  "solid/no-write-in-pure-computation",
  "solid/prefer-for",
  // prefer-structured-class:begin
  "solid/prefer-structured-class",
  // prefer-structured-class:end
  "solid/reactivity",
  // self-closing-comp:begin
  "solid/self-closing-comp",
  // self-closing-comp:end
  "solid/style-prop" // rule: style-prop
];

describe("checkRules", () => {
  test("lists every rule with a description", () => {
    const rules = compiler.checkRules();
    expect(rules.map((rule) => rule.id)).toEqual(RULES);
    for (const rule of rules) expect(rule.description.length).toBeGreaterThan(10);
  });
});

describe("check", () => {
  // `ü→` before the findings: offsets are UTF-16 code units.
  const SOURCE = `const title = "ü→";
export function Greeting({ name }) {
  return <h1 className="title">{title} {name}</h1>;
}
export function List(props) {
  const label = props.label;
  if (!props.items) return null;
  return <ul aria-label={label}>{props.items.map((item) => <li>{item}</li>)}</ul>;
}
`;

  test("every rule reports, in source order, with its id as code, at solid/v2-strict's levels", () => {
    const diagnostics = compiler.check(SOURCE, { filename: "list.tsx" });
    expect(diagnostics.map((d) => [d.code, SOURCE.slice(d.start, d.end), d.severity])).toEqual([
      ["solid/no-destructure", "{ name }", "error"],
      ["solid/no-react-specific-props", 'className="title"', "error"],
      ["solid/components-return-once", "return null;", "warning"],
      ["solid/reactivity", "label", "warning"],
      ["solid/prefer-for", "props.items.map((item) => <li>{item}</li>)", "error"]
    ]);
    for (const diagnostic of diagnostics) expect(diagnostic.line).toBeGreaterThan(1);
    expect(compiler.check(SOURCE, { filename: "list.tsx", rules: "solid/v2-strict" })).toEqual(
      diagnostics
    );
  });

  test("eslint-plugin-solid's presets and levels", () => {
    const levels = (rules) =>
      compiler.check(SOURCE, { filename: "list.tsx", rules }).map((d) => [d.code, d.severity]);
    // `recommended`: `no-react-specific-props` is a warning (an error from `v2`).
    expect(levels("solid/recommended")).toEqual([
      ["solid/no-destructure", "error"],
      ["solid/no-react-specific-props", "warning"],
      ["solid/components-return-once", "warning"],
      ["solid/reactivity", "warning"],
      ["solid/prefer-for", "error"]
    ]);
    expect(levels(["solid/recommended", "solid/v2"])).toEqual(levels("solid/v2"));
    expect(levels(["solid/v2", "solid/recommended"])).toEqual(levels("solid/recommended"));
    // `rules` over the presets: numbers, strings and `[level, options]`.
    expect(
      levels({
        extends: "solid/v2",
        rules: { "solid/no-destructure": 1, "solid/prefer-for": ["off"], "solid/reactivity": "error" }
      })
    ).toEqual([
      ["solid/no-destructure", "warning"],
      ["solid/no-react-specific-props", "error"],
      ["solid/components-return-once", "warning"],
      ["solid/reactivity", "error"]
    ]);
    // No `extends`: `solid/v2-strict` under the rules.
    expect(levels({ rules: { "solid/reactivity": 0 } })).toEqual(
      levels("solid/v2-strict").filter(([code]) => code !== "solid/reactivity")
    );
    // A plugin rule the compiler does not implement: accepted, ignored.
    expect(levels({ "solid/jsx-no-undef": "error", "solid/prefer-for": 2 })).toEqual([
      ["solid/prefer-for", "error"]
    ]);
  });

  test("options no rule reads are solid/configuration warnings", () => {
    const diagnostics = compiler.check(SOURCE, {
      filename: "list.tsx",
      rules: { rules: { "solid/reactivity": ["warn", { customReactiveFunctions: ["useThing"], nope: 1 }] } }
    });
    const configuration = diagnostics.filter((d) => d.code === "solid/configuration");
    expect(configuration.map((d) => [d.severity, d.message])).toEqual([
      ["warning", "rules: `solid/reactivity` option `customReactiveFunctions` is not supported by solid-check; ignored"],
      ["warning", "rules: `solid/reactivity` has no option `nope`; ignored"]
    ]);
    expect(diagnostics.slice(2)).toEqual(compiler.check(SOURCE, { filename: "list.tsx" }));
  });

  test("resolveChecks", () => {
    expect(compiler.resolveChecks(true)).toEqual({
      rules: {
        "solid/components-return-once": "warn",
        "solid/event-handlers": "warn",
        // imports:begin
        "solid/imports": "warn",
        // imports:end
        "solid/jsx-no-script-url": "warn",
        "solid/no-destructure": "warn",
        "solid/no-innerhtml": "warn", // rule: no-innerhtml
        "solid/no-invalid-server-capture": "warn",
        "solid/no-react-specific-props": "warn",
        "solid/no-restated-default-options": "warn", // rule: no-restated-default-options
        "solid/no-single-arg-create-effect": "warn", // rule: no-single-arg-create-effect
        // no-unassigned-vars:begin
        "solid/no-unassigned-vars": "warn",
        // no-unassigned-vars:end
        "solid/no-unused-signal": "warn",
        "solid/no-write-in-pure-computation": "warn",
        "solid/prefer-for": "warn",
        // prefer-structured-class:begin
        "solid/prefer-structured-class": "warn",
        // prefer-structured-class:end
        "solid/reactivity": "warn",
        // self-closing-comp:begin
        "solid/self-closing-comp": "warn",
        // self-closing-comp:end
        "solid/style-prop": "warn", // rule: style-prop
        "solid/no-accessor-as-prop": "warn"
      },
      compileRules: {
        "solid/components-return-once": "warn",
        "solid/event-handlers": "warn",
        // imports:begin
        "solid/imports": "warn",
        // imports:end
        "solid/jsx-no-script-url": "warn",
        "solid/no-destructure": "warn",
        "solid/no-innerhtml": "warn", // rule: no-innerhtml
        "solid/no-invalid-server-capture": "warn",
        "solid/no-react-specific-props": "warn",
        "solid/no-restated-default-options": "warn", // rule: no-restated-default-options
        "solid/no-single-arg-create-effect": "warn", // rule: no-single-arg-create-effect
        // no-unassigned-vars:begin
        "solid/no-unassigned-vars": "warn",
        // no-unassigned-vars:end
        "solid/no-unused-signal": "warn",
        "solid/no-write-in-pure-computation": "warn",
        "solid/prefer-for": "warn",
        // prefer-structured-class:begin
        "solid/prefer-structured-class": "warn",
        // prefer-structured-class:end
        "solid/reactivity": "warn",
        // self-closing-comp:begin
        "solid/self-closing-comp": "warn",
        // self-closing-comp:end
        "solid/style-prop": "warn" // rule: style-prop
      },
      projectRules: { "solid/no-accessor-as-prop": "warn" },
      warnings: []
    });
    const strict = compiler.resolveChecks("solid/v2-strict");
    expect(strict.rules["solid/no-accessor-as-prop"]).toBe("error");
    expect(strict.rules["solid/reactivity"]).toBe("warn");
    // prefer-structured-class:begin
    expect(strict.rules["solid/prefer-structured-class"]).toBe("error");
    // prefer-structured-class:end
    expect(strict.rules["solid/no-invalid-server-capture"]).toBe("error");
    // imports:begin
    expect(strict.rules["solid/imports"]).toBe("warn");
    // imports:end
    expect(compiler.resolveChecks("solid/v2").rules["solid/no-invalid-server-capture"]).toBe("error");
    // Every rule lands in exactly one of the two maps, at its level: the single-file ones are
    // `checkRules`' (what a compile runs), the others the cross-module ones.
    const ids = compiler.checkRules().map((rule) => rule.id);
    expect({ ...strict.compileRules, ...strict.projectRules }).toEqual(strict.rules);
    for (const id of Object.keys(strict.compileRules)) expect(ids).toContain(id);
    for (const id of Object.keys(strict.projectRules)) expect(ids).not.toContain(id);
    expect(strict.projectRules).toEqual({ "solid/no-accessor-as-prop": "error" });
    // no-unassigned-vars:begin
    expect(strict.rules["solid/no-unassigned-vars"]).toBe("error");
    // no-unassigned-vars:end
    expect(compiler.resolveChecks("solid/recommended").rules["solid/no-accessor-as-prop"]).toBeUndefined();
    expect(compiler.resolveChecks({ "solid/prefer-for": "error" })).toEqual({
      rules: { "solid/prefer-for": "error" },
      compileRules: { "solid/prefer-for": "error" },
      projectRules: {},
      warnings: []
    });
    expect(compiler.resolveChecks({ rules: { "solid/prefer-for": [1, { x: 1 }] } }).warnings).toEqual([
      "rules: `solid/prefer-for` has no option `x`; ignored"
    ]);
    expect(() => compiler.resolveChecks("solid/v3")).toThrow(/unknown preset `solid\/v3`/);
  });

  test("fixes apply to the JavaScript string and compile", () => {
    const diagnostics = compiler.check(SOURCE, { filename: "list.tsx" });
    for (const diagnostic of diagnostics) {
      for (const suggestion of diagnostic.suggestions) {
        const fixed = apply(SOURCE, suggestion);
        expect(() => compiler.transform(fixed, { filename: "list.tsx" })).not.toThrow();
        const after = compiler.check(fixed, { filename: "list.tsx" });
        expect(after.filter((d) => d.code === diagnostic.code).length).toBeLessThan(
          diagnostics.filter((d) => d.code === diagnostic.code).length
        );
      }
    }
    const destructure = diagnostics.find((d) => d.code === "solid/no-destructure");
    expect(apply(SOURCE, destructure.suggestions[0])).toContain(
      "export function Greeting(props) {\n  return <h1 className=\"title\">{title} {props.name}</h1>;"
    );
  });

  test("solid/no-unused-signal reports a signal never written or never read, with no fix", () => {
    const source = `import { createSignal } from "solid-js";
export function Theme() {
  const [mode] = createSignal("dark");
  const [, setOpen] = createSignal(false);
  const [count, setCount] = createSignal(0);
  return <button onClick={() => (setOpen(true), setCount(count() + 1))}>{mode()}</button>;
}
`;
    const diagnostics = compiler.check(source, {
      filename: "theme.tsx",
      rules: { "solid/no-unused-signal": "error" }
    });
    expect(diagnostics.map((d) => [d.code, d.severity, source.slice(d.start, d.end)])).toEqual([
      ["solid/no-unused-signal", "error", "[mode]"],
      ["solid/no-unused-signal", "error", "[, setOpen]"]
    ]);
    expect(diagnostics.map((d) => d.suggestions)).toEqual([[], []]);
  });

  test("solid/no-write-in-pure-computation reports a write in a memo's compute or a component's setup, with no fix", () => {
    const source = `import { createSignal, createMemo, createEffect } from "solid-js";
function Counter() {
  const [count, setCount] = createSignal(0);
  setCount(1);
  const double = createMemo(() => { setCount(2); return count() * 2; });
  createEffect(() => count(), (value) => setCount(value));
  return <button onClick={() => setCount(count() + 1)}>{double()}</button>;
}
const app = <Counter />;
`;
    const diagnostics = compiler.check(source, {
      filename: "counter.tsx",
      rules: { "solid/no-write-in-pure-computation": "error" }
    });
    expect(diagnostics.map((d) => [d.code, d.severity, source.slice(d.start, d.end)])).toEqual([
      ["solid/no-write-in-pure-computation", "error", "setCount(1)"],
      ["solid/no-write-in-pure-computation", "error", "setCount(2)"]
    ]);
    expect(diagnostics.map((d) => d.suggestions)).toEqual([[], []]);
  });

  test("rules select and set the level", () => {
    const diagnostics = compiler.check(SOURCE, {
      filename: "list.tsx",
      rules: { "solid/prefer-for": "error", "solid/reactivity": "off" }
    });
    expect(diagnostics.map((d) => [d.code, d.severity])).toEqual([["solid/prefer-for", "error"]]);
    expect(compiler.check(SOURCE, { filename: "list.tsx", rules: {} })).toEqual([]);
  });

  test("option errors throw", () => {
    expect(() => compiler.check(SOURCE, { rules: { "solid/nope": "warn" } })).toThrow(
      /unknown rule `solid\/nope`/
    );
    expect(() => compiler.check(SOURCE, { rules: { "solid/prefer-for": "on" } })).toThrow(
      /unknown level `on`/
    );
    expect(() => compiler.check(SOURCE, { rules: { "solid/prefer-for": 3 } })).toThrow(
      /unknown level `3`/
    );
    expect(() => compiler.check(SOURCE, { rules: 1 })).toThrow(/`rules` option/);
    expect(() => compiler.transform(SOURCE, { checks: "yes" })).toThrow(/unknown preset `yes`/);
    expect(() => compiler.transform(SOURCE, { checks: 1 })).toThrow(/`checks` option/);
    expect(() => compiler.transform(SOURCE, { checks: { extends: "solid/v3" } })).toThrow(
      /unknown preset/
    );
  });

  test("a module the compiler refuses throws its compile error", () => {
    let error;
    try {
      compiler.check("const a = <div>;", { filename: "a.tsx" });
    } catch (caught) {
      error = caught;
    }
    expect(error).toBeInstanceOf(Error);
    expect(error.diagnostics.length).toBeGreaterThan(0);
  });

  test("printing options and passes change nothing", () => {
    const plain = compiler.check(SOURCE, { filename: "list.tsx" });
    expect(
      compiler.check(SOURCE, {
        filename: "list.tsx",
        sourceMap: true,
        dev: true,
        generate: "ssr",
        passes: { refresh: true },
        checks: false
      })
    ).toEqual(plain);
  });
});

describe("transform with checks", () => {
  const probes = path.resolve(__dirname, "../../../crates/solid_diff/probes");
  const files = fs
    .readdirSync(probes)
    .filter((file) => /\.(jsx|tsx)$/.test(file))
    .sort();

  test.each(files)("%s: same output, the rules' diagnostics added", (file) => {
    const source = fs.readFileSync(path.join(probes, file), "utf8");
    for (const generate of ["dom", "ssr"]) {
      const options = { filename: file, generate, sourceMap: true };
      let plain;
      try {
        plain = compiler.transform(source, options);
      } catch {
        expect(() => compiler.transform(source, { ...options, checks: true })).toThrow();
        continue;
      }
      const checked = compiler.transform(source, { ...options, checks: true });
      expect(checked.code).toBe(plain.code);
      expect(checked.map).toBe(plain.map);
      const rules = (checked.diagnostics ?? []).filter((d) => d.code.startsWith("solid/") && RULES.includes(d.code));
      const rest = (checked.diagnostics ?? []).filter((d) => !RULES.includes(d.code));
      expect(rest).toEqual(plain.diagnostics ?? []);
      // `checks: true`: solid/v2-strict's rules, every one as a warning.
      expect(rules).toEqual(
        compiler
          .check(source, { filename: file, generate })
          .filter((d) => RULES.includes(d.code))
          .map((d) => ({ ...d, severity: "warning" }))
      );
    }
  });

  test("with passes before the transform, the module as written is checked", () => {
    const source = `export function Greeting({ name }) {\n  return <h1>{name}</h1>;\n}\n`;
    const options = { filename: "/src/greeting.tsx", dev: true };
    const plain = compiler.transform(source, { ...options, passes: { refresh: true } });
    const checked = compiler.transform(source, {
      ...options,
      passes: { refresh: true },
      checks: { "solid/no-destructure": "warn" }
    });
    expect(checked.code).toBe(plain.code);
    expect(checked.diagnostics.map((d) => [d.code, source.slice(d.start, d.end)])).toEqual([
      ["solid/no-destructure", "{ name }"]
    ]);
  });

  test("a preset's errors fail the compile; `true` reports them as warnings", () => {
    const source = `export function Greeting({ name }) {\n  return <h1>{name}</h1>;\n}\n`;
    const options = { filename: "/src/greeting.tsx" };
    const plain = compiler.transform(source, options);
    expect(compiler.transform(source, { ...options, checks: true }).diagnostics).toEqual([
      expect.objectContaining({ code: "solid/no-destructure", severity: "warning" })
    ]);
    expect(() => compiler.transform(source, { ...options, checks: "solid/v2-strict" })).toThrow(
      /Destructuring/
    );
    const warned = compiler.transform(source, {
      ...options,
      checks: { extends: ["solid/v2-strict"], rules: { "solid/no-destructure": "warn" } }
    });
    expect(warned.code).toBe(plain.code);
    expect(warned.diagnostics.map((d) => [d.code, d.severity])).toEqual([
      ["solid/no-destructure", "warning"]
    ]);
    // Options no rule reads: a configuration warning beside the output.
    const configured = compiler.transform(source, {
      ...options,
      checks: { rules: { "solid/no-destructure": ["warn", { nope: true }] } }
    });
    expect(configured.code).toBe(plain.code);
    expect(configured.diagnostics.map((d) => d.code)).toEqual([
      "solid/no-destructure",
      "solid/configuration"
    ]);
    // A failed compile keeps them too, after its error (the thrown error's `code`).
    const failure = (run) => {
      try {
        run();
      } catch (error) {
        return error;
      }
      throw new Error("expected a throw");
    };
    const failed = failure(() =>
      compiler.transform(source, {
        ...options,
        checks: { rules: { "solid/no-destructure": ["error", { nope: true }] } }
      })
    );
    expect(failed.code).toBe("solid/no-destructure");
    expect(failed.diagnostics.map((d) => [d.code, d.severity])).toEqual([
      ["solid/no-destructure", "error"],
      ["solid/configuration", "warning"]
    ]);
    expect(failed.diagnostics[1].message).toContain("has no option `nope`");
  });

  test("check: a source error keeps the configuration's warnings after it", () => {
    const rules = { rules: { "solid/no-destructure": ["warn", { nope: true }] } };
    let failed;
    try {
      compiler.check("let = ;", { filename: "broken.tsx", rules });
    } catch (error) {
      failed = error;
    }
    expect(failed.code).toBe("solid/parse");
    expect(failed.diagnostics.map((d) => [d.code, d.severity])).toEqual([
      ["solid/parse", "error"],
      ["solid/configuration", "warning"]
    ]);
    for (const run of [
      () => compiler.check("export const a = 1;", { filename: "ok.tsx", generate: "nope", rules }),
      () =>
        compiler.transform("export const a = 1;", { filename: "ok.tsx", generate: "nope", checks: rules })
    ]) {
      failed = undefined;
      try {
        run();
      } catch (error) {
        failed = error;
      }
      expect(failed.diagnostics.map((d) => d.code).slice(-1)).toEqual(["solid/configuration"]);
    }
    // On success they come first, as before.
    const ok = compiler.check("export const a = 1;", { filename: "ok.tsx", rules });
    expect(ok.map((d) => d.code)).toEqual(["solid/configuration"]);
  });
});

// no-unassigned-vars:begin
describe("solid/no-unassigned-vars", () => {
  const rules = { "solid/no-unassigned-vars": "error" };
  test("read, never assigned; `ref={el}` assigns", () => {
    const source = `export function A() {\n  let el;\n  let api;\n  onSettled(() => el.focus());\n  return <div ref={el}>{api.name}</div>;\n}\n`;
    const diagnostics = compiler.check(source, { filename: "a.jsx", rules, checkJs: false });
    expect(diagnostics.map((d) => [d.severity, source.slice(d.start, d.end), d.message, d.suggestions.length])).toEqual([
      ["error", "api", "'api' is always 'undefined' because it's never assigned.", 0]
    ]);
  });
  test("only where TypeScript checks nothing", () => {
    const source = `export const f = () => { let a: number; let b: number | undefined; return [a, b]; };\n`;
    const checked = compiler.check(source, { filename: "a.ts", rules });
    expect(checked).toEqual([]);
    const unchecked = `// @ts-nocheck\n${source}`;
    const diagnostics = compiler.check(unchecked, { filename: "a.ts", rules });
    expect(diagnostics.map((d) => unchecked.slice(d.start, d.end))).toEqual(["a: number", "b: number | undefined"]);
  });
  // JavaScript with no pragma: the host's coverage (`checkJs`, from `checksJs(path)`) decides;
  // left out (or `null`) it is unknown, and the rule stays silent as in a checked file.
  test("`checkJs`: JavaScript with no pragma is checked under it", () => {
    const source = `/** @type {number} */\nlet a;\nlet b;\nexport const f = () => [a, b];\n`;
    const reported = (options) =>
      compiler.check(source, { filename: "a.jsx", rules, ...options }).map((d) => source.slice(d.start, d.end));
    // Unknown: silent.
    expect(reported({})).toEqual([]);
    expect(reported({ checkJs: null })).toEqual([]);
    // Off (no checking program holds it): all but what `checkJs` would report (the JSDoc
    // `@type`'s TS2454).
    expect(reported({ checkJs: false })).toEqual(["b"]);
    // On: TypeScript checks the file, the rule is silent.
    expect(reported({ checkJs: true })).toEqual([]);
    // `// @ts-nocheck` wins over `checkJs`.
    const nocheck = `// @ts-nocheck\n${source}`;
    expect(compiler.check(nocheck, { filename: "a.jsx", rules, checkJs: true }).map((d) => nocheck.slice(d.start, d.end))).toEqual(["a", "b"]);
    // Not JavaScript: a TypeScript dialect is checked either way.
    expect(compiler.check(source, { filename: "a.tsx", rules, checkJs: false })).toEqual([]);
    // `transform`'s `checks` read it the same way.
    const transformed = (checkJs) =>
      (compiler.transform(source, { filename: "a.jsx", checks: { "solid/no-unassigned-vars": "warn" }, checkJs }).diagnostics ?? [])
        .filter((d) => d.code === "solid/no-unassigned-vars").length;
    expect(transformed(false)).toBe(1);
    expect(transformed(true)).toBe(0);
    expect(transformed(undefined)).toBe(0);
    expect(() => compiler.check(source, { filename: "a.jsx", rules, checkJs: "yes" })).toThrow(/`checkJs` option must be boolean or null/);
  });
});
// no-unassigned-vars:end

describe("checksJs", () => {
  const os = require("os");
  let root;
  beforeAll(() => {
    root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "checks-js-")));
    const write = (file, text) => {
      fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
      fs.writeFileSync(path.join(root, file), text);
    };
    // `checkJs` alone includes JavaScript (`allowJs` defaults to it), through `extends`.
    write("ts/base.json", `{ "compilerOptions": { "checkJs": true } }`);
    write("ts/tsconfig.json", `{ "extends": "./base.json", "include": ["src"] }`);
    write("ts/src/a.jsx", "");
    write("ts/src/b.tsx", "");
    write("js/jsconfig.json", `{ "compilerOptions": { "checkJs": true } }`);
    write("js/a.jsx", "");
    write("off/tsconfig.json", `{ "compilerOptions": { "allowJs": true } }`);
    write("off/a.jsx", "");
    // `off/` is a repository: there, no config checking JavaScript proves "unchecked".
    write("off/.git/HEAD", "ref: refs/heads/main\n");
    write("off/sub/b.jsx", "");
    write("none/a.jsx", "");
  });
  afterAll(() => fs.rmSync(root, { recursive: true, force: true }));

  afterEach(() => compiler.setConfigRoots([]));

  test("checked by the config that includes the file; unknown without a workspace", () => {
    expect(compiler.checksJs(path.join(root, "ts/src/a.jsx"))).toBe(true);
    expect(compiler.checksJs(path.join(root, "js/a.jsx"))).toBe(true);
    expect(compiler.checksJs(path.join(root, "off/a.jsx"))).toBe(null);
    expect(compiler.checksJs(path.join(root, "none/a.jsx"))).toBe(null);
    // Not JavaScript.
    expect(compiler.checksJs(path.join(root, "ts/src/b.tsx"))).toBe(null);
  });

  test("with the workspace's configs: unchecked where no program checks JavaScript", () => {
    // `off/` alone: its config allows JavaScript but does not check it.
    compiler.setConfigRoots([path.join(root, "off")]);
    expect(compiler.checksJs(path.join(root, "off/a.jsx"))).toBe(false);
    // The whole tree: `ts/` and `js/` check JavaScript, and an import of theirs could reach
    // `off/a.jsx` or `none/a.jsx`, which a per-file answer cannot tell.
    compiler.setConfigRoots([root]);
    expect(compiler.checksJs(path.join(root, "off/a.jsx"))).toBe(null);
    expect(compiler.checksJs(path.join(root, "none/a.jsx"))).toBe(null);
    expect(compiler.checksJs(path.join(root, "ts/src/a.jsx"))).toBe(true);
    expect(() => compiler.setConfigRoots("nope")).toThrow(/expects arrays/);
    expect(() => compiler.setConfigRoots([root], "nope")).toThrow(/expects arrays/);
    // Outside a repository the search cannot be complete: `none/` alone is not proven.
    compiler.setConfigRoots([path.join(root, "none")]);
    expect(compiler.checksJs(path.join(root, "none/a.jsx"))).toBe(null);
  });

  test("a live host proves unchecked only where it observes the whole search", () => {
    // A dev server whose root is `off/sub`: edits elsewhere in the repository are not heard.
    compiler.setConfigRoots([path.join(root, "off")], [path.join(root, "off/sub")]);
    expect(compiler.checksJs(path.join(root, "off/sub/b.jsx"))).toBe(null);
    compiler.setConfigRoots([path.join(root, "off")], [path.join(root, "off")]);
    expect(compiler.checksJs(path.join(root, "off/sub/b.jsx"))).toBe(false);
  });

  test("prefetchConfigs reads the configs ahead; the answers are the same", () => {
    compiler.setConfigRoots([path.join(root, "off")], [path.join(root, "off")]);
    compiler.prefetchConfigs();
    expect(compiler.checksJs(path.join(root, "off/a.jsx"))).toBe(false);
    // A read under way when a config's event arrives is dropped, never answered from.
    const config = path.join(root, "off/tsconfig.json");
    const before = fs.readFileSync(config, "utf8");
    compiler.setConfigRoots([path.join(root, "off")]);
    compiler.prefetchConfigs();
    fs.writeFileSync(config, `{ "compilerOptions": { "allowJs": true, "checkJs": true } }`);
    compiler.invalidateConfigs([config]);
    expect(compiler.checksJs(path.join(root, "off/a.jsx"))).toBe(true);
    fs.writeFileSync(config, before);
    compiler.invalidateConfigs([config]);
    expect(compiler.checksJs(path.join(root, "off/a.jsx"))).toBe(false);
  });

  test("any JSON file may be a config", () => {
    compiler.setConfigRoots([path.join(root, "off")]);
    const file = path.join(root, "off/a.jsx");
    const project = path.join(root, "off/project.json");
    expect(compiler.checksJs(file)).toBe(false);
    // `tsc -p project.json` checks it: no longer proven unchecked.
    fs.writeFileSync(project, `{ "compilerOptions": { "checkJs": true } }`);
    compiler.invalidateConfigs([project]);
    expect(compiler.checksJs(file)).toBe(null);
    fs.rmSync(project);
    compiler.invalidateConfigs([project]);
    expect(compiler.checksJs(file)).toBe(false);
  });

  test("invalidateConfigs answers whether the configs are read again", () => {
    compiler.setConfigRoots([path.join(root, "off")], [path.join(root, "off")]);
    const file = path.join(root, "off/a.jsx");
    expect(compiler.checksJs(file)).toBe(false);
    // A JSON file that says nothing (a build's output): nothing to read again.
    const data = path.join(root, "off/data.json");
    fs.writeFileSync(data, `{ "a": 1 }`);
    expect(compiler.invalidateConfigs([data])).toBe(false);
    expect(compiler.checksJs(file)).toBe(false);
    // A directory moved in that holds a checking config (one event, for the directory).
    const staged = fs.mkdtempSync(path.join(os.tmpdir(), "checks-js-stage-"));
    fs.writeFileSync(path.join(staged, "tsconfig.jsonc"), `{ "compilerOptions": { "checkJs": true } }`);
    const moved = path.join(root, "off/cfg");
    fs.renameSync(staged, moved);
    expect(compiler.invalidateConfigs([moved])).toBe(true);
    expect(compiler.checksJs(file)).toBe(null);
    // Moved out again.
    fs.rmSync(moved, { recursive: true });
    expect(compiler.invalidateConfigs([moved])).toBe(true);
    expect(compiler.checksJs(file)).toBe(false);
    fs.rmSync(data);
  });

  test("a config edit is read after invalidateConfigs", () => {
    compiler.setConfigRoots([path.join(root, "off")]);
    const config = path.join(root, "off/tsconfig.json");
    const file = path.join(root, "off/a.jsx");
    expect(compiler.checksJs(file)).toBe(false);
    fs.writeFileSync(config, `{ "compilerOptions": { "allowJs": true, "checkJs": true } }`);
    compiler.invalidateConfigs([config]);
    expect(compiler.checksJs(file)).toBe(true);
    fs.writeFileSync(config, `{ "compilerOptions": { "allowJs": true } }`);
    compiler.invalidateConfigs([config]);
    expect(compiler.checksJs(file)).toBe(false);
  });
});
// self-closing-comp:begin
// rule: event-handlers
// Merge gate B3: in a `.jsx` under the project's `checkJs`, TypeScript reports these attributes
// (TS2322 with Solid's JSX types); the compile channel reads `checkJs` and stays silent.
describe("solid/event-handlers", () => {
  const rules = { "solid/event-handlers": "warn" };
  const source = `const h = () => {};\nexport const A = () => <div onclick={h} onDoubleClick={h} onClickCapture={h} />;\n`;
  const codes = (diagnostics) => diagnostics.filter((d) => d.code === "solid/event-handlers").length;
  test("under checkJs: silent in check and transform, DOM and SSR", () => {
    for (const generate of ["dom", "ssr"]) {
      expect(codes(compiler.check(source, { filename: "a.jsx", generate, rules, checkJs: true }))).toBe(0);
      expect(codes(compiler.transform(source, { filename: "a.jsx", generate, checks: rules, checkJs: true }).diagnostics ?? [])).toBe(0);
    }
  });
  test("known unchecked: reported; unknown: silent, as in a checked file", () => {
    for (const generate of ["dom", "ssr"]) {
      expect(codes(compiler.check(source, { filename: "a.jsx", generate, rules, checkJs: false }))).toBe(3);
      expect(codes(compiler.transform(source, { filename: "a.jsx", generate, checks: rules, checkJs: false }).diagnostics ?? [])).toBe(3);
      expect(codes(compiler.check(source, { filename: "a.jsx", generate, rules }))).toBe(0);
      expect(codes(compiler.transform(source, { filename: "a.jsx", generate, checks: rules }).diagnostics ?? [])).toBe(0);
    }
  });
});

describe("solid/no-single-arg-create-effect", () => {
  const rules = { "solid/no-single-arg-create-effect": "warn" };
  const source = `import { createEffect } from "solid-js";\nexport function compute() { createEffect(() => 1); }\n`;
  const codes = (diagnostics) => diagnostics.filter((d) => d.code === "solid/no-single-arg-create-effect").length;
  test("a DOM compile is the client build: reported where TypeScript does not check", () => {
    expect(codes(compiler.check(source, { filename: "a.jsx", rules, checkJs: false }))).toBe(1);
    expect(codes(compiler.transform(source, { filename: "a.jsx", checks: rules, checkJs: false }).diagnostics ?? [])).toBe(1);
    // TypeScript's TS2554 there.
    expect(codes(compiler.check(source, { filename: "a.jsx", rules, checkJs: true }))).toBe(0);
    expect(codes(compiler.check(source, { filename: "a.tsx", rules, checkJs: false }))).toBe(0);
    // Unknown coverage: silent.
    expect(codes(compiler.check(source, { filename: "a.jsx", rules }))).toBe(0);
  });
  test("an SSR compile is the server build, whose solid-js runs it", () => {
    expect(codes(compiler.check(source, { filename: "a.jsx", generate: "ssr", rules, checkJs: false }))).toBe(0);
    expect(codes(compiler.transform(source, { filename: "a.jsx", generate: "ssr", checks: rules, checkJs: false }).diagnostics ?? [])).toBe(0);
  });
  test("a universal or dynamic compile is its renderer's: where it runs is not known", () => {
    const universal = { generate: "universal", moduleName: "solid-universal" };
    const dynamic = { generate: "dynamic", moduleName: "solid-universal", renderers: [{ name: "dom", moduleName: "@solidjs/web", elements: ["div"] }] };
    for (const options of [universal, dynamic]) {
      expect(codes(compiler.check(source, { filename: "a.jsx", ...options, rules, checkJs: false }))).toBe(0);
      expect(codes(compiler.transform(source, { filename: "a.jsx", ...options, checks: rules, checkJs: false }).diagnostics ?? [])).toBe(0);
    }
    // `@solidjs/signals` has one implementation, which throws in every build.
    const signals = source.replace('"solid-js"', '"@solidjs/signals"');
    for (const options of [universal, dynamic, { generate: "ssr" }, {}]) {
      expect(codes(compiler.check(signals, { filename: "a.jsx", ...options, rules, checkJs: false }))).toBe(1);
    }
  });
});

describe("solid/self-closing-comp", () => {
  const rules = { "solid/self-closing-comp": "warn" };
  test("an empty element self-closes; the output is the same", () => {
    const source = `export const A = (p) => <section class="a">\n  <div></div>\n  <Comp>\n  </Comp>\n  <i> </i>\n  <b {...p}>\n  </b>\n</section>;\n`;
    const diagnostics = compiler.check(source, { filename: "a.jsx", rules });
    // A spread too: whitespace children are none beside it, in every mode.
    expect(diagnostics.map((d) => source.slice(d.start, d.end))).toEqual(["<div>", "<Comp>", "<b {...p}>"]);
    let fixed = source;
    for (const diagnostic of [...diagnostics].reverse()) fixed = apply(fixed, diagnostic.suggestions[0]);
    expect(fixed).toContain("<div />\n  <Comp />\n  <i> </i>\n  <b {...p} />");
    expect(compiler.check(fixed, { filename: "a.jsx", rules })).toEqual([]);
    for (const [generate, hydratable] of [["dom", false], ["dom", true], ["ssr", false], ["ssr", true]]) {
      expect(compiler.transform(fixed, { filename: "a.jsx", generate, hydratable }).code).toBe(
        compiler.transform(source, { filename: "a.jsx", generate, hydratable }).code
      );
    }
  });
});
// self-closing-comp:end

// no-invalid-server-capture: begin
describe("solid/no-invalid-server-capture", () => {
  const source = `export function make(table) {\n  return async (id) => {\n    "use server";\n    return db.get(table, id);\n  };\n}\n`;
  const rules = { "solid/no-invalid-server-capture": "warn" };
  const shown = (diagnostics) => diagnostics.map((d) => [d.code, source.slice(d.start, d.end)]);

  test("check reports every capture at its reference", () => {
    expect(shown(compiler.check(source, { filename: "a.ts", rules }))).toEqual([
      ["solid/no-invalid-server-capture", "table"]
    ]);
  });

  test("one report per channel: the server-function pass its error, the JSX transform the rule", () => {
    for (const mode of ["server", "client"]) {
      expect(() => compiler.transformDirectives(source, { filename: "a.ts", mode })).toThrow(
        /a\.ts:4:19: server functions cannot capture non-top-level variables: `table`/
      );
    }
    const result = compiler.transform(source, { filename: "a.tsx", checks: rules });
    expect(shown(result.diagnostics ?? [])).toEqual([["solid/no-invalid-server-capture", "table"]]);
  });

  test("serverDirective: the directive the host's server-function pass extracts, or none", () => {
    const remote = source.replace('"use server"', '"use remote"');
    const reported = (code, options) =>
      shown(compiler.check(code, { filename: "a.ts", rules, ...options }).map((d) => ({ ...d })));
    expect(reported(remote, {})).toEqual([]);
    expect(reported(remote, { serverDirective: "use remote" })).toEqual([
      ["solid/no-invalid-server-capture", "table"]
    ]);
    expect(reported(source, { serverDirective: "use remote" })).toEqual([]);
    // No pass on the module: the function stays where it is written.
    expect(reported(source, { serverDirective: false })).toEqual([]);
    const transformed = compiler.transform(source, {
      filename: "a.tsx",
      checks: rules,
      serverDirective: false
    });
    expect(transformed.diagnostics ?? []).toEqual([]);
    for (const serverDirective of [true, "", 1]) {
      expect(() => compiler.check(source, { filename: "a.ts", rules, serverDirective })).toThrow(
        /serverDirective/
      );
    }
  });
});
// no-invalid-server-capture: end

// The host render configuration (`render`, and the compile's own mode over it): validated, and
// the premise of `solid/no-react-specific-props` (a DOM or SSR write).
describe("render", () => {
  const rules = { "solid/no-react-specific-props": "warn" };
  const source = `export const A = () => <div className="a" />;\n`;
  test("validated", () => {
    const ok = { serverRender: true, serverRuntime: "workerd", aliases: [{ find: "~", replacement: "/src" }] };
    expect(() => compiler.check(source, { filename: "a.tsx", rules, render: ok })).not.toThrow();
    expect(() => compiler.check(source, { filename: "a.tsx", rules, render: { nope: 1 } })).toThrow(/unknown `render` option `nope`/);
    expect(() => compiler.check(source, { filename: "a.tsx", rules, render: { serverRender: "yes" } })).toThrow(/serverRender` must be boolean/);
    // A RegExp `find` (Vite adds `@vite/env` and `@vite/client` ones): kept as present.
    const mixed = { aliases: [{ find: /^@vite\/env/, replacement: "/env" }, { find: "~", replacement: "/src" }] };
    expect(() => compiler.check(source, { filename: "a.tsx", rules, render: mixed })).not.toThrow();
    expect(() => compiler.check(source, { filename: "a.tsx", rules, render: { aliases: [{ find: 1, replacement: "y" }] } })).toThrow(/render.aliases/);
    expect(() => compiler.check(source, { filename: "a.tsx", rules, render: { aliases: [{ find: "~", replacement: () => "y" }] } })).toThrow(/render.aliases/);
  });
  test("the compile's output mode decides", () => {
    const count = (options) => compiler.check(source, { filename: "a.tsx", rules, ...options }).length;
    expect(count({ generate: "dom" })).toBe(1);
    expect(count({ generate: "ssr" })).toBe(1);
    expect(count({ generate: "universal", moduleName: "my-renderer" })).toBe(0);
    expect(count({ generate: "dom", render: { serverRender: true } })).toBe(1);
  });
});

// imports:begin
describe("solid/imports", () => {
  test("decided from the project's summaries: nothing without a project host", () => {
    const rules = { "solid/imports": "warn" };
    const source = `import { For, createSignal } from "@solidjs/web";\nimport { useHead } from "solid-js";\nexport const a = [For, createSignal, useHead];\n`;
    for (const filename of ["a.jsx", "a.tsx"]) {
      expect(compiler.check(source, { filename, rules })).toEqual([]);
      expect(compiler.check(`// @ts-nocheck\n${source}`, { filename, rules })).toEqual([]);
    }
  });
});
// imports:end

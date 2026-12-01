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
  "solid/no-destructure",
  "solid/no-react-specific-props",
  "solid/prefer-for",
  "solid/reactivity"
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

  test("every rule reports, in source order, with its id as code", () => {
    const diagnostics = compiler.check(SOURCE, { filename: "list.tsx" });
    expect(diagnostics.map((d) => [d.code, SOURCE.slice(d.start, d.end)])).toEqual([
      ["solid/no-destructure", "{ name }"],
      ["solid/no-react-specific-props", 'className="title"'],
      ["solid/components-return-once", "return null;"],
      ["solid/reactivity", "label"],
      ["solid/prefer-for", "props.items.map((item) => <li>{item}</li>)"]
    ]);
    for (const diagnostic of diagnostics) {
      expect(diagnostic.severity).toBe("warning");
      expect(diagnostic.line).toBeGreaterThan(1);
    }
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
      /unknown lint rule `solid\/nope`/
    );
    expect(() => compiler.check(SOURCE, { rules: { "solid/prefer-for": "on" } })).toThrow(
      /level must be/
    );
    expect(() => compiler.transform(SOURCE, { checks: "yes" })).toThrow(/`checks` option/);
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
      expect(rules).toEqual(
        compiler.check(source, { filename: file, generate }).filter((d) => RULES.includes(d.code))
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
});

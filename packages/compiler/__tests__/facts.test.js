// The facts API (ARCHITECTURE.md D4) as JavaScript reads it: `analyze(code, options)` returns
// the compiler's facts with UTF-16 ranges. Known cases, and over every probe: well-formed
// tables, and agreement with what `transform` emits for the same options.

const fs = require("fs");
const path = require("path");
const compiler = require("../index.js");

const text = (source, fact) => source.slice(fact.start, fact.end);
const find = (source, facts, needle) => {
  const fact = facts.expressions.find((fact) => text(source, fact) === needle);
  if (!fact) throw new Error(`no expression \`${needle}\``);
  return fact;
};

const COUNTER = `import { createSignal } from "solid-js";
const LABEL = "Count";
export function Counter(props) {
  const [count, setCount] = createSignal(0);
  return (
    <section class={props.class} id={LABEL} title="ü→">
      <button onClick={() => setCount(count() + 1)}>{LABEL}: {count()}</button>
      <p>{props.user.name} {/*@static*/ count()}</p>
      <Item value={count()} />
      <For each={props.items}>{(item) => <li>{item}</li>}</For>
    </section>
  );
}
`;

describe("analyze", () => {
  const facts = compiler.analyze(COUNTER, { filename: "counter.tsx" });

  it("is versioned", () => {
    expect(facts.version).toMatch(/^\d+\.\d+$/);
    expect(facts.skipped).toBe(false);
  });

  it("reports a signal read in JSX as tracked, and why", () => {
    const child = facts.expressions.find(
      (fact) => text(COUNTER, fact) === "count()" && fact.role === "child" && !fact.marked
    );
    expect(child).toMatchObject({ reactive: true, evaluation: "effect", tracked: true });
    expect(child.reads).toEqual([
      { start: child.start, end: child.end, kind: "call", root: "count" }
    ]);
  });

  it("reports prop access as tracked", () => {
    expect(find(COUNTER, facts, "props.class")).toMatchObject({
      role: "attribute",
      name: "class",
      evaluation: "effect",
      reads: [expect.objectContaining({ kind: "member", root: "props" })]
    });
    expect(find(COUNTER, facts, "props.items")).toMatchObject({ evaluation: "getter" });
    expect(find(COUNTER, facts, "props.user.name").reads).toHaveLength(1);
  });

  it("reports a module constant as static and folded", () => {
    const id = find(COUNTER, facts, "LABEL");
    expect(id).toMatchObject({ reactive: false, evaluation: "static", value: "Count" });
    const identifier = facts.identifiers.find((fact) => fact.start === id.start);
    expect(identifier).toMatchObject({ name: "LABEL", declared: true, constant: true, value: "Count" });
  });

  it("reports the static marker and handlers as untracked", () => {
    const marked = facts.expressions.find((fact) => fact.marked);
    expect(marked).toMatchObject({ evaluation: "once", tracked: false, reactive: true });
    const handler = facts.expressions.find((fact) => fact.role === "event");
    expect(handler).toMatchObject({ name: "onClick", evaluation: "handler", reads: [] });
  });

  it("classifies elements", () => {
    const kinds = Object.fromEntries(facts.elements.map((fact) => [fact.tag, fact.kind]));
    expect(kinds).toMatchObject({
      section: "native",
      Item: "component",
      For: "built-in",
      li: "native"
    });
    const section = facts.elements[0];
    expect(section).toMatchObject({ root: true, parent: null });
    expect(COUNTER.slice(section.tagStart, section.tagEnd)).toBe("section");
    expect(section.plan).toMatchObject({ layout: "template", trackedAttributes: 1, events: 0 });
  });

  it("reports a shadowed built-in", () => {
    const source = `import { Show } from "./show";\nconst V = <Show when={ok()} />;`;
    const [show] = compiler.analyze(source, { filename: "v.tsx" }).elements;
    expect(show).toMatchObject({ tag: "Show", kind: "component", shadowsBuiltIn: true });
  });

  it("uses UTF-16 offsets", () => {
    const source = `const s = "🎉"; const V = () => <p title="é">{s} {count()}</p>;`;
    const facts = compiler.analyze(source, { filename: "v.tsx" });
    expect(text(source, find(source, facts, "count()"))).toBe("count()");
    expect(find(source, facts, "s").value).toBe("🎉");
  });

  it("reports refresh signatures on request", () => {
    expect(facts.components).toEqual([]);
    expect(facts.refresh).toBeNull();
    const refreshed = compiler.analyze(COUNTER, { filename: "counter.tsx", refresh: true });
    expect(refreshed.refresh).toBe("register");
    const [counter] = refreshed.components;
    expect(counter).toMatchObject({ name: "Counter", declaration: "function" });
    expect(counter.signature).toMatch(/^[0-9a-f]+$/);
    expect(counter.dependencies).toContain("LABEL");
    const code = compiler.transformRefresh(COUNTER, { filename: "counter.tsx" }).code;
    expect(code).toContain(`"${counter.signature}"`);
  });

  it("reports the component-shaped functions", () => {
    const source = `const V = () => <p />; const rows = xs.map((x) => <li>{x}</li>);`;
    expect(compiler.analyze(source, { filename: "v.tsx" }).componentShapes).toEqual([]);
    const { componentShapes } = compiler.analyze(source, {
      filename: "v.tsx",
      componentShapes: true,
    });
    expect(componentShapes.map((shape) => source.slice(shape.start, shape.end))).toEqual([
      "() => <p />",
    ]);
  });

  it("throws what transform throws", () => {
    let error;
    try {
      compiler.analyze("const x = <div>;", { filename: "x.tsx" });
    } catch (caught) {
      error = caught;
    }
    expect(error.code).toBe("solid/parse");
    expect(error.diagnostics[0].code).toBe("solid/parse");
    expect(() => compiler.analyze(COUNTER, { refresh: "yes" })).toThrow(TypeError);
    expect(() => compiler.analyze(COUNTER, { componentShapes: 1 })).toThrow(TypeError);
    expect(() => compiler.analyze(COUNTER, { bogus: true })).toThrow(/unknown option/);
  });

  it("skips what requireImportSource skips", () => {
    const facts = compiler.analyze(COUNTER, { filename: "c.tsx", requireImportSource: "x" });
    expect(facts).toMatchObject({ skipped: true, expressions: [], elements: [] });
  });
});

describe("analyze over the probes", () => {
  const dir = path.join(__dirname, "../../../crates/solid_diff/probes");
  const probes = fs.readdirSync(dir).filter((name) => /\.[jt]sx$/.test(name));

  it("has probes", () => {
    expect(probes.length).toBeGreaterThan(250);
  });

  it("reports well-formed tables that agree with the output", () => {
    let folded = 0;
    for (const name of probes) {
      const source = fs.readFileSync(path.join(dir, name), "utf8");
      const options = { filename: name };
      let facts;
      try {
        facts = compiler.analyze(source, options);
      } catch (error) {
        // `analyze` refuses what `transform` refuses.
        expect(() => compiler.transform(source, options)).toThrow(error.message);
        continue;
      }
      let output;
      try {
        output = compiler.transform(source, options).code;
      } catch {
        // An error only the emit raises (a removed 1.x attribute form): the facts stand.
        continue;
      }
      let previous = -1;
      for (const fact of facts.expressions) {
        expect(fact.start).toBeGreaterThanOrEqual(previous);
        previous = fact.start;
        expect(fact.end).toBeGreaterThan(fact.start);
        expect(fact.element).toBeLessThan(facts.elements.length);
        expect(fact.tracked).toBe(["effect", "getter", "memo"].includes(fact.evaluation));
        for (const read of fact.reads) {
          expect(read.start).toBeGreaterThanOrEqual(fact.start);
          expect(read.end).toBeLessThanOrEqual(fact.end);
        }
        // A folded string is in the output's markup or code.
        if (
          fact.evaluation === "static" &&
          typeof fact.value === "string" &&
          /^[A-Za-z0-9]+$/.test(fact.value)
        ) {
          expect(output).toContain(fact.value);
          folded++;
        }
      }
      for (const element of facts.elements) {
        if (element.parent != null) {
          const parent = facts.elements[element.parent];
          expect(parent.start).toBeLessThanOrEqual(element.start);
          expect(parent.end).toBeGreaterThanOrEqual(element.end);
        }
      }
    }
    expect(folded).toBeGreaterThan(20);
  });
});

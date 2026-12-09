// `solid/validate-jsx-nesting`: the compile's template validation (`solid/invalid-markup`) under
// eslint-plugin-solid's id, in the hosts that check without compiling (`check`); a transform
// reports its own compile error instead.

const compiler = require("../../index.js");

const rules = { "solid/validate-jsx-nesting": "error" };
const shown = (source, diagnostics) =>
  diagnostics.filter((d) => d.code === "solid/validate-jsx-nesting").map((d) => source.slice(d.start, d.end));
const modes = [
  ["dom", false],
  ["dom", true],
  ["ssr", false],
  ["ssr", true],
];

describe("solid/validate-jsx-nesting", () => {
  test("check reports a template every web mode refuses, at its root, with the parser's reading", () => {
    const source = `export const A = () => <p><div /></p>;\nexport const B = () => <table><tr><td /></tr></table>;\n`;
    for (const [generate, hydratable] of modes) {
      const diagnostics = compiler.check(source, { filename: "a.jsx", generate, hydratable, rules });
      expect(shown(source, diagnostics)).toEqual(["<p><div /></p>", "<table><tr><td /></tr></table>"]);
      expect(diagnostics[0].message).toContain("it reads `<p><div></div></p>` as `<p></p><div></div><p></p>`");
      expect(diagnostics.every((d) => d.suggestions.length === 0)).toBe(true);
    }
  });

  test("a transform reports the compile's own error, not the rule", () => {
    const source = `export const A = () => <p><div /></p>;\n`;
    let error;
    try {
      compiler.transform(source, { filename: "a.jsx", checks: rules });
    } catch (caught) {
      error = caught;
    }
    expect(error).toBeInstanceOf(Error);
    const codes = error.diagnostics.map((d) => d.code);
    expect(codes).toContain("solid/invalid-markup");
    expect(codes).not.toContain("solid/validate-jsx-nesting");
  });

  // Review 3 F1: with `requireImportSource` unset the compile builds the template whatever
  // pragma the module holds (`@solidjs/compiler` 2.0.3 prints `<p><div>`), so the rule reports
  // it; with it set, a module naming another source is not compiled, nor checked.
  test("another runtime's pragma: checked unless requireImportSource skips the module", () => {
    const source = `/** @jsxImportSource preact */\nexport const A = () => <p><div /></p>;\n`;
    expect(shown(source, compiler.check(source, { filename: "a.jsx", rules })).length).toBe(1);
    expect(
      shown(source, compiler.check(source, { filename: "a.jsx", requireImportSource: "@solidjs/web", rules }))
    ).toEqual([]);
  });

  test("silent: valid templates, inserted elements, attribute-held parses, universal output", () => {
    for (const source of [
      `export const A = (c) => <p>{c && <div />}</p>;\n`,
      `export const A = () => <table><tbody><tr><td /></tr></tbody></table>;\n`,
      `export const A = () => <math><annotation-xml encoding="text/html"><div /></annotation-xml></math>;\n`,
    ]) {
      expect(shown(source, compiler.check(source, { filename: "a.jsx", rules }))).toEqual([]);
    }
    const source = `export const A = () => <p><div /></p>;\n`;
    expect(
      shown(source, compiler.check(source, { filename: "a.jsx", generate: "universal", moduleName: "r", rules }))
    ).toEqual([]);
  });

  test("a textarea's two holes: the DOM's markers are text there, the server's are not", () => {
    const source = `export const B = (p) => <textarea>{p.a}{p.b}</textarea>;\n`;
    expect(shown(source, compiler.check(source, { filename: "a.jsx", generate: "dom", rules }))).toEqual([
      "<textarea>{p.a}{p.b}</textarea>",
    ]);
    expect(shown(source, compiler.check(source, { filename: "a.jsx", generate: "ssr", rules }))).toEqual([]);
  });
});

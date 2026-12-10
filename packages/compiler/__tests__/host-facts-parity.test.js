// `projectRoot`: the project's own files the lint rules read, as `solid-check` reads its root's
// (one reader, `Config::with_root_facts`). Every case of `tests/host_facts_parity.json` (the
// table `solid-check` is held to in crates/solid_check_cli/tests/cli.rs) through `check`,
// `transform`'s `checks` and a dev project's `transformAsync`: with `projectRoot` what
// `solid-check` reports, without it what a host that read nothing reports.

const fs = require("fs");
const os = require("os");
const path = require("path");
const compiler = require("../index.js");

const TABLE = JSON.parse(
  fs.readFileSync(path.join(__dirname, "../tests/host_facts_parity.json"), "utf8")
);
const RULE = TABLE.rule;

const layouts = [];
function layout(files) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "host-facts-"));
  layouts.push(dir);
  for (const [file, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(dir, file)), { recursive: true });
    fs.writeFileSync(path.join(dir, file), text);
  }
  return dir;
}

afterAll(() => {
  for (const dir of layouts) fs.rmSync(dir, { recursive: true, force: true });
});

// `line:column`, 1-based as `solid-check` prints it (the binding's column is 0-based). A compile
// with no diagnostic has none listed.
const at = (diagnostics) =>
  (diagnostics ?? []).filter((d) => d.code === RULE).map((d) => `${d.line}:${d.column + 1}`);

describe("projectRoot", () => {
  for (const testCase of TABLE.cases) {
    it(testCase.name, async () => {
      const dir = layout(testCase.files);
      const filename = path.join(dir, testCase.module);
      const code = fs.readFileSync(filename, "utf8");
      const rules = { [RULE]: "warn" };
      expect(at(compiler.check(code, { filename, projectRoot: dir, rules }))).toEqual(
        testCase.withRoot
      );
      expect(at(compiler.check(code, { filename, rules }))).toEqual(testCase.withoutRoot);
      // A relative root is the working directory's, as the binding reads it.
      expect(
        at(compiler.check(code, { filename, projectRoot: path.relative(process.cwd(), dir), rules }))
      ).toEqual(testCase.withRoot);
      // The compile's checks read the same facts.
      const compiled = compiler.transform(code, { filename, projectRoot: dir, checks: rules });
      expect(at(compiled.diagnostics)).toEqual(testCase.withRoot);
      const project = compiler.createDevProject(undefined, { projectRoot: dir });
      const recorded = await project.transformAsync(
        code,
        { filename, projectRoot: dir, checks: rules },
        filename
      );
      expect(at(recorded.diagnostics)).toEqual(testCase.withRoot);
    });
  }

  it("is read again after invalidateProjectFacts()", () => {
    const dir = layout(TABLE.cases.find((c) => c.name === "spellcheck, a web app").files);
    const filename = path.join(dir, "src/app.jsx");
    const code = fs.readFileSync(filename, "utf8");
    const check = () =>
      at(compiler.check(code, { filename, projectRoot: dir, rules: { [RULE]: "warn" } }));
    expect(check()).toEqual(["3:28"]);
    fs.writeFileSync(path.join(dir, "index.html"), '<body spellcheck="false"><div id="root"></div></body>\n');
    expect(check()).toEqual(["3:28"]);
    compiler.invalidateProjectFacts();
    expect(check()).toEqual([]);
  });

  it("is read again after projectFileChanged() where the file moves the facts", () => {
    const dir = layout(TABLE.cases.find((c) => c.name === "spellcheck, a web app").files);
    const filename = path.join(dir, "src/app.jsx");
    const code = fs.readFileSync(filename, "utf8");
    const check = () =>
      at(compiler.check(code, { filename, projectRoot: dir, rules: { [RULE]: "warn" } }));
    expect(check()).toEqual(["3:28"]);
    // A module edited whose scan moves nothing: the facts stay.
    const other = path.join(dir, "src/other.js");
    fs.writeFileSync(other, "export const a = 1;\n");
    expect(compiler.projectFileChanged(other, true)).toBe(true);
    expect(check()).toEqual(["3:28"]);
    fs.writeFileSync(other, "export const a = 2;\n");
    expect(compiler.projectFileChanged(other)).toBe(false);
    // Now it may write the mark on an ancestor: read again, silent.
    fs.writeFileSync(other, "export const a = (el) => { el.spellcheck = false; };\n");
    expect(compiler.projectFileChanged(other)).toBe(true);
    expect(check()).toEqual([]);
    fs.writeFileSync(other, "export const a = 3;\n");
    expect(compiler.projectFileChanged(other)).toBe(true);
    expect(check()).toEqual(["3:28"]);
    // A page written: always read again.
    const page = path.join(dir, "index.html");
    fs.writeFileSync(page, '<body spellcheck="false"><div id="root"></div></body>\n');
    expect(compiler.projectFileChanged(page)).toBe(true);
    expect(check()).toEqual([]);
    // A stylesheet created moves nothing (no import landed outside); one gone may be where an
    // import landed: read again. Outside the root, or under node_modules: nothing.
    expect(check()).toEqual([]);
    fs.writeFileSync(path.join(dir, "src/app.css"), "a {}\n");
    expect(compiler.projectFileChanged(path.join(dir, "src/app.css"), true)).toBe(false);
    fs.rmSync(path.join(dir, "src/app.css"));
    expect(compiler.projectFileChanged(path.join(dir, "src/app.css"), true)).toBe(true);
    expect(compiler.projectFileChanged(path.join(dir, "node_modules/x/a.html"))).toBe(false);
    expect(() => compiler.projectFileChanged("")).toThrow(/takes a file path/);
  });

  it("takes render.spellChecker as the project's attestation; the manifests only make it false", () => {
    const web = TABLE.cases.find((c) => c.name === "spellcheck, a web app");
    const extension = TABLE.cases.find((c) => c.name === "spellcheck, a VS Code extension's webview");
    const check = (testCase, options) => {
      const dir = layout(testCase.files);
      const filename = path.join(dir, testCase.module);
      const code = fs.readFileSync(filename, "utf8");
      return at(
        compiler.check(code, {
          filename,
          ...options(dir),
          rules: { [RULE]: "warn" }
        })
      );
    };
    expect(check(web, () => ({ render: { spellChecker: false } }))).toEqual([]);
    expect(check(web, (dir) => ({ projectRoot: dir, render: { spellChecker: true } }))).toEqual([
      "3:28"
    ]);
    expect(
      check(extension, (dir) => ({ projectRoot: dir, render: { spellChecker: true } }))
    ).toEqual([]);
  });

  it("validates the options", () => {
    expect(() => compiler.check("", { projectRoot: 1 })).toThrow(/`projectRoot` option must be/);
    expect(() => compiler.check("", { projectRoot: "" })).toThrow(/`projectRoot` option must be/);
    expect(() => compiler.check("", { render: { spellChecker: "no" } })).toThrow(
      /`render.spellChecker` must be boolean/
    );
    expect(() => compiler.createDevProject(undefined, { projectRoot: 1 })).toThrow(
      /`projectRoot` option must be/
    );
  });
});

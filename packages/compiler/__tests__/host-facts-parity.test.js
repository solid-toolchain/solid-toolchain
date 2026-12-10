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
      // The compile's checks read the same facts; a compile running Solid's JSX transform is
      // Solid's whatever a manifest says (`withRootCompiled`, review 6 B7).
      const compiledRows = testCase.withRootCompiled ?? testCase.withRoot;
      const compiled = compiler.transform(code, { filename, projectRoot: dir, checks: rules });
      expect(at(compiled.diagnostics)).toEqual(compiledRows);
      const project = compiler.createDevProject(undefined, { projectRoot: dir });
      const recorded = await project.transformAsync(
        code,
        { filename, projectRoot: dir, checks: rules },
        filename
      );
      expect(at(recorded.diagnostics)).toEqual(compiledRows);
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

  // Review 6 B11: a page or module stops (or starts) writing `title`, or crosses the size the
  // scan reads. The dev project's `solid/no-accessor-as-prop` reports a function written as
  // `title` (a report base never made) only where no code outside may write it.
  const ACCESSOR = "solid/no-accessor-as-prop";
  const TITLE_APP =
    '// @ts-nocheck\nimport { render } from "@solidjs/web";\nrender(() => <div id="label" title={() => "Save"}>Save</div>, document.getElementById("root"));\n';
  const titlePage = (script) =>
    `<!doctype html><div id="root"></div>${script}<script type="module" src="./src/App.jsx"></script>\n`;
  const titleProject = (files) => {
    const dir = layout({
      ".git/HEAD": "ref: refs/heads/main\n",
      "package.json": JSON.stringify({
        type: "module",
        dependencies: { "solid-js": "2.0.4", "@solidjs/web": "2.0.4" }
      }),
      "src/App.jsx": TITLE_APP,
      ...files
    });
    const filename = path.join(dir, "src/App.jsx");
    const project = compiler.createDevProject(undefined, { projectRoot: dir });
    // The same bytes each time (Vite's warmup): the store's "current" text.
    const titles = async () => {
      await project.transformAsync(TITLE_APP, { generate: "dom", filename, projectRoot: dir }, filename);
      project.drain();
      return (project.diagnostics(filename) ?? []).filter((d) => d.code === ACCESSOR).length;
    };
    return { dir, titles };
  };

  it("a dev project's retransform of the same text reads the facts a file event moved", async () => {
    const writer =
      '<script>queueMicrotask(() => { document.getElementById("label").title = "Save"; });</script>';
    const { dir, titles } = titleProject({ "index.html": titlePage(writer) });
    expect(await titles()).toBe(0);
    const page = path.join(dir, "index.html");
    fs.writeFileSync(page, titlePage(""));
    expect(compiler.projectFileChanged(page)).toBe(true);
    expect(await titles()).toBe(1);
    fs.writeFileSync(page, titlePage(writer));
    expect(compiler.projectFileChanged(page)).toBe(true);
    expect(await titles()).toBe(0);
  });

  it("a module crossing the size the scan reads moves the facts", async () => {
    const { dir, titles } = titleProject({
      "index.html": titlePage(""),
      "src/writer.js": "export const a = 1;\n"
    });
    expect(await titles()).toBe(1);
    // Over 2 MiB the scan reads no part of it: it may write anything.
    const writer = path.join(dir, "src/writer.js");
    fs.writeFileSync(writer, `export const a = 1;\n/*${" ".repeat(2 * 1024 * 1024)}*/\n`);
    expect(compiler.projectFileChanged(writer)).toBe(true);
    expect(await titles()).toBe(0);
    fs.writeFileSync(writer, "export const a = 1;\n");
    expect(compiler.projectFileChanged(writer)).toBe(true);
    expect(await titles()).toBe(1);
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

  // Review 7 B4: what the scan alone knows of the checked module (its imports' landing) is of
  // the text it read from disk. A live text with an import the disk text lacks, or a root that
  // cannot be read, leaves code outside unknown: no report base never made.
  it("a module's live text with an import the scan did not read leaves code outside unknown", async () => {
    const { dir, titles } = titleProject({ "index.html": titlePage("") });
    expect(await titles()).toBe(1);
    const outside = fs.mkdtempSync(path.join(os.tmpdir(), "host-facts-outside-"));
    layouts.push(outside);
    const writer = path.join(outside, "writer.js");
    fs.writeFileSync(
      writer,
      'addEventListener("load", () => { document.getElementById("label").title = "Save"; });\n'
    );
    const filename = path.join(dir, "src/App.jsx");
    // The import after the pragma, which must stay first.
    const live = TITLE_APP.replace(
      "// @ts-nocheck\n",
      `// @ts-nocheck\nimport ${JSON.stringify(path.relative(path.dirname(filename), writer))};\n`
    );
    const project = compiler.createDevProject(undefined, { projectRoot: dir });
    await project.transformAsync(live, { generate: "dom", filename, projectRoot: dir }, filename);
    project.drain();
    expect((project.diagnostics(filename) ?? []).filter((d) => d.code === ACCESSOR)).toEqual([]);
  });

  it("a projectRoot that cannot be read leaves the program unknown", async () => {
    const writer =
      '<script>addEventListener("load", () => { document.getElementById("label").title = "Save"; });</script>';
    const { dir } = titleProject({ "index.html": titlePage(writer) });
    const filename = path.join(dir, "src/App.jsx");
    const titles = async (root) => {
      const project = compiler.createDevProject(undefined, { projectRoot: root });
      await project.transformAsync(TITLE_APP, { generate: "dom", filename, projectRoot: root }, filename);
      project.drain();
      return (project.diagnostics(filename) ?? []).filter((d) => d.code === ACCESSOR).length;
    };
    // The control: the same app under a readable root with no writer reports.
    const { titles: control } = titleProject({ "index.html": titlePage("") });
    expect(await control()).toBe(1);
    expect(await titles(dir)).toBe(0);
    expect(await titles(path.join(dir, "missing"))).toBe(0);
  });

  // Review 7 B12: a module replaced by a link (the scan reads none) moves the facts, and a
  // write through the link is then never trusted.
  it("a module replaced by a symbolic link moves the facts", () => {
    const ENUMERATED = "solid/no-boolean-enumerated-attribute";
    const aria =
      '// @ts-nocheck\nimport { render } from "@solidjs/web";\nrender(() => <button id="label" aria-pressed={true}>Save</button>, document.getElementById("root"));\n';
    const dir = layout({
      ".git/HEAD": "ref: refs/heads/main\n",
      "App.jsx": aria,
      "writer.js": "export {};\n",
      "index.html":
        '<!doctype html><div id="root"></div><script type="module" src="./writer.js"></script><script type="module" src="./App.jsx"></script>\n'
    });
    const outside = fs.mkdtempSync(path.join(os.tmpdir(), "host-facts-outside-"));
    layouts.push(outside);
    const filename = path.join(dir, "App.jsx");
    const check = () =>
      compiler
        .transform(aria, {
          filename,
          generate: "dom",
          hydratable: false,
          projectRoot: dir,
          checks: { [ENUMERATED]: "warn" }
        })
        .diagnostics?.filter((d) => d.code === ENUMERATED).length ?? 0;
    expect(check()).toBe(1);
    const writer = path.join(dir, "writer.js");
    const target = path.join(outside, "writer.js");
    fs.writeFileSync(target, "export {};\n");
    fs.unlinkSync(writer);
    fs.symlinkSync(target, writer);
    expect(compiler.projectFileChanged(writer, false)).toBe(true);
    fs.writeFileSync(
      target,
      'addEventListener("load", () => { document.getElementById("label").ariaPressed = "true"; });\n'
    );
    compiler.projectFileChanged(target, false);
    expect(check()).toBe(0);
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

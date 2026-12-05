// The binding's `projectTsrxForTypecheck` (the projection parsed and printed once, for hosts
// that want a source map) against the virtual TSX the tsrs content mapper serves (the same
// projection, not reprinted; packages/tsrx-mapper) over every `.tsrx` in the repository: both
// accept and reject the same files, the two texts are the same program (TypeScript ASTs equal
// up to parentheses and formatting), and TypeScript reports the same diagnostics on both.
//
// Needs the mapper binary: `cargo build -p solid_tsrx_mapper` (or SOLID_TSRX_MAPPER_BINARY).
const { execFileSync } = require("child_process");
const fs = require("fs");
const path = require("path");
const ts = require("typescript");
const { projectTsrxForTypecheck } = require("..");

const repository = path.resolve(__dirname, "..", "..", "..");
const launcher = path.join(repository, "packages", "tsrx-mapper", "launcher.mjs");

function tsrxFiles(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (!["node_modules", "target", ".git", ".cache"].includes(entry.name)) tsrxFiles(full, out);
    } else if (entry.name.endsWith(".tsrx")) {
      out.push(full);
    }
  }
  return out;
}

const files = ["conformance", "crates", "packages"]
  .flatMap(dir => tsrxFiles(path.join(repository, dir)))
  .sort();

/** One `--transform` run of the mapper binary over every file: its transform results. */
function mapperResults() {
  const output = execFileSync(process.execPath, [launcher, "--transform", ...files], {
    encoding: "utf8",
    maxBuffer: 1 << 28
  });
  return output.trimEnd().split("\n").map(line => JSON.parse(line));
}

/** The program's shape: node kinds, names and literal values; no parentheses, positions,
 * comments or formatting (the print normalizes those), and JSX text as JSX reads it. */
function shape(code) {
  const file = ts.createSourceFile("virtual.tsx", code, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const out = [];
  const visit = node => {
    if (ts.isParenthesizedExpression(node)) return visit(node.expression);
    if (ts.isJsxText(node)) {
      if (node.containsOnlyTriviaWhiteSpaces) return;
      const lines = node.text.split(/\r\n|[\r\n]/);
      const text = lines
        .map((line, index) => {
          let trimmed = line;
          if (index > 0) trimmed = trimmed.replace(/^[ \t]+/, "");
          if (index < lines.length - 1) trimmed = trimmed.replace(/[ \t]+$/, "");
          return trimmed;
        })
        .filter((line, index) => line || index === 0 || index === lines.length - 1)
        .join(" ");
      out.push(`JsxText:${text}`);
      return;
    }
    const kind = ts.SyntaxKind[node.kind];
    if (ts.isIdentifier(node) || ts.isPrivateIdentifier(node)) out.push(`${kind}:${node.text}`);
    else if (node.kind >= ts.SyntaxKind.FirstLiteralToken && node.kind <= ts.SyntaxKind.LastTemplateToken) {
      out.push(`${kind}:${node.text}`);
    }
    else out.push(kind);
    ts.forEachChild(node, visit);
    out.push(")");
  };
  visit(file);
  return out;
}

/** TypeScript's diagnostics (code and flattened message) for each in-memory file, by name. */
function diagnostics(sources) {
  const options = {
    jsx: ts.JsxEmit.Preserve,
    jsxImportSource: "@solidjs/web",
    module: ts.ModuleKind.ESNext,
    moduleResolution: ts.ModuleResolutionKind.Bundler,
    target: ts.ScriptTarget.ESNext,
    strict: true,
    noEmit: true,
    skipLibCheck: true,
    types: []
  };
  const host = ts.createCompilerHost(options);
  const getSourceFile = host.getSourceFile.bind(host);
  host.fileExists = name => sources.has(name) || ts.sys.fileExists(name);
  host.readFile = name => sources.get(name) ?? ts.sys.readFile(name);
  host.getSourceFile = (name, languageVersion, ...rest) =>
    sources.has(name)
      ? ts.createSourceFile(name, sources.get(name), languageVersion, true, ts.ScriptKind.TSX)
      : getSourceFile(name, languageVersion, ...rest);
  const program = ts.createProgram([...sources.keys()], options, host);
  const byFile = new Map([...sources.keys()].map(name => [name, []]));
  for (const diagnostic of ts.getPreEmitDiagnostics(program)) {
    const list = diagnostic.file && byFile.get(diagnostic.file.fileName);
    if (list) {
      list.push(`TS${diagnostic.code}: ${ts.flattenDiagnosticMessageText(diagnostic.messageText, "\n")}`);
    }
  }
  return byFile;
}

describe("projectTsrxForTypecheck and the tsrs content mapper's virtual text", () => {
  const results = mapperResults();

  test("cover the repository", () => {
    expect(files.length).toBeGreaterThanOrEqual(60);
    expect(results).toHaveLength(files.length);
  });

  test("report the same errors, and project the same program", () => {
    // A module the compiler rejects is its error in both, with the editor recovery's projection
    // where it has one (the mapper's diagnostic is the error without its `(line:column)`).
    let projected = 0;
    let recovered = 0;
    for (const [index, file] of files.entries()) {
      const name = path.relative(repository, file);
      const source = fs.readFileSync(file, "utf8");
      const mapped = results[index];
      let napi;
      try {
        napi = projectTsrxForTypecheck(source, { filename: file });
      } catch (error) {
        expect(mapped.diagnostics, name).toHaveLength(1);
        expect(error.message.startsWith(mapped.diagnostics[0].messageText), name).toBe(true);
        continue;
      }
      if (napi.error === null) {
        expect(mapped.diagnostics ?? [], name).toEqual([]);
        projected++;
      } else {
        expect(mapped.diagnostics, name).toHaveLength(1);
        expect(napi.error.startsWith(mapped.diagnostics[0].messageText), name).toBe(true);
        recovered++;
      }
      expect(shape(mapped.text), name).toEqual(shape(napi.code));
    }
    expect(projected).toBeGreaterThan(60);
    expect(recovered).toBeGreaterThan(0);
  }, 20_000);

  test("give TypeScript the same diagnostics", () => {
    // Both texts of each file side by side in one program (relative imports fail alike).
    const root = path.join(repository, "packages", "compiler", "__tests__", "__virtual-mapper__");
    const sources = new Map();
    const pairs = [];
    for (const [index, file] of files.entries()) {
      const mapped = results[index];
      const source = fs.readFileSync(file, "utf8");
      let napi;
      try {
        napi = projectTsrxForTypecheck(source, { filename: file });
      } catch {
        continue;
      }
      const napiName = path.join(root, `napi${index}`, "input.tsx");
      const mapperName = path.join(root, `mapper${index}`, "input.tsx");
      sources.set(napiName, napi.code);
      sources.set(mapperName, mapped.text);
      pairs.push([path.relative(repository, file), napiName, mapperName]);
    }
    const reported = diagnostics(sources);
    let total = 0;
    for (const [name, napiName, mapperName] of pairs) {
      expect(reported.get(mapperName), name).toEqual(reported.get(napiName));
      total += reported.get(napiName).length;
    }
    // The fixtures are not all type-correct on their own (untyped props, missing modules), so
    // the comparison is not vacuous.
    expect(total).toBeGreaterThan(0);
  }, 20_000);
});

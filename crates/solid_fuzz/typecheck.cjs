"use strict";
// The fix check's type half (crates/solid_fuzz README, "The fix check"): a fix keeps the file
// type-checking where TypeScript accepted the original.
//
// stdin: `{ "cases": [{ "filename", "source", "fixed": [source, ...] }, ...] }`; stdout: one
// array per case, one entry per fixed source: `false` (not compared: the original itself has a
// diagnostic), `null` (accepted) or the fixed source's first diagnostic (`TS<code>
// <line>:<col> <message>`). Every original is checked in one program, then every fixed source
// of an original TypeScript accepts in another: each file a module of its own
// (`moduleDetection: "force"`), under `packages/compiler` so `solid-js` and `@solidjs/web`
// 2.0.4 resolve from its devDependencies, with Solid's JSX types (`jsxImportSource:
// "@solidjs/web"`) and `strict`.

const path = require("path");
const fs = require("fs");
const { compilerDir, requireFromCompiler } = require("../solid_equiv/runner/paths.cjs");

const ts = requireFromCompiler("typescript");

const options = {
  strict: true,
  noEmit: true,
  skipLibCheck: true,
  target: ts.ScriptTarget.ESNext,
  module: ts.ModuleKind.ESNext,
  moduleResolution: ts.ModuleResolutionKind.Bundler,
  moduleDetection: ts.ModuleDetectionKind.Force,
  jsx: ts.JsxEmit.Preserve,
  jsxImportSource: "@solidjs/web",
  lib: ["lib.esnext.d.ts", "lib.dom.d.ts", "lib.dom.iterable.d.ts"],
  types: [],
  allowJs: false
};

// Library files parsed once, shared by both programs.
const shared = new Map();

function check(files) {
  const virtual = new Map(files.map(file => [file.path, file.source]));
  const host = ts.createCompilerHost(options, true);
  const getSourceFile = host.getSourceFile.bind(host);
  host.getSourceFile = (name, language, onError, fresh) => {
    const text = virtual.get(name);
    if (text !== undefined) return ts.createSourceFile(name, text, language, true, kindOf(name));
    let file = shared.get(name);
    if (!file) {
      file = getSourceFile(name, language, onError, fresh);
      if (file) shared.set(name, file);
    }
    return file;
  };
  const fileExists = host.fileExists.bind(host);
  host.fileExists = name => virtual.has(name) || fileExists(name);
  const readFile = host.readFile.bind(host);
  host.readFile = name => virtual.get(name) ?? readFile(name);
  const program = ts.createProgram({ rootNames: [...virtual.keys()], options, host });
  return files.map(file => {
    const source = program.getSourceFile(file.path);
    const found = [...program.getSyntacticDiagnostics(source), ...program.getSemanticDiagnostics(source)];
    if (found.length === 0) return null;
    const first = found[0];
    const at = first.file && first.start !== undefined ? first.file.getLineAndCharacterOfPosition(first.start) : null;
    const where = at ? ` ${at.line + 1}:${at.character + 1}` : "";
    return `TS${first.code}${where} ${ts.flattenDiagnosticMessageText(first.messageText, "\n")}`;
  });
}

function kindOf(name) {
  if (name.endsWith(".tsx")) return ts.ScriptKind.TSX;
  if (name.endsWith(".ts") || name.endsWith(".mts") || name.endsWith(".cts")) return ts.ScriptKind.TS;
  return ts.ScriptKind.Unknown;
}

function main() {
  const input = JSON.parse(fs.readFileSync(0, "utf8"));
  const dir = path.join(compilerDir, "__fix_check__");
  const extension = name => path.extname(name) || ".tsx";
  const originals = input.cases.map((entry, index) => ({
    path: path.join(dir, `case${index}${extension(entry.filename)}`),
    source: entry.source
  }));
  const accepted = check(originals);
  const fixed = [];
  input.cases.forEach((entry, index) => {
    if (accepted[index] !== null) return;
    entry.fixed.forEach((source, at) => {
      fixed.push({ index, at, path: path.join(dir, `case${index}-fix${at}${extension(entry.filename)}`), source });
    });
  });
  const found = fixed.length ? check(fixed) : [];
  const out = input.cases.map(entry => entry.fixed.map(() => false));
  fixed.forEach((file, at) => {
    out[file.index][file.at] = found[at];
  });
  process.stdout.write(JSON.stringify(out));
}

main();

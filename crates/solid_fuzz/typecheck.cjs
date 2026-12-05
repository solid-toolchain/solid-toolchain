"use strict";
// The fix check's type half (crates/solid_fuzz README, "The fix check"): a fix keeps the file
// type-checking where TypeScript accepted the original, under both pinned TypeScripts
// (`typescript` 6.0.3, in process; `typescript7`, 7.0.2's native `tsc`, on files), each with
// `strictNullChecks` on and off.
//
// stdin: `{ "cases": [{ "filename", "source", "fixed": [source, ...] }, ...] }`; stdout: one
// array per case, one entry per fixed source: `false` (not compared: every configuration
// rejects the original), `null` (accepted wherever the original is) or the fixed source's first
// diagnostic under the first configuration that accepts the original and rejects it
// (`TS<code> <line>:<col> <message> (tsc <version>, strictNullChecks <on|off>)`). Per
// configuration, every original is checked in one program, then every fixed source of an
// original it accepts in another: each file a module of its own (`moduleDetection: "force"`),
// under `packages/compiler` so `solid-js` and `@solidjs/web` 2.0.4 resolve from its
// devDependencies, with Solid's JSX types (`jsxImportSource: "@solidjs/web"`), `strict` and `noUncheckedIndexedAccess`.
//
// stdin `{ "pragmas": [{ "filename", "source" }, ...] }`: whether the two versions' pragma
// scanners agree that TypeScript checks each file (`@ts-nocheck`, `@ts-check`, read from the
// comments before the first token). Each distinct leading comment region (per dialect) is
// probed once: the region, then a statement TypeScript rejects in a checked file (JavaScript
// under `allowJs`, `checkJs` off). stdout: `[{ "index", "ts6": bool, "ts7": bool }]`, one
// entry per file on which they disagree (`ts6`/`ts7`: whether that version checks it).

const path = require("path");
const fs = require("fs");
const { spawnSync } = require("child_process");
const { Worker, isMainThread, parentPort, workerData } = require("worker_threads");
const { compilerDir, requireFromCompiler } = require("../solid_equiv/runner/paths.cjs");

const ts = requireFromCompiler("typescript");
const TS6 = "6.0.3";
const TS7 = "7.0.2";
const ts7Dir = path.dirname(requireFromCompiler.resolve("typescript7/package.json"));
const ts7Version = requireFromCompiler("typescript7/package.json").version;
if (ts.version !== TS6 || ts7Version !== TS7) {
  throw new Error(
    `the type half pins typescript ${TS6} and typescript7 ${TS7}, found ${ts.version} and ${ts7Version}: \`pnpm install\``
  );
}

const base = {
  strict: true,
  // #170: a narrowing a fix loses on an index signature's member shows only here (TS18048).
  noUncheckedIndexedAccess: true,
  noEmit: true,
  skipLibCheck: true,
  target: "esnext",
  module: "esnext",
  moduleResolution: "bundler",
  moduleDetection: "force",
  jsx: "preserve",
  jsxImportSource: "@solidjs/web",
  lib: ["esnext", "dom", "dom.iterable"],
  types: [],
  allowJs: false
};

const CONFIGS = [
  { version: 6, strictNullChecks: true },
  { version: 6, strictNullChecks: false },
  { version: 7, strictNullChecks: true },
  { version: 7, strictNullChecks: false }
];

const describe = config =>
  `tsc ${config.version === 6 ? TS6 : TS7}, strictNullChecks ${config.strictNullChecks ? "on" : "off"}`;

// Library files parsed once, shared by every TypeScript 6 program.
const shared = new Map();

// TypeScript 6, in process, on virtual files: each file's first diagnostic, or null.
function check6(files, extra) {
  const options = ts.convertCompilerOptionsFromJson({ ...base, ...extra }, compilerDir).options;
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
    return {
      code: first.code,
      line: at ? at.line + 1 : 0,
      text: `TS${first.code}${at ? ` ${at.line + 1}:${at.character + 1}` : ""} ${ts.flattenDiagnosticMessageText(first.messageText, "\n")}`
    };
  });
}

// TypeScript 7's `tsc` on the files written to a scratch directory under packages/compiler's
// node_modules (so its packages resolve as from packages/compiler): each file's first
// diagnostic, or null.
function check7(files, extra) {
  const dir = fs.mkdtempSync(path.join(compilerDir, "node_modules", ".cache-fix-check-"));
  try {
    const names = files.map((file, index) => `f${index}${path.extname(file.path)}`);
    files.forEach((file, index) => fs.writeFileSync(path.join(dir, names[index]), file.source));
    fs.writeFileSync(
      path.join(dir, "tsconfig.json"),
      JSON.stringify({ compilerOptions: { ...base, ...extra }, files: names })
    );
    const run = spawnSync(process.execPath, [path.join(ts7Dir, "bin/tsc"), "-p", "tsconfig.json", "--pretty", "false"], {
      cwd: dir,
      encoding: "utf8",
      maxBuffer: 1 << 30
    });
    if (run.error) throw run.error;
    const first = new Map();
    let last = null;
    for (const line of run.stdout.split("\n")) {
      const match = /^(.+?)\((\d+),(\d+)\): error TS(\d+): (.*)$/.exec(line);
      if (match) {
        const [, file, row, column, code, message] = match;
        last = first.has(file) ? null : { code: Number(code), line: Number(row), text: `TS${code} ${row}:${column} ${message}` };
        if (last) first.set(file, last);
      } else if (line.startsWith("  ") && last) {
        last.text += `\n${line.trim()}`;
      } else if (/^error TS\d+/.test(line) || (line.trim() && !line.startsWith("  "))) {
        throw new Error(`tsc ${TS7}: ${line}\n${run.stdout}${run.stderr}`);
      }
    }
    if (run.status !== 0 && first.size === 0) {
      throw new Error(`tsc ${TS7} failed (exit ${run.status}): ${run.stdout}${run.stderr}`);
    }
    return names.map(name => first.get(name) ?? null);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

function check(config, files, extra = {}) {
  if (files.length === 0) return [];
  const options = { strictNullChecks: config.strictNullChecks, ...extra };
  return config.version === 6 ? check6(files, options) : check7(files, options);
}

function kindOf(name) {
  if (name.endsWith(".tsx")) return ts.ScriptKind.TSX;
  if (name.endsWith(".ts") || name.endsWith(".mts") || name.endsWith(".cts")) return ts.ScriptKind.TS;
  if (name.endsWith(".jsx")) return ts.ScriptKind.JSX;
  if (name.endsWith(".js") || name.endsWith(".mjs") || name.endsWith(".cjs")) return ts.ScriptKind.JS;
  return ts.ScriptKind.Unknown;
}

const dir = path.join(compilerDir, "__fix_check__");
const extension = name => path.extname(name) || ".tsx";

// One configuration's verdicts: per case, `null` where it rejects the original, else per fixed
// source `null` (accepted) or its first diagnostic.
function configVerdicts(config, cases) {
  const originals = cases.map((entry, index) => ({
    path: path.join(dir, `case${index}${extension(entry.filename)}`),
    source: entry.source
  }));
  const accepted = check(config, originals);
  const fixed = [];
  const out = cases.map((entry, index) => (accepted[index] === null ? entry.fixed.map(() => null) : null));
  cases.forEach((entry, index) => {
    if (accepted[index] !== null) return;
    entry.fixed.forEach((source, at) => {
      fixed.push({ index, at, path: path.join(dir, `case${index}-fix${at}${extension(entry.filename)}`), source });
    });
  });
  check(config, fixed).forEach((found, at) => {
    out[fixed[at].index][fixed[at].at] = found ? found.text : null;
  });
  return out;
}

// Every configuration at once, each in a worker thread of its own (TypeScript 6 checks in
// process, single-threaded: the four take the time of the slowest); merged in `CONFIGS`' order,
// so the answer never depends on which finishes first.
async function fixes(cases) {
  const verdicts = await Promise.all(
    CONFIGS.map(
      config =>
        new Promise((resolve, reject) => {
          const worker = new Worker(__filename, { workerData: { config, cases } });
          worker.once("message", resolve);
          worker.once("error", reject);
          worker.once("exit", code => code !== 0 && reject(new Error(`the ${describe(config)} worker exited with ${code}`)));
        })
    )
  );
  // `false` until a configuration accepts the original, then `null` until one rejects a fix.
  const out = cases.map(entry => entry.fixed.map(() => false));
  CONFIGS.forEach((config, at) => {
    verdicts[at].forEach((fixed, index) => {
      if (fixed === null) return;
      fixed.forEach((found, fix) => {
        if (out[index][fix] === false) out[index][fix] = null;
        if (found && typeof out[index][fix] !== "string") out[index][fix] = `${found} (${describe(config)})`;
      });
    });
  });
  return out;
}

// The comments and whitespace before the first token (a `#!` line first): what both versions
// read pragmas from.
function leading(source) {
  let i = source.startsWith("#!") ? source.indexOf("\n") + 1 || source.length : 0;
  for (;;) {
    const rest = source.slice(i);
    const space = /^\s+/u.exec(rest);
    if (space) {
      i += space[0].length;
      continue;
    }
    if (rest.startsWith("//")) {
      const end = rest.indexOf("\n");
      i += end < 0 ? rest.length : end;
      continue;
    }
    if (rest.startsWith("/*")) {
      const end = rest.indexOf("*/", 2);
      i += end < 0 ? rest.length : end + 2;
      continue;
    }
    return source.slice(0, i);
  }
}

function pragmas(files) {
  const regions = new Map();
  files.forEach((file, index) => {
    const ext = extension(file.filename);
    const script = /\.[cm]?jsx?$/.test(ext);
    const region = leading(file.source);
    const key = `${ext}\0${region}`;
    if (!regions.has(key)) {
      const probe = script ? '/** @type {number} */ const pragmaProbe = "";' : 'const pragmaProbe: number = "";';
      regions.set(key, {
        indices: [],
        file: { path: path.join(dir, `pragma${regions.size}${ext}`), source: `${region}\n;${probe}\n` }
      });
    }
    regions.get(key).indices.push(index);
  });
  const probes = [...regions.values()];
  const checks = config => {
    const found = check(config, probes.map(probe => probe.file), { allowJs: true, checkJs: false });
    // Checked: the probe's own line is rejected (TS2322).
    return found.map((first, at) => {
      if (!first) return false;
      const line = probes[at].file.source.split("\n").length - 1;
      return first.code === 2322 && first.line === line;
    });
  };
  const six = checks(CONFIGS[0]);
  const seven = checks(CONFIGS[2]);
  const out = [];
  probes.forEach((probe, at) => {
    if (six[at] === seven[at]) return;
    for (const index of probe.indices) out.push({ index, ts6: six[at], ts7: seven[at] });
  });
  return out.sort((a, b) => a.index - b.index);
}

async function main() {
  const input = JSON.parse(fs.readFileSync(0, "utf8"));
  const out = input.pragmas ? pragmas(input.pragmas) : await fixes(input.cases);
  process.stdout.write(JSON.stringify(out));
}

if (isMainThread) {
  main().catch(error => {
    console.error(error);
    process.exitCode = 1;
  });
} else {
  parentPort.postMessage(configVerdicts(workerData.config, workerData.cases));
}

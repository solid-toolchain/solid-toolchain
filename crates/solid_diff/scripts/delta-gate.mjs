// The delta gate's inputs and its comparison (crates/solid_diff/README.md, "The delta gate"),
// run by delta-gate.sh:
//
//   node delta-gate.mjs inputs <out> <sets> [--rule-tests <dir>]... [--fixes <dir>]...
//   node delta-gate.mjs diff <base report> <head report> <out prefix> [--rule <id>]... [--sets <sets>]
//       [--client-base <report> --client-head <report> [--client-sets <sets>]]
//       [--project-base <report> --project-head <report>] [--typed-base <report> --typed-head <report>]
//       [--hydration-unknown-base <report> --hydration-unknown-head <report>]
//       [--hydratable-base <report> --hydratable-head <report>] [--hydration-sets <sets>]
//   node delta-gate.mjs typed-projects <corpus> <out> --node-modules <dir>
//   node delta-gate.mjs typed <solid-check> <projects> <report> --sources <sources.json>
//
// `inputs` writes the inputs both sides are checked on, once, so the two read the same files:
// `rule-tests/` (every string literal of the rules' tests that may be a module, from each
// revision's `crates/solid_check/tests`, as the fix gate reads them: as TSX, as TSX under
// `// @ts-nocheck`, and as JSX), `fuzz-fixes/` (`crates/solid_fuzz/fixes/` of each revision)
// and `matrix/` (the composition matrix, below). `<sets>`: a comma list of `corpus`,
// `fixtures`, `matrix`.
//
// `diff` reads two `SOLID_DIFF_CHECKS_REPORT` files (crates/solid_diff/tests/checks.rs), and with
// `--client-base`/`--client-head` two `SOLID_DIFF_CHECKS_CLIENT_REPORT` files (the client-host
// pass, over `--client-sets`), with `--project-base`/`--project-head` two
// `SOLID_DIFF_PROJECTS_REPORT` files (tests/projects.rs: the `project` pass over the fixture
// projects, set `projects`; `-` for both compile reports when only the projects ran), with
// `--typed-base`/`--typed-head` two `typed` reports (the `typed-project` pass over the corpus, set
// `typed`: its reports are corpus reports), and prints
// one row per change, labelled by its pass: lost report,
// gained report, changed message, changed span, lost fix, gained fix, changed fix (a fix of the
// same message whose edits differ). It writes `<out prefix>.md` (the table) and
// `<out prefix>.tsv` (the same rows, untruncated), then the per-rule summary (one line per
// rule, set and pass: both sides' totals of reports and fixes, and what was lost, gained or
// changed) to `<out prefix>.summary.tsv`, `.summary.json` and `.summary.md` (for a PR body), and
// prints it. With `--hydration-unknown-*` and `--hydratable-*` (the hydration passes'
// `SOLID_DIFF_CHECKS_HYDRATION_UNKNOWN_REPORT` and `SOLID_DIFF_CHECKS_HYDRATABLE_REPORT` files,
// over `--hydration-sets`), a second section follows, under its own heading, with the same
// table and summary of those passes alone, in `<out prefix>.hydration.md`, `.hydration.tsv` and
// `.hydration.summary.*`: the first section and its files are what they are without it.
// With `--verdicts <ledger> --corpus <dir>` (packages/compiler/corpus/verdicts.tsv and the
// fetched corpus), a last section, `### Corpus verdicts`, reads every corpus report lost or
// gained against the ledger of audited verdicts: per rule and pass, how many FALSE, TRUE,
// TRUE-P, UNSURE and unaudited reports were lost and gained (`<out prefix>.verdicts.tsv`). It
// exits 3 (VERDICT_FAILURE; any other failure exits 1 or 2) when a pass gains a report at a site
// the ledger marks FALSE, or gains a report the ledger has no verdict for in a rule that has
// FALSE rows; nothing else fails it. With `--base-verdicts <ledger>` (the base's), the section
// also lists the rows the head's ledger removes or gives another verdict: the gate reads the
// head's ledger, so a change that edits it is named next to what it gains.
//
// `typed-projects` and `typed`: the typed corpus pass (below, "the typed corpus pass").

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const CORPUS_PREFIX = "packages/compiler/corpus/.cache/";

function main(argv) {
  const [command, ...rest] = argv;
  if (command === "inputs") return inputs(rest);
  if (command === "diff") return diff(rest);
  if (command === "typed-projects") return typedProjects(rest);
  if (command === "typed") return typed(rest);
  console.error("delta-gate.mjs: inputs, diff, typed-projects or typed");
  return 2;
}

// --- inputs ----------------------------------------------------------------------------------

function inputs(args) {
  const [out, sets, ...rest] = args;
  const options = flags(rest);
  const wanted = new Set(sets.split(","));
  fs.rmSync(out, { recursive: true, force: true });
  fs.mkdirSync(out, { recursive: true });
  const counts = {};
  if (wanted.has("fixtures")) {
    counts["rule-tests"] = ruleTests(options["rule-tests"] ?? [], path.join(out, "rule-tests"));
    counts["fuzz-fixes"] = copyFixes(options.fixes ?? [], path.join(out, "fuzz-fixes"));
  }
  if (wanted.has("matrix")) counts.matrix = writeMatrix(path.join(out, "matrix"));
  console.error(`delta gate inputs: ${JSON.stringify(counts)}`);
  return 0;
}

function flags(args) {
  const out = {};
  for (let i = 0; i < args.length; i += 2) {
    const name = args[i].replace(/^--/, "");
    (out[name] ??= []).push(args[i + 1]);
  }
  return out;
}

// The rules' test literals, as `solid_fuzz::fixes::rule_test_cases` reads them: a literal of at
// least 8 characters that writes `<` or `props`, in three variants. A literal that is a
// `format!` template over the file's own string constants (`format!("{STORE}…")`: the module a
// test builds) is also expanded (`expandTemplate`), whatever it writes, so a rule whose tests
// write their modules that way has inputs that import what it reads. Named by the first test file
// (in the order the directories are given: the head's first) that holds it and its FNV-1a hash,
// so the same literal in both revisions is one input.
function ruleTests(dirs, out) {
  fs.mkdirSync(out, { recursive: true });
  const seen = new Set();
  for (const dir of dirs) {
    for (const file of rustFiles(dir)) {
      const text = fs.readFileSync(file, "utf8");
      const stem = path.relative(dir, file).replace(/\.rs$/, "").replaceAll(path.sep, "-");
      const constants = stringConstants(text);
      const literals = [];
      for (const literal of stringLiterals(text)) {
        literals.push({ literal, module: false });
        // A `format!` template over the file's string constants (`{STORE}…{{ … }}`): also
        // the module it formats, which is a module whatever it writes.
        const expanded = expandTemplate(literal, constants);
        if (expanded !== null) literals.push({ literal: expanded, module: true });
      }
      for (const { literal, module } of literals) {
        if (literal.length < 8) continue;
        if (!module && !(literal.includes("<") || literal.includes("props"))) continue;
        if (seen.has(literal)) continue;
        seen.add(literal);
        const name = `${stem}-${fnv(literal).toString(16).padStart(8, "0")}`;
        fs.writeFileSync(path.join(out, `${name}.tsx`), literal);
        fs.writeFileSync(path.join(out, `${name}.nocheck.tsx`), `// @ts-nocheck\n${literal}`);
        fs.writeFileSync(path.join(out, `${name}.jsx`), literal);
      }
    }
  }
  return seen.size * 3;
}

// The string constants of Rust source `text` (`const NAME: &str = "…";`), by name.
function stringConstants(text) {
  const out = new Map();
  for (const match of text.matchAll(/\bconst\s+([A-Za-z_]\w*)\s*:\s*&(?:'static\s+)?str\s*=\s*(?=r#*"|")/g)) {
    const [value] = stringLiterals(text.slice(match.index + match[0].length, match.index + match[0].length + 65536));
    if (value !== undefined) out.set(match[1], value);
  }
  return out;
}

// The text `format!` makes of `literal` where it is a template over `constants` alone: every
// `{NAME}` a constant of the file (at least one), `{{` and `}}` the braces. `null` for anything
// else (a literal with no placeholder, a positional or formatted argument, a lone brace): those
// are kept as written only.
export function expandTemplate(literal, constants) {
  let out = "";
  let substituted = 0;
  for (let i = 0; i < literal.length; i++) {
    const c = literal[i];
    if (c === "{" && literal[i + 1] === "{") {
      out += "{";
      i++;
    } else if (c === "}" && literal[i + 1] === "}") {
      out += "}";
      i++;
    } else if (c === "{") {
      const end = literal.indexOf("}", i);
      const name = end < 0 ? "" : literal.slice(i + 1, end);
      if (!constants.has(name)) return null;
      out += constants.get(name);
      substituted++;
      i = end;
    } else if (c === "}") return null;
    else out += c;
  }
  return substituted > 0 ? out : null;
}

function rustFiles(dir) {
  const out = [];
  const walk = at => {
    let entries;
    try {
      entries = fs.readdirSync(at, { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of entries) {
      const full = path.join(at, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (entry.name.endsWith(".rs")) out.push(full);
    }
  };
  walk(dir);
  return out.sort();
}

function fnv(text) {
  let hash = 0x811c9dc5;
  for (const byte of Buffer.from(text, "utf8")) {
    hash ^= byte;
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash >>> 0;
}

// The string literals of Rust source `text`, escapes decoded (`"…"`, `r"…"`, `r#"…"#`; comments
// and character literals skipped): `solid_fuzz::fixes::string_literals`.
export function stringLiterals(text) {
  const chars = [...text];
  const out = [];
  const identifier = c => c !== undefined && /[\p{L}\p{N}_]/u.test(c);
  let i = 0;
  while (i < chars.length) {
    const c = chars[i];
    const next = chars[i + 1];
    if (c === "/" && next === "/") {
      while (i < chars.length && chars[i] !== "\n") i++;
    } else if (c === "/" && next === "*") {
      let depth = 0;
      while (i < chars.length) {
        if (chars[i] === "/" && chars[i + 1] === "*") {
          depth++;
          i += 2;
        } else if (chars[i] === "*" && chars[i + 1] === "/") {
          depth--;
          i += 2;
          if (depth === 0) break;
        } else i++;
      }
    } else if (c === "r" && (next === '"' || next === "#") && (i === 0 || !identifier(chars[i - 1]))) {
      let j = i + 1;
      let hashes = 0;
      while (chars[j] === "#") {
        hashes++;
        j++;
      }
      if (chars[j] !== '"') {
        i++;
        continue;
      }
      j++;
      const start = j;
      const close = '"' + "#".repeat(hashes);
      while (j < chars.length && chars.slice(j, j + close.length).join("") !== close) j++;
      out.push(chars.slice(start, j).join(""));
      i = j + close.length;
    } else if (c === "'") {
      // A character literal ('x', '\n', '\u{..}') or a lifetime ('a): skip it.
      if (chars[i + 1] === "\\") {
        let j = i + 2;
        while (j < chars.length && chars[j] !== "'") j++;
        i = j + 1;
      } else if (chars[i + 2] === "'") i += 3;
      else i++;
    } else if (c === '"') {
      let j = i + 1;
      let value = "";
      while (j < chars.length && chars[j] !== '"') {
        if (chars[j] === "\\") {
          const escape = chars[j + 1];
          j += 2;
          switch (escape) {
            case "n": value += "\n"; break;
            case "t": value += "\t"; break;
            case "r": value += "\r"; break;
            case "0": value += "\0"; break;
            case "\\": value += "\\"; break;
            case '"': value += '"'; break;
            case "'": value += "'"; break;
            case "x": value += String.fromCharCode(parseInt(chars.slice(j, j + 2).join(""), 16)); j += 2; break;
            case "u": {
              const end = chars.indexOf("}", j);
              value += String.fromCodePoint(parseInt(chars.slice(j + 1, end).join(""), 16));
              j = end + 1;
              break;
            }
            case "\n":
              // A line continuation: the line break and the next line's leading whitespace.
              while (j < chars.length && /\s/.test(chars[j])) j++;
              break;
            default: value += escape;
          }
        } else {
          value += chars[j];
          j++;
        }
      }
      out.push(value);
      i = j + 1;
    } else i++;
  }
  return out;
}

function copyFixes(dirs, out) {
  fs.mkdirSync(out, { recursive: true });
  let count = 0;
  for (const dir of dirs) {
    let names;
    try {
      names = fs.readdirSync(dir);
    } catch {
      continue;
    }
    for (const name of names.sort()) {
      if (!/\.([cm]?[jt]s|[jt]sx)$/.test(name) || /\.d\.[cm]?ts$/.test(name)) continue;
      const to = path.join(out, name);
      // The head's file wins (it is given first); a file only the base has is kept too.
      if (fs.existsSync(to)) continue;
      fs.copyFileSync(path.join(dir, name), to);
      count++;
    }
  }
  return count;
}

// The composition matrix (research-recurring-failures.md 2.4, IMPLEMENTER-CHECKLIST.md K): a
// leaf `L` whose answer a fact may change, beside a sibling `X`, in the shapes and places where
// a proof about one leaf has changed the answer for its siblings. Deterministic: the same files
// in every run. Each module is one component.
const LEAVES = {
  // A signal whose setter a handler calls.
  reachable: {
    decl: ["const [a, setA] = createSignal(1);"],
    read: "a()",
    write: "setA(2);"
  },
  // A signal whose setter only an uncalled function calls.
  unreachable: {
    decl: ["const [a, setA] = createSignal(1);", "function never() { setA(2); }"],
    read: "a()"
  },
  // A signal no code can write.
  setterless: { decl: ["const [a] = createSignal(1);"], read: "a()" },
  memo: { decl: ["const a = createMemo(() => props.n + 1);"], read: "a()" },
  constant: { decl: ["const a = 1;"], read: "a" }
};

const SIBLINGS = {
  // A signal that changes.
  changing: { decl: ["const [b, setB] = createSignal(2);"], read: "b()", write: "setB(3);" },
  setterless: { decl: ["const [b] = createSignal(2);"], read: "b()" },
  // A derived (function-form) signal: it follows `props.n`.
  derived: { decl: ["const [b] = createSignal(() => props.n * 2);"], read: "b()" },
  // A call the module cannot see into.
  unknown: { decl: [], read: "props.f()" }
};

// Both operand orders of each operator.
const OPERATORS = {
  and: (l, x) => `${l} && ${x}`,
  or: (l, x) => `${l} || ${x}`,
  nullish: (l, x) => `${l} ?? ${x}`,
  conditional: (l, x) => `${l} ? ${x} : 0`,
  plus: (l, x) => `${l} + ${x}`,
  template: (l, x) => `\`\${${l}}-\${${x}}\``
};

function component(leaf, sibling, body, { writesInHandlers = true } = {}) {
  const lines = [
    'import { createMemo, createSignal } from "solid-js";',
    "",
    "export function C(props: { n: number; f: () => number }) {",
    ...[...leaf.decl, ...sibling.decl].map(line => `  ${line}`),
    ...body.map(line => `  ${line}`),
    "}",
    ""
  ];
  let text = lines.join("\n");
  const writes = [leaf.write, sibling.write].filter(Boolean);
  const buttons = writesInHandlers
    ? writes.map(write => `<button onClick={() => { ${write} }} />`).join("")
    : "";
  return text.replaceAll("{WRITES}", buttons);
}

function writeMatrix(out) {
  const files = new Map();
  for (const [leafName, leaf] of Object.entries(LEAVES)) {
    for (const [siblingName, sibling] of Object.entries(SIBLINGS)) {
      const id = `${leafName}-${siblingName}`;
      const l = leaf.read;
      const x = sibling.read;
      const orders = [
        ["lx", l, x],
        ["xl", x, l]
      ];
      // Every operator, both orders, inserted in JSX.
      for (const [operator, shape] of Object.entries(OPERATORS)) {
        for (const [order, first, second] of orders) {
          files.set(
            `jsx/${operator}-${order}/${id}.tsx`,
            component(leaf, sibling, [`return <div>{${shape(first, second)}}{WRITES}</div>;`])
          );
        }
      }
      for (const [order, first, second] of orders) {
        const expression = OPERATORS.and(first, second);
        const conditional = OPERATORS.conditional(first, second);
        // Inside a memo.
        files.set(
          `memo/${order}/${id}.tsx`,
          component(leaf, sibling, [
            `const m = createMemo(() => ${conditional});`,
            "return <div>{m()}{WRITES}</div>;"
          ])
        );
        // As an early return's condition.
        files.set(
          `early-return/${order}/${id}.tsx`,
          component(leaf, sibling, [
            `if (${expression}) return <i>{WRITES}</i>;`,
            "return <div>{WRITES}</div>;"
          ])
        );
        // As a snapshot.
        files.set(
          `snapshot/${order}/${id}.tsx`,
          component(leaf, sibling, [`const s = ${expression};`, "return <div>{s}{WRITES}</div>;"])
        );
        // After a folded `return`: the setters are called only from a function declared (and
        // hoisted) after it, which the returned JSX calls.
        const writes = [leaf.write, sibling.write].filter(Boolean).join(" ");
        files.set(
          `folded-return/${order}/${id}.tsx`,
          component(
            leaf,
            sibling,
            [
              `if (true) return <div onClick={later}>{${OPERATORS.plus(first, second)}}</div>;`,
              `function later() { ${writes} }`
            ],
            { writesInHandlers: false }
          )
        );
        // Beside a dead `false ?` branch: in JSX, and in a memo that reads the first operand
        // and returns the dead branch's alternative.
        files.set(
          `dead-branch/${order}/${id}.tsx`,
          component(leaf, sibling, [`return <div>{false ? ${first} : ${second}}{WRITES}</div>;`])
        );
        files.set(
          `dead-branch-memo/${order}/${id}.tsx`,
          component(leaf, sibling, [
            `const m = createMemo(() => { const v = ${first}; return false ? ${second} : v; });`,
            "return <div>{m()}{WRITES}</div>;"
          ])
        );
      }
    }
  }
  for (const [name, text] of files) {
    const to = path.join(out, name);
    fs.mkdirSync(path.dirname(to), { recursive: true });
    fs.writeFileSync(to, text);
  }
  return files.size;
}

// --- the typed corpus pass -------------------------------------------------------------------

// `typed-projects <corpus> <out> --node-modules <dir>`: each complete checkout of the fetched
// corpus (`<source>@<commit>`) as a project of its own under `<out>`, once (a checkout already
// there is kept: both sides read the same copies). Its files are copied without `.git` and
// `node_modules`; it gets an empty `.git` (a repository root: the project host reads
// `.gitignore` and the Vite config inside one), and `solid-js`, `@solidjs/web` and
// `@solidjs/signals` from `<dir>` (the repository's `packages/compiler/node_modules`: Solid
// 2.0.4), so the type layer resolves Solid's own types. Nothing else is installed: a checkout's
// other packages stay unresolved, on both sides. A copy of a checkout the corpus no longer holds
// is removed.
function typedProjects(args) {
  const [corpus, out, ...rest] = args;
  const options = flags(rest);
  const modules = options["node-modules"]?.[0];
  if (!corpus || !out || !modules) {
    console.error("delta-gate.mjs typed-projects <corpus> <out> --node-modules <dir>");
    return 2;
  }
  fs.mkdirSync(out, { recursive: true });
  let made = 0;
  let kept = 0;
  const names = fs
    .readdirSync(corpus)
    .filter(name => name.includes("@") && fs.existsSync(path.join(corpus, name, ".corpus-complete")))
    .sort();
  // A copy of a checkout the corpus no longer holds (a bump moved its commit): removed, so the
  // pass checks the corpus's checkouts only.
  for (const name of fs.readdirSync(out)) {
    if (!names.includes(name)) fs.rmSync(path.join(out, name), { recursive: true, force: true });
  }
  for (const name of names) {
    const from = path.join(corpus, name);
    const to = path.join(out, name);
    const done = path.join(to, ".git", "typed-project");
    if (fs.existsSync(done)) {
      // Linked again: a reinstall may have moved the packages a kept copy points at (a dangling
      // link leaves Solid's types unresolved on both sides).
      linkSolid(to, modules);
      kept++;
      continue;
    }
    fs.rmSync(to, { recursive: true, force: true });
    fs.cpSync(from, to, {
      recursive: true,
      filter: source => ![".git", "node_modules"].includes(path.basename(source)) || source === from
    });
    linkSolid(to, modules);
    fs.mkdirSync(path.join(to, ".git"), { recursive: true });
    fs.writeFileSync(done, "");
    made++;
  }
  console.error(`delta gate typed projects: ${made} made, ${kept} kept, in ${out}`);
  return 0;
}

// Links Solid's three packages from `modules` into the project `to`'s `node_modules`.
function linkSolid(to, modules) {
  for (const pkg of ["solid-js", "@solidjs/web", "@solidjs/signals"]) {
    const link = path.join(to, "node_modules", pkg);
    fs.mkdirSync(path.dirname(link), { recursive: true });
    try {
      fs.unlinkSync(link);
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
    }
    fs.symlinkSync(fs.realpathSync(path.join(modules, pkg)), link, "dir");
  }
}

// `typed <solid-check> <projects> <report> --sources <sources.json>`:
// the `typed-project` pass. `<solid-check>` (tools/types' `solid_typed` build: the type layer,
// tsrs, in process) checks each project `typed-projects` made, `--format json --no-cache`, with
// `TYPED_CONFIG` and every rule it ships on (`--list-rules`: a rule off in the preset is turned to
// `warn`), as the compile pass runs every rule. Its diagnostics are written as checks.rs's report
// (`typedReport`), keyed as the corpus is (`packages/compiler/corpus/.cache/<source>@<commit>/
// <path>`), so the diff, the summary and the verdict ledger read them as corpus reports. Only
// files the compile pass would read are kept (`keepsTypedPath`). Each project adds a
// `(unchecked-files)` line (`<n> of <m> files left unchecked`), and a project the command line
// could not check an `(unchecked)` one with its error.
const TYPED_CONFIG = { extends: "solid/v2-strict", serverDirective: "use server" };

function typed(args) {
  const [bin, projects, report, ...rest] = args;
  const options = flags(rest);
  const sourcesFile = options.sources?.[0];
  if (!bin || !projects || !report || !sourcesFile) {
    console.error("delta-gate.mjs typed <solid-check> <projects> <report> --sources <sources.json>");
    return 2;
  }
  const includes = new Map(JSON.parse(fs.readFileSync(sourcesFile, "utf8")).sources.map(s => [s.name, s.include]));
  const listed = spawnSync(bin, ["--list-rules"], { encoding: "utf8", maxBuffer: 1 << 26 });
  if (listed.status !== 0) {
    console.error(`delta gate typed: ${bin} --list-rules failed (${listed.status}): ${listed.stderr}`);
    return 1;
  }
  const rules = offShippedRules(listed.stdout);
  const config = path.join(path.dirname(report), "typed-solid-check.json");
  fs.writeFileSync(config, JSON.stringify(TYPED_CONFIG) + "\n");
  const ruleArgs = rules.flatMap(rule => ["--rule", `${rule}=warn`]);
  const text = [];
  for (const name of fs.readdirSync(projects).sort()) {
    const root = path.join(projects, name);
    if (!fs.existsSync(path.join(root, ".git", "typed-project"))) continue;
    const source = name.replace(/@[0-9a-f]+$/, "");
    const run = spawnSync(bin, [".", "--format", "json", "--no-cache", "--config", config, ...ruleArgs], {
      cwd: root,
      encoding: "utf8",
      maxBuffer: 1 << 30
    });
    let json = null;
    try {
      if (run.status === 0 || run.status === 1) json = JSON.parse(run.stdout);
    } catch {
      json = null;
    }
    text.push(typedReport(name, root, json, json ? "" : `exit ${run.status}: ${run.stderr ?? ""}`, file => keepsTypedPath(file, includes.get(source) ?? [""])));
  }
  fs.writeFileSync(report, text.join(""));
  return 0;
}

// The rules `--list-rules` lists as shipped whose `solid/v2-strict` level is off (`-` or `off`):
// the rules the preset leaves out. A line: `<id> <recommended> <typescript> <v2> <v2-strict>
// <status>`, the status `not shipped: <why>` for a rule solid-check does not run.
export function offShippedRules(listing) {
  const out = [];
  for (const line of listing.split("\n")) {
    const cells = line.trim().split(/\s+/);
    if (cells.length < 6 || !/^[\w-]+\/[\w-]+$/.test(cells[0])) continue;
    if (cells[5] === "not" && cells[6] === "shipped:") continue;
    if (cells[4] === "-" || cells[4] === "off") out.push(cells[0]);
  }
  return out;
}

// Whether the typed pass keeps a report on `file` (a path in its checkout): under one of the
// source's `include` prefixes, not a declaration file, and in no directory the compile pass's
// discovery skips (`inputs::walks_directory`: a dot directory, `node_modules`, `dist`, `build`,
// `coverage`, `__*_fixtures__`).
export function keepsTypedPath(file, include) {
  if (!include.some(prefix => file.startsWith(prefix))) return false;
  if (/\.d\.[cm]?ts$/.test(file)) return false;
  const dirs = file.split("/").slice(0, -1);
  return !dirs.some(
    d => d.startsWith(".") || ["node_modules", "dist", "build", "coverage"].includes(d) || (d.startsWith("__") && d.endsWith("_fixtures__"))
  );
}

// A byte offset's 1-based line and column (bytes), as checks.rs's report counts them, from
// `starts` (each line's first byte).
function lineColumn(starts, length, offset) {
  const at = Math.min(offset, length);
  let low = 0;
  let high = starts.length - 1;
  while (low < high) {
    const mid = (low + high + 1) >> 1;
    if (starts[mid] <= at) low = mid;
    else high = mid - 1;
  }
  return [low + 1, at - starts[low] + 1];
}

// One project's report text: `solid-check --format json`'s `json` (`null` with `error` when
// it failed), keyed `packages/compiler/corpus/.cache/<name>/<path>`, the files `keep` keeps.
export function typedReport(name, root, json, error, keep) {
  const key = `${CORPUS_PREFIX}${name}`;
  if (!json) {
    const why = error.trim().replace(/\n/g, "\\n") || "no output";
    return `${key}:1:1 (unchecked)\n  solid-check failed: ${why}\n  > \n  span 1:1-1:1\n`;
  }
  let out = `${key}:1:1 (unchecked-files)\n  ${json.unchecked ?? 0} of ${json.checked ?? 0} files left unchecked (an unattested staticMarker or builtIns)\n  > \n  span 1:1-1:1\n`;
  const files = [...(json.files ?? [])].sort((a, b) => order(a.path, b.path));
  for (const file of files) {
    if (!keep(file.path)) continue;
    let bytes;
    try {
      bytes = fs.readFileSync(path.join(root, file.path));
    } catch {
      bytes = Buffer.alloc(0);
    }
    const starts = [0];
    for (let at = 0; at < bytes.length; at++) if (bytes[at] === 10) starts.push(at + 1);
    const at = offset => lineColumn(starts, bytes.length, offset);
    const diagnostics = [...file.diagnostics].sort((a, b) => a.start - b.start || a.end - b.end || order(a.rule, b.rule));
    for (const d of diagnostics) {
      const [line, column] = at(d.start);
      const [endLine, endColumn] = at(d.end);
      const snippet = bytes.subarray(d.start, Math.max(d.start, d.end)).toString("utf8").split("\n")[0];
      out += `${key}/${file.path}:${line}:${column} ${d.rule}\n  ${d.message.replace(/\n/g, "\\n")}\n  > ${snippet}\n  span ${line}:${column}-${endLine}:${endColumn}\n`;
      for (const s of d.suggestions ?? []) {
        out += `  fix ${s.message.replace(/\n/g, "\\n")}\n`;
        for (const e of s.edits) {
          const [l1, c1] = at(e.start);
          const [l2, c2] = at(e.end);
          out += `    edit ${l1}:${c1}-${l2}:${c2} ${JSON.stringify(e.replacement)}\n`;
        }
      }
    }
  }
  return out;
}

// --- diff ------------------------------------------------------------------------------------

// A report: `<key>:<line>:<column> <rule>`, then the message, `> <span's first line>`,
// `span <range>`, and per suggestion `fix <message>` with its `edit <range> "<text>"` lines.
function parseReport(file) {
  const entries = [];
  let entry = null;
  let fix = null;
  let line = 0;
  for (const text of fs.readFileSync(file, "utf8").split("\n")) {
    if (text === "") continue;
    if (!text.startsWith(" ")) {
      const match = /^(.*):(\d+):(\d+) (\S+)$/.exec(text);
      if (!match) throw new Error(`${file}: not a report line: ${text}`);
      entry = { file: match[1], at: `${match[2]}:${match[3]}`, rule: match[4], message: null, span: "", fixes: [] };
      fix = null;
      line = 0;
      entries.push(entry);
      continue;
    }
    line++;
    if (line === 1) entry.message = text.slice(2);
    else if (text.startsWith("  span ")) entry.span = text.slice(7);
    else if (text.startsWith("  fix ")) {
      fix = { message: text.slice(6), edits: [] };
      entry.fixes.push(fix);
    } else if (text.startsWith("    edit ") && fix) fix.edits.push(text.slice(9));
    // `  > …` (the span's first line) and any line an older report does not write: ignored.
  }
  return entries;
}

const fixText = fix => `${fix.message} [${fix.edits.join("; ")}]`;

function setOf(file) {
  if (file.startsWith(CORPUS_PREFIX)) return "corpus";
  if (file.startsWith("matrix/")) return "matrix";
  if (file.startsWith("projects/")) return "projects";
  return "fixtures";
}

// The passes, in their order: `compile` (the compile API's `check`, no project host) and
// `client-host` (a client-build project host: checks.rs's `client_host_diagnostics`), and
// `project` (`solid-check` over the installed fixture projects: tests/projects.rs), and
// `typed-project` (the types workspace's `solid-check` over each corpus checkout as a project:
// `typed`; its reports are corpus reports).
// The hydration passes, a section of their own: `hydration-unknown` (a host that knows the
// compile but not whether it hydrates: checks.rs's `host_rule_diagnostics`) and `hydratable`
// (the compile API's `check` with `hydratable: true`).
const HYDRATION_PASSES = ["hydration-unknown", "hydratable"];
const PASSES = ["compile", "client-host", "project", "typed-project", ...HYDRATION_PASSES];

// The changes between two reports' entries (already filtered), as rows: `pass` labels them.
// Entries are matched by file, position (the start's line and column) and rule; within one key,
// identical entries cancel (as a multiset: a duplicate cancels one of its twins only), and what
// is left is paired in order (a changed message, span or fix) before the rest is lost or gained.
function changes(baseEntries, headEntries, pass) {
  const group = entries => {
    const out = new Map();
    for (const entry of entries) {
      const key = `${entry.file}\0${entry.at}\0${entry.rule}`;
      if (!out.has(key)) out.set(key, []);
      out.get(key).push(entry);
    }
    return out;
  };
  const base = group(baseEntries);
  const head = group(headEntries);
  const rows = [];
  const row = (entry, kind, before, after) =>
    rows.push({ file: `${entry.file}:${entry.at}`, set: setOf(entry.file), pass, rule: entry.rule, base: before, head: after, kind });
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  // `a` less one copy of each item of `b` it holds, and `b` less the same: the multiset difference.
  const unmatched = (a, b) => {
    const left = [...a];
    const right = [];
    for (const item of b) {
      const at = left.findIndex(other => same(other, item));
      if (at >= 0) left.splice(at, 1);
      else right.push(item);
    }
    return [left, right];
  };
  for (const key of new Set([...base.keys(), ...head.keys()])) {
    // Identical reports cancel out.
    const [before, after] = unmatched(base.get(key) ?? [], head.get(key) ?? []);
    // A report at the same place and of the same rule on both sides: what moved in it.
    while (before.length && after.length) {
      const a = before.shift();
      const b = after.shift();
      if (a.message !== b.message) row(a, "changed message", a.message, b.message);
      else if (a.span !== b.span) row(a, "changed span", a.span, b.span);
      const [lost, gained] = unmatched(a.fixes, b.fixes);
      for (const fix of lost) {
        const changed = gained.findIndex(other => other.message === fix.message);
        if (changed >= 0) {
          row(a, "changed fix", fixText(fix), fixText(gained[changed]));
          gained.splice(changed, 1);
        } else row(a, "lost fix", fixText(fix), "");
      }
      for (const fix of gained) row(a, "gained fix", "", fixText(fix));
    }
    for (const a of before) {
      row(a, "lost report", a.message, "");
      for (const fix of a.fixes) row(a, "lost fix", fixText(fix), "");
    }
    for (const b of after) {
      row(b, "gained report", "", b.message);
      for (const fix of b.fixes) row(b, "gained fix", "", fixText(fix));
    }
  }
  return rows;
}

// The per-rule summary: one line per rule, set and pass that has a report on either side, with
// both sides' totals of reports and fixes and the rows' counts. Every line holds
// `head = base - lost + gained`, for reports and for fixes (a changed fix is neither).
function summarize(sides, rows) {
  const lines = new Map();
  const line = (rule, set, pass) => {
    const key = `${rule}\0${set}\0${pass}`;
    if (!lines.has(key)) {
      lines.set(key, {
        rule, set, pass,
        baseReports: 0, headReports: 0, lostReports: 0, gainedReports: 0,
        baseFixes: 0, headFixes: 0, lostFixes: 0, gainedFixes: 0,
        changed: 0
      });
    }
    return lines.get(key);
  };
  for (const { pass, side, entries } of sides) {
    for (const entry of entries) {
      const l = line(entry.rule, setOf(entry.file), pass);
      l[`${side}Reports`]++;
      l[`${side}Fixes`] += entry.fixes.length;
    }
  }
  const field = {
    "lost report": "lostReports",
    "gained report": "gainedReports",
    "lost fix": "lostFixes",
    "gained fix": "gainedFixes"
  };
  for (const r of rows) line(r.rule, r.set, r.pass)[field[r.kind] ?? "changed"]++;
  const out = [...lines.values()].sort(
    (a, b) =>
      order(a.rule, b.rule) ||
      SETS.indexOf(a.set) - SETS.indexOf(b.set) ||
      PASSES.indexOf(a.pass) - PASSES.indexOf(b.pass)
  );
  for (const l of out) {
    if (
      l.headReports !== l.baseReports - l.lostReports + l.gainedReports ||
      l.headFixes !== l.baseFixes - l.lostFixes + l.gainedFixes
    ) {
      throw new Error(`delta gate: the summary of ${l.rule} (${l.set}, ${l.pass}) does not add up: ${JSON.stringify(l)}`);
    }
  }
  return out;
}

const SETS = ["corpus", "fixtures", "matrix"];
const order = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
const moved = l => l.lostReports + l.gainedReports + l.lostFixes + l.gainedFixes + l.changed > 0;

const SUMMARY_COLUMNS = [
  ["rule", l => l.rule],
  ["set", l => l.set],
  ["pass", l => l.pass],
  ["reports base", l => l.baseReports],
  ["reports head", l => l.headReports],
  ["reports lost", l => l.lostReports],
  ["reports gained", l => l.gainedReports],
  ["fixes base", l => l.baseFixes],
  ["fixes head", l => l.headFixes],
  ["fixes lost", l => l.lostFixes],
  ["fixes gained", l => l.gainedFixes],
  ["changed", l => l.changed]
];

function summaryMarkdown(lines, title) {
  const table = rows => [
    `| ${SUMMARY_COLUMNS.map(([name]) => name).join(" | ")} |`,
    `|---|---|---|${SUMMARY_COLUMNS.slice(3).map(() => "---:").join("|")}|`,
    ...rows.map(l => {
      const cells = SUMMARY_COLUMNS.map(([, get]) => String(get(l)));
      // A count that moved, bold.
      for (const at of [5, 6, 9, 10, 11]) if (cells[at] !== "0") cells[at] = `**${cells[at]}**`;
      return `| ${cells.join(" | ")} |`;
    })
  ];
  const changed = lines.filter(moved);
  const md = [`#### ${title}`, ""];
  if (changed.length) md.push(...table(changed));
  else md.push("No rule's reports or fixes changed.");
  md.push(
    "",
    `<details><summary>All ${lines.length} rule rows (rule × set × pass), the unchanged included</summary>`,
    "",
    ...table(lines),
    "",
    "</details>"
  );
  return md;
}

function summaryText(lines) {
  const header = SUMMARY_COLUMNS.map(([name]) => name);
  const body = lines.map(l => SUMMARY_COLUMNS.map(([, get]) => String(get(l))));
  const widths = header.map((name, at) => Math.max(name.length, ...body.map(cells => cells[at].length)));
  const format = cells =>
    cells.map((cell, at) => (at < 3 ? cell.padEnd(widths[at]) : cell.padStart(widths[at]))).join("  ").trimEnd();
  return [format(header), ...body.map((cells, at) => (moved(lines[at]) ? format(cells) + "  *" : format(cells)))];
}

function diff(args) {
  const [baseFile, headFile, outPrefix, ...rest] = args;
  const options = flags(rest);
  const rules = new Set(options.rule ?? []);
  const sets = new Set((options.sets?.[0] ?? "corpus,fixtures,matrix").split(","));
  // The checks test's sets: every set but the projects and the typed corpus pass.
  const checkSets = new Set([...sets].filter(set => set !== "projects" && set !== "typed"));
  // The client-host pass's sets (default: every set of the checks test).
  const clientSets = new Set((options["client-sets"]?.[0] ?? [...checkSets].join(",")).split(","));
  const reports = [];
  if (baseFile !== "-" && headFile !== "-") reports.push(["compile", baseFile, headFile, checkSets]);
  if (options["client-base"] && options["client-head"]) {
    reports.push(["client-host", options["client-base"][0], options["client-head"][0], clientSets]);
  }
  if (options["project-base"] && options["project-head"]) {
    reports.push(["project", options["project-base"][0], options["project-head"][0], new Set(["projects"])]);
  }
  if (options["typed-base"] && options["typed-head"]) {
    reports.push(["typed-project", options["typed-base"][0], options["typed-head"][0], new Set(["corpus"])]);
  }
  section(reports, rules, outPrefix);
  // The hydration passes (#364): a section and files of their own, after the rest, which they
  // leave as it is without them.
  const hydrationSets = new Set((options["hydration-sets"]?.[0] ?? [...checkSets].join(",")).split(","));
  const hydration = [];
  for (const pass of HYDRATION_PASSES) {
    if (options[`${pass}-base`] && options[`${pass}-head`]) {
      hydration.push([pass, options[`${pass}-base`][0], options[`${pass}-head`][0], hydrationSets]);
    }
  }
  if (hydration.length) {
    process.stdout.write(
      [
        "",
        `${HYDRATION_HEADING}: hydration unknown and \`hydratable: true\` (the \`compile\` pass's is \`hydratable: false\`)`,
        "",
        ""
      ].join("\n")
    );
    section(hydration, rules, `${outPrefix}.hydration`);
  }
  // The corpus verdict ledger (#391): last, over every pass that checked the corpus.
  if (options.verdicts && (sets.has("corpus") || sets.has("typed"))) {
    const passes = [...reports, ...hydration].filter(([, , , within]) => within.has("corpus"));
    return verdictSection(options.verdicts[0], options.corpus?.[0], passes, rules, outPrefix, options["base-verdicts"]?.[0]);
  }
  return 0;
}

// The hydration section's first line on stdout (delta-gate.yml splits the job summary there).
const HYDRATION_HEADING = "### Hydration passes";

// One section of the output: the changed rows of `reports` (each `[pass, base report, head
// report, sets]`), as a table on stdout and in `<out prefix>.md` and `.tsv`, then the per-rule
// summary in `<out prefix>.summary.{tsv,json,md}` and last on stdout.
function section(reports, rules, outPrefix) {
  const keep = (entry, within) => (rules.size === 0 || rules.has(entry.rule)) && within.has(setOf(entry.file));
  const sides = [];
  const rows = [];
  for (const [pass, baseReport, headReport, within] of reports) {
    const baseEntries = parseReport(baseReport).filter(entry => keep(entry, within));
    const headEntries = parseReport(headReport).filter(entry => keep(entry, within));
    sides.push({ pass, side: "base", entries: baseEntries }, { pass, side: "head", entries: headEntries });
    rows.push(...changes(baseEntries, headEntries, pass));
  }
  rows.sort(
    (a, b) =>
      PASSES.indexOf(a.pass) - PASSES.indexOf(b.pass) || order(a.file, b.file) || order(a.rule, b.rule) || order(a.kind, b.kind)
  );
  const tsv = [
    "file\trule\tbase\thead\tkind\tpass",
    ...rows.map(r => [r.file, r.rule, r.base, r.head, r.kind, r.pass].map(cell => cell.replaceAll("\t", " ")).join("\t"))
  ];
  fs.writeFileSync(`${outPrefix}.tsv`, tsv.join("\n") + "\n");
  const cell = text => {
    const points = Array.from(text);
    const short = points.length > 140 ? `${points.slice(0, 137).join("")}…` : text;
    return (short || "—").replaceAll("|", "\\|").replaceAll("`", "'");
  };
  const counts = new Map();
  for (const r of rows) {
    const key = `${r.rule}\0${r.kind}\0${r.pass}`;
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const passes = reports.map(([pass, , , within]) => `${pass} (${[...within].join(", ")})`).join("; ");
  const md = [
    `${rows.length} changed row(s) over ${passes}${rules.size ? ` (rules: ${[...rules].join(", ")})` : ""}.`,
    ""
  ];
  if (rows.length) {
    md.push("| rule | kind | pass | rows |", "|---|---|---|---:|");
    for (const [key, count] of [...counts].sort()) {
      const [rule, kind, pass] = key.split("\0");
      md.push(`| ${rule} | ${kind} | ${pass} | ${count} |`);
    }
    md.push("", "| file | rule | base | head | kind | pass |", "|---|---|---|---|---|---|");
    for (const r of rows) md.push(`| ${cell(r.file)} | ${r.rule} | ${cell(r.base)} | ${cell(r.head)} | ${r.kind} | ${r.pass} |`);
  }
  fs.writeFileSync(`${outPrefix}.md`, md.join("\n") + "\n");
  process.stdout.write(md.join("\n") + "\n");

  // The per-rule summary: `<out>.summary.tsv` and `.json` (machine-readable), `.summary.md` (for
  // a PR body), and on stdout, last.
  const lines = summarize(sides, rows);
  const header = SUMMARY_COLUMNS.map(([name]) => name);
  fs.writeFileSync(
    `${outPrefix}.summary.tsv`,
    [header.join("\t"), ...lines.map(l => SUMMARY_COLUMNS.map(([, get]) => get(l)).join("\t"))].join("\n") + "\n"
  );
  fs.writeFileSync(`${outPrefix}.summary.json`, JSON.stringify({ passes: reports.map(([pass, , , within]) => ({ pass, sets: [...within] })), rules: lines }, null, 2) + "\n");
  const title = `Delta gate: reports and fixes per rule (${passes})`;
  fs.writeFileSync(`${outPrefix}.summary.md`, summaryMarkdown(lines, title).join("\n") + "\n");
  const totals = lines.reduce(
    (sum, l) => ({
      lostReports: sum.lostReports + l.lostReports,
      gainedReports: sum.gainedReports + l.gainedReports,
      lostFixes: sum.lostFixes + l.lostFixes,
      gainedFixes: sum.gainedFixes + l.gainedFixes
    }),
    { lostReports: 0, gainedReports: 0, lostFixes: 0, gainedFixes: 0 }
  );
  process.stdout.write(
    [
      "",
      `Per rule (${passes}): ${lines.filter(moved).length} of ${lines.length} rule row(s) changed; reports lost ${totals.lostReports}, gained ${totals.gainedReports}; fixes lost ${totals.lostFixes}, gained ${totals.gainedFixes} (* marks a changed row).`,
      ...summaryText(lines),
      ""
    ].join("\n")
  );
}

// --- corpus verdicts (#391) ------------------------------------------------------------------

// The ledger (packages/compiler/corpus/verdicts.tsv; its format: packages/compiler/corpus/README.md,
// "Verdicts"): one audited corpus report per row, keyed by its rule, its file (the source's
// name without the pinned commit, then the path in it) and its anchor (`siteOf`: the report's
// text, from its line's start to its span's end, white space normalized), so a row survives a
// corpus bump that moves the line. Rows with one key are reports of one text in one file: they
// share a verdict, which every report at that key gets.
const VERDICTS = ["FALSE", "TRUE", "TRUE-P", "UNSURE"];
const FIX_VERDICTS = ["", "SAFE", "UNSAFE"];
const LEDGER_COLUMNS = ["rule", "file", "anchor", "verdict", "fix", "cause", "note"];
const VERDICT_HEADING = "### Corpus verdicts";
// The exit status of a gain the ledger forbids, told apart from a failure of the script itself.
const VERDICT_FAILURE = 3;

const ANCHOR_LENGTH = 160;
const anchorOf = text => Array.from(text.trim().replace(/\s+/g, " ")).slice(0, ANCHOR_LENGTH).join("").trimEnd();
const siteKey = (rule, file, anchor) => `${rule}\0${file}\0${anchor}`;

function readLedger(file) {
  const rows = [];
  const byKey = new Map();
  let header = null;
  fs.readFileSync(file, "utf8")
    .split("\n")
    .forEach((text, at) => {
      if (text === "" || text.startsWith("#")) return;
      const cells = text.split("\t");
      const where = `${file}:${at + 1}`;
      if (!header) {
        header = cells;
        if (cells.join("\t") !== LEDGER_COLUMNS.join("\t")) {
          throw new Error(`${where}: the header is not ${LEDGER_COLUMNS.join(" ")}`);
        }
        return;
      }
      if (cells.length !== LEDGER_COLUMNS.length) {
        throw new Error(`${where}: ${cells.length} cells, not ${LEDGER_COLUMNS.length}`);
      }
      const [rule, path, anchor, verdict, fix, cause, note] = cells;
      if (!/^[\w-]+\/[\w-]+$/.test(rule)) throw new Error(`${where}: not a rule id: ${rule}`);
      if (!/^[^@/\s]+\/\S/.test(path)) throw new Error(`${where}: not <source>/<path>: ${path}`);
      if (anchor === "" || anchor !== anchorOf(anchor)) throw new Error(`${where}: the anchor is not normalized: ${JSON.stringify(anchor)}`);
      if (!VERDICTS.includes(verdict)) throw new Error(`${where}: the verdict is not one of ${VERDICTS.join(", ")}: ${verdict}`);
      if (!FIX_VERDICTS.includes(fix)) throw new Error(`${where}: the fix verdict is not empty, SAFE or UNSAFE: ${fix}`);
      const key = siteKey(rule, path, anchor);
      const row = { rule, file: path, anchor, verdict, fix, cause, note, line: at + 1 };
      const same = byKey.get(key);
      if (same && same.verdict !== verdict) {
        throw new Error(`${where}: ${same.verdict} at line ${same.line} and ${verdict} here for one site (${rule} ${path} ${anchor})`);
      }
      if (same) same.count++;
      else byKey.set(key, { ...row, count: 1 });
      rows.push(row);
    });
  if (!header) throw new Error(`${file}: no header`);
  return { rows, byKey, falseRules: new Set(rows.filter(r => r.verdict === "FALSE").map(r => r.rule)) };
}

// A corpus report's site: `{ file, anchor }` (the key's file and anchor), from the corpus's file.
// The anchor: the text from the start of the report's line to the end of its span, white space
// normalized, its first ANCHOR_LENGTH characters. The line's start puts a report in its context
// (`const Foo = ({ id }` and not `{ id }` alone); the span's end tells apart reports on lines
// of one text (`return (` 25 times in one file). The report's columns count UTF-8 bytes.
function siteOf(entry, corpus, texts) {
  const relative = entry.file.slice(CORPUS_PREFIX.length);
  const [source, ...rest] = relative.split("/");
  const file = `${source.replace(/@[0-9a-f]+$/, "")}/${rest.join("/")}`;
  if (!texts.has(relative)) {
    let text = null;
    try {
      const bytes = fs.readFileSync(path.join(corpus, relative));
      const starts = [0];
      for (let at = 0; at < bytes.length; at++) if (bytes[at] === 10) starts.push(at + 1);
      text = { bytes, starts };
    } catch {
      // A report on a file the corpus does not hold: its anchor is empty (no ledger row has one).
    }
    texts.set(relative, text);
  }
  const text = texts.get(relative);
  const span = /^(\d+):(\d+)-(\d+):(\d+)$/.exec(entry.span);
  if (!text || !span) return { file, anchor: "" };
  const start = text.starts[Number(span[1]) - 1] ?? text.bytes.length;
  const end = Math.min((text.starts[Number(span[3]) - 1] ?? text.bytes.length) + Number(span[4]) - 1, text.bytes.length);
  return { file, anchor: anchorOf(text.bytes.subarray(start, Math.max(start, end)).toString("utf8")) };
}

// The verdict section: each pass's corpus reports lost and gained, by key (a multiset: a report
// that moves along its line is lost and gained at one key, and nets out), read against the
// ledger. Returns the gate's exit status: VERDICT_FAILURE (3) when a pass gains a FALSE site's
// report, or an unaudited report of a rule with FALSE rows.
function verdictSection(ledgerFile, corpus, passes, rules, outPrefix, baseLedgerFile) {
  const out = ["", `${VERDICT_HEADING} (packages/compiler/corpus/verdicts.tsv)`, ""];
  const print = () => {
    fs.writeFileSync(`${outPrefix}.verdicts.md`, out.slice(1).join("\n") + "\n");
    process.stdout.write(out.join("\n") + "\n");
  };
  if (!corpus || !fs.existsSync(corpus)) {
    out.push("No fetched corpus: the ledger is not read.");
    print();
    return 0;
  }
  const ledger = readLedger(ledgerFile);
  const wanted = rule => rules.size === 0 || rules.has(rule);
  // The base's ledger against the head's: the rows a change removes or gives another verdict.
  const edits = [];
  let baseLedger = null;
  if (baseLedgerFile) {
    try {
      baseLedger = readLedger(baseLedgerFile);
    } catch (error) {
      // The base's ledger only names edits: one this script cannot read does not stop the gate.
      out.push(`The base's ledger does not read (${error.message}): the head's is not compared with it.`, "");
    }
  }
  if (baseLedger) {
    for (const [key, row] of baseLedger.byKey) {
      if (!wanted(row.rule)) continue;
      const now = ledger.byKey.get(key);
      const site = `${row.rule} \`${row.file}\` \`${row.anchor}\``;
      if (!now) edits.push(`${site}: ${row.verdict} ×${row.count} removed`);
      else if (now.verdict !== row.verdict) edits.push(`${site}: ${row.verdict} → ${now.verdict}`);
      else if (now.count < row.count) edits.push(`${site}: ${row.verdict} ×${row.count} → ×${now.count}`);
    }
  }
  const texts = new Map();
  const counts = entries => {
    const map = new Map();
    for (const entry of entries) {
      if (setOf(entry.file) !== "corpus" || !wanted(entry.rule)) continue;
      const { file, anchor } = siteOf(entry, corpus, texts);
      const key = siteKey(entry.rule, file, anchor);
      if (!map.has(key)) map.set(key, []);
      map.get(key).push(entry);
    }
    return map;
  };
  const KINDS = [...VERDICTS, "unaudited"];
  const lines = new Map();
  const failures = [];
  let coverage = null;
  // Per pass, the base's corpus reports the ledger has no row for (a pseudo-rule's line, such as
  // the typed pass's `(unchecked-files)`, left out): what a pass reports that no audit judged.
  const unaudited = [];
  // The typed pass's own health, checked on the head alone (a base equal to the head hides
  // nothing here): a project the head could not check that the base did, and none of the
  // ledger's typed-only rows (`typed pass only` in the note: reports only the type layer makes)
  // reported, which means the type layer resolved nothing (Solid's types unlinked, a broken
  // build that still runs). Either fails the gate.
  const broken = [];
  const typedNotes = [];
  for (const [pass, baseReport, headReport] of passes) {
    if (pass === "typed-project") {
      const unchecked = report =>
        new Map(parseReport(report).filter(e => e.rule === "(unchecked)").map(e => [e.file.slice(CORPUS_PREFIX.length), e.message]));
      const [before, after] = [unchecked(baseReport), unchecked(headReport)];
      for (const [project, why] of after) {
        if (!before.has(project)) broken.push(`${project}: the head's solid-check could not check it, the base's did (${why})`);
      }
      if (after.size) typedNotes.push(`The head's typed pass left ${after.size} project(s) unchecked: ${[...after.keys()].join(", ")}.`);
      const typedOnly = [...ledger.byKey].filter(([, row]) => row.note.startsWith("typed pass only") && wanted(row.rule));
      if (typedOnly.length) {
        const headSites = counts(parseReport(headReport));
        const baseSites = counts(parseReport(baseReport));
        const found = sites => typedOnly.reduce((n, [key, row]) => n + Math.min(row.count, sites.get(key)?.length ?? 0), 0);
        const total = typedOnly.reduce((n, [, row]) => n + row.count, 0);
        const [b, h] = [found(baseSites), found(headSites)];
        typedNotes.push(`The ledger's typed-only rows (reports only the type layer makes) found by the typed pass: base ${b} of ${total}, head ${h} of ${total}.`);
        if (h === 0) broken.push(`the head's typed pass reports none of the ledger's ${total} typed-only row(s): its type layer resolved nothing (Solid's types unlinked, a broken typed build), or a corpus bump moved every row (re-anchor them)`);
      }
    }
    const base = counts(parseReport(baseReport));
    const head = counts(parseReport(headReport));
    let none = 0;
    for (const [key, entries] of base) {
      if (!key.startsWith("(") && !ledger.byKey.has(key)) none += entries.length;
    }
    unaudited.push(`${pass} ${none}`);
    if (!coverage) {
      // The ledger's rows the base reports, on the first pass: a row it does not is fixed, or
      // stale (a corpus bump changed its text).
      const stale = [];
      let found = 0;
      let total = 0;
      for (const [key, row] of ledger.byKey) {
        if (!wanted(row.rule)) continue;
        total += row.count;
        const at = Math.min(row.count, base.get(key)?.length ?? 0);
        found += at;
        if (at < row.count) stale.push(`${row.rule} \`${row.file}\` \`${row.anchor}\` (${row.count - at} of ${row.count})`);
      }
      coverage = { pass, found, total, stale };
    }
    for (const key of new Set([...base.keys(), ...head.keys()])) {
      const before = base.get(key) ?? [];
      const after = head.get(key) ?? [];
      if (before.length === after.length) continue;
      const [rule] = key.split("\0");
      const row = ledger.byKey.get(key);
      const kind = row?.verdict ?? "unaudited";
      const id = `${rule}\0${pass}`;
      if (!lines.has(id)) lines.set(id, { rule, pass, lost: Object.fromEntries(KINDS.map(k => [k, 0])), gained: Object.fromEntries(KINDS.map(k => [k, 0])) });
      const line = lines.get(id);
      if (before.length > after.length) line.lost[kind] += before.length - after.length;
      else {
        const gained = after.length - before.length;
        line.gained[kind] += gained;
        const why =
          kind === "FALSE"
            ? `a report at a site the ledger marks FALSE (${row.cause || "no cause"}; verdicts.tsv:${row.line})`
            : kind === "unaudited" && ledger.falseRules.has(rule)
              ? "a report with no verdict, in a rule with FALSE rows: audit it and add its row"
              : null;
        if (why) {
          const at = after.map(entry => `${entry.file.slice(CORPUS_PREFIX.length)}:${entry.at}`).join(", ");
          failures.push({ rule, pass, gained, at, why });
        }
      }
    }
  }
  const verdictCounts = VERDICTS.map(v => `${ledger.rows.filter(r => r.verdict === v && wanted(r.rule)).length} ${v}`).join(", ");
  out.push(
    `The ledger: ${coverage.total} row(s) (${verdictCounts}); ${coverage.found} of ${coverage.total} found on the base's ${coverage.pass} pass.`,
    "",
    `The base's corpus reports with no ledger row, per pass: ${unaudited.join(", ")}.`
  );
  for (const note of typedNotes) out.push("", note);
  if (coverage.stale.length) {
    out.push(
      "",
      "Rows the base does not report: fixed (keep the row: a change that brings the report back meets it), or moved by a corpus bump (re-anchor the row):",
      ""
    );
    for (const s of coverage.stale.slice(0, 20)) out.push(`- ${s}`);
    if (coverage.stale.length > 20) out.push(`- … ${coverage.stale.length - 20} more`);
  }
  if (edits.length) {
    out.push("", `The head's ledger removes or changes ${edits.length} row(s) of the base's (check each against its evidence):`, "");
    for (const e of edits.slice(0, 40)) out.push(`- ${e}`);
    if (edits.length > 40) out.push(`- … ${edits.length - 40} more`);
  }
  const table = [...lines.values()].sort((a, b) => order(a.rule, b.rule) || PASSES.indexOf(a.pass) - PASSES.indexOf(b.pass));
  const columns = [...KINDS.map(k => `${k} lost`), ...KINDS.map(k => `${k} gained`)];
  const cells = l => [...KINDS.map(k => l.lost[k]), ...KINDS.map(k => l.gained[k])];
  fs.writeFileSync(
    `${outPrefix}.verdicts.tsv`,
    [["rule", "pass", ...columns].join("\t"), ...table.map(l => [l.rule, l.pass, ...cells(l)].join("\t"))].join("\n") + "\n"
  );
  out.push("");
  if (table.length) {
    out.push(
      `Corpus reports lost and gained, by the ledger's verdict (a lost FALSE is precision gained, a lost TRUE recall lost):`,
      "",
      `| rule | pass | ${columns.join(" | ")} |`,
      `|---|---|${columns.map(() => "---:").join("|")}|`,
      ...table.map(l => `| ${l.rule} | ${l.pass} | ${cells(l).map(n => (n ? `**${n}**` : "0")).join(" | ")} |`),
      ""
    );
    for (const pass of new Set(table.map(l => l.pass))) {
      const per = table
        .filter(l => l.pass === pass)
        .map(l => `${l.rule} ${l.lost.FALSE} FALSE, ${l.lost.TRUE} TRUE${l.lost["TRUE-P"] ? `, ${l.lost["TRUE-P"]} TRUE-P` : ""}`);
      out.push(`Ledger rows removed (${pass}): ${per.join("; ")}.`);
    }
    out.push("");
  } else out.push("No corpus report was lost or gained.", "");
  if (failures.length) {
    out.push(`The verdict gate FAILS: ${failures.reduce((n, f) => n + f.gained, 0)} report(s) gained where the ledger forbids it:`, "");
    for (const f of failures) out.push(`- ${f.rule} (${f.pass}) +${f.gained} at ${f.at}: ${f.why}`);
  } else out.push("The verdict gate passes: no report gained at a FALSE site, and none unaudited in a rule with FALSE rows.");
  if (broken.length) {
    out.push("", "The typed pass FAILS its own check (it would compare nothing):", "");
    for (const b of broken) out.push(`- ${b}`);
  }
  print();
  return failures.length || broken.length ? VERDICT_FAILURE : 0;
}

process.exitCode = main(process.argv.slice(2));

// The delta gate's inputs and its comparison (crates/solid_diff/README.md, "The delta gate"),
// run by delta-gate.sh:
//
//   node delta-gate.mjs inputs <out> <sets> [--rule-tests <dir>]... [--fixes <dir>]...
//   node delta-gate.mjs diff <base report> <head report> <out prefix> [--rule <id>]... [--sets <sets>]
//
// `inputs` writes the inputs both sides are checked on, once, so the two read the same files:
// `rule-tests/` (every string literal of the rules' tests that may be a module, from each
// revision's `crates/solid_check/tests`, as the fix gate reads them: as TSX, as TSX under
// `// @ts-nocheck`, and as JSX), `fuzz-fixes/` (`crates/solid_fuzz/fixes/` of each revision)
// and `matrix/` (the composition matrix, below). `<sets>`: a comma list of `corpus`,
// `fixtures`, `matrix`.
//
// `diff` reads two `SOLID_DIFF_CHECKS_REPORT` files (crates/solid_diff/tests/checks.rs) and
// prints one row per change: lost report, gained report, changed message, changed span, lost
// fix, gained fix, changed fix (a fix of the same message whose edits differ). It writes
// `<out prefix>.md` (the table) and `<out prefix>.tsv` (the same rows, untruncated).

import fs from "node:fs";
import path from "node:path";

const CORPUS_PREFIX = "packages/compiler/corpus/.cache/";

function main(argv) {
  const [command, ...rest] = argv;
  if (command === "inputs") return inputs(rest);
  if (command === "diff") return diff(rest);
  console.error("delta-gate.mjs: inputs or diff");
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
// least 8 characters that writes `<` or `props`, in three variants. Named by the first test file
// (in the order the directories are given: the head's first) that holds it and its FNV-1a hash,
// so the same literal in both revisions is one input.
function ruleTests(dirs, out) {
  fs.mkdirSync(out, { recursive: true });
  const seen = new Set();
  for (const dir of dirs) {
    for (const file of rustFiles(dir)) {
      const text = fs.readFileSync(file, "utf8");
      const stem = path.relative(dir, file).replace(/\.rs$/, "").replaceAll(path.sep, "-");
      for (const literal of stringLiterals(text)) {
        if (literal.length < 8 || !(literal.includes("<") || literal.includes("props"))) continue;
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
      if (!/\.(tsx|jsx)$/.test(name)) continue;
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
  return "fixtures";
}

function diff(args) {
  const [baseFile, headFile, outPrefix, ...rest] = args;
  const options = flags(rest);
  const rules = new Set(options.rule ?? []);
  const sets = new Set((options.sets?.[0] ?? "corpus,fixtures,matrix").split(","));
  const keep = entry => (rules.size === 0 || rules.has(entry.rule)) && sets.has(setOf(entry.file));
  const group = entries => {
    const out = new Map();
    for (const entry of entries.filter(keep)) {
      const key = `${entry.file}\0${entry.at}\0${entry.rule}`;
      if (!out.has(key)) out.set(key, []);
      out.get(key).push(entry);
    }
    return out;
  };
  const base = group(parseReport(baseFile));
  const head = group(parseReport(headFile));
  const rows = [];
  const row = (entry, kind, before, after) =>
    rows.push({ file: `${entry.file}:${entry.at}`, rule: entry.rule, base: before, head: after, kind });
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  for (const key of new Set([...base.keys(), ...head.keys()])) {
    const before = [...(base.get(key) ?? [])];
    const after = [...(head.get(key) ?? [])];
    // Identical reports cancel out.
    for (let i = before.length - 1; i >= 0; i--) {
      const at = after.findIndex(other => same(other, before[i]));
      if (at >= 0) {
        before.splice(i, 1);
        after.splice(at, 1);
      }
    }
    // A report at the same place and of the same rule on both sides: what moved in it.
    while (before.length && after.length) {
      const a = before.shift();
      const b = after.shift();
      if (a.message !== b.message) row(a, "changed message", a.message, b.message);
      else if (a.span !== b.span) row(a, "changed span", a.span, b.span);
      const lost = a.fixes.filter(fix => !b.fixes.some(other => same(other, fix)));
      const gained = b.fixes.filter(fix => !a.fixes.some(other => same(other, fix)));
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
  const order = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
  rows.sort((a, b) => order(a.file, b.file) || order(a.rule, b.rule) || order(a.kind, b.kind));
  const tsv = ["file\trule\tbase\thead\tkind", ...rows.map(r => [r.file, r.rule, r.base, r.head, r.kind].map(cell => cell.replaceAll("\t", " ")).join("\t"))];
  fs.writeFileSync(`${outPrefix}.tsv`, tsv.join("\n") + "\n");
  const cell = text => {
    const short = text.length > 140 ? `${text.slice(0, 137)}…` : text;
    return (short || "—").replaceAll("|", "\\|").replaceAll("`", "'");
  };
  const counts = new Map();
  for (const r of rows) {
    const key = `${r.rule}\0${r.kind}`;
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  const md = [
    `${rows.length} changed row(s) over ${[...sets].join(", ")}${rules.size ? ` (rules: ${[...rules].join(", ")})` : ""}.`,
    ""
  ];
  if (rows.length) {
    md.push("| rule | kind | rows |", "|---|---|---:|");
    for (const [key, count] of [...counts].sort()) {
      const [rule, kind] = key.split("\0");
      md.push(`| ${rule} | ${kind} | ${count} |`);
    }
    md.push("", "| file | rule | base | head | kind |", "|---|---|---|---|---|");
    for (const r of rows) md.push(`| ${cell(r.file)} | ${r.rule} | ${cell(r.base)} | ${cell(r.head)} | ${r.kind} |`);
  }
  fs.writeFileSync(`${outPrefix}.md`, md.join("\n") + "\n");
  process.stdout.write(md.join("\n") + "\n");
  return 0;
}

process.exitCode = main(process.argv.slice(2));

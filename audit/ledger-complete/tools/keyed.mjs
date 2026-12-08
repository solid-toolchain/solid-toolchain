// node ledger.mjs <report dir> <ledger.tsv> <corpus dir>
// Keys every corpus report of each pass as delta-gate.mjs does, and writes:
//   <dir>/keyed.json  every corpus report (pass, rule, file, at, anchor, message, fixes, verdict)
//   <dir>/unledgered.tsv  the compile pass's reports with no ledger row (one line per report)
// and prints per rule: reports, ledgered by verdict, unledgered; and the pass differences.
import fs from "node:fs";
import path from "node:path";

const [dir, ledgerFile, corpus] = process.argv.slice(2);
const CORPUS_PREFIX = "packages/compiler/corpus/.cache/";
const ANCHOR_LENGTH = 160;
const anchorOf = text => Array.from(text.trim().replace(/\s+/g, " ")).slice(0, ANCHOR_LENGTH).join("").trimEnd();
const siteKey = (rule, file, anchor) => `${rule}\0${file}\0${anchor}`;

function parseReport(file) {
  const entries = [];
  let entry = null, fix = null, line = 0;
  for (const text of fs.readFileSync(file, "utf8").split("\n")) {
    if (text === "") continue;
    if (!text.startsWith(" ")) {
      const match = /^(.*):(\d+):(\d+) (\S+)$/.exec(text);
      if (!match) throw new Error(`${file}: not a report line: ${text}`);
      entry = { file: match[1], line: +match[2], col: +match[3], rule: match[4], message: null, span: "", fixes: [] };
      fix = null; line = 0; entries.push(entry); continue;
    }
    line++;
    if (line === 1) entry.message = text.slice(2);
    else if (text.startsWith("  span ")) entry.span = text.slice(7);
    else if (text.startsWith("  fix ")) { fix = { message: text.slice(6), edits: [] }; entry.fixes.push(fix); }
    else if (text.startsWith("    edit ") && fix) fix.edits.push(text.slice(9));
  }
  return entries;
}
const texts = new Map();
function siteOf(entry) {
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
    } catch {}
    texts.set(relative, text);
  }
  const text = texts.get(relative);
  const span = /^(\d+):(\d+)-(\d+):(\d+)$/.exec(entry.span);
  if (!text || !span) return { file, anchor: "" };
  const start = text.starts[Number(span[1]) - 1] ?? text.bytes.length;
  const end = Math.min((text.starts[Number(span[3]) - 1] ?? text.bytes.length) + Number(span[4]) - 1, text.bytes.length);
  return { file, anchor: anchorOf(text.bytes.subarray(start, Math.max(start, end)).toString("utf8")) };
}

const ledger = new Map();
const lines = fs.readFileSync(ledgerFile, "utf8").split("\n");
let header = false;
for (const l of lines) {
  if (l === "" || l.startsWith("#")) continue;
  if (!header) { header = true; continue; }
  const [rule, file, anchor, verdict, fix, cause, note] = l.split("\t");
  ledger.set(siteKey(rule, file, anchor), { verdict, fix, cause, note, used: 0 });
}

const passes = { compile: "compile.txt", "client-host": "client.txt", "hydration-unknown": "unknown.txt", hydratable: "hydratable.txt" };
const all = [];
const byPass = {};
for (const [pass, name] of Object.entries(passes)) {
  const p = path.join(dir, name);
  if (!fs.existsSync(p)) continue;
  const es = parseReport(p).filter(e => e.file.startsWith(CORPUS_PREFIX));
  byPass[pass] = es;
  for (const e of es) {
    const s = siteOf(e);
    const row = ledger.get(siteKey(e.rule, s.file, s.anchor));
    all.push({ pass, rule: e.rule, file: s.file, path: e.file.slice(CORPUS_PREFIX.length), line: e.line, col: e.col, span: e.span, anchor: s.anchor, message: e.message, fixes: e.fixes, verdict: row?.verdict ?? null });
  }
}
fs.writeFileSync(path.join(dir, "keyed.json"), JSON.stringify(all, null, 1));

const sig = e => `${e.rule}\0${e.path}\0${e.line}:${e.col}\0${e.span}\0${JSON.stringify(e.fixes)}`;
const compile = all.filter(e => e.pass === "compile");
for (const pass of Object.keys(byPass)) {
  if (pass === "compile") continue;
  const other = all.filter(e => e.pass === pass);
  const a = new Map(); for (const e of compile) a.set(sig(e), (a.get(sig(e)) ?? 0) + 1);
  const b = new Map(); for (const e of other) b.set(sig(e), (b.get(sig(e)) ?? 0) + 1);
  const diff = [];
  for (const [k, n] of a) if ((b.get(k) ?? 0) !== n) diff.push(`only/more in compile: ${k.replace(/\0/g, " | ")}`);
  for (const [k, n] of b) if ((a.get(k) ?? 0) !== n) diff.push(`only/more in ${pass}: ${k.replace(/\0/g, " | ")}`);
  console.log(`${pass}: ${other.length} reports vs compile ${compile.length}; ${diff.length} differences`);
  for (const d of diff.slice(0, 40)) console.log("   ", d.slice(0, 300));
}

const stats = new Map();
for (const e of compile) {
  const s = stats.get(e.rule) ?? { n: 0, fixes: 0, un: 0, v: {} };
  s.n++; if (e.fixes.length) s.fixes++;
  if (e.verdict) s.v[e.verdict] = (s.v[e.verdict] ?? 0) + 1; else s.un++;
  stats.set(e.rule, s);
}
console.log("\nrule\treports\tfixes\tledgered\tunledgered");
for (const [r, s] of [...stats].sort()) console.log(`${r}\t${s.n}\t${s.fixes}\t${JSON.stringify(s.v)}\t${s.un}`);
const un = compile.filter(e => !e.verdict);
fs.writeFileSync(path.join(dir, "unledgered.tsv"), un.map(e => [e.rule, e.file, `${e.line}:${e.col}`, e.anchor, e.fixes.map(f => f.message + " [" + f.edits.join("; ") + "]").join(" || "), e.message].join("\t")).join("\n") + "\n");
// Ledger rows not found on this compile pass
const seen = new Set(compile.map(e => siteKey(e.rule, e.file, e.anchor)));
const missing = [...ledger].filter(([k]) => !seen.has(k));
console.log(`\nledger rows: ${ledger.size}; not reported on compile: ${missing.length}`);
for (const [k, r] of missing) console.log("   ", k.replace(/\0/g, " | "), r.verdict);

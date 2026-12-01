// node measure.mjs <app> <variant...>  -> sizes, initial-route JS, approx template count
import { readdirSync, readFileSync, statSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
const S = '/Users/thomas/dev/scratch-xmod/results';
const [app, ...vs] = process.argv.slice(2);
function walk(d, out = []) { for (const e of readdirSync(d)) { const p = join(d, e); const s = statSync(p); if (s.isDirectory()) walk(p, out); else if (/\.m?js$/.test(e)) out.push(p); } return out; }
const TPL = /[`"'](?:<(?:[a-z][a-z0-9-]*|!--)[\s>/][^`"']*)[`"']/g;
const out = {};
for (const v of vs) {
  const dir = join(S, app, v, 'client'); if (!existsSync(dir)) { out[v] = null; continue; }
  let raw = 0, gz = 0, n = 0, tpl = 0; const files = {};
  for (const f of walk(dir)) { const b = readFileSync(f); const g = gzipSync(b, { level: 9 }).length; raw += b.length; gz += g; n++; const rel = f.slice(dir.length + 1); files[rel] = g; tpl += (b.toString().match(TPL) || []).length; }
  const html = readFileSync(join(dir, 'index.html'), 'utf8');
  const refs = new Set([...html.matchAll(/<(?:script[^>]*src|link[^>]*rel="modulepreload"[^>]*href)="\/?([^"?]+\.m?js)"/g)].map((m) => m[1]));
  const linkRe = /<link[^>]*href="\/?([^"?]+\.m?js)"[^>]*rel="modulepreload"/g; for (const m of html.matchAll(linkRe)) refs.add(m[1]);
  let init = 0, initN = 0; for (const r of refs) if (files[r] !== undefined) { init += files[r]; initN++; }
  out[v] = { n, raw, gz, tpl, init, initN, files };
}
const base = out[vs[0]];
for (const v of vs) { const o = out[v]; if (!o) { console.log(v, 'n/a'); continue; }
  const pc = (a, b) => ((a - b) / b * 100).toFixed(2) + '%';
  console.log(`${app} ${v.padEnd(9)} files ${o.n} raw ${o.raw} gz ${o.gz} (${o.gz - base.gz}, ${pc(o.gz, base.gz)}) init ${o.initN} files gz ${o.init} (${o.init - base.init}, ${pc(o.init, base.init)}) tpl~ ${o.tpl} (${o.tpl - base.tpl})`); }
if (process.env.TOP) { const v = process.env.TOP; const d = []; const strip = (k) => k.replace(/-[\w-]{8}\.js$/, '.js');
  const bm = {}; for (const [k, g] of Object.entries(base.files)) bm[strip(k)] = (bm[strip(k)] ?? 0) + g;
  const vm = {}; for (const [k, g] of Object.entries(out[v].files)) vm[strip(k)] = (vm[strip(k)] ?? 0) + g;
  for (const k of new Set([...Object.keys(bm), ...Object.keys(vm)])) d.push([k, (vm[k] ?? 0) - (bm[k] ?? 0), bm[k] ?? 0]);
  d.sort((a, b) => a[1] - b[1]); for (const x of [...d.slice(0, 12), ...d.slice(-5)]) console.log('  ', x[1], 'of', x[2], x[0]); }

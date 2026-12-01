// node size.mjs <dir> [<dir>...] -> per dir: js files, raw, gzip (sum of per-file gzip -9)
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
function walk(d, out = []) { for (const e of readdirSync(d)) { const p = join(d, e); const s = statSync(p); if (s.isDirectory()) walk(p, out); else if (/\.m?js$/.test(e)) out.push(p); } return out; }
const res = {};
for (const dir of process.argv.slice(2)) {
  let raw = 0, gz = 0, n = 0; const files = {};
  for (const f of walk(dir)) { const b = readFileSync(f); raw += b.length; const g = gzipSync(b, { level: 9 }).length; gz += g; n++; files[f.slice(dir.length + 1)] = [b.length, g]; }
  res[dir] = { n, raw, gz, files };
  console.log(JSON.stringify({ dir, n, raw, gz }));
}
if (process.env.SIZE_OUT) (await import('node:fs')).writeFileSync(process.env.SIZE_OUT, JSON.stringify(res));

import { compile } from 'solid-optimizer';
import { readFileSync } from 'node:fs';
for (const f of process.argv.slice(2)) { const r = compile(readFileSync(f, 'utf8'), { filename: f, report: true }); console.log(f, JSON.stringify(r.skipped)); }

// node show.mjs <file> : the optimizer's output for one module (all passes)
import { compile } from 'solid-optimizer';
import { readFileSync } from 'node:fs';
const f = process.argv[2];
console.log(compile(readFileSync(f, 'utf8'), { filename: f, report: true }).code);

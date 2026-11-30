// Build and dev-transform time of the fixture app (bench/fixture.mjs): this
// plugin on this repository's compiler against the official @solidjs/vite-plugin
// 3.0.1 on the official @solidjs/compiler (the `official-solid-vite-plugin`
// devDependency). Each measurement runs in a fresh Node process; the variants
// alternate within each round; best of ROUNDS (default 5).
//
//   pnpm run build                     # this plugin's dist/
//   node bench/run.mjs [--rounds 5] [--tasks build-client,build-ssr,dev-client,dev-ssr]
import { execFileSync } from 'node:child_process';
import path from 'node:path';
import { writeFixture } from './fixture.mjs';

const arg = (name, fallback) => {
  const index = process.argv.indexOf(`--${name}`);
  return index === -1 ? fallback : process.argv[index + 1];
};
const rounds = Number(arg('rounds', 5));
const tasks = arg('tasks', 'build-client,build-ssr,dev-client,dev-ssr').split(',');
const root = path.join(import.meta.dirname, '.fixture');
const { modules } = writeFixture(root);
console.log(`fixture: ${modules} source modules in ${path.relative(process.cwd(), root)}`);

const measure = (variant, task) =>
  JSON.parse(
    execFileSync(process.execPath, [path.join(import.meta.dirname, 'measure.mjs'), variant, task, root], {
      encoding: 'utf8',
      env: { ...process.env, NODE_ENV: task.startsWith('build') ? 'production' : 'development' },
    }).trim().split('\n').pop(),
  ).ms;

// One warm-up of each, discarded (disk cache, binary load).
for (const task of tasks) for (const variant of ['fork', 'official']) measure(variant, task);

const results = [];
for (const task of tasks) {
  const best = { fork: Infinity, official: Infinity };
  for (let round = 0; round < rounds; round++) {
    for (const variant of round % 2 ? ['official', 'fork'] : ['fork', 'official']) {
      best[variant] = Math.min(best[variant], measure(variant, task));
    }
  }
  const change = ((best.fork - best.official) / best.official) * 100;
  results.push({ task, ...best, change });
  console.log(
    `${task.padEnd(12)} fork ${best.fork.toFixed(0)} ms vs official ${best.official.toFixed(0)} ms (${change >= 0 ? '+' : ''}${change.toFixed(1)}%)`,
  );
}
if (process.argv.includes('--json')) console.log(JSON.stringify({ rounds, modules, results }));

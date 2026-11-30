// Build and dev-transform time of the fixture app (bench/fixture.mjs): this
// plugin on this repository's compiler against the official @solidjs/vite-plugin
// 3.0.1 on the official @solidjs/compiler (the `official-solid-vite-plugin`
// devDependency). Each measurement runs in a fresh Node process; the variants
// alternate within each round; best of ROUNDS (default 5).
//
//   pnpm run build                     # this plugin's dist/
//   node bench/run.mjs [--rounds 5] [--tasks build-client,build-ssr,dev-client,dev-ssr]
//                      [--variants fork,official]   # or fork-cache,fork: the compiler's analysis cache on and off
// Tasks build-app and dev-app run the client and the SSR side in one process (measure.mjs).
import { execFileSync } from 'node:child_process';
import path from 'node:path';
import { writeFixture } from './fixture.mjs';

const arg = (name, fallback) => {
  const index = process.argv.indexOf(`--${name}`);
  return index === -1 ? fallback : process.argv[index + 1];
};
const rounds = Number(arg('rounds', 5));
const tasks = arg('tasks', 'build-client,build-ssr,dev-client,dev-ssr').split(',');
const variants = arg('variants', 'fork,official').split(',');
const root = path.join(import.meta.dirname, '.fixture');
const { modules } = writeFixture(root);
console.log(`fixture: ${modules} source modules in ${path.relative(process.cwd(), root)}`);

const caches = {};
const measure = (variant, task) => {
  const result = JSON.parse(
    execFileSync(process.execPath, [path.join(import.meta.dirname, 'measure.mjs'), variant, task, root], {
      encoding: 'utf8',
      env: {
        ...process.env,
        NODE_ENV: task.startsWith('build') ? 'production' : 'development',
        ...(variant === 'fork-cache' ? { SOLID_COMPILER_CACHE: '1' } : {}),
      },
    }).trim().split('\n').pop(),
  );
  if (result.cache) caches[`${task} ${variant}`] = result.cache;
  return result.ms;
};

// One warm-up of each, discarded (disk cache, binary load).
for (const task of tasks) for (const variant of variants) measure(variant, task);

const results = [];
for (const task of tasks) {
  const [a, b] = variants;
  const best = { [a]: Infinity, [b]: Infinity };
  for (let round = 0; round < rounds; round++) {
    for (const variant of round % 2 ? [b, a] : [a, b]) {
      best[variant] = Math.min(best[variant], measure(variant, task));
    }
  }
  const change = ((best[a] - best[b]) / best[b]) * 100;
  const cache = caches[`${task} ${a}`];
  results.push({ task, ...best, change, cache });
  console.log(
    `${task.padEnd(12)} ${a} ${best[a].toFixed(0)} ms vs ${b} ${best[b].toFixed(0)} ms (${change >= 0 ? '+' : ''}${change.toFixed(1)}%)` +
      (cache ? `; analysis cache ${cache.hits} hits / ${cache.misses} misses` : ''),
  );
}
if (process.argv.includes('--json')) console.log(JSON.stringify({ rounds, modules, results }));

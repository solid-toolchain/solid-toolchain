// node bench.mjs <config.json>
// config: { app, cmd, dists: [..], rounds, variants: {name: envValue}, sizeOnly?, out }
import { execSync, spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync, rmSync, cpSync, existsSync } from 'node:fs';
import { loadavg } from 'node:os';
const cfg = JSON.parse(readFileSync(process.argv[2], 'utf8'));
const names = Object.keys(cfg.variants);
const res = Object.fromEntries(names.map((n) => [n, { wall: [], built: [], opt: [], load: [] }]));
const sizes = {};
for (let round = 0; round < cfg.rounds; round++) {
  const order = round % 2 ? [...names].reverse() : names;
  for (const name of order) {
    if (cfg.pre) execSync(cfg.pre, { cwd: cfg.app, stdio: 'ignore', shell: '/bin/zsh' });
    const load = loadavg()[0];
    const t = performance.now();
    const r = spawnSync('/bin/zsh', ['-c', cfg.cmd], { cwd: cfg.app, env: { ...process.env, SOLID_OPTIMIZER_STATS: '1', SOLID_TOOLCHAIN_OPTIMIZER: cfg.variants[name] }, encoding: 'utf8', maxBuffer: 1 << 28 });
    const wall = performance.now() - t;
    const out = r.stdout + r.stderr;
    if (r.status !== 0) { console.log('FAIL', name, out.slice(-3000)); process.exit(1); }
    const built = [...out.matchAll(/built in ([\d.]+)(m?s)/g)].map((m) => (m[2] === 's' ? +m[1] * 1000 : +m[1]));
    const opt = out.match(/\[solid-optimizer\] modules (\d+), changed (\d+), failed (\d+), compile ([\d.]+) ms/);
    res[name].wall.push(wall); res[name].built.push(built); res[name].load.push(load);
    res[name].opt.push(opt ? { modules: +opt[1], changed: +opt[2], failed: +opt[3], ms: +opt[4] } : null);
    console.log(`round ${round} ${name} wall ${wall.toFixed(0)} built ${built.join('/')} opt ${opt?.slice(1).join('/')} load ${load.toFixed(1)}`);
    if (round === 0 && cfg.keep) {
      sizes[name] = {};
      for (const d of cfg.dists) {
        const dest = `${cfg.out}/${name}/${d.replace(/\//g, '_')}`;
        rmSync(dest, { recursive: true, force: true }); cpSync(`${cfg.app}/${d}`, dest, { recursive: true });
        const s = JSON.parse(execSync(`node /Users/thomas/dev/optexp-scratch/tools/size.mjs ${dest}`, { encoding: 'utf8' }));
        sizes[name][d] = { n: s.n, raw: s.raw, gz: s.gz };
      }
      console.log('  sizes', JSON.stringify(sizes[name]));
    }
  }
}
const stat = (a) => { const s = [...a].sort((x, y) => x - y); return { best: Math.round(s[0]), median: Math.round(s[Math.floor(s.length / 2)]) }; };
const summary = {};
for (const n of names) {
  const envs = res[n].built[0].length;
  summary[n] = { wall: stat(res[n].wall), envs: Array.from({ length: envs }, (_, i) => stat(res[n].built.map((b) => b[i]))), optMs: res[n].opt[0] ? stat(res[n].opt.map((o) => o.ms)) : null, opt: res[n].opt[0], load: stat(res[n].load), sizes: sizes[n] };
}
console.log(JSON.stringify(summary, null, 1));
writeFileSync(`${cfg.out}/summary.json`, JSON.stringify({ summary, res }, null, 1));

// One measurement in a fresh process: `node measure.mjs <fork|fork-cache|official> <task> <fixture>`.
// Tasks: build-client, build-ssr (vite build), dev-client, dev-ssr (a dev server's
// transformRequest of every source module, no dependency optimization), and build-app,
// dev-app: the client and then the SSR one in the same process, as an app build
// (`vite build --app`, SolidStart) or a dev server rendering on the server does, so the
// compiler's analysis cache can share a module's analysis between them. `fork-cache` is
// `fork` with that cache on (`SOLID_COMPILER_CACHE=1`, which run.mjs sets). Prints the wall time in ms, the
// module count for dev tasks and the fork's analysis-cache counters, as JSON.
import { readdirSync } from 'node:fs';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { pathToFileURL } from 'node:url';
import { build, createServer } from 'vite';

const [variant, task, root] = process.argv.slice(2);
const fork = variant.startsWith('fork');
const plugin =
  fork
    ? (await import(pathToFileURL(path.resolve(import.meta.dirname, '../dist/esm/index.mjs')).href)).default
    : (await import('official-solid-vite-plugin')).default;

const config = {
  root,
  configFile: false,
  logLevel: 'silent',
  plugins: [plugin({ ssr: true })],
};

const files = readdirSync(path.join(root, 'src'), { recursive: true, encoding: 'utf8' })
  .filter((file) => /\.tsx?$/.test(file))
  .map((file) => '/src/' + file.split(path.sep).join('/'));
const sides = task.endsWith('-app') ? ['client', 'ssr'] : [task.endsWith('ssr') ? 'ssr' : 'client'];

const start = performance.now();
let modules = 0;
if (task.startsWith('build')) {
  for (const side of sides) {
    await build({
      ...config,
      build:
        side === 'ssr'
          ? { ssr: 'src/entry-server.tsx', outDir: 'dist/server', write: false, minify: false }
          : { outDir: 'dist/client', write: false, minify: false },
    });
  }
} else {
  const server = await createServer({
    ...config,
    appType: 'custom',
    server: { middlewareMode: true, hmr: false, watch: null, ws: false },
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  for (const side of sides) {
    const environment = side === 'ssr' ? server.environments.ssr : server.environments.client;
    await Promise.all(files.map((file) => environment.transformRequest(file)));
    modules += files.length;
  }
  await server.close();
}
const ms = performance.now() - start;
const cache = fork
  ? (await import('@yumemi-thomas/solid-toolchain-compiler')).analysisCacheStats?.() ?? null
  : null;
console.log(JSON.stringify({ ms, modules, cache }));

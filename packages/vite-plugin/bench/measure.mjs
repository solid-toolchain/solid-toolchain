// One measurement in a fresh process: `node measure.mjs <fork|official> <task> <fixture>`.
// Tasks: build-client, build-ssr (vite build), dev-client, dev-ssr (a dev server's
// transformRequest of every source module, no dependency optimization). Prints the
// wall time in ms and, for dev tasks, the module count, as JSON.
import { readdirSync } from 'node:fs';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { pathToFileURL } from 'node:url';
import { build, createServer } from 'vite';

const [variant, task, root] = process.argv.slice(2);
const plugin =
  variant === 'fork'
    ? (await import(pathToFileURL(path.resolve(import.meta.dirname, '../dist/esm/index.mjs')).href)).default
    : (await import('official-solid-vite-plugin')).default;

const ssr = task.endsWith('ssr');
const config = {
  root,
  configFile: false,
  logLevel: 'silent',
  plugins: [plugin({ ssr: true })],
};

const start = performance.now();
let modules = 0;
if (task.startsWith('build')) {
  await build({
    ...config,
    build: ssr
      ? { ssr: 'src/entry-server.tsx', outDir: 'dist/server', write: false, minify: false }
      : { outDir: 'dist/client', write: false, minify: false },
  });
} else {
  const server = await createServer({
    ...config,
    appType: 'custom',
    server: { middlewareMode: true, hmr: false, watch: null, ws: false },
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  const environment = ssr ? server.environments.ssr : server.environments.client;
  const files = readdirSync(path.join(root, 'src'), { recursive: true, encoding: 'utf8' })
    .filter((file) => /\.tsx?$/.test(file))
    .map((file) => '/src/' + file.split(path.sep).join('/'));
  await Promise.all(files.map((file) => environment.transformRequest(file)));
  modules = files.length;
  await server.close();
}
console.log(JSON.stringify({ ms: performance.now() - start, modules }));

// Shared by the fork's own tests (src/fork-*.test.ts): a project directory, the
// upstream plugin on this repository's compiler, and a recorder of what the
// plugin under test hands the rest of the pipeline.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { build, createServer, type Plugin, type UserConfig, type ViteDevServer } from 'vite';

const pluginRoot = fileURLToPath(new URL('..', import.meta.url));
const compilerEntry = path.join(pluginRoot, '../compiler/index.js');

/** A project under the system temp dir, `node_modules` linked to this package's. */
export function createProject(prefix: string, files: Record<string, string>) {
  const root = realpathSync(mkdtempSync(path.join(tmpdir(), prefix)));
  symlinkSync(path.join(pluginRoot, 'node_modules'), path.join(root, 'node_modules'), 'dir');
  for (const [file, text] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
    writeFileSync(path.join(root, file), text);
  }
  return { root, dispose: () => rmSync(root, { recursive: true, force: true }) };
}

let upstream: Promise<(options?: object) => Plugin[]> | undefined;

/**
 * The official `@solidjs/vite-plugin` 3.0.1 (the `official-solid-vite-plugin`
 * devDependency) with its `@solidjs/compiler` imports pointed at this
 * repository's compiler: the plugin this fork started from, chaining the
 * separate compiler calls, on the compiler the fork uses. Its other imports
 * resolve to its own dependencies.
 */
export function upstreamPlugin(): Promise<(options?: object) => Plugin[]> {
  return (upstream ??= (async () => {
    const pkg = realpathSync(path.join(pluginRoot, 'node_modules/official-solid-vite-plugin'));
    const source = readFileSync(path.join(pkg, 'dist/esm/index.mjs'), 'utf8');
    const compiler = JSON.stringify(pathToFileURL(compilerEntry).href);
    const patched = source
      .replace(/import\("@solidjs\/compiler"\)/g, `import(${compiler})`)
      .replace(/\/\/# sourceMappingURL=.*$/m, '');
    if (patched === source) throw new Error('upstream plugin: no @solidjs/compiler import found');
    // Beside the package, so its bare imports resolve to its own dependencies.
    const dir = mkdtempSync(path.join(tmpdir(), 'solid-upstream-plugin-'));
    symlinkSync(path.dirname(path.dirname(pkg)), path.join(dir, 'node_modules'), 'dir');
    writeFileSync(path.join(dir, 'package.json'), '{"type":"module"}');
    writeFileSync(path.join(dir, 'index.mjs'), patched);
    const mod = await import(/* @vite-ignore */ pathToFileURL(path.join(dir, 'index.mjs')).href);
    return mod.default;
  })());
}

/**
 * Records the code each module leaves the plugins before it with, and (dev
 * only, `maps`) the map those plugins' maps combine to.
 */
export function recorder({ maps = false } = {}) {
  const outputs = new Map<string, string>();
  const sourcemaps = new Map<string, any>();
  const plugin: Plugin = {
    name: 'test:record',
    enforce: 'pre',
    transform(code, id) {
      outputs.set(id.split('?')[0], code);
      if (maps) sourcemaps.set(id.split('?')[0], (this as any).getCombinedSourcemap());
    },
  };
  return { plugin, outputs, sourcemaps };
}

const quiet: UserConfig = { configFile: false, logLevel: 'silent' };

export async function devServer(root: string, plugins: Plugin[]): Promise<ViteDevServer> {
  return createServer({
    ...quiet,
    root,
    cacheDir: path.join(root, '.vite'),
    appType: 'custom',
    server: { middlewareMode: true, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true, include: [] },
    plugins,
  });
}

/** `vite build` without writing: the client from `input`, or the SSR build of `ssr`. */
export async function viteBuild(
  root: string,
  plugins: Plugin[],
  target: { input: string } | { ssr: string },
) {
  return build({
    ...quiet,
    root,
    mode: 'production',
    plugins,
    build:
      'ssr' in target
        ? { ssr: target.ssr, write: false, minify: false }
        : { write: false, minify: false, rollupOptions: { input: path.join(root, target.input) } },
  });
}

/** Normalizes the refresh signatures (hashes of the code each pass was handed). */
export const signatures = (code: string) =>
  code.replace(/signature: "[0-9a-f]+"/g, 'signature: #');

/** Normalizes every `file:line:col` string: refresh, dev and naming locations. */
export const locations = (code: string) => code.replace(/"([^"\s]+):\d+:\d+"/g, '"$1:#"');

import { mkdtemp, mkdir, realpath, rm, symlink, writeFile } from 'node:fs/promises';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createLogger, createServer, type Logger, type ViteDevServer } from 'vite';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import solidPlugin from '../index.js';
import { serverFunctions } from './index.js';

const capture = (name: string) => `export function make(${name}: number) {
  return async () => {
    "use server";
    return ${name};
  };
}
`;

// A server function's compile error (here a capture) rejects the module in every environment
// that compiles it, and is reported once per file version: the dev server's client request and
// its SSR load both fail, and the terminal shows the error, positioned, once.
describe('a server-function compile error in the client and SSR environments', () => {
  let root: string;
  let server: ViteDevServer;
  let origin: string;
  const errors: string[] = [];

  beforeAll(async () => {
    root = await realpath(await mkdtemp(path.join(tmpdir(), 'solid-vite-plugin-capture-')));
    await symlink(
      fileURLToPath(new URL('../../node_modules', import.meta.url)),
      path.join(root, 'node_modules'),
      'dir',
    );
    await mkdir(path.join(root, 'src'));
    await writeFile(path.join(root, 'src/entry.ts'), capture('x'));
    const logger: Logger = { ...createLogger('silent'), hasWarned: false };
    logger.error = (message, options) => {
      errors.push(`${message}\n${options?.error?.message ?? ''}`);
    };
    server = await createServer({
      root,
      configFile: false,
      cacheDir: path.join(root, '.vite'),
      appType: 'custom',
      customLogger: logger,
      server: { port: 0, hmr: false, watch: null },
      optimizeDeps: { noDiscovery: true, include: [] },
      plugins: [serverFunctions()],
    });
    await server.listen();
    origin = `http://localhost:${(server.httpServer!.address() as AddressInfo).port}`;
  });

  afterAll(async () => {
    await server?.close();
    await rm(root, { recursive: true, force: true });
  });

  async function loadBoth() {
    const client = await fetch(`${origin}/src/entry.ts`);
    const ssr = server.ssrLoadModule('/src/entry.ts');
    await expect(ssr).rejects.toThrow(/server functions cannot capture/);
    return client.status;
  }

  const reports = () => errors.filter((error) => error.includes('server functions cannot capture'));

  it('rejects the module in both environments and reports the error once', async () => {
    expect(await loadBoth()).toBe(500);
    expect(reports()).toHaveLength(1);
    const [report] = reports();
    // Positioned: the file, the line and column of `x`, and a code frame.
    expect(report).toContain('src/entry.ts:4:12');
    expect(report).toMatch(/> 4 \|\s+return x;/);

    // The same version again, in either environment: rejected, not reported again.
    expect(await loadBoth()).toBe(500);
    expect(reports()).toHaveLength(1);
  });

  it('reports the error again for a new version of the file', async () => {
    await writeFile(path.join(root, 'src/entry.ts'), capture('value'));
    server.moduleGraph.invalidateAll();
    expect(await loadBoth()).toBe(500);
    expect(reports()).toHaveLength(2);
    expect(reports()[1]).toContain('`value` is declared in an enclosing function');
  });

  it('reports the same error again after the file compiled in between', async () => {
    await writeFile(path.join(root, 'src/entry.ts'), 'export const ok = 1;\n"use server";\n');
    server.moduleGraph.invalidateAll();
    expect((await fetch(`${origin}/src/entry.ts`)).status).toBe(200);
    await writeFile(path.join(root, 'src/entry.ts'), capture('value'));
    server.moduleGraph.invalidateAll();
    expect(await loadBoth()).toBe(500);
    expect(reports()).toHaveLength(3);
  });
});

// The version a report is deduplicated by is the file's own text, not the code the pass
// receives: TSRX lowering appends a `$$moduleUrl` export to the SSR text only, and another
// plugin may change only the SSR text of a `.ts` file. One unchanged file is one report.
describe('a server-function compile error in a file whose SSR text differs', () => {
  let root: string;
  let server: ViteDevServer;
  let origin: string;
  const errors: string[] = [];

  beforeAll(async () => {
    root = await realpath(await mkdtemp(path.join(tmpdir(), 'solid-vite-plugin-capture-ssr-')));
    await symlink(
      fileURLToPath(new URL('../../node_modules', import.meta.url)),
      path.join(root, 'node_modules'),
      'dir',
    );
    await mkdir(path.join(root, 'src'));
    await writeFile(path.join(root, 'src/entry.tsrx'), capture('x'));
    await writeFile(path.join(root, 'src/changed.ts'), capture('y'));
    const logger: Logger = { ...createLogger('silent'), hasWarned: false };
    logger.error = (message, options) => {
      errors.push(`${message}\n${options?.error?.message ?? ''}`);
    };
    server = await createServer({
      root,
      configFile: false,
      cacheDir: path.join(root, '.vite'),
      appType: 'custom',
      customLogger: logger,
      server: { port: 0, hmr: false, watch: null },
      optimizeDeps: { noDiscovery: true, include: [] },
      plugins: [
        {
          // Changes only the SSR text, after the last line (positions stay the file's).
          name: 'ssr-only-change',
          enforce: 'pre',
          transform(code, id, options) {
            if (!options?.ssr || !id.endsWith('/src/changed.ts')) return null;
            return { code: `${code}export const ssrOnly = true;\n`, map: null };
          },
        },
        solidPlugin({ ssr: true, serverFunctions: true }),
      ],
    });
    await server.listen();
    origin = `http://localhost:${(server.httpServer!.address() as AddressInfo).port}`;
  });

  afterAll(async () => {
    await server?.close();
    await rm(root, { recursive: true, force: true });
  });

  // A browser import: a `.tsrx` URL without `?import` is served as a static file.
  const request = (file: string) => fetch(`${origin}/src/${file}?import`);

  const reports = (name: string) =>
    errors.filter(
      (error) => error.includes('server functions cannot capture') && error.includes(name),
    );

  for (const [file, name, at] of [
    // The line only: a `.tsrx` error's column is the lowered code's (a separate issue).
    ['entry.tsrx', 'src/entry.tsrx', 'src/entry.tsrx:4:'],
    ['changed.ts', 'src/changed.ts', 'src/changed.ts:4:12'],
  ] as const) {
    it(`reports ${file} once across the client and SSR`, async () => {
      expect((await request(file)).status).toBe(500);
      await expect(server.ssrLoadModule(`/src/${file}`)).rejects.toThrow(
        /server functions cannot capture/,
      );
      expect(reports(name)).toHaveLength(1);
      expect(reports(name)[0]).toContain(at);

      // Again, unchanged: not reported again.
      server.moduleGraph.invalidateAll();
      expect((await request(file)).status).toBe(500);
      await expect(server.ssrLoadModule(`/src/${file}`)).rejects.toThrow();
      expect(reports(name)).toHaveLength(1);
    });
  }
});

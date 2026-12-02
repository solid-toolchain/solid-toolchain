import { mkdtemp, mkdir, realpath, rm, symlink, writeFile } from 'node:fs/promises';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createLogger, createServer, type Logger, type ViteDevServer } from 'vite';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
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

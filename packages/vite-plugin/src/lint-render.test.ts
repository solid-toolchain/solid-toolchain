// The host render configuration the Vite plugin forwards to the lint rules (rev2-pr38): Vite
// adds RegExp aliases (`@vite/env`, `@vite/client`) to every resolved config, so string aliases
// alone used to be dropped. String and RegExp `find`s are forwarded in order; an entry with a
// `customResolver` goes as `{ opaque: true }` (sol-pr28-r2: it may send `solid-js` anywhere).
// The checker's verdict on each list is held to Vite's own resolver below.
import { createRequire } from 'module';
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from 'fs';
import { join } from 'path';
import { createServer, resolveConfig } from 'vite';
import { describe, expect, it } from 'vitest';
import { renderOption } from './lint-render.js';

const compiler = createRequire(import.meta.url)('@yumemi-thomas/solid-toolchain-compiler');

describe('render: aliases', () => {
  it("a user's string aliases reach the compiler beside Vite's RegExp ones", async () => {
    const config = await resolveConfig(
      { configFile: false, logLevel: 'silent', resolve: { alias: { '~': '/src', '@': '/lib' } } },
      'serve',
    );
    const { aliases } = renderOption({}, config);
    const finds = aliases?.map(({ find }) => (typeof find === 'string' ? find : 'regex'));
    expect(finds).toContain('~');
    expect(finds).toContain('@');
    expect(finds).toContain('regex');
    // The user's order is kept.
    expect(finds!.indexOf('~')).toBeLessThan(finds!.indexOf('@'));
    // The compiler accepts them as given.
    expect(() =>
      compiler.check('export {};\n', { filename: 'a.tsx', render: { aliases } }),
    ).not.toThrow();
  });

  it('a custom resolver is forwarded as an opaque entry, in its place', async () => {
    const config = await resolveConfig(
      {
        configFile: false,
        logLevel: 'silent',
        resolve: { alias: [{ find: '~', replacement: '/src', customResolver: () => null }] },
      },
      'serve',
    );
    const { aliases } = renderOption({}, config);
    expect(aliases?.[0]).toEqual({ opaque: true });
    // Vite's own two follow it.
    expect(aliases!.slice(1).every((alias) => 'find' in alias && alias.find instanceof RegExp)).toBe(
      true,
    );
    // An alias list that is no list: nothing is known of it.
    expect(renderOption({}, { resolve: { alias: { '~': '/src' } } }).aliases).toEqual([
      { opaque: true },
    ]);
    expect(renderOption({}, {}).aliases).toBeUndefined();
  });

  // sol-pr11 4: a plugin's `resolveId` may send `solid-js` anywhere, as a custom resolver may.
  it("another plugin's resolveId hook is forwarded as an opaque entry, last", async () => {
    const redirect = { name: 'redirect-solid', enforce: 'pre' as const, resolveId: () => null };
    const config = await resolveConfig(
      { configFile: false, logLevel: 'silent', plugins: [redirect] },
      'serve',
    );
    expect(renderOption({}, config).aliases?.at(-1)).toEqual({ opaque: true });
    // Vite's own resolvers alone add nothing.
    const plain = await resolveConfig({ configFile: false, logLevel: 'silent' }, 'serve');
    expect(renderOption({}, plain).aliases?.some((alias) => 'opaque' in alias)).toBe(false);
    expect(renderOption({}, { plugins: [redirect] }).aliases).toEqual([{ opaque: true }]);
  });

  // sol-pr28-r2 P1: the checker reports a restated default only where Vite's own resolver, with
  // the same aliases, still sends `solid-js` to Solid. Each list is resolved by a real Vite
  // server and checked by the compiler with what `renderOption` forwards.
  it("the checker's verdict follows Vite's resolver", async () => {
    // Inside the package, so `solid-js` resolves as it does for a project that installs it.
    const root = realpathSync(
      mkdtempSync(join(import.meta.dirname, '..', 'node_modules', '.lint-render-')),
    );
    const fake = join(root, 'fake-solid.mjs');
    writeFileSync(fake, 'export const createMemo = (fn, options) => () => options;\n');
    writeFileSync(join(root, 'entry.tsx'), '');
    const source =
      'import { createMemo } from "solid-js";\nexport const m = createMemo(() => 1, { lazy: false });\n';
    const run = async (alias: unknown) => {
      const server = await createServer({
        configFile: false,
        logLevel: 'silent',
        root,
        resolve: { alias: alias as never },
        server: { middlewareMode: true, ws: false },
        optimizeDeps: { noDiscovery: true },
      });
      try {
        const resolved = await server.environments.client.pluginContainer.resolveId(
          'solid-js',
          join(root, 'entry.tsx'),
        );
        const diagnostics = compiler.check(source, {
          filename: join(root, 'entry.tsx'),
          render: renderOption({}, server.config),
          rules: { 'solid/no-restated-default-options': 'warn' },
        });
        return { id: resolved?.id, reports: diagnostics.length };
      } finally {
        await server.close();
      }
    };
    try {
      const solid = (await run({})).id;
      expect(solid).toMatch(/solid-js/);
      // Aliases that leave `solid-js` alone: Vite resolves it to Solid, and the rule reports.
      for (const alias of [
        {},
        { '~': '/src', '@': '/src' },
        { solid: fake, s: fake, '@solid': fake, 'solid-j': fake, solidjs: fake },
        [{ find: /^@\//, replacement: '/src/' }],
        [{ find: /^~\/(.*)$/, replacement: '/src/$1' }],
      ]) {
        const { id, reports } = await run(alias);
        expect(id, JSON.stringify(alias)).toBe(solid);
        expect(reports, JSON.stringify(alias)).toBe(1);
      }
      // Aliases that send it elsewhere: wherever Vite does, the rule is silent.
      for (const alias of [
        { 'solid-js': fake },
        [{ find: 'solid-js', replacement: fake, customResolver: (id: string) => ({ id }) }],
        [{ find: /^solid-js$/, replacement: fake }],
        [{ find: /^solid/, replacement: fake }],
        [{ find: /solid-js/, replacement: fake }],
        [{ find: /^SOLID-JS$/i, replacement: fake }],
        [{ find: /^(solid-js|react)$/, replacement: fake }],
        [{ find: /^s?olid-js$/, replacement: fake }],
      ]) {
        const { id, reports } = await run(alias);
        expect(id, String((alias as { find?: unknown }[])[0]?.find ?? 'solid-js')).not.toBe(solid);
        expect(reports).toBe(0);
      }
      // Silent though Vite still resolves Solid: what the checker cannot bound, it does not
      // prove (a custom resolver on another find, a pattern it does not read).
      for (const alias of [
        [{ find: '~', replacement: '/src', customResolver: () => null }],
        [{ find: /^[a-r]/, replacement: fake }],
        { '@solidjs': fake },
      ]) {
        const { id, reports } = await run(alias);
        expect(id).toBe(solid);
        expect(reports).toBe(0);
      }
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }, 60_000);

  it('server render follows ssr and start', () => {
    expect(renderOption({ ssr: true }, { ssr: { target: 'webworker' } })).toMatchObject({
      serverRender: true,
      serverRuntime: 'webworker',
    });
    expect(renderOption({}, {}).serverRender).toBeUndefined();
  });
});

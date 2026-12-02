// The host render configuration the Vite plugin forwards to the lint rules (rev2-pr38): Vite
// adds RegExp aliases (`@vite/env`, `@vite/client`) to every resolved config, so string aliases
// alone used to be dropped. String and RegExp `find`s are forwarded in order (a RegExp one as
// "a regex alias applies here"); a `customResolver` leaves the aliases unknown.
import { createRequire } from 'module';
import { resolveConfig } from 'vite';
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

  it('a custom resolver leaves the aliases unknown', async () => {
    const config = await resolveConfig(
      {
        configFile: false,
        logLevel: 'silent',
        resolve: { alias: [{ find: '~', replacement: '/src', customResolver: () => null }] },
      },
      'serve',
    );
    expect(renderOption({}, config).aliases).toBeUndefined();
  });

  it('server render follows ssr and start', () => {
    expect(renderOption({ ssr: true }, { ssr: { target: 'webworker' } })).toMatchObject({
      serverRender: true,
      serverRuntime: 'webworker',
    });
    expect(renderOption({}, {}).serverRender).toBeUndefined();
  });
});

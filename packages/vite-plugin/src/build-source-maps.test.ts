// The compiler's source maps are requested only where a map is used (`requestMaps` in
// environment.ts): always in dev, and in a build only with the environment's `build.sourcemap`
// on, except the passes ahead of the native JSX compile, which keep theirs (its errors and
// diagnostics are placed through them). The output code does not depend on it.
import path from 'node:path';
import { build, type Plugin, type Rolldown } from 'vite';
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { createProject, devServer } from '../test/fork-harness.js';
import solidPlugin from './index.js';

type Call = { fn: string; filename?: string; sourceMap?: boolean };
const calls: Call[] = [];

vi.mock('@yumemi-thomas/solid-toolchain-compiler', async (importOriginal) => {
  const real: any = await importOriginal();
  const compiler = real.default ?? real;
  const wrapped: Record<string, unknown> = { ...compiler };
  for (const [fn, value] of Object.entries(compiler)) {
    if (typeof value !== 'function' || !fn.startsWith('transform')) continue;
    wrapped[fn] = (code: string, options?: { filename?: string; sourceMap?: boolean }) => {
      calls.push({ fn, filename: options?.filename, sourceMap: options?.sourceMap });
      return (value as (...args: unknown[]) => unknown)(code, options);
    };
  }
  return { ...wrapped, default: wrapped };
});

const FILES: Record<string, string> = {
  'src/App.tsx': `import { createSignal, lazy } from 'solid-js';
import { save } from './actions';
const Page = lazy(() => import('./Page'));
export default function App() {
  const [n, setN] = createSignal(0);
  return <button onClick={() => save(setN(n() + 1))}>{n()}<Page /></button>;
}
`,
  'src/Page.tsx': `export default function Page() {\n  return <main>page</main>;\n}\n`,
  'src/routes.ts': `import { lazy } from 'solid-js';\nexport const Page = lazy(() => import('./Page'));\n`,
  'src/actions.ts': `"use server";\nexport async function save(n: number) {\n  return n;\n}\n`,
  'src/main.tsx': `import { render } from '@solidjs/web';
import App from './App';
import { Page } from './routes';
render(() => <><App /><Page /></>, document.body);
`,
  'src/entry-server.tsx': `import { renderToString } from '@solidjs/web';
import App from './App';
export const render = () => renderToString(() => <App />);
`,
};

let project: ReturnType<typeof createProject>;
beforeAll(() => {
  project = createProject('solid-build-maps-', FILES);
});
afterAll(() => project.dispose());
beforeEach(() => {
  calls.length = 0;
});

const file = (name: string) => path.join(project.root, 'src', name);
// The compiler calls of the app's modules, as `fn:sourceMap`.
const requests = () =>
  calls
    .filter((call) => call.filename?.startsWith(project.root + path.sep))
    .map((call) => `${path.basename(call.filename!)} ${call.fn}:${call.sourceMap}`)
    .sort();

async function viteBuild(
  sourcemap: boolean | 'hidden' | 'inline',
  options: object = {},
  ssr = false,
  plugins: Plugin[] = [],
) {
  const result = await build({
    configFile: false,
    logLevel: 'silent',
    root: project.root,
    mode: 'production',
    plugins: [solidPlugin({ ssr: true, serverFunctions: true, ...options }), ...plugins].flat(),
    build: {
      write: false,
      minify: false,
      sourcemap,
      ...(ssr
        ? { ssr: 'src/entry-server.tsx' }
        : { rollupOptions: { input: file('main.tsx') } }),
    },
  });
  const output = (Array.isArray(result) ? result[0] : result) as Rolldown.RolldownOutput;
  return output.output;
}

const code = (output: Awaited<ReturnType<typeof viteBuild>>) =>
  output
    .filter((item): item is Rolldown.OutputChunk => item.type === 'chunk')
    .map((chunk) => `${chunk.fileName}\n${chunk.code.replace(/\n\/\/# sourceMappingURL=.*$/, '')}`)
    .sort();

describe('source maps the compiler is asked for', () => {
  it('a build without build.sourcemap asks for none', async () => {
    await viteBuild(false);
    expect(requests()).toEqual([
      'App.tsx transformAsync:false',
      'Page.tsx transformAsync:false',
      'actions.ts transformDirectivesAsync:false',
      'main.tsx transformAsync:false',
      'routes.ts transformLazyAsync:false',
    ]);
  });

  it('an SSR build without build.sourcemap asks for none', async () => {
    await viteBuild(false, {}, true);
    expect(requests()).toEqual([
      'App.tsx transformAsync:false',
      'Page.tsx transformAsync:false',
      'entry-server.tsx transformAsync:false',
    ]);
  });

  it.each([true, 'hidden', 'inline'] as const)(
    'a build with build.sourcemap %s asks for every map',
    async (sourcemap) => {
      await viteBuild(sourcemap);
      expect(requests().length).toBeGreaterThan(0);
      expect(requests().filter((request) => !request.endsWith(':true'))).toEqual([]);
    },
  );

  it('the per-environment build.sourcemap decides', async () => {
    await viteBuild(false, {}, false, [
      {
        name: 'test:client-maps',
        configEnvironment(name) {
          if (name === 'client') return { build: { sourcemap: true } };
        },
      },
    ]);
    expect(requests().filter((request) => !request.endsWith(':true'))).toEqual([]);
  });

  it('rolldownOptions.output.sourcemap (which Vite lets through) keeps the maps', async () => {
    await viteBuild(false, {}, false, [
      {
        name: 'test:output-maps',
        config: () => ({ build: { rolldownOptions: { output: { sourcemap: true } } } }),
      },
    ]);
    expect(requests().length).toBeGreaterThan(0);
    expect(requests().filter((request) => !request.endsWith(':true'))).toEqual([]);
  });

  it('dev asks for every map', async () => {
    const server = await devServer(project.root, [solidPlugin({ ssr: true })].flat());
    try {
      for (const name of ['App.tsx', 'routes.ts']) {
        await server.environments.client.transformRequest(`/src/${name}`);
      }
    } finally {
      await server.close();
    }
    expect(requests().length).toBeGreaterThan(0);
    expect(requests().filter((request) => !request.endsWith(':true'))).toEqual([]);
  });

  it('with checks, the passes ahead of the compile keep their maps (diagnostics read them)', async () => {
    // The `babel` option keeps the chain: lazy() as its own pass before the JSX compile.
    await viteBuild(false, { checks: true, babel: { plugins: [] } });
    const app = requests().filter((request) => request.startsWith('App.tsx'));
    expect(app).toEqual(['App.tsx transformAsync:false', 'App.tsx transformLazyAsync:true']);
  });

  it('without checks, the native chain still keeps the prelude maps (compile errors read them)', async () => {
    await viteBuild(false, { babel: { plugins: [] } });
    const app = requests().filter((request) => request.startsWith('App.tsx'));
    expect(app).toEqual(['App.tsx transformAsync:false', 'App.tsx transformLazyAsync:true']);
  });

  it('a compile error after a reprinting prelude pass is placed in the source', async () => {
    const broken = createProject('solid-build-maps-error-', {
      'src/main.tsx': `import { lazy } from 'solid-js';
const Page = lazy(() => import('./Page'));


export const v = <Page ref={a?.[k]} />;
`,
      'src/Page.tsx': FILES['src/Page.tsx'],
    });
    try {
      const error: any = await build({
        configFile: false,
        logLevel: 'silent',
        root: broken.root,
        mode: 'production',
        plugins: [solidPlugin({ babel: { plugins: [] } })].flat(),
        build: {
          write: false,
          sourcemap: false,
          rollupOptions: { input: path.join(broken.root, 'src', 'main.tsx') },
        },
      }).then(
        () => null,
        (error: unknown) => error,
      );
      expect(String(error?.message)).toContain('main.tsx:5:28');
    } finally {
      broken.dispose();
    }
  });

  // (Without server functions: their build stamp is random per build.)
  it.each([false, true])('the output code is the same with and without maps (ssr: %s)', async (ssr) => {
    const without = code(await viteBuild(false, { serverFunctions: false }, ssr));
    const withMaps = await viteBuild('hidden', { serverFunctions: false }, ssr);
    expect(withMaps.some((item) => item.fileName.endsWith('.map'))).toBe(true);
    expect(code(withMaps)).toEqual(without);
  });
});

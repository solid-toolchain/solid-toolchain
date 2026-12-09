// Exactly one compiler call per JSX module (fork change): the native transform
// runs naming, lazy() and refresh as `passes`. TSRX, `compiler: "babel"` and
// the `babel` option keep upstream's chain and still compile.
import path from 'node:path';
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { createProject, devServer, recorder, viteBuild } from '../test/fork-harness.js';
import solidPlugin from './index.js';

type Call = { fn: string; filename?: string; passes?: Record<string, unknown> };
const calls: Call[] = [];

vi.mock('@yumemi-thomas/solid-toolchain-compiler', async (importOriginal) => {
  const real: any = await importOriginal();
  const compiler = real.default ?? real;
  const wrapped: Record<string, unknown> = { ...compiler };
  for (const [fn, value] of Object.entries(compiler)) {
    if (typeof value !== 'function' || !fn.startsWith('transform')) continue;
    wrapped[fn] = (code: string, options?: { filename?: string; passes?: Record<string, unknown> }) => {
      calls.push({ fn, filename: options?.filename, passes: options?.passes });
      return (value as (...args: unknown[]) => unknown)(code, options);
    };
  }
  return { ...wrapped, default: wrapped };
});

const FILES: Record<string, string> = {
  'src/App.tsx': `import { createSignal, lazy } from 'solid-js';
const Page = lazy(() => import('./Page'));
export default function App() {
  const [n, setN] = createSignal(0);
  return <button onClick={() => setN(n() + 1)}>{n()}<Page /></button>;
}
`,
  'src/Page.tsx': `export default function Page() {\n  return <main>page</main>;\n}\n`,
  'src/main.tsx': `import { render } from '@solidjs/web';
import App from './App';
render(() => <App />, document.body);
`,
  'src/entry-server.tsx': `import { renderToString } from '@solidjs/web';
import App from './App';
export const render = () => renderToString(() => <App />);
`,
  'src/View.tsrx': `export function View({ ready }) @{
  @if (ready) {
    <p>ready</p>
  }
}
`,
};
const JSX = ['App.tsx', 'Page.tsx', 'main.tsx'];

let project: ReturnType<typeof createProject>;
beforeAll(() => {
  project = createProject('solid-fork-calls-', FILES);
});
afterAll(() => project.dispose());
beforeEach(() => {
  calls.length = 0;
});

const file = (name: string) => path.join(project.root, 'src', name);
const callsFor = (name: string) => calls.filter((call) => call.filename === file(name));

async function dev(environment: 'client' | 'ssr', modules: string[], options: object = {}) {
  const { plugin, outputs } = recorder();
  const server = await devServer(project.root, [solidPlugin({ ssr: true, ...options }), plugin].flat());
  try {
    for (const name of modules) await server.environments[environment].transformRequest(`/src/${name}`);
  } finally {
    await server.close();
  }
  return outputs;
}

function expectOneCall(name: string, passes: Record<string, unknown>) {
  const made = callsFor(name);
  expect(made.map((call) => call.fn), name).toEqual(['transformAsync']);
  expect(made[0].passes, name).toEqual(passes);
}

const REFRESH = { bundler: 'vite', fixRender: true, importSource: 'solid-js/refresh' };

describe('one compiler call per JSX module', () => {
  it('client dev: naming, lazy and refresh in the call', async () => {
    await dev('client', JSX);
    for (const name of JSX) {
      expectOneCall(name, { sourceNames: { locations: true }, lazy: true, refresh: REFRESH });
    }
  });

  it('ssr dev: naming and lazy, no refresh', async () => {
    await dev('ssr', ['App.tsx', 'Page.tsx', 'entry-server.tsx']);
    for (const name of ['App.tsx', 'Page.tsx', 'entry-server.tsx']) {
      expectOneCall(name, { sourceNames: { locations: true }, lazy: true });
    }
  });

  it('client build: lazy only', async () => {
    await viteBuild(project.root, [solidPlugin({ ssr: true })].flat(), { input: 'src/main.tsx' });
    for (const name of JSX) expectOneCall(name, { lazy: true });
  });

  it('ssr build: lazy only', async () => {
    await viteBuild(project.root, [solidPlugin({ ssr: true })].flat(), {
      ssr: 'src/entry-server.tsx',
    });
    for (const name of ['App.tsx', 'Page.tsx', 'entry-server.tsx']) {
      expectOneCall(name, { lazy: true });
    }
  });
});

describe('the chain where passes do not apply', () => {
  it('TSRX: transform without passes, then lazy and refresh on the lowered module', async () => {
    const outputs = await dev('client', ['View.tsrx']);
    const made = calls.filter((call) => call.filename?.startsWith(file('View.tsrx')));
    // (No naming call: the lowered module imports no primitive source.)
    expect(made.map((call) => call.fn)).toEqual([
      'transformAsync',
      'transformLazyAsync',
      'transformRefreshAsync',
    ]);
    expect(made[0].passes).toBeUndefined();
    const code = outputs.get(file('View.tsrx'))!;
    expect(code).toContain('_$$component(');
    expect(code).toContain('import.meta.hot');
  });

  it('compiler: "babel": the Babel JSX transform after lazy and refresh', async () => {
    const outputs = await dev('client', ['App.tsx'], { compiler: 'babel' });
    const made = callsFor('App.tsx');
    expect(made.map((call) => call.fn)).toEqual([
      'transformSourceNamesAsync',
      'transformLazyAsync',
      'transformRefreshAsync',
    ]);
    const code = outputs.get(file('App.tsx'))!;
    expect(code).toContain('@solidjs/web');
    expect(code).toContain('$$registry');
    // The lazy() pass's placeholder, resolved to the module's URL.
    expect(code).toContain('import("./Page"), void 0, "src/Page.tsx")');
  });

  it('the babel option: the chain, with the support pass before the native transform', async () => {
    const outputs = await dev('client', ['App.tsx'], { babel: { plugins: [] } });
    expect(callsFor('App.tsx').map((call) => call.fn)).toEqual([
      'transformSourceNamesAsync',
      'transformLazyAsync',
      'transformRefreshAsync',
      'transformAsync',
    ]);
    expect(callsFor('App.tsx')[3].passes).toBeUndefined();
    expect(outputs.get(file('App.tsx'))).toContain('$$registry');
  });
});

// #426: refresh `location`s are relative to the Vite root, not to the working directory (the
// test's is this package, never the project's), on every route refresh takes: in the one call
// (with and without naming, which brings `root` of its own), after the Babel JSX transform's
// chain, and on lowered TSRX.
describe('refresh locations', () => {
  const locations = (code: string) => [...code.matchAll(/location: "([^"]*)"/g)].map((match) => match[1]);

  for (const [route, name, options] of [
    ['the one call', 'App.tsx', {}],
    ['the one call, naming off', 'App.tsx', { solid: { sourceNames: false } }],
    ['compiler: "babel"', 'App.tsx', { compiler: 'babel' }],
    ['TSRX', 'View.tsrx', {}],
  ] as const) {
    it(`${route}: relative to the Vite root`, async () => {
      expect(process.cwd()).not.toBe(project.root);
      const outputs = await dev('client', [name], options);
      const found = locations(outputs.get(file(name))!);
      expect(found.length, route).toBeGreaterThan(0);
      for (const location of found) expect(location, route).toMatch(/^src\/[\w.]+:\d+:\d+$/);
    });
  }
});

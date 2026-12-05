// #86: another plugin's `resolveId` hook used to leave every Solid identity unproven (an opaque
// alias), so the identity rules were silent in most real projects. The plugin now asks Vite's
// own resolver, with the hook in place, where each module's Solid imports go (and where Solid's
// own imports go from there): kept on Solid's installed packages, the rules report; sent
// anywhere else, or under Vitest (whose `vi.mock` replaces modules after resolution), silent.
import { execFile } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { stripVTControlCharacters } from 'node:util';
import { createBuilder, createLogger, createServer, type Logger, type Plugin } from 'vite';
import tsconfigPaths from 'vite-tsconfig-paths';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { createProject } from '../test/fork-harness.js';
import solidPlugin from './index.js';
import { askRender, renderOption } from './lint-render.js';
import { installedSolidPackage, SolidIdentity, solidPackageOf } from './solid-identity.js';

const pluginRoot = fileURLToPath(new URL('..', import.meta.url));

// An identity rule: a restated default (`lazy: false` is `createMemo`'s) reports only where
// `createMemo` is proven Solid's.
const COUNTER = `import { createMemo, createSignal } from 'solid-js';
import { label } from '~/label';
export const memo = createMemo(() => label, { lazy: false });
const [count, setCount] = createSignal(0);
setCount(1);
`;
const IDENTITY_RULES = ['solid/no-restated-default-options'];

const FILES: Record<string, string> = {
  'tsconfig.json': JSON.stringify({
    compilerOptions: {
      baseUrl: '.',
      paths: { '~/*': ['src/*'] },
      jsx: 'preserve',
      jsxImportSource: 'solid-js',
      module: 'esnext',
      moduleResolution: 'bundler',
      strict: true,
    },
    include: ['src'],
  }),
  'src/label.ts': `export const label = 'count';\n`,
  // Solid's, with nothing an identity rule reports either way.
  'src/plain.tsx': `import { createMemo } from 'solid-js';
export const Plain = () => {
  const doubled = createMemo(() => 2);
  return <p>{doubled()}</p>;
};
`,
  'src/counter.tsx': COUNTER,
  'src/view.tsx': `import { createMemo } from 'solid-js';
export const View = () => {
  const doubled = createMemo(() => 2, { lazy: false });
  return <p>{doubled()}</p>;
};
`,
  // A wrapper `solid-js` may be aliased to: its own `createMemo` beside Solid's (by path, so no
  // alias of `solid-js` applies to its own import).
  'src/solid-wrapper.ts': `export * from ${JSON.stringify(
    realpathSync(path.join(pluginRoot, 'node_modules/solid-js/dist/solid.dev.js')),
  )};
export const createMemo = (fn: () => unknown, _options?: object) => fn;
`,
  'src/entry-server.tsx': `import { renderToString } from '@solidjs/web';
import { View } from './view';
import { memo } from './counter';
export const render = () => renderToString(() => <View />) + memo();
`,
  // A module that also imports Solid dynamically (rolldown asks that as a \`dynamic-import\`).
  'src/later.tsx': `import { createMemo } from 'solid-js';
export const memo = createMemo(() => 1, { lazy: false });
export const later = () => import('solid-js');
`,
  'src/main.tsx': `import { render } from '@solidjs/web';
import { View } from './view';
import { memo } from './counter';
render(() => <View />, document.body);
memo();
`,
};

let project: ReturnType<typeof createProject>;
beforeAll(() => {
  project = createProject('solid-identity-', FILES);
});
afterAll(() => project.dispose());

/** A logger keeping the warnings this plugin has Vite print, colors stripped. */
function capture() {
  const warnings: string[] = [];
  const logger: Logger = createLogger('silent');
  logger.warn = (message) => {
    const text = stripVTControlCharacters(message);
    if (text.includes('Plugin: solid\n') || text.startsWith('[plugin solid] ')) warnings.push(text);
  };
  logger.warnOnce = logger.warn;
  return { logger, warnings };
}

/** The identity rules' reports, as `file rule` pairs. */
const identity = (warnings: string[]) =>
  warnings
    .flatMap((warning) =>
      IDENTITY_RULES.filter((rule) => warning.includes(`(${rule})`)).map(
        (rule) => `${/src\/([\w.-]+)/.exec(warning)?.[1]} ${rule}`,
      ),
    )
    .sort();

async function dev(plugins: Plugin[], extra: object = {}) {
  const { logger, warnings } = capture();
  const server = await createServer({
    configFile: false,
    customLogger: logger,
    root: project.root,
    cacheDir: path.join(project.root, '.vite'),
    appType: 'custom',
    server: { middlewareMode: true, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true, include: [] },
    plugins: [...plugins, solidPlugin({ ssr: true, checks: true })],
    ...extra,
  });
  try {
    for (const environment of ['client', 'ssr']) {
      for (const file of ['/src/counter.tsx', '/src/view.tsx']) {
        await server.environments[environment].transformRequest(file);
      }
    }
  } finally {
    await server.close();
  }
  return identity(warnings);
}

async function buildApp(
  plugins: Plugin[],
  inputs = { client: 'src/main.tsx', ssr: 'src/entry-server.tsx' },
) {
  const { logger, warnings } = capture();
  const builder = await createBuilder({
    configFile: false,
    customLogger: logger,
    root: project.root,
    cacheDir: path.join(project.root, '.vite'),
    mode: 'production',
    environments: {
      client: {
        build: {
          write: false,
          minify: false,
          rollupOptions: { input: path.join(project.root, inputs.client) },
        },
      },
      ssr: {
        build: {
          write: false,
          minify: false,
          rollupOptions: { input: path.join(project.root, inputs.ssr) },
        },
      },
    },
    plugins: [...plugins, solidPlugin({ ssr: true, checks: true })],
  });
  await builder.buildApp();
  return identity(warnings);
}

const REPORTED = [
  'counter.tsx solid/no-restated-default-options',
  'view.tsx solid/no-restated-default-options',
];

/** A SolidStart/vinxi-like router: virtual modules, and `solid-js` deduped to the root's. */
function startLike(): Plugin[] {
  return [
    {
      name: 'start-like:routes',
      resolveId(source) {
        if (source === '~start/routes') return '\0~start/routes';
        return null;
      },
      load(id) {
        if (id === '\0~start/routes') return 'export default [];';
      },
    },
    {
      name: 'start-like:dedupe',
      enforce: 'pre',
      async resolveId(source, importer, options) {
        // Every import of Solid's packages, resolved from the root as the framework does.
        if (/^(solid-js|@solidjs\/(web|signals))(\/|$)/.test(source)) {
          return this.resolve(source, path.join(project.root, 'index.html'), {
            ...options,
            skipSelf: true,
          });
        }
        return null;
      },
    },
  ];
}

/** A hook that sends `solid-js` to the project's wrapper (the wrapper's own import excepted). */
function wrapper(): Plugin {
  return {
    name: 'solid-wrapper',
    enforce: 'pre',
    resolveId(source, importer) {
      if (source === 'solid-js' && importer && !importer.endsWith('solid-wrapper.ts')) {
        return path.join(project.root, 'src/solid-wrapper.ts');
      }
      return null;
    },
  };
}

describe('Solid identity under other plugins’ resolveId hooks (#86)', () => {
  it('vite-tsconfig-paths: Vite resolves Solid to Solid, so the identity rules report', async () => {
    expect(await dev([tsconfigPaths({ root: project.root })])).toEqual(
      // Once per problem across the client and SSR environments.
      REPORTED,
    );
    expect(await buildApp([tsconfigPaths({ root: project.root })])).toEqual(REPORTED);
  }, 60_000);

  it('a SolidStart-like resolveId that resolves Solid to the real packages: reports', async () => {
    expect(await dev([tsconfigPaths({ root: project.root }), ...startLike()])).toEqual(REPORTED);
    expect(await buildApp([tsconfigPaths({ root: project.root }), ...startLike()])).toEqual(
      REPORTED,
    );
  }, 60_000);

  it('solid-js sent to a local wrapper: silent', async () => {
    // By a hook.
    expect(await dev([tsconfigPaths({ root: project.root }), wrapper()])).toEqual([]);
    expect(await buildApp([tsconfigPaths({ root: project.root }), wrapper()])).toEqual([]);
    // By `resolve.alias` (read by the checker itself, as before), with a hook present.
    const alias = [
      { find: /^solid-js$/, replacement: path.join(project.root, 'src/solid-wrapper.ts') },
    ];
    expect(await dev([tsconfigPaths({ root: project.root })], { resolve: { alias } })).toEqual([]);
  }, 60_000);

  it("an import inside Solid's packages sent elsewhere: silent where it is loaded", async () => {
    // `@solidjs/web` imports `solid-js/internal`; only that import is redirected. `view.tsx`
    // (JSX: the output imports `@solidjs/web`) is silent; `counter.tsx` loads `solid-js` alone,
    // whose own imports are kept: its `createMemo` is Solid's.
    const internal: Plugin = {
      name: 'redirect-internal',
      enforce: 'pre',
      resolveId(source, importer) {
        if (source === 'solid-js/internal' && importer?.includes('@solidjs/web')) {
          return path.join(project.root, 'src/solid-wrapper.ts');
        }
        return null;
      },
    };
    expect(await dev([tsconfigPaths({ root: project.root }), internal])).toEqual([
      'counter.tsx solid/no-restated-default-options',
    ]);
  }, 60_000);

  // #128: rolldown resolves a dynamic \`import('solid-js')\` with \`kind: 'dynamic-import'\`; a
  // hook may answer by it. The ask passes each kind the module may import Solid by.
  it('a build asks a dynamic import as one: a hook keyed on the kind is heard', async () => {
    const dynamic: Plugin = {
      name: 'dynamic-solid',
      enforce: 'pre',
      resolveId(source, importer, options) {
        if (
          source === 'solid-js' &&
          options.kind === 'dynamic-import' &&
          importer?.endsWith('later.tsx')
        ) {
          return path.join(project.root, 'src/solid-wrapper.ts');
        }
        return null;
      },
    };
    const inputs = { client: 'src/later.tsx', ssr: 'src/later.tsx' };
    const later = ['later.tsx solid/no-restated-default-options'];
    expect(await buildApp([tsconfigPaths({ root: project.root })], inputs)).toEqual(later);
    expect(await buildApp([tsconfigPaths({ root: project.root }), dynamic], inputs)).toEqual([]);
  }, 60_000);

  it('under Vitest with vi.mock: silent', async () => {
    const run = promisify(execFile);
    const vitest = path.join(pluginRoot, 'node_modules/vitest/vitest.mjs');
    const fixture = createProject('solid-identity-vitest-', {
      ...FILES,
      'src/counter.test.tsx': `import { expect, it, vi } from 'vitest';
vi.mock('solid-js', async (load) => ({
  ...(await load<typeof import('solid-js')>()),
  createMemo: (fn: () => unknown) => fn,
}));
import { memo } from './counter';
it('memo', () => expect(memo()).toBe('count'));
`,
      'vitest.config.ts': `import { defineConfig } from 'vitest/config';
import tsconfigPaths from 'vite-tsconfig-paths';
import solid from ${JSON.stringify(path.join(pluginRoot, 'src/index.ts'))};
export default defineConfig({
  plugins: [tsconfigPaths(), solid({ checks: true })],
  test: { include: ['src/**/*.test.tsx'] },
});
`,
    });
    try {
      const { stdout, stderr } = await run(process.execPath, [vitest, 'run'], {
        cwd: fixture.root,
        env: { ...process.env, VITEST: undefined, NO_COLOR: '1', FORCE_COLOR: '0' },
      });
      const output = stripVTControlCharacters(stdout + stderr);
      expect(output).toMatch(/1 passed/);
      expect(IDENTITY_RULES.filter((rule) => output.includes(rule))).toEqual([]);
    } finally {
      fixture.dispose();
    }
  }, 60_000);
});

describe('asked lazily (#86)', () => {
  /**
   * Transforms `files` in both environments, one after the other in order (or all at once,
   * `concurrent`), counting the modules the plugin asked about.
   */
  async function asks(
    files: string[],
    checks: object | boolean = true,
    plugins: Plugin[] = [tsconfigPaths({ root: project.root })],
    root = project.root,
    concurrent = false,
  ) {
    const { logger, warnings } = capture();
    const kept = SolidIdentity.prototype.kept;
    const asked: string[] = [];
    SolidIdentity.prototype.kept = function (...args: Parameters<typeof kept>) {
      asked.push(path.basename(args[2]));
      return kept.apply(this, args);
    };
    const server = await createServer({
      configFile: false,
      customLogger: logger,
      root,
      cacheDir: path.join(root, '.vite'),
      appType: 'custom',
      server: { middlewareMode: true, hmr: false, watch: null },
      optimizeDeps: { noDiscovery: true, include: [] },
      plugins: [...plugins, solidPlugin({ ssr: true, checks } as any)],
    });
    const errors: string[] = [];
    const transform = (environment: string, file: string) =>
      server.environments[environment]
        .transformRequest(file)
        .catch((error: Error) => errors.push(`${environment} ${error.message}`));
    try {
      if (concurrent) {
        await Promise.all(
          ['client', 'ssr'].flatMap((environment) =>
            files.map((file) => transform(environment, file)),
          ),
        );
      } else {
        for (const environment of ['client', 'ssr']) {
          for (const file of files) await transform(environment, file);
        }
      }
    } finally {
      SolidIdentity.prototype.kept = kept;
      await server.close();
    }
    return { asked: asked.sort(), reported: identity(warnings), errors };
  }

  it('asks only for a module whose checks depend on the identity', async () => {
    const { asked, reported } = await asks(['/src/label.ts', '/src/plain.tsx', '/src/counter.tsx']);
    // `label.ts` imports nothing of Solid's; `plain.tsx` uses `createMemo` with nothing to
    // report either way: neither asks. `counter.tsx` asks once per environment.
    expect(asked).toEqual(['counter.tsx', 'counter.tsx']);
    expect(reported).toEqual(['counter.tsx solid/no-restated-default-options']);
  });

  it('at "error", the transform fails only where the identity is proven', async () => {
    const checks = { 'solid/no-restated-default-options': 'error' };
    const { errors } = await asks(['/src/counter.tsx'], checks);
    expect(errors).toHaveLength(2);
    expect(errors.every((error) => error.includes('lazy'))).toBe(true);
    // opus-pr120 B1: under a hook that sends `solid-js` to a wrapper, the dev passes
    // (`sourceNames`, the client's `refresh`) used to fail on the error before the plugin
    // could ask. Unproven: no failure, no report, in either environment.
    const wrapped = await asks(['/src/counter.tsx', '/src/view.tsx'], checks, [
      tsconfigPaths({ root: project.root }),
      wrapper(),
    ]);
    expect(wrapped.errors).toEqual([]);
    expect(wrapped.reported).toEqual([]);
  });

  // opus-pr120 B2a: with a solution-style tsconfig, `vite-tsconfig-paths` picks the project per
  // file, so sibling modules resolve `solid-js` differently: `a.tsx` to Solid, `b.tsx` to a
  // shim. No answer is shared between them, in any order.
  it('asks per module: siblings that resolve Solid differently', async () => {
    const options = (extra: object = {}) =>
      JSON.stringify({
        compilerOptions: {
          composite: true,
          jsx: 'preserve',
          jsxImportSource: 'solid-js',
          moduleResolution: 'bundler',
          allowJs: true,
          ...extra,
        },
      });
    const source = `import { createMemo } from 'solid-js';
export const View = () => {
  const doubled = createMemo(() => 2, { lazy: false });
  return <p>{doubled()}</p>;
};
`;
    const solution = createProject('solid-identity-solution-', {
      'tsconfig.json': JSON.stringify({
        files: [],
        references: [{ path: './tsconfig.app.json' }, { path: './tsconfig.legacy.json' }],
      }),
      'tsconfig.app.json': JSON.stringify({
        ...JSON.parse(options()),
        include: ['src'],
        exclude: ['src/b.tsx'],
      }),
      'tsconfig.legacy.json': JSON.stringify({
        ...JSON.parse(options({ baseUrl: '.', paths: { 'solid-js': ['./shim/solid.js'] } })),
        include: ['src/b.tsx', 'shim'],
      }),
      'shim/solid.js': FILES['src/solid-wrapper.ts'].replace(
        '(fn: () => unknown, _options?: object)',
        '(fn, _options)',
      ),
      'src/a.tsx': source,
      'src/b.tsx': source,
    });
    const plugins = () => [
      tsconfigPaths({
        root: solution.root,
        projects: ['./tsconfig.app.json', './tsconfig.legacy.json'],
      }),
    ];
    try {
      for (const [files, concurrent] of [
        [['/src/a.tsx', '/src/b.tsx'], false],
        [['/src/b.tsx', '/src/a.tsx'], false],
        [['/src/a.tsx', '/src/b.tsx'], true],
      ] as const) {
        const { reported, errors } = await asks(
          [...files],
          true,
          plugins(),
          solution.root,
          concurrent,
        );
        expect(errors).toEqual([]);
        expect(reported, files.join(' ')).toEqual(['a.tsx solid/no-restated-default-options']);
      }
    } finally {
      solution.dispose();
    }
  }, 60_000);

  // opus-pr120 B2b: Vite resolves a module's imports from its full id, query included; a hook
  // may answer by it (a worker variant here). The ask does the same.
  it('asks from the full module id, query included', async () => {
    const byQuery: Plugin = {
      name: 'worker-solid',
      enforce: 'pre',
      resolveId(source, importer) {
        if (source === 'solid-js' && importer?.includes('?worker_file')) {
          return path.join(project.root, 'src/solid-wrapper.ts');
        }
        return null;
      },
    };
    const plugins = () => [tsconfigPaths({ root: project.root }), byQuery];
    expect(
      (await asks(['/src/counter.tsx?worker_file&type=module'], true, plugins())).reported,
    ).toEqual([]);
    // The same module without the query is Solid's.
    expect((await asks(['/src/counter.tsx'], true, plugins())).reported).toEqual([
      'counter.tsx solid/no-restated-default-options',
    ]);
  });
});

/** Node's own resolution of \`specifier\` from \`importer\`, as a resolved id. */
const node = (specifier: string, importer: string) => ({
  id: realpathSync(createRequire(importer.replace(/[?#].*$/, '')).resolve(specifier)),
});

describe('SolidIdentity', () => {
  it('lifts only the hooks’ entry, last, and only when a hook is there', () => {
    const hook = { name: 'paths', resolveId: () => null };
    const alias = [{ find: '~', replacement: '/src' }];
    const config = { resolve: { alias }, plugins: [hook] };
    expect(askRender(renderOption({}, config), config)?.aliases).toEqual([
      ...alias,
      { opaque: true, solidAsk: true },
    ]);
    // A custom resolver stays opaque; nothing to lift without a hook.
    const custom = { resolve: { alias: [{ ...alias[0], customResolver: () => null }] } };
    expect(askRender(renderOption({}, custom), custom)).toBeUndefined();
    expect(askRender(renderOption({}, { resolve: { alias } }), { resolve: { alias } })).toBe(
      undefined,
    );
  });

  it('reads the package a specifier or an installed file is of', () => {
    expect(solidPackageOf('solid-js/internal')).toBe('solid-js');
    expect(solidPackageOf('@solidjs/web/storage')).toBe('@solidjs/web');
    expect(solidPackageOf('solid-jsx')).toBeUndefined();
    expect(
      installedSolidPackage('/a/node_modules/.pnpm/x/node_modules/@solidjs/web/dist/web.js'),
    ).toEqual({ name: '@solidjs/web', dir: '/a/node_modules/.pnpm/x/node_modules/@solidjs/web' });
    // A dependency nested in the package is another package.
    expect(installedSolidPackage('/a/node_modules/solid-js/node_modules/x/index.js')).toBe(
      undefined,
    );
    expect(installedSolidPackage('/a/src/solid-js/index.js')).toBeUndefined();
  });

  it('proves nothing under a test runner, for a failed or external client resolution', async () => {
    const real = (specifier: string) => ({
      id: path.join(pluginRoot, 'node_modules', specifier, 'package.json'),
    });
    const code = `import { createSignal } from 'solid-js';`;
    const importer = path.join(pluginRoot, 'src/index.ts');
    expect(
      await new SolidIdentity(true).kept(async (s) => real(s), undefined, importer, code, false),
    ).toBe(false);
    expect(
      await new SolidIdentity(false).kept(async () => null, undefined, importer, code, false),
    ).toBe(false);
    const external = async (s: string) => ({ id: s, external: true });
    const client = { name: 'client', config: { consumer: 'client' } };
    const server = { name: 'ssr', config: { consumer: 'server' } };
    expect(await new SolidIdentity(false).kept(external, client, importer, code, false)).toBe(
      false,
    );
    // A server's external bare import is Node's: no hook of Vite's applies, and the copy it
    // finds from the module must be Solid 2's.
    expect(await new SolidIdentity(false).kept(external, server, importer, code, false)).toBe(true);
    expect(
      await new SolidIdentity(false).kept(external, server, '/nowhere/src/a.ts', code, false),
    ).toBe(false);
  });

  // #128: Node loads a server's external from where the code runs: a build's output folder; in
  // dev the module's own file, or the root for a deduplicated package (Vite's \`fetchModule\`).
  it("looks for a server external's Solid where Node loads it from", async () => {
    const code = `import { createSignal } from 'solid-js';`;
    const external = async (s: string) => ({ id: s, external: true });
    const nowhere = '/nowhere/src/a.ts';
    const inPlugin = path.join(pluginRoot, 'src/index.ts');
    const kept = (config: object, importer: string) =>
      new SolidIdentity(false).kept(
        external,
        { name: 'ssr', config: { consumer: 'server', ...config } },
        importer,
        code,
        false,
      );
    const build = (outDir: string) => ({ command: 'build', root: '/nowhere', build: { outDir } });
    // A build: the output's folder, whatever the source's.
    expect(await kept(build(path.join(pluginRoot, 'dist')), nowhere)).toBe(true);
    expect(await kept(build('/nowhere/dist'), inPlugin)).toBe(false);
    // Dev: the module's own file, or the root for a package in \`resolve.dedupe\`.
    const serve = { command: 'serve', root: pluginRoot };
    expect(await kept(serve, inPlugin)).toBe(true);
    expect(await kept(serve, nowhere)).toBe(false);
    expect(await kept({ ...serve, resolve: { dedupe: ['solid-js'] } }, nowhere)).toBe(true);
  }, 60_000);

  // #128: rolldown passes each import's \`kind\`; a build asks every kind the module may use.
  it('asks each kind of import a build may resolve, and only a static one in dev', async () => {
    const importer = path.join(pluginRoot, 'src/index.ts');
    const asked: string[] = [];
    const real = async (specifier: string, from: string, kind: string) => {
      asked.push(`${specifier} ${kind}`);
      return node(specifier, from);
    };
    const kinds = async (code: string, byKind: boolean) => {
      asked.length = 0;
      await new SolidIdentity(false).kept(real, undefined, importer, code, false, byKind);
      return asked.filter((ask) => ask.startsWith('solid-js ')).sort();
    };
    const statik = `import { createSignal } from 'solid-js';`;
    expect(await kinds(statik, true)).toEqual(['solid-js import-statement']);
    expect(await kinds(`${statik}\nconst later = () => import('solid-js');`, true)).toEqual([
      'solid-js dynamic-import',
      'solid-js import-statement',
    ]);
    expect(await kinds(`${statik}\nconst cjs = require('solid-js');`, true)).toEqual([
      'solid-js import-statement',
      'solid-js require-call',
    ]);
    expect(await kinds(`${statik}\nconst later = () => import('solid-js');`, false)).toEqual([
      'solid-js import-statement',
    ]);
    // A dynamic import sent elsewhere is not Solid's.
    const dynamicElsewhere = async (specifier: string, i: string, kind: string) =>
      kind === 'dynamic-import' ? { id: '/nowhere/solid.js' } : real(specifier, i, kind);
    const later = `${statik}\nconst later = () => import('solid-js');`;
    expect(
      await new SolidIdentity(false).kept(
        dynamicElsewhere,
        undefined,
        importer,
        later,
        false,
        true,
      ),
    ).toBe(false);
    expect(
      await new SolidIdentity(false).kept(
        dynamicElsewhere,
        undefined,
        importer,
        statik,
        false,
        true,
      ),
    ).toBe(true);
  });

  // #128: a deleted module's answers are forgotten; others' are kept.
  it("forgets a deleted module's answers", async () => {
    const code = `import { createSignal } from 'solid-js';`;
    let asks = 0;
    const real = async (specifier: string, from: string) => {
      asks++;
      return node(specifier, from);
    };
    const identity = new SolidIdentity(false);
    const a = path.join(pluginRoot, 'src/a.ts');
    const b = path.join(pluginRoot, 'src/b.ts');
    expect(await identity.kept(real, undefined, a, code, false)).toBe(true);
    expect(await identity.kept(real, undefined, `${b}?worker_file`, code, false)).toBe(true);
    const counted = asks;
    await identity.kept(real, undefined, a, code, false);
    await identity.kept(real, undefined, `${b}?worker_file`, code, false);
    expect(asks).toBe(counted);
    identity.drop(b);
    await identity.kept(real, undefined, a, code, false);
    expect(asks).toBe(counted);
    await identity.kept(real, undefined, `${b}?worker_file`, code, false);
    expect(asks).toBe(counted + 1);
  });
});

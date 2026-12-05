// The project store in the dev server and in builds (fork addition, ARCHITECTURE.md D10):
// `checks`' cross-module rule (`solid/no-accessor-as-prop`) across files, over Vite's own
// resolution (relative imports, aliases, barrels, virtual modules), recomputed for importers
// when a dependency's exports change, through deletes, renames and restarts; `hmrFacts`; and
// compile output unchanged by the store.
import { readFileSync, realpathSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { stripVTControlCharacters } from 'node:util';
import {
  createBuilder,
  createLogger,
  createServer,
  type Logger,
  type Plugin,
  type ViteDevServer,
} from 'vite';
import tsconfigPaths from 'vite-tsconfig-paths';
import { describe, expect, it } from 'vitest';
import { createProject } from '../test/fork-harness.js';
import type { Diagnostic } from '@yumemi-thomas/solid-toolchain-compiler';
import solidPlugin, { type Options } from './index.js';

const SIGNAL = `import { createSignal } from 'solid-js';
export const [count, setCount] = createSignal(0);
`;
const APP = `import { count } from './count';
export function App() {
  return <div data-count={count}>{count()}</div>;
}
`;
const FIXED_APP = `import { count } from './count';
export function App() {
  return <div data-count={count()}>{count()}</div>;
}
`;
const FILES: Record<string, string> = {
  'src/count.ts': SIGNAL,
  'src/App.tsx': APP,
  'src/Clean.tsx': `import { count } from './count';
export const Clean = () => <div data-count={count()} />;
`,
  // A barrel the plugin's filters never send through its transform (no Solid import), behind
  // an alias.
  'src/lib/index.ts': `export * from './theme';\n`,
  'src/lib/theme.ts': `import { createMemo } from 'solid-js';
export const theme = createMemo(() => 'dark');
`,
  'src/Themed.tsx': `import { theme } from '@lib';
export const Themed = () => <p data-theme={theme} />;
`,
  'src/Virtual.tsx': `import { level } from 'virtual:level';
export const V = () => <i data-level={level} />;
`,
  // Decided from the file alone.
  'src/Local.tsx': `import { createSignal } from 'solid-js';
export function Local() {
  const [n] = createSignal(0);
  return <b data-n={n} />;
}
`,
  'src/main.tsx': `import { render } from '@solidjs/web';
import { App } from './App';
import { Clean } from './Clean';
import { Themed } from './Themed';
render(() => <><App /><Clean /><Themed /></>, document.body);
`,
};

/** `virtual:level`, a module only a plugin provides. */
function virtualLevel(): Plugin {
  return {
    name: 'test:virtual-level',
    resolveId: (id) => (id === 'virtual:level' ? '\0virtual:level' : null),
    load: (id) =>
      id === '\0virtual:level'
        ? `import { createSignal } from 'solid-js';\nexport const [level] = createSignal(1);\n`
        : null,
  };
}

/**
 * A logger keeping the warnings (and the store's errors, which it logs rather than throws) this
 * plugin has Vite print, colors stripped.
 */
function capture() {
  const warnings: string[] = [];
  const logger: Logger = createLogger('silent');
  logger.warn = (message) => {
    const text = stripVTControlCharacters(message);
    if (text.includes('Plugin: solid\n') || text.startsWith('[plugin solid] ')) warnings.push(text);
  };
  logger.warnOnce = logger.warn;
  logger.error = logger.warn;
  return { logger, warnings };
}

const RULE = 'solid/no-accessor-as-prop';

/** A project whose one problem is the cross-module rule's (`App.tsx` passes an imported signal). */
const CROSS_MODULE_ONLY: Record<string, string> = {
  'src/count.ts': SIGNAL,
  'src/App.tsx': APP,
  'src/main.tsx': `import { render } from '@solidjs/web';
import { App } from './App';
render(() => <App />, document.body);
`,
};
const flagged = (warnings: string[]) =>
  warnings
    .filter((w) => w.includes(`(${RULE})`))
    .map((w) => w.split(':')[0].replace('[plugin solid] ', ''));

async function dev(
  root: string,
  options: Partial<Options>,
  run: (server: ViteDevServer, warnings: string[], api: any) => Promise<void>,
) {
  const { logger, warnings } = capture();
  const server = await createServer({
    configFile: false,
    customLogger: logger,
    root,
    cacheDir: path.join(root, '.vite'),
    appType: 'custom',
    server: { middlewareMode: true, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true, include: [] },
    resolve: { alias: { '@lib': path.join(root, 'src/lib') } },
    plugins: [virtualLevel(), solidPlugin({ ssr: true, ...options })],
  });
  const api = () =>
    (server.config.plugins.find((plugin) => plugin.name === 'solid') as any).api.project;
  try {
    await run(server, warnings, api);
  } finally {
    await server.close();
  }
}

const client = (server: ViteDevServer) => server.environments.client;

/**
 * The browser's re-import after a hot update: the module's transform, with the timestamp Vite
 * puts on it (through the plugin container, so it runs whatever Vite cached).
 */
async function reimport(server: ViteDevServer, file: string) {
  const code = readFileSync(file, 'utf8');
  await client(server).pluginContainer.transform(code, `${file}?t=${Date.now()}`);
}

describe('the cross-module rule in dev', () => {
  it("every form reaches the store at the compiler's resolved level", async () => {
    // Every cross-module rule the compiler registers: a new one needs a case here.
    const compiler = await import('@yumemi-thomas/solid-toolchain-compiler');
    expect(Object.keys(compiler.resolveChecks('solid/v2-strict')!.projectRules)).toEqual([RULE]);
    const project = createProject('solid-store-levels-', CROSS_MODULE_ONLY);
    const app = path.join(project.root, 'src/App.tsx');
    try {
      for (const [checks, severity] of [
        [true, 'warning'],
        ['solid/v2', 'error'],
        [['solid/v2-strict', 'solid/recommended'], 'error'],
        [{ extends: 'solid/v2', rules: { [RULE]: 'warn' } }, 'warning'],
        [{ [RULE]: 2 }, 'error'],
        [{ [RULE]: 'warn', 'solid/prefer-for': 'error' }, 'warning'],
        ['solid/recommended', null],
        [{ extends: 'solid/v2', rules: { [RULE]: 'off' } }, null],
      ] as const) {
        await dev(project.root, { checks: checks as Options['checks'] }, async (server, _, api) => {
          // The cross-module error is the store's: the transform succeeds.
          await client(server).transformRequest('/src/App.tsx');
          await api().settled();
          expect(
            api().diagnostics(app).map((d: Diagnostic) => d.severity),
            JSON.stringify(checks),
          ).toEqual(severity ? [severity] : []);
          if (!severity) expect(api().stats(), JSON.stringify(checks)).toBeNull();
        });
      }
    } finally {
      project.dispose();
    }
    // Eight dev servers. `virtualLevel` is another plugin's `resolveId` hook, so each server's
    // first report asks Vite's resolver about Solid's identity (#122), which waits for the
    // dependency optimizer's first run (about 0.3 s a server here; a running dev server has
    // paid it already).
  }, 15_000);

  it("a preset's cross-module error is logged in dev, not a failed transform", async () => {
    const project = createProject('solid-store-preset-', CROSS_MODULE_ONLY);
    try {
      await dev(project.root, { checks: 'solid/v2' }, async (server, warnings, api) => {
        const result = await client(server).transformRequest('/src/App.tsx');
        expect(result?.code).toContain('data-count');
        await api().settled();
        expect(flagged(warnings)).toEqual(['src/App.tsx']);
        expect(
          api()
            .diagnostics(path.join(project.root, 'src/App.tsx'))
            .map((d: Diagnostic) => d.severity),
        ).toEqual(['error']);
      });
    } finally {
      project.dispose();
    }
  }, 20_000);
  it('reports through relative imports, aliases, barrels and virtual modules', async () => {
    const project = createProject('solid-store-', FILES);
    try {
      await dev(project.root, { checks: true }, async (server, warnings, api) => {
        for (const url of [
          '/src/App.tsx',
          '/src/Clean.tsx',
          '/src/Themed.tsx',
          '/src/Virtual.tsx',
          '/src/Local.tsx',
        ]) {
          await client(server).transformRequest(url);
        }
        await api().settled();
        expect(flagged(warnings).sort()).toEqual([
          'src/App.tsx',
          'src/Local.tsx',
          'src/Themed.tsx',
          'src/Virtual.tsx',
        ]);
        const app = warnings.find((w) => w.startsWith('[plugin solid] src/App.tsx'))!;
        // The file, line and column, the message and the code frame.
        expect(app).toContain('src/App.tsx:3:27: `count` is a signal');
        expect(app).toContain('> 3 |   return <div data-count={count}>{count()}</div>;');
        expect(api().diagnostics(path.join(project.root, 'src/App.tsx'))).toHaveLength(1);
        expect(api().diagnostics(path.join(project.root, 'src/Clean.tsx'))).toEqual([]);
        // The compiled modules were recorded from their own compiles; the store parsed only
        // what a rule needed that no compile had given it yet: `count.ts` and `theme.ts` (the
        // browser had not requested them), the barrel (the plugin never transforms it) and
        // the virtual module.
        const stats = api().stats();
        expect(stats.observed).toBe(5);
        expect(stats.loaded).toBe(4);
      });
    } finally {
      project.dispose();
    }
  }, 20_000);

  it('rechecks importers after a dependency edit, and clears a fixed warning', async () => {
    const project = createProject('solid-store-edit-', FILES);
    const file = (name: string) => path.join(project.root, 'src', name);
    try {
      await dev(project.root, { checks: true }, async (server, warnings, api) => {
        await client(server).transformRequest('/src/App.tsx');
        await api().settled();
        expect(api().diagnostics(file('App.tsx'))).toHaveLength(1);

        // The export is no longer a signal: no transform follows (nothing requested the
        // module), the store reads the file.
        writeFileSync(file('count.ts'), 'export const count = 1;\n');
        server.watcher.emit('change', file('count.ts'));
        await api().settled();
        expect(api().diagnostics(file('App.tsx'))).toEqual([]);

        // A signal again, through the module's next transform (as the browser's re-import).
        writeFileSync(file('count.ts'), SIGNAL);
        server.watcher.emit('change', file('count.ts'));
        await reimport(server, file('count.ts'));
        await api().settled();
        expect(api().diagnostics(file('App.tsx'))).toHaveLength(1);
        // Reported again, without App.tsx being transformed again.
        expect(flagged(warnings)).toEqual(['src/App.tsx', 'src/App.tsx']);

        // Fixed in the importer.
        writeFileSync(file('App.tsx'), FIXED_APP);
        server.watcher.emit('change', file('App.tsx'));
        await reimport(server, file('App.tsx'));
        await api().settled();
        expect(api().diagnostics(file('App.tsx'))).toEqual([]);
        expect(api().all().size).toBe(0);
        // Only the edit no transform followed was read from disk; the others came with their
        // transforms (the module's own compile for App.tsx, one parse).
        expect(api().stats().loads.edit).toBe(1);
        expect(api().stats().observed).toBe(2);
      });
    } finally {
      project.dispose();
    }
  }, 20_000);

  // The store prints and returns only the fixes the CLI and the language server offer: a
  // `.tsrx` file's checked to load again as TSRX (once per text, when reported), a script's as
  // the rule wrote them.
  it('prints and returns only fixes that load again', async () => {
    const VIEW = `import { createSignal } from 'solid-js';
export function View(props) @{
  const [n] = createSignal(0);
  @if (props.on) {
    <h1 data-n={n}>{n()}</h1>
  }
}
`;
    const project = createProject('solid-store-fixes-', {
      'src/Local.tsx': FILES['src/Local.tsx'],
      'src/View.tsrx': VIEW,
    });
    const view = path.join(project.root, 'src/View.tsrx');
    // Fixes a rule could offer, added to the store's diagnostics of `View.tsrx` before it
    // reports them: one that breaks the file (the `@` of `@if` removed), one that does not.
    const compiler = await import('@yumemi-thomas/solid-toolchain-compiler');
    const prototype = Object.getPrototypeOf(compiler.createDevProject({})!);
    const drain = prototype.drain;
    const at = VIEW.indexOf('@if');
    const on = VIEW.indexOf('props.on');
    prototype.drain = function (this: any) {
      if (!this.injected) {
        this.injected = true;
        this.native.__injectFix(view, 'broken', at, at + 1, '');
        this.native.__injectFix(view, 'valid', on, on + 'props.on'.length, '(props.on)');
      }
      return drain.call(this);
    };
    try {
      await dev(project.root, { checks: true }, async (server, warnings, api) => {
        await client(server).transformRequest('/src/Local.tsx');
        await client(server).transformRequest('/src/View.tsrx');
        await api().settled();
        expect(flagged(warnings).sort()).toEqual(['src/Local.tsx', 'src/View.tsrx']);
        const printed = (file: string) =>
          warnings
            .find((w) => w.startsWith(`[plugin solid] ${file}`))!
            .split('\n')
            .filter((line) => line.startsWith('  Fix: '));
        expect(printed('src/Local.tsx')).toEqual(['  Fix: Call `n`']);
        expect(printed('src/View.tsrx')).toEqual(['  Fix: Call `n`']);
        const offered = (list: Diagnostic[]) => list.map((d) => d.suggestions?.map((s) => s.message));
        expect(offered(api().diagnostics(view))).toEqual([['Call `n`', 'valid']]);
        expect(offered(api().all().get(view)!)).toEqual([['Call `n`', 'valid']]);
        expect(offered(api().diagnostics(path.join(project.root, 'src/Local.tsx')))).toEqual([
          ['Call `n`'],
        ]);
        // Checked once each, when reported: the rule's fix and the two injected.
        expect(api().stats().fixLoads).toBe(3);
        await client(server).transformRequest('/src/View.tsrx');
        await api().settled();
        expect(api().stats().fixLoads).toBe(3);
      });
    } finally {
      prototype.drain = drain;
      project.dispose();
    }
  }, 20_000);

  it('follows deletes and renames', async () => {
    const project = createProject('solid-store-files-', FILES);
    const file = (name: string) => path.join(project.root, 'src', name);
    try {
      await dev(project.root, { checks: true }, async (server, _warnings, api) => {
        await client(server).transformRequest('/src/App.tsx');
        await api().settled();
        expect(api().diagnostics(file('App.tsx'))).toHaveLength(1);

        rmSync(file('count.ts'));
        server.watcher.emit('unlink', file('count.ts'));
        await api().settled();
        expect(api().diagnostics(file('App.tsx'))).toEqual([]);

        // Back under another name: the import resolves to it once it is created.
        writeFileSync(file('count.tsx'), SIGNAL);
        server.watcher.emit('add', file('count.tsx'));
        await api().settled();
        expect(api().diagnostics(file('App.tsx'))).toHaveLength(1);

        // Renamed away: unresolved again; the importer follows the new name.
        renameSync(file('count.tsx'), file('signals.ts'));
        server.watcher.emit('unlink', file('count.tsx'));
        server.watcher.emit('add', file('signals.ts'));
        await api().settled();
        expect(api().diagnostics(file('App.tsx'))).toEqual([]);
        writeFileSync(file('App.tsx'), APP.replace("'./count'", "'./signals'"));
        server.watcher.emit('change', file('App.tsx'));
        await reimport(server, file('App.tsx'));
        await api().settled();
        expect(api().diagnostics(file('App.tsx'))).toHaveLength(1);
      });
    } finally {
      project.dispose();
    }
  }, 20_000);

  it('starts over with a restarted server', async () => {
    const project = createProject('solid-store-restart-', FILES);
    try {
      await dev(project.root, { checks: true }, async (server, warnings, api) => {
        await client(server).transformRequest('/src/App.tsx');
        await api().settled();
        const before = api().stats();
        await server.restart();
        expect(api().stats()).toBeNull();
        await client(server).transformRequest('/src/App.tsx');
        await api().settled();
        expect(api().stats()).toMatchObject({ files: before.files, observed: 1 });
        expect(flagged(warnings)).toEqual(['src/App.tsx', 'src/App.tsx']);
      });
    } finally {
      project.dispose();
    }
  }, 20_000);

  it("feeds the store under the server functions' own directive too", async () => {
    const project = createProject('solid-store-directive-', FILES);
    try {
      await dev(
        project.root,
        { checks: true, serverFunctions: { directive: 'use remote' } },
        async (server, warnings, api) => {
          await client(server).transformRequest('/src/App.tsx');
          await api().settled();
          // The compile's analysis, under the configured directive, is the store's.
          expect(api().stats().observed).toBe(1);
          expect(flagged(warnings)).toEqual(['src/App.tsx']);
        },
      );
    } finally {
      project.dispose();
    }
  }, 20_000);

  it('feeds the store from the server environment too', async () => {
    const project = createProject('solid-store-ssr-', FILES);
    try {
      await dev(project.root, { checks: true }, async (server, warnings, api) => {
        await server.environments.ssr.transformRequest('/src/App.tsx');
        await client(server).transformRequest('/src/App.tsx');
        await api().settled();
        // One record of one text, however many environments compile it.
        expect(api().stats().observed).toBe(1);
        expect(flagged(warnings)).toEqual(['src/App.tsx']);
      });
    } finally {
      project.dispose();
    }
  }, 20_000);

  it('compiles the same with and without the store', async () => {
    const project = createProject('solid-store-same-', FILES);
    const rules = {
      'solid/components-return-once': 'warn',
      'solid/no-destructure': 'warn',
      'solid/no-react-specific-props': 'warn',
      'solid/prefer-for': 'warn',
      'solid/reactivity': 'warn',
    } as const;
    const outputs = async (options: Partial<Options>) => {
      const out: string[] = [];
      await dev(project.root, options, async (server) => {
        for (const url of ['/src/App.tsx', '/src/Themed.tsx', '/src/Local.tsx', '/src/count.ts']) {
          for (const environment of [client(server), server.environments.ssr]) {
            const result = await environment.transformRequest(url);
            out.push(result!.code, JSON.stringify(result!.map));
          }
        }
      });
      return out;
    };
    try {
      const without = await outputs({ checks: rules });
      expect(await outputs({ checks: true })).toEqual(without);
      expect(await outputs({ checks: rules, hmrFacts: true })).toEqual(without);
    } finally {
      project.dispose();
    }
  }, 20_000);

  it('exposes the exports facts with `hmrFacts`', async () => {
    const project = createProject('solid-store-facts-', FILES);
    const file = (name: string) => path.join(project.root, 'src', name);
    try {
      await dev(project.root, { hmrFacts: true }, async (server, warnings, api) => {
        await client(server).transformRequest('/src/App.tsx');
        await client(server).transformRequest('/src/count.ts');
        await api().settled();
        expect(api().exports(file('App.tsx'))).toEqual({
          exports: { App: 'component' },
          components: true,
        });
        expect(api().exports(file('count.ts'))).toEqual({
          exports: { count: 'signal', setCount: 'function' },
          components: false,
        });
        // No rule without `checks`.
        expect(flagged(warnings)).toEqual([]);
      });
    } finally {
      project.dispose();
    }
  }, 20_000);
});

describe('the cross-module rule in builds', () => {
  async function buildApp(root: string, options: Partial<Options>) {
    const { logger, warnings } = capture();
    const chunks: string[] = [];
    const builder = await createBuilder({
      configFile: false,
      customLogger: logger,
      root,
      cacheDir: path.join(root, '.vite'),
      mode: 'production',
      resolve: { alias: { '@lib': path.join(root, 'src/lib') } },
      environments: {
        client: {
          build: {
            write: false,
            minify: false,
            rollupOptions: { input: path.join(root, 'src/main.tsx') },
          },
        },
      },
      plugins: [
        virtualLevel(),
        solidPlugin(options),
        {
          name: 'test:chunks',
          generateBundle(_, bundle) {
            for (const output of Object.values(bundle)) {
              if (output.type === 'chunk') chunks.push(output.code);
            }
          },
        },
      ],
    });
    await builder.buildApp();
    const api = (builder.config.plugins.find((plugin) => plugin.name === 'solid') as any).api
      .project;
    return { warnings, chunks, stats: api.stats() };
  }

  it('is off without the rule, and reports it once every module is built', async () => {
    const project = createProject('solid-store-build-', FILES);
    try {
      const off = await buildApp(project.root, { checks: { 'solid/prefer-for': 'warn' } });
      expect(off.stats).toBeNull();
      const on = await buildApp(project.root, { checks: true });
      expect(on.chunks).toEqual(off.chunks);
      const reported = on.warnings.filter((w) => w.includes(`(${RULE})`));
      expect(reported.map((w) => /at (\S+):\d+:\d+/.exec(w)?.[1]).sort()).toEqual([
        path.join(project.root, 'src/App.tsx'),
        path.join(project.root, 'src/Themed.tsx'),
      ]);
    } finally {
      project.dispose();
    }
  }, 20_000);

  it("a preset's cross-module error fails the build", async () => {
    const project = createProject('solid-store-build-preset-', CROSS_MODULE_ONLY);
    try {
      await expect(buildApp(project.root, { checks: 'solid/v2' })).rejects.toThrow(/data-count/);
    } finally {
      project.dispose();
    }
  }, 20_000);

  it('fails the build at "error"', async () => {
    const project = createProject('solid-store-build-error-', FILES);
    try {
      await expect(buildApp(project.root, { checks: { [RULE]: 'error' } })).rejects.toThrow(
        /data-count/,
      );
    } finally {
      project.dispose();
    }
  }, 20_000);
});

// #122: the store's rule reads Solid's identity from specifiers alone (`createSignal` imported
// from `solid-js` makes a signal). Under another plugin's `resolveId` hook it reports only where
// Vite's resolver proved Solid's identity for every module a report rests on (the reporting
// module; the module declaring an imported signal), as the module checks do (#120).
describe("the cross-module rule under another plugin's resolveId hook", () => {
  const pluginRoot = fileURLToPath(new URL('..', import.meta.url));
  const IDENTITY_FILES: Record<string, string> = {
    'tsconfig.json': JSON.stringify({
      compilerOptions: {
        baseUrl: '.',
        paths: { '~/*': ['src/*'] },
        jsx: 'preserve',
        jsxImportSource: 'solid-js',
        module: 'esnext',
        moduleResolution: 'bundler',
      },
      include: ['src'],
    }),
    'src/count.ts': SIGNAL,
    'src/App.tsx': APP,
    'src/Local.tsx': FILES['src/Local.tsx'],
    // What a hook may send `solid-js` to: Solid's exports, with a `createSignal` whose first
    // item is the value itself, no accessor (by path, so no hook applies to its own import).
    'src/solid-wrapper.ts': `export * from ${JSON.stringify(
      realpathSync(path.join(pluginRoot, 'node_modules/solid-js/dist/solid.dev.js')),
    )};
export const createSignal = <T,>(value: T) => [value, (_next: T) => {}] as const;
`,
    'src/main.tsx': `import { render } from '@solidjs/web';
import { App } from '~/App';
import { Local } from './Local';
render(() => <><App /><Local /></>, document.body);
`,
  };

  /** A hook sending `solid-js` to the wrapper, from the importers `only` takes (every one). */
  const wrapSolid = (root: string, only: (importer: string) => boolean = () => true): Plugin => ({
    name: 'test:wrap-solid',
    enforce: 'pre',
    resolveId(source, importer) {
      if (
        source === 'solid-js' &&
        importer &&
        !importer.includes('solid-wrapper') &&
        only(importer)
      ) {
        return path.join(root, 'src/solid-wrapper.ts');
      }
    },
  });

  async function devWith(
    root: string,
    plugins: Plugin[],
    run: (server: ViteDevServer, warnings: string[], api: any) => Promise<void>,
    extra: object = {},
  ) {
    const { logger, warnings } = capture();
    const server = await createServer({
      configFile: false,
      customLogger: logger,
      root,
      cacheDir: path.join(root, '.vite'),
      appType: 'custom',
      server: { middlewareMode: true, hmr: false, watch: null },
      optimizeDeps: { noDiscovery: true, include: [] },
      plugins: [...plugins, solidPlugin({ ssr: true, checks: true })],
      ...extra,
    });
    const api = (server.config.plugins.find((plugin) => plugin.name === 'solid') as any).api
      .project;
    try {
      await run(server, warnings, api);
    } finally {
      await server.close();
    }
  }

  /** What the store reports with `plugins` in dev, by file (the warnings and the API agree). */
  async function reported(root: string, plugins: Plugin[], extra: object = {}) {
    let files: string[] = [];
    await devWith(
      root,
      plugins,
      async (server, warnings, api) => {
        for (const url of ['/src/App.tsx', '/src/Local.tsx']) {
          await client(server).transformRequest(url);
        }
        await api.settled();
        files = flagged(warnings).sort();
        expect(
          [...api.all().keys()].map((id: string) => path.relative(root, id)).sort(),
        ).toEqual(files);
      },
      extra,
    );
    return files;
  }

  it('is silent where a hook sends `solid-js` elsewhere, by the modules a report rests on', async () => {
    const project = createProject('solid-store-identity-', IDENTITY_FILES);
    const { root } = project;
    try {
      // No hook: Solid's by premise, as before.
      expect(await reported(root, [])).toEqual(['src/App.tsx', 'src/Local.tsx']);
      // Every module's `solid-js` is the wrapper's: no report rests on Solid's.
      expect(await reported(root, [wrapSolid(root)])).toEqual([]);
      // Only `count.ts`'s: `App.tsx`'s report rests on it (its signal is declared there).
      expect(await reported(root, [wrapSolid(root, (i) => i.endsWith('/count.ts'))])).toEqual([
        'src/Local.tsx',
      ]);
      // Only `Local.tsx`'s: `App.tsx` and `count.ts` keep Solid's.
      expect(await reported(root, [wrapSolid(root, (i) => i.endsWith('/Local.tsx'))])).toEqual([
        'src/App.tsx',
      ]);
    } finally {
      project.dispose();
    }
  });

  it('is silent where `resolve.alias` touches Solid, with no hook (#130)', async () => {
    const project = createProject('solid-store-identity-alias-', IDENTITY_FILES);
    const { root } = project;
    const wrapper = path.join(root, 'src/solid-wrapper.ts');
    const alias = (entries: object[]) => ({ resolve: { alias: entries } });
    const own = { find: '~', replacement: path.join(root, 'src') };
    try {
      // An alias of the project's own sources: Solid's, as before.
      expect(await reported(root, [], alias([own]))).toEqual(['src/App.tsx', 'src/Local.tsx']);
      // `solid-js` aliased to the wrapper (the module checks are silent there): so is the store.
      expect(
        await reported(root, [], alias([own, { find: /^solid-js$/, replacement: wrapper }])),
      ).toEqual([]);
      // A `customResolver` may send any import anywhere: nothing is proven.
      const customResolver = () => null;
      expect(
        await reported(root, [], alias([{ ...own, customResolver }])),
      ).toEqual([]);
    } finally {
      project.dispose();
    }
  });

  it('reports where the hook keeps Solid in place, never under Vitest', async () => {
    const project = createProject('solid-store-identity-kept-', IDENTITY_FILES);
    const { root } = project;
    try {
      // A hook that keeps Solid's packages in place (`vite-tsconfig-paths` resolves `~/App`).
      expect(await reported(root, [tsconfigPaths()])).toEqual(['src/App.tsx', 'src/Local.tsx']);
      // Under Vitest (`vi.mock` replaces modules after resolution), a hook proves nothing...
      expect(await reported(root, [tsconfigPaths()], { mode: 'test' })).toEqual([]);
      // ...and without one, Solid's by premise as before.
      expect(await reported(root, [], { mode: 'test' })).toEqual([
        'src/App.tsx',
        'src/Local.tsx',
      ]);
    } finally {
      project.dispose();
    }
  });

  it('filters again once the identity answers are forgotten', async () => {
    const project = createProject('solid-store-identity-forget-', IDENTITY_FILES);
    const { root } = project;
    let wrapped = true;
    try {
      await devWith(root, [wrapSolid(root, () => wrapped)], async (server, warnings, api) => {
        await client(server).transformRequest('/src/App.tsx');
        await api.settled();
        expect(flagged(warnings)).toEqual([]);
        // The hook now keeps `solid-js` in place; a tsconfig edit forgets what was asked.
        wrapped = false;
        await client(server).pluginContainer.watchChange(path.join(root, 'tsconfig.json'), {
          event: 'update',
        });
        await api.settled();
        expect(flagged(warnings)).toEqual(['src/App.tsx']);
        // And back: the report goes.
        wrapped = true;
        await client(server).pluginContainer.watchChange(path.join(root, 'tsconfig.json'), {
          event: 'update',
        });
        await api.settled();
        expect(api.all().size).toBe(0);
      });
    } finally {
      project.dispose();
    }
  });

  it('in a build, as in dev', async () => {
    const project = createProject('solid-store-identity-build-', IDENTITY_FILES);
    const { root } = project;
    const build = async (plugins: Plugin[], resolve?: object) => {
      const { logger, warnings } = capture();
      const builder = await createBuilder({
        configFile: false,
        customLogger: logger,
        root,
        cacheDir: path.join(root, '.vite'),
        mode: 'production',
        environments: {
          client: {
            build: {
              write: false,
              minify: false,
              rollupOptions: { input: path.join(root, 'src/main.tsx') },
            },
          },
        },
        plugins: [...plugins, solidPlugin({ checks: true })],
        ...(resolve && { resolve }),
      });
      await builder.buildApp();
      return warnings
        .filter((w) => w.includes(`(${RULE})`))
        .map((w) => path.relative(root, /at (\S+):\d+:\d+/.exec(w)![1]))
        .sort();
    };
    try {
      expect(await build([tsconfigPaths()])).toEqual(['src/App.tsx', 'src/Local.tsx']);
      expect(await build([tsconfigPaths(), wrapSolid(root)])).toEqual([]);
      const countOnly = wrapSolid(root, (importer) => importer.endsWith('/count.ts'));
      expect(await build([tsconfigPaths(), countOnly])).toEqual(['src/Local.tsx']);
      // `resolve.alias` sending `solid-js` to the wrapper, with no hook (#130): silent.
      expect(
        await build([], {
          alias: [
            { find: '~', replacement: path.join(root, 'src') },
            { find: /^solid-js$/, replacement: path.join(root, 'src/solid-wrapper.ts') },
          ],
        }),
      ).toEqual([]);
      expect(
        await build([], { alias: [{ find: '~', replacement: path.join(root, 'src') }] }),
      ).toEqual(['src/App.tsx', 'src/Local.tsx']);
    } finally {
      project.dispose();
    }
  }, 20_000);
});

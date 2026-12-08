// `checks` (fork addition): the compiler's lint rules run inside the module's one native
// compile and reach Vite as warnings (file, line, column, code frame, rule id, fix) or, at
// "error", as a failed transform; once per problem and file version across the client and SSR
// environments; never for node_modules or files the plugin excludes.
import { writeFileSync } from 'node:fs';
import path from 'node:path';
import { stripVTControlCharacters } from 'node:util';
import {
  build,
  createBuilder,
  createLogger,
  createServer,
  type Logger,
  type Rollup,
} from 'vite';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { createProject } from '../test/fork-harness.js';
import solidPlugin, { type Options } from './index.js';

const LIST = `export function List(props: { items: string[] }) {
  return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;
}
`;
const GREETING = `export function Greeting({ name }: { name: string }) {
  return <h1>{name}</h1>;
}
`;
const FILES: Record<string, string> = {
  'src/List.tsx': LIST,
  'src/Greeting.tsx': GREETING,
  // #232: a list both builds make the same (a signal written in a handler only), rows showing
  // primitives: the fix even under hydration (docs/rules/prefer-for.md).
  'src/Rows.tsx': `import { createSignal } from 'solid-js';
export function Rows() {
  const [rows, setRows] = createSignal(['a', 'b']);
  return (
    <>
      <button onClick={() => setRows([...rows(), 'c'])} />
      <ul>{[...rows()].map((x) => <li title={typeof x === 'string' ? x : ''}>-</li>)}</ul>
    </>
  );
}
`,
  'src/Clean.tsx': `export function Clean(props: { name: string }) {\n  return <p>{props.name}</p>;\n}\n`,
  // The asset URL becomes an import ahead of the compile: positions map back.
  'src/Logo.tsx': `export function Logo(props: { items: string[] }) {
  const logo = <img src="./logo.png" />;
  return <ul>{logo}{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;
}
`,
  'src/logo.png': 'png',
  'src/vendor/node_modules/lib/Bad.tsx': GREETING,
  'src/excluded/Bad.tsx': GREETING,
  'src/main.tsx': `import { render } from '@solidjs/web';
import { List } from './List';
import { Greeting } from './Greeting';
import { Greeting as Vendor } from './vendor/node_modules/lib/Bad';
render(() => <><List items={[]} /><Greeting name="a" /><Vendor name="b" /></>, document.body);
`,
  'src/entry-server.tsx': `import { renderToString } from '@solidjs/web';
import { List } from './List';
import { Greeting } from './Greeting';
import { Greeting as Vendor } from './vendor/node_modules/lib/Bad';
export const render = () => renderToString(() => <><List items={[]} /><Greeting name="a" /><Vendor name="b" /></>);
`,
};

let project: ReturnType<typeof createProject>;
beforeAll(() => {
  project = createProject('solid-checks-', FILES);
});
afterAll(() => project.dispose());

const file = (name: string) => path.join(project.root, 'src', name);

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

const rule = (warnings: string[], id: string) => warnings.filter((w) => w.includes(`(${id})`));

async function dev(options: Partial<Options>, run: (server: any) => Promise<void>) {
  const { logger, warnings } = capture();
  const server = await createServer({
    configFile: false,
    customLogger: logger,
    root: project.root,
    cacheDir: path.join(project.root, '.vite'),
    appType: 'custom',
    server: { middlewareMode: true, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true, include: [] },
    // An excluded file's JSX is Vite's to compile: classic, so it imports nothing.
    oxc: { jsx: { runtime: 'classic' } },
    plugins: [solidPlugin({ ssr: true, exclude: ['src/excluded/**'], ...options })],
  });
  try {
    await run(server);
  } finally {
    await server.close();
  }
  return warnings;
}

async function buildApp(options: Partial<Options>) {
  const { logger, warnings } = capture();
  const builder = await createBuilder({
    configFile: false,
    customLogger: logger,
    root: project.root,
    cacheDir: path.join(project.root, '.vite'),
    mode: 'production',
    environments: {
      client: {
        build: { write: false, minify: false, rollupOptions: { input: file('main.tsx') } },
      },
      ssr: {
        build: { write: false, minify: false, rollupOptions: { input: file('entry-server.tsx') } },
      },
    },
    plugins: [solidPlugin({ ssr: true, ...options })],
  });
  await builder.buildApp();
  return warnings;
}

describe('checks in dev', () => {
  it('reports a rule once with its file, line, column and code frame', async () => {
    const warnings = await dev({ checks: true }, async (server) => {
      await server.environments.client.transformRequest('/src/List.tsx');
      await server.environments.ssr.transformRequest('/src/List.tsx');
      await server.environments.client.transformRequest('/src/Clean.tsx');
    });
    expect(warnings).toHaveLength(1);
    const [warning] = warnings;
    expect(warning).toContain('(solid/prefer-for)');
    expect(warning).toContain('Plugin: solid');
    expect(warning).toContain(`File: ${file('List.tsx')}:2:14`);
    expect(warning).toContain(
      '> 2 |   return <ul>{Array.from(props.items).map((item) => <li>{item}</li>)}</ul>;',
    );
    expect(warning).toMatch(/\n\s+\| {15}\^\n/);
  });

  it('maps the position back through rewrites before the compile', async () => {
    const warnings = await dev({ checks: true }, async (server) => {
      await server.environments.client.transformRequest('/src/Logo.tsx');
    });
    expect(warnings).toHaveLength(1);
    expect(warnings[0]).toContain(`File: ${file('Logo.tsx')}:3:20`);
    expect(warnings[0]).toContain('> 3 |   return <ul>{logo}{Array.from(props.items).map');
  });

  it('reports a fix when the rule has one', async () => {
    const warnings = await dev({ checks: { 'solid/prefer-for': 'warn' } }, async (server) => {
      await server.environments.client.transformRequest('/src/Rows.tsx');
    });
    expect(warnings).toHaveLength(1);
    expect(warnings[0]).toMatch(/\(solid\/prefer-for\)\n {2}Fix: .*For/);
  });

  it('withholds the fix where the facts cannot prove it keeps the rows (#232)', async () => {
    // A prop's list, the server's maybe another, and items not proven primitives.
    const warnings = await dev({ checks: { 'solid/prefer-for': 'warn' } }, async (server) => {
      await server.environments.client.transformRequest('/src/List.tsx');
    });
    expect(warnings).toHaveLength(1);
    expect(warnings[0]).toContain('(solid/prefer-for)');
    expect(warnings[0]).not.toContain('Fix:');
  });

  it('reports again for a new version of the file', async () => {
    const warnings = await dev({ checks: true }, async (server) => {
      await server.environments.client.transformRequest('/src/List.tsx');
      writeFileSync(file('List.tsx'), `\n${LIST}`);
      try {
        for (const environment of [server.environments.client, server.environments.ssr]) {
          const module = environment.moduleGraph.getModuleById(file('List.tsx'));
          if (module) environment.moduleGraph.invalidateModule(module);
          await environment.transformRequest('/src/List.tsx');
        }
      } finally {
        writeFileSync(file('List.tsx'), LIST);
      }
    });
    expect(warnings.map((w) => w.match(/List\.tsx:(\d+):/)?.[1])).toEqual(['2', '3']);
  });

  it('runs only the rules not turned off, and nothing by default', async () => {
    const only = await dev(
      { checks: { 'solid/prefer-for': 'off', 'solid/no-destructure': 'warn' } },
      async (server) => {
        await server.environments.client.transformRequest('/src/List.tsx');
        await server.environments.client.transformRequest('/src/Greeting.tsx');
      },
    );
    expect(only).toHaveLength(1);
    expect(only[0]).toContain('(solid/no-destructure)');
    for (const checks of [undefined, false]) {
      const none = await dev({ checks }, async (server) => {
        await server.environments.client.transformRequest('/src/List.tsx');
        await server.environments.client.transformRequest('/src/Greeting.tsx');
      });
      expect(none).toEqual([]);
    }
  });

  it('does not check node_modules or excluded files', async () => {
    const warnings = await dev({ checks: true }, async (server) => {
      await server.environments.client.transformRequest('/src/vendor/node_modules/lib/Bad.tsx');
      await server.environments.ssr.transformRequest('/src/vendor/node_modules/lib/Bad.tsx');
      await server.environments.client.transformRequest('/src/excluded/Bad.tsx');
    });
    expect(warnings).toEqual([]);
  });

  it('fails the transform at "error", positioned for the overlay', async () => {
    await dev({ checks: { 'solid/no-destructure': 'error' } }, async (server) => {
      for (const environment of [server.environments.client, server.environments.ssr]) {
        const error: any = await environment
          .transformRequest('/src/Greeting.tsx')
          .catch((e: unknown) => e);
        expect(error).toBeInstanceOf(Error);
        expect(error.code).toBe('solid/no-destructure');
        expect(error.message).toContain('(solid/no-destructure)');
        expect(error.plugin).toBe('solid');
        expect(error.id).toBe(file('Greeting.tsx'));
        expect(error.loc).toEqual({ file: file('Greeting.tsx'), line: 1, column: 25 });
        expect(error.frame).toContain('> 1 | export function Greeting({ name }');
      }
    });
  });
});

describe('checks in vite build', () => {
  it('reports each problem once across the client and SSR builds', async () => {
    const warnings = await buildApp({ checks: true });
    const prefer = rule(warnings, 'solid/prefer-for');
    const destructure = rule(warnings, 'solid/no-destructure');
    expect(prefer).toHaveLength(1);
    expect(destructure).toHaveLength(1);
    expect(prefer[0]).toContain(`at ${file('List.tsx')}:2:15`);
    expect(prefer[0]).toContain('> 2 |   return <ul>{Array.from(props.items).map');
    expect(destructure[0]).toContain(`at ${file('Greeting.tsx')}:1:26`);
    expect(warnings.some((w) => w.includes('node_modules/lib/Bad.tsx'))).toBe(false);
  }, 60_000);

  it('fails the build at "error"', async () => {
    await expect(buildApp({ checks: { 'solid/no-destructure': 'error' } })).rejects.toThrow(
      /solid\/no-destructure/,
    );
  }, 60_000);

  it('reports nothing without checks', async () => {
    const warnings = await buildApp({});
    expect(warnings.filter((w) => /\(solid\//.test(w))).toEqual([]);
  }, 60_000);
});

describe('checks presets', () => {
  it('`true` keeps every rule a warning: nothing fails', async () => {
    const warnings = await dev({ checks: true }, async (server) => {
      await server.environments.client.transformRequest('/src/List.tsx');
      await server.environments.client.transformRequest('/src/Greeting.tsx');
    });
    expect(rule(warnings, 'solid/prefer-for')).toHaveLength(1);
    expect(rule(warnings, 'solid/no-destructure')).toHaveLength(1);
  });

  it("a preset's levels: its errors fail the transform", async () => {
    await dev({ checks: 'solid/v2-strict' }, async (server) => {
      const error: any = await server.environments.client
        .transformRequest('/src/Greeting.tsx')
        .catch((e: unknown) => e);
      expect(error).toBeInstanceOf(Error);
      expect(error.code).toBe('solid/no-destructure');
    });
  });

  it('`{ extends, rules }`: rules over the presets, in every level form', async () => {
    const warnings = await dev(
      {
        checks: {
          extends: ['solid/recommended', 'solid/v2'],
          rules: { 'solid/no-destructure': 1, 'solid/prefer-for': ['warn'] },
        },
      },
      async (server) => {
        await server.environments.client.transformRequest('/src/List.tsx');
        await server.environments.client.transformRequest('/src/Greeting.tsx');
      },
    );
    expect(rule(warnings, 'solid/prefer-for')).toHaveLength(1);
    expect(rule(warnings, 'solid/no-destructure')).toHaveLength(1);
  });

  it('a plugin rule the compiler does not implement is ignored; unread options warn once', async () => {
    const { logger, warnings } = capture();
    const all: string[] = [];
    const warn = logger.warn;
    logger.warn = (message, options) => {
      all.push(stripVTControlCharacters(message));
      warn(message, options);
    };
    const server = await createServer({
      configFile: false,
      customLogger: logger,
      root: project.root,
      cacheDir: path.join(project.root, '.vite'),
      appType: 'custom',
      server: { middlewareMode: true, hmr: false, watch: null },
      optimizeDeps: { noDiscovery: true, include: [] },
      plugins: [
        solidPlugin({
          checks: {
            rules: {
              'solid/jsx-no-undef': [2, { typescriptEnabled: true }],
              'solid/prefer-for': ['error', { nope: true }],
              'solid/no-destructure': 'off',
            },
          },
        }),
      ],
    });
    try {
      await server.environments.client.transformRequest('/src/Clean.tsx');
    } finally {
      await server.close();
    }
    expect(warnings).toEqual([]);
    expect(all.filter((line) => line.includes('`checks`'))).toEqual([
      '[@solidjs/vite-plugin] `checks`: rules: `solid/prefer-for` has no option `nope`; ignored',
    ]);
  });

  it('a preset fails the build at "error"', async () => {
    await expect(buildApp({ checks: 'solid/v2' })).rejects.toThrow(/solid\/(no-destructure|prefer-for)/);
  }, 60_000);
});

describe('checks option', () => {
  it('rejects what is not a configuration', () => {
    expect(() => solidPlugin({ checks: 1 as never })).toThrow(/takes a boolean, a preset name/);
    expect(() => solidPlugin({ checks: [1] as never })).toThrow(/takes a boolean, a preset name/);
  });

  it('rejects an unknown rule, preset or level once, at config', async () => {
    await expect(
      dev({ checks: { 'solid/nope': 'warn' } as never }, async () => {}),
    ).rejects.toThrow(/unknown rule `solid\/nope`/);
    await expect(dev({ checks: 'solid/v3' as never }, async () => {})).rejects.toThrow(
      /unknown preset `solid\/v3`/,
    );
    await expect(
      dev({ checks: { 'solid/prefer-for': 'on' as never } }, async () => {}),
    ).rejects.toThrow(/unknown level `on`/);
  });
});

// `solid/no-invalid-server-capture` in Vite: where the server-function pass runs on a module,
// its compile error is the report (it rejects the module in every environment before the JSX
// compile's rules run); where no pass runs (server functions off, the module outside their
// filter, another directive configured), the function stays in place and nothing is reported.
// Never the rule and the compile error for the same capture.
describe('checks: solid/no-invalid-server-capture', () => {
  const source = (directive: string) =>
    `export function make(x: number) {\n  return async () => {\n    "${directive}";\n    return x;\n  };\n}\n`;
  let captures: ReturnType<typeof createProject>;
  beforeAll(() => {
    captures = createProject('solid-capture-checks-', {
      'src/entry.tsx': source('use server'),
      'src/remote.tsx': source('use remote'),
    });
  });
  afterAll(() => captures.dispose());

  /** Each environment's outcome for `id`, and the rule's warnings. */
  async function both(options: Partial<Options>, id: string) {
    const { logger, warnings } = capture();
    const server = await createServer({
      configFile: false,
      customLogger: logger,
      root: captures.root,
      cacheDir: path.join(captures.root, '.vite'),
      appType: 'custom',
      server: { middlewareMode: true, hmr: false, watch: null },
      optimizeDeps: { noDiscovery: true, include: [] },
      plugins: [
        solidPlugin({
          ssr: true,
          checks: { 'solid/no-invalid-server-capture': 'warn' },
          ...options,
        }),
      ],
    });
    const outcomes: string[] = [];
    try {
      for (const environment of [server.environments.client, server.environments.ssr]) {
        outcomes.push(
          await environment.transformRequest(id).then(
            () => 'compiled',
            (error: Error) =>
              /server functions cannot capture/.test(error.message) ? 'capture error' : error.message,
          ),
        );
      }
    } finally {
      await server.close();
    }
    return { outcomes, warnings: rule(warnings, 'solid/no-invalid-server-capture') };
  }

  it('server functions on: the compile error alone, in both environments', async () => {
    expect(await both({ serverFunctions: true }, '/src/entry.tsx')).toEqual({
      outcomes: ['capture error', 'capture error'],
      warnings: [],
    });
  });

  it('server functions off: the function stays in place, nothing reported', async () => {
    expect(await both({}, '/src/entry.tsx')).toEqual({
      outcomes: ['compiled', 'compiled'],
      warnings: [],
    });
  });

  it("a module the server functions' filter leaves out: nothing reported", async () => {
    expect(
      await both({ serverFunctions: { filter: { exclude: ['**/entry.tsx'] } } }, '/src/entry.tsx'),
    ).toEqual({ outcomes: ['compiled', 'compiled'], warnings: [] });
  });

  it('the configured directive: its functions the pass rejects, the default one left alone', async () => {
    const remote = { serverFunctions: { directive: 'use remote' } };
    expect(await both(remote, '/src/entry.tsx')).toEqual({
      outcomes: ['compiled', 'compiled'],
      warnings: [],
    });
    expect(await both(remote, '/src/remote.tsx')).toEqual({
      outcomes: ['capture error', 'capture error'],
      warnings: [],
    });
  });
});

// `checkJs`: a rule that reports only what TypeScript accepts (D12) reads the coverage fact the
// compiler answers from the workspace's configs (`checksJs`, the Vite workspace root given by
// `setConfigRoots`): silent in a JavaScript module a checking program includes, or that one's
// imports may reach (unknown to a per-file host), and reporting where no program of the
// workspace checks JavaScript.
describe('checks: checkJs', () => {
  // `b` is read and never assigned: the rule leaves a file TypeScript checks to it (its
  // control-flow typing, under `strict`), and reports only where TypeScript checks nothing.
  const MODULE = `let b;\nexport const f = () => <p>{b}</p>;\n`;
  let js: ReturnType<typeof createProject>;
  let plain: ReturnType<typeof createProject>;
  beforeAll(() => {
    js = createProject('solid-checkjs-', {
      'ts/tsconfig.json': `{ "compilerOptions": { "checkJs": true, "jsx": "preserve" } }`,
      'ts/a.jsx': MODULE,
      'js/jsconfig.json': `{ "compilerOptions": { "checkJs": true } }`,
      'js/a.jsx': MODULE,
      'off/tsconfig.json': `{ "compilerOptions": { "allowJs": true } }`,
      'off/a.jsx': MODULE,
      'off/b.jsx': `// @ts-check\n${MODULE}`,
      'off/c.jsx': `// @ts-nocheck\n${MODULE}`,
      'none/a.jsx': MODULE,
    });
    // A repository: there no config checking JavaScript proves a module unchecked.
    plain = createProject('solid-checkjs-plain-', {
      '.git/HEAD': 'ref: refs/heads/main\n',
      'off/tsconfig.json': `{ "compilerOptions": { "allowJs": true } }`,
      'off/a.jsx': MODULE,
      'none/a.jsx': MODULE,
    });
  });
  afterAll(() => {
    js.dispose();
    plain.dispose();
  });

  async function reported(
    project: ReturnType<typeof createProject>,
    ids: string[],
    edit?: (server: any) => Promise<void>,
  ) {
    const { logger, warnings } = capture();
    const server = await createServer({
      configFile: false,
      customLogger: logger,
      root: project.root,
      cacheDir: path.join(project.root, '.vite'),
      appType: 'custom',
      server: { middlewareMode: true, hmr: false, watch: null },
      optimizeDeps: { noDiscovery: true, include: [] },
      plugins: [solidPlugin({ ssr: true, checks: { 'solid/no-unassigned-vars': 'warn' } })],
    });
    try {
      for (const id of ids) await server.environments.client.transformRequest(id);
      await edit?.(server);
    } finally {
      await server.close();
    }
    return rule(warnings, 'solid/no-unassigned-vars').map((w) =>
      path.relative(project.root, /File: (\S+):\d+:\d+/.exec(w)![1]!),
    );
  }

  it('silent where a program checks JavaScript, or may reach the module', async () => {
    // `ts/` and `js/` check JavaScript; an import of theirs could reach `off/` or `none/`,
    // which a per-file host cannot tell. Only `// @ts-nocheck` reports.
    expect(
      await reported(js, [
        '/ts/a.jsx',
        '/js/a.jsx',
        '/off/a.jsx',
        '/off/b.jsx',
        '/off/c.jsx',
        '/none/a.jsx',
      ]),
    ).toEqual(['off/c.jsx']);
  });

  it('reported where no program of the workspace checks JavaScript', async () => {
    expect(await reported(plain, ['/off/a.jsx', '/none/a.jsx'])).toEqual([
      'off/a.jsx',
      'none/a.jsx',
    ]);
  });

  // rev5-pr38 V1: a watching build is a live host that hears no config edit (Rollup reports
  // only its modules' files), so it observes nothing: a module no program is proven to leave
  // unchecked is unknown, and silent, where a one-shot build of the same repository reports.
  it('a watching build observes nothing: unknown, never a stale unchecked', async () => {
    async function built(watch: boolean) {
      const { logger, warnings } = capture();
      const output = await build({
        configFile: false,
        customLogger: logger,
        root: plain.root,
        cacheDir: path.join(plain.root, '.vite'),
        logLevel: 'silent',
        build: {
          write: false,
          minify: false,
          rollupOptions: { input: path.join(plain.root, 'none/a.jsx') },
          ...(watch ? { watch: {} } : {}),
        },
        plugins: [solidPlugin({ checks: { 'solid/no-unassigned-vars': 'warn' } })],
      });
      if (watch) {
        const watcher = output as Rollup.RollupWatcher;
        await new Promise<void>((resolve, reject) => {
          watcher.on('event', (event) => {
            if (event.code === 'END') resolve();
            if (event.code === 'ERROR') reject(event.error);
            if ('result' in event) event.result?.close();
          });
        });
        await watcher.close();
      }
      // A build's warning names the module as `at <file>:<line>:<column>`.
      return rule(warnings, 'solid/no-unassigned-vars').map((w) =>
        path.relative(plain.root, / at (\S+):\d+:\d+/.exec(w)![1]!),
      );
    }
    expect(await built(false)).toEqual(['none/a.jsx']);
    expect(await built(true)).toEqual([]);
  });

  it('a config edit applies to the modules transformed after it', async () => {
    const config = path.join(plain.root, 'off/tsconfig.json');
    const found = await reported(plain, ['/off/a.jsx'], async (server) => {
      writeFileSync(config, `{ "compilerOptions": { "allowJs": true, "checkJs": true } }`);
      await server.environments.client.pluginContainer.watchChange(config, { event: 'update' });
      writeFileSync(path.join(plain.root, 'off/a.jsx'), `${MODULE}export const g = 1;\n`);
      server.environments.client.moduleGraph.invalidateAll();
      await server.environments.client.transformRequest('/off/a.jsx');
    });
    writeFileSync(config, `{ "compilerOptions": { "allowJs": true } }`);
    writeFileSync(path.join(plain.root, 'off/a.jsx'), MODULE);
    expect(found).toEqual(['off/a.jsx']);
  });
});

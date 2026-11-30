// The transform hooks' filters (fork change): the main plugin sees JSX
// modules; plain scripts reach JavaScript only when they mention solid-js or
// @solidjs/signals (`solid:scripts`) or, in server environments, when they
// are app scripts needing the `$$moduleUrl` export
// (`solid:scripts/ssr-module-url`). Checked in dev (Vite's plugin container)
// and in builds (Rolldown applies the filters before calling into JS).
import path from 'node:path';
import type { Plugin } from 'vite';
import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { createProject, devServer, recorder, viteBuild } from '../test/fork-harness.js';
import solidPlugin from './index.js';

const FILES: Record<string, string> = {
  'src/App.tsx': `import { theme } from './theme';
import { format } from './format';
import { plain } from 'plainlib';
import { counter } from 'solidlib';
import data from './data.json';
import './style.css';
export default function App() {
  return <p>{theme()} {format(1)} {plain} {counter()} {data.n}</p>;
}
`,
  'src/theme.ts': `import { createSignal } from 'solid-js';\nexport const [theme, setTheme] = createSignal('light');\n`,
  'src/format.ts': `export const format = (n: number) => n.toFixed(2);\n`,
  'src/data.json': `{ "n": 1 }\n`,
  'src/style.css': `p { color: red; }\n`,
  'src/types.d.ts': `declare const x: number;\n`,
  'src/main.tsx': `import { render } from '@solidjs/web';\nimport App from './App';\nrender(() => <App />, document.body);\n`,
  'src/entry-server.tsx': `import { renderToString } from '@solidjs/web';\nimport App from './App';\nexport const render = () => renderToString(() => <App />);\n`,
  'vendor/node_modules/plainlib/package.json': `{ "name": "plainlib", "type": "module", "main": "index.js" }\n`,
  'vendor/node_modules/plainlib/index.js': `export const plain = 'plain';\n`,
  'vendor/node_modules/solidlib/package.json': `{ "name": "solidlib", "type": "module", "main": "index.js" }\n`,
  'vendor/node_modules/solidlib/index.js': `import { createSignal } from 'solid-js';\nexport const [counter] = createSignal(0);\n`,
};

const HOOKS = ['solid', 'solid:scripts', 'solid:scripts/ssr-module-url'];
const seen = new Map<string, Set<string>>();

/** The plugin with each watched transform handler recording the module ids it gets. */
function watched(options: object = {}): Plugin[] {
  return [solidPlugin({ ssr: true, ...options })].flat().map((plugin) => {
    if (!HOOKS.includes(plugin.name)) return plugin;
    const hook = plugin.transform as { filter: unknown; handler: (...args: any[]) => unknown };
    expect(hook.filter, `${plugin.name} declares a filter`).toBeDefined();
    return {
      ...plugin,
      transform: {
        ...hook,
        handler(this: unknown, code: string, id: string, ...rest: unknown[]) {
          seen.get(plugin.name)!.add(id.split('?')[0]);
          return hook.handler.call(this, code, id, ...rest);
        },
      },
    };
  });
}

let project: ReturnType<typeof createProject>;
let root: string;
beforeAll(() => {
  project = createProject('solid-fork-filters-', FILES);
  root = project.root;
});
afterAll(() => project.dispose());
beforeEach(() => HOOKS.forEach((name) => seen.set(name, new Set())));

const ids = (...files: string[]) => files.map((file) => path.join(root, file)).sort();
// Project modules only. Vite's pre-bundled dependencies (`.vite/deps/*.js`)
// mention solid-js and pass `solid:scripts` too, as every script reached the
// main transform upstream.
const got = (name: string) =>
  [...seen.get(name)!]
    .filter((id) => id.startsWith(root) && !id.startsWith(path.join(root, '.vite')))
    .sort();
const alias = () => ({
  name: 'test:alias',
  config: () => ({
    resolve: {
      alias: {
        plainlib: path.join(root, 'vendor/node_modules/plainlib/index.js'),
        solidlib: path.join(root, 'vendor/node_modules/solidlib/index.js'),
      },
    },
  }),
});

const MODULES = [
  'src/App.tsx',
  'src/theme.ts',
  'src/format.ts',
  'src/data.json',
  'src/style.css',
  'vendor/node_modules/plainlib/index.js',
  'vendor/node_modules/solidlib/index.js',
];

describe('dev', () => {
  async function run(environment: 'client' | 'ssr') {
    const { plugin, outputs } = recorder();
    const server = await devServer(root, [alias(), ...watched(), plugin]);
    try {
      for (const file of MODULES) {
        await server.environments[environment].transformRequest('/' + file);
      }
    } finally {
      await server.close();
    }
    return outputs;
  }

  it('client: JSX to solid, solid-js scripts to solid:scripts, nothing else', async () => {
    await run('client');
    expect(got('solid')).toEqual(ids('src/App.tsx'));
    expect(got('solid:scripts')).toEqual(
      ids('src/theme.ts', 'vendor/node_modules/solidlib/index.js'),
    );
    expect(got('solid:scripts/ssr-module-url')).toEqual([]);
  });

  it('ssr: app scripts also reach solid:scripts/ssr-module-url, dependencies do not', async () => {
    const outputs = await run('ssr');
    expect(got('solid')).toEqual(ids('src/App.tsx'));
    expect(got('solid:scripts')).toEqual(
      ids('src/theme.ts', 'vendor/node_modules/solidlib/index.js'),
    );
    // theme.ts too: the hook runs after solid:scripts and finds the export there.
    expect(got('solid:scripts/ssr-module-url')).toEqual(ids('src/format.ts', 'src/theme.ts'));
    // What the module-URL export is for, as upstream: app modules carry it.
    for (const file of ['src/App.tsx', 'src/theme.ts', 'src/format.ts']) {
      const code = outputs.get(path.join(root, file))!;
      expect(code.match(/export const \$\$moduleUrl = /g), file).toHaveLength(1);
      expect(code, file).toContain(`$$moduleUrl = ${JSON.stringify(file)}`);
    }
    expect(outputs.get(path.join(root, 'vendor/node_modules/plainlib/index.js'))).not.toContain(
      '$$moduleUrl',
    );
  });
});

describe('build (filters applied by Rolldown)', () => {
  it('client', async () => {
    await viteBuild(root, [alias(), ...watched()], { input: 'src/main.tsx' });
    expect(got('solid')).toEqual(ids('src/App.tsx', 'src/main.tsx'));
    expect(got('solid:scripts')).toEqual(
      ids('src/theme.ts', 'vendor/node_modules/solidlib/index.js'),
    );
    expect(got('solid:scripts/ssr-module-url')).toEqual([]);
  });

  it('ssr', async () => {
    await viteBuild(root, [alias(), ...watched()], { ssr: 'src/entry-server.tsx' });
    expect(got('solid')).toEqual(ids('src/App.tsx', 'src/entry-server.tsx'));
    expect(got('solid:scripts')).toEqual(
      ids('src/theme.ts', 'vendor/node_modules/solidlib/index.js'),
    );
    expect(got('solid:scripts/ssr-module-url')).toEqual(ids('src/format.ts', 'src/theme.ts'));
  });
});

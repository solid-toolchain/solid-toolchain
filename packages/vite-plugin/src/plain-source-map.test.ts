// `combineSourcemaps` hands Vite `remapping`'s map as plain data without the
// JSON text in between: the same data, field for field and in the same order,
// as the round trip it replaces.
import { mkdtemp, realpath, rm, symlink, writeFile, mkdir } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { transformAsync } from '@yumemi-thomas/solid-toolchain-compiler';
import { createServer, type Plugin } from 'vite';
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';

// `jsonPath` switches the plugin back to the JSON round trip it replaced.
let jsonPath = false;
vi.mock('./plain-source-map.js', async (importOriginal) => {
  const actual = (await importOriginal()) as typeof import('./plain-source-map.js');
  return {
    plainSourceMap: (map: object) =>
      jsonPath ? JSON.parse(map.toString()) : actual.plainSourceMap(map),
  };
});
const { plainSourceMap } = await import('./plain-source-map.js');

// How many maps `remapping` combined.
let remapped = 0;
vi.mock('@ampproject/remapping', async (importOriginal) => {
  const actual = (await importOriginal()) as { default: (...args: any[]) => object };
  return {
    default: (...args: any[]) => {
      remapped++;
      return actual.default(...args);
    },
  };
});

const { default: remapping } = await import('@ampproject/remapping');
const { default: solidPlugin } = await import('./index.js');

/** Same data and same key order as the JSON round trip. */
function expectRoundTrip(map: object) {
  const plain = plainSourceMap(map);
  const json = JSON.parse(JSON.stringify(map));
  expect(plain).toStrictEqual(json);
  expect(JSON.stringify(plain)).toBe(JSON.stringify(json));
}

describe('plainSourceMap', () => {
  const inner = {
    version: 3,
    file: 'a.js',
    sources: ['a.tsx'],
    sourcesContent: ['const a = <p />;\n'],
    names: ['a', 'p'],
    mappings: 'AAAA,MAAMA,IAAKC',
  };
  const outer = {
    version: 3,
    sources: ['a.js'],
    names: [],
    mappings: 'AAAA;AACA',
  };

  it.each([
    ['two maps', [outer, inner]],
    ['no sourcesContent', [outer, { ...inner, sourcesContent: undefined }]],
    ['a null sourcesContent entry', [outer, { ...inner, sourcesContent: [null] }]],
    ['a sourceRoot and an ignoreList', [outer, { ...inner, sourceRoot: 'src/', ignoreList: [0] }]],
    ['x_google_ignoreList', [outer, { ...inner, x_google_ignoreList: [0] }]],
    ['no names', [outer, { ...inner, names: [], mappings: 'AAAA' }]],
    ['two sources', [outer, { ...inner, sources: ['a.tsx', 'b.tsx'], sourcesContent: ['x', null], mappings: 'AAAA,CCAA' }]],
    ['three maps', [outer, outer, inner]],
  ])('equals the JSON round trip of remapping on %s', (_, chain) => {
    expectRoundTrip(remapping(chain as any, () => null));
  });

  it('writes what JSON writes for every value JSON changes', () => {
    const sparse: unknown[] = ['a'];
    sparse[2] = 'c';
    expectRoundTrip({
      a: undefined,
      b: () => 1,
      c: Symbol('c'),
      d: NaN,
      e: -Infinity,
      f: [undefined, () => 1, Symbol('x'), NaN, null, 'x', 1, true],
      g: sparse,
      h: null,
      2: 'integer keys first',
    });
    // Nested data and toJSON take the round trip itself.
    expectRoundTrip({ a: { b: undefined, c: [1] }, d: [[1, undefined]] });
    expectRoundTrip({ toJSON: () => ({ version: 3 }) });
    expectRoundTrip({ when: new Date(0) });
  });

  it('copies the arrays', () => {
    const map = { names: ['a'] };
    expect(plainSourceMap(map).names).not.toBe(map.names);
  });
});

// Through Vite: the maps the plugin chains (`combineSourcemaps`) on a front
// end's module (its map, the lazy pass's and refresh's, then stripped through
// Oxc with the result as its input map) and on a module whose asset URL is
// rewritten before the compile. The map the plugin returns is the same
// whichever path built the combined map.
describe('chained maps through Vite', () => {
  let root: string;
  beforeAll(async () => {
    root = await realpath(await mkdtemp(path.join(tmpdir(), 'solid-plain-map-')));
    await symlink(
      fileURLToPath(new URL('../node_modules', import.meta.url)),
      path.join(root, 'node_modules'),
      'dir',
    );
    await mkdir(path.join(root, 'src'));
    await writeFile(
      path.join(root, 'src/App.fe'),
      "import { lazy } from 'solid-js';\nconst Page = lazy(() => import('./Page'));\nexport default function App(props) {\n  return <p class=\"fe\">{props.name} \u00e9 <Page /></p>;\n}\n",
    );
    await writeFile(path.join(root, 'src/Page.tsx'), 'export default () => <main />;\n');
    await writeFile(
      path.join(root, 'src/Img.tsx'),
      'export default function Img(props: { alt: string }) {\n  return <img src="./logo.png" alt={props.alt} />;\n}\n',
    );
    await writeFile(path.join(root, 'src/logo.png'), '');
  });
  afterAll(() => rm(root, { recursive: true, force: true }));

  async function transform(environment: 'client' | 'ssr', url: string, json: boolean) {
    const returned: unknown[] = [];
    const plugins = solidPlugin({
      ssr: true,
      frontends: {
        '.fe': {
          async compile(source, context) {
            const result = await transformAsync(source, {
              ...context.solid,
              filename: context.id + '.jsx',
              sourceMap: true,
            });
            return {
              code: result.code,
              map: { ...JSON.parse(result.map!), sources: [context.id] },
            };
          },
        },
      },
    }).map((plugin: Plugin) => {
      const hook = plugin.transform;
      if (!hook) return plugin;
      const handler = (typeof hook === 'function' ? hook : hook.handler) as (
        ...args: unknown[]
      ) => unknown;
      const wrapped = async function (this: unknown, ...args: unknown[]) {
        const result = await handler.apply(this, args);
        if (String(args[1]).split('?')[0].endsWith(url) && result && typeof result === 'object') {
          returned.push((result as { map?: unknown }).map);
        }
        return result;
      };
      return {
        ...plugin,
        transform: typeof hook === 'function' ? wrapped : { ...hook, handler: wrapped },
      } as Plugin;
    });
    const server = await createServer({
      root,
      configFile: false,
      cacheDir: path.join(root, '.vite'),
      appType: 'custom',
      logLevel: 'silent',
      server: { middlewareMode: true, hmr: false, watch: null },
      optimizeDeps: { noDiscovery: true, include: [] },
      environments: { client: {}, ssr: { consumer: 'server' } },
      plugins,
    });
    jsonPath = json;
    remapped = 0;
    try {
      await server.environments[environment].transformRequest(url);
    } finally {
      jsonPath = false;
      await server.close();
    }
    const maps = returned.filter((map) => map && typeof map === 'object');
    expect(maps).toHaveLength(1);
    return { map: maps[0], remapped };
  }

  it.each([
    ['client', '/src/App.fe'],
    ['ssr', '/src/App.fe'],
    ['client', '/src/Img.tsx'],
    ['ssr', '/src/Img.tsx'],
  ] as const)('%s %s', async (environment, url) => {
    const plain = await transform(environment, url, false);
    const json = await transform(environment, url, true);
    // The combination ran, on both paths.
    expect(plain.remapped).toBeGreaterThan(0);
    expect(json.remapped).toBe(plain.remapped);
    expect(plain.map).toStrictEqual(json.map);
    expect(JSON.stringify(plain.map)).toBe(JSON.stringify(json.map));
  });
});

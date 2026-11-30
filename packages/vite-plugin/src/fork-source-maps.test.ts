// The one compiler call's map is the module's map (fork change: no JS map
// composition): tokens of the output trace back to where they are in the
// source, after refresh has hoisted and wrapped the components and naming
// has added arguments.
import { SourceMap } from 'node:module';
import path from 'node:path';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { createProject, devServer, recorder } from '../test/fork-harness.js';
import solidPlugin from './index.js';

const SOURCE = `import { createMemo, createSignal, lazy } from 'solid-js';

const Page = lazy(() => import('./Page'));

export function Label(props: { name: string }) {
  return <span class="label">{props.name}</span>;
}

export default function App(props: { title: string }) {
  const [count, setCount] = createSignal(0);
  const doubled = createMemo(() => count() * 2);
  return (
    <section>
      <h1>{props.title}</h1>
      <button onClick={() => setCount(count() + 1)}>{doubled()}</button>
      <Label name={props.title.trim()} />
      <Page />
    </section>
  );
}
`;

// Tokens that start an expression in both source and output, each unique there.
const TOKENS = [
  'createSignal(0',
  'createMemo(() =>',
  'doubled()',
  'props.title.trim()',
  'props.name',
  'lazy(() =>',
];
// SSR output has no event handlers.
const CLIENT_TOKENS = ['setCount(count() + 1)'];

function position(code: string, token: string) {
  const index = code.indexOf(token);
  expect(index, `"${token}" in the code`).toBeGreaterThanOrEqual(0);
  expect(code.indexOf(token, index + 1), `"${token}" once`).toBe(-1);
  const before = code.slice(0, index).split('\n');
  return { line: before.length - 1, column: before.at(-1)!.length };
}

let project: ReturnType<typeof createProject>;
beforeAll(() => {
  project = createProject('solid-fork-maps-', {
    'src/App.tsx': SOURCE,
    'src/Page.tsx': 'export default () => <main />;\n',
  });
});
afterAll(() => project.dispose());

describe.each(['client', 'ssr'] as const)('%s dev', (environment) => {
  let code: string;
  let map: SourceMap;

  beforeAll(async () => {
    const { plugin, outputs, sourcemaps } = recorder({ maps: true });
    const server = await devServer(project.root, [solidPlugin({ ssr: true }), plugin].flat());
    try {
      await server.environments[environment].transformRequest('/src/App.tsx');
    } finally {
      await server.close();
    }
    const id = path.join(project.root, 'src/App.tsx');
    code = outputs.get(id)!;
    map = new SourceMap(sourcemaps.get(id));
  });

  it('names the source', () => {
    expect(map.payload.sources.map((source: string) => path.basename(source))).toEqual(['App.tsx']);
  });

  it.each(environment === 'client' ? [...TOKENS, ...CLIENT_TOKENS] : TOKENS)('maps %s to the source', (token) => {
    const generated = position(code, token);
    const original = position(SOURCE, token);
    const entry = map.findEntry(generated.line, generated.column) as {
      generatedLine: number;
      generatedColumn: number;
      originalLine: number;
      originalColumn: number;
    };
    expect(entry.generatedLine).toBe(generated.line);
    expect({ line: entry.originalLine, column: entry.originalColumn }).toEqual(original);
  });
});

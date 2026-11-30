// Refresh through the one compiler call: a component module registers its
// components with solid-refresh and accepts its own updates, and an edit
// changes the edited component's signature only, which is what makes
// solid-refresh swap that component in place and keep the others.
import { writeFile } from 'node:fs/promises';
import path from 'node:path';
import type { ViteDevServer } from 'vite';
import { afterAll, beforeAll, expect, it } from 'vitest';
import { createProject, devServer } from '../test/fork-harness.js';
import solidPlugin from './index.js';

const source = (greeting: string) => `import { createSignal } from 'solid-js';

export function Badge(props: { n: number }) {
  return <b>{props.n}</b>;
}

export default function Counter() {
  const [n, setN] = createSignal(0);
  return <button onClick={() => setN(n() + 1)}>${greeting} <Badge n={n()} /></button>;
}
`;

let project: ReturnType<typeof createProject>;
let server: ViteDevServer;
let file: string;

beforeAll(async () => {
  project = createProject('solid-fork-hmr-', { 'src/Counter.tsx': source('Clicks') });
  file = path.join(project.root, 'src/Counter.tsx');
  server = await devServer(project.root, [solidPlugin()].flat());
});
afterAll(async () => {
  await server.close();
  project.dispose();
});

const signature = (code: string, name: string) =>
  new RegExp(`_\\$\\$component\\(_REGISTRY, "${name}",[\\s\\S]*?signature: "([0-9a-f]+)"`).exec(code)?.[1];

async function load() {
  const client = server.environments.client;
  const { code } = (await client.transformRequest('/src/Counter.tsx'))!;
  const [mod] = client.moduleGraph.getModulesByFile(file) ?? [];
  return { code, mod };
}

it('registers the components and accepts its own updates', async () => {
  const { code, mod } = await load();
  expect(code).toMatch(/import \{ \$\$registry as _\$\$registry \} from "[^"]*solid-js[^"]*refresh[^"]*"/);
  expect(code).toContain('_$$component(_REGISTRY, "Counter"');
  expect(code).toContain('_$$component(_REGISTRY, "Badge"');
  expect(code).toContain('_$$refresh("vite", import.meta.hot, _REGISTRY)');
  // Vite's import analysis found the self-accept: an edit is a hot update of
  // this module, not a reload.
  expect(mod.isSelfAccepting).toBe(true);
});

it('an edit swaps the edited component only', async () => {
  const before = (await load()).code;
  await writeFile(file, source('Taps'));
  server.environments.client.moduleGraph.onFileChange(file);
  const { code: after, mod } = await load();

  expect(after).toContain('Taps');
  expect(mod.isSelfAccepting).toBe(true);
  expect(signature(after, 'Counter')).toBeDefined();
  expect(signature(after, 'Counter')).not.toBe(signature(before, 'Counter'));
  expect(signature(after, 'Badge')).toBe(signature(before, 'Badge'));
});

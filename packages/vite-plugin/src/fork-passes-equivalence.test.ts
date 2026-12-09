// The fork compiles a JSX module with one `transform(code, { passes })` call
// where upstream chains transformSourceNames -> transformLazy ->
// transformRefresh -> transform. Its output must be upstream's (the official
// 3.0.1 plugin on this repository's compiler, test/fork-harness.ts) modulo the
// documented improvements: refresh signatures and `file:line:col` locations
// (the one call's are positions in the source; the chain's in the code the
// previous pass printed), `/*@static*/` markers the chain's reprint drops, and
// refresh `location` paths, relative to the Vite root (#426) where upstream's
// are relative to the working directory.
import path from 'node:path';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import {
  createProject,
  devServer,
  locations,
  recorder,
  signatures,
  upstreamPlugin,
  viteBuild,
} from '../test/fork-harness.js';
import solidPlugin from './index.js';

const FILES: Record<string, string> = {
  'src/Counter.tsx': `import { createMemo, createSignal, For, Show } from 'solid-js';

export interface CounterProps {
  label: string;
  items: string[];
}

export default function Counter(props: CounterProps) {
  const [count, setCount] = createSignal(0);
  const doubled = createMemo(() => count() * 2);
  return (
    <section class={['counter', { odd: count() % 2 === 1 }]}>
      <button type="button" onClick={() => setCount((n) => n + 1)}>
        {props.label}: {count()} / {doubled()}
      </button>
      <Show when={props.items.length} fallback={<p>empty</p>}>
        <ul>
          <For each={props.items}>{(item) => <li title={item()}>{item()}</li>}</For>
        </ul>
      </Show>
    </section>
  );
}
`,
  'src/routes.tsx': `import { lazy, Loading } from 'solid-js';

const Page = lazy(() => import('./Page'));
const Other = lazy(() => import('./Other'));

export function Routes(props: { other: boolean }) {
  return <Loading fallback={<p>…</p>}>{props.other ? <Other /> : <Page />}</Loading>;
}
`,
  'src/Page.tsx': `export default function Page() {\n  return <main>page</main>;\n}\n`,
  'src/Other.tsx': `export default function Other() {\n  return <main>other</main>;\n}\n`,
  'src/main.tsx': `import { render } from '@solidjs/web';
import Counter from './Counter';
import { Routes } from './routes';
import { Marked } from './Marked';
import { theme } from './store';

render(
  () => (
    <>
      <Counter label="n" items={['a', 'b']} />
      <Routes other={false} />
      <Marked />
      <p>{theme()}</p>
    </>
  ),
  document.getElementById('app')!,
);
`,
  'src/entry-server.tsx': `import { renderToString } from '@solidjs/web';
import Counter from './Counter';
import { Routes } from './routes';
import { Marked } from './Marked';
import { Spread } from './Spread';

export function render() {
  return renderToString(() => (
    <>
      <Counter label="n" items={['a']} />
      <Routes other />
      <Marked />
      <Spread />
    </>
  ));
}
`,
  // Static markers both paths keep.
  'src/Marked.tsx': `import { createSignal } from 'solid-js';

export function Marked() {
  const [label] = createSignal('x');
  return <p title={/*@static*/ label()}>{/*@static*/ label()}</p>;
}
`,
  // The chain's intermediate print drops this marker.
  'src/Spread.tsx': `import { createSignal } from 'solid-js';

export function Spread() {
  const [attrs] = createSignal({ id: 'a' });
  return <div {...(/*@static*/ attrs())} />;
}
`,
  'src/store.ts': `import { createSignal } from 'solid-js';

export const [theme, setTheme] = createSignal('light');
`,
};

const MODULES = ['Counter.tsx', 'routes.tsx', 'Page.tsx', 'main.tsx', 'Marked.tsx', 'store.ts'];
const SSR_MODULES = ['Counter.tsx', 'routes.tsx', 'Page.tsx', 'entry-server.tsx', 'Marked.tsx'];

let project: ReturnType<typeof createProject>;
beforeAll(() => {
  project = createProject('solid-fork-passes-', FILES);
});
afterAll(() => project.dispose());

type Mode = 'client dev' | 'ssr dev' | 'client build' | 'ssr build';

async function outputs(variant: 'fork' | 'upstream', mode: Mode, modules: string[]) {
  const factory = variant === 'fork' ? solidPlugin : await upstreamPlugin();
  const { plugin, outputs } = recorder();
  const plugins = [factory({ ssr: true }), plugin].flat();
  if (mode.endsWith('dev')) {
    const server = await devServer(project.root, plugins);
    try {
      const environment = mode === 'ssr dev' ? server.environments.ssr : server.environments.client;
      for (const file of [...modules, 'Spread.tsx']) await environment.transformRequest(`/src/${file}`);
    } finally {
      await server.close();
    }
  } else {
    await viteBuild(
      project.root,
      plugins,
      mode === 'ssr build' ? { ssr: 'src/entry-server.tsx' } : { input: 'src/main.tsx' },
    );
  }
  return outputs;
}

const normalize = (code: string) => locations(signatures(code));

/** Upstream's refresh `location`s, made relative to the project root as the fork's are (#426). */
const rooted = (code: string) => {
  const fromCwd = path.relative(process.cwd(), project.root).split(path.sep).join('/');
  return code.replaceAll(`location: "${fromCwd}/`, 'location: "');
};

describe.each<Mode>(['client dev', 'ssr dev', 'client build', 'ssr build'])('%s', (mode) => {
  let fork: Map<string, string>;
  let upstream: Map<string, string>;
  const modules = mode.startsWith('ssr') ? SSR_MODULES : MODULES;

  beforeAll(async () => {
    fork = await outputs('fork', mode, modules);
    upstream = await outputs('upstream', mode, modules);
  });

  it.each(modules)('%s matches the chained compiler calls', (file) => {
    const id = path.join(project.root, 'src', file);
    expect(fork.get(id), 'fork output').toBeDefined();
    expect(upstream.get(id), 'upstream output').toBeDefined();
    expect(normalize(fork.get(id)!)).toBe(normalize(rooted(upstream.get(id)!)));
  });

  if (mode.endsWith('dev')) {
    it('keeps a /*@static*/ marker the chain drops', () => {
      const id = path.join(project.root, 'src/Spread.tsx');
      // Marked: the spread compiles static (DOM: the value, SSR: the callee).
      expect(fork.get(id)).toMatch(/\/\*@static\*\/\s*attrs\b/);
      expect(upstream.get(id)).not.toMatch(/@static/);
      expect(normalize(fork.get(id)!).replace(/\s+/g, '')).not.toBe(
        normalize(upstream.get(id)!).replace(/\s+/g, ''),
      );
    });
  }

  if (mode === 'client dev') {
    it('locates refresh registrations in the source', () => {
      const counter = fork.get(path.join(project.root, 'src/Counter.tsx'))!;
      // `export default function Counter` is line 8 of the source.
      expect(counter).toMatch(/location: "[^"]*src\/Counter\.tsx:8:\d+"/);
      // The component labels (`sourceNames.locations`) point into the source too.
      expect(counter).toContain('"src/Counter.tsx:16:7"'); // <Show> is at 16:7
    });
  }
});

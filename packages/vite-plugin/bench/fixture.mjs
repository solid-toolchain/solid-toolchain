// Generates the benchmark app into bench/.fixture (gitignored): an SSR-capable
// Solid 2 app with lazy routes, components that use signals, memos, stores,
// control flow, events, spreads and class lists, and plain `.ts` modules
// (stores, utilities, formatting) the way a mid-size product codebase has them.
// Deterministic: the same SIZE writes the same files.
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

export function writeFixture(root, { components = 400, routes = 24, stores = 40, utils = 60 } = {}) {
  rmSync(root, { recursive: true, force: true });
  const write = (file, text) => {
    const full = path.join(root, file);
    mkdirSync(path.dirname(full), { recursive: true });
    writeFileSync(full, text);
  };

  write(
    'index.html',
    `<!doctype html>\n<html><head><meta charset="utf-8"><title>bench</title></head>\n<body><div id="app"></div><script type="module" src="/src/entry-client.tsx"></script></body></html>\n`,
  );

  for (let i = 0; i < utils; i++) {
    write(
      `src/utils/u${i}.ts`,
      `export interface Item${i} { id: number; label: string; tags: string[]; score: number }

export function format${i}(value: number, digits = 2): string {
  return value.toFixed(digits).replace(/\\B(?=(\\d{3})+(?!\\d))/g, ',');
}

export function rank${i}(items: Item${i}[]): Item${i}[] {
  return [...items].sort((a, b) => b.score - a.score || a.label.localeCompare(b.label));
}

export function group${i}<T>(items: T[], key: (item: T) => string): Record<string, T[]> {
  const out: Record<string, T[]> = {};
  for (const item of items) (out[key(item)] ??= []).push(item);
  return out;
}

export const DEFAULTS_${i} = Object.freeze({ page: ${i % 7}, size: ${10 + (i % 5) * 5}, sort: 'score' as const });
`,
    );
  }

  for (let i = 0; i < stores; i++) {
    write(
      `src/stores/s${i}.ts`,
      `import { createSignal, createMemo, createStore } from 'solid-js';
import { rank${i % utils}, type Item${i % utils} } from '../utils/u${i % utils}';

export function createCollection${i}(initial: Item${i % utils}[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank${i % utils}(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item${i % utils}) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme${i}, setTheme${i}] = createSignal<'light' | 'dark'>('light');
`,
    );
  }

  for (let i = 0; i < components; i++) {
    const child = i + 1 < components && i % 4 !== 3 ? i + 1 : null;
    const store = i % stores;
    const util = i % utils;
    write(
      `src/components/C${i}.tsx`,
      `import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection${store}, theme${store} } from '../stores/s${store}';
import { format${util} } from '../utils/u${util}';
${child !== null ? `import C${child} from './C${child}';\n` : ''}
export interface C${i}Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C${i}(props: C${i}Props) {
  const collection = createCollection${store}([
    { id: 1, label: 'alpha ${i}', tags: ['a'], score: ${i % 13} },
    { id: 2, label: 'beta ${i}', tags: ['b', 'c'], score: ${(i * 7) % 11} },
  ]);
  const [open, setOpen] = createSignal(${i % 2 === 0});
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c${i}', { open: open(), dark: theme${store}() === 'dark' }]}
      data-index={${i}}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card ${i}'}</h2>
        <span class="badge">{collection.count()} items · {format${util}(total())}</span>
      </header>
      <Show when={open()} fallback={<p class="muted">Collapsed</p>}>
        <input
          type="search"
          placeholder="Filter"
          value={collection.filter()}
          onInput={(e) => collection.setFilter(e.currentTarget.value)}
        />
        <ul>
          <For each={shown()}>
            {(item, index) => (
              <li
                class={hover() === index() ? 'item hover' : 'item'}
                onMouseEnter={() => setHover(index())}
                onMouseLeave={() => setHover(-1)}
                onClick={() => {
                  collection.select(item().id);
                  props.onPick?.(item().id);
                }}
              >
                <strong>{item().label}</strong>
                <For each={item().tags}>{(tag) => <em class="tag">{tag()}</em>}</For>
                <span style={{ width: \`\${item().score * 10}px\` }} class="bar" />
              </li>
            )}
          </For>
        </ul>
        ${child !== null ? `<C${child} title="Nested ${child}" limit={${3 + (i % 4)}} />` : '<footer>{props.children}</footer>'}
      </Show>
    </section>
  );
}
`,
    );
  }

  const perRoute = Math.ceil(components / routes);
  for (let r = 0; r < routes; r++) {
    const used = [];
    for (let k = r * perRoute; k < Math.min(components, (r + 1) * perRoute); k += 4) used.push(k);
    write(
      `src/routes/R${r}.tsx`,
      `import { createSignal } from 'solid-js';
${used.map((k) => `import C${k} from '../components/C${k}';`).join('\n')}

export default function R${r}() {
  const [picked, setPicked] = createSignal<number | null>(null);
  return (
    <main class="route r${r}">
      <h1>Route ${r}</h1>
      <p>Picked: {picked() ?? 'none'}</p>
${used.map((k) => `      <C${k} title="Section ${k}" onPick={setPicked} />`).join('\n')}
    </main>
  );
}
`,
    );
  }

  write(
    'src/App.tsx',
    `import { createSignal, lazy, Loading, Show } from 'solid-js';
${Array.from({ length: routes }, (_, r) => `const R${r} = lazy(() => import('./routes/R${r}'));`).join('\n')}

const routes = [${Array.from({ length: routes }, (_, r) => `R${r}`).join(', ')}];

export default function App() {
  const [route, setRoute] = createSignal(0);
  const Current = () => {
    const View = routes[route()];
    return <View />;
  };
  return (
    <div class="app">
      <nav>
${Array.from({ length: routes }, (_, r) => `        <button onClick={() => setRoute(${r})}>R${r}</button>`).join('\n')}
      </nav>
      <Loading fallback={<p>Loading…</p>}>
        <Show when={route() >= 0}>
          <Current />
        </Show>
      </Loading>
    </div>
  );
}
`,
  );
  write(
    'src/entry-client.tsx',
    `import { hydrate } from '@solidjs/web';\nimport App from './App';\n\nhydrate(() => <App />, document.getElementById('app')!);\n`,
  );
  write(
    'src/entry-server.tsx',
    `import { renderToString } from '@solidjs/web';\nimport App from './App';\n\nexport function render() {\n  return renderToString(() => <App />);\n}\n`,
  );
  return { modules: utils + stores + components + routes + 3 };
}

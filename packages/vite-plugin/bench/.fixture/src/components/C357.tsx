import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection37, theme37 } from '../stores/s37';
import { format57 } from '../utils/u57';
import C358 from './C358';

export interface C357Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C357(props: C357Props) {
  const collection = createCollection37([
    { id: 1, label: 'alpha 357', tags: ['a'], score: 6 },
    { id: 2, label: 'beta 357', tags: ['b', 'c'], score: 2 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c357', { open: open(), dark: theme37() === 'dark' }]}
      data-index={357}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 357'}</h2>
        <span class="badge">{collection.count()} items · {format57(total())}</span>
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
                <span style={{ width: `${item().score * 10}px` }} class="bar" />
              </li>
            )}
          </For>
        </ul>
        <C358 title="Nested 358" limit={4} />
      </Show>
    </section>
  );
}

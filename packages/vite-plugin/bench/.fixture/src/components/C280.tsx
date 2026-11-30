import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection0, theme0 } from '../stores/s0';
import { format40 } from '../utils/u40';
import C281 from './C281';

export interface C280Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C280(props: C280Props) {
  const collection = createCollection0([
    { id: 1, label: 'alpha 280', tags: ['a'], score: 7 },
    { id: 2, label: 'beta 280', tags: ['b', 'c'], score: 2 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c280', { open: open(), dark: theme0() === 'dark' }]}
      data-index={280}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 280'}</h2>
        <span class="badge">{collection.count()} items · {format40(total())}</span>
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
        <C281 title="Nested 281" limit={3} />
      </Show>
    </section>
  );
}

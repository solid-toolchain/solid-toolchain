import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection36, theme36 } from '../stores/s36';
import { format56 } from '../utils/u56';
import C237 from './C237';

export interface C236Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C236(props: C236Props) {
  const collection = createCollection36([
    { id: 1, label: 'alpha 236', tags: ['a'], score: 2 },
    { id: 2, label: 'beta 236', tags: ['b', 'c'], score: 2 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c236', { open: open(), dark: theme36() === 'dark' }]}
      data-index={236}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 236'}</h2>
        <span class="badge">{collection.count()} items · {format56(total())}</span>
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
        <C237 title="Nested 237" limit={3} />
      </Show>
    </section>
  );
}

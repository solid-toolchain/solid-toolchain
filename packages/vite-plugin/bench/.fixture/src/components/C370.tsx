import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection10, theme10 } from '../stores/s10';
import { format10 } from '../utils/u10';
import C371 from './C371';

export interface C370Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C370(props: C370Props) {
  const collection = createCollection10([
    { id: 1, label: 'alpha 370', tags: ['a'], score: 6 },
    { id: 2, label: 'beta 370', tags: ['b', 'c'], score: 5 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c370', { open: open(), dark: theme10() === 'dark' }]}
      data-index={370}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 370'}</h2>
        <span class="badge">{collection.count()} items · {format10(total())}</span>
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
        <C371 title="Nested 371" limit={5} />
      </Show>
    </section>
  );
}

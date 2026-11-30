import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection13, theme13 } from '../stores/s13';
import { format13 } from '../utils/u13';
import C134 from './C134';

export interface C133Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C133(props: C133Props) {
  const collection = createCollection13([
    { id: 1, label: 'alpha 133', tags: ['a'], score: 3 },
    { id: 2, label: 'beta 133', tags: ['b', 'c'], score: 7 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c133', { open: open(), dark: theme13() === 'dark' }]}
      data-index={133}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 133'}</h2>
        <span class="badge">{collection.count()} items · {format13(total())}</span>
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
        <C134 title="Nested 134" limit={4} />
      </Show>
    </section>
  );
}

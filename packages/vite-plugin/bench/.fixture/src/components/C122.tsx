import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection2, theme2 } from '../stores/s2';
import { format2 } from '../utils/u2';
import C123 from './C123';

export interface C122Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C122(props: C122Props) {
  const collection = createCollection2([
    { id: 1, label: 'alpha 122', tags: ['a'], score: 5 },
    { id: 2, label: 'beta 122', tags: ['b', 'c'], score: 7 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c122', { open: open(), dark: theme2() === 'dark' }]}
      data-index={122}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 122'}</h2>
        <span class="badge">{collection.count()} items · {format2(total())}</span>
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
        <C123 title="Nested 123" limit={5} />
      </Show>
    </section>
  );
}

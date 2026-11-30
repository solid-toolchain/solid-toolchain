import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection0, theme0 } from '../stores/s0';
import { format20 } from '../utils/u20';
import C321 from './C321';

export interface C320Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C320(props: C320Props) {
  const collection = createCollection0([
    { id: 1, label: 'alpha 320', tags: ['a'], score: 8 },
    { id: 2, label: 'beta 320', tags: ['b', 'c'], score: 7 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c320', { open: open(), dark: theme0() === 'dark' }]}
      data-index={320}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 320'}</h2>
        <span class="badge">{collection.count()} items · {format20(total())}</span>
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
        <C321 title="Nested 321" limit={3} />
      </Show>
    </section>
  );
}

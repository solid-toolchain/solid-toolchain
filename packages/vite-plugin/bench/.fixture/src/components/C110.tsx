import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection30, theme30 } from '../stores/s30';
import { format50 } from '../utils/u50';
import C111 from './C111';

export interface C110Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C110(props: C110Props) {
  const collection = createCollection30([
    { id: 1, label: 'alpha 110', tags: ['a'], score: 6 },
    { id: 2, label: 'beta 110', tags: ['b', 'c'], score: 0 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c110', { open: open(), dark: theme30() === 'dark' }]}
      data-index={110}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 110'}</h2>
        <span class="badge">{collection.count()} items · {format50(total())}</span>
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
        <C111 title="Nested 111" limit={5} />
      </Show>
    </section>
  );
}

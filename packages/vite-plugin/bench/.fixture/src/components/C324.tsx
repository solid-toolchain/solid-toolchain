import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection4, theme4 } from '../stores/s4';
import { format24 } from '../utils/u24';
import C325 from './C325';

export interface C324Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C324(props: C324Props) {
  const collection = createCollection4([
    { id: 1, label: 'alpha 324', tags: ['a'], score: 12 },
    { id: 2, label: 'beta 324', tags: ['b', 'c'], score: 2 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c324', { open: open(), dark: theme4() === 'dark' }]}
      data-index={324}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 324'}</h2>
        <span class="badge">{collection.count()} items · {format24(total())}</span>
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
        <C325 title="Nested 325" limit={3} />
      </Show>
    </section>
  );
}

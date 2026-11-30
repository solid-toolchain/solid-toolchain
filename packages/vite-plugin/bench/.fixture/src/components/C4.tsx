import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection4, theme4 } from '../stores/s4';
import { format4 } from '../utils/u4';
import C5 from './C5';

export interface C4Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C4(props: C4Props) {
  const collection = createCollection4([
    { id: 1, label: 'alpha 4', tags: ['a'], score: 4 },
    { id: 2, label: 'beta 4', tags: ['b', 'c'], score: 6 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c4', { open: open(), dark: theme4() === 'dark' }]}
      data-index={4}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 4'}</h2>
        <span class="badge">{collection.count()} items · {format4(total())}</span>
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
        <C5 title="Nested 5" limit={3} />
      </Show>
    </section>
  );
}

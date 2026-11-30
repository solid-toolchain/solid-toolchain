import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection16, theme16 } from '../stores/s16';
import { format56 } from '../utils/u56';
import C57 from './C57';

export interface C56Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C56(props: C56Props) {
  const collection = createCollection16([
    { id: 1, label: 'alpha 56', tags: ['a'], score: 4 },
    { id: 2, label: 'beta 56', tags: ['b', 'c'], score: 7 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c56', { open: open(), dark: theme16() === 'dark' }]}
      data-index={56}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 56'}</h2>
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
        <C57 title="Nested 57" limit={3} />
      </Show>
    </section>
  );
}

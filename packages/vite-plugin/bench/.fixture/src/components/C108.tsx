import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection28, theme28 } from '../stores/s28';
import { format48 } from '../utils/u48';
import C109 from './C109';

export interface C108Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C108(props: C108Props) {
  const collection = createCollection28([
    { id: 1, label: 'alpha 108', tags: ['a'], score: 4 },
    { id: 2, label: 'beta 108', tags: ['b', 'c'], score: 8 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c108', { open: open(), dark: theme28() === 'dark' }]}
      data-index={108}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 108'}</h2>
        <span class="badge">{collection.count()} items · {format48(total())}</span>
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
        <C109 title="Nested 109" limit={3} />
      </Show>
    </section>
  );
}

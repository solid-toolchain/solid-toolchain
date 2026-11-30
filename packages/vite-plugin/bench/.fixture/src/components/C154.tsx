import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection34, theme34 } from '../stores/s34';
import { format34 } from '../utils/u34';
import C155 from './C155';

export interface C154Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C154(props: C154Props) {
  const collection = createCollection34([
    { id: 1, label: 'alpha 154', tags: ['a'], score: 11 },
    { id: 2, label: 'beta 154', tags: ['b', 'c'], score: 0 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c154', { open: open(), dark: theme34() === 'dark' }]}
      data-index={154}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 154'}</h2>
        <span class="badge">{collection.count()} items · {format34(total())}</span>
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
        <C155 title="Nested 155" limit={5} />
      </Show>
    </section>
  );
}

import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection24, theme24 } from '../stores/s24';
import { format24 } from '../utils/u24';
import C25 from './C25';

export interface C24Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C24(props: C24Props) {
  const collection = createCollection24([
    { id: 1, label: 'alpha 24', tags: ['a'], score: 11 },
    { id: 2, label: 'beta 24', tags: ['b', 'c'], score: 3 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c24', { open: open(), dark: theme24() === 'dark' }]}
      data-index={24}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 24'}</h2>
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
        <C25 title="Nested 25" limit={3} />
      </Show>
    </section>
  );
}

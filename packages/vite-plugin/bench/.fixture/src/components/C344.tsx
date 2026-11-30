import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection24, theme24 } from '../stores/s24';
import { format44 } from '../utils/u44';
import C345 from './C345';

export interface C344Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C344(props: C344Props) {
  const collection = createCollection24([
    { id: 1, label: 'alpha 344', tags: ['a'], score: 6 },
    { id: 2, label: 'beta 344', tags: ['b', 'c'], score: 10 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c344', { open: open(), dark: theme24() === 'dark' }]}
      data-index={344}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 344'}</h2>
        <span class="badge">{collection.count()} items · {format44(total())}</span>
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
        <C345 title="Nested 345" limit={3} />
      </Show>
    </section>
  );
}

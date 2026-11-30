import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection25, theme25 } from '../stores/s25';
import { format45 } from '../utils/u45';
import C346 from './C346';

export interface C345Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C345(props: C345Props) {
  const collection = createCollection25([
    { id: 1, label: 'alpha 345', tags: ['a'], score: 7 },
    { id: 2, label: 'beta 345', tags: ['b', 'c'], score: 6 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c345', { open: open(), dark: theme25() === 'dark' }]}
      data-index={345}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 345'}</h2>
        <span class="badge">{collection.count()} items · {format45(total())}</span>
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
        <C346 title="Nested 346" limit={4} />
      </Show>
    </section>
  );
}

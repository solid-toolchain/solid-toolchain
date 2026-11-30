import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection8, theme8 } from '../stores/s8';
import { format8 } from '../utils/u8';
import C249 from './C249';

export interface C248Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C248(props: C248Props) {
  const collection = createCollection8([
    { id: 1, label: 'alpha 248', tags: ['a'], score: 1 },
    { id: 2, label: 'beta 248', tags: ['b', 'c'], score: 9 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c248', { open: open(), dark: theme8() === 'dark' }]}
      data-index={248}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 248'}</h2>
        <span class="badge">{collection.count()} items · {format8(total())}</span>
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
        <C249 title="Nested 249" limit={3} />
      </Show>
    </section>
  );
}

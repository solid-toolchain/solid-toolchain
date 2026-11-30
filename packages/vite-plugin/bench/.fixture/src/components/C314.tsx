import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection34, theme34 } from '../stores/s34';
import { format14 } from '../utils/u14';
import C315 from './C315';

export interface C314Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C314(props: C314Props) {
  const collection = createCollection34([
    { id: 1, label: 'alpha 314', tags: ['a'], score: 2 },
    { id: 2, label: 'beta 314', tags: ['b', 'c'], score: 9 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c314', { open: open(), dark: theme34() === 'dark' }]}
      data-index={314}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 314'}</h2>
        <span class="badge">{collection.count()} items · {format14(total())}</span>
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
        <C315 title="Nested 315" limit={5} />
      </Show>
    </section>
  );
}

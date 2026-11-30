import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection16, theme16 } from '../stores/s16';
import { format56 } from '../utils/u56';
import C177 from './C177';

export interface C176Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C176(props: C176Props) {
  const collection = createCollection16([
    { id: 1, label: 'alpha 176', tags: ['a'], score: 7 },
    { id: 2, label: 'beta 176', tags: ['b', 'c'], score: 0 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c176', { open: open(), dark: theme16() === 'dark' }]}
      data-index={176}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 176'}</h2>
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
        <C177 title="Nested 177" limit={3} />
      </Show>
    </section>
  );
}

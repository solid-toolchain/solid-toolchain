import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection9, theme9 } from '../stores/s9';
import { format9 } from '../utils/u9';
import C130 from './C130';

export interface C129Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C129(props: C129Props) {
  const collection = createCollection9([
    { id: 1, label: 'alpha 129', tags: ['a'], score: 12 },
    { id: 2, label: 'beta 129', tags: ['b', 'c'], score: 1 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c129', { open: open(), dark: theme9() === 'dark' }]}
      data-index={129}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 129'}</h2>
        <span class="badge">{collection.count()} items · {format9(total())}</span>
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
        <C130 title="Nested 130" limit={4} />
      </Show>
    </section>
  );
}

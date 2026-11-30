import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection30, theme30 } from '../stores/s30';
import { format10 } from '../utils/u10';
import C311 from './C311';

export interface C310Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C310(props: C310Props) {
  const collection = createCollection30([
    { id: 1, label: 'alpha 310', tags: ['a'], score: 11 },
    { id: 2, label: 'beta 310', tags: ['b', 'c'], score: 3 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c310', { open: open(), dark: theme30() === 'dark' }]}
      data-index={310}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 310'}</h2>
        <span class="badge">{collection.count()} items · {format10(total())}</span>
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
        <C311 title="Nested 311" limit={5} />
      </Show>
    </section>
  );
}

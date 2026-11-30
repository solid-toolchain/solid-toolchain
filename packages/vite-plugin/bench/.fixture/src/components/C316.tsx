import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection36, theme36 } from '../stores/s36';
import { format16 } from '../utils/u16';
import C317 from './C317';

export interface C316Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C316(props: C316Props) {
  const collection = createCollection36([
    { id: 1, label: 'alpha 316', tags: ['a'], score: 4 },
    { id: 2, label: 'beta 316', tags: ['b', 'c'], score: 1 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c316', { open: open(), dark: theme36() === 'dark' }]}
      data-index={316}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 316'}</h2>
        <span class="badge">{collection.count()} items · {format16(total())}</span>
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
        <C317 title="Nested 317" limit={3} />
      </Show>
    </section>
  );
}

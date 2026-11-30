import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection21, theme21 } from '../stores/s21';
import { format41 } from '../utils/u41';
import C342 from './C342';

export interface C341Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C341(props: C341Props) {
  const collection = createCollection21([
    { id: 1, label: 'alpha 341', tags: ['a'], score: 3 },
    { id: 2, label: 'beta 341', tags: ['b', 'c'], score: 0 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c341', { open: open(), dark: theme21() === 'dark' }]}
      data-index={341}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 341'}</h2>
        <span class="badge">{collection.count()} items · {format41(total())}</span>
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
        <C342 title="Nested 342" limit={4} />
      </Show>
    </section>
  );
}

import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection9, theme9 } from '../stores/s9';
import { format49 } from '../utils/u49';
import C50 from './C50';

export interface C49Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C49(props: C49Props) {
  const collection = createCollection9([
    { id: 1, label: 'alpha 49', tags: ['a'], score: 10 },
    { id: 2, label: 'beta 49', tags: ['b', 'c'], score: 2 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c49', { open: open(), dark: theme9() === 'dark' }]}
      data-index={49}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 49'}</h2>
        <span class="badge">{collection.count()} items · {format49(total())}</span>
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
        <C50 title="Nested 50" limit={4} />
      </Show>
    </section>
  );
}

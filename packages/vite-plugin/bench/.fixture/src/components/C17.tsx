import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection17, theme17 } from '../stores/s17';
import { format17 } from '../utils/u17';
import C18 from './C18';

export interface C17Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C17(props: C17Props) {
  const collection = createCollection17([
    { id: 1, label: 'alpha 17', tags: ['a'], score: 4 },
    { id: 2, label: 'beta 17', tags: ['b', 'c'], score: 9 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c17', { open: open(), dark: theme17() === 'dark' }]}
      data-index={17}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 17'}</h2>
        <span class="badge">{collection.count()} items · {format17(total())}</span>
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
        <C18 title="Nested 18" limit={4} />
      </Show>
    </section>
  );
}

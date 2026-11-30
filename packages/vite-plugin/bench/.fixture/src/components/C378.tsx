import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection18, theme18 } from '../stores/s18';
import { format18 } from '../utils/u18';
import C379 from './C379';

export interface C378Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C378(props: C378Props) {
  const collection = createCollection18([
    { id: 1, label: 'alpha 378', tags: ['a'], score: 1 },
    { id: 2, label: 'beta 378', tags: ['b', 'c'], score: 6 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c378', { open: open(), dark: theme18() === 'dark' }]}
      data-index={378}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 378'}</h2>
        <span class="badge">{collection.count()} items · {format18(total())}</span>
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
        <C379 title="Nested 379" limit={5} />
      </Show>
    </section>
  );
}

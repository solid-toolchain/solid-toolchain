import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection8, theme8 } from '../stores/s8';
import { format28 } from '../utils/u28';
import C209 from './C209';

export interface C208Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C208(props: C208Props) {
  const collection = createCollection8([
    { id: 1, label: 'alpha 208', tags: ['a'], score: 0 },
    { id: 2, label: 'beta 208', tags: ['b', 'c'], score: 4 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c208', { open: open(), dark: theme8() === 'dark' }]}
      data-index={208}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 208'}</h2>
        <span class="badge">{collection.count()} items · {format28(total())}</span>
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
        <C209 title="Nested 209" limit={3} />
      </Show>
    </section>
  );
}

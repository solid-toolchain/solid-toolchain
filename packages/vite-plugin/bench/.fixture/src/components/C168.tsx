import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection8, theme8 } from '../stores/s8';
import { format48 } from '../utils/u48';
import C169 from './C169';

export interface C168Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C168(props: C168Props) {
  const collection = createCollection8([
    { id: 1, label: 'alpha 168', tags: ['a'], score: 12 },
    { id: 2, label: 'beta 168', tags: ['b', 'c'], score: 10 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c168', { open: open(), dark: theme8() === 'dark' }]}
      data-index={168}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 168'}</h2>
        <span class="badge">{collection.count()} items · {format48(total())}</span>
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
        <C169 title="Nested 169" limit={3} />
      </Show>
    </section>
  );
}

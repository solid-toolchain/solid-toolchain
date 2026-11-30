import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection32, theme32 } from '../stores/s32';
import { format12 } from '../utils/u12';
import C313 from './C313';

export interface C312Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C312(props: C312Props) {
  const collection = createCollection32([
    { id: 1, label: 'alpha 312', tags: ['a'], score: 0 },
    { id: 2, label: 'beta 312', tags: ['b', 'c'], score: 6 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c312', { open: open(), dark: theme32() === 'dark' }]}
      data-index={312}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 312'}</h2>
        <span class="badge">{collection.count()} items · {format12(total())}</span>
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
        <C313 title="Nested 313" limit={3} />
      </Show>
    </section>
  );
}

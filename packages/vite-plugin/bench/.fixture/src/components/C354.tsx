import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection34, theme34 } from '../stores/s34';
import { format54 } from '../utils/u54';
import C355 from './C355';

export interface C354Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C354(props: C354Props) {
  const collection = createCollection34([
    { id: 1, label: 'alpha 354', tags: ['a'], score: 3 },
    { id: 2, label: 'beta 354', tags: ['b', 'c'], score: 3 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c354', { open: open(), dark: theme34() === 'dark' }]}
      data-index={354}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 354'}</h2>
        <span class="badge">{collection.count()} items · {format54(total())}</span>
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
        <C355 title="Nested 355" limit={5} />
      </Show>
    </section>
  );
}

import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection18, theme18 } from '../stores/s18';
import { format38 } from '../utils/u38';
import C339 from './C339';

export interface C338Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C338(props: C338Props) {
  const collection = createCollection18([
    { id: 1, label: 'alpha 338', tags: ['a'], score: 0 },
    { id: 2, label: 'beta 338', tags: ['b', 'c'], score: 1 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c338', { open: open(), dark: theme18() === 'dark' }]}
      data-index={338}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 338'}</h2>
        <span class="badge">{collection.count()} items · {format38(total())}</span>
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
        <C339 title="Nested 339" limit={5} />
      </Show>
    </section>
  );
}

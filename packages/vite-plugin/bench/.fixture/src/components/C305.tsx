import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection25, theme25 } from '../stores/s25';
import { format5 } from '../utils/u5';
import C306 from './C306';

export interface C305Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C305(props: C305Props) {
  const collection = createCollection25([
    { id: 1, label: 'alpha 305', tags: ['a'], score: 6 },
    { id: 2, label: 'beta 305', tags: ['b', 'c'], score: 1 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c305', { open: open(), dark: theme25() === 'dark' }]}
      data-index={305}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 305'}</h2>
        <span class="badge">{collection.count()} items · {format5(total())}</span>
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
        <C306 title="Nested 306" limit={4} />
      </Show>
    </section>
  );
}

import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection5, theme5 } from '../stores/s5';
import { format45 } from '../utils/u45';
import C166 from './C166';

export interface C165Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C165(props: C165Props) {
  const collection = createCollection5([
    { id: 1, label: 'alpha 165', tags: ['a'], score: 9 },
    { id: 2, label: 'beta 165', tags: ['b', 'c'], score: 0 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c165', { open: open(), dark: theme5() === 'dark' }]}
      data-index={165}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 165'}</h2>
        <span class="badge">{collection.count()} items · {format45(total())}</span>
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
        <C166 title="Nested 166" limit={4} />
      </Show>
    </section>
  );
}

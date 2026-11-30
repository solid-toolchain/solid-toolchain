import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection33, theme33 } from '../stores/s33';
import { format13 } from '../utils/u13';
import C194 from './C194';

export interface C193Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C193(props: C193Props) {
  const collection = createCollection33([
    { id: 1, label: 'alpha 193', tags: ['a'], score: 11 },
    { id: 2, label: 'beta 193', tags: ['b', 'c'], score: 9 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c193', { open: open(), dark: theme33() === 'dark' }]}
      data-index={193}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 193'}</h2>
        <span class="badge">{collection.count()} items · {format13(total())}</span>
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
        <C194 title="Nested 194" limit={4} />
      </Show>
    </section>
  );
}

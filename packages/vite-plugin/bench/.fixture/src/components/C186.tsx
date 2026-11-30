import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection26, theme26 } from '../stores/s26';
import { format6 } from '../utils/u6';
import C187 from './C187';

export interface C186Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C186(props: C186Props) {
  const collection = createCollection26([
    { id: 1, label: 'alpha 186', tags: ['a'], score: 4 },
    { id: 2, label: 'beta 186', tags: ['b', 'c'], score: 4 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c186', { open: open(), dark: theme26() === 'dark' }]}
      data-index={186}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 186'}</h2>
        <span class="badge">{collection.count()} items · {format6(total())}</span>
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
        <C187 title="Nested 187" limit={5} />
      </Show>
    </section>
  );
}

import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection15, theme15 } from '../stores/s15';
import { format15 } from '../utils/u15';

export interface C375Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C375(props: C375Props) {
  const collection = createCollection15([
    { id: 1, label: 'alpha 375', tags: ['a'], score: 11 },
    { id: 2, label: 'beta 375', tags: ['b', 'c'], score: 7 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c375', { open: open(), dark: theme15() === 'dark' }]}
      data-index={375}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 375'}</h2>
        <span class="badge">{collection.count()} items · {format15(total())}</span>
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
        <footer>{props.children}</footer>
      </Show>
    </section>
  );
}

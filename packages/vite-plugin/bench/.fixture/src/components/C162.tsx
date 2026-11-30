import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection2, theme2 } from '../stores/s2';
import { format42 } from '../utils/u42';
import C163 from './C163';

export interface C162Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C162(props: C162Props) {
  const collection = createCollection2([
    { id: 1, label: 'alpha 162', tags: ['a'], score: 6 },
    { id: 2, label: 'beta 162', tags: ['b', 'c'], score: 1 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c162', { open: open(), dark: theme2() === 'dark' }]}
      data-index={162}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 162'}</h2>
        <span class="badge">{collection.count()} items · {format42(total())}</span>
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
        <C163 title="Nested 163" limit={5} />
      </Show>
    </section>
  );
}

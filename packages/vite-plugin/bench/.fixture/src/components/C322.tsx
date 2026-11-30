import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection2, theme2 } from '../stores/s2';
import { format22 } from '../utils/u22';
import C323 from './C323';

export interface C322Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C322(props: C322Props) {
  const collection = createCollection2([
    { id: 1, label: 'alpha 322', tags: ['a'], score: 10 },
    { id: 2, label: 'beta 322', tags: ['b', 'c'], score: 10 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c322', { open: open(), dark: theme2() === 'dark' }]}
      data-index={322}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 322'}</h2>
        <span class="badge">{collection.count()} items · {format22(total())}</span>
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
        <C323 title="Nested 323" limit={5} />
      </Show>
    </section>
  );
}

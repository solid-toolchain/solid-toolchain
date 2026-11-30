import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection20, theme20 } from '../stores/s20';
import { format0 } from '../utils/u0';
import C301 from './C301';

export interface C300Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C300(props: C300Props) {
  const collection = createCollection20([
    { id: 1, label: 'alpha 300', tags: ['a'], score: 1 },
    { id: 2, label: 'beta 300', tags: ['b', 'c'], score: 10 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c300', { open: open(), dark: theme20() === 'dark' }]}
      data-index={300}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 300'}</h2>
        <span class="badge">{collection.count()} items · {format0(total())}</span>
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
        <C301 title="Nested 301" limit={3} />
      </Show>
    </section>
  );
}

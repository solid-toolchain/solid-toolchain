import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection33, theme33 } from '../stores/s33';
import { format33 } from '../utils/u33';
import C274 from './C274';

export interface C273Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C273(props: C273Props) {
  const collection = createCollection33([
    { id: 1, label: 'alpha 273', tags: ['a'], score: 0 },
    { id: 2, label: 'beta 273', tags: ['b', 'c'], score: 8 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c273', { open: open(), dark: theme33() === 'dark' }]}
      data-index={273}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 273'}</h2>
        <span class="badge">{collection.count()} items · {format33(total())}</span>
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
        <C274 title="Nested 274" limit={4} />
      </Show>
    </section>
  );
}

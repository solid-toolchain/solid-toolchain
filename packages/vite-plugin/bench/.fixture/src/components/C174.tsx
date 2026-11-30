import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection14, theme14 } from '../stores/s14';
import { format54 } from '../utils/u54';
import C175 from './C175';

export interface C174Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C174(props: C174Props) {
  const collection = createCollection14([
    { id: 1, label: 'alpha 174', tags: ['a'], score: 5 },
    { id: 2, label: 'beta 174', tags: ['b', 'c'], score: 8 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c174', { open: open(), dark: theme14() === 'dark' }]}
      data-index={174}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 174'}</h2>
        <span class="badge">{collection.count()} items · {format54(total())}</span>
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
        <C175 title="Nested 175" limit={5} />
      </Show>
    </section>
  );
}

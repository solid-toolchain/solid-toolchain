import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection5, theme5 } from '../stores/s5';
import { format25 } from '../utils/u25';
import C206 from './C206';

export interface C205Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C205(props: C205Props) {
  const collection = createCollection5([
    { id: 1, label: 'alpha 205', tags: ['a'], score: 10 },
    { id: 2, label: 'beta 205', tags: ['b', 'c'], score: 5 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c205', { open: open(), dark: theme5() === 'dark' }]}
      data-index={205}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 205'}</h2>
        <span class="badge">{collection.count()} items · {format25(total())}</span>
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
        <C206 title="Nested 206" limit={4} />
      </Show>
    </section>
  );
}

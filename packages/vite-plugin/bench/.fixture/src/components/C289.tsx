import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection9, theme9 } from '../stores/s9';
import { format49 } from '../utils/u49';
import C290 from './C290';

export interface C289Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C289(props: C289Props) {
  const collection = createCollection9([
    { id: 1, label: 'alpha 289', tags: ['a'], score: 3 },
    { id: 2, label: 'beta 289', tags: ['b', 'c'], score: 10 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c289', { open: open(), dark: theme9() === 'dark' }]}
      data-index={289}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 289'}</h2>
        <span class="badge">{collection.count()} items · {format49(total())}</span>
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
        <C290 title="Nested 290" limit={4} />
      </Show>
    </section>
  );
}

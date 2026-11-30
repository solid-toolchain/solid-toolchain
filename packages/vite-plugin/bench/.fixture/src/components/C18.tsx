import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection18, theme18 } from '../stores/s18';
import { format18 } from '../utils/u18';
import C19 from './C19';

export interface C18Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C18(props: C18Props) {
  const collection = createCollection18([
    { id: 1, label: 'alpha 18', tags: ['a'], score: 5 },
    { id: 2, label: 'beta 18', tags: ['b', 'c'], score: 5 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c18', { open: open(), dark: theme18() === 'dark' }]}
      data-index={18}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 18'}</h2>
        <span class="badge">{collection.count()} items · {format18(total())}</span>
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
        <C19 title="Nested 19" limit={5} />
      </Show>
    </section>
  );
}

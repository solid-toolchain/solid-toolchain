import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection37, theme37 } from '../stores/s37';
import { format37 } from '../utils/u37';
import C158 from './C158';

export interface C157Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C157(props: C157Props) {
  const collection = createCollection37([
    { id: 1, label: 'alpha 157', tags: ['a'], score: 1 },
    { id: 2, label: 'beta 157', tags: ['b', 'c'], score: 10 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c157', { open: open(), dark: theme37() === 'dark' }]}
      data-index={157}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 157'}</h2>
        <span class="badge">{collection.count()} items · {format37(total())}</span>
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
        <C158 title="Nested 158" limit={4} />
      </Show>
    </section>
  );
}

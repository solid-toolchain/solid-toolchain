import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection37, theme37 } from '../stores/s37';
import { format17 } from '../utils/u17';
import C198 from './C198';

export interface C197Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C197(props: C197Props) {
  const collection = createCollection37([
    { id: 1, label: 'alpha 197', tags: ['a'], score: 2 },
    { id: 2, label: 'beta 197', tags: ['b', 'c'], score: 4 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c197', { open: open(), dark: theme37() === 'dark' }]}
      data-index={197}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 197'}</h2>
        <span class="badge">{collection.count()} items · {format17(total())}</span>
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
        <C198 title="Nested 198" limit={4} />
      </Show>
    </section>
  );
}

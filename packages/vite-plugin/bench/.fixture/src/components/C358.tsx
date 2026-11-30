import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection38, theme38 } from '../stores/s38';
import { format58 } from '../utils/u58';
import C359 from './C359';

export interface C358Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C358(props: C358Props) {
  const collection = createCollection38([
    { id: 1, label: 'alpha 358', tags: ['a'], score: 7 },
    { id: 2, label: 'beta 358', tags: ['b', 'c'], score: 9 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c358', { open: open(), dark: theme38() === 'dark' }]}
      data-index={358}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 358'}</h2>
        <span class="badge">{collection.count()} items · {format58(total())}</span>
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
        <C359 title="Nested 359" limit={5} />
      </Show>
    </section>
  );
}

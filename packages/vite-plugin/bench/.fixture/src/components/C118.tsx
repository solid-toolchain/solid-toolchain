import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection38, theme38 } from '../stores/s38';
import { format58 } from '../utils/u58';
import C119 from './C119';

export interface C118Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C118(props: C118Props) {
  const collection = createCollection38([
    { id: 1, label: 'alpha 118', tags: ['a'], score: 1 },
    { id: 2, label: 'beta 118', tags: ['b', 'c'], score: 1 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c118', { open: open(), dark: theme38() === 'dark' }]}
      data-index={118}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 118'}</h2>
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
        <C119 title="Nested 119" limit={5} />
      </Show>
    </section>
  );
}

import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection22, theme22 } from '../stores/s22';
import { format22 } from '../utils/u22';
import C263 from './C263';

export interface C262Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C262(props: C262Props) {
  const collection = createCollection22([
    { id: 1, label: 'alpha 262', tags: ['a'], score: 2 },
    { id: 2, label: 'beta 262', tags: ['b', 'c'], score: 8 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c262', { open: open(), dark: theme22() === 'dark' }]}
      data-index={262}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 262'}</h2>
        <span class="badge">{collection.count()} items · {format22(total())}</span>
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
        <C263 title="Nested 263" limit={5} />
      </Show>
    </section>
  );
}

import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection22, theme22 } from '../stores/s22';
import { format2 } from '../utils/u2';
import C183 from './C183';

export interface C182Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C182(props: C182Props) {
  const collection = createCollection22([
    { id: 1, label: 'alpha 182', tags: ['a'], score: 0 },
    { id: 2, label: 'beta 182', tags: ['b', 'c'], score: 9 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c182', { open: open(), dark: theme22() === 'dark' }]}
      data-index={182}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 182'}</h2>
        <span class="badge">{collection.count()} items · {format2(total())}</span>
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
        <C183 title="Nested 183" limit={5} />
      </Show>
    </section>
  );
}

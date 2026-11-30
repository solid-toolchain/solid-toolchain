import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection14, theme14 } from '../stores/s14';
import { format14 } from '../utils/u14';
import C375 from './C375';

export interface C374Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C374(props: C374Props) {
  const collection = createCollection14([
    { id: 1, label: 'alpha 374', tags: ['a'], score: 10 },
    { id: 2, label: 'beta 374', tags: ['b', 'c'], score: 0 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c374', { open: open(), dark: theme14() === 'dark' }]}
      data-index={374}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 374'}</h2>
        <span class="badge">{collection.count()} items · {format14(total())}</span>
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
        <C375 title="Nested 375" limit={5} />
      </Show>
    </section>
  );
}

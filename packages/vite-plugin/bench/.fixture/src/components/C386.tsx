import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection26, theme26 } from '../stores/s26';
import { format26 } from '../utils/u26';
import C387 from './C387';

export interface C386Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C386(props: C386Props) {
  const collection = createCollection26([
    { id: 1, label: 'alpha 386', tags: ['a'], score: 9 },
    { id: 2, label: 'beta 386', tags: ['b', 'c'], score: 7 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c386', { open: open(), dark: theme26() === 'dark' }]}
      data-index={386}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 386'}</h2>
        <span class="badge">{collection.count()} items · {format26(total())}</span>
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
        <C387 title="Nested 387" limit={5} />
      </Show>
    </section>
  );
}

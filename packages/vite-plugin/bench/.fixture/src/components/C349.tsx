import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection29, theme29 } from '../stores/s29';
import { format49 } from '../utils/u49';
import C350 from './C350';

export interface C349Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C349(props: C349Props) {
  const collection = createCollection29([
    { id: 1, label: 'alpha 349', tags: ['a'], score: 11 },
    { id: 2, label: 'beta 349', tags: ['b', 'c'], score: 1 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c349', { open: open(), dark: theme29() === 'dark' }]}
      data-index={349}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 349'}</h2>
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
        <C350 title="Nested 350" limit={4} />
      </Show>
    </section>
  );
}

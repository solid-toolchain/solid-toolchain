import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection32, theme32 } from '../stores/s32';
import { format32 } from '../utils/u32';
import C393 from './C393';

export interface C392Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C392(props: C392Props) {
  const collection = createCollection32([
    { id: 1, label: 'alpha 392', tags: ['a'], score: 2 },
    { id: 2, label: 'beta 392', tags: ['b', 'c'], score: 5 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c392', { open: open(), dark: theme32() === 'dark' }]}
      data-index={392}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 392'}</h2>
        <span class="badge">{collection.count()} items · {format32(total())}</span>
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
        <C393 title="Nested 393" limit={3} />
      </Show>
    </section>
  );
}

import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection32, theme32 } from '../stores/s32';
import { format32 } from '../utils/u32';
import C153 from './C153';

export interface C152Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C152(props: C152Props) {
  const collection = createCollection32([
    { id: 1, label: 'alpha 152', tags: ['a'], score: 9 },
    { id: 2, label: 'beta 152', tags: ['b', 'c'], score: 8 },
  ]);
  const [open, setOpen] = createSignal(true);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c152', { open: open(), dark: theme32() === 'dark' }]}
      data-index={152}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 152'}</h2>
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
        <C153 title="Nested 153" limit={3} />
      </Show>
    </section>
  );
}

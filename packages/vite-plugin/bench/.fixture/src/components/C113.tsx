import { createSignal, createMemo, For, Show, type JSX } from 'solid-js';
import { createCollection33, theme33 } from '../stores/s33';
import { format53 } from '../utils/u53';
import C114 from './C114';

export interface C113Props {
  title?: string;
  limit?: number;
  onPick?: (id: number) => void;
  children?: JSX.Element;
}

export default function C113(props: C113Props) {
  const collection = createCollection33([
    { id: 1, label: 'alpha 113', tags: ['a'], score: 9 },
    { id: 2, label: 'beta 113', tags: ['b', 'c'], score: 10 },
  ]);
  const [open, setOpen] = createSignal(false);
  const [hover, setHover] = createSignal(-1);
  const total = createMemo(() => collection.visible().reduce((sum, item) => sum + item.score, 0));
  const shown = createMemo(() => collection.visible().slice(0, props.limit ?? 10));

  return (
    <section
      class={['card c113', { open: open(), dark: theme33() === 'dark' }]}
      data-index={113}
      aria-expanded={open()}
    >
      <header class="card-header" onClick={() => setOpen((v) => !v)}>
        <h2>{props.title ?? 'Card 113'}</h2>
        <span class="badge">{collection.count()} items · {format53(total())}</span>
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
        <C114 title="Nested 114" limit={4} />
      </Show>
    </section>
  );
}

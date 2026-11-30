import { createSignal, createMemo, createStore } from 'solid-js';
import { rank7, type Item7 } from '../utils/u7';

export function createCollection7(initial: Item7[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank7(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item7) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme7, setTheme7] = createSignal<'light' | 'dark'>('light');

import { createSignal, createMemo, createStore } from 'solid-js';
import { rank12, type Item12 } from '../utils/u12';

export function createCollection12(initial: Item12[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank12(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item12) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme12, setTheme12] = createSignal<'light' | 'dark'>('light');

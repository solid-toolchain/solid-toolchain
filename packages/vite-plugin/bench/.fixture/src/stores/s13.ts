import { createSignal, createMemo, createStore } from 'solid-js';
import { rank13, type Item13 } from '../utils/u13';

export function createCollection13(initial: Item13[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank13(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item13) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme13, setTheme13] = createSignal<'light' | 'dark'>('light');

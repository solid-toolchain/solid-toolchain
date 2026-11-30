import { createSignal, createMemo, createStore } from 'solid-js';
import { rank2, type Item2 } from '../utils/u2';

export function createCollection2(initial: Item2[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank2(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item2) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme2, setTheme2] = createSignal<'light' | 'dark'>('light');

import { createSignal, createMemo, createStore } from 'solid-js';
import { rank1, type Item1 } from '../utils/u1';

export function createCollection1(initial: Item1[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank1(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item1) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme1, setTheme1] = createSignal<'light' | 'dark'>('light');

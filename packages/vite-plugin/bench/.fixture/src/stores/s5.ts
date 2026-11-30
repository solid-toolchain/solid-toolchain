import { createSignal, createMemo, createStore } from 'solid-js';
import { rank5, type Item5 } from '../utils/u5';

export function createCollection5(initial: Item5[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank5(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item5) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme5, setTheme5] = createSignal<'light' | 'dark'>('light');

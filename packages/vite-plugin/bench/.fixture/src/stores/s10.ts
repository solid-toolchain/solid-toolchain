import { createSignal, createMemo, createStore } from 'solid-js';
import { rank10, type Item10 } from '../utils/u10';

export function createCollection10(initial: Item10[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank10(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item10) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme10, setTheme10] = createSignal<'light' | 'dark'>('light');

import { createSignal, createMemo, createStore } from 'solid-js';
import { rank36, type Item36 } from '../utils/u36';

export function createCollection36(initial: Item36[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank36(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item36) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme36, setTheme36] = createSignal<'light' | 'dark'>('light');

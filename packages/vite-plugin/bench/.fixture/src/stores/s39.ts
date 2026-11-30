import { createSignal, createMemo, createStore } from 'solid-js';
import { rank39, type Item39 } from '../utils/u39';

export function createCollection39(initial: Item39[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank39(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item39) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme39, setTheme39] = createSignal<'light' | 'dark'>('light');

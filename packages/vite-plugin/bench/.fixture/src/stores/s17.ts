import { createSignal, createMemo, createStore } from 'solid-js';
import { rank17, type Item17 } from '../utils/u17';

export function createCollection17(initial: Item17[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank17(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item17) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme17, setTheme17] = createSignal<'light' | 'dark'>('light');

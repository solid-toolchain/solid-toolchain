import { createSignal, createMemo, createStore } from 'solid-js';
import { rank8, type Item8 } from '../utils/u8';

export function createCollection8(initial: Item8[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank8(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item8) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme8, setTheme8] = createSignal<'light' | 'dark'>('light');

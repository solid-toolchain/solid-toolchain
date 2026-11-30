import { createSignal, createMemo, createStore } from 'solid-js';
import { rank32, type Item32 } from '../utils/u32';

export function createCollection32(initial: Item32[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank32(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item32) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme32, setTheme32] = createSignal<'light' | 'dark'>('light');

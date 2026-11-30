import { createSignal, createMemo, createStore } from 'solid-js';
import { rank4, type Item4 } from '../utils/u4';

export function createCollection4(initial: Item4[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank4(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item4) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme4, setTheme4] = createSignal<'light' | 'dark'>('light');

import { createSignal, createMemo, createStore } from 'solid-js';
import { rank0, type Item0 } from '../utils/u0';

export function createCollection0(initial: Item0[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank0(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item0) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme0, setTheme0] = createSignal<'light' | 'dark'>('light');

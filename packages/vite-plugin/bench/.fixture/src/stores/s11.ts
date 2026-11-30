import { createSignal, createMemo, createStore } from 'solid-js';
import { rank11, type Item11 } from '../utils/u11';

export function createCollection11(initial: Item11[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank11(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item11) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme11, setTheme11] = createSignal<'light' | 'dark'>('light');

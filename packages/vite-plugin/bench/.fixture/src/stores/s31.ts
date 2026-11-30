import { createSignal, createMemo, createStore } from 'solid-js';
import { rank31, type Item31 } from '../utils/u31';

export function createCollection31(initial: Item31[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank31(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item31) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme31, setTheme31] = createSignal<'light' | 'dark'>('light');

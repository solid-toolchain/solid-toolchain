import { createSignal, createMemo, createStore } from 'solid-js';
import { rank23, type Item23 } from '../utils/u23';

export function createCollection23(initial: Item23[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank23(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item23) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme23, setTheme23] = createSignal<'light' | 'dark'>('light');

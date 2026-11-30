import { createSignal, createMemo, createStore } from 'solid-js';
import { rank18, type Item18 } from '../utils/u18';

export function createCollection18(initial: Item18[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank18(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item18) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme18, setTheme18] = createSignal<'light' | 'dark'>('light');

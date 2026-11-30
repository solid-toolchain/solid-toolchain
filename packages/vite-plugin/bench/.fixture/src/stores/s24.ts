import { createSignal, createMemo, createStore } from 'solid-js';
import { rank24, type Item24 } from '../utils/u24';

export function createCollection24(initial: Item24[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank24(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item24) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme24, setTheme24] = createSignal<'light' | 'dark'>('light');

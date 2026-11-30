import { createSignal, createMemo, createStore } from 'solid-js';
import { rank28, type Item28 } from '../utils/u28';

export function createCollection28(initial: Item28[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank28(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item28) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme28, setTheme28] = createSignal<'light' | 'dark'>('light');

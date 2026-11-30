import { createSignal, createMemo, createStore } from 'solid-js';
import { rank30, type Item30 } from '../utils/u30';

export function createCollection30(initial: Item30[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank30(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item30) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme30, setTheme30] = createSignal<'light' | 'dark'>('light');

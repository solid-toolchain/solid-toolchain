import { createSignal, createMemo, createStore } from 'solid-js';
import { rank34, type Item34 } from '../utils/u34';

export function createCollection34(initial: Item34[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank34(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item34) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme34, setTheme34] = createSignal<'light' | 'dark'>('light');

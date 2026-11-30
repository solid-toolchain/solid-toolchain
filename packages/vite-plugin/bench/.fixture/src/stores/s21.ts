import { createSignal, createMemo, createStore } from 'solid-js';
import { rank21, type Item21 } from '../utils/u21';

export function createCollection21(initial: Item21[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank21(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item21) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme21, setTheme21] = createSignal<'light' | 'dark'>('light');

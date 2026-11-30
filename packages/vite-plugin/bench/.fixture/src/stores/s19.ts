import { createSignal, createMemo, createStore } from 'solid-js';
import { rank19, type Item19 } from '../utils/u19';

export function createCollection19(initial: Item19[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank19(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item19) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme19, setTheme19] = createSignal<'light' | 'dark'>('light');

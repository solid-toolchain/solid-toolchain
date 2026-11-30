import { createSignal, createMemo, createStore } from 'solid-js';
import { rank29, type Item29 } from '../utils/u29';

export function createCollection29(initial: Item29[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank29(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item29) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme29, setTheme29] = createSignal<'light' | 'dark'>('light');

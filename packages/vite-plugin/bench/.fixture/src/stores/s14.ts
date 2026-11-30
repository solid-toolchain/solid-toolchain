import { createSignal, createMemo, createStore } from 'solid-js';
import { rank14, type Item14 } from '../utils/u14';

export function createCollection14(initial: Item14[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank14(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item14) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme14, setTheme14] = createSignal<'light' | 'dark'>('light');

import { createSignal, createMemo, createStore } from 'solid-js';
import { rank20, type Item20 } from '../utils/u20';

export function createCollection20(initial: Item20[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank20(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item20) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme20, setTheme20] = createSignal<'light' | 'dark'>('light');

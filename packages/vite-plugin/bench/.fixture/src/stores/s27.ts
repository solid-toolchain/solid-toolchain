import { createSignal, createMemo, createStore } from 'solid-js';
import { rank27, type Item27 } from '../utils/u27';

export function createCollection27(initial: Item27[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank27(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item27) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme27, setTheme27] = createSignal<'light' | 'dark'>('light');

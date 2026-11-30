import { createSignal, createMemo, createStore } from 'solid-js';
import { rank6, type Item6 } from '../utils/u6';

export function createCollection6(initial: Item6[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank6(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item6) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme6, setTheme6] = createSignal<'light' | 'dark'>('light');

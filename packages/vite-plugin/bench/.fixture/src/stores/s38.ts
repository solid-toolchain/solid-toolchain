import { createSignal, createMemo, createStore } from 'solid-js';
import { rank38, type Item38 } from '../utils/u38';

export function createCollection38(initial: Item38[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank38(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item38) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme38, setTheme38] = createSignal<'light' | 'dark'>('light');

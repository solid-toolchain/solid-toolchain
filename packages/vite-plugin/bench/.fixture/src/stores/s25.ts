import { createSignal, createMemo, createStore } from 'solid-js';
import { rank25, type Item25 } from '../utils/u25';

export function createCollection25(initial: Item25[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank25(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item25) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme25, setTheme25] = createSignal<'light' | 'dark'>('light');

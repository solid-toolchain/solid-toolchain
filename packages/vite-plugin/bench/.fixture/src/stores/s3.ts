import { createSignal, createMemo, createStore } from 'solid-js';
import { rank3, type Item3 } from '../utils/u3';

export function createCollection3(initial: Item3[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank3(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item3) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme3, setTheme3] = createSignal<'light' | 'dark'>('light');

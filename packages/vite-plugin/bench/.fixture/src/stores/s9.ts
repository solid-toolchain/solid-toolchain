import { createSignal, createMemo, createStore } from 'solid-js';
import { rank9, type Item9 } from '../utils/u9';

export function createCollection9(initial: Item9[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank9(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item9) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme9, setTheme9] = createSignal<'light' | 'dark'>('light');

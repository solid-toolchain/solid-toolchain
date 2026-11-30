import { createSignal, createMemo, createStore } from 'solid-js';
import { rank26, type Item26 } from '../utils/u26';

export function createCollection26(initial: Item26[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank26(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item26) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme26, setTheme26] = createSignal<'light' | 'dark'>('light');

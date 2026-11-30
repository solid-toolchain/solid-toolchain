import { createSignal, createMemo, createStore } from 'solid-js';
import { rank16, type Item16 } from '../utils/u16';

export function createCollection16(initial: Item16[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank16(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item16) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme16, setTheme16] = createSignal<'light' | 'dark'>('light');

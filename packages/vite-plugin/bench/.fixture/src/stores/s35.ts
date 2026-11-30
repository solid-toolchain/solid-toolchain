import { createSignal, createMemo, createStore } from 'solid-js';
import { rank35, type Item35 } from '../utils/u35';

export function createCollection35(initial: Item35[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank35(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item35) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme35, setTheme35] = createSignal<'light' | 'dark'>('light');

import { createSignal, createMemo, createStore } from 'solid-js';
import { rank15, type Item15 } from '../utils/u15';

export function createCollection15(initial: Item15[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank15(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item15) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme15, setTheme15] = createSignal<'light' | 'dark'>('light');

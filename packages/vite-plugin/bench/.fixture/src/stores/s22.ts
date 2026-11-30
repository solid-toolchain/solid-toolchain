import { createSignal, createMemo, createStore } from 'solid-js';
import { rank22, type Item22 } from '../utils/u22';

export function createCollection22(initial: Item22[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank22(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item22) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme22, setTheme22] = createSignal<'light' | 'dark'>('light');

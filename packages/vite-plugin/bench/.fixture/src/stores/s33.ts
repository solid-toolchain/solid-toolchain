import { createSignal, createMemo, createStore } from 'solid-js';
import { rank33, type Item33 } from '../utils/u33';

export function createCollection33(initial: Item33[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank33(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item33) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme33, setTheme33] = createSignal<'light' | 'dark'>('light');

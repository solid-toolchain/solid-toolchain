import { createSignal, createMemo, createStore } from 'solid-js';
import { rank37, type Item37 } from '../utils/u37';

export function createCollection37(initial: Item37[] = []) {
  const [items, setItems] = createStore({ list: initial, selected: null as number | null });
  const [filter, setFilter] = createSignal('');
  const visible = createMemo(() =>
    rank37(items.list.filter((item) => item.label.includes(filter()))),
  );
  const count = createMemo(() => visible().length);
  return {
    items,
    visible,
    count,
    filter,
    setFilter,
    select: (id: number) => setItems((s) => { s.selected = id; }),
    add: (item: Item37) => setItems((s) => { s.list.push(item); }),
  };
}

export const [theme37, setTheme37] = createSignal<'light' | 'dark'>('light');

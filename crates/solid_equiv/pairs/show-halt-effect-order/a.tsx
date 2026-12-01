// A lowered `<Show>` in a `<For>` row, and a sibling root whose insert throws in the same flush
// (`store.i` is a stub object, not a Node). The throw halts the reactive system (Solid 2's
// REACTIVITY_HALTED) and the rest of the flush's effect queue is dropped. Lowered, the rows'
// label inserts are queued before the root's insert and commit; b.tsx keeps the component.
import { Show, For } from "solid-js";
import { store } from "./s";
export function List() {
  return (
    <ul>
      <For each={store.items}>
        {(item) => (
          <li>
            <Show when={item.open}>
              <b>{item.label}</b>
            </Show>
          </li>
        )}
      </For>
    </ul>
  );
}
export const Between = () => (
  <>
    {store.i}
    <Show when={store.j}>{store.k}</Show>
    {store.l}
  </>
);

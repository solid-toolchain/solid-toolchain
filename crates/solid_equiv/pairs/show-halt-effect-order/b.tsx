// a.tsx with List's `<Show>` kept as the component (a local alias is not lowered): its label
// inserts sit under the component's memos, are queued after the root's insert, and never run
// once that insert throws and halts the reactive system.
import { Show, For } from "solid-js";
import { store } from "./s";
const KeptShow = Show;
export function List() {
  return (
    <ul>
      <For each={store.items}>
        {(item) => (
          <li>
            <KeptShow when={item.open}>
              <b>{item.label}</b>
            </KeptShow>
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

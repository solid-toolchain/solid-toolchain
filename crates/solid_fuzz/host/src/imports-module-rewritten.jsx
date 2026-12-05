// @ts-nocheck
import { Show, createSignal } from "solid-js";
import { createMemo as memo } from "@solidjs/web";

export function App() {
  const [items, setItems] = createSignal(["a", "b"]);
  const count = memo(() => items().length);
  return (
    <ul onClick={() => setItems([...items(), "c"])}>
      <li>{count()}</li>
      <Show when={count() > 2}>
        <li>many</li>
      </Show>
    </ul>
  );
}

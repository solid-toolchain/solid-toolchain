import { createEffect, createSignal, For } from "solid-js";

// Unchecked JavaScript: the rules that defer to TypeScript in a .tsx file decide here.
export function Rows() {
  const [rows] = createSignal([1, 2]);
  createEffect(() => console.log(rows()));
  return (
    <ul>
      <For each={rows()} keyed>
        {(row) => <li draggable={true}>{row}</li>}
      </For>
    </ul>
  );
}

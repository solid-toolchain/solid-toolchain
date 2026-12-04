import { For } from "solid-js";

// dprint leaves the next node as written: removing `keyed` would hand the directive to
// `fallback` (#60).
export function List(props: { items: string[] }) {
  return (
    <For
      each={props.items}
      // dprint-ignore
      keyed
      fallback={<p>none</p>}
    >
      {(item) => <li>{item()}</li>}
    </For>
  );
}

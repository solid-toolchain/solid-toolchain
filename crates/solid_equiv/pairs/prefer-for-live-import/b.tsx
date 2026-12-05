// `solid/prefer-for`'s fix needs every binding the row reads to hold one value: an import is its
// module's binding, which that module may write (`relabel`). `.map`'s next run reads the new
// label for every row, `<For>` for the new row only.
import { For, createSignal } from "solid-js";
import { label, relabel } from "./labels";
const [items, setItems] = createSignal(["a", "b"]);
export function List() {
  return (
    <div>
      <ul><For each={Array.from(items())}>{(item) => <li title={label}>{item}</li>}</For></ul>
      <button onClick={() => { relabel("y"); setItems([...items(), "c"]); }}>add</button>
    </div>
  );
}

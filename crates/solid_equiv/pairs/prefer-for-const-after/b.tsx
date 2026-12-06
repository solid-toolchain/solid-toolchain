// `solid/prefer-for`: a module `const` declared after the component that reads it in a row is
// initialized before the component renders: the fix keeps the rows (`<For>` keeps two, makes one).
import { For, createSignal } from "solid-js";
const [items, setItems] = createSignal(["a", "b"]);
export function List() {
  return (
    <div>
      <ul><For each={Array.from(items())}>{(item) => <li title={label}>{item}</li>}</For></ul>
      <button onClick={() => setItems([...items(), "c"])}>add</button>
    </div>
  );
}
const label = "y";

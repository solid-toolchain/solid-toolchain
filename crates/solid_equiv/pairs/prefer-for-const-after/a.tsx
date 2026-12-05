// `solid/prefer-for`: a module `const` declared after the component that reads it in a row is
// initialized before the component renders: the fix keeps the rows (`<For>` keeps two, makes one).
import { createSignal } from "solid-js";
const [items, setItems] = createSignal(["a", "b"]);
export function List() {
  return (
    <div>
      <ul>{Array.from(items()).map((item) => <li title={label}>{item}</li>)}</ul>
      <button onClick={() => setItems([...items(), "c"])}>add</button>
    </div>
  );
}
const label = "y";

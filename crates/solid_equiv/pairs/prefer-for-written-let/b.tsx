// `solid/prefer-for`'s fix needs the callback's own code to read one value on every run: a `let`
// a handler writes is read anew by `.map`'s next run (every row), once by `<For>` (new rows).
import { For, createSignal } from "solid-js";
const [items, setItems] = createSignal(["a", "b"]);
let label = "x";
export function List() {
  return (
    <div>
      <ul><For each={Array.from(items())}>{(item) => <li title={label}>{item}</li>}</For></ul>
      <button onClick={() => { label = "y"; setItems([...items(), "c"]); }}>add</button>
    </div>
  );
}

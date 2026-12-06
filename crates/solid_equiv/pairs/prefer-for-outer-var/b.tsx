// `solid/prefer-for`'s fix needs every binding the row reads to hold one value: a `var` reads
// `undefined` until its initializer runs, with no write reference. The rows made before it keep
// `undefined` under `<For>`; `.map`'s next run reads `set` for every row.
import { For, createSignal } from "solid-js";
const [items, setItems] = createSignal(["a", "b"]);
const view = (
  <div>
    <ul><For each={Array.from(items())}>{(item) => <li title={tag}>{item}</li>}</For></ul>
    <button onClick={() => setItems([...items(), "c"])}>add</button>
  </div>
);
var tag = "set";
export function App() {
  return view;
}

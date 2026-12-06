// `solid/prefer-for`'s fix needs every binding the row reads unwritten: `ref={last}` is an
// assignment the compiler writes, run by every row `.map` makes again, by `<For>` for new rows.
import { createSignal } from "solid-js";
const [items, setItems] = createSignal(["a", "b"]);
let last: HTMLLIElement | undefined;
export function List() {
  return (
    <div>
      <ul>{Array.from(items()).map((item) => <li ref={last}>{item}</li>)}</ul>
      <button onClick={() => { setItems(["c", ...items()]); setTimeout(() => console.log(last?.textContent)); }}>add</button>
    </div>
  );
}

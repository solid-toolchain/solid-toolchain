// `solid/prefer-for`'s fix needs every binding the row reads unwritten: `ref={last}` is an
// assignment the compiler writes, run by every row `.map` makes again, by `<For>` for new rows.
import { For, createSignal } from "solid-js";
const [items, setItems] = createSignal(["a", "b"]);
let last: HTMLLIElement | undefined;
export function List() {
  return (
    <div>
      <ul><For each={Array.from(items())}>{(item) => <li ref={last}>{item}</li>}</For></ul>
      <button onClick={() => { setItems(["c", ...items()]); setTimeout(() => console.log(last?.textContent)); }}>add</button>
    </div>
  );
}

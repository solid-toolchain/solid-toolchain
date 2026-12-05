// `solid/prefer-for`'s fix needs the callback's own code to run no user code: `untrack(n)` calls
// the accessor, so `.map`'s next run shows every row the new count, `<For>` only the new rows.
import { For, createSignal, untrack } from "solid-js";
const [items, setItems] = createSignal(["a", "b"]);
const [n, setN] = createSignal(0);
export function List() {
  return (
    <div>
      <ul><For each={Array.from(items())}>{(item) => { const v = untrack(n); return <li>{v}{item}</li>; }}</For></ul>
      <button onClick={() => { setN(1); setItems([...items(), "c"]); }}>add</button>
    </div>
  );
}

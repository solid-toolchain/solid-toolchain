// `solid/prefer-for` vouches every binding its row reads as initialized for the effects oracle
// (`vouched`): a read in a binding's uninitialized span throws at a row's first run, under `.map`
// and `<For>` alike, here the callback's own `const` read before its declaration.
import { For, createSignal } from "solid-js";
const [items, setItems] = createSignal(["a", "b"]);
export function Local() {
  return (
    <div>
      <ul><For each={Array.from(items())}>{(item) => { const a = b; const b = item; return <li title={a}>{item}</li>; }}</For></ul>
      <button onClick={() => setItems([...items(), "c"])}>add</button>
    </div>
  );
}

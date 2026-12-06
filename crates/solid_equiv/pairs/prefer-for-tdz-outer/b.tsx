// `solid/prefer-for` vouches every binding its row reads as initialized for the effects oracle
// (`vouched`): a read in a binding's uninitialized span throws at a row's first run, under `.map`
// and `<For>` alike. Here a `const` declared after the list is made: both run the rows after
// the component returned, so neither throws.
import { For, createSignal } from "solid-js";
const [items, setItems] = createSignal(["a", "b"]);
export function Early() {
  const out = (
    <div>
      <ul><For each={Array.from(items())}>{(item) => <li title={later}>{item}</li>}</For></ul>
      <button onClick={() => setItems([...items(), "c"])}>add</button>
    </div>
  );
  const later = "x";
  return out;
}

import { createSignal } from "solid-js";

const [items] = createSignal(["a", "b", "c"]);
const [selected, setSelected] = createSignal("a");

export function Picker() {
  return (
    <div>
      <ul>{Array.from(items()).map((x) => (selected() === x ? <b>{x}</b> : <i>{x}</i>))}</ul>
      <button onClick={() => setSelected("b")}>pick</button>
    </div>
  );
}

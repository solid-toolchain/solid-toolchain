import { createSignal } from "solid-js";

const [items, setItems] = createSignal(["a", "b", "c"]);
const [selected, setSelected] = createSignal("a");

export function Numbered() {
  return (
    <div>
      <ul>
        {Array.from(items()).map((x, i) => (
          <li class={selected() === x ? "on" : ""} onClick={() => setSelected(x)}>
            {i + 1}:{typeof x === "string" && x}
          </li>
        ))}
      </ul>
      <button onClick={() => setItems(items().slice(1))}>drop</button>
    </div>
  );
}

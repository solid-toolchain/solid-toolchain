import { createSignal } from "solid-js";

const [items, setItems] = createSignal(["a", "b", "c"]);

export function Labelled() {
  return (
    <div>
      <ul>
        {Array.from(items()).map((x) => {
          var label = x;
          return <li title={label}>{x}</li>;
        })}
      </ul>
      <button onClick={() => setItems(["d", ...items().slice(1)])}>swap</button>
    </div>
  );
}

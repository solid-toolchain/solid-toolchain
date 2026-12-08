import { createSignal } from "solid-js";

const [items, setItems] = createSignal(["a", "b", "c"]);

export function Numbered() {
  return (
    <div>
      <ul>
        {Array.from(items()).map((x, i) => {
          const n = i + 1;
          return <li>{n}:{typeof x === "string" && x}</li>;
        })}
      </ul>
      <button onClick={() => setItems(items().slice(1))}>drop</button>
    </div>
  );
}

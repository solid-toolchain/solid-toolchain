import { createSignal } from "solid-js";

const [n, setN] = createSignal(0);

export function Counter() {
  const start = n();
  return (
    <div>
      <button onClick={() => setN(n() + 1)}>inc</button>
      <button onClick={() => setN(start)}>reset</button>
      <button onClick={() => console.log("n", n())}>show</button>
    </div>
  );
}

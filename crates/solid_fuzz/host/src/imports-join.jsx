// @ts-nocheck
import { Dynamic } from "@solidjs/web";
import { createSignal, isServer } from "solid-js";

export function App() {
  const [count, setCount] = createSignal(0);
  return (
    <main>
      <p>{isServer ? "server" : "client"}</p>
      <Dynamic component="b">bold</Dynamic>
      <button onClick={() => setCount(count() + 1)}>{count()}</button>
    </main>
  );
}

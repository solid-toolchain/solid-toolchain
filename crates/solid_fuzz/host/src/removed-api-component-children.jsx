// @ts-nocheck
import { createSignal, equalFn } from "solid-js";
import { Dynamic, isServer } from "@solidjs/web";

let on = isServer;

export function App() {
  const [n, setN] = createSignal(1);
  return (
    <p onClick={() => setN(n() + 1)}>
      {on ? "server" : "client"}
      <Dynamic component="span">{String(equalFn(n(), 1))}</Dynamic>
    </p>
  );
}

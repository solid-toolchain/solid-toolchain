// @ts-nocheck
import { Dynamic } from "@solidjs/web";
import { isServer, hydrate, createSignal } from "solid-js";

export function App() {
  const [kind, setKind] = createSignal("none");
  return (
    <p onClick={() => setKind(typeof hydrate)}>
      {isServer ? "server" : "client"} {kind()}
      <Dynamic component="b">{kind()}</Dynamic>
    </p>
  );
}

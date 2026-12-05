// @ts-nocheck
import { Dynamic } from "@solidjs/web";
import { createSignal, isServer } from "solid-js";

export function App() {
  const [tag, setTag] = createSignal("p");
  return (
    <Dynamic component={tag()} onClick={() => setTag("section")}>
      {isServer ? <i>server</i> : <b>client</b>}
    </Dynamic>
  );
}

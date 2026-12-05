// @ts-nocheck
import * as Solid from "solid-js";
import { Dynamic, onCleanup } from "@solidjs/web";

export function App() {
  const [on, setOn] = Solid.createSignal(true);
  onCleanup(() => console.log("cleanup"));
  return (
    <Dynamic component="section" onClick={() => setOn(!on())}>
      {on() ? "on" : "off"}
    </Dynamic>
  );
}

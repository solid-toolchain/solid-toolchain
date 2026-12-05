// @ts-nocheck
import { equalFn as same, createSignal } from "solid-js";

export function App() {
  const [a, setA] = createSignal(1);
  return <p onClick={() => setA(2)}>{same(a(), 1) ? "same" : "differs"}</p>;
}

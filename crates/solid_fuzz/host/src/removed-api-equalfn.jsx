// @ts-nocheck
import { createSignal, equalFn } from "solid-js";

export function App() {
  const [value, setValue] = createSignal({ n: 1 }, { equals: (a, b) => equalFn(a, b) });
  return (
    <button onClick={() => setValue({ n: value().n + 1 })}>
      {String(equalFn(value(), value()))} {value().n}
    </button>
  );
}

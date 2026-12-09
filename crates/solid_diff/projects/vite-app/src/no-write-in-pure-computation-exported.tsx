// `solid/no-write-in-pure-computation`, premise RC through B6: `App` renders `Counter` as a
// tag, and `index.tsx` renders `App` under `render`, so every importer's invocation chain is
// owned and Solid 2.0.4's development build throws on the write (`builds::owned`; the checks
// golden's compile host cannot prove the chain, so this row lives here).
import { createSignal } from "solid-js";

export function Counter() {
  const [count, setCount] = createSignal(0);
  setCount(1);
  return <p>{count()}</p>;
}

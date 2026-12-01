// Must come out equal: a.tsx with its attributes in another order.
import { createSignal } from "solid-js";
export function Attrs() {
  const [n, setN] = createSignal(0);
  return <button onClick={() => setN(n() + 1)} class="c" title={"t" + n()} id="a">{n()}</button>;
}

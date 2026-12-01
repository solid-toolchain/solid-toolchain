// Must come out equal: attribute order is not behaviour (the serializer sorts attributes).
import { createSignal } from "solid-js";
export function Attrs() {
  const [n, setN] = createSignal(0);
  return <button id="a" title={"t" + n()} class="c" onClick={() => setN(n() + 1)}>{n()}</button>;
}

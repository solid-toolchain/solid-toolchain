import { createSignal } from "solid-js";
import { clickLater } from "./components-return-once-foreign/clicker";

// #346: an imported helper is handed the element and clicks it before the first render
// settles. Reported, with no fix.
export function Handed() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return (
    <b ref={(el) => clickLater(el)} onClick={() => setS(true)}>
      no
    </b>
  );
}

import { createSignal } from "solid-js";
import { Presser } from "./components-return-once-foreign/clicker";

// #346: an imported component receives the element as its children and clicks it before the
// first render settles. Reported, with no fix.
export function Pressed() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return (
    <Presser>
      <b onClick={() => setS(true)}>no</b>
    </Presser>
  );
}

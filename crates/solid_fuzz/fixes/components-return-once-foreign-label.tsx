import { createSignal } from "solid-js";
import { Clicker } from "./components-return-once-foreign/clicker";

// #346 review: an imported child clicks its own element inside a `<label>`; the label's
// activation clicks its control, whose listener runs before the first render settles.
// Reported, with no fix.
export function Labelled() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return (
    <label>
      <input type="checkbox" onClick={() => setS(true)} />
      <Clicker />
    </label>
  );
}

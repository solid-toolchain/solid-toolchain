import { createSignal } from "solid-js";
import { Clicker } from "./components-return-once-foreign/clicker";

// #346: an imported child clicks its own element before the first render settles, and the
// click bubbles to the listener: its write commits at the first flush, after the component's
// run read the value (writes are staged), so a fix that moves the condition into JSX would
// change what that render settles to. Reported, with no fix.
export function Bubbled() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return (
    <b onClick={() => setS(true)}>
      no
      <Clicker />
    </b>
  );
}

import { createSignal } from "solid-js";
import { Clicker } from "./components-return-once-foreign/clicker";

// #346's twin: the imported child that clicks its own element is the listener's sibling, so
// the click bubbles past it, never through it; only a user's click runs the listener, after
// the first render settles. Reported, with the fixes (they keep the first render).
export function Sibling() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return (
    <div>
      <b onClick={() => setS(true)}>no</b>
      <Clicker />
    </div>
  );
}

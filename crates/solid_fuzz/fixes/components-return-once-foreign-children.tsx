import { createSignal } from "solid-js";
import { Clicker } from "./components-return-once-foreign/clicker";

// #346: the children a caller passes may be elements whose code clicks them before the first
// render settles, and the click bubbles to the listener. Reported, with no fix.
export function Wrap(props: { children?: any }) {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return <b onClick={() => setS(true)}>no{props.children}</b>;
}

export function App() {
  return (
    <Wrap>
      <Clicker />
    </Wrap>
  );
}

import { createSignal } from "solid-js";
import { Finder } from "./components-return-once-foreign/clicker";

// #346 review: an imported component holds a `<div>` into which an element made elsewhere in
// the module is inserted, and clicks it before the first render settles. Reported, with no fix.
export function Nested() {
  const [s, setS] = createSignal(false);
  const node = <b onClick={() => setS(true)}>no</b>;
  if (s()) return <i>yes</i>;
  return (
    <Finder>
      <div>{node}</div>
    </Finder>
  );
}

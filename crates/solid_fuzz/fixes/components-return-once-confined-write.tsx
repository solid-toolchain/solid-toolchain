import { createSignal, onCleanup } from "solid-js";

// #343's twins: writes that run before the first render settles, of a signal the test does not
// read (a test made of plain signals' reads alone asks only their setters), and a write only
// a cleanup or a listener makes. Both fixes, which keep the first render. (An exported writer
// would withhold them, #345: an importer may call it before `render()`.)
const [s, setS] = createSignal(false);
export const Flip = () => <button onClick={() => setS(true)} />;
const [o, setO] = createSignal(0);
setTimeout(() => setO(1));
export function Other() {
  if (s()) return <i>yes</i>;
  return <b>no{o()}</b>;
}

export function Cleanup() {
  const [t, setT] = createSignal(false);
  onCleanup(() => setT(true));
  if (t()) return <i>yes</i>;
  return <b onClick={() => setT(true)}>no</b>;
}

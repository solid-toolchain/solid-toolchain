import { createSignal } from "solid-js";

// #318: a write from a timer the component registers commits as the first render settles, so a
// fix that moves the condition into JSX would change what that render settles to (`<i>yes</i>`
// where the early return keeps `<b>no</b>`). Reported, with no fix: the guard, the final
// conditional and the final logical alike.
export function Guard() {
  const [s, setS] = createSignal(false);
  setTimeout(() => setS(true));
  if (s()) return <i>yes</i>;
  return <b>no</b>;
}

export function Final() {
  const [t, setT] = createSignal(false);
  setTimeout(() => setT(true));
  return t() ? <i>yes</i> : <b>no</b>;
}

export function Logical() {
  const [u, setU] = createSignal(false);
  queueMicrotask(() => setU(true));
  return u() && <i>yes</i>;
}

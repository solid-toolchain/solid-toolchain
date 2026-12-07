import { createSignal } from "solid-js";

// #318: a module-level timer under a flag the constants hold (`signal_writes`
// `m1-live-module-timer`), and a microtask callback passed by name that calls the writer. Each
// write commits as the first render settles: reported, with no fix.
const DEBUG = true;
const [s, setS] = createSignal(false);
if (DEBUG) setTimeout(() => setS(true));

const [t, setT] = createSignal(false);
function write() {
  setT(true);
}
function later() {
  write();
}
queueMicrotask(later);

export function Flagged() {
  if (s()) return <i>yes</i>;
  return <b>no</b>;
}

export function ByName() {
  if (t()) return <i>yes</i>;
  return <b>no</b>;
}

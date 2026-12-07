import { createSignal } from "solid-js";

// #345: a setter, or a function that calls one, the module exports: an importer may call it
// before `render()` (the unseen-caller premise), and the write then commits at the first flush,
// after the component's run read the value. Reported, with no fix. The single-module fix check
// does not run an importer; the module's own top-level call here stands in for one.

const [dark, setDark] = createSignal(false);
export { setDark };
export function Theme() {
  if (dark()) return <i>dark</i>;
  return <b>light</b>;
}

const [ready, setReady] = createSignal(false);
export function initReady() {
  setReady(true);
}
export function Ready() {
  if (ready()) return <i>ready</i>;
  return <b>waiting</b>;
}

import { createEffect, createRoot, createSignal } from "solid-js";

// #343: writes of a module-level signal that run before the first render settles: the module
// body itself, an exported writer the module calls, a root's effect, a component's setup, and
// a callback a component given in its props calls. Reported, with no fix.
const [a, setA] = createSignal(false);
setA(true);
export function ModuleWrite() {
  if (a()) return <i>yes</i>;
  return <b>no</b>;
}

const [b, setB] = createSignal(false);
export function flip() {
  setB(true);
}
flip();
export function ExportedCalled() {
  if (b()) return <i>yes</i>;
  return <b onClick={flip}>no</b>;
}

const [c, setC] = createSignal(false);
createRoot(() =>
  createEffect(
    () => 1,
    () => {
      setC(true);
    },
  ),
);
export function RootEffect() {
  if (c()) return <i>yes</i>;
  return <b>no</b>;
}

const [d, setD] = createSignal(false);
function Child() {
  setD(true);
  return null;
}
export function ChildWrite() {
  if (d()) return <i>yes</i>;
  return (
    <b>
      no
      <Child />
    </b>
  );
}

function Ready(props: { onReady: (v: boolean) => void }) {
  props.onReady(true);
  return null;
}
export function PropCallback() {
  const [e, setE] = createSignal(false);
  if (e()) return <i>yes</i>;
  return (
    <b>
      no
      <Ready onReady={(v) => setE(v)} />
    </b>
  );
}
export function PropSetter() {
  const [f, setF] = createSignal(false);
  if (f()) return <i>yes</i>;
  return (
    <b>
      no
      <Ready onReady={setF} />
    </b>
  );
}

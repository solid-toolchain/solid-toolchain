import { createSignal } from "solid-js";

function Audit() {
  console.log("audit");
  return null;
}

// The C7 review's unsafe fix: a derived accessor whose body renders a component. A fix moving
// the test into JSX would run `Audit` at another time; the accessor is not followed (JSX in its
// body), the test never flips (`s() === s()`): silent, no fix.
export function Audited() {
  const [s, setS] = createSignal(false);
  const f = () => (<Audit />, s() === s());
  if (f()) return <i onClick={() => setS(true)}>yes</i>;
  return <b onClick={() => setS(true)}>no</b>;
}

// What facts C7 and F2 prove: a direct read of a signal the component creates, which the lone
// pointer listener of the template its run returns flips. Reported, with both fixes.
export function Toggle() {
  const [open, setOpen] = createSignal(false);
  const isOpen = () => open();
  if (isOpen()) return <i>yes</i>;
  return <b onClick={() => setOpen(true)}>no</b>;
}

// A timer the run registers right before the `return` it takes.
export function Later() {
  const [open, setOpen] = createSignal(false);
  const closed = () => !open();
  if (closed()) {
    setTimeout(() => setOpen(true));
    return <p>wait</p>;
  }
  return <section>done</section>;
}

// A final conditional: F2 proves only a returned template, silent.
export function Choice() {
  const [open, setOpen] = createSignal(0);
  const closed = () => !open();
  return closed() ? <b onClick={() => setOpen(1)}>no</b> : <i onClick={() => setOpen(1)}>yes</i>;
}

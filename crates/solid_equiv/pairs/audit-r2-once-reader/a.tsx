// AUDIT R2 (GenericHydrate.tsx:360): the snapshot goes to a module-local component that reads it
// once, in onSettled: equal to the read in place (B) only because it is created before the update.
import { createSignal, onSettled, type JSX } from "solid-js";
function Boundary(props: { id: string; children: JSX.Element }) {
  onSettled(() => console.log("hydrated", props.id));
  return props.children;
}
function Generic(props: { h?: string; children: JSX.Element }) {
  const id = props.h ? `${props.h}-x` : "x";
  return <div><Boundary id={id}>{props.children}</Boundary></div>;
}
export function App() {
  const [h, setH] = createSignal("a");
  return <Generic h={h()}><button onClick={() => setH("b")}>next</button></Generic>;
}

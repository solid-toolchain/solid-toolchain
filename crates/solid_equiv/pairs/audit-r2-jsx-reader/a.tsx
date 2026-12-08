// #385 R2's control: the receiver reads the prop in its JSX. The snapshot (A) shows the first
// value forever; the read in place (B) updates. The pairs above are equal because the receiver
// reads once, not because the harness misses the update.
import { createSignal, type JSX } from "solid-js";
function Boundary(props: { id: string; children: JSX.Element }) {
  return <p data-id={props.id}>{props.id}{props.children}</p>;
}
function Generic(props: { h?: string; children: JSX.Element }) {
  const id = props.h ? `${props.h}-x` : "x";
  return <div><Boundary id={id}>{props.children}</Boundary></div>;
}
export function App() {
  const [h, setH] = createSignal("a");
  return <Generic h={h()}><button onClick={() => setH("b")}>next</button></Generic>;
}

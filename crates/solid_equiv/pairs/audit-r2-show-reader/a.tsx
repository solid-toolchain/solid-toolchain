import { createSignal, Show } from "solid-js";
function B(props: { id: string }) {
  const v = props.id;
  return <i>{v}</i>;
}
function G(props: { h?: string; c?: boolean }) {
  const id = props.h ? `${props.h}-x` : "x";
  return <div><Show when={props.c}><B id={id} /></Show></div>;
}
export function App() {
  const [h, setH] = createSignal("a");
  const [c, setC] = createSignal(false);
  return <><G h={h()} c={c()} /><button onClick={() => { setH("b"); setC(true); }}>next</button></>;
}

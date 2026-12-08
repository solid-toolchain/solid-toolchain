// #385 R2, the corpus shape (GenericHydrate.tsx:360): the receiver calls `Solid.onMount`, which
// Solid 2.0.4's solid-js does not export: the call throws, the callback (and its method call on
// the props object) never runs. Reading the prop in place (B) changes nothing.
import * as Solid from "solid-js";
import { createSignal, Errored, type JSX } from "solid-js";
function Boundary(props: { id: string; onHydrated?: () => void; children: JSX.Element }) {
  let did = false;
  Solid.onMount(() => {
    if (did) return;
    did = true;
    props.onHydrated?.();
    console.log("hydrated", props.id);
  });
  return props.children;
}
function Generic(props: { h?: string; onHydrated?: () => void; children: JSX.Element }) {
  const id = props.h ? `${props.h}-x` : "x";
  return <div><Boundary id={id} onHydrated={props.onHydrated}>{props.children}</Boundary></div>;
}
export function App() {
  const [h, setH] = createSignal("a");
  return (
    <main>
      <button onClick={() => setH("b")}>next</button>
      <Errored fallback={(e: any) => <p>{String(e?.name)}</p>}>
        <Generic h={h()} onHydrated={function (this: any) { console.log("this", this.id); }}>
          <span>child</span>
        </Generic>
      </Errored>
    </main>
  );
}

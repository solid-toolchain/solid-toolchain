import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
let reads = 0;
const Typed = BigInt64Array;
Object.defineProperty(globalThis, "BigInt64Array", { configurable: true, get() { reads++; return Typed; } });
function Panel({ open }: { open: boolean }) {
  return <div><button onClick={() => setClosed(true)}>update</button>
    <i title={(typeof BigInt64Array, open ? "a" : "b")}>value</i>
    <button onClick={() => console.log("reads", reads)}>read</button>
  </div>;
}
export const App = () => <Panel open={!closed()} />;

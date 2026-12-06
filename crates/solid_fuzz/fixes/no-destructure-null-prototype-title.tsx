import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
function Panel({ open }: { open: boolean }) {
  return <div><button onClick={() => setClosed(true)}>update</button>
    <i title={open ? "a" : { __proto__: null }}>value</i>
    <button onClick={() => console.log("read")}>read</button>
  </div>;
}
export const App = () => <Panel open={!closed()} />;

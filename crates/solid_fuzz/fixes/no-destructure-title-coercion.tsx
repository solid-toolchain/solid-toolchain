import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
let count = 0;
const left = { toString() { count++; return "left"; } };
const right = { toString() { count++; return "right"; } };
function Panel({ open }: { open: boolean }) {
  return <div><button onClick={() => setClosed(true)}>update</button>
    <i title={open ? left : right}>value</i>
    <button onClick={() => console.log("conversions", count)}>read</button>
  </div>;
}
export const App = () => <Panel open={!closed()} />;

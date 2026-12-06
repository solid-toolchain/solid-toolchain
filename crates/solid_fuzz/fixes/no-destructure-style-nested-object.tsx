import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
let count = 0;
const native = Object.prototype.toString;
Object.prototype.toString = function (this: unknown) { count++; return native.call(this); };
function Panel({ open }: { open: boolean }) {
  return <div><button onClick={() => setClosed(true)}>update</button>
    <i style={{ color: open ? "red" : {} }}>value</i>
    <button onClick={() => console.log("conversions", count)}>read</button>
  </div>;
}
export const App = () => <Panel open={!closed()} />;

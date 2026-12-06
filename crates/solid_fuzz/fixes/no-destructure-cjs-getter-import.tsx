import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
// @ts-ignore: a CommonJS module, read through the bundler's interop (`import_lib.flag`).
import { flag, reads } from "./no-destructure-cjs-getter-lib";
function Panel({ open }: { open: boolean }) {
  return <div><button onClick={() => setClosed(true)}>update</button>
    <i title={flag ? (open ? "a" : "b") : "c"}>value</i>
    <button onClick={() => console.log("reads", reads())}>read</button>
  </div>;
}
export const App = () => <Panel open={!closed()} />;

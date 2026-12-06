import { createSignal } from "solid-js";
const [closed, setClosed] = createSignal(false);
export { setClosed };
// @ts-ignore: re-exported from a CommonJS module through `export *`.
import { x, starReads } from "./no-destructure-export-star-barrel";
function Panel({ open }: { open: boolean }) {
  return <div><button onClick={() => setClosed(true)}>update</button>
    <i title={(typeof x, open ? "a" : "b")}>value</i>
    <button onClick={() => console.log("reads", starReads())}>read</button>
  </div>;
}
export const App = () => <Panel open={!closed()} />;

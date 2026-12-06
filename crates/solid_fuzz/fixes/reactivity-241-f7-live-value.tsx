// #241, round 2 review F7: a live `value` (and listeners on the document). `value` is no allowed
// attribute, `document` leaves the module open: no fix. The report stays
// (`CheckCx::update_reach`).
import { createSignal } from "solid-js";
const [s, setS] = createSignal("a");
let inputs = 0;
window.document.addEventListener("input", () => inputs++);
window.document.addEventListener("selectionchange", () => inputs++);
function Panel(props) {
  const state = props.state;
  return <div>
    <button onClick={() => setS("b")}>update</button>
    <input type="text" value={state} />
    <button onClick={() => console.log("inputs", inputs, window.document.querySelector("input").value)}>read</button>
  </div>;
}
export const App = () => <Panel state={s()} />;

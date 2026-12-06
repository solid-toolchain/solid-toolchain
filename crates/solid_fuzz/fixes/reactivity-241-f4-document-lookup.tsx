// #241, round 2 review F4: a document lookup acts as a `ref` (the element's own `setAttribute`
// replaced). `document` leaves the module open: no fix. The report stays
// (`CheckCx::update_reach`).
import { createSignal, onSettled } from "solid-js";
const [s, setS] = createSignal("a");
let writes = 0;
function Panel(props) {
  const state = props.state;
  onSettled(() => {
    const el = document.getElementById("p04");
    if (el) { const set = el.setAttribute; el.setAttribute = function (n, v) { writes++; return set.call(this, n, v); }; }
  });
  return <div>
    <button onClick={() => setS("b")}>update</button>
    <p id="p04" title={state}>x</p>
    <button onClick={() => console.log("writes", writes)}>read</button>
  </div>;
}
export const App = () => <Panel state={s()} />;

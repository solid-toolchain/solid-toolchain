// #241, round 2 review F3: `Element.prototype.setAttribute` replaced in the module. `window` and
// `prototype` leave the module open: no fix. The report stays (`CheckCx::update_reach`).
import { createSignal } from "solid-js";
const [s, setS] = createSignal("a");
let writes = 0;
const set = window.Element.prototype.setAttribute;
window.Element.prototype.setAttribute = function (name, value) { if (name === "title") writes++; return set.call(this, name, value); };
function Panel(props) {
  const state = props.state;
  return <div>
    <button onClick={() => setS("b")}>update</button>
    <p title={state}>x</p>
    <button onClick={() => console.log("writes", writes)}>read</button>
  </div>;
}
export const App = () => <Panel state={s()} />;

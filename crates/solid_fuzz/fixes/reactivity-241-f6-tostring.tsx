// #241, round 2 review F6: a conversion to text runs the module's `toString`. A `toString`
// anywhere leaves the module open, and the signal holds no literal: no fix. The report stays
// (`CheckCx::update_reach`).
import { createSignal } from "solid-js";
let conversions = 0;
const a = { toString() { conversions++; return "a"; } };
const b = { toString() { conversions++; return "b"; } };
const [s, setS] = createSignal(a);
function Panel(props) {
  const state = props.state;
  return <div>
    <button onClick={() => setS(b)}>update</button>
    <p title={state}>x</p>
    <button onClick={() => console.log("conversions", conversions)}>read</button>
  </div>;
}
export const App = () => <Panel state={s()} />;

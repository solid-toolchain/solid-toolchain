// #241, round 2 review F1: a sibling's code runs again. The fixed `title` joins the element's
// effect, so `next()` runs at each update. The element is no calm one (a call beside the use): no
// fix. The report stays (`CheckCx::update_reach`).
import { createSignal } from "solid-js";
const [s, setS] = createSignal("a");
let n = 0;
const next = (k) => { n++; return k; };
function Panel(props) {
  const state = props.state;
  return <div>
    <button onClick={() => setS("b")}>update</button>
    <p title={state} data-n={next(1)}>x</p>
    <button onClick={() => console.log("n", n)}>read</button>
  </div>;
}
export const App = () => <Panel state={s()} />;

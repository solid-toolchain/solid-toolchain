// #241, round 2 review F8: `name` on `<details>` toggles an exclusive accordion. `name` is no
// allowed attribute, and a `toggle` listener leaves the module open: no fix. The report stays
// (`CheckCx::update_reach`).
import { createSignal } from "solid-js";
const [s, setS] = createSignal("a");
let toggles = 0;
function Panel(props) {
  const state = props.state;
  return <div>
    <button onClick={() => setS("g")}>update</button>
    <details name="g" open onToggle={() => toggles++}><summary>a</summary>a</details>
    <details name={state} open onToggle={() => toggles++}><summary>b</summary>b</details>
    <button onClick={() => console.log("toggles", toggles)}>read</button>
  </div>;
}
export const App = () => <Panel state={s()} />;

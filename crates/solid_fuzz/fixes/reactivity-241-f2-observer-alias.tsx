// #241, round 2 review F2: an observer reached through `window` and a name assembled at run time.
// `window` is no allowed global, and a computed key that is no literal leaves the module open: no
// fix. The report stays (`CheckCx::update_reach`).
import { createSignal } from "solid-js";
const [s, setS] = createSignal("a");
let records = 0;
const Mo = window["MutationObs" + "erver"];
const watch = new Mo(() => {});
watch.observe(window.document, { attributes: true, subtree: true, attributeFilter: ["title"] });
function Panel(props) {
  const state = props.state;
  return <div>
    <button onClick={() => setS("b")}>update</button>
    <p title={state}>x</p>
    <button onClick={() => { records += watch.takeRecords().length; console.log("records", records); }}>read</button>
  </div>;
}
export const App = () => <Panel state={s()} />;

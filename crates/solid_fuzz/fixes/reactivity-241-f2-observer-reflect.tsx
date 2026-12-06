// #241, round 2 review F2: an observer reached through `Reflect.get(globalThis, ...)`. Neither is
// an allowed global: no fix. The report stays (`CheckCx::update_reach`).
import { createSignal } from "solid-js";
const [s, setS] = createSignal("a");
const Mo = Reflect.get(globalThis, ["Mutation", "Obs", "erver"].join(""));
const watch = new Mo(() => {});
watch.observe(window.document, { childList: true, characterData: true, subtree: true });
let records = 0;
function Panel(props) {
  const state = props.state;
  return <div>
    <button onClick={() => setS("b")}>update</button>
    <p>{state}</p>
    <button onClick={() => { records += watch.takeRecords().length; console.log("records", records); }}>read</button>
  </div>;
}
export const App = () => <Panel state={s()} />;

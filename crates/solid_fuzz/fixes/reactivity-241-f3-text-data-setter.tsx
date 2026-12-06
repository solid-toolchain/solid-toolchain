// #241, round 2 review F3: the `CharacterData.prototype.data` setter replaced in the module.
// `window`, `Object` and `prototype` leave the module open: no fix. The report stays
// (`CheckCx::update_reach`).
import { createSignal } from "solid-js";
const [s, setS] = createSignal("a");
let writes = 0;
const d = Object.getOwnPropertyDescriptor(window.CharacterData.prototype, "data");
Object.defineProperty(window.CharacterData.prototype, "data", { configurable: true, get() { return d.get.call(this); }, set(v) { writes++; d.set.call(this, v); } });
function Panel(props) {
  const state = props.state;
  return <div>
    <button onClick={() => setS("b")}>update</button>
    <p>{state}</p>
    <button onClick={() => console.log("writes", writes)}>read</button>
  </div>;
}
export const App = () => <Panel state={s()} />;

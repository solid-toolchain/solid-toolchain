// #241, round 2 review F5: a custom element `document.createElement` made, inserted as a child.
// `customElements`, `document` and `createElement` leave the module open, and the signal's value
// is no proven primitive: no fix. The report stays (`CheckCx::update_reach`).
import { createSignal } from "solid-js";
let connected = 0;
const tag = "probe-node-child";
if (!window.customElements.get(tag)) window.customElements.define(tag, class extends window.HTMLElement { connectedCallback() { connected++; } });
const first = window.document.createElement(tag);
const second = window.document.createElement(tag);
const [s, setS] = createSignal(first);
function Panel(props) {
  const node = props.node;
  return <div>
    <button onClick={() => setS(second)}>update</button>
    <p>{node}</p>
    <button onClick={() => console.log("connected", connected)}>read</button>
  </div>;
}
export const App = () => <Panel node={s()} />;

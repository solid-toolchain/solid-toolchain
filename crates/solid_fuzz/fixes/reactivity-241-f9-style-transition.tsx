// #241, round 2 review F9: an inline transition and its `transitionend` listener. A style naming
// `transition` and the listener leave the module open, and a style is no allowed attribute: no
// fix. The report stays (`CheckCx::update_reach`).
import { createSignal } from "solid-js";
const [s, setS] = createSignal("0");
let ends = 0;
function Panel(props) {
  const opacity = props.opacity;
  return <div>
    <button onClick={() => setS("1")}>update</button>
    <p style={{ transition: "opacity 1ms", opacity }} onTransitionEnd={() => ends++}>x</p>
    <button onClick={() => console.log("ends", ends)}>read</button>
  </div>;
}
export const App = () => <Panel opacity={s()} />;

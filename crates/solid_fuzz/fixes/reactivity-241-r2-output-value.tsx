// #241, round 2 review B1: an `<output>`'s `value` is its text content, so a handler reading
// `e.currentTarget.value` would see the moved read's live value. An event's `value` closes the
// module: no fix. The report stays (`CheckCx::update_reach`).
import { createSignal } from "solid-js";
const [s, setS] = createSignal("a");
function Panel(props) {
  const state = props.state;
  return <div>
    <button onClick={() => setS("b")}>update</button>
    <output onClick={(e) => console.log("output", e.currentTarget.value)}><span>{state}</span></output>
  </div>;
}
export const App = () => <Panel state={s()} />;

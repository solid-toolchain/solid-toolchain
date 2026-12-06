// #241, round 2: the whitelist's control. A closed module (no global but `console`, no element
// given away, no observer, conversion or style the module shows), a calm element and template
// (each other attribute and child a literal or a plain read), allowed attributes and text
// children, a source whose writes are primitive literals: the fix is kept and keeps the first
// render, the handlers' calls and what they log.
import { createSignal } from "solid-js";
const [s, setS] = createSignal("a");
let clicks = 0;
function Panel(props) {
  const state = props.state;
  const label = "fixed";
  return <div>
    <button onClick={() => { clicks++; setS("b"); }}>update</button>
    <p title={state} class={state} aria-label={state} data-state={state} lang="en">{state} {label}</p>
    <table><tbody><tr><td colspan={state}>c</td></tr></tbody></table>
    <img alt={state} />
    <input placeholder={state} onKeyDown={(e) => { if (e.key === "Enter") clicks++; }} />
    <button onClick={() => console.log("clicks", clicks)}>read</button>
  </div>;
}
export const App = () => <Panel state={s()} />;

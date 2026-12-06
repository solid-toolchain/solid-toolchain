import { createSignal } from "solid-js";
const [label, setLabel] = createSignal("x");
export { setLabel };
function Spinner({ show, label }) {
  return <i>{show()}{label ? "l" : "-"}</i>;
}
export function App({ show }) {
  return <Spinner show={show} label={label()} />;
}

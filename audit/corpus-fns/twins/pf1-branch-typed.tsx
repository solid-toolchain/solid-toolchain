// PF-1 (a) alone: typed `string[]` in a checked file, reported by the typed host when the `.map` is
// the child itself (`{log().map(…)}`), silent when it is a `?:` branch.
import { createSignal } from "solid-js";
export function Log() {
  const [log, setLog] = createSignal<string[]>([]);
  return <div onClick={() => setLog(["t"])}>{log().length === 0 ? <span>none</span> : log().map((entry) => <div>{entry}</div>)}</div>;
}

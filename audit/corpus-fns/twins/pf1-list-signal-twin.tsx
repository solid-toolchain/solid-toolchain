// The reported twin: the same list typed in a checked file is granted by the type layer; with a
// literal seed and a literal write the facts alone prove it (Origins::dense_array) only for the
// receiver written in place, not for a signal holding it.
import { createSignal } from "solid-js";
export function Log() {
  const [log, setLog] = createSignal(["a"]);
  return <div onClick={() => setLog(["b", "c"])}>{[...log()].map((entry) => <div>{entry}</div>)}</div>;
}

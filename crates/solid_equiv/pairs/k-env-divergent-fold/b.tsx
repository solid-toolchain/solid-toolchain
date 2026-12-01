// Repro K, side B: the client compiles the `<Show>` as side A does.
// (b.server.tsx is what the server compiled once the optimizer folded its literal constant.)
import { Show, createSignal, createUniqueId } from "solid-js";
const LAYOUT = ["nar", "row"].join("");
function Inner() {
  const [n, setN] = createSignal(0);
  return <button id="K-btn" onClick={() => setN(n() + 1)}>inner {n()}</button>;
}
function After() {
  const id = createUniqueId();
  return <p id="K-after" data-uid={id}>after</p>;
}
export function CaseK() {
  return (
    <section id="K">
      <Show when={LAYOUT === "narrow"} fallback={<p>wide</p>}>
        <div id="K-narrow"><Inner /></div>
      </Show>
      <After />
    </section>
  );
}

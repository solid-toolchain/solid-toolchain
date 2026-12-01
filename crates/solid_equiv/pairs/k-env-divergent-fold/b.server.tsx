// Repro K, side B's server: solid-optimizer folded `LAYOUT === "narrow"` (a literal in
// `layout.server.ts`) and the `<Show>` with it, while the client (`layout.client.ts`, computed)
// kept the conditional. The two halves of one build no longer agree on the tree.
import { createSignal, createUniqueId } from "solid-js";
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
      <div id="K-narrow"><Inner /></div>
      <After />
    </section>
  );
}

// K: a constant imported through a subpath import that resolves per environment (browser vs node):
// foldable on the server, computed (same value) on the client.
import { LAYOUT } from '#layout';
import { Show, createUniqueId, createSignal } from 'solid-js';
function Inner() { const [n, setN] = createSignal(0); return <button id="K-btn" onClick={() => setN(n() + 1)}>inner {n()}</button>; }
function After() { const id = createUniqueId(); return <p id="K-after" data-uid={id}>after</p>; }
export function CaseK() {
  return <section id="K"><Show when={LAYOUT === 'narrow'} fallback={<p>wide</p>}><div id="K-narrow"><Inner /></div></Show><After /></section>;
}

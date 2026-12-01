// C: a memo with custom `equals` (and one with equals: false), read once in JSX.
import { createMemo, createSignal } from 'solid-js';
import { log } from './log';
export function CaseC() {
  const [n, setN] = createSignal(0);
  const bucket = createMemo(() => { log('C memo run ' + n()); return { b: Math.floor(n() / 2) }; }, { equals: (a, b) => a.b === b.b });
  const lit = createMemo(() => 1 + 2, { equals: false });
  return <section id="C"><button id="C-inc" onClick={() => setN((v) => v + 1)}>inc C</button><p id="C-p">{(log('C read'), bucket().b)}</p><p id="C-lit">{lit()}</p></section>;
}

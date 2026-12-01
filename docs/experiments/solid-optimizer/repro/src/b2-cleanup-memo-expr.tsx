// B2: onCleanup inside an expression-bodied memo read once in JSX (memo inlining applies).
import { createMemo, createSignal, onCleanup } from 'solid-js';
import { log } from './log';
export function CaseB2() {
  const [n, setN] = createSignal(0);
  const style = createMemo(() => (onCleanup(() => log('B2 cleanup ' + n())), log('B2 run ' + n()), { color: n() % 2 ? 'red' : 'blue' }));
  return <section id="B2"><button id="B2-inc" onClick={() => setN((v) => v + 1)}>inc B2</button><p id="B2-p" style={style()}>B2</p></section>;
}

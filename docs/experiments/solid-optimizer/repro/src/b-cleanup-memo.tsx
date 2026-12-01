// B: onCleanup inside a createMemo that is read once as a JSX expression (memo inlining).
import { createMemo, createSignal, onCleanup } from 'solid-js';
import { log } from './log';
export function CaseB() {
  const [n, setN] = createSignal(0);
  const style = createMemo(() => {
    const v = n();
    onCleanup(() => log('B memo cleanup ' + v));
    log('B memo run ' + v);
    return { color: v % 2 ? 'red' : 'blue' };
  });
  return <section id="B"><button id="B-inc" onClick={() => setN((v) => v + 1)}>inc B</button><p id="B-p" style={style()}>B</p></section>;
}

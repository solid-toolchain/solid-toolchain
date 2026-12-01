// Repro B2 as solid-optimizer inlines the memo into the attribute: the cleanup moves from the
// memo's owner to the render site, which changes the SSR disposal order.
import { createMemo, createSignal, onCleanup } from "solid-js";
import { log } from "solid-equiv";
function CaseB() {
  const [n, setN] = createSignal(0);
  const style = createMemo(() => {
    const v = n();
    onCleanup(() => log("B memo cleanup " + v));
    log("B memo run " + v);
    return { color: v % 2 ? "red" : "blue" };
  });
  return <section id="B"><button id="B-inc" onClick={() => setN(v => v + 1)}>inc B</button><p id="B-p" style={style()}>B</p></section>;
}
function CaseB2() {
  const [n, setN] = createSignal(0);
  return <section id="B2"><button id="B2-inc" onClick={() => setN(v => v + 1)}>inc B2</button><p id="B2-p" style={(onCleanup(() => log("B2 cleanup " + n())), log("B2 run " + n()), { color: n() % 2 ? "red" : "blue" })}>B2</p></section>;
}
export function App() {
  return <main><CaseB /><CaseB2 /></main>;
}

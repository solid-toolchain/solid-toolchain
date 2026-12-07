import { createSignal } from "solid-js";
import { clickLater } from "./components-return-once-foreign/clicker";

// #346 review: a tagged template hands its substitution (the element) to its tag, which hands
// it to an imported helper that clicks it before the first render settles. Reported, with no
// fix.
let el!: HTMLElement;
function tag(_: TemplateStringsArray, node: HTMLElement) {
  clickLater(node);
}
queueMicrotask(() => {
  tag`${el}`;
});
export function Tagged() {
  const [s, setS] = createSignal(false);
  if (s()) return <i>yes</i>;
  return (
    <b ref={el} onClick={() => setS(true)}>
      no
    </b>
  );
}

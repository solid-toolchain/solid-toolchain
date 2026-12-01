// J: a signal never written in this module; its setter is exported and called from another module.
import { createSignal } from 'solid-js';
const [count, setCount] = createSignal(1);
export { setCount };
export const [other, setOther] = createSignal(5);
export function CaseJ() {
  return <section id="J"><p id="J-p">{count()},{other()}</p></section>;
}

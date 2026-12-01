// E: never-written signals whose setter escapes: through the tuple, an object, a rest element.
import { createSignal } from 'solid-js';
export function CaseE() {
  const tuple = createSignal(1);
  const [e1] = tuple;
  const [e2, setE2] = createSignal(2);
  const api = { setE2 };
  const [e3, ...rest] = createSignal(3);
  const [e4, setE4] = createSignal(4);
  const spread = { ...{ setE4 } };
  (globalThis as any).__E = { tuple, api, rest, spread };
  return (
    <section id="E">
      <button id="E-set" onClick={() => { tuple[1](10); api.setE2(20); (rest[0] as any)(30); spread.setE4(40); }}>set E</button>
      <p id="E-p">{e1()},{e2()},{e3()},{e4()}</p>
    </section>
  );
}

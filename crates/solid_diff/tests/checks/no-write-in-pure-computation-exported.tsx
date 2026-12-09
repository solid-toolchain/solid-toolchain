// `solid/no-write-in-pure-computation`, premise RC (a write reached through an exported
// component's render): Solid 2.0.4's `createComponent` sets an exported component up under a
// fresh root wherever an importer renders it, and its development build throws on a write in
// that setup. Review 3 of lane B, B6: an importer may call `Counter()` as a plain function,
// with no owner, so the report waits on the project host's proof that every invocation in the
// program is owned and reached from a render (`Ask::Owned`). This compile host cannot give it:
// no row here. The row lives in the projects pass, where `vite-app` renders the same component
// (`projects/vite-app/src/no-write-in-pure-computation-exported.tsx:9:3` in `projects.golden`).
import { createSignal } from "solid-js";

export function Counter() {
  const [count, setCount] = createSignal(0);
  setCount(1);
  return <p>{count()}</p>;
}

// `solid/no-write-in-pure-computation`, premise RC (a write reached through an exported
// component's render): Solid 2.0.4's `createComponent` sets an exported component up under a
// fresh root wherever an importer renders it, and its development build throws on a write in
// that setup. Silent since review 3 of lane B, B6: an importer may call `Counter()` as a plain
// function, with no owner, so the golden holds no row until a host proves every importer's
// invocation chain owned (crates/solid_check/tests/no_write_in_pure_computation.rs,
// `exported_components`).
import { createSignal } from "solid-js";

export function Counter() {
  const [count, setCount] = createSignal(0);
  setCount(1);
  return <p>{count()}</p>;
}

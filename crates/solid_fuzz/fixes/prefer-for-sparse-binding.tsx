import { createSignal } from "solid-js";

// #171 round 2 review: an array the facts prove an array may be sparse (`length` written past
// its items). `.map` skips a hole; Solid 2.0.4's `<For>` calls the child for it, so the fix
// renders a row more ("hole"). The fix is offered only over a dense array made where it is
// written.
const [label] = createSignal("a");

export function List() {
  const rows: string[] = [label()];
  rows.length = 2;
  return <ul>{rows.map((x) => <li>{x ?? "hole"}</li>)}</ul>;
}

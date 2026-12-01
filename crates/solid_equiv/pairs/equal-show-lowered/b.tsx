// Must come out equal: a.tsx with the `<Show>` written as a conditional expression.
import { createSignal } from "solid-js";
export function Toggle() {
  const [on, setOn] = createSignal(false);
  return (
    <div>
      <button onClick={() => setOn(!on())}>toggle</button>
      {on() ? <b>on</b> : <span>off</span>}
    </div>
  );
}

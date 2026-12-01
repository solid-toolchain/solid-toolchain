// Must come out equal: `<Show>` with a reactive condition, toggled by a click.
import { Show, createSignal } from "solid-js";
export function Toggle() {
  const [on, setOn] = createSignal(false);
  return (
    <div>
      <button onClick={() => setOn(!on())}>toggle</button>
      <Show when={on()} fallback={<span>off</span>}><b>on</b></Show>
    </div>
  );
}

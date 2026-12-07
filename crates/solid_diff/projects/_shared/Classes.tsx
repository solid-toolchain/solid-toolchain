import { createSignal } from "solid-js";

// prefer-structured-class: a two-outcome piece reports everywhere the defaults are attested; the
// three-outcome piece only where the host attests `hydratable: false`.
export function Toggle() {
  const [active, setActive] = createSignal(false);
  return (
    <button class={"btn " + (active() ? "active" : "")} onClick={() => setActive(!active())}>
      toggle
    </button>
  );
}

export function Tri() {
  const [level, setLevel] = createSignal(0);
  return (
    <div
      class={`meter ${level() === 0 ? "low" : level() === 1 ? "mid" : "high"}`}
      onClick={() => setLevel((level() + 1) % 3)}
    >
      level
    </div>
  );
}

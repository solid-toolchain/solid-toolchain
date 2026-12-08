// prefer-for PF-1 (solid-primitives packages/orientation/stories/orientation.stories.tsx:198).
// Main: silent, for two reasons, each enough: (a) the `.map` is a branch of a `?:` child, which the
// rule does not descend into (silent even typed: pf1-branch-typed.tsx); (b) without a type layer
// (the story is outside every tsconfig `include`) the receiver, a signal's read, is not proven an
// array. Provable from the module: the seed is `[]` and the only write is an updater returning
// `[...].slice(0, 6)`, a fresh dense array; the setter runs in a listener, so the list re-runs and
// `.map` remakes every row.
import { createSignal } from "solid-js";
type Entry = { time: string; angle: number };
export function Log() {
  const [log, setLog] = createSignal<Entry[]>([]);
  window.addEventListener("orientationchange", () =>
    setLog((prev) => [{ time: String(Date.now()), angle: screen.orientation.angle }, ...prev].slice(0, 6)),
  );
  return (
    <div>
      {log().length === 0 ? <span>No events yet</span> : log().map((entry) => <div><span>{entry.time}</span> <strong>{entry.angle}°</strong></div>)}
    </div>
  );
}
